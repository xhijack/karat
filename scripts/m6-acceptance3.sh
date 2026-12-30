#!/usr/bin/env bash
# M6 acceptance 3 (SPEC.md:131; docs/m6/plan.md 2.1 item 3): a site made by `karat new-site` passes `bench migrate` of
# the real Frappe without schema changes, and its documents can be read with `frappe.get_doc`. No OE slot, and nothing
# of the live oracle except its MariaDB server.
#
#   scripts/m6-acceptance3.sh [--ci]
#
# --ci   DBs karat_citest_a3k and karat_citest_a3r (the `newsite` lane of scripts/ci.sh). Without --ci, A3_DB is
#        required (the DB prefix of the stage, e.g. karat_m6s07): <prefix>_a3k and <prefix>_a3r. Karat uses a free port
#        chosen by the kernel.
#
# Steps:
#  1. `fixtures/newsite-v16.63.1/build.py --check`: seed, reference schema, and manifest match the `bench new-site`
#     dump.
#  2. `karat new-site` with frappe only, from the embedded source (empty --apps) and with its own DB user.
#  3. `karat serve`: Administrator login, one ToDo through POST /api/resource; a log without stubs (`Karat M1:`).
#  4. The reference DB from fixtures/newsite-v16.63.1/schema.sql (schema dump of `bench new-site`).
#  5. `scripts/roundtrip.sh <db> --copy` with ROUNDTRIP_SCHEMA_BASE = the reference DB: Karat schema = reference = after
#     migrate (TABLES with create_options, COLUMNS, STATISTICS, SHOW CREATE SEQUENCE), schema-noop, `get_doc` of all
#     documents, and `bench execute frappe.client.get` on the User Administrator and the ToDo above.
#  6. Logs: `database.log` without `DDL Query made to DB`, migrate output without any patch being run and without
#     `Orphaned DocType`.
# The DBs, their users, the keys in Karat's Redis, and the work directory are removed at the end, also on failure;
# A3_KEEP=1 keeps them.
#
# Env: M6_LOG_DIR (default target/m6-acceptance3/<time>), KARAT_NO_BUILD=1 (use the existing binary), KARAT_BIN (default
# target/debug/karat).
# Last output `acceptance-m6:3<TAB>m6-acceptance3<TAB><ok|FAILED><TAB><metric>` (scripts/ci-acceptance-map-m6.tsv).
# Exit 0 = passed, 1 = failed, 2 = wrong usage or missing prerequisite.
set -euo pipefail
cd "$(dirname "$0")/.."
# shellcheck source=scripts/harness.sh
source scripts/harness.sh

die() {
  echo "m6-acceptance3: $*" >&2
  exit 2
}
case "${1:-}" in
  --ci) base=karat_citest ;;
  '')
    base="${A3_DB:-}"
    [[ "$base" =~ ^karat_m6(s|g|r|v)[0-9]{2}$ ]] || die "invalid A3_DB: '$base' (karat_m6<s|g|r|v>NN), or --ci"
    ;;
  *) die "usage: scripts/m6-acceptance3.sh [--ci]" ;;
esac
db="${base}_a3k"
ref="${base}_a3r"
site=karat.localhost
fixture=fixtures/newsite-v16.63.1
root_pw="$ORACLE_DB_ROOT_PASSWORD"
karat="${KARAT_BIN:-target/debug/karat}"
log="${M6_LOG_DIR:-target/m6-acceptance3/$(date -u +%Y%m%dT%H%M%SZ)}"
mkdir -p "$log"

oracle_running || die "the oracle is not running (MariaDB 127.0.0.1:$ORACLE_DB_PORT is needed): make oracle-up"
[ "${KARAT_NO_BUILD:-0}" = 1 ] || cargo build -q -p karat-cli
[ -x "$karat" ] || die "$karat does not exist"
ensure_karat_redis || die "the Karat Redis is not available"

