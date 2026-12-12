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
#   scripts/difftest.sh --self-check --self-check-target karat [ARG...]
#                                              Karat vs Karat (uji harness tanpa oracle, mis. isolation: reset
#                                              dengan DIFFTEST_RESTORE=karat)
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
#   DIFFTEST_RESET         isolation: reset (H8): bawaan mengikuti pemulihan, all bila DIFFTEST_RESTORE=all, karat
#                          bila karat (sisi oracle TIDAK-DIJALANKAN), 0 bila tanpa pemulihan
#   DIFFTEST_PRISTINE_DB   DB pristine untuk reset (default karat_pristine; dibuat/diperbarui ensure_pristine_db)
#   DIFFTEST_DBDIFF        dbdiff skenario: auto (bawaan, write/**), all, off
#   DIFFTEST_FULL_DBDIFF=1 oracle vs Karat: dbdiff penuh DB oracle vs DB Karat (H6), diambil karat-difftest
#                          `--full-dbdiff` setelah skenario bergerbang (K17; tanpa --milestone setelah semua skenario)
#   DIFFTEST_PARALLEL      oracle vs Karat: varian uji paralel setelah dbdiff penuh, mis. "p1 p2 p3 p4" (H9);
#                          P1 menentukan exit, P2-P4 dicatat. Terhadap oracle hanya bila DIFFTEST_RESTORE=all
#   DIFFTEST_PARALLEL_N    jumlah request serentak (default 50)
#   DIFFTEST_PARALLEL_OUT  file ringkasan `<varian>\t<target>\t<LULUS|GAGAL>` (dibaca scripts/ci.sh)
#   KARAT_DB_MAX_CONNECTIONS  pool DB Karat (K18); bila kosong = jumlah request serentak oracle (gunicorn
#                          workers x threads, dibaca dari proses container; cadangan ORACLE_CONCURRENCY_DEFAULT = 8)
#   DIFFTEST_KARAT_LOG     log Karat untuk atribusi D-4 (H5, `--karat-log`); bawaan log `karat serve` run ini, `0`
#                          mematikan. Tegas (`GAGAL D4-LOG`) bila `--milestone` >= M4, selain itu laporan (M4-D3)
#   DIFFTEST_SUMMARY_OUT   ringkasan TSV run (ok, gate, d4_lines, 5xx, durasi per direktori; dibaca scripts/ci.sh)
#   ORACLE_LOCK_WAIT       detik menunggu kunci bersama oracle bila jendela gerbang aktif (bawaan 600; 0 = gagal
#                          cepat "jendela oracle aktif"; scripts/harness.sh oracle_lock_shared)
#
# Oracle hidup (M4-D21): run yang menyentuh oracle memegang kunci bersama /tmp/karat-oracle.lock (jendela gerbang
# memegang kunci eksklusif). Bila oracle TIDAK dipulihkan run ini (DIFFTEST_RESTORE=0 atau karat), counter oracle
# (`tabSeries`, `counter` Document Naming Rule, sequence autoincrement) dan ringkasan dokumen seed snapshot
# (`crates/karat-difftest/data/seed-docs.txt`, review G3 A-5) direkam sebelum skenario dan dibandingkan sesudahnya
# (`karat-difftest counters`); bergeser = exit 1 "counter/seed oracle bergeser" (M4-D4 b, M4-D21 c).
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
# shellcheck source=scripts/harness.sh
source scripts/harness.sh

