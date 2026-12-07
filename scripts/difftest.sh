#!/usr/bin/env bash
# Harness difftest (SPEC "Cara kerja difftest"; rinci di docs/difftest.md).
#
#   scripts/difftest.sh [ARG...]               oracle vs Karat: pulihkan snapshot ke DB oracle (lalu
#                                              FLUSHALL redis-cache oracle) dan ke DB karat_difftest
#                                              (lalu hapus `karat_difftest|*` di Redis Karat, M2-D2),
#                                              nyalakan Karat di 127.0.0.1:8022 (site karat.localhost
#                                              di var/sites-difftest), jalankan skenario, matikan
#   scripts/difftest.sh --self-check [ARG...]  oracle vs oracle: bukti skenario dan normalisasi lulus
#                                              terhadap oracle dan deterministik (tanpa pemulihan)
#   scripts/difftest.sh --check                validasi skema skenario saja
#
# ARG diteruskan ke karat-difftest, mis. `--only desk/login`, `--milestone M1`, `--dump DIR`.
# Env:
#   DIFFTEST_RESTORE       all: pulihkan DB oracle dan DB Karat (default oracle vs Karat), karat: hanya DB
#                          Karat, 0: tidak ada (default self-check). Tanpa pemulihan oracle, db_check dan
#                          list tanpa filter berbeda karena oracle hidup berisi data lain.
#   KARAT_NO_BUILD=1       pakai target/debug/karat yang ada (lihat scripts/harness.sh)
#   DIFFTEST_PORT          port Karat (default 8022)
#   DIFFTEST_DB            DB Karat (default karat_difftest)
#   DIFFTEST_SITES_DIR     direktori sites Karat (default var/sites-difftest)
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
# shellcheck source=scripts/harness.sh
source scripts/harness.sh

mode=karat
for a in "$@"; do
  case "$a" in
    --self-check) mode=self ;;
    --check) mode=check ;;
  esac
done

cargo build -q -p karat-difftest
bin=target/debug/karat-difftest
[ "$mode" = check ] && exec "$bin" "$@"

oracle_running || { echo "oracle belum jalan: make oracle-up" >&2; exit 2; }
db="$(oracle_db_name)"
_check_db_name "$db"
export DIFFTEST_ORACLE_DB="mysql://root:${ORACLE_DB_ROOT_PASSWORD}@127.0.0.1:${ORACLE_DB_PORT}/$db"

karat_db="${DIFFTEST_DB:-karat_difftest}"
sites="${DIFFTEST_SITES_DIR:-var/sites-difftest}"
port="${DIFFTEST_PORT:-8022}"
restore_default=all
[ "$mode" = self ] && restore_default=0
case "${DIFFTEST_RESTORE:-$restore_default}" in
  all | 1)
    restore_oracle
    [ "$mode" = karat ] && restore_karat_db "$karat_db" "$sites"
    ;;
  karat) [ "$mode" = karat ] && restore_karat_db "$karat_db" "$sites" ;;
  0) ;;
  *) echo "DIFFTEST_RESTORE tidak dikenal: ${DIFFTEST_RESTORE}" >&2; exit 2 ;;
esac
[ "$mode" = self ] && exec "$bin" "$@"

# Oracle vs Karat.
[ -f "$sites/karat.localhost/site_config.json" ] ||
  KARAT_DB="$karat_db" KARAT_SITES_DIR="$sites" scripts/karat-env.sh
# Redis Karat wajib jalan dan config Karat wajib menunjuk ke sana (M2-D1): Karat fail-open, jadi Redis yang mati
# atau salah alamat tidak terlihat sebagai error.
check_sites_redis "$sites"
ensure_karat_redis
if port_in_use "$port"; then
  echo "port $port sudah dipakai proses lain; hentikan dulu (difftest tidak boleh memakai server lain)" >&2
  exit 2
fi
build_karat
logdir=target/difftest
mkdir -p "$logdir"
trap stop_karat EXIT
start_karat "127.0.0.1:$port" "$sites" "$logdir/karat-serve.log"
rc=0
if ! wait_ping "http://127.0.0.1:$port" karat.localhost; then
  echo "--- ekor $logdir/karat-serve.log" >&2
  tail -n 20 "$logdir/karat-serve.log" >&2 || true
  # Tetap jalankan skenario: laporannya menunjukkan apa saja yang belum ada.
  rc=1
fi
"$bin" --karat-url "http://127.0.0.1:$port" --karat-host karat.localhost --karat-sites "$sites" "$@" || rc=$?
stop_karat
exit "$rc"
