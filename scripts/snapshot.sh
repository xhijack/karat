#!/usr/bin/env bash
# Snapshot site oracle (sekali per fixture, di jendela eksklusif; docs/m4/plan.md tahap S2 dan G1):
#   fixtures/snapshot.sql.gz      dump DB site oracle
#   fixtures/files.tar            public/files dan private/files site oracle (H3, sejak fixture v4), tar deterministik:
#                                 --sort=name --mtime=@0 --owner=0 --group=0 --numeric-owner --format=gnu, mode
#                                 dinormalkan (direktori 0755, berkas 0644), tanpa .temp-* (berkas sementara
#                                 frappe/handler.py:upload_file). Dipulihkan scripts/harness.sh: reset_oracle_files /
#                                 reset_karat_files dan karat_difftest::fsrestore::reset_files
#   fixtures/files-v4.sha256      daftar sha256sum berkas di tar itu (path relatif direktori site, urut LC_ALL=C);
#                                 dicek verify_files di langkah akhir setiap jendela (M4-D4 a)
# FORCE=1 untuk menimpa. Semua ditulis ke file sementara lalu dipindah, jadi snapshot gagal tidak meninggalkan berkas
# rusak; dump DB dan tar berkas ditulis bersama (keduanya berpasangan).
#
# Uji kering fixture (tahap S2) tanpa menyentuh oracle hidup:
#   SNAPSHOT_DB=<db>        dump DB lain di server MariaDB oracle (mis. karat_m4s02_fx), bukan DB site oracle
#   SNAPSHOT_SITE_DIR=<dir> ambil berkas dari direktori site lokal (mis. sites container sementara), bukan container
#   SNAPSHOT_OUT=<dir>      direktori keluaran (bawaan fixtures); FORCE tidak perlu bila direktori lain
set -euo pipefail
cd "$(dirname "$0")/.."
OUTDIR="${SNAPSHOT_OUT:-fixtures}"
OUT="$OUTDIR/snapshot.sql.gz"
TAR="$OUTDIR/files.tar"
SHA="$OUTDIR/files-v4.sha256"
if [ "$OUTDIR" = fixtures ] && [ -f "$OUT" ] && [ "${FORCE:-0}" != 1 ]; then
  echo "$OUT sudah ada (FORCE=1 untuk menimpa)"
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
case "$DB" in '' | *[!A-Za-z0-9_]*) echo "db_name tidak valid: '$DB'" >&2; exit 1 ;; esac

# Tar deterministik dari direktori site (argumen: direktori site). Sama di host dan container (GNU tar).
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
# Isi tar harus sama dengan manifest (berkas yang ditulis di antara dua perintah di atas membatalkan snapshot).
mkdir -p "$TAR.chk" && trap 'rm -rf "$TAR.chk"' EXIT
tar -xf "$TAR.tmp" -C "$TAR.chk"
if ! diff -u "$SHA.tmp" <(sh -c "$MANIFEST_SH" sh "$TAR.chk"); then
  echo "isi $TAR berbeda dari manifest $src (berkas berubah saat snapshot?)" >&2
  rm -f "$OUT.tmp" "$TAR.tmp" "$SHA.tmp"
  exit 1
fi
mv "$OUT.tmp" "$OUT"
mv "$TAR.tmp" "$TAR"
mv "$SHA.tmp" "$SHA"
echo "$OUT ($DB, $(du -h "$OUT" | cut -f1)), $TAR ($src, $(wc -l <"$SHA") berkas, sha256 $(sha256sum "$TAR" | cut -c1-16))"
