#!/usr/bin/env bash
# Uji runner tahap scripts/ci.sh untuk K-G2-10 (e2e-karat paralel dengan difftest), K-G3-6 (e2e-oracle paralel dengan
# rust), review G3 E-2 (process group tahap dan sinyal), dan difftest_bin (catatan review G1 bagian 6, B8). Tanpa
# oracle, Karat, cargo, atau Playwright: fungsi runner (report_stage, run_stage, pair_of, prepare_pair, pair_stage,
# run_pair, run_stages, start_group, wait_group, group_alive, kill_groups, close_window, install_traps, writes_oracle,
# difftest_bin, stage_watchdog) diambil apa adanya dari scripts/ci.sh lalu dijalankan di direktori sementara dengan
# tahap tiruan (bg_limit tiruan: FAKE_BG_LIMIT / FAKE_BG_LIMIT_<tahap>, bawaan 600 dtk; bg_limit asli di kasus 13).
#  1. difftest + e2e-karat berjalan bersamaan (durasi dinding < jumlah keduanya), log masing-masing terpisah, satu
#     baris history.tsv per tahap, KARAT_NO_BUILD=1 untuk keduanya dan E2E_KARAT_FORCE=0 serta ALLOW_KARAT_DEV=1 (G3)
#     untuk e2e-karat.
#  2. Kegagalan salah satu tahap (atau persiapan e2e-karat) menggagalkan CI dan tidak menular ke status tahap lain.
#  3. CI_SERIAL=1 dan urutan selain `difftest e2e-karat` berjalan serial.
#  4. difftest_bin dalam konteks `||` gagal bila build gagal, tanpa menjalankan biner lama.
#  5. K-G3-6: rust + e2e-oracle berjalan bersamaan dengan log dan status terpisah; kegagalan salah satunya
#     menggagalkan CI tanpa menular; CI_SERIAL=1 serial; `full` memasangkan rust/e2e-oracle dan difftest/e2e-karat.
#  6. Review G3 E-2: `kill -TERM <pid ci.sh>` saat tahap latar depan dan latar belakang berjalan menghentikan seluruh
#     process group keduanya (cucu ber-penanda hilang dalam ±3 detik, trap EXIT skrip anak berjalan), juga untuk satu
#     tahap latar depan saja; ci.sh keluar 143.
#  7. Gerbang M4 (S18, H8; review G4 C-2): bawaan M5 (S26b); apply_milestone_env menghapus KARAT_STUB_REPORT dan
#     DIFFTEST_KARAT_LOG yang terwaris di gerbang >= M4 dan menolak KARAT_CI_DB_TESTS=0 tanpa
#     KARAT_CI_ALLOW_NO_DB_TESTS=1; difftest_history mengambil mode H5 dari keadaan run (`d4_mode` ringkasan, atau baris
#     `log Karat:` di log tahap) dan gagal di gerbang >= M4 bila H5 mati, ringkasan hilang, atau gerbang ringkasan lain.
#  8. M5 (docs/m5/plan.md tahap S3): O8 satu tahap depan + N tahap latar (`difftest e2e-karat backup-rt` bertiga
#     serentak, log dan status terpisah, kegagalan tidak menular, hanya tahap yang langsung mengikuti dengan urutan
#     pair_of yang dipasangkan); O7 persiapan e2e-karat tanpa FORCE dan baris `prepare:e2e-karat`; W7 timing_history
#     dan jobs_history; finalize_oracle memanggil oracle_dirty_clear hanya bila semua langkah akhir lulus (M5-D5 k).
#  9. M5 tahap S3b (docs/m5/plan.md bagian 3.2 S3b, M5-D4 O4/O8, K-M5-23): tahap latar rust-db berpasangan dengan
#     difftest dan e2e-karat; tahap latar mencatat durasinya sendiri `latar:<tahap>` (juga saat gagal); G1B-5
#     check_roundtrip_base menolak ROUNDTRIP_SCHEMA_BASE dari env tanpa izin dan roundtrip_base_history mencatatnya;
#     sides_history mencatat mode sisi O4 dari ringkasan; heavy_test_plan, rust_cargo_test, dan stage_rust-db dengan
#     `cargo` tiruan (uji berat ditunda hanya bila rust-db ikut run, tanpa uji yang terlewat; rencana yang tidak setara
#     ditolak).
# 10. M5 tahap G2-fix-c (O2b, M5-D4, K-M5-38/K-M5-40): ci_profile_init (bawaan ciopt untuk `full`, dev selain itu,
#     nilai lain ditolak, KARAT_CI_PROFILE dihapus dari env); ciopt_stale_reason dari scripts/difftest.sh menolak
#     binary basi (stamp hilang, rev lain, isi binary berubah, sumber atau manifest lebih baru dari stamp, dep-info atau
#     sumber hilang; G3-fix-h E11: stamp tanpa sidik cfg=, isi rust-toolchain.toml berubah atau terhapus,
#     .cargo/config.toml atau .cargo/config baru) dan menerima binary segar (juga rust-toolchain.toml yang hanya
#     di-touch); stage_difftest (dengan difftest.sh tiruan) membangun ciopt serentak
#     dengan self-check, menjalankan oracle vs Karat dengan KARAT_CI_PROFILE=ciopt sesudah build selesai, mencatat
#     `difftest:profil`, gagal bila build gagal, dan tanpa build untuk profil dev.
# 11. M5 tahap S22 (docs/m5/plan.md bagian 3.2 S22, O8): stage_backup-rt asli dari scripts/ci.sh (dengan
#     scripts/acceptance5.sh tiruan) di `difftest e2e-karat backup-rt rust-db` dengan tahap latar lain berjalan serentak
#     dan berbeban CPU tiruan (FAKE_LOAD): `--ci`, KARAT_NO_BUILD=1, A5_LOG_DIR di $logdir/a5, stdin /dev/null, baris
#     `acceptance:5` dari log tahap lewat scripts/ci-acceptance-map.tsv, kegagalan tidak menular, prepare_pair backup-rt
#     membangun kedua biner. CI_PARALLEL_A5_REAL=1 menjalankan scripts/acceptance5.sh asli sebagai gantinya (bukti
#     syarat selesai S22; dengan A5_STAGE/A5_DB/A5_*_PORT tahap, tanpa itu port dan DB CI `--ci`), hanya kasus 11.
# 12. G4-fix-h (K-M5-74, K-M5-77, K-M5-73 b): midnight_guard asli dengan jam palsu dan ci-stats.py asli (lolos, harus
#     diulang, override, nilai salah), kerangka tolak-mulai/total `harus diulang`/`tidak-sah` ci.sh, stage_difftest
#     dengan penjaga tiruan (status 75, baris `harus diulang`, baris `difftest:offset`), G4A-5 stage_e2e-karat tanpa
#     JSON di gerbang M5 gagal (M4 tetap), isolasi di `difftest:rincian`, dan oracle_cache_step scripts/difftest.sh.
# 13. G4-fix-h gelombang 5b (K-M5-82 c; handoff-wave4 13.14 butir 6): tahap latar yang lewat batas waktu (macet, juga
#     yang menangkap SIGTERM lalu keluar 0, atau mengabaikan SIGTERM) dimatikan beserta process group-nya, dicatat
#     `GAGAL batas-waktu` (baris tahap dan `latar:`), dan run tidak menunggunya; tahap latar yang selesai sebelum batas
#     (juga yang sudah selesai tetapi belum di-reap) tidak tersentuh dan penjaganya tidak menahan run; bg_limit asli
#     dengan ci-stats.py asli; DIFFTEST_ORACLE_CACHE_CLEAR=0 dicatat `pembersih:oracle-cache override` dan total run
#     `tidak-sah` (ekor ci.sh asli).
# Pemakaian: scripts/ci-parallel-test.sh (exit 0 = lulus).
set -euo pipefail
cd "$(dirname "$0")/.."
# Uji ini dijalankan tahap `rust` scripts/ci.sh; `CI_SERIAL=1 scripts/ci.sh full` (run pembanding serial K-G2-10)
# mewariskan CI_SERIAL ke sini dan membuat kasus paralel berjalan serial (temuan G3). Kasus 3 mengaturnya sendiri.
unset CI_SERIAL
tmp="$(mktemp -d "${TMPDIR:-/tmp}/ci-parallel-test.XXXXXX")"
trap 'rm -rf "$tmp"' EXIT
pass=0
fail=0
check() {
  if [ "$2" = "$3" ]; then
    pass=$((pass + 1))
  else
    fail=$((fail + 1))
    echo "GAGAL: $1: dapat [$2], harap [$3]" >&2
  fi
}

fn="$(sed -n '/^writes_oracle() {/p; /^group_alive() {/p; /^history_line() {/p; /^report_stage() {/,/^}/p; /^run_stage() {/,/^}/p;
  /^pair_of() {/,/^}/p; /^prepare_pair() {/,/^}/p; /^timed_pair_stage() {/,/^}/p; /^pair_stage() {/,/^}/p;
  /^run_pair() {/,/^}/p;
  /^run_stages() {/,/^}/p; /^difftest_bin() {/,/^}/p; /^start_group() {/,/^}/p; /^wait_group() {/,/^}/p;
  /^kill_groups() {/,/^}/p; /^close_window() {/,/^}/p; /^install_traps() {/,/^}/p;
  /^stage_watchdog() {/,/^}/p' scripts/ci.sh)"
for f in writes_oracle group_alive history_line report_stage run_stage pair_of prepare_pair timed_pair_stage pair_stage \
  run_pair run_stages \
  difftest_bin start_group wait_group kill_groups close_window install_traps stage_watchdog; do
  grep -q "^$f() {" <<<"$fn" || { echo "$f tidak ditemukan di scripts/ci.sh" >&2; exit 1; }
done

# run_ci DIR TAHAP...: jalankan run_stages dengan tahap tiruan di DIR; cetak `failed` dan durasi dinding (detik).
# Env tiruan: FAKE_SLEEP (detik per tahap; FAKE_SLEEP_<tahap> menimpanya), FAKE_RC_<tahap> (kode keluar), FAKE_PREP_RC
# (kode keluar persiapan), FAKE_BG_LIMIT / FAKE_BG_LIMIT_<tahap> (batas waktu tahap latar, bawaan 600 dtk).
run_ci() {
  local dir="$1"
  shift
  mkdir -p "$dir/target/ci"
  (
    cd "$dir"
    eval "$fn"
    stamp=T rev=R logdir="$dir/target/ci"
    failed=0 oracle_dirty=0
    stage_groups=()
    : >target/ci/history.tsv
    ensure_karat_redis() { :; }
    cargo() { :; }
    bg_limit() {
      local v="FAKE_BG_LIMIT_${1//-/_}"
      printf '%s\ttiruan %s\n' "${!v:-${FAKE_BG_LIMIT:-600}}" "$1"
    }
    stage_fake() {
      local name="$1" rc_var="FAKE_RC_${1//-/_}" sleep_var="FAKE_SLEEP_${1//-/_}"
      echo "mulai $name KARAT_NO_BUILD=${KARAT_NO_BUILD:-} E2E_KARAT_FORCE=${E2E_KARAT_FORCE:-} ALLOW_KARAT_DEV=${ALLOW_KARAT_DEV:-}"
      date +%s.%N >"$logdir/$name.start"
      if [ "${FAKE_LOAD:-0}" = 1 ]; then
        # Beban tiruan (kasus 11): dua inti sibuk selama FAKE_SLEEP detik.
        timeout "${FAKE_SLEEP:-1}" sh -c 'while :; do :; done' &
        timeout "${FAKE_SLEEP:-1}" sh -c 'while :; do :; done' &
        wait
      else
        sleep "${!sleep_var:-${FAKE_SLEEP:-1}}"
      fi
      date +%s.%N >"$logdir/$name.end"
      echo "selesai $name"
      return "${!rc_var:-0}"
    }
    stage_difftest() { stage_fake difftest; }
    stage_e2e-karat() { stage_fake e2e-karat; }
    stage_rust() { stage_fake rust; }
    stage_e2e-oracle() { stage_fake e2e-oracle; }
    stage_oracle() { stage_fake oracle; }
    stage_audit() { stage_fake audit; }
    stage_backup-rt() { stage_fake backup-rt; }
    stage_rust-db() { stage_fake rust-db; }
    # Kasus 11: fungsi asli scripts/ci.sh (stage_backup-rt, acceptance_history) menimpa tiruan di atas.
    [ -z "${RUN_CI_EXTRA:-}" ] || eval "$RUN_CI_EXTRA"
    # prepare_pair asli memanggil ensure_karat_redis, cargo, dan karat-env.sh: diganti karat-env.sh tiruan.
    mkdir -p scripts
    printf '#!/usr/bin/env bash\necho "karat-env FORCE=$FORCE KARAT_DB=$KARAT_DB"\nexit "${FAKE_PREP_RC:-0}"\n' \
      >scripts/karat-env.sh
    chmod +x scripts/karat-env.sh
    t0="$(date +%s.%N)"
    run_stages "$@" >"$dir/out.txt" 2>&1
    t1="$(date +%s.%N)"
    echo "$failed $(awk -v a="$t0" -v b="$t1" 'BEGIN { printf "%d", b - a }')"
  )
}
# Baris `prepare:` (W7) diperiksa terpisah di kasus 8, baris `latar:` (durasi tahap latar, S3b) di kasus 9.
hist() { cut -f3,4 "$1/target/ci/history.tsv" | grep -v '^prepare:\|^latar:' | tr '\t\n' ': ' | sed 's/ $//'; }
overlap() {
  # 1 bila kedua tahap tumpang tindih waktunya.
  awk -v s1="$(cat "$1/target/ci/$2.start")" -v e1="$(cat "$1/target/ci/$2.end")" \
    -v s2="$(cat "$1/target/ci/$3.start")" -v e2="$(cat "$1/target/ci/$3.end")" \
    'BEGIN { print (s1 < e2 && s2 < e1) ? 1 : 0 }'
}

