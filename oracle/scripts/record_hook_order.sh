#!/usr/bin/env bash
# Rekam ulang crates/karat-doc/tests/data/hook_order.oracle.txt dari oracle hidup (M3 S6, lifecycle.md 6.5).
#
#   oracle/scripts/record_hook_order.sh [file-keluaran]
#
# Menjalankan oracle/scripts/record_hook_order.py di `bench --site oracle.localhost console` container backend
# (project compose karat-oracle). Skrip Python dikirim sebagai satu `exec(base64)` supaya IPython tidak memecah blok,
# dan semua tulisannya di-rollback sebelum mencetak hasil. Keluaran dibandingkan uji DB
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
    echo "record_hook_order: keluaran oracle tidak lengkap" >&2
    printf '%s\n' "$raw" | tail -40 >&2
    exit 1
fi

{
    echo "# Urutan Document.run_method oracle (frappe v16.63.1), direkam oracle/scripts/record_hook_order.sh."
    echo "# Transaksi bench console di-rollback; hanya DocType berawalan 'KT ' (induk dan child), ditambah Comment dan"
    echo "# Deleted Document di bagian hapus (M3 S12, K6)."
    echo "# Dibandingkan baris per baris oleh crates/karat-doc/tests/hook_order.rs."
    grep -vx '== end' <<<"$body"
} >"$OUT"
echo "ditulis: $OUT ($(grep -c '' "$OUT") baris)"
