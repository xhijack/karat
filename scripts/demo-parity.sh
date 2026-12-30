#!/usr/bin/env bash
# M6 acceptance 2 (docs/m6/plan.md 2.1 item 2): the sample app examples/karat_demo in `karat-demo` behaves the same as
# its Python twin in the real Frappe (ephemeral oracle). Complements scripts/appcycle.sh, which tests the app commands.
#
#   scripts/demo-parity.sh [--ci]          parity, the `app` step of scripts/ci.sh
#   scripts/demo-parity.sh --desk [--ci]   the Desk spec against Karat only, the `desk-demo-app` step; without an OE
#   scripts/demo-parity.sh --self-test     test of this script without an oracle, DB, or OE slot
#
# Parity, in one OE session and one `karat-demo serve` process (K-M6-70):
#   1. both DBs from the snapshot, app not installed yet: the scenario app/method_not_installed, its self-check first
#      and then the OE DB is restored;
#   2. `bench install-app` and `karat install-app` while both servers are up, then the schema and a full dbdiff;
#   3. the other app/* scenarios, OE vs Karat with a dbdiff per scenario, then the schema and a full dbdiff once more;
#   4. the self-check of those app/* scenarios on the OE (at the very end, because its writes exist only in the OE DB);
#   5. e2e/tests/desk-demo-app.spec.ts against the OE.
# The app/* scenarios have `isolation: shared`: a DB restore would uninstall the app. Every scenario creates its own
# documents.
#
# --ci  parity: OE-2 (ports 20095-20097), Karat 20094, the DBs karat_citest_m6cyco and karat_citest_m6cyc of
#       appcycle.sh; both are restored at the start. --desk: port 20092, DB karat_citest_m6app. The binaries are built
#       by scripts/ci.sh.
#
# Env:
#   DEMO_STAGE      stage sNN without --ci (default s19): DBs karat_m6sNN and karat_m6sNN_oe, OE 207NN-209NN, Karat
#                   203NN
#   M6_LOG_DIR      results (default target/demo-parity/<time>)
#   DEMO_REPORT     prefix of <prefix>.json (Playwright), <prefix>-summary.tsv and <prefix>-self-summary.tsv (`ran`
#                   lines for schedule_oe in scripts/ci.sh); default <results>/app
#   KARAT_BIN, KARAT_DIFFTEST_BIN   binaries (default ${CARGO_TARGET_DIR:-target}/debug/{karat-demo,karat-difftest})
# Parity ends with `acceptance-m6:2<TAB>demo-parity<TAB><ok|FAILED><TAB><metric>` (scripts/ci-acceptance-map-m6.tsv),
# unless it stops at a prerequisite.
# Exit 0 passed, 1 something failed, 2 wrong usage or prerequisite, 3 OE slot or Playwright not acquired.
set -euo pipefail
cd "$(dirname "$0")/.."

APP=karat_demo
OSITE=oracle.localhost
KSITE=karat.localhost

die() {
  echo "demo-parity: $*" >&2
  exit 2
}
oe() { scripts/oracle-sandbox.sh "$@"; }
# twin_tree DIR: the complete twin app in DIR/<app>, the same as in scripts/appcycle.sh.
twin_tree() {
  mkdir -p "$1/$APP"
  tar -C "oracle/oe-apps/$APP" --exclude=__pycache__ -cf - . | tar -C "$1/$APP" -xf -
  cp -r "examples/$APP/$APP" "$1/$APP/"
  chmod -R a+rX "$1/$APP"
}
# app_scenarios: the names of the app/* scenarios that need the app installed, one per line; empty = failed.
app_scenarios() { "$difftest" --list-oe | cut -f1 | grep '^app/' | grep -vx app/method_not_installed; }
bad=0
ok() { # ok WHAT COMMAND...: record a failure, then go on
  local what="$1"
  shift
  if "$@"; then echo "  ok    $what"; else echo "  FAILED $what"; bad=1; fi
}
# spec_desk WHAT ENV...: `spec ENV...`. A Playwright slot that is not acquired is not a failed spec: stop with code 3,
# or 1 if an earlier step already failed.
spec_desk() {
  local what="$1" rc=0
  shift
  spec "$@" || rc=$?
  if [ "$rc" = 3 ]; then
    metric="Playwright slot not acquired"
    echo "demo-parity: $what did not run: $metric" >&2
    [ "$bad" = 0 ] || { metric="something failed; $metric"; exit 1; }
    exit 3
  fi
  ok "$what" [ "$rc" = 0 ]
}
# oe_name and stop_own_oe are the same as in scripts/appcycle.sh: `down --drop` only for the OE that this script
# started, also if its `serve` failed halfway.
oe_name() {
  local state="${SANDBOX_WORK:-target/oe/$stage}/state"
  [ ! -f "$state" ] || sed -n 's/^name=//p' "$state" | head -n 1
}
stop_own_oe() {
  local now
  now="$(oe_name)"
  if [ -n "$now" ] && [ "$now" != "$oe_before" ]; then oe down --drop || true; fi
}

