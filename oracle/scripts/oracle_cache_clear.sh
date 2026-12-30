#!/usr/bin/env bash
# Cleaner of the oracle worker caches, G4-B (K-M5-74; review G4 G4E-3): `frappe.cache_manager.clear_global_cache()` in
# the oracle backend container, then a measured pause and a check of the pubsub subscriber of every gunicorn worker
# (oracle/scripts/oracle_cache_clear.py, run inside the container with the bench python). No DB writes.
#
#   oracle/scripts/oracle_cache_clear.sh [--target live|oe] [--delay SECONDS] [--check-only]
#
#   live (default) the live oracle (compose karat-oracle, service backend). ONLY inside an oracle window
#                  (KARAT_ORACLE_WINDOW = token of the active window, scripts/harness.sh require_oracle_window); outside a
#                  window it is refused with status 2 "NOT-RUN" without touching the oracle.
#   oe             the OE of stage SANDBOX_STAGE (scripts/oracle-sandbox.sh exec).
#   --delay        pause after the broadcast before the check is repeated (default ORACLE_CACHE_CLEAR_DELAY or 3 s).
#   --check-only   only the subscriber check, without the broadcast.
#
# Called by scripts/difftest.sh before the self-check (oracle) and before oracle vs Karat if the live oracle and the
# window are held (DIFFTEST_ORACLE_CACHE_CLEAR=0 turns it off, which is recorded in the log). Status: 0 passed, 1
# failed, 2 wrong usage or outside a window.
set -euo pipefail
cd "$(dirname "$0")/../.."
target=live
delay="${ORACLE_CACHE_CLEAR_DELAY:-3}"
extra=()
while [ $# -gt 0 ]; do
  case "$1" in
    --target) target="${2:-}"; shift 2 ;;
    --delay) delay="${2:-}"; shift 2 ;;
    --check-only) extra+=(--check-only); shift ;;
    *) sed -n '6,13p' "$0" >&2; exit 2 ;;
  esac
done
[[ "$delay" =~ ^[0-9]+([.][0-9]+)?$ ]] || { echo "oracle-cache: --delay is not a number: '$delay'" >&2; exit 2; }
py=oracle/scripts/oracle_cache_clear.py
case "$target" in
  live)
    # shellcheck source=scripts/harness.sh
    source scripts/harness.sh
    require_oracle_window "oracle cache cleaner (clear_global_cache, K-M5-74)" || exit 2
    oracle_running || { echo "oracle-cache: the oracle is not running" >&2; exit 2; }
    "${compose[@]}" exec -T -w /home/frappe/frappe-bench backend env/bin/python - \
      --site oracle.localhost --delay "$delay" "${extra[@]}" <"$py"
    ;;
  oe)
    [ -n "${SANDBOX_STAGE:-}" ] || { echo "oracle-cache: --target oe needs SANDBOX_STAGE" >&2; exit 2; }
    scripts/oracle-sandbox.sh exec env/bin/python - --site oracle.localhost --delay "$delay" "${extra[@]}" <"$py"
    ;;
  *) echo "oracle-cache: unknown --target '$target' (live, oe)" >&2; exit 2 ;;
esac