# --- 1. Paralel, keduanya lulus ---------------------------------------------------------------------------------
d="$tmp/1"
read -r f dur < <(FAKE_SLEEP=2 run_ci "$d" difftest e2e-karat)
check "1 failed" "$f" 0
check "1 tumpang tindih" "$(overlap "$d" difftest e2e-karat)" 1
check "1 durasi dinding < 4 dtk" "$([ "$dur" -lt 4 ] && echo ya || echo "tidak ($dur)")" ya
check "1 history" "$(hist "$d")" "difftest:ok e2e-karat:ok"
check "1 log difftest hanya difftest" "$(grep -c 'e2e-karat\|karat-env' "$d/target/ci/difftest.log" || true)" 0
check "1 log e2e-karat: persiapan (O7 tanpa FORCE) lalu tahap" "$(grep -o '^karat-env FORCE=0 KARAT_DB=karat_dev\|^selesai e2e-karat' \
  "$d/target/ci/e2e-karat.log" | tr '\n' '|')" "karat-env FORCE=0 KARAT_DB=karat_dev|selesai e2e-karat|"
check "1 env e2e-karat" "$(grep '^mulai' "$d/target/ci/e2e-karat.log")" \
  "mulai e2e-karat KARAT_NO_BUILD=1 E2E_KARAT_FORCE=0 ALLOW_KARAT_DEV=1"
check "1 env difftest" "$(grep '^mulai' "$d/target/ci/difftest.log")" \
  "mulai difftest KARAT_NO_BUILD=1 E2E_KARAT_FORCE= ALLOW_KARAT_DEV="

# --- 2. Kegagalan salah satu tahap -----------------------------------------------------------------------------
d="$tmp/2a"
read -r f _ < <(FAKE_RC_e2e_karat=3 run_ci "$d" difftest e2e-karat)
check "2a failed (e2e-karat gagal)" "$f" 1
check "2a history" "$(hist "$d")" "difftest:ok e2e-karat:GAGAL"
d="$tmp/2b"
read -r f _ < <(FAKE_RC_difftest=1 run_ci "$d" difftest e2e-karat)
check "2b failed (difftest gagal)" "$f" 1
check "2b history" "$(hist "$d")" "difftest:GAGAL e2e-karat:ok"
d="$tmp/2c"
read -r f _ < <(FAKE_PREP_RC=1 run_ci "$d" difftest e2e-karat)
check "2c failed (persiapan gagal)" "$f" 1
check "2c history" "$(hist "$d")" "difftest:ok e2e-karat:GAGAL"
check "2c e2e-karat tidak dijalankan" "$([ -e "$d/target/ci/e2e-karat.start" ] && echo jalan || echo tidak)" tidak
d="$tmp/2d"
read -r f _ < <(FAKE_RC_difftest=1 FAKE_RC_e2e_karat=2 run_ci "$d" difftest e2e-karat)
check "2d failed (keduanya gagal)" "$f" 1
check "2d history" "$(hist "$d")" "difftest:GAGAL e2e-karat:GAGAL"

# --- 3. Serial ---------------------------------------------------------------------------------------------------
d="$tmp/3a"
read -r f _ < <(CI_SERIAL=1 run_ci "$d" difftest e2e-karat)
check "3a CI_SERIAL failed" "$f" 0
check "3a CI_SERIAL tidak tumpang tindih" "$(overlap "$d" difftest e2e-karat)" 0
check "3a CI_SERIAL tanpa persiapan dan env paralel" "$(grep -c 'karat-env\|KARAT_NO_BUILD=1' "$d/target/ci/e2e-karat.log" \
  || true)" 0
d="$tmp/3b"
read -r f _ < <(run_ci "$d" e2e-karat rust difftest)
check "3b urutan lain serial" "$(overlap "$d" difftest e2e-karat)" 0
check "3b history" "$(hist "$d")" "e2e-karat:ok rust:ok difftest:ok"

# --- 4. difftest_bin: build gagal dalam konteks || -----------------------------------------------------------------
d="$tmp/4"
mkdir -p "$d/target/debug" "$d/bin"
printf '#!/usr/bin/env bash\necho dijalankan >"%s/ran"\n' "$d" >"$d/target/debug/karat-difftest"
chmod +x "$d/target/debug/karat-difftest"
printf '#!/usr/bin/env bash\nexit "${FAKE_CARGO_RC:-0}"\n' >"$d/bin/cargo"
chmod +x "$d/bin/cargo"
r="$(
  cd "$d"
  eval "$fn"
  PATH="$d/bin:$PATH"
  set -e
  rc=0
  FAKE_CARGO_RC=101 difftest_bin counters 2>/dev/null || rc=$?
  echo "$rc $([ -e "$d/ran" ] && echo jalan || echo tidak)"
)"
check "4 build gagal" "$r" "1 tidak"
r="$(
  cd "$d"
  eval "$fn"
  PATH="$d/bin:$PATH"
  rc=0
  difftest_bin counters || rc=$?
  echo "$rc $([ -e "$d/ran" ] && echo jalan || echo tidak)"
)"
check "4 build lulus" "$r" "0 jalan"

# --- 5. K-G3-6: e2e-oracle paralel dengan rust ------------------------------------------------------------------------
d="$tmp/5"
read -r f dur < <(FAKE_SLEEP=2 run_ci "$d" rust e2e-oracle)
check "5 failed" "$f" 0
check "5 tumpang tindih" "$(overlap "$d" rust e2e-oracle)" 1
check "5 durasi dinding < 4 dtk" "$([ "$dur" -lt 4 ] && echo ya || echo "tidak ($dur)")" ya
check "5 history" "$(hist "$d")" "rust:ok e2e-oracle:ok"
check "5 log rust hanya rust" "$(grep -c 'e2e-oracle\|karat-env' "$d/target/ci/rust.log" || true)" 0
check "5 log e2e-oracle tanpa persiapan e2e-karat" "$(grep -c 'karat-env\|rust' "$d/target/ci/e2e-oracle.log" || true)" 0
check "5 env e2e-oracle" "$(grep '^mulai' "$d/target/ci/e2e-oracle.log")" \
  "mulai e2e-oracle KARAT_NO_BUILD= E2E_KARAT_FORCE= ALLOW_KARAT_DEV="
check "5 env rust" "$(grep '^mulai' "$d/target/ci/rust.log")" "mulai rust KARAT_NO_BUILD= E2E_KARAT_FORCE= ALLOW_KARAT_DEV="
d="$tmp/5a"
read -r f _ < <(FAKE_RC_e2e_oracle=4 run_ci "$d" rust e2e-oracle)
check "5a failed (e2e-oracle gagal)" "$f" 1
check "5a history" "$(hist "$d")" "rust:ok e2e-oracle:GAGAL"
d="$tmp/5b"
read -r f _ < <(FAKE_RC_rust=1 run_ci "$d" rust e2e-oracle)
check "5b failed (rust gagal)" "$f" 1
check "5b history" "$(hist "$d")" "rust:GAGAL e2e-oracle:ok"
d="$tmp/5c"
read -r f _ < <(FAKE_RC_rust=1 FAKE_RC_e2e_oracle=2 run_ci "$d" rust e2e-oracle)
check "5c failed (keduanya gagal)" "$f" 1
check "5c history" "$(hist "$d")" "rust:GAGAL e2e-oracle:GAGAL"
d="$tmp/5d"
read -r f _ < <(CI_SERIAL=1 run_ci "$d" rust e2e-oracle)
check "5d CI_SERIAL failed" "$f" 0
check "5d CI_SERIAL tidak tumpang tindih" "$(overlap "$d" rust e2e-oracle)" 0
d="$tmp/5e"
read -r f _ < <(run_ci "$d" e2e-oracle rust)
check "5e urutan terbalik serial" "$(overlap "$d" rust e2e-oracle)" 0
# Urutan `full` di ci.sh (dibaca apa adanya) memasangkan kedua pasangan.
full="$(sed -n 's/^\[ "\${stages\[\*\]}" = full \] && stages=(\(.*\))$/\1/p' scripts/ci.sh)"
check "5f urutan full" "$full" "oracle rust e2e-oracle audit difftest e2e-karat backup-rt rust-db"
d="$tmp/5f"
# shellcheck disable=SC2086
read -r f _ < <(run_ci "$d" $full)
check "5f full failed" "$f" 0
check "5f full history" "$(hist "$d")" \
  "oracle:ok rust:ok e2e-oracle:ok audit:ok difftest:ok e2e-karat:ok backup-rt:ok rust-db:ok"
check "5f full rust || e2e-oracle" "$(overlap "$d" rust e2e-oracle)" 1
check "5f full difftest || e2e-karat" "$(overlap "$d" difftest e2e-karat)" 1
check "5f full difftest || rust-db (O8, S3b)" "$(overlap "$d" difftest rust-db)" 1
check "5f full difftest || backup-rt (O8, S22)" "$(overlap "$d" difftest backup-rt)" 1
check "5f full audit sesudah e2e-oracle" "$(overlap "$d" audit e2e-oracle)" 0

# --- 8. M5: O8 tiga tahap, O7, W7 ---------------------------------------------------------------------------------
d="$tmp/8a"
read -r f dur < <(FAKE_SLEEP=2 run_ci "$d" difftest e2e-karat backup-rt)
check "8a failed" "$f" 0
check "8a difftest || e2e-karat" "$(overlap "$d" difftest e2e-karat)" 1
check "8a difftest || backup-rt" "$(overlap "$d" difftest backup-rt)" 1
check "8a e2e-karat || backup-rt" "$(overlap "$d" e2e-karat backup-rt)" 1
check "8a durasi dinding < 5 dtk" "$([ "$dur" -lt 5 ] && echo ya || echo "tidak ($dur)")" ya
check "8a history" "$(hist "$d")" "difftest:ok e2e-karat:ok backup-rt:ok"
check "8a baris prepare:e2e-karat" "$(cut -f3,4 "$d/target/ci/history.tsv" | grep -c '^prepare:e2e-karat	ok$')" 1
check "8a log backup-rt terpisah" "$(grep -c 'difftest\|e2e-karat' "$d/target/ci/backup-rt.log" || true)" 0
d="$tmp/8b"
read -r f _ < <(FAKE_RC_backup_rt=4 run_ci "$d" difftest e2e-karat backup-rt)
check "8b backup-rt gagal" "$f" 1
check "8b tidak menular" "$(hist "$d")" "difftest:ok e2e-karat:ok backup-rt:GAGAL"
d="$tmp/8c"
read -r f _ < <(FAKE_PREP_RC=1 run_ci "$d" difftest e2e-karat backup-rt)
check "8c persiapan e2e-karat gagal: backup-rt tetap jalan" "$(hist "$d")" "difftest:ok e2e-karat:GAGAL backup-rt:ok"
check "8c baris prepare GAGAL" "$(cut -f3,4 "$d/target/ci/history.tsv" | grep -c '^prepare:e2e-karat	GAGAL$')" 1
d="$tmp/8d"
read -r f _ < <(FAKE_SLEEP=1 run_ci "$d" difftest backup-rt)
check "8d difftest + backup-rt saja berpasangan" "$(overlap "$d" difftest backup-rt)" 1
d="$tmp/8e"
read -r f _ < <(FAKE_SLEEP=1 run_ci "$d" difftest backup-rt e2e-karat)
check "8e urutan beda pair_of: e2e-karat serial" "$(overlap "$d" difftest e2e-karat)" 0
check "8e backup-rt tetap berpasangan" "$(overlap "$d" difftest backup-rt)" 1
d="$tmp/8f"
read -r f _ < <(CI_SERIAL=1 FAKE_SLEEP=1 run_ci "$d" difftest e2e-karat backup-rt)
check "8f CI_SERIAL serial" "$(overlap "$d" difftest backup-rt)$(overlap "$d" difftest e2e-karat)" 00
# W7: timing_history dan jobs_history.
wfn="$(sed -n '/^summary_get() {/p; /^timing_history() {/,/^}/p; /^jobs_history() {/,/^}/p' scripts/ci.sh)"
for f in summary_get timing_history jobs_history; do
  grep -q "^$f() {" <<<"$wfn" || { echo "$f tidak ditemukan di scripts/ci.sh" >&2; exit 1; }
