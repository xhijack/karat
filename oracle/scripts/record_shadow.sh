#!/usr/bin/env bash
# Rekam urutan method Document jalur savedocs Submit/Update/Cancel untuk crates/karat-doc/src/shadow.rs (M3 S6).
#
#   oracle/scripts/record_shadow.sh [file-keluaran]
#
# Menjalankan oracle/scripts/record_shadow.py di `bench --site oracle.localhost console` container backend (project
# compose karat-oracle) sebagai satu `exec(base64)`; semua tulisannya di-rollback sebelum hasil dicetak. Keluaran
# (bawaan: stdout) dipakai untuk menyusun tabel SUBMIT_INSERT/SUBMIT/UPDATE_AFTER_SUBMIT/CANCEL di shadow.rs.
set -euo pipefail

ROOT=$(cd "$(dirname "$0")/../.." && pwd)
OUT=${1:-/dev/stdout}
B64=$(base64 -w0 "$ROOT/oracle/scripts/record_shadow.py")

raw=$(docker compose -p karat-oracle exec -T backend bash -c \
    'cd /home/frappe/frappe-bench && bench --site oracle.localhost console' \
    <<<"exec(__import__('base64').b64decode('$B64').decode())")

body=$(grep -o 'SH| .*' <<<"$raw" | sed 's/^SH| //')
if ! grep -qx '== end' <<<"$body"; then
    echo "record_shadow: keluaran oracle tidak lengkap" >&2
    printf '%s\n' "$raw" | tail -40 >&2
    exit 1
fi
grep -vx '== end' <<<"$body" >"$OUT"
