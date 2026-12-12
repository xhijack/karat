#!/usr/bin/env bash
# Uji runner tahap scripts/ci.sh untuk K-G2-10 (e2e-karat paralel dengan difftest) dan difftest_bin (catatan review
# G1 bagian 6, B8). Tanpa oracle, Karat, cargo, atau Playwright: fungsi report_stage, run_stage, prepare_pair, run_pair,
# run_stages, writes_oracle, dan difftest_bin diambil apa adanya dari scripts/ci.sh lalu dijalankan di direktori
# sementara dengan tahap tiruan.
#  1. difftest + e2e-karat berjalan bersamaan (durasi dinding < jumlah keduanya), log masing-masing terpisah, satu
#     baris history.tsv per tahap, KARAT_NO_BUILD=1 untuk keduanya dan E2E_KARAT_FORCE=0 serta ALLOW_KARAT_DEV=1 (G3)
#     untuk e2e-karat.
#  2. Kegagalan salah satu tahap (atau persiapan e2e-karat) menggagalkan CI dan tidak menular ke status tahap lain.
#  3. CI_SERIAL=1 dan urutan selain `difftest e2e-karat` berjalan serial.
#  4. difftest_bin dalam konteks `||` gagal bila build gagal, tanpa menjalankan biner lama.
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

fn="$(sed -n '/^writes_oracle() {/p; /^report_stage() {/,/^}/p; /^run_stage() {/,/^}/p; /^prepare_pair() {/,/^}/p;
  /^run_pair() {/,/^}/p; /^run_stages() {/,/^}/p; /^difftest_bin() {/,/^}/p' scripts/ci.sh)"
for f in writes_oracle report_stage run_stage prepare_pair run_pair run_stages difftest_bin; do
  grep -q "^$f() {" <<<"$fn" || { echo "$f tidak ditemukan di scripts/ci.sh" >&2; exit 1; }
done

# run_ci DIR TAHAP...: jalankan run_stages dengan tahap tiruan di DIR; cetak `failed` dan durasi dinding (detik).
# Env tiruan: FAKE_SLEEP (detik per tahap), FAKE_RC_<tahap> (kode keluar), FAKE_PREP_RC (kode keluar persiapan).
run_ci() {
  local dir="$1"
  shift
  mkdir -p "$dir/target/ci"
  (
    cd "$dir"
    eval "$fn"
    stamp=T rev=R logdir="$dir/target/ci"
    failed=0 oracle_dirty=0 pair_pid=
    : >target/ci/history.tsv
    ensure_karat_redis() { :; }
    cargo() { :; }
    stage_fake() {
      local name="$1" rc_var="FAKE_RC_${1//-/_}"
      echo "mulai $name KARAT_NO_BUILD=${KARAT_NO_BUILD:-} E2E_KARAT_FORCE=${E2E_KARAT_FORCE:-} ALLOW_KARAT_DEV=${ALLOW_KARAT_DEV:-}"
      date +%s.%N >"$logdir/$name.start"
      sleep "${FAKE_SLEEP:-1}"
      date +%s.%N >"$logdir/$name.end"
      echo "selesai $name"
      return "${!rc_var:-0}"
    }
    stage_difftest() { stage_fake difftest; }
    stage_e2e-karat() { stage_fake e2e-karat; }
    stage_rust() { stage_fake rust; }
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
hist() { cut -f3,4 "$1/target/ci/history.tsv" | tr '\t\n' ': ' | sed 's/ $//'; }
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
check "1 log e2e-karat: persiapan lalu tahap" "$(grep -o '^karat-env FORCE=1 KARAT_DB=karat_dev\|^selesai e2e-karat' \
  "$d/target/ci/e2e-karat.log" | tr '\n' '|')" "karat-env FORCE=1 KARAT_DB=karat_dev|selesai e2e-karat|"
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

echo "ci-parallel-test: $pass lulus, $fail gagal"
[ "$fail" = 0 ]