done
w7() {
  (
    eval "$wfn"
    h="$tmp/8-history.tsv"
    : >"$h"
    history_line() { printf '%s\t%s\t%s\n' "$1" "$2" "${3:-}" >>"$h"; }
    printf 'restore-oracle\t12.5\treset\nrestore-karat\t3.0\tcadangan\n' >"$tmp/8-timing.tsv"
    printf 'ok\t1\njobs_wait_count\t42\njobs_wait_seconds\t9.5\njobs_memo_hits\t17\njobs_fallback_reads\t0\n' \
      >"$tmp/8-sum.tsv"
    printf 'reset_count\t70\nreset_seconds\t30.2\nend_pause_seconds\t107.6\nfull_dbdiff_seconds\t20.1\nproperty_seconds\t35.0\n' \
      >>"$tmp/8-sum.tsv"
    printf 'myisam_mode\treport\nmyisam_report_scenarios\t2\nmyisam_report_lines\t5\n' >>"$tmp/8-sum.tsv"
    timing_history "$tmp/8-timing.tsv" self-check
    timing_history "$tmp/8-tidak-ada.tsv" self-check
    jobs_history "$tmp/8-sum.tsv" oracle-vs-karat
    jobs_history "$tmp/8-tidak-ada.tsv" oracle-vs-karat
    tr '\t\n' ':|' <"$h"
  )
}
check "8g W7 history" "$(w7)" \
  "difftest:restore-oracle:reset self-check:12.5s|difftest:restore-karat:cadangan self-check:3.0s|difftest:jobs-wait:oracle-vs-karat 42 tunggu, memo 17, probe lama 0:9.5s|difftest:myisam:report oracle-vs-karat 2 skenario, 5 baris laporan:|difftest:rincian:oracle-vs-karat reset=70x/30.2s end_pause=107.6s full_dbdiff=20.1s property=35.0s:|"
# K-M5-61 e (G4): kunci penghalang log O5 (log_barrier_*, G3-fix-h) ikut baris difftest:rincian bila ada di ringkasan.
w7_barrier() {
  (
    eval "$wfn"
    h="$tmp/8h-history.tsv"
    : >"$h"
    history_line() { printf '%s\t%s\n' "$1" "$2" >>"$h"; }
    printf 'jobs_wait_count\t0\njobs_wait_seconds\t0.0\njobs_memo_hits\t0\njobs_fallback_reads\t0\n' >"$tmp/8h-sum.tsv"
    printf 'reset_count\t3\nreset_seconds\t1.5\nend_pause_seconds\t4.0\nfull_dbdiff_seconds\t0.0\nproperty_seconds\t0.0\n' \
      >>"$tmp/8h-sum.tsv"
    printf 'log_barrier_count\t538\nlog_barrier_seconds\t12.3\nlog_barrier_failures\t0\n' >>"$tmp/8h-sum.tsv"
    jobs_history "$tmp/8h-sum.tsv" self-check
    grep difftest:rincian "$h" | tr '\t\n' ':|'
  )
}
check "8h W7 log_barrier" "$(w7_barrier)" \
  "difftest:rincian:self-check reset=3x/1.5s end_pause=4.0s full_dbdiff=0.0s property=0.0s log_barrier=538x/12.3s/0gagal|"
# Handoff-wave2 bagian 9 butir 6 (G2-fix-c): baris difftest:myisam menyebut mode W4. Mode gate (bawaan sejak S9) tidak
# lagi tertulis "laporan"; ringkasan lama tanpa kunci myisam_mode ditandai `?`.
myisam_mode_case() {
  (
    eval "$wfn"
    h="$tmp/8m-history.tsv"
    : >"$h"
    history_line() { printf '%s\t%s\n' "$1" "$2" >>"$h"; }
    printf 'jobs_wait_count\t0\njobs_wait_seconds\t0.0\njobs_memo_hits\t0\njobs_fallback_reads\t0\n' >"$tmp/8m-gate.tsv"
    cp "$tmp/8m-gate.tsv" "$tmp/8m-lama.tsv"
    printf 'myisam_mode\tgate\nmyisam_report_scenarios\t0\nmyisam_report_lines\t0\n' >>"$tmp/8m-gate.tsv"
    printf 'myisam_report_scenarios\t0\nmyisam_report_lines\t0\n' >>"$tmp/8m-lama.tsv"
    jobs_history "$tmp/8m-gate.tsv" self-check
    jobs_history "$tmp/8m-lama.tsv" oracle-vs-karat
    grep '^difftest:myisam' "$h" | tr '\t\n' ':|'
  )
}
check "8m difftest:myisam menyebut mode" "$(myisam_mode_case)" \
  "difftest:myisam:gate self-check 0 skenario, 0 baris laporan|difftest:myisam:? oracle-vs-karat 0 skenario, 0 baris laporan|"
# O1 (S2): finalize_oracle memverifikasi DB oracle = pristine (reset-db --verify-only, manifest bila ada).
check "8h finalize_oracle reset-db --verify-only" \
  "$(sed -n '/^finalize_oracle() {/,/^}/p' scripts/ci.sh | grep -c 'reset-db --admin-db\|--target "\$db" --pristine "\$pristine" --verify-only')" 2
# restore_history: baris restore:cadangan (S2 KARAT_RESTORE_LOG) ke history.tsv.
rfn="$(sed -n '/^restore_history() {/,/^}/p' scripts/ci.sh)"
check "8i restore_history" "$(
  eval "$rfn"
  h="$tmp/8i-history.tsv"
  : >"$h"
  history_line() { printf '%s\t%s\n' "$1" "$2" >>"$h"; }
  printf 'restore:cadangan\tkarat_dev\tsidik skema tabKT Simple beda\n' >"$tmp/8i-restore.tsv"
  restore_history "$tmp/8i-restore.tsv"
  restore_history "$tmp/8i-tidak-ada.tsv"
  tr '\t\n' ':|' <"$h"
)" "restore:cadangan:karat_dev sidik skema tabKT Simple beda|"
# M5-D5 k: oracle_dirty_clear hanya bila semua langkah akhir lulus.
check "8h finalize_oracle memanggil oracle_dirty_clear bersyarat rc" \
  "$(sed -n '/^finalize_oracle() {/,/^}/p' scripts/ci.sh | grep -c 'if \[ "\$rc" = 0 \] && declare -F oracle_dirty_clear')" 1

# --- 9. M5 S3b: tahap latar rust-db (O8), durasi tahap latar, G1B-5, mode sisi O4, rencana uji DB berat -------------
d="$tmp/9a"
read -r f _ < <(FAKE_SLEEP=1 run_ci "$d" difftest e2e-karat rust-db)
check "9a failed" "$f" 0
check "9a difftest || rust-db" "$(overlap "$d" difftest rust-db)" 1
check "9a e2e-karat || rust-db" "$(overlap "$d" e2e-karat rust-db)" 1
check "9a history" "$(hist "$d")" "difftest:ok e2e-karat:ok rust-db:ok"
check "9a latar" "$(cut -f3,4 "$d/target/ci/history.tsv" | grep '^latar:' | tr '\t\n' ':|')" \
  "latar:e2e-karat:ok|latar:rust-db:ok|"
check "9a durasi latar sendiri" \
  "$(awk -F'\t' '$3 == "latar:rust-db" { print ($5 == "1s" || $5 == "2s") ? "ya" : "tidak " $5 }' "$d/target/ci/history.tsv")" ya
d="$tmp/9b"
read -r f _ < <(FAKE_RC_rust_db=3 run_ci "$d" difftest e2e-karat rust-db)
check "9b rust-db gagal" "$f" 1
check "9b tidak menular" "$(hist "$d")" "difftest:ok e2e-karat:ok rust-db:GAGAL"
check "9b latar GAGAL tetap tercatat" "$(cut -f3,4 "$d/target/ci/history.tsv" | grep -c '^latar:rust-db	GAGAL$')" 1
d="$tmp/9c"
read -r f _ < <(CI_SERIAL=1 FAKE_SLEEP=1 run_ci "$d" difftest e2e-karat rust-db)
check "9c CI_SERIAL serial, tanpa latar" \
  "$(overlap "$d" difftest rust-db)$(cut -f3 "$d/target/ci/history.tsv" | grep -c '^latar:' || true)" 00
check "9c penundaan uji berat hanya bila rust-db di daftar tahap" \
  "$(grep -c '^for s in "\${stages\[@\]}"; do \[ "\$s" = rust-db \] && CI_HEAVY_DEFER=1; done$' scripts/ci.sh)" 1
# G1B-5: ROUNDTRIP_SCHEMA_BASE.
gfn="$(sed -n '/^check_roundtrip_base() {/,/^}/p; /^roundtrip_base_history() {/,/^}/p; /^sides_history() {/,/^}/p;
  /^summary_get() {/p' scripts/ci.sh)"
for f in check_roundtrip_base roundtrip_base_history sides_history summary_get; do
  grep -q "^$f() {" <<<"$gfn" || { echo "$f tidak ditemukan di scripts/ci.sh" >&2; exit 1; }
done
# rb: check_roundtrip_base dengan env pemanggil; cetak `<status> <nilai di proses anak>` dan baris history.
rb() {
  (
    eval "$gfn"
    h="$tmp/9-history.tsv"
    : >"$h"
    history_line() { printf '%s\t%s\n' "$1" "$2" >>"$h"; }
    st=0
    check_roundtrip_base 2>"$tmp/9-err.txt" || st=$?
    [ "$st" = 0 ] && roundtrip_base_history
    echo "$st $(bash -c 'echo "${ROUNDTRIP_SCHEMA_BASE-"-"}"') $(tr '\t\n' ':|' <"$h")"
  )
}
check "9d tanpa ROUNDTRIP_SCHEMA_BASE" "$(env -u ROUNDTRIP_SCHEMA_BASE bash -c "$(declare -f rb); gfn=\$1 tmp=\$2 rb" _ "$gfn" "$tmp")" \
  "0 - "
check "9d nilai kosong dibuang" "$(ROUNDTRIP_SCHEMA_BASE= rb)" "0 - "
check "9d pristine ditolak" "$(ROUNDTRIP_SCHEMA_BASE=pristine rb)" "2 pristine "
check "9d pesan menyebut G1B-5" "$(grep -c 'G1B-5' "$tmp/9-err.txt")" 1
check "9d nama DB lain juga ditolak" "$(ROUNDTRIP_SCHEMA_BASE=karat_pristine rb | cut -d' ' -f1)" 2
check "9d izin darurat: diteruskan dan dicatat" \
  "$(ROUNDTRIP_SCHEMA_BASE=pristine KARAT_CI_ALLOW_ROUNDTRIP_SCHEMA_BASE=1 rb)" \
  "0 pristine difftest:roundtrip-base:pristine (KARAT_CI_ALLOW_ROUNDTRIP_SCHEMA_BASE=1, G1B-5)|"
check "9d stage_difftest memanggil roundtrip_base_history sebelum roundtrip.sh" \
  "$(sed -n '/^stage_difftest() {/,/^}/p' scripts/ci.sh | grep -A1 '^    roundtrip_base_history$' | grep -c 'scripts/roundtrip.sh')" 1
# O4: sides_history.
sh9() {
  (
    eval "$gfn"
    h="$tmp/9s-history.tsv"
    : >"$h"
    history_line() { printf '%s\t%s\n' "$1" "$2" >>"$h"; }
    sides_history "$1"
    tr '\t\n' ':|' <"$h"
  )
}
printf 'ok\t1\nsides_mode\tserentak\nconcurrent_steps\t2345\n' >"$tmp/9-sum.tsv"
check "9e mode serentak" "$(sh9 "$tmp/9-sum.tsv")" "difftest:sisi:serentak 2345 langkah serentak|"
printf 'ok\t1\nsides_mode\tberurutan\nconcurrent_steps\t0\n' >"$tmp/9-sum.tsv"
check "9e jalan kembali dari env ditandai" "$(DIFFTEST_SERIAL_SIDES=1 sh9 "$tmp/9-sum.tsv")" \
  "difftest:sisi:berurutan 0 langkah serentak (DIFFTEST_SERIAL_SIDES=1)|"
printf 'ok\t1\n' >"$tmp/9-sum.tsv"
check "9e ringkasan lama tanpa sides_mode" "$(sh9 "$tmp/9-sum.tsv")" ""
check "9e ringkasan hilang" "$(sh9 "$tmp/9-tidak-ada.tsv")" ""
check "9e stage_difftest memanggil sides_history" \
  "$(sed -n '/^stage_difftest() {/,/^}/p' scripts/ci.sh | grep -c '^    sides_history "\$sum"$')" 1
# Rencana uji DB berat dengan `cargo` tiruan (executable di PATH: nice dan env memanggilnya juga).
hfn="$(sed -n '/^heavy_test_plan() {/,/^}/p; /^rust_cargo_test() {/,/^}/p; /^stage_rust-db() {/,/^}/p' scripts/ci.sh)"
for f in heavy_test_plan rust_cargo_test stage_rust-db; do
  grep -q "^$f() {" <<<"$hfn" || { echo "$f tidak ditemukan di scripts/ci.sh" >&2; exit 1; }
done
mkdir -p "$tmp/9bin"
cat >"$tmp/9bin/cargo" <<'EOF2'
#!/usr/bin/env bash
echo "$*" >>"$FAKE_CARGO_LOG"
[ "$1" = metadata ] && cat "$FAKE_CARGO_META"
exit 0
EOF2
chmod +x "$tmp/9bin/cargo"
meta() { # meta TARGET-TAMBAHAN-JSON: metadata tiruan karat-cli (bin + uji) dan karat-db (lib + uji + schema_db)
  printf '{"packages":[{"name":"karat-db","targets":[{"kind":["lib"],"name":"karat_db","test":true,"doctest":true},'
  printf '{"kind":["test"],"name":"query_db","test":true},{"kind":["test"],"name":"schema_db","test":true}%s]},' "$1"
  printf '{"name":"karat-cli","targets":[{"kind":["bin"],"name":"karat","test":true},'
  printf '{"kind":["test"],"name":"stub_registry","test":true}]}]}\n'
}
# hp FUNGSI ARG...: jalankan fungsi rencana dengan cargo tiruan; cetak `<status>|<log cargo>|<history>`.
hp() {
  (
    eval "$hfn"
    export PATH="$tmp/9bin:$PATH" FAKE_CARGO_LOG="$tmp/9-cargo.log" FAKE_CARGO_META="$tmp/9-meta.json"
    : >"$FAKE_CARGO_LOG"
    h="$tmp/9h-history.tsv"
    : >"$h"
    history_line() { printf '%s\t%s\n' "$1" "$2" >>"$h"; }
    ci_db_test_env() { echo "ci_db_test_env $1" >>"$FAKE_CARGO_LOG"; }
    acceptance_history() { echo "acceptance_history $*" >>"$FAKE_CARGO_LOG"; }
    CI_HEAVY_DB_TESTS="karat-db:schema_db karat-cli:scheduler_two_procs karat-cli:backup_restore"
    logdir="$tmp" MILESTONE=M4
    st=0
    "$@" >"$tmp/9-out.txt" 2>&1 || st=$?
    echo "$st|$(tr '\n' ';' <"$FAKE_CARGO_LOG")|$(tr '\t\n' ':;' <"$h")"
  )
}
meta "" >"$tmp/9-meta.json"
check "9f rencana: uji berat dan sisa uji" "$(hp heavy_test_plan | cut -d'|' -f1); $(cat "$tmp/9-out.txt" | tr '\n' ';')" \
  "0; heavy karat-db:schema_db;tests stub_registry query_db;"
check "9f tahap rust ditunda: --lib --bins --test sisa, lalu --doc" "$(CI_HEAVY_DEFER=1 hp rust_cargo_test)" \
  "0|metadata --no-deps --format-version 1;test --workspace --lib --bins --test stub_registry --test query_db;test --workspace --doc;|rust:uji-berat:ditunda ke rust-db: karat-db:schema_db;"
check "9f tahap rust tanpa rust-db: semua uji di sini" "$(CI_HEAVY_DEFER=0 hp rust_cargo_test)" "0|test --workspace;|"
check "9f rust-db: kompilasi nice lalu uji berat" "$(hp stage_rust-db)" \
  "0|metadata --no-deps --format-version 1;ci_db_test_env rust-db;test -q --workspace --test schema_db --no-run;test --workspace --test schema_db;acceptance_history karat  bergerbang $tmp/rust-db.log;|rust-db:uji:karat-db:schema_db;"
printf '{"packages":[{"name":"karat-db","targets":[{"kind":["test"],"name":"query_db","test":true}]}]}\n' >"$tmp/9-meta.json"
check "9g tanpa uji berat: tahap rust seperti biasa" "$(CI_HEAVY_DEFER=1 hp rust_cargo_test)" \
  "0|metadata --no-deps --format-version 1;test --workspace;|"
check "9g tanpa uji berat: rust-db hanya mencatat" "$(hp stage_rust-db)" \
  "0|metadata --no-deps --format-version 1;acceptance_history karat  bergerbang $tmp/rust-db.log;|rust-db:uji:tidak ada di HEAD;"
meta ',{"kind":["example"],"name":"contoh","test":true}' >"$tmp/9-meta.json"
check "9h example ber-test ditolak (cakupan berubah)" "$(CI_HEAVY_DEFER=1 hp rust_cargo_test | cut -d'|' -f1,2)" \
  "1|metadata --no-deps --format-version 1;"
meta ',{"kind":["bin"],"name":"alat","test":false}' >"$tmp/9-meta.json"
check "9h target test = false ditolak" "$(hp stage_rust-db | cut -d'|' -f1)" 1
printf '{"packages":[{"name":"karat-db","targets":[{"kind":["test"],"name":"schema_db","test":true}]},
{"name":"karat-meta","targets":[{"kind":["test"],"name":"schema_db","test":true}]}]}\n' >"$tmp/9-meta.json"
check "9h nama sama dengan uji berat di crate lain ditolak" "$(hp heavy_test_plan | cut -d'|' -f1)" 1
check "9h pesan menyebut crate lain" "$(grep -c 'karat-meta:schema_db' "$tmp/9-out.txt")" 1
check "9i stage_rust memakai rust_cargo_test dan self-test pagar E2E" \
  "$(sed -n '/^stage_rust() {/,/^}/p' scripts/ci.sh | grep -c '^  rust_cargo_test$\|^  node e2e/scripts/target-kind-selftest.ts$')" 2

