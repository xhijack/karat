#!/usr/bin/env bash
# Rekam ulang crates/karat-doc/src/user/hook_order_user.oracle.txt dari oracle efemeral (OE) yang sedang hidup
# (M5 S17, syarat selesai plan bagian 3.2 S17: urutan hook insert User dibandingkan rekaman OE).
#
#   SANDBOX_STAGE=s17 SANDBOX_DB=karat_m5s17_oe SANDBOX_HTTP_PORT=19717 SANDBOX_REDIS_PORT=19817 \
#       oracle/scripts/record_hook_order_user.sh [file-keluaran]
#
# Env SANDBOX_* sama dengan `scripts/oracle-sandbox.sh serve` yang sudah dijalankan. Skrip Python
# oracle/scripts/record_hook_order_user.py dikirim sebagai satu `exec(base64)` ke `bench --site oracle.localhost
# console` lewat `scripts/oracle-sandbox.sh exec`; semua tulisannya di-rollback sebelum mencetak hasil. Oracle hidup
# tidak disentuh (User tidak ditulis di oracle hidup, M5-D5 b). Keluaran dibandingkan uji DB
# crates/karat-doc/src/user/db_tests.rs (`hook_order_user_db`).
set -euo pipefail

ROOT=$(cd "$(dirname "$0")/../.." && pwd)
OUT=${1:-$ROOT/crates/karat-doc/src/user/hook_order_user.oracle.txt}
B64=$(base64 -w0 "$ROOT/oracle/scripts/record_hook_order_user.py")

raw=$("$ROOT/scripts/oracle-sandbox.sh" exec bench --site oracle.localhost console \
    <<<"exec(__import__('base64').b64decode('$B64').decode())")

body=$(grep -o 'HO| .*' <<<"$raw" | sed 's/^HO| //')
if ! grep -qx '== end' <<<"$body"; then
    echo "record_hook_order_user: keluaran OE tidak lengkap" >&2
    printf '%s\n' "$raw" | tail -40 >&2
    exit 1
fi

{
    echo "# Urutan Document.run_method insert/simpan User OE (frappe v16.63.1, image oracle terpatok),"
    echo "# direkam oracle/scripts/record_hook_order_user.sh. Transaksi bench console di-rollback; semua DocType"
    echo "# kecuali Version. Dibandingkan baris per baris oleh crates/karat-doc/src/user/db_tests.rs."
    grep -vx '== end' <<<"$body"
} >"$OUT"
echo "ditulis: $OUT ($(grep -c '' "$OUT") baris)"
