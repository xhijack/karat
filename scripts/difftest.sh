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
#   scripts/difftest.sh --ciopt-build          O2b: bangun binary Karat profil ciopt lalu tulis stamp (rev HEAD,
#                                              sha256 binary, detik build); dipanggil scripts/ci.sh di latar
#   scripts/difftest.sh --self-check --self-check-target karat [ARG...]
#                                              Karat vs Karat (uji harness tanpa oracle, mis. isolation: reset
#                                              dengan DIFFTEST_RESTORE=karat)
#
# ARG diteruskan ke karat-difftest, mis. `--only desk/login`, `--milestone M1`, `--dump DIR`.
# Env:
#   DIFFTEST_RESTORE       all: pulihkan DB oracle dan DB Karat (default oracle vs Karat), karat: hanya DB
#                          Karat, 0: tidak ada (default self-check). Tanpa pemulihan oracle, db_check dan
#                          list tanpa filter berbeda karena oracle hidup berisi data lain.
#   KARAT_NO_BUILD=1       pakai target/debug/karat yang ada (lihat scripts/harness.sh); dengan KARAT_CI_PROFILE=ciopt
#                          binary ciopt yang ada dipakai hanya bila segar menurut stamp (ciopt_stale_reason)
#   KARAT_CI_PROFILE       O2b (M5-D4, docs/m5/ci.md 7.3; G2-fix-c): profil Cargo binary `karat` sisi Karat. `dev`
#                          (bawaan): target/debug/karat. `ciopt`: ${CARGO_TARGET_DIR:-target}/ciopt/karat ([profile.ciopt]
#                          Cargo.toml: opt-level 2, debug-assertions dan overflow-checks tetap aktif), dibangun lewat
#                          `scripts/difftest.sh --ciopt-build` (scripts/ci.sh full menjalankannya di latar selama
#                          self-check). Binary basi ditolak exit 2: stamp karat.stamp tidak ada, rev stamp bukan HEAD,
#                          isi binary beda dengan stamp, berkas dep-info karat.d / manifest Cargo lebih baru dari stamp, atau
#                          isi/keberadaan rust-toolchain(.toml) dan .cargo/config(.toml) beda dengan saat build (E11)
#   KARAT_CIOPT_JOBS       jumlah job cargo `--ciopt-build` (bawaan CARGO_BUILD_JOBS, lalu 2; dijalankan nice -n 19)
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
#   DIFFTEST_LOG_BARRIER   O5 (K-M5-58, docs/difftest.md "Penghalang log H5 (O5)"): bawaan 1 = akhir skenario H5 lewat
#                          request penanda ke `karat serve` run ini (dinyalakan dengan KARAT_LOG_BARRIER=1) dan satu
#                          pembacaan antrean job Karat, pengganti jeda tetap END_PAUSE 200 ms; penanda yang tidak terbukti
#                          menggagalkan skenario bergerbang. 0 = jalan kembali END_PAUSE (`karat-difftest --log-barrier`)
#   DIFFTEST_SUMMARY_OUT   ringkasan TSV run (ok, gate, d4_lines, 5xx, durasi per direktori; dibaca scripts/ci.sh)
#   ORACLE_LOCK_WAIT       detik menunggu kunci bersama oracle bila jendela gerbang aktif (bawaan 600; 0 = gagal
#                          cepat "jendela oracle aktif"; scripts/harness.sh oracle_lock_shared)
#   DIFFTEST_TIMING_OUT    W7 (docs/m5/plan.md S3): baris `<langkah><TAB><detik><TAB><cara>` untuk restore-oracle dan
#                          restore-karat (cara dari RESTORE_METHOD yang diisi restore_oracle/restore_karat_db S2,
#                          bawaan `penuh`); dibaca scripts/ci.sh timing_history
#   DIFFTEST_ORACLE_KIND   `oe`: sisi oracle = oracle efemeral (scripts/oracle-sandbox.sh, M5-D18 h butir 2) dengan
#                          DIFFTEST_ORACLE_DB/_URL/_HOST/_REDIS/_FILES dari pemanggil (divalidasi karat-difftest). Tanpa
#                          kunci, pemulihan, dan penjaga counter oracle hidup; DIFFTEST_RESTORE=all hanya memulihkan DB
#                          Karat, reset skenario sisi OE oleh runner (DIFFTEST_RESET=all); pool Karat bawaan 4 (M5-D6)
#   KARAT_JOBS_BACKEND     M5-D9 g (S10): antrean job Karat, bawaan `redis` sejak commit peralihan S10 (`inline` = job
#                          sesudah commit di proses request, DEV-29); `redis` = antrean Redis + `karat worker` untuk DB dan
#                          direktori sites yang sama (ALLOW_KARAT_DEV=1), log worker ditambahkan ke log serve (O_APPEND,
#                          atribusi H5 `--karat-log`), karat-difftest menunggu `<db>|karat:jobs:*` idle (W5)
#   DIFFTEST_ORACLE_CACHE_CLEAR  K-M5-74 (G4-B, review G4 G4E-3): `0` melewati pembersih cache worker oracle sebelum
#                          self-check oracle dan oracle vs Karat (bawaan jalan bila oracle hidup dan jendela dipegang
#                          shell ini; di luar jendela dilewati dengan catatan, OE tidak). Pembersih:
#                          oracle/scripts/oracle_cache_clear.sh (`clear_global_cache` menyiarkan clear_persistent_cache
#                          ke semua worker gunicorn, jeda terukur, pelanggan pubsub per worker diperiksa; tanpa tulisan
#                          DB); waktunya baris W7 `oracle-cache` (DIFFTEST_TIMING_OUT)
#   DIFFTEST_SERIAL_SIDES  O4 (docs/m5/plan.md tahap S3b, docs/m5/ci.md 7.5): oracle vs Karat menjalankan request, login,
#                          reset, snapshot dbdiff, langkah realtime, dan logout kedua sisi serentak (bawaan); 1 = berurutan
#                          seperti sebelum O4 (jalan kembali; dibaca karat-difftest `--serial-sides`, mode tercatat
#                          `sides_mode` di DIFFTEST_SUMMARY_OUT). Self-check selalu berurutan
#
# Oracle hidup (M4-D21): run yang menyentuh oracle memegang kunci bersama /tmp/karat-oracle.lock (jendela gerbang
# memegang kunci eksklusif). Di luar jendela hanya skenario read/ dan www/ (pagar cakupan K-M5-8, M5-D21:
# `karat-difftest --fence-check`; contoh `scripts/difftest.sh --self-check --only read/`). Bila oracle TIDAK
# dipulihkan run ini (DIFFTEST_RESTORE=0 atau karat), counter oracle (`tabSeries`, `counter` Document Naming Rule,
# sequence autoincrement) dan ringkasan dokumen seed snapshot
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

