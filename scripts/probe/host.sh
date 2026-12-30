#!/usr/bin/env bash
# Run COMMAND against the `karat serve` and `karat worker` of a bundled binary (scripts/probe/bundle.sh) that uses only
# its own content: a temporary cwd without var/, KARAT_ASSETS set to an empty directory, frappe from the embedded
# package, and decoys for python, node, and the MariaDB client in front of the PATH of `karat` (M6 acceptance 1,
# docs/m6/plan.md 2.1 item 1). In the container of scripts/probe/run.sh the MariaDB client has no decoy, because the
# entrypoint of that image uses it.
#
#   scripts/probe/host.sh --port PORT (--new-site DB | --sites DIR) [--app APP]... -- COMMAND...
#
#   --new-site DB  a new site karat.localhost made by `karat new-site` in that DB; its DB, user, and Redis keys are
#                  removed at the end
#   --sites DIR    an existing sites directory that contains karat.localhost; its DB is neither restored nor removed
#   --app APP      an app from var/apps that is installed on that site (e.g. karat_fixtures). frappe is not allowed
#
# COMMAND runs in the repo directory with the env KARAT_URL, KARAT_SITES, and ADMIN_PASSWORD (only --new-site). Fails if
# COMMAND fails, the source in the start log is not `embedded`, a stub is called, or a decoy is called.
# Env: M6_LOG_DIR (default target/probe-host/<time>): new-site.log, serve.log, worker.log, binary.sha256.
set -euo pipefail
cd "$(dirname "$0")/../.."
# shellcheck source=scripts/harness.sh
source scripts/harness.sh

die() {
  echo "probe/host: $*" >&2
  exit 2
}
port= db= sites=
apps=()
while [ $# -gt 0 ]; do
  case "$1" in
    --port) port="${2:-}"; shift 2 ;;
    --new-site) db="${2:-}"; shift 2 ;;
    --sites) sites="${2:-}"; shift 2 ;;
    --app) apps+=("${2:-}"); shift 2 ;;
    --) shift; break ;;
    *) die "unknown argument: $1" ;;
  esac
done
[ $# -gt 0 ] || die "COMMAND is empty"
[[ "$port" =~ ^[0-9]+$ ]] || die "--port must be a number"
if [ -n "$db" ]; then
  [ -z "$sites" ] || die "--new-site and --sites cannot be used together"
  [[ "$db" =~ ^karat_(citest_m6[a-z0-9]+|m6[sgrv][0-9]{2}_[a-z0-9]+)$ ]] || die "DB name rejected: $db"
else
  [ -f "$sites/karat.localhost/site_config.json" ] || die "--sites without the site karat.localhost: '$sites'"
  sites="$(realpath "$sites")"
  case "$sites" in */var/sites | */var/sites-uji) die "a sites directory of the dev or the user is rejected" ;; esac
fi
port_in_use "$port" && die "port $port is already in use"
ensure_karat_redis || die "the Karat Redis is not available"
bin="$(scripts/probe/bundle.sh | tail -n 1)"
log="${M6_LOG_DIR:-target/probe-host/$(date -u +%Y%m%dT%H%M%SZ)}"
mkdir -p "$log"
log="$(realpath "$log")"
sha256sum <"$bin" | cut -d' ' -f1 >"$log/binary.sha256"
echo "probe/host: binary $bin sha256 $(cat "$log/binary.sha256")"

