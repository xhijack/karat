#!/usr/bin/env bash
# Generates the fixture doctor-v1 on an ephemeral oracle (OE), not on the live oracle:
#
#   fresh.sql.gz     `bench backup` right after `bench new-site` (only the app frappe)
#   database.sql.gz  `bench backup` of the same site after seed.py: one active Server Script per script_type, one on
#                    Activity Log, and other configuration that `karat doctor` reports
#   SHA256SUMS       fingerprints of both files; checked by crates/karat-cli/tests/doctor_acceptance4.rs
#
# Hash names, times, and password salts change with every build, so the files are not byte-identical between builds.
#
#   SANDBOX_STAGE=s08 SANDBOX_DB=karat_m6s08_oe SANDBOX_HTTP_PORT=20708 SANDBOX_REDIS_PORT=20808 \
#     fixtures/doctor-v1/build.sh [output directory]
#
# Needs an OE slot (taken by `oracle-sandbox.sh serve`). From a worktree, set ORACLE_SANDBOX to the script in the main
# repo so that its slots are counted together. The OE is taken down and its DB dropped at the end, also on failure.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
out="$(cd "${1:-$here}" && pwd)"
oe="${ORACLE_SANDBOX:-$here/../../scripts/oracle-sandbox.sh}"
: "${SANDBOX_STAGE:?}" "${SANDBOX_DB:?}" "${SANDBOX_HTTP_PORT:?}" "${SANDBOX_REDIS_PORT:?}"
root_password="${ORACLE_DB_ROOT_PASSWORD:-karat-oracle}"
site=oracle.localhost

trap '"$oe" down --drop' EXIT
"$oe" serve >/dev/null
# The OE DB is the one that `serve` imported; the snapshot's Redis cache is dropped before and after its content is
# replaced.
"$oe" redis-restart
"$oe" exec bench new-site "$site" --force --db-name "$SANDBOX_DB" --db-root-username root \
  --db-root-password "$root_password" --admin-password admin --mariadb-user-host-login-scope='%'
"$oe" redis-restart

backup() {
  "$oe" heartbeat
  "$oe" exec bench --site "$site" backup --backup-path-db "/tmp/$1"
  "$oe" exec cat "/tmp/$1" >"$out/$1"
}
backup fresh.sql.gz
"$oe" exec bash -c 'cd sites && ../env/bin/python -' <"$here/seed.py"
backup database.sql.gz
(cd "$out" && sha256sum database.sql.gz fresh.sql.gz >SHA256SUMS)
