#!/usr/bin/env bash
# Playwright Desk terhadap Karat (acceptance M1; docs/m1/gaps.md G5, G6; M4: docs/m4/plan.md S4 H9, M4-D2, M4-D3).
# Dipakai `make e2e-karat` dan tahap CI `e2e-karat`:
#
#   1. Pulihkan site: `FORCE=1 scripts/karat-env.sh` (DB karat_dev dari snapshot, aset, source app; kunci
#      `karat_dev|*` di Redis Karat dikosongkan setelah DB dipulihkan, M2-D2).
#   2. Build karat-cli, jalankan DUA proses `target/debug/karat serve` dengan DB, sites, dan Redis yang sama:
#      A di KARAT_BIND=127.0.0.1:8021,[::1]:8021 (karat.localhost resolve ke ::1 di server ini, D-10) untuk
#      KARAT_URL, dan B di port E2E_KARAT_PORT_B (bawaan 8023) untuk KARAT_URL_B (spec realtime dua proses
#      FR-RT-4, requireSecondProcess di e2e/tests/helpers.ts). Karat di-restart setiap DB dipulihkan (D-1, G7).
#   3. Tunggu ping kedua proses, lalu Playwright TARGET=karat lewat e2e/scripts/run-tagged.sh: project `reach`
#      (Chromium menjangkau karat.localhost, G6), `www`, dan `desk`. Spec bertag `@M4` bergerbang bila
#      KARAT_MILESTONE >= M4; di bawahnya `--grep-invert @M4` bergerbang dan `--grep @M4` mode laporan, dengan
#      ringkasan di target/e2e-karat/m4-report.txt untuk scripts/ci.sh.
#   4. H9: `grep -n 'Karat M1:'` di log KEDUA proses, dan log B wajib memuat handshake `/socket.io` dan `getdoc`.
#      Tegas (exit 1) bila KARAT_MILESTONE >= M4, hanya dicetak (dan dicatat di m4-report.txt) bila di bawahnya.
#   5. Matikan kedua proses (juga lewat trap EXIT).
#
# Env (default untuk CI):
#   E2E_KARAT_PORT=8021  E2E_KARAT_PORT_B=8023  E2E_KARAT_DB=karat_dev  E2E_KARAT_SITES_DIR=var/sites
#   E2E_KARAT_FORCE=1    1: FORCE=1 karat-env.sh (salin ulang aset dan source app juga);
#                        0: hanya DB dipulihkan (untuk uji harness dengan DB pribadi, bukan karat_dev)
#   KARAT_MILESTONE      bawaan M3 (sama dengan scripts/ci.sh)
#   E2E_KARAT_LOG_DIR    bawaan target/e2e-karat (log kedua proses dan m4-report.txt); agen paralel dengan DB
#                        pribadi memakai direktori sendiri supaya log CI tidak tertimpa
# Argumen tambahan diteruskan ke `npx playwright test`.
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
# shellcheck source=scripts/harness.sh
source scripts/harness.sh

port="${E2E_KARAT_PORT:-8021}"
port_b="${E2E_KARAT_PORT_B:-8023}"
db="${E2E_KARAT_DB:-karat_dev}"
sites="${E2E_KARAT_SITES_DIR:-var/sites}"
milestone="${KARAT_MILESTONE:-M3}"
mnum="${milestone#M}"
[[ "$mnum" =~ ^[0-9]+$ ]] || mnum=0
# Ringkasan lama dihapus sebelum titik keluar mana pun (review G1 B-7): scripts/ci.sh membaca berkas ini sesudah
# skrip selesai, jadi keluar dini tidak boleh meninggalkan laporan run sebelumnya.
logdir="${E2E_KARAT_LOG_DIR:-target/e2e-karat}"
mkdir -p "$logdir"
# Absolut: run-tagged.sh berjalan di e2e/.
report="$(cd "$logdir" && pwd)/m4-report.txt"
rm -f "$report"

[ "$port" != "$port_b" ] || { echo "E2E_KARAT_PORT dan E2E_KARAT_PORT_B harus berbeda ($port)" >&2; exit 2; }
oracle_running || { echo "MariaDB oracle belum jalan: make oracle-up" >&2; exit 2; }
if [ "${E2E_KARAT_FORCE:-1}" = 1 ]; then
  FORCE=1 KARAT_DB="$db" KARAT_SITES_DIR="$sites" scripts/karat-env.sh
