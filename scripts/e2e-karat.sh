#!/usr/bin/env bash
# Playwright Desk terhadap Karat (acceptance M1; docs/m1/gaps.md G5, G6; M4: docs/m4/plan.md S4 H9, M4-D2, M4-D3).
# Dipakai `make e2e-karat` dan tahap CI `e2e-karat`:
#
#   1. Pulihkan site: `FORCE=1 scripts/karat-env.sh` (DB karat_dev dari snapshot; aset dan source app hanya bila
#      penanda tag berubah, G2-fix-c; kunci `karat_dev|*` di Redis Karat dikosongkan setelah DB dipulihkan, M2-D2).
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
#      Butir log B hanya berlaku bila run memilih desk-realtime-two.spec.ts (satu-satunya spec yang memakai
#      KARAT_URL_B): run berargumen (`--grep ...`, path spec) diperiksa dulu dengan `npx playwright test --list`, dan
#      bila spec itu tidak terpilih butir log B dilewati (`h9_b_skipped 1` di m4-report.txt; review G3 E-4: dulu run
#      `--grep www-login` yang lulus keluar 1 "tanpa handshake /socket.io"). Run tanpa argumen (CI) dan run yang
#      memilih spec itu tetap tegas; `--list` yang gagal juga tetap tegas. Butir 'Karat M1:' selalu berlaku.
#   5. Matikan kedua proses (juga lewat trap EXIT).
#   M5-D9 g (S10): dengan KARAT_JOBS_BACKEND=redis (bawaan sejak commit peralihan S10; `inline` = DEV-29) satu `karat worker`
#   untuk DB dan direktori sites yang sama ikut dinyalakan (ALLOW_KARAT_DEV=1), lognya karat-worker.log ikut H9 (batas
#   `@M5` sama dengan log A/B).
#
# Env (default untuk CI):
#   E2E_KARAT_PORT=8021  E2E_KARAT_PORT_B=8023  E2E_KARAT_DB=karat_dev  E2E_KARAT_SITES_DIR=var/sites
#   E2E_KARAT_FORCE=1    1: FORCE=1 karat-env.sh (aset dan source app ikut disalin hanya bila tag berubah; salin
#                        paksa lewat FORCE_ASSETS=1);
#                        0: hanya DB dipulihkan (untuk uji harness dengan DB pribadi, bukan karat_dev)
#   KARAT_MILESTONE      bawaan M4 (sama dengan scripts/ci.sh sejak penutupan M4, S18)
#   E2E_KARAT_LOG_DIR    bawaan target/e2e-karat (log kedua proses dan m4-report.txt); agen paralel dengan DB
#                        pribadi memakai direktori sendiri supaya log CI tidak tertimpa
# Argumen tambahan diteruskan ke `npx playwright test`.
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
# shellcheck source=scripts/harness.sh
source scripts/harness.sh

