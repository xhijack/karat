#!/usr/bin/env bash
# Records crates/karat-doc/tests/data/hook_order.oracle.txt again from the live oracle (M3 S6, lifecycle.md 6.5).
#
#   oracle/scripts/record_hook_order.sh [output-file]
#
# Runs oracle/scripts/record_hook_order.py in `bench --site oracle.localhost console` of the backend container (compose
# project karat-oracle). The Python script is sent as one `exec(base64)` so that IPython does not split its blocks, and
# all its writes are rolled back before it prints the result. The output is compared by the DB test
# crates/karat-doc/tests/hook_order.rs.
set -euo pipefail

ROOT=$(cd "$(dirname "$0")/../.." && pwd)
OUT=${1:-$ROOT/crates/karat-doc/tests/data/hook_order.oracle.txt}
B64=$(base64 -w0 "$ROOT/oracle/scripts/record_hook_order.py")

raw=$(docker compose -p karat-oracle exec -T backend bash -c \
    'cd /home/frappe/frappe-bench && bench --site oracle.localhost console' \
    <<<"exec(__import__('base64').b64decode('$B64').decode())")

body=$(grep -o 'HO| .*' <<<"$raw" | sed 's/^HO| //')
if ! grep -qx '== end' <<<"$body"; then
    echo "record_hook_order: the oracle output is incomplete" >&2
    printf '%s\n' "$raw" | tail -40 >&2
    exit 1
fi

{
    echo "# Order of the oracle's Document.run_method calls (frappe v16.63.1), recorded by oracle/scripts/record_hook_order.sh."
    echo "# The bench console transaction is rolled back; only DocTypes that start with 'KT ' (parent and child), plus Comment and"
    echo "# Deleted Document in the delete section (M3 S12, K6)."
    echo "# Compared line by line by crates/karat-doc/tests/hook_order.rs."
    grep -vx '== end' <<<"$body"
} >"$OUT"
echo "written: $OUT ($(grep -c '' "$OUT") lines)"