else
  restore_karat_db "$db" "$sites"
fi
# Redis Karat wajib jalan dan config Karat wajib menunjuk ke sana (M2-D1).
check_sites_redis "$sites"
ensure_karat_redis
for p in "$port" "$port_b"; do
  if port_in_use "$p"; then
    echo "port $p sudah dipakai proses lain; hentikan dulu" >&2
    exit 2
  fi
done
build_karat
make -s e2e/node_modules
log_a="$logdir/karat-serve.log"
log_b="$logdir/karat-serve-b.log"

pid_a=
pid_b=
stop_both() {
  local p
  for p in "$pid_a" "$pid_b"; do
    [ -n "$p" ] || continue
    kill -TERM "$p" 2>/dev/null || true
    wait "$p" 2>/dev/null || true
  done
  pid_a=
  pid_b=
  KARAT_PID=
}
trap stop_both EXIT

start_karat "127.0.0.1:$port,[::1]:$port" "$sites" "$log_a"
pid_a="$KARAT_PID"
if ! wait_ping "http://127.0.0.1:$port" karat.localhost; then
  echo "--- ekor $log_a" >&2
  tail -n 20 "$log_a" >&2 || true
  exit 1
fi
start_karat "127.0.0.1:$port_b,[::1]:$port_b" "$sites" "$log_b"
pid_b="$KARAT_PID"
if ! wait_ping "http://127.0.0.1:$port_b" karat.localhost; then
  echo "--- ekor $log_b" >&2
  tail -n 20 "$log_b" >&2 || true
  exit 1
fi
# G6: laporkan alamat mana yang menjawab. Chromium sendiri diuji oleh project `reach`.
for p in "$port" "$port_b"; do
  for addr in 127.0.0.1 '[::1]'; do
    if curl -fsS -m 2 -g -H "Host: karat.localhost" "http://$addr:$p/api/method/ping" >/dev/null 2>&1; then
      echo "ping $addr:$p ok"
    else
      echo "PERINGATAN: Karat tidak menjawab di $addr:$p" >&2
    fi
  done
done

rc=0
(cd e2e && TARGET=karat KARAT_URL="http://karat.localhost:$port" KARAT_URL_B="http://karat.localhost:$port_b" \
  KARAT_MILESTONE="$milestone" E2E_M4_REPORT="$report" \
  bash scripts/run-tagged.sh --project=reach --project=www --project=desk "$@") || rc=$?
stop_both

# H9 (M4-D2 butir 1-2, M4-D3): log kedua proses.
h9=()
for log in "$log_a" "$log_b"; do
  if grep -n 'Karat M1:' "$log" >"$logdir/h9-tmp.txt"; then
    n="$(wc -l <"$logdir/h9-tmp.txt")"
    echo "H9: $n baris 'Karat M1:' di $log" >&2
    head -n 20 "$logdir/h9-tmp.txt" >&2
    h9+=("$log: $n baris Karat M1:")
  fi
done
rm -f "$logdir/h9-tmp.txt"
grep -q '"path":"/socket.io/"' "$log_b" || h9+=("$log_b: tanpa handshake /socket.io")
grep -q '"path":"/api/method/frappe.desk.form.load.getdoc"' "$log_b" || h9+=("$log_b: tanpa getdoc")
if [ ${#h9[@]} -gt 0 ]; then
  if [ "$mnum" -ge 4 ]; then
    for i in "${h9[@]}"; do echo "H9 GAGAL: $i" >&2; done
    rc=1
  else
    for i in "${h9[@]}"; do echo "H9 (laporan, KARAT_MILESTONE=$milestone): $i" >&2; done
  fi
else
  echo "H9: kedua log bersih dari 'Karat M1:', log B memuat /socket.io dan getdoc"
fi
mkdir -p "$(dirname "$report")"
{
  [ -f "$report" ] || printf 'target\tkarat\nmilestone\t%s\n' "$milestone"
  printf 'h9_mode\t%s\n' "$([ "$mnum" -ge 4 ] && echo tegas || echo laporan)"
  printf 'h9_issues\t%s\n' "${#h9[@]}"
  for i in "${h9[@]}"; do printf 'h9_issue\t%s\n' "$i"; done
} >>"$report"
exit "$rc"