# h9_two_process_selected ARG...: 0 bila run Playwright dengan argumen ARG... memilih desk-realtime-two.spec.ts (spec
# dua proses yang mengisi log proses B), 1 bila tidak. Tanpa argumen semua spec dipilih. `--list` hanya mengumpulkan
# tes (tanpa globalSetup dan tanpa server); bila gagal dianggap terpilih supaya H9 tetap tegas (review G3 E-4).
h9_two_process_selected() {
  [ $# -gt 0 ] || return 0
  local list
  list="$(cd e2e && TARGET=karat npx playwright test --list --project=reach --project=www --project=desk "$@" 2>/dev/null)" ||
    return 0
  grep -q 'desk-realtime-two\.spec\.ts' <<<"$list"
}
# h9_scan TMPDIR LOG_A LOG_B CHECK_B: isu H9 satu per baris di stdout (rincian ke stderr): baris 'Karat M1:' di kedua
# log, dan bila CHECK_B=1 handshake /socket.io serta getdoc di log B. Kedua fungsi diuji tanpa server oleh
# scripts/ci-e2e-report-test.sh kasus 4 (diambil apa adanya lewat sed).
h9_scan() {
  local tmp="$1" log_a="$2" log_b="$3" check_b="$4" log n
  for log in "$log_a" "$log_b"; do
    if grep -n 'Karat M1:' "$log" >"$tmp/h9-tmp.txt" 2>/dev/null; then
      n="$(wc -l <"$tmp/h9-tmp.txt")"
      echo "H9: $n baris 'Karat M1:' di $log" >&2
      head -n 20 "$tmp/h9-tmp.txt" >&2
      echo "$log: $n baris Karat M1:"
    fi
  done
  rm -f "$tmp/h9-tmp.txt"
  if [ "$check_b" = 1 ]; then
    grep -q '"path":"/socket.io/"' "$log_b" 2>/dev/null || echo "$log_b: tanpa handshake /socket.io"
    grep -q '"path":"/api/method/frappe.desk.form.load.getdoc"' "$log_b" 2>/dev/null || echo "$log_b: tanpa getdoc"
  fi
  return 0
}
# h9_verdict MNUM MILESTONE ISSUE...: putusan H9 atas isu dari h9_scan (review G4 C-5). Tanpa isu: status 0. Dengan isu:
# MNUM >= 4 mencetak `H9 GAGAL: <isu>` ke stderr dan status 1; di bawahnya `H9 (laporan, KARAT_MILESTONE=<m>): <isu>`
# dan status 0. Diuji scripts/ci-e2e-report-test.sh kasus 5 (diambil apa adanya lewat sed).
h9_verdict() {
  local mnum="$1" milestone="$2" i
  shift 2
  [ $# -gt 0 ] || return 0
  if [ "$mnum" -ge 4 ]; then
    for i in "$@"; do echo "H9 GAGAL: $i" >&2; done
    return 1
  fi
  for i in "$@"; do echo "H9 (laporan, KARAT_MILESTONE=$milestone): $i" >&2; done
  return 0
}

port="${E2E_KARAT_PORT:-8021}"
port_b="${E2E_KARAT_PORT_B:-8023}"
db="${E2E_KARAT_DB:-karat_dev}"
# `dbQuery` e2e/tests/helpers.ts (TARGET=karat, docs/m5/plan.md S3) membaca DB run ini.
export E2E_KARAT_DB="$db"
sites="${E2E_KARAT_SITES_DIR:-var/sites}"
milestone="${KARAT_MILESTONE:-M4}"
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
check_b=1
if ! h9_two_process_selected "$@"; then
  check_b=0
fi
log_a="$logdir/karat-serve.log"
log_b="$logdir/karat-serve-b.log"
log_w="$logdir/karat-worker.log"
# M5-D9 g (S10): backend antrean Karat (diekspor ke kedua proses serve dan worker).
export KARAT_JOBS_BACKEND="${KARAT_JOBS_BACKEND:-redis}"

pid_a=
pid_b=
pid_w=
stop_both() {
  local p
  for p in "$pid_a" "$pid_b" "$pid_w"; do
    [ -n "$p" ] || continue
    kill -TERM "$p" 2>/dev/null || true
    wait "$p" 2>/dev/null || true
  done
  pid_a=
  pid_b=
  pid_w=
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
: >"$log_w"
if [ "$KARAT_JOBS_BACKEND" = redis ]; then
  # Pola start_karat (scripts/harness.sh): kunci bersama oracle tidak diwarisi; DB harness CI diizinkan (M5-D9 f).
  (
    [ -z "$_ORACLE_SHARED_FD" ] || exec {_ORACLE_SHARED_FD}>&-
    exec env KARAT_SITES="$sites" KARAT_APPS="${KARAT_APPS:-var/apps}" ALLOW_KARAT_DEV=1 target/debug/karat worker
  ) >"$log_w" 2>&1 &
  pid_w=$!
  echo "karat worker pid $pid_w sites $sites (log $log_w)"
fi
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
# G1 M5: run-tagged.sh mencatat ukuran kedua log tepat sebelum run laporan `@M5` (gerbang < M5, M5-D3). Baris log
# sesudah batas itu milik spec `@M5` mode laporan: dilaporkan, tetapi tidak menentukan putusan H9 gerbang.
h9_mark="$(cd "$logdir" && pwd)/h9-m5-mark.txt"
rm -f "$h9_mark"
# Path absolut dihitung sebelum `cd e2e` (run-tagged.sh berjalan di e2e/).
h9_logs="$(cd "$(dirname "$log_a")" && pwd)/$(basename "$log_a") $(cd "$(dirname "$log_b")" && pwd)/$(basename "$log_b")"
h9_log_w="$(cd "$(dirname "$log_w")" && pwd)/$(basename "$log_w")"
(cd e2e && TARGET=karat KARAT_URL="http://karat.localhost:$port" KARAT_URL_B="http://karat.localhost:$port_b" \
  KARAT_MILESTONE="$milestone" E2E_M4_REPORT="$report" E2E_H9_MARK="$h9_mark" E2E_H9_LOGS="$h9_logs $h9_log_w" \
  bash scripts/run-tagged.sh --project=reach --project=www --project=desk "$@") || rc=$?
stop_both

# H9 (M4-D2 butir 1-2, M4-D3): log kedua proses. Dengan batas `@M5` (h9_mark) putusan memakai bagian log sebelum
# batas; bagian sesudahnya dipindai terpisah dan hanya dicetak `H9 (laporan @M5)`.
h9_gate_a="$log_a"
h9_gate_b="$log_b"
h9_gate_w="$log_w"
h9_m5=()
if [ -s "$h9_mark" ]; then
  # Batas hanya dipakai bila path di berkas batas persis path absolut log run ini (bukan cocok akhiran).
  h9_cut() { awk -F'\t' -v f="$1" '$1 == f { print $2; exit }' "$h9_mark"; }
  na="$(h9_cut "${h9_logs%% *}")"
  nb="$(h9_cut "${h9_logs#* }")"
  if [[ "$na" =~ ^[0-9]+$ ]] && [[ "$nb" =~ ^[0-9]+$ ]] && [ "$na" -gt 0 ] && [ "$nb" -gt 0 ]; then
    h9_gate_a="$logdir/h9-gated-a.log"
    h9_gate_b="$logdir/h9-gated-b.log"
    head -c "$na" "$log_a" >"$h9_gate_a"
    head -c "$nb" "$log_b" >"$h9_gate_b"
    tail -c +"$((na + 1))" "$log_a" >"$logdir/h9-m5-a.log"
    tail -c +"$((nb + 1))" "$log_b" >"$logdir/h9-m5-b.log"
    mapfile -t h9_m5 < <(h9_scan "$logdir" "$logdir/h9-m5-a.log" "$logdir/h9-m5-b.log" 0 2>/dev/null)
    # Log worker (S10): batas `@M5` dari berkas batas yang sama bila tercatat.
    nw="$(h9_cut "$h9_log_w")"
    if [[ "$nw" =~ ^[0-9]+$ ]]; then
      h9_gate_w="$logdir/h9-gated-w.log"
      head -c "$nw" "$log_w" >"$h9_gate_w"
      tail -c +"$((nw + 1))" "$log_w" >"$logdir/h9-m5-w.log"
      mapfile -t -O "${#h9_m5[@]}" h9_m5 < <(h9_scan "$logdir" "$logdir/h9-m5-w.log" /dev/null 0 2>/dev/null)
    fi
    for i in "${h9_m5[@]}"; do echo "H9 (laporan @M5, M5-D3): $i" >&2; done
  else
    echo "PERINGATAN: batas @M5 $h9_mark tidak terbaca; H9 memindai seluruh log" >&2
  fi
fi
h9=()
mapfile -t h9 < <(h9_scan "$logdir" "$h9_gate_a" "$h9_gate_b" "$check_b")
# Log worker (S10): baris 'Karat M1:' job juga isu H9 (H9 memindai semua log proses Karat, plan bagian 4.3).
mapfile -t -O "${#h9[@]}" h9 < <(h9_scan "$logdir" "$h9_gate_w" /dev/null 0)
[ "$check_b" = 1 ] || echo "H9: log B dilewati (desk-realtime-two.spec.ts tidak dipilih argumen run: $*)"
if [ ${#h9[@]} -gt 0 ]; then
  h9_verdict "$mnum" "$milestone" "${h9[@]}" || rc=1
elif [ "$check_b" = 1 ]; then
  echo "H9: kedua log bersih dari 'Karat M1:', log B memuat /socket.io dan getdoc"
else
  echo "H9: kedua log bersih dari 'Karat M1:'"
fi
mkdir -p "$(dirname "$report")"
{
  [ -f "$report" ] || printf 'target\tkarat\nmilestone\t%s\n' "$milestone"
  printf 'h9_mode\t%s\n' "$([ "$mnum" -ge 4 ] && echo tegas || echo laporan)"
  printf 'h9_issues\t%s\n' "${#h9[@]}"
  [ "$check_b" = 1 ] || printf 'h9_b_skipped\t1\n'
  for i in "${h9[@]}"; do printf 'h9_issue\t%s\n' "$i"; done
  printf 'h9_m5_issues\t%s\n' "${#h9_m5[@]}"
} >>"$report"
exit "$rc"