# M5-D9 g (S10): `karat serve` dan `karat worker` menulis ke log yang sama dengan O_APPEND (`>>`), jadi baris log job
# worker ikut atribusi H5 (`--karat-log`, satu berkas) tanpa saling menimpa. Pola start_karat (scripts/harness.sh):
# kunci bersama oracle shell ini tidak diwarisi proses latar (M4-D21 a).
start_karat_appending() {
  local bind="$1" sites="$2" log="$3"
  (
    [ -z "$_ORACLE_SHARED_FD" ] || exec {_ORACLE_SHARED_FD}>&-
    # O5 (K-M5-58): KARAT_LOG_BARRIER=1 mengaktifkan request penanda penghalang log (`karat_http::log_barrier`).
    exec env KARAT_BIND="$bind" KARAT_SITES="$sites" KARAT_LOG_BARRIER=1 \
      KARAT_ASSETS="${KARAT_ASSETS:-var/assets}" KARAT_APPS="${KARAT_APPS:-var/apps}" \
      "$KARAT_BIN" serve
  ) >>"$log" 2>&1 &
  KARAT_PID=$!
  echo "karat serve pid $KARAT_PID bind $bind sites $sites (log $log)"
}
WORKER_PID=
# start_worker SITES LOG: `karat worker` semua site SITES (DB harness CI diizinkan: ALLOW_KARAT_DEV=1, M5-D9 f).
start_worker() {
  local sites="$1" log="$2"
  (
    [ -z "$_ORACLE_SHARED_FD" ] || exec {_ORACLE_SHARED_FD}>&-
    exec env KARAT_SITES="$sites" KARAT_APPS="${KARAT_APPS:-var/apps}" ALLOW_KARAT_DEV=1 \
      "$KARAT_BIN" worker
  ) >>"$log" 2>&1 &
  WORKER_PID=$!
  echo "karat worker pid $WORKER_PID sites $sites (log $log)"
}
stop_worker() {
  [ -n "$WORKER_PID" ] || return 0
  kill -TERM "$WORKER_PID" 2>/dev/null || true
  wait "$WORKER_PID" 2>/dev/null || true
  WORKER_PID=
}