# --- 6. Review G3 E-2: SIGTERM ke ci.sh menghentikan seluruh process group tahap -------------------------------------
# Skrip anak meniru e2e-karat.sh: trap EXIT (stop_both) dan cucu latar belakang ber-penanda unik.
sig="$tmp/6"
mkdir -p "$sig/target/ci"
printf '%s\n' "$fn" >"$sig/fn.sh"
cat >"$sig/child.sh" <<'EOF2'
#!/usr/bin/env bash
trap 'echo "trap $1" >>"$SIG_TRAPLOG"' EXIT
bash -c "exec -a $SIG_MARK-$1 sleep 300" &
wait
EOF2
cat >"$sig/ci.sh" <<'EOF2'
#!/usr/bin/env bash
# ci.sh tiruan: fungsi runner asli, trap asli (install_traps), tahap tiruan yang menjalankan child.sh.
set -euo pipefail
cd "$SIG_DIR"
source ./fn.sh
stamp=T rev=R logdir="$SIG_DIR/target/ci"
failed=0 oracle_dirty=0 opened_window=1
stage_groups=()
oracle_window_end() { echo "jendela ditutup" >>"$SIG_TRAPLOG"; }
ensure_karat_redis() { :; }
cargo() { :; }
bg_limit() { printf '600\ttiruan\n'; }
mkdir -p scripts
printf '#!/usr/bin/env bash\nexit 0\n' >scripts/karat-env.sh
chmod +x scripts/karat-env.sh
stage_difftest() { bash "$SIG_DIR/child.sh" latar-depan; }
stage_e2e-karat() { bash "$SIG_DIR/child.sh" latar-belakang; }
stage_rust() { bash "$SIG_DIR/child.sh" rust; }
install_traps
run_stages "$@"
EOF2
chmod +x "$sig/child.sh" "$sig/ci.sh"
# sig_check NAMA HARAPAN-TRAP TAHAP...: jalankan ci.sh tiruan, tunggu semua penanda cucu muncul, `kill -TERM` pid
# ci.sh, lalu semua penanda wajib hilang dalam ±3 detik, ci.sh keluar 143, dan trap EXIT skrip anak serta penutupan
# jendela berjalan.
sig_check() {
  local name="$1" want_trap="$2"
  shift 2
  local mark="ci-sig-$$-$name" i rc pid
  : >"$sig/$name.trap"
  SIG_DIR="$sig" SIG_MARK="$mark" SIG_TRAPLOG="$sig/$name.trap" CI_KILL_GRACE=5 "$sig/ci.sh" "$@" \
    >"$sig/$name.out" 2>&1 &
  pid=$!
  for ((i = 0; i < 50; i++)); do
    [ "$(pgrep -fc "^$mark-" || true)" -ge "$#" ] && break
    sleep 0.1
  done
  check "6 $name penanda mulai" "$(pgrep -fc "^$mark-" || true)" "$#"
  kill -TERM "$pid"
  # ci.sh tiruan wajib keluar sendiri (paling lama CI_KILL_GRACE 5 dtk + sisa); bila tidak, dicatat `macet` dan
  # dimatikan supaya uji tidak menggantung.
  for ((i = 0; i < 100; i++)); do
    kill -0 "$pid" 2>/dev/null || break
    sleep 0.1
  done
  rc=0
  if kill -0 "$pid" 2>/dev/null; then
    kill -KILL "$pid" 2>/dev/null || true
    wait "$pid" 2>/dev/null || true
    rc=macet
  else
    wait "$pid" || rc=$?
  fi
  for ((i = 0; i < 30; i++)); do
    [ "$(pgrep -fc "^$mark-" || true)" = 0 ] && break
    sleep 0.1
  done
  check "6 $name penanda habis dalam 3 dtk" "$(pgrep -fc "^$mark-" || true)" 0
  check "6 $name rc ci.sh" "$rc" 143
  check "6 $name trap EXIT anak dan jendela" "$(sort "$sig/$name.trap" | tr '\n' '|')" "$want_trap"
  pkill -KILL -f "^$mark-" 2>/dev/null || true
}
sig_check pair "jendela ditutup|trap latar-belakang|trap latar-depan|" difftest e2e-karat
sig_check serial "jendela ditutup|trap rust|" rust

# --- 7. Gerbang M4: env milestone dan mode H5 nyata (S18, review G4 C-2) ---------------------------------------------
# Bawaan gerbang M5 sejak penutupan M5 (S26b, M5-D3; sebelumnya M4 sejak S18).
check "7 bawaan MILESTONE" "$(sed -n 's/^MILESTONE="\${KARAT_MILESTONE:-\(M[0-9]*\)}"$/\1/p' scripts/ci.sh)" M5
mfn="$(sed -n '/^milestone_num() {/p; /^summary_get() {/p; /^apply_milestone_env() {/,/^}/p; /^d4_mode() {/,/^}/p;
  /^difftest_history() {/,/^}/p' scripts/ci.sh)"
for f in milestone_num summary_get apply_milestone_env d4_mode difftest_history; do
  grep -q "^$f() {" <<<"$mfn" || { echo "$f tidak ditemukan di scripts/ci.sh" >&2; exit 1; }
done
# menv MILESTONE: apply_milestone_env dengan env pemanggil; cetak `<status> <KARAT_STUB_REPORT> <DIFFTEST_KARAT_LOG>`
# (`-` = tidak diset).
menv() {
  (
    eval "$mfn"
    MILESTONE="$1"
    st=0
    apply_milestone_env 2>/dev/null || st=$?
    echo "$st ${KARAT_STUB_REPORT-"-"} ${DIFFTEST_KARAT_LOG-"-"}"
  )
}
check "7a M4 hapus KARAT_STUB_REPORT dan DIFFTEST_KARAT_LOG=0" "$(KARAT_STUB_REPORT=1 DIFFTEST_KARAT_LOG=0 menv M4)" "0 - -"
check "7a M5 hapus DIFFTEST_KARAT_LOG berisi path" "$(DIFFTEST_KARAT_LOG=/tmp/x.log menv M5)" "0 - -"
check "7b M4 KARAT_CI_DB_TESTS=0 ditolak" "$(KARAT_CI_DB_TESTS=0 menv M4 | cut -d' ' -f1)" 2
check "7b M4 KARAT_CI_DB_TESTS=0 dengan izin" "$(KARAT_CI_DB_TESTS=0 KARAT_CI_ALLOW_NO_DB_TESTS=1 menv M4)" "0 - -"
check "7c M3 laporan dan env tetap" "$(DIFFTEST_KARAT_LOG=0 KARAT_CI_DB_TESTS=0 menv M3)" "0 1 0"
# dh MILESTONE SUMMARY LOG: difftest_history; cetak status lalu baris history (nama:hasil) dipisah spasi.
dh() {
  (
    eval "$mfn"
    MILESTONE="$1"
    h="$tmp/7-history.tsv"
    : >"$h"
    history_line() { printf '%s\t%s\n' "$1" "$2" >>"$h"; }
    st=0
    difftest_history "$2" "$3" 2>/dev/null || st=$?
    echo "$st $(tr '\t\n' ':|' <"$h")"
  )
}
sum="$tmp/7-summary.tsv"
log_on="$tmp/7-on.log"
log_off="$tmp/7-off.log"
printf '%s\n' 'pool DB Karat: 8 koneksi per site (K18)' \
  'log Karat: target/difftest/karat-serve.log (atribusi D-4 tegas untuk skenario bergerbang)' >"$log_on"
printf '%s\n' 'pool DB Karat: 8 koneksi per site (K18)' >"$log_off"
base='gate\tM4\nabove_gate\t6\nabove_gate_passed\t0\nd4_lines\t9\nkarat_501\t9\nkarat_only_5xx\t0\nmimic_5xx\t534\n'
tail_ok='difftest:di-atas-gerbang:0/6 lulus (tidak bergerbang)|difftest:d4-log:tegas 9 baris|difftest:5xx:501=9 khusus-karat=0 tiruan-oracle=534|'
printf "${base}d4_mode\ton\n" >"$sum"
check "7d d4_mode on" "$(dh M4 "$sum" "$log_off")" "0 $tail_ok"
printf "${base}d4_mode\toff\n" >"$sum"
check "7d d4_mode off: gagal walau log lama menyebut log Karat" "$(dh M4 "$sum" "$log_on" | cut -d' ' -f1)" 1
check "7d d4_mode off: history jujur" "$(dh M4 "$sum" "$log_on" | grep -o 'difftest:d4-log:[^|]*')" \
  "difftest:d4-log:GAGAL H5 mati"
printf "$base" >"$sum"
check "7e tanpa d4_mode, log Karat di log tahap" "$(dh M4 "$sum" "$log_on")" "0 $tail_ok"
check "7e tanpa d4_mode, tanpa log Karat: gagal" "$(dh M4 "$sum" "$log_off" | cut -d' ' -f1)" 1
check "7e tanpa d4_mode, tanpa log Karat, M3: dicatat mati" "$(dh M3 "$sum" "$log_off" | grep -o 'difftest:d4-log:[^|]*')" \
  "difftest:d4-log:mati"
check "7f gerbang ringkasan bukan M4" "$(dh M5 "$sum" "$log_on" | cut -d' ' -f1)" 1
check "7g ringkasan hilang M4" "$(dh M4 "$tmp/7-tidak-ada.tsv" "$log_on")" "1 difftest:ringkasan:tidak ada|"
check "7g ringkasan hilang M3" "$(dh M3 "$tmp/7-tidak-ada.tsv" "$log_on")" "0 difftest:ringkasan:tidak ada|"