mode=parity ci=0
for a in "$@"; do
  case "$a" in
    --ci) ci=1 ;;
    --desk) mode=desk ;;
    --self-test) mode=self-test ;;
    *) die "unknown argument: '$a'" ;;
  esac
done

self_test() {
  local d pass=0 fail=0 f
  d="$(mktemp -d "${TMPDIR:-/tmp}/demo-parity.XXXXXX")"
  # shellcheck disable=SC2064
  trap "rm -rf '$d'" EXIT
  check() {
    local what="$1"
    shift
    if "$@"; then pass=$((pass + 1)); else fail=$((fail + 1)); echo "  FAILED: $what" >&2; fi
  }
  refused() {
    local want="$1" out rc=0
    shift
    out="$(env "$@" 2>&1)" || rc=$?
    [ "$rc" = 2 ] && [[ "$out" == *"$want"* ]]
  }
  check "unknown argument rejected" refused "unknown argument" scripts/demo-parity.sh install
  check "gate stage rejected" refused "DEMO_STAGE" DEMO_STAGE=g4 scripts/demo-parity.sh
  check "FRAPPE_DB_NAME rejected" refused "FRAPPE_DB_NAME" FRAPPE_DB_NAME=karat_dev scripts/demo-parity.sh --desk
  check "missing binary rejected" refused "cannot be run" KARAT_BIN="$d/missing" scripts/demo-parity.sh --ci
  printf '#!/bin/sh\nprintf "app/b\\t-\\napp/method_not_installed\\t-\\nread/a\\t-\\n"\n' >"$d/difftest"
  chmod +x "$d/difftest"
  difftest="$d/difftest"
  check "app scenarios selected" [ "$(app_scenarios)" = app/b ]
  # Every report and DocType of the app has a Python module in the twin, and shared files exist only in the crate.
  twin_tree "$d/apps"
  for f in "examples/$APP/$APP/$APP"/{doctype,report}/*/; do
    f="${f#examples/}"
    check "Python module $f" [ -f "$d/apps/$f$(basename "$f").py" ]
  done
  check "shared files are not written twice" [ -z "$(find "oracle/oe-apps/$APP" -name '*.json' -o -name '*.js')" ]
  # Exit codes of the spec: a slot that is not acquired (3) stops the script, other failures are recorded.
  spec_code() {
    (
      spec() { return "$1"; }
      bad="${2:-0}"
      trap 'echo "metric=${metric:-}"' EXIT
      spec_desk test "$1" 2>/dev/null
      echo "bad=$bad"
    )
  }
  check "spec passed" [ "$(spec_code 0)" = $'  ok    test\nbad=0\nmetric=' ]
  check "failed spec recorded" [ "$(spec_code 1)" = $'  FAILED test\nbad=1\nmetric=' ]
  f=0
  spec_code 3 >"$d/spec" || f=$?
  check "Playwright slot not acquired: code 3 without a verdict" \
    [ "$f $(cat "$d/spec")" = "3 metric=Playwright slot not acquired" ]
  f=0
  spec_code 3 1 >"$d/spec" || f=$?
  check "slot not acquired after a failed step: still failed" \
    [ "$f $(cat "$d/spec")" = "1 metric=something failed; Playwright slot not acquired" ]
  # An OE whose state was written by this script's `serve` is taken down; an OE that existed before is not.
  own_oe() { (oe() { echo "$*"; }; SANDBOX_WORK="$d/oe" oe_before="$1"; stop_own_oe); }
  check "without an OE state nothing is taken down" [ -z "$(own_oe '')" ]
  mkdir "$d/oe"
  printf 'stage=s19\nname=karat-oe-x\n' >"$d/oe/state"
  check "own OE is taken down" [ "$(own_oe '')" = "down --drop" ]
  check "another OE is not taken down" [ -z "$(own_oe karat-oe-x)" ]
  check "evidence line is in the map" grep -q $'^2\tlog\tdemo-parity\tapp\t' scripts/ci-acceptance-map-m6.tsv
  echo "demo-parity --self-test: $pass passed, $fail failed"
  [ "$fail" = 0 ]
}
if [ "$mode" = self-test ]; then
  self_test
  exit
fi

# --- prerequisites ------------------------------------------------------------------------------------------------
[ -z "${FRAPPE_DB_NAME:-}" ] || die "FRAPPE_DB_NAME overrides the db_name of the site: unset it first"
stage="${DEMO_STAGE:-s19}"
if [ "$ci" = 1 ]; then
  stage=ci2 kdb=karat_citest_m6cyc odb=karat_citest_m6cyco port=20094 http=20095 redis=20096 sio=20097
  [ "$mode" = parity ] || { kdb=karat_citest_m6app port=20092; }
elif [[ "$stage" =~ ^s([0-9]{2})$ ]]; then
  nn="${BASH_REMATCH[1]}"
  kdb="karat_m6s$nn" odb="karat_m6s${nn}_oe" port="203$nn" http="207$nn" redis="208$nn" sio="209$nn"
else
  die "invalid DEMO_STAGE: '$stage' (sNN), or --ci"
fi
sites="var/sites-$kdb"
bin_dir="${CARGO_TARGET_DIR:-target}/debug"
karat="${KARAT_BIN:-$bin_dir/karat-demo}"
export KARAT_DIFFTEST_BIN="${KARAT_DIFFTEST_BIN:-$bin_dir/karat-difftest}"
difftest="$KARAT_DIFFTEST_BIN"
for b in "$karat" "$difftest"; do [ -x "$b" ] || die "the binary cannot be run: $b"; done
[ -d var/apps/karat_fixtures ] || die "var/apps does not exist: run scripts/karat-env.sh first"

# shellcheck source=scripts/harness.sh
source scripts/harness.sh
oracle_running || die "the oracle (MariaDB 3320) is not running: make oracle-up"
port_in_use "$port" && die "port $port is already in use"
ensure_karat_redis || die "the Karat Redis is not available"

out="${M6_LOG_DIR:-target/demo-parity/$(date -u +%Y%m%dT%H%M%SZ)}"
mkdir -p "$out"
out="$(realpath "$out")"
report="${DEMO_REPORT:-$out/app}"
log="$out/karat.log"
rm -f "$log" "$report.json" "$report"{,-self}-summary.tsv

karat_env=(KARAT_SITES="$sites" KARAT_ASSETS=var/assets KARAT_APPS=var/apps KARAT_JOBS_BACKEND=redis
  KARAT_DB_MAX_CONNECTIONS=4 KARAT_LOG_BARRIER=1 RUST_LOG=info)
worker=
# start_demo: `karat-demo serve` and `worker`, both logging to $log (attribution with `--karat-log`).
start_demo() {
  env "${karat_env[@]}" KARAT_BIND="127.0.0.1:$port,[::1]:$port" "$karat" serve >>"$log" 2>&1 &
  KARAT_PID=$!
  env "${karat_env[@]}" "$karat" worker >>"$log" 2>&1 &
  worker=$!
  wait_ping "http://127.0.0.1:$port" "$KSITE" || { tail -n 20 "$log"; exit 1; }
}
stop_demo() {
  stop_karat
  [ -z "$worker" ] || { kill -TERM "$worker" 2>/dev/null; wait "$worker" 2>/dev/null; } || true
  worker=
}
install_karat() {
  env "${karat_env[@]}" "$karat" --site "$KSITE" install-app "$APP" >"$out/install.karat" 2>&1 ||
    { tail -n 20 "$out/install.karat"; return 1; }
}
rss=0
# finish_karat: the peak RSS of `karat-demo serve` (MiB) to $out/rss, stop it, then check the log and stubs.
finish_karat() {
  rss="$(awk '/^VmHWM:/ { printf "%d", $2 / 1024 }' "/proc/$KARAT_PID/status")"
  echo "$rss" >"$out/rss"
  ok "worker is still alive" kill -0 "$worker"
  stop_demo
  ok "no stubs (Karat M1:)" [ -z "$(grep -m 3 'Karat M1:' "$log")" ]
}
# spec ENV...: desk-demo-app.spec.ts. The CI holds its own Playwright slot.
spec() {
  local slot=()
  [ "$ci" = 1 ] || slot=(scripts/res-lock.sh run playwright --label demo-parity --)
  make -s e2e/node_modules
  "${slot[@]}" env CI=1 E2E_APP="$APP" E2E_COUNTER_GUARD=0 E2E_JSON_REPORT="$report.json" "$@" \
    e2e/node_modules/.bin/playwright test --config e2e/playwright.config.ts --project desk \
    --output "$out/playwright" desk-demo-app
}

# --- Desk spec against Karat ----------------------------------------------------------------------------------------
if [ "$mode" = desk ]; then
  trap stop_demo EXIT
  restore_karat_db "$kdb" "$sites"
  install_karat
  start_demo
  spec_desk "Desk spec (Karat)" TARGET=karat KARAT_URL="http://$KSITE:$port" E2E_KARAT_DB="$kdb"
  finish_karat
  echo "demo-parity --desk: $([ "$bad" = 0 ] && echo PASSED || echo FAILED), $SECONDS s, peak RSS $rss MiB ($out)"
  exit "$bad"
fi

# --- parity ---------------------------------------------------------------------------------------------------------
export SANDBOX_STAGE="$stage" SANDBOX_DB="$odb" SANDBOX_HTTP_PORT="$http" SANDBOX_REDIS_PORT="$redis" \
  SANDBOX_SOCKETIO_PORT="$sio" SANDBOX_KARAT_SITES="$sites"
root_url="mysql://root:${ORACLE_DB_ROOT_PASSWORD}@127.0.0.1:${ORACLE_DB_PORT}"
export DIFFTEST_ADMIN_DB="$root_url"
result=FAILED
metric="stopped before the end"
oe_before="$(oe_name)"
# shellcheck disable=SC2317 # called by the trap
finish() {
  local rc=$?
  set +e
  stop_demo
  stop_own_oe
  printf 'acceptance-m6:2\tdemo-parity\t%s\t%s\n' "$result" "$metric"
  exit "$rc"
}
begin() {
  metric="stopped at step $1"
  echo "== $1"
  oe heartbeat
}
# compare self|karat NAME...: scenarios OE vs OE or OE vs Karat; the `ran` lines are appended to the summary $report.
compare() {
  local rc=0 side="$1" n args=() sum="$report-self-summary.tsv"
  shift
  for n in "$@"; do args+=(--only-exact "$n"); done
  if [ "$side" = self ]; then
    args+=(--self-check)
  else
    sum="$report-summary.tsv"
    args+=(--milestone M6 --db-diff all --karat-url "http://127.0.0.1:$port" --karat-host "$KSITE" --karat-sites "$sites"
      --karat-log "$log")
  fi
  DIFFTEST_SUMMARY_OUT="$out/summary.tsv" KARAT_JOBS_BACKEND=redis DIFFTEST_LOG_BARRIER=1 \
    "$difftest" "${args[@]}" || rc=1
  cat "$out/summary.tsv" >>"$sum" || rc=1
  rm -f "$out/summary.tsv"
  return "$rc"
}
# db_same NAME: the schema and full content of both DBs.
db_same() {
  ok "schema $1" "$difftest" schema --against "$odb" --db "$kdb" --out "$out/schema-$1.log"
  if "$difftest" dbdiff --oracle-db "$root_url/$odb" --karat-db "$root_url/$kdb" --karat-sites "$sites" \
    >"$out/dbdiff-$1.log" 2>&1; then
    echo "  ok    DB content $1"
  else
    echo "  FAILED DB content $1:"
    tail -n 60 "$out/dbdiff-$1.log"
    bad=1
  fi
}

mapfile -t names < <(app_scenarios)
[ "${#names[@]}" -gt 0 ] || die "no app/* scenarios"
twin_tree "$out/apps"
trap finish EXIT
restore_karat_db "$kdb" "$sites"
ensure_pristine_db "$PRISTINE_DB"
oe serve --app-mount "$out/apps/$APP" >"$out/oe.env" || exit $?
# shellcheck source=/dev/null
source "$out/oe.env"

begin 1-not-installed
ok "self-check app/method_not_installed" compare self app/method_not_installed
# The self-check login is recorded only in the OE DB, so that DB is restored before the first full dbdiff.
"$difftest" reset-db --target "$odb" --pristine "$PRISTINE_DB" >"$out/reset-oe.log" 2>&1 ||
  { tail -n 5 "$out/reset-oe.log"; exit 1; }
# Not `redis-restart`: the Frappe web process tracks the client cache through the Redis connection id, so a new Redis
# makes it stop hearing the invalidation of `installed_app_modules`, and it would not see the install-app below.
oe exec bench --site "$OSITE" clear-cache >"$out/clear-cache.log" 2>&1 || { tail -n 5 "$out/clear-cache.log"; exit 1; }
oe worker
oe socketio
start_demo
ok "OE vs Karat app/method_not_installed" compare karat app/method_not_installed

begin 2-install
oe exec bench --site "$OSITE" install-app "$APP" >"$out/install.frappe" 2>&1 || { tail -n 20 "$out/install.frappe"; exit 1; }
install_karat
db_same install

begin 3-scenarios
ok "OE vs Karat app/*" compare karat "${names[@]}"
db_same scenarios
finish_karat

begin 4-self-check
ok "self-check app/*" compare self "${names[@]}"

begin 5-desk
# Wait for the slot at most 600 s: the OE gets no heartbeat during that time, and it stops by itself after 900 s.
RES_LOCK_WAIT=600 spec_desk "Desk spec (OE)" TARGET=oracle E2E_OE_SOCKETIO_PORT="$sio" ADMIN_PASSWORD=admin

metric="$((${#names[@]} + 1)) scenarios, schema and DB content twice, peak RSS $rss MiB, $SECONDS s"
if [ "$bad" = 0 ]; then
  result=ok
  echo "demo-parity: PASSED ($out)"
else
  metric+=", something failed"
  echo "demo-parity: FAILED ($out)"
  exit 1
fi