# drop_dbs: both DBs and all users with the same name (`new-site` creates `<db>`@<host of the root connection>).
drop_dbs() {
  local users
  users="$(_mariadb_root -N -B -e "SELECT CONCAT('DROP USER IF EXISTS ''', User, '''@''', Host, ''';')
    FROM mysql.user WHERE User = '$db'")" || return 1
  _mariadb_root -e "DROP DATABASE IF EXISTS \`$db\`; DROP DATABASE IF EXISTS \`$ref\`; $users"
}
work="$(mktemp -d "${TMPDIR:-/tmp}/karat-a3.XXXXXX")"
sites="$work/sites"
result=FAILED
metric="stopped before the end (log $log)"
# shellcheck disable=SC2317 # called by the trap
cleanup() {
  local rc=$?
  set +e
  stop_karat
  if [ "${A3_KEEP:-0}" = 1 ]; then
    echo "A3_KEEP=1: DBs $db and $ref, and $work are kept"
  else
    drop_dbs
    flush_karat_redis "$db" >/dev/null
    rm -rf "$work"
  fi
  printf 'acceptance-m6:3\tm6-acceptance3\t%s\t%s\n' "$result" "$metric"
  [ "$result" = ok ] || [ "$rc" != 0 ] || rc=1
  exit "$rc"
}
trap cleanup EXIT
fail=0
failed() {
  echo "FAILED: $*"
  fail=1
}
start=$SECONDS

python3 -I -B "$fixture/build.py" --check || failed "seed and fixture do not match their source dump"

drop_dbs
flush_karat_redis "$db" >/dev/null
mkdir -p "$sites"
python3 -I - "$sites/common_site_config.json" "$ORACLE_DB_PORT" <<'PY'
import json, sys
redis = "redis://127.0.0.1:6320"
conf = {"db_host": "127.0.0.1", "db_port": int(sys.argv[2]), "redis_cache": redis, "redis_queue": redis}
json.dump(conf, open(sys.argv[1], "w"))
PY
admin_pw="$(head -c 18 /dev/urandom | od -An -tx1 | tr -d ' \n')"
export KARAT_SITES="$sites" KARAT_APPS="$work/apps" KARAT_ASSETS="$PWD/var/assets"
echo "karat new-site $site ($db)"
"$karat" new-site "$site" --db-name "$db" --db-root-password "$root_pw" --admin-password "$admin_pw" \
  --mariadb-user-host-login-scope % </dev/null >"$log/new-site.log" 2>&1 || {
  tail -n 20 "$log/new-site.log"
  metric="karat new-site failed"
  exit 1
}
new_site=$((SECONDS - start))

env RUST_LOG=info KARAT_BIND=127.0.0.1:0 "$karat" serve >"$log/serve.log" 2>&1 &
KARAT_PID=$!
addr=
for _ in $(seq 1 120); do
  addr="$(sed -n 's/.*"message":"karat serve","addr":"\([^"]*\)".*/\1/p' "$log/serve.log" | head -n 1)"
  [ -z "$addr" ] || break
  sleep 0.25
done
[ -n "$addr" ] && wait_ping "http://$addr" "$site" || {
  tail -n 20 "$log/serve.log"
  metric="karat serve is not ready"
  exit 1
}
req() { curl -fsS -m 60 -b "$work/jar" -c "$work/jar" -H "Host: $site" "$@"; }
printf 'usr=Administrator&pwd=%s' "$admin_pw" | req --data-binary @- "http://$addr/api/method/login" >"$log/login.json"
grep -q '"Logged In"' "$log/login.json" || failed "login Administrator: $(head -c 300 "$log/login.json")"
req -o "$work/desk.html" "http://$addr/desk" || failed "/desk"
csrf="$(sed -n 's/.*csrf_token = "\([^"]*\)".*/\1/p' "$work/desk.html" | head -n 1)"
todo="$(req -H "X-Frappe-CSRF-Token: $csrf" -H 'Content-Type: application/json' \
  -d '{"description": "Acceptance 3", "priority": "High"}' "http://$addr/api/resource/ToDo" |
  tee "$log/todo.json" | python3 -I -c 'import json, sys; print(json.load(sys.stdin)["data"]["name"])')" ||
  failed "ToDo not created: $(head -c 300 "$log/todo.json")"
stop_karat
grep -q 'Karat M1:' "$log/serve.log" && failed "stub called: $(grep -m 1 -o 'Karat M1:[^"]*' "$log/serve.log")"

_mariadb_root -e "CREATE DATABASE \`$ref\` CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci;"
_mariadb_root "$ref" <"$fixture/schema.sql"
python3 -I -c 'import json, sys
for name in sys.argv[1:]: print(json.dumps(name.split("/", 1)))' "User/Administrator" "ToDo/$todo" >"$work/execute.txt"
unset KARAT_SITES KARAT_APPS KARAT_ASSETS
rt="$log/roundtrip"
ROUNDTRIP_STAGE=a3 ROUNDTRIP_LOG_DIR="$rt" ROUNDTRIP_SITES="$sites" ROUNDTRIP_SCHEMA_BASE="$ref" \
  ROUNDTRIP_EXECUTE="$work/execute.txt" scripts/roundtrip.sh "$db" --copy || failed "roundtrip (log $rt)"

# A missing file means that its step did not run, not "no findings".
for f in database.log migrate.log execute.log; do [ -f "$rt/$f" ] || failed "$rt/$f does not exist"; done
without() {
  local n
  n="$(grep -c -- "$1" "$rt/$2" || true)"
  [ "$n" = 0 ] || failed "$n lines '$1' in $rt/$2: $(grep -m 1 -A 1 -- "$1" "$rt/$2" | cut -c1-300 | tr '\n' ' ')"
}
without 'DDL Query made to DB' database.log
# `patch_handler.py:execute_patch`: "Executing <patch> in <site> (<db>)"; all patches are already recorded in Patch Log.
without ' in rt.localhost (' migrate.log
without 'Orphaned DocType' migrate.log
grep -q "\"name\": \"$todo\"" "$rt/execute.log" || failed "ToDo $todo is not printed by bench execute"

docs="$(sed -n 's/^{"checked": \([0-9]*\),.*/\1/p' "$rt/get_doc.json")"
tables="$(grep -c '^T' "$rt/schema-before.tsv")"
metric="$tables tables and sequences equal to the reference and unchanged by bench migrate,"
metric+=" ${docs:-0} documents read by get_doc,"
metric+=" new-site $new_site s, total $((SECONDS - start)) s"
[ "$fail" = 0 ] || exit 1
result=ok
