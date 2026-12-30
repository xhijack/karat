#!/usr/bin/env bash
# M6 acceptance 1 (docs/m6/plan.md 2.1 item 1), the part without Python, Node, and network: the bundled release binary
# creates a site, serves the setup wizard and Desk, then passes `karat doctor`, in a container with
# `docker run --rm --network none`.
#
#   scripts/m6-acceptance1.sh [--ci]
#
# --ci   reference DB karat_citest_a1r (the `newsite` lane of scripts/ci.sh). Without --ci, A1_DB is required (the DB
#        prefix of the stage, e.g. karat_m6s17): <prefix>_a1r.
#
# Steps:
#  1. The binary from scripts/probe/bundle.sh, and the probe image scripts/probe/Dockerfile (built once per Dockerfile
#     content).
#  2. scripts/probe/run.sh inside that container: new-site, serve, `karat-difftest smoke-site`, doctor, schema dump.
#  3. Schema from the container = schema of the reference DB from fixtures/newsite-v16.63.1/schema.sql (dump of
#     `bench new-site`), in both directions.
# Other parts of this acceptance: the Playwright spec (steps desk-newsite and newsite-oe) and difftest `site: fresh`
# (newsite-oe).
#
# Env: M6_LOG_DIR (default target/m6-acceptance1/<time>), KARAT_NO_BUILD=1 (use the existing
# target/debug/karat-difftest; the bundled binary is controlled by the env of scripts/probe/bundle.sh), A1_TIMEOUT
# seconds (default 900) for the container body. The container stops by itself after A1_TIMEOUT. This script does not
# delete old image tags.
# Last output `acceptance-m6:1<TAB>m6-acceptance1<TAB><ok|FAILED><TAB><metric>` (scripts/ci-acceptance-map-m6.tsv).
# Exit 0 = passed, 1 = failed, 2 = wrong usage or missing prerequisite.
set -euo pipefail
cd "$(dirname "$0")/.."
# shellcheck source=scripts/harness.sh
source scripts/harness.sh

die() {
  echo "m6-acceptance1: $*" >&2
  exit 2
}
case "${1:-}" in
  --ci) base=karat_citest ;;
  '')
    base="${A1_DB:-}"
    [[ "$base" =~ ^karat_m6(s|g|r|v)[0-9]{2}$ ]] || die "invalid A1_DB: '$base' (karat_m6<s|g|r|v>NN), or --ci"
    ;;
  *) die "usage: scripts/m6-acceptance1.sh [--ci]" ;;
esac
ref="${base}_a1r"
limit="${A1_TIMEOUT:-900}"
[[ "$limit" =~ ^[1-9][0-9]*$ ]] || die "A1_TIMEOUT is not a number: '$limit'"
log="${M6_LOG_DIR:-target/m6-acceptance1/$(date -u +%Y%m%dT%H%M%SZ)}"
mkdir -p "$log/out"
log="$(realpath "$log")"
[ -z "$(ls -A "$log/out")" ] || die "$log/out is not empty"
chmod a+rwx "$log/out"

oracle_running || die "the oracle is not running (MariaDB 127.0.0.1:$ORACLE_DB_PORT is needed): make oracle-up"
[ "${KARAT_NO_BUILD:-0}" = 1 ] || cargo build -q -p karat-difftest
difftest="$PWD/target/debug/karat-difftest"
[ -x "$difftest" ] || die "$difftest does not exist"

result=FAILED
metric="stopped before the end (log $log)"
# shellcheck disable=SC2317 # called by the trap
cleanup() {
  local rc=$?
  set +e
  _mariadb_root -e "DROP DATABASE IF EXISTS \`$ref\`;"
  printf 'acceptance-m6:1\tm6-acceptance1\t%s\t%s\n' "$result" "$metric"
  [ "$result" = ok ] || [ "$rc" != 0 ] || rc=1
  exit "$rc"
}
trap cleanup EXIT

bin="$(scripts/probe/bundle.sh | tail -n 1)" || {
  metric="there is no bundled binary"
  exit 1
}
start=$SECONDS
image="karat-m6-probe:$(cat scripts/probe/Dockerfile scripts/probe/tripwire.sh | sha256sum | cut -c1-12)"
if ! docker image inspect "$image" >/dev/null 2>&1; then
  docker build --network none -t "$image" scripts/probe >"$log/image.log" 2>&1 || {
    tail -n 20 "$log/image.log"
    metric="the build of the probe image failed"
    exit 1
  }
fi
# `timeout` is the main process of the container: the container ends with it, also if this script dies first.
docker run --rm --name "karat-m6-probe-$$" --network none -m 1500m --entrypoint timeout \
  -v "$bin:/probe/karat:ro" -v "$difftest:/probe/karat-difftest:ro" \
  -v "$PWD/scripts/probe/run.sh:/probe/run.sh:ro" -v "$log/out:/out" \
  "$image" -s KILL "$limit" /probe/run.sh </dev/null || {
  metric="probe failed (code $?, log $log/out)"
  exit 1
}

_mariadb_root -e "DROP DATABASE IF EXISTS \`$ref\`;
  CREATE DATABASE \`$ref\` CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci;"
_mariadb_root "$ref" <fixtures/newsite-v16.63.1/schema.sql
"$difftest" schema --db "$ref" --out "$log/schema-reference.txt" \
  --admin-db "mysql://root:${ORACLE_DB_ROOT_PASSWORD}@127.0.0.1:${ORACLE_DB_PORT}"
if ! diff "$log/schema-reference.txt" "$log/out/schema.txt" >"$log/schema.diff"; then
  head -n 20 "$log/schema.diff"
  metric="the site schema differs from the reference: $(grep -c '^[<>]' "$log/schema.diff") lines"
  exit 1
fi

value() { sed -n "s/^$1\t//p" "$log/out/metrics.tsv"; }
tables="$(grep -c '^T' "$log/out/schema.txt")"
[ "$tables" -gt 0 ] || { metric="the schema dump is empty"; exit 1; }
metric="binary $(sha256sum <"$bin" | cut -c1-12); without Python, Node, and network; $tables tables and sequences"
metric+=" equal to the reference; new-site $(value new_site_s) s, smoke $(value smoke_s) s,"
metric+=" serve peak RSS $(value rss_peak_mib) MiB, total $((SECONDS - start)) s"
result=ok
