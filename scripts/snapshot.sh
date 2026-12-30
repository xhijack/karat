#!/usr/bin/env bash
# Snapshot of the oracle site (once per fixture, in an exclusive window; docs/m4/plan.md stages S2 and G1):
#   fixtures/snapshot.sql.gz      DB dump of the oracle site
#   fixtures/files.tar            public/files and private/files of the oracle site (H3, since fixture v4),
#                                 deterministic tar: --sort=name --mtime=@0 --owner=0 --group=0 --numeric-owner
#                                 --format=gnu, modes normalised (directories 0755, files 0644), without .temp-*
#                                 (temporary files of frappe/handler.py:upload_file). Restored by scripts/harness.sh:
#                                 reset_oracle_files / reset_karat_files and karat_difftest::fsrestore::reset_files
#   fixtures/files-v4.sha256      sha256sum list of the files in that tar (paths relative to the site directory, order
#                                 LC_ALL=C); checked by verify_files in the final step of every window (M4-D4 a)
# FORCE=1 to overwrite. Everything is written to temporary files and then moved, so a failed snapshot leaves no broken
# files behind; the DB dump and the file tar are written together (the two belong together).
#
# Fixture dry run (stage S2) without touching the live oracle:
#   SNAPSHOT_DB=<db>        dump another DB on the oracle's MariaDB server (e.g. karat_m4s02_fx), not the oracle site
#                           DB
#   SNAPSHOT_SITE_DIR=<dir> take the files from a local site directory (e.g. sites of a temporary container), not a
#                           container
#   SNAPSHOT_OUT=<dir>      output directory (default fixtures); FORCE is not needed for another directory
set -euo pipefail
cd "$(dirname "$0")/.."
OUTDIR="${SNAPSHOT_OUT:-fixtures}"
OUT="$OUTDIR/snapshot.sql.gz"
TAR="$OUTDIR/files.tar"
SHA="$OUTDIR/files-v4.sha256"
if [ "$OUTDIR" = fixtures ] && [ -f "$OUT" ] && [ "${FORCE:-0}" != 1 ]; then
  echo "$OUT already exists (FORCE=1 to overwrite)"
  exit 0
fi
mkdir -p "$OUTDIR"
export ORACLE_IMAGE="${ORACLE_IMAGE:-$(oracle/image.sh)}"
DC=(docker compose -f oracle/compose.yaml)
DB="${SNAPSHOT_DB:-}"
if [ -z "$DB" ]; then
  DB="$("${DC[@]}" exec -T backend bench --site oracle.localhost show-config -f json \
    | python3 -I -c 'import json,sys; print(json.load(sys.stdin)["oracle.localhost"]["db_name"])')"
fi
case "$DB" in '' | *[!A-Za-z0-9_]*) echo "invalid db_name: '$DB'" >&2; exit 1 ;; esac

# Deterministic tar of a site directory (argument: the site directory). The same on the host and in the container (GNU
# tar).
TAR_SH='set -eu
cd "$1"
mkdir -p public/files private/files
tar --sort=name --mtime=@0 --owner=0 --group=0 --numeric-owner --format=gnu --mode=u=rwX,go=rX \
  --exclude=".temp-*" -cf - public/files private/files'
MANIFEST_SH='set -eu
cd "$1"
find public/files private/files -type f ! -name ".temp-*" -print0 | LC_ALL=C sort -z | xargs -0 -r sha256sum'

"${DC[@]}" exec -T db mariadb-dump -uroot -p"${ORACLE_DB_ROOT_PASSWORD:-karat-oracle}" \
  --single-transaction --routines --skip-dump-date "$DB" | gzip -n >"$OUT.tmp"
# The tail of a dump can get lost in `docker compose exec` without an error code (see `import_dump` in
# scripts/harness.sh).
[ "$(gunzip -c "$OUT.tmp" | tail -n 1)" = "-- Dump completed" ] || { echo "dump of $DB is cut off" >&2; exit 1; }
if [ -n "${SNAPSHOT_SITE_DIR:-}" ]; then
  sh -c "$TAR_SH" sh "$SNAPSHOT_SITE_DIR" >"$TAR.tmp"
  sh -c "$MANIFEST_SH" sh "$SNAPSHOT_SITE_DIR" >"$SHA.tmp"
  src="$SNAPSHOT_SITE_DIR"
else
  site_dir=/home/frappe/frappe-bench/sites/oracle.localhost
  "${DC[@]}" exec -T backend sh -c "$TAR_SH" sh "$site_dir" >"$TAR.tmp"
  "${DC[@]}" exec -T backend sh -c "$MANIFEST_SH" sh "$site_dir" >"$SHA.tmp"
  src="oracle:$site_dir"
fi
# The content of the tar must equal the manifest (files written between the two commands above cancel the snapshot).
mkdir -p "$TAR.chk" && trap 'rm -rf "$TAR.chk"' EXIT
tar -xf "$TAR.tmp" -C "$TAR.chk"
if ! diff -u "$SHA.tmp" <(sh -c "$MANIFEST_SH" sh "$TAR.chk"); then
  echo "the content of $TAR differs from the manifest of $src (files changed during the snapshot?)" >&2
  rm -f "$OUT.tmp" "$TAR.tmp" "$SHA.tmp"
  exit 1
fi
mv "$OUT.tmp" "$OUT"
mv "$TAR.tmp" "$TAR"
mv "$SHA.tmp" "$SHA"
echo "$OUT ($DB, $(du -h "$OUT" | cut -f1)), $TAR ($src, $(wc -l <"$SHA") files, sha256 $(sha256sum "$TAR" | cut -c1-16))"
