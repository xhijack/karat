#!/usr/bin/env bash
# Records the order of Document methods in the savedocs paths Submit/Update/Cancel for crates/karat-doc/src/shadow.rs
# (M3 S6).
#
#   oracle/scripts/record_shadow.sh [output-file]
#
# Runs oracle/scripts/record_shadow.py in `bench --site oracle.localhost console` of the backend container (compose
# project karat-oracle) as one `exec(base64)`; all its writes are rolled back before the result is printed. The output
# (default: stdout) is used to build the tables SUBMIT_INSERT/SUBMIT/UPDATE_AFTER_SUBMIT/CANCEL in shadow.rs.
set -euo pipefail

ROOT=$(cd "$(dirname "$0")/../.." && pwd)
OUT=${1:-/dev/stdout}
B64=$(base64 -w0 "$ROOT/oracle/scripts/record_shadow.py")

raw=$(docker compose -p karat-oracle exec -T backend bash -c \
    'cd /home/frappe/frappe-bench && bench --site oracle.localhost console' \
    <<<"exec(__import__('base64').b64decode('$B64').decode())")

body=$(grep -o 'SH| .*' <<<"$raw" | sed 's/^SH| //')
if ! grep -qx '== end' <<<"$body"; then
    echo "record_shadow: the oracle output is incomplete" >&2
    printf '%s\n' "$raw" | tail -40 >&2
    exit 1
fi
grep -vx '== end' <<<"$body" >"$OUT"