# --- O2b: binary Karat profil ciopt (M5-D4, K-M5-38/K-M5-40, docs/m5/ci.md 7.3; G2-fix-c) -------------------------
# Stamp ${CARGO_TARGET_DIR:-target}/ciopt/karat.stamp ditulis sesudah build ciopt berhasil: `rev=<HEAD saat build
# mulai>`, `sha256=<isi binary>`, `secs=<detik build>`, `cfg=<sidik konfigurasi build saat build mulai>`
# (ciopt_cfg_sig, E11). Pemakai binary (KARAT_NO_BUILD=1) menolak binary yang tidak terbukti dibangun dari tree
# sekarang.
ciopt_dir() { printf '%s/ciopt\n' "${CARGO_TARGET_DIR:-target}"; }
# ciopt_cfg_sig [ROOT]: sidik berkas konfigurasi di ROOT yang mengubah hasil build tanpa tampak di dep-info maupun
# manifest (review G3 E11): pilihan toolchain rustup (`rust-toolchain.toml`, bentuk lama `rust-toolchain`) dan
# konfigurasi Cargo proyek (`.cargo/config.toml`, bentuk lama `.cargo/config`: rustflags, target, profil). Satu baris
# `<berkas>=<sha256 isi | ->` per berkas (`-` = tidak ada), dipisah spasi. Isi, bukan mtime, karena Cargo dan rustup
# membaca isi; keberadaan ikut tercatat (berkas baru atau terhapus).
ciopt_cfg_sig() {
  local root="${1:-.}" f out=() files=(rust-toolchain.toml rust-toolchain .cargo/config.toml .cargo/config)
  for f in "${files[@]}"; do
    if [ -f "$root/$f" ]; then
      out+=("$f=$(sha256sum <"$root/$f" | cut -d' ' -f1)")
    else
      out+=("$f=-")
    fi
  done
  printf '%s\n' "${out[*]}"
}
# ciopt_stale_reason DIR REV [ROOT]: kosong (status 0) bila DIR/karat segar untuk rev REV, selain itu satu baris alasan
# (status 1). Segar = binary dan stamp ada, rev stamp = REV, sha256 binary = stamp, sidik konfigurasi build stamp
# (`cfg=`, ciopt_cfg_sig ROOT) sama dengan sekarang, dan tidak ada berkas dep-info Cargo (DIR/karat.d baris pertama,
# sumber crate yang benar-benar dikompilasi) maupun manifest ROOT/Cargo.toml, Cargo.lock, crates/*/Cargo.toml yang lebih
# baru dari stamp atau hilang. Stamp tanpa `cfg=` (dibangun sebelum E11) basi. Diuji scripts/ci-parallel-test.sh kasus
# 10.
ciopt_stale_reason() {
  local dir="$1" rev="$2" root="${3:-.}" stamp srev ssha scfg cfg f deps=()
  stamp="$dir/karat.stamp"
  if [ ! -x "$dir/karat" ]; then echo "binary $dir/karat tidak ada"; return 1; fi
  if [ ! -f "$stamp" ]; then echo "stamp $stamp tidak ada (bangun lewat scripts/difftest.sh --ciopt-build)"; return 1; fi
  srev="$(sed -n 's/^rev=//p' "$stamp")"
  if [ -z "$rev" ] || [ "$srev" != "$rev" ]; then echo "stamp untuk rev ${srev:-?}, tree sekarang ${rev:-?}"; return 1; fi
  ssha="$(sed -n 's/^sha256=//p' "$stamp")"
  if [ "$(sha256sum <"$dir/karat" | cut -d' ' -f1)" != "$ssha" ]; then
    echo "isi binary $dir/karat berubah sesudah stamp"
    return 1
  fi
  if ! grep -q '^cfg=' "$stamp"; then
    echo "stamp $stamp tanpa sidik konfigurasi build cfg= (dibangun sebelum E11)"
    return 1
  fi
  scfg="$(sed -n 's/^cfg=//p' "$stamp")"
  cfg="$(ciopt_cfg_sig "$root")"
  if [ "$scfg" != "$cfg" ]; then
    echo "konfigurasi build (rust-toolchain, .cargo/config) berubah sesudah stamp: stamp '$scfg', sekarang '$cfg'"
    return 1
  fi
  if [ ! -f "$dir/karat.d" ]; then echo "dep-info $dir/karat.d tidak ada"; return 1; fi
  read -r -a deps < <(head -n 1 "$dir/karat.d" | sed 's/^[^:]*: *//')
  deps+=("$root/Cargo.toml" "$root/Cargo.lock")
  for f in "$root"/crates/*/Cargo.toml; do [ -e "$f" ] && deps+=("$f"); done
  for f in "${deps[@]}"; do
    if [ ! -e "$f" ]; then echo "berkas sumber $f hilang sesudah build"; return 1; fi
    if [ "$f" -nt "$stamp" ]; then echo "berkas sumber $f lebih baru dari stamp"; return 1; fi
  done
  return 0
}
# ciopt_build: `cargo build --profile ciopt -p karat-cli` (nice -n 19, KARAT_CIOPT_JOBS) lalu stamp. Rev dan sidik
# konfigurasi dicatat sebelum build supaya HEAD atau konfigurasi yang berganti selama build membuat stamp basi, bukan
# sebaliknya.
ciopt_build() {
  local dir rev cfg t0 secs
  dir="$(ciopt_dir)"
  rev="$(git rev-parse HEAD)"
  cfg="$(ciopt_cfg_sig .)"
  t0=$SECONDS
  rm -f "$dir/karat.stamp"
  nice -n 19 cargo build -q --profile ciopt -j "${KARAT_CIOPT_JOBS:-${CARGO_BUILD_JOBS:-2}}" -p karat-cli || return 1
  secs=$((SECONDS - t0))
  printf 'rev=%s\nsha256=%s\nsecs=%s\ncfg=%s\n' "$rev" "$(sha256sum <"$dir/karat" | cut -d' ' -f1)" "$secs" "$cfg" \
    >"$dir/karat.stamp.tmp"
  mv "$dir/karat.stamp.tmp" "$dir/karat.stamp"
  echo "ciopt: $dir/karat dibangun untuk $rev dalam ${secs}s"
}
# resolve_karat_bin: KARAT_BIN untuk serve dan worker run ini menurut KARAT_CI_PROFILE. dev: target/debug/karat
# (dibangun build_karat seperti sebelumnya). ciopt: dibangun di sini kecuali KARAT_NO_BUILD=1, lalu wajib segar.
KARAT_BIN=target/debug/karat
resolve_karat_bin() {
  local prof="${KARAT_CI_PROFILE:-dev}" dir why
  case "$prof" in
    dev) KARAT_BIN=target/debug/karat ;;
    ciopt)
      dir="$(ciopt_dir)"
      if [ "${KARAT_NO_BUILD:-0}" != 1 ]; then
        ciopt_build || { echo "difftest: build profil ciopt gagal" >&2; return 2; }
      fi
      if ! why="$(ciopt_stale_reason "$dir" "$(git rev-parse HEAD)")"; then
        echo "difftest: binary ciopt basi ditolak (O2b): $why" >&2
        return 2
      fi
      KARAT_BIN="$dir/karat"
      ;;
    *)
      echo "KARAT_CI_PROFILE tidak dikenal: '$prof' (dev, ciopt)" >&2
      return 2
      ;;
  esac
  echo "difftest: binary Karat $KARAT_BIN (profil $prof)"
}
if [ "${1:-}" = --ciopt-build ]; then
  ciopt_build
  exit
fi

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

if [ "${KARAT_NO_BUILD:-0}" != 1 ] || [ ! -x target/debug/karat-difftest ]; then
  cargo build -q -p karat-difftest
fi
bin="${DIFFTEST_BIN:-target/debug/karat-difftest}"
[ "$mode" = check ] && exec "$bin" "$@"
# K-M5-8, K-M5-14 (M5-D21): pagar cakupan oracle hidup sebelum kunci, pemulihan, penjaga counter, dan Karat. Skenario
# di bawah write/, desk/, auth/ (juga run tanpa --only) ditolak terhadap oracle hidup tanpa token jendela eksklusif
# (KARAT_ORACLE_WINDOW); read/ dan www/ boleh. karat-difftest menilai pilihan yang sama dengan run sebenarnya
# (`--fence-check`: tanpa kunci, tanpa request); OE (DIFFTEST_ORACLE_KIND=oe) dan Karat vs Karat tidak terkena.
"$bin" --fence-check "$@" || exit 2
# O2b: binary Karat dipilih (dan binary ciopt basi ditolak) sebelum kunci, pemulihan, dan Karat.
if [ "$need_karat" = 1 ]; then
  resolve_karat_bin || exit 2
fi

oe=0
[ "${DIFFTEST_ORACLE_KIND:-live}" = oe ] && oe=1
if [ "$oe" = 1 ]; then
  # M5-D18 h butir 2: OE milik tahap; variabel OE wajib dari pemanggil, karat-difftest menolak DB/Redis/port oracle hidup.
  for v in DIFFTEST_ORACLE_DB DIFFTEST_ORACLE_URL DIFFTEST_ORACLE_REDIS DIFFTEST_ORACLE_FILES; do
    [ -n "${!v:-}" ] || { echo "DIFFTEST_ORACLE_KIND=oe butuh $v" >&2; exit 2; }
  done
else
  oracle_running || { echo "oracle belum jalan: make oracle-up" >&2; exit 2; }
  # M4-D21 a: kunci bersama oracle untuk sisa umur skrip (di dalam jendela sendiri tidak diambil). Proses `karat
  # serve` tidak mewarisinya (start_karat); karat-difftest mengambil kuncinya sendiri.
  oracle_lock_shared || exit 2
  db="$(oracle_db_name)"
  _check_db_name "$db"
  export DIFFTEST_ORACLE_DB="mysql://root:${ORACLE_DB_ROOT_PASSWORD}@127.0.0.1:${ORACLE_DB_PORT}/$db"
fi
# W7: waktu langkah pemulihan ke DIFFTEST_TIMING_OUT (`<langkah><TAB><detik><TAB><cara>`).
now_s() { date +%s.%N; }
timing() {
  [ -n "${DIFFTEST_TIMING_OUT:-}" ] || return 0
  printf '%s\t%s\t%s\n' "$1" "$(awk -v a="$2" -v b="$(now_s)" 'BEGIN { printf "%.1f", b - a }')" "${3:-penuh}" \
    >>"$DIFFTEST_TIMING_OUT"
}

karat_db="${DIFFTEST_DB:-karat_difftest}"
sites="${DIFFTEST_SITES_DIR:-var/sites-difftest}"
port="${DIFFTEST_PORT:-8022}"
restore_default=all
[ "$mode" = self ] && restore_default=0
restore="${DIFFTEST_RESTORE:-$restore_default}"
[ "$restore" = 1 ] && restore=all
export DIFFTEST_RESTORE="$restore"
# restore_karat_timed: restore_karat_db dengan baris W7 restore-karat.
restore_karat_timed() {
  local t0
  t0="$(now_s)"
  RESTORE_METHOD=
  restore_karat_db "$karat_db" "$sites"
  timing restore-karat "$t0" "${RESTORE_METHOD:-penuh}"
}
case "$restore" in
  all)
    if [ "$oe" = 0 ]; then
      t0="$(now_s)"
      RESTORE_METHOD=
      restore_oracle
      timing restore-oracle "$t0" "${RESTORE_METHOD:-penuh}"
    fi
    [ "$need_karat" = 1 ] && restore_karat_timed
    ;;
  karat) [ "$need_karat" = 1 ] && restore_karat_timed ;;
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
  stop_worker
  stop_karat
  [ -z "$counter_snap" ] || rm -f "$counter_snap"
}
trap cleanup EXIT
if [ "$oe" = 0 ] && [ "$restore" != all ] && { [ "$mode" = karat ] || [ "$self_target" = oracle ]; }; then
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
# oracle_cache_step (K-M5-74, G4-B; review G4 G4E-3): `boot.telemetry_site_age` dan cache `@site_cache` lain hidup per
# worker gunicorn oracle sampai 12 jam, jadi worker yang hangat dari hari sebelumnya memberi nilai basi sesudah tengah
# malam. Sebelum self-check oracle dan oracle vs Karat, pembersih menyiarkan `clear_global_cache` ke semua worker (hanya
# di jendela oracle shell ini; `frappe.clear_cache()` dan `bench clear-cache` tidak menyiarkan). Penjaga tengah malam
# scripts/ci.sh memastikan self-check dan oracle vs Karat tidak melewati 00.00 WIB sesudah pembersihan.
oracle_cache_step() {
  local t0
  [ "$oe" = 0 ] || return 0
  [ "$mode" = karat ] || [ "$self_target" = oracle ] || return 0
  if [ "${DIFFTEST_ORACLE_CACHE_CLEAR:-1}" = 0 ]; then
    echo "difftest: DIFFTEST_ORACLE_CACHE_CLEAR=0: cache worker oracle TIDAK dibersihkan (K-M5-74)"
    return 0
  fi
  if ! inside_oracle_window; then
    echo "difftest: pembersih cache worker oracle dilewati: di luar jendela oracle (K-M5-74 hanya di jendela)"
    return 0
  fi
  t0="$(now_s)"
  oracle/scripts/oracle_cache_clear.sh --target live || {
    echo "GAGAL: pembersih cache worker oracle (K-M5-74, oracle/scripts/oracle_cache_clear.sh)" >&2
    return 1
  }
  timing oracle-cache "$t0" clear_global_cache
}
if [ "$need_karat" = 0 ]; then
  rc=0
  oracle_cache_step || exit 2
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
[ "${KARAT_CI_PROFILE:-dev}" = ciopt ] || build_karat
# K18: pool DB Karat = jumlah request serentak oracle, kecuali di-set pemanggil (OE: instans pribadi 4, M5-D6).
if [ "$oe" = 1 ]; then
  KARAT_DB_MAX_CONNECTIONS="${KARAT_DB_MAX_CONNECTIONS:-4}"
else
  KARAT_DB_MAX_CONNECTIONS="${KARAT_DB_MAX_CONNECTIONS:-$(oracle_concurrency)}"
fi
export KARAT_DB_MAX_CONNECTIONS
echo "pool DB Karat: $KARAT_DB_MAX_CONNECTIONS koneksi per site (K18)"
logdir=target/difftest
mkdir -p "$logdir"
# Port selain bawaan (agen paralel dengan port pribadi) mendapat log sendiri supaya tidak saling menimpa.
serve_log="$logdir/karat-serve.log"
[ "$port" != 8022 ] && serve_log="$logdir/karat-serve-$port.log"
# M5-D9 g (S10): backend antrean Karat run ini (diekspor ke karat serve, karat worker, dan karat-difftest W5).
export KARAT_JOBS_BACKEND="${KARAT_JOBS_BACKEND:-redis}"
: >"$serve_log"
start_karat_appending "127.0.0.1:$port" "$sites" "$serve_log"
[ "$KARAT_JOBS_BACKEND" != redis ] || start_worker "$sites" "$serve_log"
# H5 (M4-D3): atribusi baris `Karat M1:` log serve run ini ke langkah skenario.
case "${DIFFTEST_KARAT_LOG:-}" in
  0) unset DIFFTEST_KARAT_LOG ;;
  *) export DIFFTEST_KARAT_LOG="$serve_log" ;;
esac
# O5 (K-M5-58): akhir skenario H5 lewat penghalang log, bukan jeda END_PAUSE (`karat serve` di atas
# ber-KARAT_LOG_BARRIER=1).
export DIFFTEST_LOG_BARRIER="${DIFFTEST_LOG_BARRIER:-1}"
[ "$DIFFTEST_LOG_BARRIER" = 1 ] ||
  echo "difftest: DIFFTEST_LOG_BARRIER=$DIFFTEST_LOG_BARRIER (O5: akhir skenario H5 memakai jeda END_PAUSE 200 ms)"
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
# O4 (S3b): jalan kembali berurutan terlihat di log tahap (karat-difftest mencetak mode sisinya sendiri).
if [ "$mode" = karat ] && [ -n "${DIFFTEST_SERIAL_SIDES:-}" ]; then
  export DIFFTEST_SERIAL_SIDES
  echo "difftest: DIFFTEST_SERIAL_SIDES=$DIFFTEST_SERIAL_SIDES (O4: 1 = sisi oracle dan Karat berurutan)"
fi
oracle_cache_step || exit 2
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
stop_worker
stop_karat
check_counters || rc=1
exit "$rc"