# K18 (docs/m3/handoff-keputusan.md): oracle melayani paling banyak gunicorn `workers x threads` request serentak
# (oracle/compose.yaml: `--workers=2 --threads=4`), jadi pool DB Karat difftest disamakan supaya uji paralel P1-P4
# dan dbdiff membandingkan tingkat konkurensi yang sama. Dibaca dari baris perintah gunicorn di container
# (`docker compose top`, hanya baca); bila tidak terbaca, konstanta terdokumentasi.
ORACLE_CONCURRENCY_DEFAULT=8
oracle_concurrency() {
  local top cmd w t
  top="$(timeout 20 "${compose[@]}" top backend 2>/dev/null)" || top=
  cmd="$(grep -m1 -o 'gunicorn .*' <<<"$top")" || cmd=
  w="$(sed -n 's/.*--workers[= ]\([0-9][0-9]*\).*/\1/p' <<<"$cmd")"
  t="$(sed -n 's/.*--threads[= ]\([0-9][0-9]*\).*/\1/p' <<<"$cmd")"
  if [[ "$w" =~ ^[1-9][0-9]*$ && "$t" =~ ^[1-9][0-9]*$ ]]; then
    echo "$((w * t))"
  else
    echo "peringatan: workers/threads gunicorn oracle tidak terbaca; pool Karat $ORACLE_CONCURRENCY_DEFAULT" >&2
    echo "$ORACLE_CONCURRENCY_DEFAULT"
  fi
}

mode=karat
self_target=oracle
prev=
for a in "$@"; do
  case "$a" in
    --self-check) mode=self ;;
    --check) mode=check ;;
    --self-check-target=karat) self_target=karat ;;
  esac
  [ "$prev" = --self-check-target ] && self_target="$a"
  prev="$a"
done
# Karat dibutuhkan: oracle vs Karat, atau self-check Karat vs Karat.
need_karat=0
[ "$mode" = karat ] && need_karat=1
[ "$mode" = self ] && [ "$self_target" = karat ] && need_karat=1

cargo build -q -p karat-difftest
bin=target/debug/karat-difftest
[ "$mode" = check ] && exec "$bin" "$@"

oracle_running || { echo "oracle belum jalan: make oracle-up" >&2; exit 2; }
# M4-D21 a: kunci bersama oracle untuk sisa umur skrip (di dalam jendela sendiri tidak diambil). Proses `karat serve`
# tidak mewarisinya (start_karat); karat-difftest mengambil kuncinya sendiri.
oracle_lock_shared || exit 2
db="$(oracle_db_name)"
_check_db_name "$db"
export DIFFTEST_ORACLE_DB="mysql://root:${ORACLE_DB_ROOT_PASSWORD}@127.0.0.1:${ORACLE_DB_PORT}/$db"

karat_db="${DIFFTEST_DB:-karat_difftest}"
sites="${DIFFTEST_SITES_DIR:-var/sites-difftest}"
port="${DIFFTEST_PORT:-8022}"
restore_default=all
[ "$mode" = self ] && restore_default=0
restore="${DIFFTEST_RESTORE:-$restore_default}"
[ "$restore" = 1 ] && restore=all
export DIFFTEST_RESTORE="$restore"
case "$restore" in
  all)
    restore_oracle
    [ "$need_karat" = 1 ] && restore_karat_db "$karat_db" "$sites"
    ;;
  karat) [ "$need_karat" = 1 ] && restore_karat_db "$karat_db" "$sites" ;;
  0) ;;
  *) echo "DIFFTEST_RESTORE tidak dikenal: ${DIFFTEST_RESTORE}" >&2; exit 2 ;;
esac
# isolation: reset (H8): reset hanya bila sisinya dipulihkan run ini; DB pristine disiapkan sekali per snapshot.
if [ -z "${DIFFTEST_RESET:-}" ]; then
  case "$restore" in
    all) DIFFTEST_RESET=all ;;
    karat) DIFFTEST_RESET=karat ;;
    *) DIFFTEST_RESET=0 ;;
  esac
fi
export DIFFTEST_RESET
export DIFFTEST_PRISTINE_DB="${DIFFTEST_PRISTINE_DB:-karat_pristine}"
[ "$DIFFTEST_RESET" != 0 ] && ensure_pristine_db "$DIFFTEST_PRISTINE_DB"

# M4-D21 c: penjaga counter oracle hidup. Oracle disentuh run ini kecuali self-check Karat vs Karat; dipulihkan
# hanya bila DIFFTEST_RESTORE=all.
counter_snap=
cleanup() {
  stop_karat
  [ -z "$counter_snap" ] || rm -f "$counter_snap"
}
trap cleanup EXIT
if [ "$restore" != all ] && { [ "$mode" = karat ] || [ "$self_target" = oracle ]; }; then
  counter_snap="$(mktemp "${TMPDIR:-/tmp}/karat-difftest-counters.XXXXXX")"
  "$bin" counters --out "$counter_snap" || { echo "counter oracle tidak terbaca (M4-D21 c)" >&2; exit 2; }
