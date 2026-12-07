#!/usr/bin/env bash
# Playwright Desk terhadap Karat (acceptance M1; docs/m1/gaps.md G5, G6). Dipakai `make e2e-karat`
# dan tahap CI `e2e-karat`:
#
#   1. Pulihkan site: `FORCE=1 scripts/karat-env.sh` (DB karat_dev dari snapshot, aset, source app; kunci
#      `karat_dev|*` di Redis Karat dikosongkan setelah DB dipulihkan, M2-D2).
#   2. Build karat-cli, jalankan `target/debug/karat serve` dengan
#      KARAT_BIND=127.0.0.1:8021,[::1]:8021 (karat.localhost resolve ke ::1 di server ini, D-10)
#      serta KARAT_SITES/KARAT_ASSETS/KARAT_APPS. Karat di-restart setiap DB dipulihkan (D-1, G7).
#   3. Tunggu ping, lalu Playwright TARGET=karat: project `reach` (Chromium menjangkau
#      karat.localhost, G6), `www` (/login dan asetnya tanpa error, helper login sampai /desk), dan `desk`
#      (alur slice).
#   4. Matikan Karat.
#
# Env (default untuk CI):
#   E2E_KARAT_PORT=8021  E2E_KARAT_DB=karat_dev  E2E_KARAT_SITES_DIR=var/sites
#   E2E_KARAT_FORCE=1    1: FORCE=1 karat-env.sh (salin ulang aset dan source app juga);
#                        0: hanya DB dipulihkan (untuk uji harness dengan DB pribadi, bukan karat_dev)
# Argumen tambahan diteruskan ke `npx playwright test`.
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
# shellcheck source=scripts/harness.sh
source scripts/harness.sh

port="${E2E_KARAT_PORT:-8021}"
db="${E2E_KARAT_DB:-karat_dev}"
sites="${E2E_KARAT_SITES_DIR:-var/sites}"

oracle_running || { echo "MariaDB oracle belum jalan: make oracle-up" >&2; exit 2; }
if [ "${E2E_KARAT_FORCE:-1}" = 1 ]; then
  FORCE=1 KARAT_DB="$db" KARAT_SITES_DIR="$sites" scripts/karat-env.sh
else
  restore_karat_db "$db" "$sites"
fi
# Redis Karat wajib jalan dan config Karat wajib menunjuk ke sana (M2-D1).
check_sites_redis "$sites"
ensure_karat_redis
if port_in_use "$port"; then
  echo "port $port sudah dipakai proses lain; hentikan dulu" >&2
  exit 2
fi
build_karat
make -s e2e/node_modules
logdir=target/e2e-karat
mkdir -p "$logdir"
trap stop_karat EXIT
start_karat "127.0.0.1:$port,[::1]:$port" "$sites" "$logdir/karat-serve.log"
if ! wait_ping "http://127.0.0.1:$port" karat.localhost; then
  echo "--- ekor $logdir/karat-serve.log" >&2
  tail -n 20 "$logdir/karat-serve.log" >&2 || true
  exit 1
fi
# G6: laporkan alamat mana yang menjawab. Chromium sendiri diuji oleh project `reach`.
for addr in 127.0.0.1 '[::1]'; do
  if curl -fsS -m 2 -g -H "Host: karat.localhost" "http://$addr:$port/api/method/ping" >/dev/null 2>&1; then
    echo "ping $addr:$port ok"
  else
    echo "PERINGATAN: Karat tidak menjawab di $addr:$port" >&2
  fi
done
rc=0
(cd e2e && TARGET=karat KARAT_URL="http://karat.localhost:$port" \
  npx playwright test --project=reach --project=www --project=desk "$@") || rc=$?
stop_karat
exit "$rc"
