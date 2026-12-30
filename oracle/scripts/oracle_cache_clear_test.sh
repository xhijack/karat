#!/usr/bin/env bash
# Test of the oracle worker cache cleaner (oracle_cache_clear.py) when the Redis cache restarts (C-M5-2 #16, review-g4
# W6b), ONLY against the OE of stage SANDBOX_STAGE that was just started with `serve` (scripts/oracle-sandbox.sh). The
# live oracle is not touched.
#
#   SANDBOX_STAGE=s03 oracle/scripts/oracle_cache_clear_test.sh
#
# A stale cache is proven through `boot.telemetry_site_age` (`@site_cache` 12 hours, oracle_cache_probe.py): the
# `creation` of Administrator in the OE DB is moved by -1 day before each case, so a worker with a stale cache still
# gives the old value.
#   1. Redis restarts briefly: the invalidation thread of the worker connects again. The cleaner passes and all workers
#      are fresh.
#   2. Redis is down for 20 seconds: the invalidation thread dies (> 10 attempts) and the worker has no Redis socket.
#      The cleaner must FAIL, because the worker is still stale although it looks like a worker that was never used.
# After case 2 the OE workers stay without a subscriber: `down`, or `serve` again before using it for anything else.
# ORACLE_CACHE_CLEAR_PY points to another version of the cleaner (negative test). Status: 0 passed, 1 failed, 2 wrong
# usage.
set -euo pipefail
cd "$(dirname "$0")/../.."
[ -n "${SANDBOX_STAGE:-}" ] || { echo "needs SANDBOX_STAGE and a running OE" >&2; exit 2; }
sb=scripts/oracle-sandbox.sh
clear_py="${ORACLE_CACHE_CLEAR_PY:-oracle/scripts/oracle_cache_clear.py}"
state="$("$sb" status)"
db="$(sed -n 's/^db=//p' <<<"$state")"
http="$(sed -n 's/^http=//p' <<<"$state")"
[[ "$db" =~ ^karat_(m6[a-z][0-9]{2}_oe|citest_m6[a-z0-9]+)$ && "$http" =~ ^20[0-9]{3}$ ]] ||
  { echo "the OE of stage $SANDBOX_STAGE is not running (db '$db', http '$http')" >&2; exit 2; }
fail=0
check() {
  local what="$1"
  shift
  if "$@"; then echo "  ok     $what"; else echo "  FAILED $what"; fail=1; fi
}
clear_run() { "$sb" exec env/bin/python - "$@" <"$clear_py" 2>&1; }
# Site age of all workers, e.g. `16` (all the same) or `16 17`; fails if a worker is not seen.
ages() {
  "$sb" exec env/bin/python - --url "http://127.0.0.1:$http" <oracle/scripts/oracle_cache_probe.py |
    sed -n "s/^probe: summary .*values \[\(.*\)\], workers seen 2$/\1/p" | tr -d "',"
}
shift_day() {
  bash -c 'source scripts/harness.sh; _mariadb_root -e "UPDATE \`$1\`.tabUser SET creation = creation - INTERVAL 1 DAY
    WHERE name = \"Administrator\""' _ "$db"
}

echo "start: $(clear_run --check-only | tail -n 1)"
a0="$(ages)"
[[ "$a0" =~ ^[0-9]+$ ]] || { echo "the initial site age is not the same in both workers: '$a0'" >&2; exit 1; }

echo "1. Redis restarts briefly"
shift_day
"$sb" redis-restart 0
sleep 3
check "the workers are still stale after the restart ($a0)" [ "$(ages)" = "$a0" ]
rc=0
out="$(clear_run)" || rc=$?
sed 's/^/    /' <<<"$out"
check "the cleaner passes" [ "$rc" = 0 ]
check "all workers are fresh ($((a0 + 1)))" [ "$(ages)" = $((a0 + 1)) ]

echo "2. Redis is down for 20 seconds"
shift_day
"$sb" redis-restart 20
rc=0
out="$(clear_run)" || rc=$?
sed 's/^/    /' <<<"$out"
check "the cleaner fails" [ "$rc" = 1 ]
check "the message names workers without a subscriber" grep -q 'FAILED workers that have served requests' <<<"$out"
check "the workers are indeed still stale ($((a0 + 1)))" [ "$(ages)" = $((a0 + 1)) ]
[ "$fail" = 0 ] && echo "PASSED" || { echo "FAILED"; exit 1; }