work="$(mktemp -d "${TMPDIR:-/tmp}/karat-probe.XXXXXX")"
worker=
drop_site_db() {
  local users
  users="$(_mariadb_root -N -B -e "SELECT CONCAT('DROP USER IF EXISTS ''', User, '''@''', Host, ''';')
    FROM mysql.user WHERE User = '$db'")" || return 1
  _mariadb_root -e "DROP DATABASE IF EXISTS \`$db\`; $users"
}
stop_all() {
  if [ -n "$worker" ]; then
    kill -TERM "$worker" 2>/dev/null || true
    wait "$worker" 2>/dev/null || true
    worker=
  fi
  stop_karat
}
# shellcheck disable=SC2317 # called by the trap
cleanup() {
  local rc=$?
  set +e
  stop_all
  if [ -n "$db" ]; then
    drop_site_db || rc=1
    flush_karat_redis "$db" >/dev/null
  fi
  rm -rf "$work"
  exit "$rc"
}
trap cleanup EXIT

mkdir -p "$work/tripwire" "$work/assets" "$work/apps" "$work/cwd"
for b in python python3 node nodejs mariadb mysql mariadb-dump mysqldump; do
  cp scripts/probe/tripwire.sh "$work/tripwire/$b"
done
chmod +x "$work"/tripwire/*
for a in "${apps[@]}"; do
  case "$a" in '' | frappe | *[!a-z0-9_]*) die "--app rejected: '$a'" ;; esac
  [ -d "var/apps/$a" ] || die "var/apps/$a does not exist: make karat-env"
  # A copy, not a symlink: `AppFiles` rejects files whose real path is outside KARAT_APPS.
  cp -rL "var/apps/$a" "$work/apps/$a"
done
# karat_bin ARG...: the bundled binary without anything from this repo.
karat_bin() {
  cd "$work/cwd"
  exec env PATH="$work/tripwire:$PATH" TRIPWIRE_LOG="$log/tripwire.log" KARAT_SITES="$sites" KARAT_APPS="$work/apps" \
    KARAT_ASSETS="$work/assets" KARAT_DB_MAX_CONNECTIONS="${KARAT_DB_MAX_CONNECTIONS:-4}" KARAT_JOBS_BACKEND=redis \
    ALLOW_KARAT_DEV=1 RUST_LOG=info "$bin" "$@"
}
rm -f "$log/tripwire.log"
if [ -n "$db" ]; then
  sites="$work/sites"
  mkdir -p "$sites"
  python3 -I - "$sites/common_site_config.json" "$ORACLE_DB_PORT" "$KARAT_REDIS_URL" <<'PY'
import json, sys
path, port, redis = sys.argv[1:]
json.dump({"db_host": "127.0.0.1", "db_port": int(port), "redis_cache": redis, "redis_queue": redis}, open(path, "w"))
PY
  ADMIN_PASSWORD="$(head -c 18 /dev/urandom | od -An -tx1 | tr -d ' \n')"
  export ADMIN_PASSWORD
  drop_site_db
  flush_karat_redis "$db" >/dev/null
  (karat_bin new-site karat.localhost --db-name "$db" --db-root-password "$ORACLE_DB_ROOT_PASSWORD" \
    --admin-password "$ADMIN_PASSWORD" --mariadb-user-host-login-scope %) </dev/null >"$log/new-site.log" 2>&1 || {
    tail -n 20 "$log/new-site.log"
    exit 1
  }
fi
(KARAT_BIND="127.0.0.1:$port,[::1]:$port" karat_bin serve) >"$log/serve.log" 2>&1 &
KARAT_PID=$!
(karat_bin worker) >"$log/worker.log" 2>&1 &
worker=$!
wait_ping "http://127.0.0.1:$port" karat.localhost || {
  tail -n 20 "$log/serve.log"
  exit 1
}
for s in '"app files","app":"frappe","source_name":"embedded"' '"Desk assets","source_name":"embedded"'; do
  grep -qF "$s" "$log/serve.log" || { echo "FAILED: start log without $s"; exit 1; }
done

rc=0
KARAT_URL="http://karat.localhost:$port" KARAT_SITES="$sites" "$@" || rc=1
stop_all
if grep -m 3 -o 'Karat M1:[^"]*' "$log/serve.log" "$log/worker.log"; then
  echo "FAILED: stub called"
  rc=1
fi
if [ -e "$log/tripwire.log" ]; then
  echo "FAILED: external program called: $(head -n 3 "$log/tripwire.log")"
  rc=1
fi
exit "$rc"
