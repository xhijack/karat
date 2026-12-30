#!/usr/bin/env bash
# Records the order of Document methods in the run_doc_method path for crates/karat-doc/src/shadow.rs (M6 S6, S-HTTP-21
# b).
#
#   SANDBOX_STAGE=... (env of oracle-sandbox.sh) oracle/scripts/record_shadow_run_doc_method.sh [output-file]
#
# Only against a running ephemeral oracle (`scripts/oracle-sandbox.sh serve`), not the live oracle. All
# writes of record_shadow_run_doc_method.py are rolled back.
set -euo pipefail

ROOT=$(cd "$(dirname "$0")/../.." && pwd)
OUT=${1:-/dev/stdout}
B64=$(base64 -w0 "$ROOT/oracle/scripts/record_shadow_run_doc_method.py")

raw=$("${SANDBOX_ROOT:-$ROOT}/scripts/oracle-sandbox.sh" exec bench --site oracle.localhost console \
    <<<"exec(__import__('base64').b64decode('$B64').decode())" 2>&1)

body=$(grep -o 'SH| .*' <<<"$raw" | sed 's/^SH| //')
if ! grep -qx '== end' <<<"$body"; then
    echo "record_shadow_run_doc_method: the oracle output is incomplete" >&2
    printf '%s\n' "$raw" | tail -40 >&2
    exit 1
fi
grep -vx '== end' <<<"$body" >"$OUT"