fi
# check_counters: bandingkan counter oracle dengan rekaman awal; bergeser = rc 1.
check_counters() {
  [ -n "$counter_snap" ] || return 0
  "$bin" counters --compare "$counter_snap" && return 0
  echo "GAGAL: counter/seed oracle bergeser selama difftest tanpa pemulihan oracle (M4-D4 b, M4-D21 c, review G3 A-5)" >&2
  return 1
}
if [ "$need_karat" = 0 ]; then
  rc=0
  "$bin" "$@" || rc=$?
  check_counters || rc=1
  exit "$rc"
fi

# Oracle vs Karat (atau Karat vs Karat).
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
# K18: pool DB Karat = jumlah request serentak oracle, kecuali di-set pemanggil.
KARAT_DB_MAX_CONNECTIONS="${KARAT_DB_MAX_CONNECTIONS:-$(oracle_concurrency)}"
export KARAT_DB_MAX_CONNECTIONS
echo "pool DB Karat: $KARAT_DB_MAX_CONNECTIONS koneksi per site (K18)"
logdir=target/difftest
mkdir -p "$logdir"
# Port selain bawaan (agen paralel dengan port pribadi) mendapat log sendiri supaya tidak saling menimpa.
serve_log="$logdir/karat-serve.log"
[ "$port" != 8022 ] && serve_log="$logdir/karat-serve-$port.log"
start_karat "127.0.0.1:$port" "$sites" "$serve_log"
# H5 (M4-D3): atribusi baris `Karat M1:` log serve run ini ke langkah skenario.
case "${DIFFTEST_KARAT_LOG:-}" in
  0) unset DIFFTEST_KARAT_LOG ;;
  *) export DIFFTEST_KARAT_LOG="$serve_log" ;;
esac
rc=0
if ! wait_ping "http://127.0.0.1:$port" karat.localhost; then
  echo "--- ekor $serve_log" >&2
  tail -n 20 "$serve_log" >&2 || true
  # Tetap jalankan skenario: laporannya menunjukkan apa saja yang belum ada.
  rc=1
fi
karat_args=(--karat-url "http://127.0.0.1:$port" --karat-host karat.localhost --karat-sites "$sites")
# dbdiff penuh (H6) di dalam run skenario (K17): dengan --milestone tepat setelah kelompok skenario bergerbang,
# sebelum skenario di atas gerbang; tanpa --milestone setelah semua skenario.
full_args=()
[ "$mode" = karat ] && [ "${DIFFTEST_FULL_DBDIFF:-0}" = 1 ] && full_args=(--full-dbdiff)
"$bin" "${karat_args[@]}" "${full_args[@]}" "$@" || rc=$?
if [ "$mode" = karat ] && [ -n "${DIFFTEST_PARALLEL:-}" ]; then
  # Setelah dbdiff penuh: dokumen uji paralel tidak ikut dibandingkan, tetapi ikut uji bolak-balik.
  out="${DIFFTEST_PARALLEL_OUT:-/dev/null}"
  for v in $DIFFTEST_PARALLEL; do
    for t in oracle karat; do
      echo "--- parallel $v $t (H9)"
      if "$bin" parallel --target "$t" --variant "$v" --n "${DIFFTEST_PARALLEL_N:-50}" "${karat_args[@]}"; then
        printf '%s\t%s\tLULUS\n' "$v" "$t" >>"$out"
      else
        printf '%s\t%s\tGAGAL\n' "$v" "$t" >>"$out"
        # M3-D13 butir 3: hanya P1 bergerbang; P2-P4 dicatat.
        [ "$v" = p1 ] && rc=1
      fi
    done
  done
fi
stop_karat
check_counters || rc=1
exit "$rc"