# --- 10. M5 G2-fix-c: O2b profil ciopt ------------------------------------------------------------------------------
pfn="$(sed -n '/^ci_profile_init() {/,/^}/p' scripts/ci.sh)"
grep -q '^ci_profile_init() {' <<<"$pfn" || { echo "ci_profile_init tidak ditemukan di scripts/ci.sh" >&2; exit 1; }
# prof ENV ARGS: "<status> <CI_PROFILE> <KARAT_CI_PROFILE sesudahnya>" (ENV `-` = tidak di-set).
prof() {
  (
    eval "$pfn"
    if [ "$1" = - ]; then unset KARAT_CI_PROFILE; else export KARAT_CI_PROFILE="$1"; fi
    st=0
    ci_profile_init "$2" 2>/dev/null || st=$?
    echo "$st ${CI_PROFILE:-} ${KARAT_CI_PROFILE-terhapus}"
  )
}
check "10a full bawaan ciopt" "$(prof - full)" "0 ciopt terhapus"
check "10a tahap cepat bawaan dev" "$(prof - 'rust audit')" "0 dev terhapus"
check "10a difftest saja bawaan dev" "$(prof - difftest)" "0 dev terhapus"
check "10a env dev menang atas full" "$(prof dev full)" "0 dev terhapus"
check "10a env ciopt untuk difftest" "$(prof ciopt difftest)" "0 ciopt terhapus"
check "10a nilai lain ditolak" "$(prof release full | cut -d' ' -f1)" 2
sfn="$(sed -n '/^ciopt_cfg_sig() {/,/^}/p; /^ciopt_stale_reason() {/,/^}/p' scripts/difftest.sh)"
for f in ciopt_cfg_sig ciopt_stale_reason; do
  grep -q "^$f() {" <<<"$sfn" || { echo "$f tidak ditemukan di scripts/difftest.sh" >&2; exit 1; }
