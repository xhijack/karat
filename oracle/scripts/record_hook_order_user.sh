#!/usr/bin/env bash
# Records crates/karat-doc/src/user/hook_order_user.oracle.txt again from a running ephemeral oracle (OE) (M5 S17,
# completion condition of plan section 3.2 S17: the hook order of a User insert is compared with an OE recording).
#
#   SANDBOX_STAGE=s17 SANDBOX_DB=karat_m5s17_oe SANDBOX_HTTP_PORT=19717 SANDBOX_REDIS_PORT=19817 \
#       oracle/scripts/record_hook_order_user.sh [output-file]
#
# The SANDBOX_* env is the same as for the `scripts/oracle-sandbox.sh serve` that is already running. The Python script
# oracle/scripts/record_hook_order_user.py is sent as one `exec(base64)` to `bench --site oracle.localhost console`
# through `scripts/oracle-sandbox.sh exec`; all its writes are rolled back before it prints the result. The live oracle
# is not touched (no User is written on the live oracle, M5-D5 b). The output is compared by the DB test
# crates/karat-doc/src/user/db_tests.rs (`hook_order_user_db`).
set -euo pipefail

ROOT=$(cd "$(dirname "$0")/../.." && pwd)
OUT=${1:-$ROOT/crates/karat-doc/src/user/hook_order_user.oracle.txt}
B64=$(base64 -w0 "$ROOT/oracle/scripts/record_hook_order_user.py")

raw=$("$ROOT/scripts/oracle-sandbox.sh" exec bench --site oracle.localhost console \
    <<<"exec(__import__('base64').b64decode('$B64').decode())")

body=$(grep -o 'HO| .*' <<<"$raw" | sed 's/^HO| //')
if ! grep -qx '== end' <<<"$body"; then
    echo "record_hook_order_user: the OE output is incomplete" >&2
    printf '%s\n' "$raw" | tail -40 >&2
    exit 1
fi

{
    echo "# Order of Document.run_method calls when a User is inserted and saved on the OE (frappe v16.63.1, pinned oracle image),"
    echo "# recorded by oracle/scripts/record_hook_order_user.sh. The bench console transaction is rolled back; all DocTypes"
    echo "# except Version. Compared line by line by crates/karat-doc/src/user/db_tests.rs."
    grep -vx '== end' <<<"$body"
} >"$OUT"
echo "written: $OUT ($(grep -c '' "$OUT") lines)"