done
# stale DIR REV ROOT: "<status>:<alasan>".
stale() {
  (
    eval "$sfn"
    r=0
    why="$(ciopt_stale_reason "$1" "$2" "$3")" || r=$?
    echo "$r:$why"
  )
}
# fx_ciopt ROOT: tree tiruan (manifest, rust-toolchain.toml, dua sumber crate) dan target ROOT/t/ciopt berisi binary,
# dep-info, dan stamp segar untuk rev R1 (sidik cfg= dari ciopt_cfg_sig). Waktu berkas diatur eksplisit (sumber lebih
# tua dari stamp).
fx_ciopt() {
  local root="$1" dir="$1/t/ciopt"
  rm -rf "$root"
  mkdir -p "$root/crates/a/src" "$root/crates/b/src" "$dir"
  echo '[workspace]' >"$root/Cargo.toml"
  printf '[toolchain]\nchannel = "1.100.1"\n' >"$root/rust-toolchain.toml"
  echo '# lock' >"$root/Cargo.lock"
  echo '[package]' >"$root/crates/a/Cargo.toml"
  echo '[package]' >"$root/crates/b/Cargo.toml"
  echo 'fn main() {}' >"$root/crates/a/src/main.rs"
  echo 'pub fn f() {}' >"$root/crates/b/src/lib.rs"
  printf '#!/bin/sh\necho karat\n' >"$dir/karat"
  chmod +x "$dir/karat"
  printf '%s: %s %s\n' "$dir/karat" "$root/crates/a/src/main.rs" "$root/crates/b/src/lib.rs" >"$dir/karat.d"
  printf 'rev=R1\nsha256=%s\nsecs=5\ncfg=%s\n' "$(sha256sum <"$dir/karat" | cut -d' ' -f1)" \
    "$(eval "$sfn"; ciopt_cfg_sig "$root")" >"$dir/karat.stamp"
  touch -d '2026-12-01 10:00' "$root/Cargo.toml" "$root/Cargo.lock" "$root"/crates/*/Cargo.toml \
    "$root/crates/a/src/main.rs" "$root/crates/b/src/lib.rs" "$dir/karat" "$dir/karat.d"
  touch -d '2026-12-01 10:05' "$dir/karat.stamp"
}
r10="$tmp/10b"
fx_ciopt "$r10"
check "10b binary segar diterima" "$(stale "$r10/t/ciopt" R1 "$r10")" "0:"
check "10b rev lain ditolak" "$(stale "$r10/t/ciopt" R2 "$r10")" "1:stamp untuk rev R1, tree sekarang R2"
check "10b rev kosong ditolak" "$(stale "$r10/t/ciopt" '' "$r10" | cut -d: -f1)" 1
touch -d '2026-12-01 10:06' "$r10/crates/b/src/lib.rs"
check "10b sumber lebih baru dari stamp ditolak" "$(stale "$r10/t/ciopt" R1 "$r10")" \
  "1:berkas sumber $r10/crates/b/src/lib.rs lebih baru dari stamp"
fx_ciopt "$r10"
touch -d '2026-12-01 10:06' "$r10/Cargo.lock"
check "10b Cargo.lock lebih baru ditolak" "$(stale "$r10/t/ciopt" R1 "$r10")" \
  "1:berkas sumber $r10/Cargo.lock lebih baru dari stamp"
fx_ciopt "$r10"
touch -d '2026-12-01 10:06' "$r10/crates/a/Cargo.toml"
check "10b Cargo.toml crate lebih baru ditolak" "$(stale "$r10/t/ciopt" R1 "$r10")" \
  "1:berkas sumber $r10/crates/a/Cargo.toml lebih baru dari stamp"
fx_ciopt "$r10"
rm "$r10/crates/b/src/lib.rs"
check "10b sumber hilang ditolak" "$(stale "$r10/t/ciopt" R1 "$r10")" \
  "1:berkas sumber $r10/crates/b/src/lib.rs hilang sesudah build"
fx_ciopt "$r10"
printf '#!/bin/sh\necho lama\n' >"$r10/t/ciopt/karat"
touch -d '2026-12-01 09:00' "$r10/t/ciopt/karat"
check "10b binary lama (isi beda, mtime lebih tua) ditolak" "$(stale "$r10/t/ciopt" R1 "$r10")" \
  "1:isi binary $r10/t/ciopt/karat berubah sesudah stamp"
fx_ciopt "$r10"
rm "$r10/t/ciopt/karat.stamp"
check "10b stamp hilang ditolak" "$(stale "$r10/t/ciopt" R1 "$r10" | cut -d' ' -f1-3)" "1:stamp $r10/t/ciopt/karat.stamp tidak"
fx_ciopt "$r10"
rm "$r10/t/ciopt/karat.d"
check "10b dep-info hilang ditolak" "$(stale "$r10/t/ciopt" R1 "$r10")" "1:dep-info $r10/t/ciopt/karat.d tidak ada"
fx_ciopt "$r10"
rm "$r10/t/ciopt/karat"
check "10b binary hilang ditolak" "$(stale "$r10/t/ciopt" R1 "$r10")" "1:binary $r10/t/ciopt/karat tidak ada"
# E11 (review G3, G3-fix-h): konfigurasi toolchain dan Cargo proyek ikut sidik stamp (isi dan keberadaan).
cfg_now() { (eval "$sfn"; ciopt_cfg_sig "$1"); }
fx_ciopt "$r10"
check "10c sidik cfg menyebut keempat berkas" "$(cfg_now "$r10" | sed 's/=[0-9a-f]\{64\}/=SHA/g')" \
  "rust-toolchain.toml=SHA rust-toolchain=- .cargo/config.toml=- .cargo/config=-"
sed -i '/^cfg=/d' "$r10/t/ciopt/karat.stamp"
touch -d '2026-12-01 10:05' "$r10/t/ciopt/karat.stamp"
check "10c stamp tanpa cfg ditolak" "$(stale "$r10/t/ciopt" R1 "$r10")" \
  "1:stamp $r10/t/ciopt/karat.stamp tanpa sidik konfigurasi build cfg= (dibangun sebelum E11)"
fx_ciopt "$r10"
old_cfg="$(cfg_now "$r10")"
printf '[toolchain]\nchannel = "1.101.0"\n' >"$r10/rust-toolchain.toml"
touch -d '2026-12-01 09:00' "$r10/rust-toolchain.toml"
check "10c rust-toolchain.toml berubah (mtime lebih tua) ditolak" "$(stale "$r10/t/ciopt" R1 "$r10")" \
  "1:konfigurasi build (rust-toolchain, .cargo/config) berubah sesudah stamp: stamp '$old_cfg', sekarang '$(cfg_now "$r10")'"
fx_ciopt "$r10"
rm "$r10/rust-toolchain.toml"
check "10c rust-toolchain.toml terhapus ditolak" "$(stale "$r10/t/ciopt" R1 "$r10" | cut -d: -f1-2)" \
  "1:konfigurasi build (rust-toolchain, .cargo/config) berubah sesudah stamp"
for f in .cargo/config.toml .cargo/config rust-toolchain; do
  fx_ciopt "$r10"
  before="$(cfg_now "$r10")"
  mkdir -p "$r10/.cargo"
  printf '[build]\nrustflags = ["-C", "target-cpu=native"]\n' >"$r10/$f"
  touch -d '2026-12-01 09:00' "$r10/$f"
  check "10c $f baru ditolak" "$(stale "$r10/t/ciopt" R1 "$r10")" \
    "1:konfigurasi build (rust-toolchain, .cargo/config) berubah sesudah stamp: stamp '$before', sekarang '$(cfg_now "$r10")'"
  check "10c sidik mencatat $f" "$(cfg_now "$r10" | tr ' ' '\n' | grep -c "^$f=[0-9a-f]\{64\}$")" 1
done
fx_ciopt "$r10"
touch -d '2026-12-01 10:06' "$r10/rust-toolchain.toml"
check "10c rust-toolchain.toml hanya di-touch diterima" "$(stale "$r10/t/ciopt" R1 "$r10")" "0:"
# stage_difftest dengan difftest.sh tiruan: urutan build latar, self-check, dan oracle vs Karat.
dfn="$(sed -n '/^history_line() {/p; /^ciopt_history() {/,/^}/p; /^stage_difftest() {/,/^}/p' scripts/ci.sh)"
for f in history_line ciopt_history stage_difftest; do
  grep -q "^$f() {" <<<"$dfn" || { echo "$f tidak ditemukan di scripts/ci.sh" >&2; exit 1; }
done
# sd DIR PROFIL: jalankan stage_difftest di DIR; cetak status. Log tiruan di DIR/fake.log, history di DIR/target/ci.
sd() {
  local dir="$1"
  rm -rf "$dir"
  mkdir -p "$dir/scripts" "$dir/target/ci"
  cat >"$dir/scripts/difftest.sh" <<'FAKE'
#!/usr/bin/env bash
now() { date +%s.%N; }
case "${1:-}" in
  --ciopt-build)
    echo "build-mulai $(now)" >>"$FAKE_LOG"
    sleep "${FAKE_BUILD_SLEEP:-1}"
    echo "build-selesai $(now)" >>"$FAKE_LOG"
    [ "${FAKE_BUILD_RC:-0}" = 0 ] || exit "$FAKE_BUILD_RC"
    echo "ciopt: t/ciopt/karat dibangun untuk R dalam 7s"
    ;;
  --self-check)
    echo "self-mulai $(now) profil=${KARAT_CI_PROFILE:-}" >>"$FAKE_LOG"
    sleep "${FAKE_SELF_SLEEP:-1}"
    echo "self-selesai $(now)" >>"$FAKE_LOG"
    ;;
  *) echo "ovk-mulai $(now) profil=${KARAT_CI_PROFILE:-} nobuild=${KARAT_NO_BUILD:-}" >>"$FAKE_LOG" ;;
esac
FAKE
  printf '#!/bin/sh\nexit 0\n' >"$dir/scripts/roundtrip.sh"
  chmod +x "$dir/scripts/difftest.sh" "$dir/scripts/roundtrip.sh"
  (
    cd "$dir"
    eval "$dfn"
    stamp=T rev=R logdir="$dir/target/ci" MILESTONE=M5 PROPERTY_SELF_CASES=1 PROPERTY_CASES=1 CI_PROFILE="$2"
    export FAKE_LOG="$dir/fake.log" KARAT_NO_BUILD=1
    : >target/ci/history.tsv
    ensure_karat_redis() { :; }
    milestone_num() { echo 5; }
    timing_history() { :; }
    jobs_history() { :; }
    sides_history() { :; }
    roundtrip_base_history() { :; }
    difftest_history() { :; }
    finalize_oracle() { :; }
    midnight_guard() { :; }
    st=0
    ( set -euo pipefail; stage_difftest ) >"$dir/stage.log" 2>&1 || st=$?
    echo "$st"
  )
}
ts() { awk -v k="$2" '$1 == k { print $2 }' "$1/fake.log"; }
lt() { awk -v a="$1" -v b="$2" 'BEGIN { print (a < b) ? 1 : 0 }'; }
d="$tmp/10c"
check "10c ciopt: status" "$(FAKE_BUILD_SLEEP=2 FAKE_SELF_SLEEP=1 sd "$d" ciopt)" 0
check "10c build mulai sebelum self-check selesai (serentak)" "$(lt "$(ts "$d" build-mulai)" "$(ts "$d" self-selesai)")" 1
check "10c oracle vs Karat sesudah build selesai" "$(lt "$(ts "$d" build-selesai)" "$(ts "$d" ovk-mulai)")" 1
check "10c self-check tanpa KARAT_CI_PROFILE" "$(grep -c '^self-mulai .* profil=$' "$d/fake.log")" 1
check "10c oracle vs Karat profil ciopt, KARAT_NO_BUILD=1" "$(grep -c '^ovk-mulai .* profil=ciopt nobuild=1$' "$d/fake.log")" 1
check "10c baris difftest:profil" "$(cut -f3,4,5 "$d/target/ci/history.tsv" | grep '^difftest:profil' | sed 's/tunggu [0-9]*s/tunggu Ns/')" \
  "difftest:profil	ciopt ok tunggu Ns	7s"
check "10c tunggu >= 1 dtk (build lebih lama dari self-check)" \
  "$(cut -f3,4 "$d/target/ci/history.tsv" | sed -n 's/^difftest:profil	ciopt ok tunggu \([0-9]*\)s$/\1/p' | awk '{ print ($1 >= 1) ? 1 : 0 }')" 1
d="$tmp/10d"
check "10d build gagal: tahap gagal" "$(FAKE_BUILD_RC=3 FAKE_BUILD_SLEEP=0 FAKE_SELF_SLEEP=0 sd "$d" ciopt)" 1
check "10d baris difftest:profil GAGAL" "$(cut -f3,4,5 "$d/target/ci/history.tsv" | grep '^difftest:profil' | sed 's/tunggu [0-9]*s/tunggu Ns/')" \
  "difftest:profil	ciopt GAGAL tunggu Ns	-"
d="$tmp/10e"
check "10e dev: status" "$(FAKE_SELF_SLEEP=0 sd "$d" dev)" 0
check "10e dev: tanpa build" "$(grep -c '^build-' "$d/fake.log" || true)" 0
check "10e dev: oracle vs Karat profil dev" "$(grep -c '^ovk-mulai .* profil=dev nobuild=1$' "$d/fake.log")" 1
check "10e dev: baris difftest:profil" "$(cut -f3,4 "$d/target/ci/history.tsv" | grep '^difftest:profil')" "difftest:profil	dev"

# --- 12. G4-fix-h (K-M5-74, K-M5-77, K-M5-73 b): penjaga tengah malam, G4A-5, isolasi di rincian, pembersih cache ----
# midnight_guard asli dari scripts/ci.sh dengan jam palsu (ci_now) dan scripts/report/ci-stats.py asli atas history
# tiruan (offset self-check 343-1800, oracle vs Karat 1763-2800 dtk): 22.00 WIB lolos, 23.20 harus diulang (status 3,
# penanda, baris history), override `off` dicatat dan tidak memeriksa, nilai lain ditolak.
gfn12="$(sed -n '/^history_line() {/p; /^ci_now() {/p; /^midnight_guard() {/,/^}/p' scripts/ci.sh)"
for f in history_line ci_now midnight_guard; do
  grep -q "^$f() {" <<<"$gfn12" || { echo "$f tidak ditemukan di scripts/ci.sh" >&2; exit 1; }
done
mg12() {
  local dir="$1" now="$2" part="$3"
  rm -rf "$dir"
  mkdir -p "$dir/target/ci/L" "$dir/scripts/report"
  cp scripts/report/ci-stats.py "$dir/scripts/report/"
  printf '%s\n' \
    "W	r1	gerbang	M5 oracle rust e2e-oracle audit difftest e2e-karat backup-rt rust-db	-" \
    "W	r1	oracle	ok	8s" "W	r1	rust	ok	300s" "W	r1	e2e-oracle	ok	322s" "W	r1	audit	ok	3s" \
    "W	r1	prepare:e2e-karat	ok	10s" "W	r1	difftest:self-check	ok	1400s" \
    "W	r1	difftest:profil	ciopt ok tunggu 20s	60s" "W	r1	difftest:oracle-vs-karat	ok	940s" \
    "X	r2	gerbang	M5 oracle rust e2e-oracle audit difftest e2e-karat backup-rt rust-db	-" \
    "X	r2	difftest:offset	self-check mulai 350 selesai 1800	-" \
    "X	r2	difftest:offset	oracle-vs-karat mulai 1800 selesai 2800	-" >"$dir/target/ci/history.tsv"
  (
    cd "$dir"
    eval "$gfn12"
    stamp=T rev=R logdir="$dir/target/ci/L" MILESTONE=M5
    ci_now() { TZ=Asia/Jakarta date -d "2026-12-19 $now" +%s; }
    st=0
    midnight_guard "$part" >"$dir/out.log" 2>&1 || st=$?
    echo "$st $([ -e "$logdir/harus-diulang" ] && echo penanda || echo -) $([ -e "$logdir/override-tengah-malam" ] && echo override || echo -)"
  )
}
h12() { awk -F'\t' '$1 == "T" { print $3 ": " $4 }' "$1/target/ci/history.tsv" | cut -c1-60; }
d="$tmp/12a"
check "12a full 22.00 lolos" "$(mg12 "$d" 22:00 full)" "0 - -"
check "12a baris ok" "$(h12 "$d")" "penjaga:tengah-malam: ok full: proyeksi self-check 19 22:00:"
d="$tmp/12b"
check "12b full 23.20 harus diulang" "$(mg12 "$d" 23:20 full)" "3 penanda -"
check "12b baris harus diulang" "$(h12 "$d" | cut -c1-43)" "penjaga:tengah-malam: harus diulang full: p"
check "12b pesan HARUS-DIULANG" "$(grep -c '^HARUS-DIULANG: penjaga tengah malam' "$d/out.log")" 1
check "12b alasan oracle-vs-karat" "$(awk -F'\t' '$4 ~ /melewati 00[.]00 WIB: oracle-vs-karat$/' "$d/target/ci/history.tsv" | wc -l)" 1
d="$tmp/12c"
check "12c oracle-vs-karat 23.40 saat mulai" "$(mg12 "$d" 23:40 oracle-vs-karat)" "3 penanda -"
d="$tmp/12d"
check "12d self-check 23.30 saat mulai lolos" "$(mg12 "$d" 23:30 self-check)" "0 - -"
d="$tmp/12e"
check "12e override off" "$(KARAT_CI_MIDNIGHT_GUARD=off mg12 "$d" 23:20 full)" "0 - override"
check "12e baris override" "$(h12 "$d" | cut -c1-49)" "penjaga:tengah-malam: override full (KARAT_CI_MID"
d="$tmp/12f"
check "12f nilai lain ditolak" "$(KARAT_CI_MIDNIGHT_GUARD=nanti mg12 "$d" 22:00 full)" "1 - -"
# Kerangka ci.sh: tolak-mulai `full` sebelum install_traps (jendela), total `harus diulang` exit 75, override =
# total `tidak-sah`, dan kedua bagian stage_difftest serta stage_difftest-self memanggil penjaga.
check "12g tolak-mulai sebelum jendela" \
  "$(awk '/^if \[ "\$\*" = full \]; then$/ { f = NR } /^install_traps$/ { i = NR } END { print (f && i && f < i) ? 1 : 0 }' scripts/ci.sh)" 1
check "12g blok tolak-mulai memanggil midnight_guard full dan exit 75" \
  "$(sed -n '/^if \[ "\$\*" = full \]; then$/,/^fi$/p' scripts/ci.sh | grep -c 'midnight_guard full || mg=\$?\|exit "\$(\[ "\$mg" = 3 \] && echo 75 || echo 2)"')" 2
check "12g total harus diulang dan tidak-sah" \
  "$(grep -c '^  history_line total "harus diulang" \|^\[ "\$total_res" = ok \] && \[ -e "\$logdir/override-tengah-malam" \] && total_res=tidak-sah$' scripts/ci.sh)" 2
check "12g penjaga di stage_difftest dan difftest-self" \
  "$(sed -n '/^stage_difftest() {/,/^}/p; /^stage_difftest-self() {/,/^}/p' scripts/ci.sh | grep -c 'midnight_guard \(self-check\|oracle-vs-karat\) || mg=\$?')" 3
# stage_difftest asli (difftest.sh tiruan seperti kasus 10) dengan midnight_guard tiruan: self-check ditolak = status
# 75 tanpa difftest.sh; oracle vs Karat ditolak = self-check jalan, oracle vs Karat tidak; lolos = baris offset.
sd12() {
  local dir="$1"
  rm -rf "$dir"
  mkdir -p "$dir/scripts" "$dir/target/ci"
  printf '#!/bin/sh\necho "difftest $*" >>"$FAKE_LOG"\nexit "${FAKE_DT_RC:-0}"\n' >"$dir/scripts/difftest.sh"
  printf '#!/bin/sh\nexit 0\n' >"$dir/scripts/roundtrip.sh"
  chmod +x "$dir/scripts/difftest.sh" "$dir/scripts/roundtrip.sh"
  (
    cd "$dir"
    eval "$dfn"
    stamp=T rev=R logdir="$dir/target/ci" MILESTONE=M5 PROPERTY_SELF_CASES=1 PROPERTY_CASES=1 CI_PROFILE=dev ci_t0=0
    export FAKE_LOG="$dir/fake.log"
    : >target/ci/history.tsv
    : >"$FAKE_LOG"
    ensure_karat_redis() { :; }
    milestone_num() { echo 5; }
    timing_history() { :; }
    jobs_history() { :; }
    sides_history() { :; }
    roundtrip_base_history() { :; }
    difftest_history() { :; }
    finalize_oracle() { :; }
    midnight_guard() {
      echo "penjaga $1" >>"$FAKE_LOG"
      case "$1" in self-check) return "${FAKE_MG_SELF:-0}" ;; *) return "${FAKE_MG_OVK:-0}" ;; esac
    }
    st=0
    ( set -euo pipefail; stage_difftest ) >"$dir/stage.log" 2>&1 || st=$?
    echo "$st $(grep -c '^difftest ' "$FAKE_LOG" || true)"
  )
}
d="$tmp/12h"
check "12h self-check ditolak: 75, tanpa difftest.sh" "$(FAKE_MG_SELF=3 sd12 "$d")" "75 0"
check "12h baris self-check harus diulang" "$(cut -f3,4 "$d/target/ci/history.tsv")" \
  "difftest:self-check	harus diulang (penjaga tengah malam)"
d="$tmp/12i"
check "12i oracle vs Karat ditolak: 75, self-check saja" "$(FAKE_MG_OVK=3 sd12 "$d")" "75 1"
check "12i baris oracle-vs-karat harus diulang" "$(cut -f3,4 "$d/target/ci/history.tsv" | grep '^difftest:oracle-vs-karat')" \
  "difftest:oracle-vs-karat	harus diulang (penjaga tengah malam)"
d="$tmp/12j"
check "12j lolos: kedua bagian jalan" "$(sd12 "$d")" "0 2"
check "12j urutan penjaga" "$(grep -c '^penjaga ' "$d/fake.log")" 2
check "12j baris offset" "$(cut -f3,4 "$d/target/ci/history.tsv" | grep -c '^difftest:offset	\(self-check\|oracle-vs-karat\) mulai [0-9]* selesai [0-9]*$')" 2
d="$tmp/12k"
check "12k penjaga error (status 1) = gagal biasa" "$(FAKE_MG_SELF=1 sd12 "$d")" "1 0"
d="$tmp/12k2"
check "12k self-check gagal lalu oracle vs Karat ditolak: tetap GAGAL (1)" "$(FAKE_DT_RC=1 FAKE_MG_OVK=3 sd12 "$d")" "1 1"
# report_stage asli: 75 + penanda = `harus diulang` tanpa hard_failed; 75 tanpa penanda dan status lain = GAGAL keras.
rfn12="$(sed -n '/^writes_oracle() {/p; /^report_stage() {/,/^}/p' scripts/ci.sh)"
rs12() {
  local dir="$tmp/12r"
  rm -rf "$dir"
  mkdir -p "$dir/target/ci"
  : >"$dir/target/ci/difftest.log"
  (
    cd "$dir"
    eval "$rfn12"
    stamp=T rev=R logdir="$dir/target/ci" failed=0 hard_failed=0 oracle_dirty=0
    [ "$2" = penanda ] && : >"$logdir/harus-diulang"
    report_stage difftest "$1" 5 >/dev/null
    echo "$(cut -f4 target/ci/history.tsv) $failed $hard_failed"
  )
}
check "12r 75 + penanda" "$(rs12 75 penanda)" "harus diulang 1 0"
check "12r 75 tanpa penanda" "$(rs12 75 -)" "GAGAL 1 1"
check "12r 1 + penanda" "$(rs12 1 penanda)" "GAGAL 1 1"
check "12r 0" "$(rs12 0 -)" "ok 0 0"
check "12g total harus diulang hanya tanpa GAGAL keras" \
  "$(grep -c '^if \[ -e "\$logdir/harus-diulang" \] && \[ "\$hard_failed" = 0 \]; then$' scripts/ci.sh)" 1
# G4A-5: stage_e2e-karat asli dengan e2e-karat.sh tiruan. Gerbang M5 tanpa JSON = gagal + baris; dengan JSON lolos;
# M4 tanpa JSON tetap seperti dulu (ci-e2e-report-test.sh). acceptance_history karat berbasis log (REPORT kosong) tidak
# terkena.
efn12="$(sed -n '/^history_line() {/p; /^summary_get() {/p; /^stage_e2e-karat() {/,/^}/p; /^acceptance_history() {/,/^}/p' scripts/ci.sh)"
e12() {
  local dir="$1" ms="$2" writejson="$3"
  rm -rf "$dir"
  mkdir -p "$dir/scripts/report" "$dir/target/ci" "$dir/lg"
  cp scripts/report/ci-stats.py "$dir/scripts/report/"
  cp scripts/ci-acceptance-map.tsv "$dir/scripts/"
  cat >"$dir/scripts/e2e-karat.sh" <<'FAKE'
#!/usr/bin/env bash
mkdir -p "$E2E_KARAT_LOG_DIR"
printf 'mode\tbergerbang\nh9_mode\ttegas\nh9_issues\t0\n' >"$E2E_KARAT_LOG_DIR/m4-report.txt"
[ "$FAKE_JSON" = 1 ] && printf '{"suites":[]}' >"$E2E_JSON_REPORT"
exit 0
FAKE
  chmod +x "$dir/scripts/e2e-karat.sh"
  (
    cd "$dir"
    eval "$efn12"
    stamp=T rev=R logdir="$dir/target/ci" MILESTONE="$ms"
    export E2E_KARAT_LOG_DIR="$dir/lg" FAKE_JSON="$writejson"
    : >target/ci/history.tsv
    ensure_karat_redis() { :; }
    milestone_num() { echo "${MILESTONE#M}"; }
    st=0
    ( set -euo pipefail; stage_e2e-karat ) >"$dir/stage.log" 2>&1 || st=$?
    echo "$st"
  )
}
d="$tmp/12l"
check "12l M5 tanpa JSON: gagal" "$(e12 "$d" M5 0)" 1
check "12l baris laporan dan acceptance:karat" "$(cut -f3,4 "$d/target/ci/history.tsv" | grep -c '^e2e-karat:laporan	tidak ada atau kosong$\|^acceptance:karat	GAGAL laporan JSON Playwright tidak ada atau kosong$')" 2
d="$tmp/12m"
check "12m M5 dengan JSON: lolos" "$(e12 "$d" M5 1)" 0
d="$tmp/12n"
check "12n M4 tanpa JSON: tetap lolos (gerbang < M5)" "$(e12 "$d" M4 0)" 0
check "12o acceptance_history berbasis log tidak terkena" "$(
  cd "$tmp" && eval "$efn12" && milestone_num() { echo 5; } && history_line() { :; } &&
    ACCEPTANCE_ONLY=3 acceptance_history karat "" bergerbang /dev/null && echo ok
)" ok
# K-M5-73 b: kunci isolasi opt-in ikut difftest:rincian.
w7_iso() {
  (
    eval "$wfn"
    h="$tmp/12p-history.tsv"
    : >"$h"
    history_line() { printf '%s\t%s\n' "$1" "$2" >>"$h"; }
    printf 'jobs_wait_count\t0\njobs_wait_seconds\t0.0\njobs_memo_hits\t0\njobs_fallback_reads\t0\n' >"$tmp/12p-sum.tsv"
    printf 'reset_count\t3\nreset_seconds\t1.5\nend_pause_seconds\t0.0\nfull_dbdiff_seconds\t9.0\nproperty_seconds\t0.0\n' \
      >>"$tmp/12p-sum.tsv"
    printf 'full_dbdiff_isolations\t2\nfull_dbdiff_isolation_failures\t0\nfull_dbdiff_isolation_seconds\t1.7\n' >>"$tmp/12p-sum.tsv"
    jobs_history "$tmp/12p-sum.tsv" oracle-vs-karat
    grep difftest:rincian "$h" | tr '\t\n' ':|'
  )
}
check "12p rincian isolasi" "$(w7_iso)" \
  "difftest:rincian:oracle-vs-karat reset=3x/1.5s end_pause=0.0s full_dbdiff=9.0s property=0.0s isolasi=2x/1.7s/0gagal|"
# K-M5-74: oracle_cache_step asli dari scripts/difftest.sh dengan pembersih tiruan: hanya oracle hidup di jendela,
# bukan OE, bukan self-check Karat; DIFFTEST_ORACLE_CACHE_CLEAR=0 dan di luar jendela dilewati dengan catatan; pembersih
# gagal = status 1.
cfn12="$(sed -n '/^oracle_cache_step() {/,/^}/p' scripts/difftest.sh)"
grep -q '^oracle_cache_step() {' <<<"$cfn12" || { echo "oracle_cache_step tidak ditemukan di scripts/difftest.sh" >&2; exit 1; }
cc12() {
  local dir="$tmp/12q"
  rm -rf "$dir"
  mkdir -p "$dir/oracle/scripts"
  printf '#!/bin/sh\necho "bersih $*" >>"%s/calls"\nexit "${FAKE_CLEAR_RC:-0}"\n' "$dir" >"$dir/oracle/scripts/oracle_cache_clear.sh"
  chmod +x "$dir/oracle/scripts/oracle_cache_clear.sh"
  (
    cd "$dir"
    eval "$cfn12"
    oe="$1" mode="$2" self_target="$3"
    inside_oracle_window() { [ "${FAKE_WINDOW:-0}" = 1 ]; }
    now_s() { echo 0; }
    timing() { echo "timing $*" >>"$dir/calls"; }
    st=0
    oracle_cache_step >/dev/null 2>&1 || st=$?
    echo "$st $([ -e "$dir/calls" ] && tr '\n' '|' <"$dir/calls")"
  )
}
check "12q jendela, oracle vs Karat" "$(FAKE_WINDOW=1 cc12 0 karat oracle)" \
  "0 bersih --target live|timing oracle-cache 0 clear_global_cache|"
check "12q jendela, self-check oracle" "$(FAKE_WINDOW=1 cc12 0 self oracle)" "0 bersih --target live|timing oracle-cache 0 clear_global_cache|"
check "12q self-check Karat" "$(FAKE_WINDOW=1 cc12 0 self karat)" "0 "
check "12q OE" "$(FAKE_WINDOW=1 cc12 1 karat oracle)" "0 "
check "12q di luar jendela" "$(FAKE_WINDOW=0 cc12 0 karat oracle)" "0 "
check "12q DIFFTEST_ORACLE_CACHE_CLEAR=0" "$(DIFFTEST_ORACLE_CACHE_CLEAR=0 FAKE_WINDOW=1 cc12 0 karat oracle)" "0 "
check "12q pembersih gagal" "$(FAKE_CLEAR_RC=1 FAKE_WINDOW=1 cc12 0 karat oracle)" "1 bersih --target live|"
check "12q dipanggil sebelum kedua run karat-difftest" \
  "$(grep -c '^  oracle_cache_step || exit 2$\|^oracle_cache_step || exit 2$' scripts/difftest.sh)" 2

# --- 13. G4-fix-h gelombang 5b (K-M5-82 c): batas waktu tahap latar, override pembersih cache oracle -----------------
# latar13 DIR TAHAP: kolom hasil baris `latar:<TAHAP>`.
latar13() { awk -F'\t' -v n="latar:$2" '$3 == n { print $4 }' "$1/target/ci/history.tsv"; }
# 13a-13d berjalan serentak (direktori, penanda cucu, dan hasil masing-masing terpisah) supaya kasus ini menambah
# sedikit waktu tahap `rust` (jalur kritis `rust` || e2e-oracle).
# 13a Macet seperti backup-rt R3 gladi ulang G4: backup-rt (cucu ber-penanda) lewat batas 1 dtk di
#     `difftest e2e-karat backup-rt rust-db` -> dimatikan beserta cucunya, GAGAL batas-waktu, tahap lain ok, run tidak
#     menunggu macet 30 dtk.
mark13a="ci-bw-$$-13a"
FAKE_BG_LIMIT_backup_rt=1 FAKE_SLEEP=2 RUN_CI_EXTRA="stage_backup-rt() { bash -c 'exec -a $mark13a sleep 30'; }" \
  run_ci "$tmp/13a" difftest e2e-karat backup-rt rust-db >"$tmp/13a.res" &
p13a=$!
# 13b Tahap latar yang selesai sebelum batas tidak tersentuh, juga bila penjaganya bangun saat tahap itu sudah selesai
#     tetapi belum di-reap (e2e-karat 0,3 dtk, batas 1 dtk, difftest 2 dtk); penjaga lain (batas 60 dtk) dihentikan
#     begitu tahapnya selesai, jadi tidak menahan run.
FAKE_BG_LIMIT=60 FAKE_BG_LIMIT_e2e_karat=1 FAKE_SLEEP=2 FAKE_SLEEP_e2e_karat=0.3 \
  run_ci "$tmp/13b" difftest e2e-karat backup-rt rust-db >"$tmp/13b.res" &
p13b=$!
# 13c Tahap yang menangkap SIGTERM lalu keluar 0 tetap GAGAL batas-waktu.
FAKE_BG_LIMIT=1 FAKE_SLEEP=2 RUN_CI_EXTRA="stage_e2e-karat() { trap 'exit 0' TERM; sleep 30 & wait; }" \
  run_ci "$tmp/13c" difftest e2e-karat >"$tmp/13c.res" &
p13c=$!
# 13d Tahap (dan cucunya) yang mengabaikan SIGTERM dimatikan SIGKILL sesudah CI_KILL_GRACE; durasinya tetap tercatat
#     di baris latar (trap EXIT tahap tidak berjalan pada SIGKILL, penjaga menulis durasinya).
mark13d="ci-bw-$$-13d"
CI_KILL_GRACE=1 FAKE_BG_LIMIT=1 FAKE_SLEEP=2 \
  RUN_CI_EXTRA="stage_e2e-karat() { trap '' TERM; bash -c 'exec -a $mark13d sleep 30'; }" \
  run_ci "$tmp/13d" difftest e2e-karat >"$tmp/13d.res" &
p13d=$!
wait "$p13a" "$p13b" "$p13c" "$p13d" || true
d="$tmp/13a"
read -r f dur <"$tmp/13a.res" || true
check "13a failed" "$f" 1
check "13a run tidak menunggu macet (< 10 dtk)" "$([ "${dur:-99}" -lt 10 ] && echo ya || echo "tidak ($dur)")" ya
check "13a history" "$(hist "$d")" "difftest:ok e2e-karat:ok backup-rt:GAGAL batas-waktu rust-db:ok"
check "13a baris latar" "$(latar13 "$d" backup-rt)" "GAGAL batas-waktu 1s (tiruan backup-rt)"
check "13a latar lain tetap ok" "$(latar13 "$d" e2e-karat) $(latar13 "$d" rust-db)" "ok ok"
check "13a cucu ber-penanda mati" "$(pgrep -fc "^$mark13a" || true)" 0
check "13a pesan batas di layar dan log" \
  "$(grep -c '^ci: batas waktu backup-rt 1s (tiruan backup-rt; K-M5-82 c)$' "$d/out.txt") $(grep -c \
  '^ci: GAGAL batas-waktu: backup-rt masih berjalan sesudah 1s; process group [0-9]* dimatikan (K-M5-82 c)$' \
  "$d/target/ci/backup-rt.log")" "1 1"
d="$tmp/13b"
read -r f dur <"$tmp/13b.res" || true
check "13b failed" "$f" 0
check "13b penjaga tidak menahan run (< 10 dtk)" "$([ "${dur:-99}" -lt 10 ] && echo ya || echo "tidak ($dur)")" ya
check "13b history" "$(hist "$d")" "difftest:ok e2e-karat:ok backup-rt:ok rust-db:ok"
check "13b tanpa penanda batas-waktu" "$(find "$d/target/ci" -name '*.batas-waktu' | wc -l)" 0
d="$tmp/13c"
read -r f _ <"$tmp/13c.res" || true
check "13c failed" "$f" 1
check "13c history" "$(hist "$d")" "difftest:ok e2e-karat:GAGAL batas-waktu"
d="$tmp/13d"
read -r f dur <"$tmp/13d.res" || true
check "13d failed" "$f" 1
check "13d history" "$(hist "$d")" "difftest:ok e2e-karat:GAGAL batas-waktu"
check "13d cucu pengabai SIGTERM mati" "$(pgrep -fc "^$mark13d" || true)" 0
check "13d baris latar berdurasi" \
  "$(awk -F'\t' '$3 == "latar:e2e-karat" && $5 ~ /^[0-9]+s$/ { print $4 }' "$d/target/ci/history.tsv")" \
  "GAGAL batas-waktu 1s (tiruan e2e-karat)"
check "13d run tidak menunggu macet (< 10 dtk)" "$([ "${dur:-99}" -lt 10 ] && echo ya || echo "tidak ($dur)")" ya
pkill -KILL -f "^$mark13a|^$mark13d" 2>/dev/null || true
# 13e report_stage asli: penanda batas-waktu = GAGAL keras apa pun statusnya, log tahap ditampilkan.
rs13() {
  local dir="$tmp/13e"
  rm -rf "$dir"
  mkdir -p "$dir/target/ci"
  echo "ci: GAGAL batas-waktu: tiruan" >"$dir/target/ci/e2e-karat.log"
  (
    cd "$dir"
    eval "$rfn12"
    stamp=T rev=R logdir="$dir/target/ci" failed=0 hard_failed=0 oracle_dirty=0
    [ "$2" = penanda ] && : >"$logdir/e2e-karat.batas-waktu"
    report_stage e2e-karat "$1" 5 >"$dir/out.txt"
    echo "$(cut -f4 target/ci/history.tsv) $failed $hard_failed $(grep -c 'GAGAL batas-waktu: tiruan' "$dir/out.txt")"
  )
}
check "13e 0 + penanda" "$(rs13 0 penanda)" "GAGAL batas-waktu 1 1 1"
check "13e 143 + penanda" "$(rs13 143 penanda)" "GAGAL batas-waktu 1 1 1"
check "13e 0 tanpa penanda" "$(rs13 0 -)" "ok 0 0 0"
# 13f bg_limit asli dengan scripts/report/ci-stats.py asli (p95 x2 gerbang ini) dan cadangan nilai tetap bila ci-stats
#     gagal.
lfn13="$(sed -n '/^bg_limit() {/,/^}/p' scripts/ci.sh)"
grep -q '^bg_limit() {' <<<"$lfn13" || { echo "bg_limit tidak ditemukan di scripts/ci.sh" >&2; exit 1; }
bl13() {
  local dir="$tmp/13f"
  rm -rf "$dir"
  mkdir -p "$dir/target/ci" "$dir/scripts/report"
  [ "$1" = ada ] && cp scripts/report/ci-stats.py "$dir/scripts/report/"
  local i
  for i in 1 2 3 4; do
    printf 'S%s\tr\tgerbang\tM5 difftest backup-rt\t-\nS%s\tr\tlatar:backup-rt\tok\t%ss\n' "$i" "$i" "$((300 + i * 10))"
  done >"$dir/target/ci/history.tsv"
  printf 'S9\tr\tgerbang\tM5 difftest backup-rt\t-\nS9\tr\tlatar:backup-rt\tGAGAL\t3081s\n' >>"$dir/target/ci/history.tsv"
  (
    cd "$dir"
    eval "$lfn13"
    MILESTONE="$2"
    bg_limit backup-rt
  )
}
check "13f p95 x2 gerbang M5" "$(bl13 ada M5)" "680	p95 340 dtk x2 dari 4 sampel latar:backup-rt ok gerbang M5"
check "13f riwayat gerbang M4 kurang" "$(bl13 ada M4)" "1200	tetap 1200 dtk: 0 sampel latar:backup-rt ok gerbang M4 < 3"
check "13f ci-stats.py gagal" "$(bl13 tidak M5 | cut -c1-50)" "1200	tetap 1200 dtk: ci-stats.py batas-waktu gagal"
# 13g oracle_cache_override asli: DIFFTEST_ORACLE_CACHE_CLEAR=0 di run bertahap difftest/difftest-self dicatat dan
#     ditandai; tahap lain, nilai 1, atau tanpa env tidak.
ofn13="$(sed -n '/^history_line() {/p; /^oracle_cache_override() {/,/^}/p' scripts/ci.sh)"
grep -q '^oracle_cache_override() {' <<<"$ofn13" || { echo "oracle_cache_override tidak ditemukan" >&2; exit 1; }
oc13() {
  local dir="$tmp/13g"
  rm -rf "$dir"
  mkdir -p "$dir/target/ci"
  (
    cd "$dir"
    eval "$ofn13"
    stamp=T rev=R logdir="$dir/target/ci"
    : >target/ci/history.tsv
    oracle_cache_override "$@" 2>/dev/null
    echo "$([ -e "$logdir/override-cache-oracle" ] && echo penanda || echo -)|$(cut -f3,4 target/ci/history.tsv)"
  )
}
check "13g =0 full" "$(DIFFTEST_ORACLE_CACHE_CLEAR=0 oc13 oracle rust e2e-oracle audit difftest e2e-karat backup-rt rust-db)" \
  "penanda|pembersih:oracle-cache	override DIFFTEST_ORACLE_CACHE_CLEAR=0 (pembersih cache worker oracle K-M5-74 dilewati; run tidak sah untuk gerbang)"
check "13g =0 difftest-self" "$(DIFFTEST_ORACLE_CACHE_CLEAR=0 oc13 difftest-self | cut -c1-31)" "penanda|pembersih:oracle-cache	"
check "13g =0 tanpa tahap difftest" "$(DIFFTEST_ORACLE_CACHE_CLEAR=0 oc13 rust audit)" "-|"
check "13g =1" "$(DIFFTEST_ORACLE_CACHE_CLEAR=1 oc13 difftest)" "-|"
check "13g tanpa env" "$(unset DIFFTEST_ORACLE_CACHE_CLEAR; oc13 difftest)" "-|"
check "13g dipanggil di ci.sh sesudah tolak-mulai dan sebelum install_traps" \
  "$(awk '/^if \[ "\$\*" = full \]; then$/ { f = NR } /^oracle_cache_override "\$\{stages\[@\]\}"$/ { o = NR }
    /^install_traps$/ { i = NR } END { print (f && o && i && f < o && o < i) ? 1 : 0 }' scripts/ci.sh)" 1
# 13h Ekor ci.sh asli (sesudah run_stages): penanda override-cache-oracle = total `tidak-sah` (exit 0, pesan menyebut
#     env-nya), bersama override tengah malam keduanya disebut; GAGAL tetap GAGAL; tanpa penanda ok.
tfn13="$(sed -n '/^ci_t0=\$SECONDS$/,$p' scripts/ci.sh)"
grep -q '^exit "\$failed"$' <<<"$tfn13" || { echo "ekor ci.sh tidak ditemukan" >&2; exit 1; }
tl13() {
  local dir="$tmp/13h" m
  rm -rf "$dir"
  mkdir -p "$dir/target/ci"
  (
    cd "$dir"
    eval "$fn"
    stamp=T rev=R logdir="$dir/target/ci" failed="$1" hard_failed="$1" oracle_dirty=0 KARAT_RESTORE_LOG=/dev/null
    stages=(difftest)
    : >target/ci/history.tsv
    shift
    for m in "$@"; do : >"$logdir/$m"; done
    run_stages() { :; }
    close_window() { :; }
    restore_history() { :; }
    rc=0
    (eval "$tfn13") >"$dir/out.txt" 2>&1 || rc=$?
    echo "$rc $(cut -f3,4 target/ci/history.tsv | tr '\t' ' ')|$(cat "$dir/out.txt")"
  )
}
check "13h override cache" "$(tl13 0 override-cache-oracle)" \
  "0 total tidak-sah|ci: LULUS untuk R, TIDAK SAH untuk gerbang (DIFFTEST_ORACLE_CACHE_CLEAR=0)"
check "13h dua override" "$(tl13 0 override-cache-oracle override-tengah-malam)" \
  "0 total tidak-sah|ci: LULUS untuk R, TIDAK SAH untuk gerbang (KARAT_CI_MIDNIGHT_GUARD=off DIFFTEST_ORACLE_CACHE_CLEAR=0)"
check "13h override cache + GAGAL" "$(tl13 1 override-cache-oracle)" "1 total GAGAL|ci: GAGAL untuk R"
check "13h tanpa override" "$(tl13 0)" "0 total ok|ci: LULUS untuk R"

# --- 11. M5 S22: tahap backup-rt (acceptance 5) asli, tahap latar lain serentak dengan beban tiruan ------------------
bfn="$(sed -n '/^stage_backup-rt() {/,/^}/p; /^acceptance_history() {/,/^}/p' scripts/ci.sh)"
for f in stage_backup-rt acceptance_history; do
  grep -q "^$f() {" <<<"$bfn" || { echo "$f tidak ditemukan di scripts/ci.sh" >&2; exit 1; }
done
check "11 prepare_pair backup-rt membangun karat-cli dan karat-difftest" \
  "$(sed -n '/^prepare_pair() {/,/^}/p' scripts/ci.sh | grep -A2 '^    backup-rt)$' | grep -c 'cargo build -q -p karat-cli -p karat-difftest')" 1
# a5_dir DIR: peta acceptance dan ci-stats.py asli, scripts/acceptance5.sh tiruan (FAKE_SLEEP detik, FAKE_RC_a5) atau,
# dengan CI_PARALLEL_A5_REAL=1, pembungkus skrip asli. Keduanya menulis <logdir>/backup-rt.start/.end untuk overlap.
a5_dir() {
  mkdir -p "$1/scripts/report"
  cp scripts/ci-acceptance-map.tsv "$1/scripts/"
  cp scripts/report/ci-stats.py "$1/scripts/report/"
  if [ "${CI_PARALLEL_A5_REAL:-0}" = 1 ]; then
    cat >"$1/scripts/acceptance5.sh" <<EOF2
#!/usr/bin/env bash
mkdir -p "\$A5_LOG_DIR"
date +%s.%N >"\$A5_LOG_DIR/../backup-rt.start"
rc=0
if [ -n "\${A5_STAGE:-}" ]; then $PWD/scripts/acceptance5.sh || rc=\$?; else $PWD/scripts/acceptance5.sh "\$@" || rc=\$?; fi
date +%s.%N >"\$A5_LOG_DIR/../backup-rt.end"
exit "\$rc"
EOF2
  else
    cat >"$1/scripts/acceptance5.sh" <<'EOF2'
#!/usr/bin/env bash
echo "a5 args=$* KARAT_NO_BUILD=${KARAT_NO_BUILD:-} A5_LOG_DIR=${A5_LOG_DIR:-} stdin=$(readlink /proc/self/fd/0)"
mkdir -p "$A5_LOG_DIR"
date +%s.%N >"$A5_LOG_DIR/../backup-rt.start"
sleep "${FAKE_SLEEP:-1}"
date +%s.%N >"$A5_LOG_DIR/../backup-rt.end"
if [ "${FAKE_RC_a5:-0}" = 0 ]; then printf 'acceptance:5\tok\t1 dtk, tiruan\n'; else printf 'acceptance:5\tGAGAL\ttiruan\n'; fi
exit "${FAKE_RC_a5:-0}"
EOF2
  fi
  chmod +x "$1/scripts/acceptance5.sh"
}
hist11() { cut -f3,4 "$1/target/ci/history.tsv" | grep -v '^prepare:\|^latar:\|^acceptance:' | tr '\t\n' ': ' | sed 's/ $//'; }
a5line() { cut -f3,4 "$1/target/ci/history.tsv" | grep '^acceptance:5' | cut -f2 | cut -d' ' -f1; }
if [ "${CI_PARALLEL_A5_REAL:-0}" = 1 ]; then
  d="$tmp/11r"
  a5_dir "$d"
  read -r f dur < <(FAKE_LOAD=1 FAKE_SLEEP="${CI_PARALLEL_A5_LOAD_SECS:-150}" RUN_CI_EXTRA="$bfn" \
    run_ci "$d" difftest e2e-karat backup-rt rust-db)
  check "11r failed (acceptance5.sh asli)" "$f" 0
  check "11r difftest || backup-rt" "$(overlap "$d" difftest backup-rt)" 1
  check "11r e2e-karat || backup-rt" "$(overlap "$d" e2e-karat backup-rt)" 1
  check "11r rust-db || backup-rt" "$(overlap "$d" rust-db backup-rt)" 1
  check "11r history" "$(hist11 "$d")" "difftest:ok e2e-karat:ok backup-rt:ok rust-db:ok"
  check "11r acceptance:5" "$(a5line "$d")" ok
  echo "11r durasi dinding ${dur} dtk; ringkasan acceptance5.sh:"
  grep -E '^(=== |GAGAL|acceptance:5)' "$d/target/ci/backup-rt.log" || true
  echo "ci-parallel-test: $pass lulus, $fail gagal"
  [ "$fail" = 0 ]
  exit
fi
d="$tmp/11a"
a5_dir "$d"
read -r f dur < <(FAKE_LOAD=1 FAKE_SLEEP=2 RUN_CI_EXTRA="$bfn" run_ci "$d" difftest e2e-karat backup-rt rust-db)
check "11a failed" "$f" 0
check "11a difftest || backup-rt" "$(overlap "$d" difftest backup-rt)" 1
check "11a e2e-karat || backup-rt" "$(overlap "$d" e2e-karat backup-rt)" 1
check "11a rust-db || backup-rt" "$(overlap "$d" rust-db backup-rt)" 1
check "11a durasi dinding < 6 dtk" "$([ "$dur" -lt 6 ] && echo ya || echo "tidak ($dur)")" ya
check "11a history" "$(hist11 "$d")" "difftest:ok e2e-karat:ok backup-rt:ok rust-db:ok"
check "11a acceptance5.sh --ci, KARAT_NO_BUILD=1, log di \$logdir/a5, stdin /dev/null" \
  "$(grep '^a5 ' "$d/target/ci/backup-rt.log")" \
  "a5 args=--ci KARAT_NO_BUILD=1 A5_LOG_DIR=$d/target/ci/a5 stdin=/dev/null"
check "11a baris acceptance:5" "$(cut -f3,4 "$d/target/ci/history.tsv" | grep '^acceptance:')" "acceptance:5	ok 1 dtk, tiruan"
check "11a log backup-rt terpisah" "$(grep -c '^mulai ' "$d/target/ci/backup-rt.log" || true)" 0
d="$tmp/11b"
a5_dir "$d"
read -r f _ < <(FAKE_RC_a5=1 FAKE_SLEEP=1 RUN_CI_EXTRA="$bfn" run_ci "$d" difftest e2e-karat backup-rt rust-db)
check "11b acceptance5.sh gagal: CI gagal" "$f" 1
check "11b tidak menular" "$(hist11 "$d")" "difftest:ok e2e-karat:ok backup-rt:GAGAL rust-db:ok"
check "11b baris acceptance:5 GAGAL" "$(a5line "$d")" GAGAL
d="$tmp/11c"
a5_dir "$d"
read -r f _ < <(FAKE_RC_difftest=1 FAKE_SLEEP=1 RUN_CI_EXTRA="$bfn" run_ci "$d" difftest e2e-karat backup-rt rust-db)
check "11c difftest gagal tidak menular ke backup-rt" "$(hist11 "$d")" "difftest:GAGAL e2e-karat:ok backup-rt:ok rust-db:ok"

echo "ci-parallel-test: $pass lulus, $fail gagal"
[ "$fail" = 0 ]
