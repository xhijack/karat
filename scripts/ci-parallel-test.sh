#!/usr/bin/env bash
# Test of the stage runner of scripts/ci.sh for K-G2-10 (e2e-karat parallel with difftest), K-G3-6 (e2e-oracle parallel
# with rust), review G3 E-2 (stage process groups and signals), and difftest_bin (note of review G1 section 6, B8).
# Without oracle, Karat, cargo or Playwright: the runner functions (report_stage, run_stage, pair_of, prepare_pair,
# pair_stage, early_start, lane_adopt, run_pair, run_stages, start_group, wait_group, group_alive, kill_groups,
# close_window, install_traps, writes_oracle, difftest_bin, stage_watchdog) are taken as they are from scripts/ci.sh and
# run in a temporary directory with fake stages (fake bg_limit: FAKE_BG_LIMIT / FAKE_BG_LIMIT_<stage>, default 600 s;
# the real bg_limit in case 13).
#  1. difftest + e2e-karat run at the same time (wall time < the sum of both), each with its own log, one
#     history.tsv row per stage, KARAT_NO_BUILD=1 for both and E2E_KARAT_FORCE=0 and ALLOW_KARAT_DEV=1 (G3)
#     for e2e-karat.
#  2. A failure of one stage (or of the e2e-karat preparation) fails the CI and does not spread to the status of the
#     other stage.
#  3. CI_SERIAL=1 and orders other than `difftest e2e-karat` run serially.
#  4. difftest_bin in a `||` context fails if the build fails, without running the old binary.
#  5. K-G3-6: rust + e2e-oracle run at the same time with separate logs and statuses; a failure of one of them
#     fails the CI without spreading; CI_SERIAL=1 is serial; `full` pairs rust/e2e-oracle and difftest/e2e-karat.
#  6. Review G3 E-2: `kill -TERM <pid ci.sh>` while a foreground and a background stage run stops the whole process
#     group of both (marked grandchildren are gone within ±3 seconds, the EXIT trap of the child script runs), also for
#     a single foreground stage; ci.sh exits with 143.
#  7. M4 gate (S18, H8; review G4 C-2): default M6 (M6-D3); apply_milestone_env removes an inherited KARAT_STUB_REPORT
#     and DIFFTEST_KARAT_LOG at a gate >= M4 and refuses KARAT_CI_DB_TESTS=0 without KARAT_CI_ALLOW_NO_DB_TESTS=1;
#     difftest_history takes the H5 mode from the state of the run (`d4_mode` of the summary, or the line `Karat log:`
#     in the stage log) and fails at a gate >= M4 if H5 is off, the summary is missing, or the summary has another gate.
#  8. M5 (docs/m5/plan.md stage S3): O8 one foreground stage + N background stages (`difftest e2e-karat backup-rt`,
#     three concurrently, separate logs and statuses, a failure does not spread, only stages that follow directly in the
#     order of pair_of are paired); O7 e2e-karat preparation without FORCE and the row `prepare:e2e-karat`; W7
#     timing_history and jobs_history; finalize_oracle calls oracle_dirty_clear only if all final steps pass (M5-D5 k).
#  9. M5 stage S3b (docs/m5/plan.md section 3.2 S3b, M5-D4 O4/O8, K-M5-23): the background stage rust-db is paired with
#     difftest and e2e-karat; a background stage records its own duration `background:<stage>` (also when it fails);
#     G1B-5 check_roundtrip_base refuses ROUNDTRIP_SCHEMA_BASE from the env without permission and
#     roundtrip_base_history records it; sides_history records the O4 side mode from the summary; heavy_test_plan,
#     rust_cargo_test and stage_rust-db with a fake `cargo` (heavy tests are deferred only if rust-db is part of the
#     run, no test is left out; a plan that is not equivalent is refused).
# 10. M5 stage G2-fix-c (O2b, M5-D4, K-M5-38/K-M5-40): ci_profile_init (default ciopt for `full`, dev otherwise, other
#     values are refused, KARAT_CI_PROFILE is removed from the env); ciopt_stale_reason of scripts/difftest.sh refuses a
#     stale binary (missing stamp, another rev, changed binary content, source or manifest newer than the stamp, missing
#     dep-info or source; G3-fix-h E11: a stamp without the cfg= fingerprint, rust-toolchain.toml changed or deleted, a
#     new .cargo/config.toml or .cargo/config) and accepts a fresh binary (also when rust-toolchain.toml was only
#     touched); stage_difftest (with a fake difftest.sh) builds ciopt concurrently with the self-check, runs oracle vs
#     Karat with KARAT_CI_PROFILE=ciopt after the build is done, records `difftest:profile`, fails if the build fails,
#     and has no build for the dev profile.
# 11. M5 stage S22 (docs/m5/plan.md section 3.2 S22, O8): the real stage_backup-rt of scripts/ci.sh (with a fake
#     scripts/acceptance5.sh) in `difftest e2e-karat backup-rt rust-db` with the other background stages running
#     concurrently and under a fake CPU load (FAKE_LOAD): `--ci`, KARAT_NO_BUILD=1, A5_LOG_DIR in $logdir/a5, stdin
#     /dev/null, the `acceptance:5` row from the stage log through scripts/ci-acceptance-map.tsv, a failure does not
#     spread, prepare_pair backup-rt builds both binaries. CI_PARALLEL_A5_REAL=1 runs the real scripts/acceptance5.sh
#     instead (evidence for the completion condition of S22; with A5_STAGE/A5_DB/A5_*_PORT of the stage, otherwise the
#     CI ports and DBs of `--ci`), only case 11.
# 12. G4-fix-h (K-M5-74, K-M5-77, K-M5-73 b): the real midnight_guard with a fake clock and the real ci-stats.py
#     (passes, must be rerun, override, wrong value), the refuse-to-start/total `must be rerun`/`invalid` frame of
#     ci.sh, stage_difftest with a fake guard (status 75, row `must be rerun`, row `difftest:offset`), G4A-5
#     stage_e2e-karat without JSON at the M5 gate fails (M4 as before), isolation in `difftest:breakdown`, and
#     oracle_cache_step of scripts/difftest.sh.
# 13. G4-fix-h wave 5b (K-M5-82 c; handoff-wave4 13.14 item 6): a background stage that exceeds its time limit (stuck,
#     also one that catches SIGTERM and exits 0, or ignores SIGTERM) is killed with its process group, recorded as
#     `FAILED time-limit` (stage row and `background:`), and the run does not wait for it; a background stage that ends
#     before the limit (also one that has ended but is not reaped yet) is not touched and its guard does not hold up the
#     run; the real bg_limit with the real ci-stats.py; DIFFTEST_ORACLE_CACHE_CLEAR=0 is recorded as
#     `cleaner:oracle-cache override` and the run total is `invalid` (the real tail of ci.sh).
# Usage: scripts/ci-parallel-test.sh (exit 0 = passed).
set -euo pipefail
cd "$(dirname "$0")/.."
# This test is run by the stage `rust` of scripts/ci.sh; `CI_SERIAL=1 scripts/ci.sh full` (the serial comparison run of
# K-G2-10) passes CI_SERIAL down to here and makes the parallel cases run serially (finding of G3). Case 3 sets it
# itself. group_name: the stage name of start_group in ci.sh; tested with a value from outside in cases 14d2 and 14d3.
# `ci.sh full` exports CI_FULL and the OE slot tokens; unless they are dropped here, the fake foreground stages get a
# time limit (13c, 13d) and the fake backup-rt uses the slot of the parent run (11a). The KARAT_CI_* choices of the
# parent run are not part of the test either.
unset CI_SERIAL group_name CI_FULL CI_NIGHTLY CI_OE1_TOKEN CI_OE2_TOKEN SANDBOX_SLOT_TOKEN KARAT_CI_SELF_ON_LIVE \
  KARAT_CI_PROFILE
tmp="$(mktemp -d "${TMPDIR:-/tmp}/ci-parallel-test.XXXXXX")"
trap 'rm -rf "$tmp"' EXIT
pass=0
fail=0
check() {
  if [ "$2" = "$3" ]; then
    pass=$((pass + 1))
  else
    fail=$((fail + 1))
    echo "FAILED: $1: got [$2], expected [$3]" >&2
  fi
}

# take FILE NAME...: the functions NAME as they are defined in FILE; a name that does not exist stops the test.
take() {
  local file="$1" f def
  shift
  for f in "$@"; do
    def="$(awk -v h="$f() {" 'index($0, h) == 1 { on = 1 } on { print; if (/^}/ || (index($0, h) == 1 && /}$/)) exit }' "$file")"
    [ -n "$def" ] || { echo "$f not found in $file" >&2; exit 1; }
    printf '%s\n' "$def"
  done
}
fn="$(take scripts/ci.sh writes_oracle group_alive history_line milestone_num report_stage run_stage run_expired skip_step \
  front_limit front_start front_end pair_of step_needs prepare_pair timed_pair_stage pair_stage proc_done lane_next \
  lane_done early_start lane_adopt run_pair run_stages lane_empty difftest_bin start_group wait_group kill_groups release_slots close_window \
  install_traps stage_watchdog drop_full_lock)"

ALL_STAGES="oracle rust e2e-oracle audit difftest self-check e2e-karat desk-newsite desk-demo-app newsite backup-rt
scenarios-oe app newsite-oe rust-db rust-cli build release scaffold"
# run_ci DIR STAGE...: runs run_stages with fake stages in DIR; prints `failed` and the wall time (seconds). Env of the
# fakes: FAKE_SLEEP (seconds per stage; FAKE_SLEEP_<stage> overrides it), FAKE_RC_<stage> (exit code), FAKE_PREP_RC
# (exit code of the preparation), FAKE_BG_LIMIT / FAKE_BG_LIMIT_<stage> (time limit of a background stage, default 600
# s), FAKE_EMPTY (stages that call lane_empty), FAKE_MILESTONE (default M5).
run_ci() {
  local dir="$1"
  shift
  mkdir -p "$dir/target/ci"
  (
    cd "$dir"
    eval "$fn"
    stamp=T rev=R logdir="$dir/target/ci"
    failed=0 oracle_dirty=0 MILESTONE="${FAKE_MILESTONE:-M5}"
    stage_groups=() slot_tokens=()
    : >target/ci/history.tsv
    ensure_karat_redis() { :; }
    ensure_pristine_db() { :; }
    oe_list() { :; }
    cargo() { mkdir -p target/debug; : >target/debug/karat-difftest; }
    bg_limit() {
      local v="FAKE_BG_LIMIT_${1//-/_}"
      printf '%s\tfake %s\n' "${!v:-${FAKE_BG_LIMIT:-600}}" "$1"
    }
    stage_fake() {
      local name="$1" rc_var="FAKE_RC_${1//-/_}" sleep_var="FAKE_SLEEP_${1//-/_}"
      echo "start $name KARAT_NO_BUILD=${KARAT_NO_BUILD:-} E2E_KARAT_FORCE=${E2E_KARAT_FORCE:-} ALLOW_KARAT_DEV=${ALLOW_KARAT_DEV:-}"
      date +%s.%N >"$logdir/$name.start"
      if [ "${FAKE_LOAD:-0}" = 1 ]; then
        # Fake load (case 11): two busy cores for FAKE_SLEEP seconds.
        timeout "${FAKE_SLEEP:-1}" sh -c 'while :; do :; done' &
        timeout "${FAKE_SLEEP:-1}" sh -c 'while :; do :; done' &
        wait
      else
        sleep "${!sleep_var:-${FAKE_SLEEP:-1}}"
      fi
      date +%s.%N >"$logdir/$name.end"
      echo "end $name"
      case " ${FAKE_EMPTY:-} " in *" $name "*) lane_empty "$name" fake ;; esac
      return "${!rc_var:-0}"
    }
    for s in $ALL_STAGES; do eval "stage_$s() { stage_fake $s; }"; done
    # Case 11: the real functions of scripts/ci.sh (stage_backup-rt, acceptance_history) override the fakes above.
    [ -z "${RUN_CI_EXTRA:-}" ] || eval "$RUN_CI_EXTRA"
    # The real prepare_pair calls ensure_karat_redis, cargo and karat-env.sh: replaced by a fake karat-env.sh.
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
# The `prepare:` rows (W7) are checked separately in case 8, the `background:` rows (duration of a background stage,
# S3b) in case 9.
hist() { cut -f3,4 "$1/target/ci/history.tsv" | grep -v '^prepare:\|^background:' | tr '\t\n' ': ' | sed 's/ $//'; }
overlap() {
  # 1 if the times of the two stages overlap.
  awk -v s1="$(cat "$1/target/ci/$2.start")" -v e1="$(cat "$1/target/ci/$2.end")" \
    -v s2="$(cat "$1/target/ci/$3.start")" -v e2="$(cat "$1/target/ci/$3.end")" \
    'BEGIN { print (s1 < e2 && s2 < e1) ? 1 : 0 }'
}

# --- Cases 1-3, 5, 8, 9: all run_ci concurrently (S4 M6: in order before, 40 s) ------------------------------------
# Every run has its own directory in $tmp/<case>; `<failed> <duration>` in $tmp/<case>.res, read by its case below.
# The `full` order in ci.sh is read as it is (case 5f).
full="$(sed -n 's/^\[ "\${stages\[\*\]}" = full \] && stages=(\(.*\))$/\1/p' scripts/ci.sh)"
FAKE_SLEEP=2 run_ci "$tmp/1" difftest e2e-karat >"$tmp/1.res" &
FAKE_RC_e2e_karat=3 run_ci "$tmp/2a" difftest e2e-karat >"$tmp/2a.res" &
FAKE_RC_difftest=1 run_ci "$tmp/2b" difftest e2e-karat >"$tmp/2b.res" &
FAKE_PREP_RC=1 run_ci "$tmp/2c" difftest e2e-karat >"$tmp/2c.res" &
FAKE_RC_difftest=1 FAKE_RC_e2e_karat=2 run_ci "$tmp/2d" difftest e2e-karat >"$tmp/2d.res" &
CI_SERIAL=1 run_ci "$tmp/3a" difftest e2e-karat >"$tmp/3a.res" &
run_ci "$tmp/3b" e2e-karat rust difftest >"$tmp/3b.res" &
FAKE_SLEEP=2 run_ci "$tmp/5" rust e2e-oracle >"$tmp/5.res" &
FAKE_RC_e2e_oracle=4 run_ci "$tmp/5a" rust e2e-oracle >"$tmp/5a.res" &
FAKE_RC_rust=1 run_ci "$tmp/5b" rust e2e-oracle >"$tmp/5b.res" &
FAKE_RC_rust=1 FAKE_RC_e2e_oracle=2 run_ci "$tmp/5c" rust e2e-oracle >"$tmp/5c.res" &
CI_SERIAL=1 run_ci "$tmp/5d" rust e2e-oracle >"$tmp/5d.res" &
run_ci "$tmp/5e" e2e-oracle rust >"$tmp/5e.res" &
FAKE_SLEEP=0.6 run_ci "$tmp/5f" $full >"$tmp/5f.res" &
FAKE_SLEEP=2 run_ci "$tmp/8a" difftest e2e-karat backup-rt >"$tmp/8a.res" &
FAKE_RC_backup_rt=4 run_ci "$tmp/8b" difftest e2e-karat backup-rt >"$tmp/8b.res" &
FAKE_PREP_RC=1 run_ci "$tmp/8c" difftest e2e-karat backup-rt >"$tmp/8c.res" &
FAKE_SLEEP=1 run_ci "$tmp/8d" difftest backup-rt >"$tmp/8d.res" &
FAKE_SLEEP=1 run_ci "$tmp/8e" difftest backup-rt e2e-karat >"$tmp/8e.res" &
CI_SERIAL=1 FAKE_SLEEP=1 run_ci "$tmp/8f" difftest e2e-karat backup-rt >"$tmp/8f.res" &
FAKE_SLEEP=1 run_ci "$tmp/9a" difftest e2e-karat rust-db >"$tmp/9a.res" &
FAKE_RC_rust_db=3 run_ci "$tmp/9b" difftest e2e-karat rust-db >"$tmp/9b.res" &
CI_SERIAL=1 FAKE_SLEEP=1 run_ci "$tmp/9c" difftest e2e-karat rust-db >"$tmp/9c.res" &
wait

# --- 1. Parallel, both pass -------------------------------------------------------------------------------------
d="$tmp/1"
read -r f dur <"$d.res"
check "1 failed" "$f" 0
check "1 overlap" "$(overlap "$d" difftest e2e-karat)" 1
check "1 wall time < 4 s" "$([ "$dur" -lt 4 ] && echo yes || echo "no ($dur)")" yes
check "1 history" "$(hist "$d")" "difftest:ok e2e-karat:ok"
check "1 log of difftest only has difftest" "$(grep -c 'e2e-karat\|karat-env' "$d/target/ci/difftest.log" || true)" 0
check "1 log of e2e-karat: preparation (O7 without FORCE), then the stage" "$(grep -o '^karat-env FORCE=0 KARAT_DB=karat_dev\|^end e2e-karat' \
  "$d/target/ci/e2e-karat.log" | tr '\n' '|')" "karat-env FORCE=0 KARAT_DB=karat_dev|end e2e-karat|"
check "1 env e2e-karat" "$(grep '^start' "$d/target/ci/e2e-karat.log")" \
  "start e2e-karat KARAT_NO_BUILD=1 E2E_KARAT_FORCE=0 ALLOW_KARAT_DEV=1"
check "1 env difftest" "$(grep '^start' "$d/target/ci/difftest.log")" \
  "start difftest KARAT_NO_BUILD=1 E2E_KARAT_FORCE= ALLOW_KARAT_DEV="

# --- 2. Failure of one of the stages ---------------------------------------------------------------------------
d="$tmp/2a"
read -r f _ <"$d.res"
check "2a failed (e2e-karat fails)" "$f" 1
check "2a history" "$(hist "$d")" "difftest:ok e2e-karat:FAILED"
d="$tmp/2b"
read -r f _ <"$d.res"
check "2b failed (difftest fails)" "$f" 1
check "2b history" "$(hist "$d")" "difftest:FAILED e2e-karat:ok"
d="$tmp/2c"
read -r f _ <"$d.res"
check "2c failed (preparation fails)" "$f" 1
check "2c history" "$(hist "$d")" "difftest:ok e2e-karat:FAILED"
check "2c e2e-karat not run" "$([ -e "$d/target/ci/e2e-karat.start" ] && echo ran || echo no)" no
d="$tmp/2d"
read -r f _ <"$d.res"
check "2d failed (both fail)" "$f" 1
check "2d history" "$(hist "$d")" "difftest:FAILED e2e-karat:FAILED"

# --- 3. Serial ---------------------------------------------------------------------------------------------------
d="$tmp/3a"
read -r f _ <"$d.res"
check "3a CI_SERIAL failed" "$f" 0
check "3a CI_SERIAL no overlap" "$(overlap "$d" difftest e2e-karat)" 0
check "3a CI_SERIAL without the preparation and the parallel env" "$(grep -c 'karat-env\|KARAT_NO_BUILD=1' "$d/target/ci/e2e-karat.log" \
  || true)" 0
d="$tmp/3b"
read -r f _ <"$d.res"
check "3b another order is serial" "$(overlap "$d" difftest e2e-karat)" 0
check "3b history" "$(hist "$d")" "e2e-karat:ok rust:ok difftest:ok"

# --- 4. difftest_bin: the build fails in a || context --------------------------------------------------------------
d="$tmp/4"
mkdir -p "$d/target/debug" "$d/bin"
printf '#!/usr/bin/env bash\necho ran >"%s/ran"\n' "$d" >"$d/target/debug/karat-difftest"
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
  echo "$rc $([ -e "$d/ran" ] && echo ran || echo no)"
)"
check "4 build fails" "$r" "1 no"
r="$(
  cd "$d"
  eval "$fn"
  PATH="$d/bin:$PATH"
  rc=0
  difftest_bin counters || rc=$?
  echo "$rc $([ -e "$d/ran" ] && echo ran || echo no)"
)"
check "4 build passes" "$r" "0 ran"

# --- 5. K-G3-6: e2e-oracle parallel with rust -------------------------------------------------------------------------
d="$tmp/5"
read -r f dur <"$d.res"
check "5 failed" "$f" 0
check "5 overlap" "$(overlap "$d" rust e2e-oracle)" 1
check "5 wall time < 4 s" "$([ "$dur" -lt 4 ] && echo yes || echo "no ($dur)")" yes
check "5 history" "$(hist "$d")" "rust:ok e2e-oracle:ok"
check "5 log of rust only has rust" "$(grep -c 'e2e-oracle\|karat-env' "$d/target/ci/rust.log" || true)" 0
check "5 log of e2e-oracle without the e2e-karat preparation" "$(grep -c 'karat-env\|rust' "$d/target/ci/e2e-oracle.log" || true)" 0
check "5 env e2e-oracle" "$(grep '^start' "$d/target/ci/e2e-oracle.log")" \
  "start e2e-oracle KARAT_NO_BUILD= E2E_KARAT_FORCE= ALLOW_KARAT_DEV="
check "5 env rust" "$(grep '^start' "$d/target/ci/rust.log")" "start rust KARAT_NO_BUILD= E2E_KARAT_FORCE= ALLOW_KARAT_DEV="
d="$tmp/5a"
read -r f _ <"$d.res"
check "5a failed (e2e-oracle fails)" "$f" 1
check "5a history" "$(hist "$d")" "rust:ok e2e-oracle:FAILED"
d="$tmp/5b"
read -r f _ <"$d.res"
check "5b failed (rust fails)" "$f" 1
check "5b history" "$(hist "$d")" "rust:FAILED e2e-oracle:ok"
d="$tmp/5c"
read -r f _ <"$d.res"
check "5c failed (both fail)" "$f" 1
check "5c history" "$(hist "$d")" "rust:FAILED e2e-oracle:FAILED"
d="$tmp/5d"
read -r f _ <"$d.res"
check "5d CI_SERIAL failed" "$f" 0
check "5d CI_SERIAL no overlap" "$(overlap "$d" rust e2e-oracle)" 0
d="$tmp/5e"
read -r f _ <"$d.res"
check "5e the reverse order is serial" "$(overlap "$d" rust e2e-oracle)" 0
# The `full` order pairs both pairs.
check "5f full order" "$full" "$(tr '\n' ' ' <<<"$ALL_STAGES" | sed 's/ $//')"
d="$tmp/5f"
# shellcheck disable=SC2086
read -r f _ <"$d.res"
check "5f full failed" "$f" 0
check "5f full history" "$(hist "$d")" \
  "$(for s in $ALL_STAGES; do printf '%s:ok ' "$s"; done | sed 's/ $//')"
check "5f full rust || e2e-oracle" "$(overlap "$d" rust e2e-oracle)" 1
check "5f full difftest || e2e-karat" "$(overlap "$d" difftest e2e-karat)" 1
check "5f full difftest || rust-db (O8, S3b)" "$(overlap "$d" difftest rust-db)" 1
check "5f full rust-cli || rust-db and e2e-karat (S17 M6)" "$(overlap "$d" rust-cli rust-db)$(overlap "$d" rust-cli e2e-karat)" 11
check "5f full difftest || backup-rt (O8, S22)" "$(overlap "$d" difftest backup-rt)" 1
check "5f full audit after e2e-oracle" "$(overlap "$d" audit e2e-oracle)" 0
check "5f full difftest || self-check (O9)" "$(overlap "$d" difftest self-check)" 1
check "5f full difftest || build (O10)" "$(overlap "$d" difftest build)" 1
# Every lane step starts after its predecessor in the same lane is done (O10).
check "5f full lane chains in order" "$(
  for l in "e2e-karat desk-newsite desk-demo-app newsite" "backup-rt scenarios-oe app newsite-oe" "build release scaffold"; do
    prev=
    for s in $l; do
      [ -z "$prev" ] || awk -v a="$(cat "$d/target/ci/$prev.end")" -v b="$(cat "$d/target/ci/$s.start")" -v n="$prev>$s" \
        'BEGIN { if (b < a) printf "%s ", n }'
      prev="$s"
    done
  done
)" ""

# --- 8. M5: O8 three stages, O7, W7 -------------------------------------------------------------------------------
d="$tmp/8a"
read -r f dur <"$d.res"
check "8a failed" "$f" 0
check "8a difftest || e2e-karat" "$(overlap "$d" difftest e2e-karat)" 1
check "8a difftest || backup-rt" "$(overlap "$d" difftest backup-rt)" 1
check "8a e2e-karat || backup-rt" "$(overlap "$d" e2e-karat backup-rt)" 1
check "8a wall time < 5 s" "$([ "$dur" -lt 5 ] && echo yes || echo "no ($dur)")" yes
check "8a history" "$(hist "$d")" "difftest:ok e2e-karat:ok backup-rt:ok"
check "8a row prepare:e2e-karat" "$(cut -f3,4 "$d/target/ci/history.tsv" | grep -c '^prepare:e2e-karat	ok$')" 1
check "8a log of backup-rt is separate" "$(grep -c 'difftest\|e2e-karat' "$d/target/ci/backup-rt.log" || true)" 0
d="$tmp/8b"
read -r f _ <"$d.res"
check "8b backup-rt fails" "$f" 1
check "8b does not spread" "$(hist "$d")" "difftest:ok e2e-karat:ok backup-rt:FAILED"
d="$tmp/8c"
read -r f _ <"$d.res"
check "8c e2e-karat preparation fails: backup-rt still runs" "$(hist "$d")" "difftest:ok e2e-karat:FAILED backup-rt:ok"
check "8c prepare row FAILED" "$(cut -f3,4 "$d/target/ci/history.tsv" | grep -c '^prepare:e2e-karat	FAILED$')" 1
d="$tmp/8d"
read -r f _ <"$d.res"
check "8d difftest + backup-rt alone are paired" "$(overlap "$d" difftest backup-rt)" 1
d="$tmp/8e"
read -r f _ <"$d.res"
check "8e order differs from pair_of: e2e-karat serial" "$(overlap "$d" difftest e2e-karat)" 0
check "8e backup-rt still paired" "$(overlap "$d" difftest backup-rt)" 1
d="$tmp/8f"
read -r f _ <"$d.res"
check "8f CI_SERIAL serial" "$(overlap "$d" difftest backup-rt)$(overlap "$d" difftest e2e-karat)" 00
# W7: timing_history and jobs_history.
wfn="$(sed -n '/^summary_get() {/p; /^timing_history() {/,/^}/p; /^jobs_history() {/,/^}/p' scripts/ci.sh)"
for f in summary_get timing_history jobs_history; do
  grep -q "^$f() {" <<<"$wfn" || { echo "$f not found in scripts/ci.sh" >&2; exit 1; }
done
w7() {
  (
    eval "$wfn"
    h="$tmp/8-history.tsv"
    : >"$h"
    history_line() { printf '%s\t%s\t%s\n' "$1" "$2" "${3:-}" >>"$h"; }
    printf 'restore-oracle\t12.5\treset\nrestore-karat\t3.0\tfallback\n' >"$tmp/8-timing.tsv"
    printf 'ok\t1\njobs_wait_count\t42\njobs_wait_seconds\t9.5\njobs_memo_hits\t17\njobs_fallback_reads\t0\n' \
      >"$tmp/8-sum.tsv"
    printf 'reset_count\t70\nreset_seconds\t30.2\nend_pause_seconds\t107.6\nfull_dbdiff_seconds\t20.1\nproperty_seconds\t35.0\n' \
      >>"$tmp/8-sum.tsv"
    printf 'myisam_mode\treport\nmyisam_report_scenarios\t2\nmyisam_report_lines\t5\n' >>"$tmp/8-sum.tsv"
    timing_history "$tmp/8-timing.tsv" self-check
    timing_history "$tmp/8-missing.tsv" self-check
    jobs_history "$tmp/8-sum.tsv" oracle-vs-karat
    jobs_history "$tmp/8-missing.tsv" oracle-vs-karat
    tr '\t\n' ':|' <"$h"
  )
}
check "8g W7 history" "$(w7)" \
  "difftest:restore-oracle:reset self-check:12.5s|difftest:restore-karat:fallback self-check:3.0s|difftest:jobs-wait:oracle-vs-karat 42 wait, memo 17, old probe 0:9.5s|difftest:myisam:report oracle-vs-karat 2 scenarios, 5 report lines:|difftest:breakdown:oracle-vs-karat reset=70x/30.2s end_pause=107.6s full_dbdiff=20.1s property=35.0s:|"
# K-M5-61 e (G4): the keys of the log barrier O5 (log_barrier_*, G3-fix-h) are part of the row difftest:breakdown if the
# summary has them.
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
    grep difftest:breakdown "$h" | tr '\t\n' ':|'
  )
}
check "8h W7 log_barrier" "$(w7_barrier)" \
  "difftest:breakdown:self-check reset=3x/1.5s end_pause=4.0s full_dbdiff=0.0s property=0.0s log_barrier=538x/12.3s/0failed|"
# Handoff-wave2 section 9 item 6 (G2-fix-c): the row difftest:myisam names the W4 mode. Mode gate (default since S9) is
# no longer written as "report"; an old summary without the key myisam_mode is marked `?`.
myisam_mode_case() {
  (
    eval "$wfn"
    h="$tmp/8m-history.tsv"
    : >"$h"
    history_line() { printf '%s\t%s\n' "$1" "$2" >>"$h"; }
    printf 'jobs_wait_count\t0\njobs_wait_seconds\t0.0\njobs_memo_hits\t0\njobs_fallback_reads\t0\n' >"$tmp/8m-gate.tsv"
    cp "$tmp/8m-gate.tsv" "$tmp/8m-old.tsv"
    printf 'myisam_mode\tgate\nmyisam_report_scenarios\t0\nmyisam_report_lines\t0\n' >>"$tmp/8m-gate.tsv"
    printf 'myisam_report_scenarios\t0\nmyisam_report_lines\t0\n' >>"$tmp/8m-old.tsv"
    jobs_history "$tmp/8m-gate.tsv" self-check
    jobs_history "$tmp/8m-old.tsv" oracle-vs-karat
    grep '^difftest:myisam' "$h" | tr '\t\n' ':|'
  )
}
check "8m difftest:myisam names the mode" "$(myisam_mode_case)" \
  "difftest:myisam:gate self-check 0 scenarios, 0 report lines|difftest:myisam:? oracle-vs-karat 0 scenarios, 0 report lines|"
# O1 (S2): finalize_oracle verifies that the oracle DB = pristine (reset-db --verify-only, the manifest if it exists).
check "8h finalize_oracle reset-db --verify-only" \
  "$(sed -n '/^finalize_oracle() {/,/^}/p' scripts/ci.sh | grep -c 'reset-db --admin-db\|--target "\$db" --pristine "\$pristine" --verify-only')" 2
# restore_history: rows restore:fallback (S2 KARAT_RESTORE_LOG) into history.tsv.
rfn="$(sed -n '/^restore_history() {/,/^}/p' scripts/ci.sh)"
check "8i restore_history" "$(
  eval "$rfn"
  h="$tmp/8i-history.tsv"
  : >"$h"
  history_line() { printf '%s\t%s\n' "$1" "$2" >>"$h"; }
  printf 'restore:fallback\tkarat_dev\tschema fingerprint of tabKT Simple differs\n' >"$tmp/8i-restore.tsv"
  restore_history "$tmp/8i-restore.tsv"
  restore_history "$tmp/8i-missing.tsv"
  tr '\t\n' ':|' <"$h"
)" "restore:fallback:karat_dev schema fingerprint of tabKT Simple differs|"
# M5-D5 k: oracle_dirty_clear only if all final steps pass.
check "8h finalize_oracle calls oracle_dirty_clear only if rc is 0" \
  "$(sed -n '/^finalize_oracle() {/,/^}/p' scripts/ci.sh | grep -c 'if \[ "\$rc" = 0 \] && declare -F oracle_dirty_clear')" 1

# --- 9. M5 S3b: background stages rust-db (O8) and rust-cli (S17 M6), duration of background stages, G1B-5, O4 side
#     mode, plan of the heavy DB tests -------------------------------------------------------------------------------
d="$tmp/9a"
read -r f _ <"$d.res"
check "9a failed" "$f" 0
check "9a difftest || rust-db" "$(overlap "$d" difftest rust-db)" 1
check "9a e2e-karat || rust-db" "$(overlap "$d" e2e-karat rust-db)" 1
check "9a history" "$(hist "$d")" "difftest:ok e2e-karat:ok rust-db:ok"
check "9a background rows" "$(cut -f3,4 "$d/target/ci/history.tsv" | grep '^background:' | tr '\t\n' ':|')" \
  "background:e2e-karat:ok|background:rust-db:ok|"
check "9a own duration of a background stage" \
  "$(awk -F'\t' '$3 == "background:rust-db" { print ($5 == "1s" || $5 == "2s") ? "yes" : "no " $5 }' "$d/target/ci/history.tsv")" yes
d="$tmp/9b"
read -r f _ <"$d.res"
check "9b rust-db fails" "$f" 1
check "9b does not spread" "$(hist "$d")" "difftest:ok e2e-karat:ok rust-db:FAILED"
check "9b background row FAILED is still recorded" \
  "$(cut -f3,4 "$d/target/ci/history.tsv" | grep -c '^background:rust-db	FAILED$')" 1
d="$tmp/9c"
read -r f _ <"$d.res"
check "9c CI_SERIAL serial, no background row" \
  "$(overlap "$d" difftest rust-db)$(cut -f3 "$d/target/ci/history.tsv" | grep -c '^background:' || true)" 00
# G1B-5: ROUNDTRIP_SCHEMA_BASE.
gfn="$(sed -n '/^check_roundtrip_base() {/,/^}/p; /^roundtrip_base_history() {/,/^}/p; /^sides_history() {/,/^}/p;
  /^summary_get() {/p' scripts/ci.sh)"
for f in check_roundtrip_base roundtrip_base_history sides_history summary_get; do
  grep -q "^$f() {" <<<"$gfn" || { echo "$f not found in scripts/ci.sh" >&2; exit 1; }
done
# rb: check_roundtrip_base with the caller's env; prints `<status> <value in the child process>` and the history rows.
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
check "9d without ROUNDTRIP_SCHEMA_BASE" "$(env -u ROUNDTRIP_SCHEMA_BASE bash -c "$(declare -f rb); gfn=\$1 tmp=\$2 rb" _ "$gfn" "$tmp")" \
  "0 - "
check "9d empty value is dropped" "$(ROUNDTRIP_SCHEMA_BASE= rb)" "0 - "
check "9d pristine is refused" "$(ROUNDTRIP_SCHEMA_BASE=pristine rb)" "2 pristine "
check "9d message names G1B-5" "$(grep -c 'G1B-5' "$tmp/9-err.txt")" 1
check "9d another DB name is refused too" "$(ROUNDTRIP_SCHEMA_BASE=karat_pristine rb | cut -d' ' -f1)" 2
check "9d emergency permission: passed on and recorded" \
  "$(ROUNDTRIP_SCHEMA_BASE=pristine KARAT_CI_ALLOW_ROUNDTRIP_SCHEMA_BASE=1 rb)" \
  "0 pristine difftest:roundtrip-base:pristine (KARAT_CI_ALLOW_ROUNDTRIP_SCHEMA_BASE=1, G1B-5)|"
check "9d stage_difftest calls roundtrip_base_history before roundtrip.sh" \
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
printf 'ok\t1\nsides_mode\tconcurrent\nconcurrent_steps\t2345\n' >"$tmp/9-sum.tsv"
check "9e mode concurrent" "$(sh9 "$tmp/9-sum.tsv")" "difftest:sides:concurrent 2345 steps concurrent|"
printf 'ok\t1\nsides_mode\tserial\nconcurrent_steps\t0\n' >"$tmp/9-sum.tsv"
check "9e the way back through the env is marked" "$(DIFFTEST_SERIAL_SIDES=1 sh9 "$tmp/9-sum.tsv")" \
  "difftest:sides:serial 0 steps concurrent (DIFFTEST_SERIAL_SIDES=1)|"
printf 'ok\t1\n' >"$tmp/9-sum.tsv"
check "9e old summary without sides_mode" "$(sh9 "$tmp/9-sum.tsv")" ""
check "9e missing summary" "$(sh9 "$tmp/9-missing.tsv")" ""
check "9e stage_difftest calls sides_history" \
  "$(sed -n '/^stage_difftest() {/,/^}/p' scripts/ci.sh | grep -c '^    sides_history "\$sum"$')" 1
# The plan of the heavy DB tests with a fake `cargo` (an executable in PATH: nice and env call it too).
hfn="$(take scripts/ci.sh heavy_test_plan heavy_cargo_test rust_cargo_test heavy_stage stage_rust-db stage_rust-cli)"
defer9="$(sed -n '/^CI_HEAVY_DEFER=/,/^for s in /p' scripts/ci.sh)"
lists9="$(sed -n '/^CI_HEAVY_DB_TESTS="/,/"$/p; /^CI_HEAVY_CLI_TESTS="/p; /^CI_INLINE_TESTS="/p' scripts/ci.sh)"
mkdir -p "$tmp/9bin"
cat >"$tmp/9bin/cargo" <<'EOF2'
#!/usr/bin/env bash
echo "${KARAT_JOBS_BACKEND:+$KARAT_JOBS_BACKEND }$*" >>"$FAKE_CARGO_LOG"
[ "$1" = metadata ] && cat "$FAKE_CARGO_META"
case "$*" in
  test*--no-run) exit "${FAKE_BUILD_RC:-0}" ;;
  test*) exit "${FAKE_TEST_RC:-0}" ;;
esac
EOF2
chmod +x "$tmp/9bin/cargo"
meta() { # meta EXTRA-TARGETS-JSON: fake metadata of karat-cli (bin + three tests) and karat-db (lib + two tests)
  printf '{"packages":[{"name":"karat-db","targets":[{"kind":["lib"],"name":"karat_db","test":true,"doctest":true},'
  printf '{"kind":["test"],"name":"query_db","test":true},{"kind":["test"],"name":"schema_db","test":true}%s]},' "$1"
  printf '{"name":"karat-cli","targets":[{"kind":["bin"],"name":"karat","test":true},'
  printf '{"kind":["test"],"name":"stub_registry","test":true},{"kind":["test"],"name":"release","test":true},'
  printf '{"kind":["test"],"name":"wizard_db","test":true}]}]}\n'
}
# hp FUNCTION ARG...: runs a plan function with the fake cargo; prints `<status>|<log cargo>|<history>`. STAGES9 = the
# list of stages of that run, MUTATION9 = a sed command on the function body, LOG9 = $logdir.
hp() {
  (
    eval "$(sed "${MUTATION9:-}" <<<"$hfn")"
    export PATH="$tmp/9bin:$PATH" FAKE_CARGO_LOG="$tmp/9-cargo.log" FAKE_CARGO_META="$tmp/9-meta.json"
    unset KARAT_JOBS_BACKEND KARAT_CI_DB KARAT_CI_SITES_DIR
    : >"$FAKE_CARGO_LOG"
    h="$tmp/9h-history.tsv"
    : >"$h"
    history_line() { printf '%s\t%s\n' "$1" "$2" >>"$h"; }
    ci_db_test_env() { echo "ci_db_test_env $1 ${KARAT_CI_DB:-} ${KARAT_CI_SITES_DIR:-}" >>"$FAKE_CARGO_LOG"; }
    acceptance_history() { echo "acceptance_history $*" >>"$FAKE_CARGO_LOG"; }
    CI_HEAVY_DB_TESTS="${FAKE_HEAVY-karat-db:schema_db}" CI_HEAVY_CLI_TESTS="${FAKE_CLI-karat-cli:release karat-cli:wizard_db}"
    CI_INLINE_TESTS=karat-cli:release RUST_CLI_START="${START9:-bundle}"
    logdir="${LOG9:-$tmp}" MILESTONE=M4
    read -r -a stages <<<"${STAGES9:-rust}"
    eval "$defer9"
    # Like start_group: `set -e` applies inside a stage.
    set +e
    (set -e; "$@") >"$tmp/9-out.txt" 2>&1
    st=$?
    echo "$st|$(tr '\n' ';' <"$FAKE_CARGO_LOG")|$(tr '\t\n' ':;' <"$h")"
  )
}
all9="rust rust-db rust-cli"
m9='metadata --no-deps --format-version 1;'
rest9='test --no-fail-fast --workspace --lib --bins --test stub_registry --test query_db;'
meta "" >"$tmp/9-meta.json"
check "9f plan: the step of every heavy test, and the rest of the tests" "$(hp heavy_test_plan | cut -d'|' -f1); $(tr '\n' ';' <"$tmp/9-out.txt")" \
  "0; heavy rust-cli karat-cli:release;heavy rust-cli karat-cli:wizard_db;heavy rust-db karat-db:schema_db;tests stub_registry query_db;"
check "9f stage rust in a run with both steps: the rest of the tests, then --doc" \
  "$(STAGES9=$all9 hp rust_cargo_test)" \
  "0|$m9${rest9}test --workspace --doc;|rust:heavy-tests:deferred: rust-cli=karat-cli:release rust-cli=karat-cli:wizard_db rust-db=karat-db:schema_db;"
check "9f stage rust alone: all tests here, release still inline" "$(hp rust_cargo_test)" \
  "0|$m9${rest9}test --no-fail-fast --workspace --test wizard_db --test schema_db;\
inline test --no-fail-fast --workspace --test release;test --workspace --doc;|"
check "9f rust-db: nice compilation for both steps, then its own tests" "$(STAGES9=$all9 hp stage_rust-db)" \
  "0|${m9}ci_db_test_env rust-db  ;test -q --workspace --test release --test wizard_db --test schema_db --no-run;\
test --no-fail-fast --workspace --test schema_db;acceptance_history karat  gated $tmp/rust-db.log;|rust-db:tests:karat-db:schema_db;"
check "9f rust-cli: its own DB" "$(STAGES9=rust-cli hp stage_rust-cli)" \
  "0|${m9}ci_db_test_env rust-cli karat_citest_m6cli var/sites-citest-m6cli;test -q --workspace --test release --test wizard_db --no-run;\
test --no-fail-fast --workspace --test wizard_db;inline test --no-fail-fast --workspace --test release;|\
rust-cli:start:bundle;rust-cli:tests:karat-cli:release karat-cli:wizard_db;"
check "9f a failing test fails the stage, the tests after it still run" "$(FAKE_TEST_RC=1 hp rust_cargo_test)" \
  "1|$m9${rest9}test --no-fail-fast --workspace --test wizard_db --test schema_db;\
inline test --no-fail-fast --workspace --test release;test --workspace --doc;|"
check "9f a failing test of a background step fails that step" "$(FAKE_TEST_RC=1 STAGES9=rust-cli hp stage_rust-cli | cut -d'|' -f1,3) \
$(grep -c '^\(inline \)\?test --no-fail-fast' "$tmp/9-cargo.log") $(FAKE_TEST_RC=1 hp stage_rust-db | cut -d'|' -f1,3)" \
  "1|rust-cli:start:bundle; 2 1|"
check "9f a failing compilation stops the step" "$(FAKE_BUILD_RC=1 hp stage_rust-db | cut -d'|' -f1,3) $(grep -c \
  '^test --no-fail-fast' "$tmp/9-cargo.log" || true)" "1| 0"

# cover9 STAGE: runs the Rust test stages in that list in order; prints the targets that do not run exactly once.
cover9() {
  local s
  for s in $1; do
    case "$s" in rust) STAGES9=$1 hp rust_cargo_test ;; rust-db | rust-cli) STAGES9=$1 hp "stage_$s" ;; esac
  done | tr ';|' '\n\n' | grep '^\(inline \)\?test ' | grep -v -- ' --no-run$' | grep -oE -- '--(lib|bins|doc)|--test [^ ]+' | sort |
    diff <(printf '%s\n' --lib --bins --doc '--test '{query_db,schema_db,stub_registry,release,wizard_db} | sort) - |
    sed -n 's/^< --\(test \)\?/lost:/p; s/^> --\(test \)\?/twice:/p' | tr '\n' ' ' || true
}
for t in rust "rust rust-db" "rust rust-cli" "$all9" "$full"; do
  check "9f every test exactly once: $t" "$(cover9 "$t")" ""
done
# Mutations: cover9 catches a test that is lost or runs twice.
mutation9() { # mutation9 NAME SED STAGES EXPECTED
  check "9f mutation $1 changes the code" "$([ "$(sed "$2" <<<"$hfn")" != "$hfn" ] && echo yes)" yes
  check "9f mutation $1 is caught" "$(MUTATION9=$2 cover9 "$3")" "$4"
}
mutation9 "stage rust drops the tests that are not deferred" 's/here+=("$item")/:/' "rust rust-db" "lost:release lost:wizard_db "
mutation9 "stage rust defers the tests of a step that is not in the run" 's/^    case "$CI_HEAVY_DEFER " in/    case " rust-db rust-cli " in/' \
  "rust rust-cli" "lost:schema_db "
mutation9 "stage rust defers nothing" 's/^    case "$CI_HEAVY_DEFER " in/    case "" in/' "$all9" \
  "twice:release twice:schema_db twice:wizard_db "
mutation9 "a step runs the tests of another step" 's/\[ "$step" != "$stage" \] || //' "$all9" \
  "twice:release twice:schema_db twice:wizard_db "
mutation9 "the inline tests are not run" 's/inline+=(--test .*/: ;;/' "$all9" "lost:release "
mutation9 "rust-cli empty" 's/^  heavy_stage rust-cli$/  :/' "$all9" "lost:release lost:wizard_db "

check "9g no heavy tests: all tests in the stage rust" "$(FAKE_HEAVY='' FAKE_CLI='' STAGES9=$all9 hp rust_cargo_test)" \
  "0|${m9}test --no-fail-fast --workspace --lib --bins --test stub_registry --test release --test wizard_db --test query_db \
--test schema_db;test --workspace --doc;|"
check "9g no heavy tests: rust-db and rust-cli only record" \
  "$(FAKE_HEAVY='' hp stage_rust-db) $(FAKE_CLI='' hp stage_rust-cli)" \
  "0|${m9}acceptance_history karat  gated $tmp/rust-db.log;|rust-db:tests:none in HEAD; \
0|$m9|rust-cli:start:bundle;rust-cli:tests:none in HEAD;"
# S4 M6: a stale or duplicate list of heavy tests is refused in every stage (before, a lost test was silently not run).
for t in "rust_cargo_test FAKE_HEAVY=karat-db:lost_db rust-db" "rust_cargo_test FAKE_CLI=karat-cli:lost_db rust-cli" \
  "stage_rust-db FAKE_CLI=karat-cli:lost_db rust-cli" "stage_rust-cli FAKE_HEAVY=karat-db:lost_db rust-db"; do
  read -r f e l <<<"$t"
  check "9g missing heavy test is refused $f ($l)" "$(export "$e" && hp "$f" | cut -d'|' -f1,2) $(grep -c \
    "${e#*=} (in the test list of $l but not in the workspace)" "$tmp/9-out.txt")" "1|$m9 1"
done
check "9g duplicate heavy test is refused" \
  "$(FAKE_HEAVY="karat-db:schema_db karat-db:schema_db" hp heavy_test_plan | cut -d'|' -f1)" 1
check "9g a test in both lists is refused" \
  "$(FAKE_CLI="karat-db:schema_db" hp heavy_test_plan | cut -d'|' -f1) $(grep -c \
  'karat-db:schema_db (twice in the list of heavy tests)' "$tmp/9-out.txt")" "1 1"
meta ',{"kind":["example"],"name":"sample","test":true}' >"$tmp/9-meta.json"
check "9h an example with test = true is refused (the coverage changes)" \
  "$(hp rust_cargo_test | cut -d'|' -f1,2)" "1|$m9"
meta ',{"kind":["bin"],"name":"tool","test":false}' >"$tmp/9-meta.json"
check "9h a target with test = false is refused" "$(hp stage_rust-db | cut -d'|' -f1)" 1
printf '{"packages":[{"name":"karat-db","targets":[{"kind":["test"],"name":"schema_db","test":true}]},
{"name":"karat-meta","targets":[{"kind":["test"],"name":"schema_db","test":true}]}]}\n' >"$tmp/9-meta.json"
check "9h same name as a heavy test of another crate is refused" "$(FAKE_CLI='' hp heavy_test_plan | cut -d'|' -f1)" 1
check "9h message names the other crate" "$(grep -c 'karat-meta:schema_db (same name as a heavy DB test)' "$tmp/9-out.txt")" 1
check "9h same name in both lists is refused" "$(FAKE_CLI=karat-meta:schema_db hp heavy_test_plan | cut -d'|' -f1) $(grep -c \
  'karat-meta:schema_db (same name as a test of another step)' "$tmp/9-out.txt")" "1 1"

# 9j The real lists: the tests whose header command uses KARAT_JOBS_BACKEND=inline = CI_INLINE_TESTS, and each is in one
#    of the lists of heavy tests (elsewhere it is not run inline); the M6 acceptance evidence of a Rust test is read in
#    the log of the step that runs it.
wrong_lists9() { # wrong_lists9 [SED]: violations of the real lists, or of the lists changed by SED
  (
    eval "$(sed "${1:-}" <<<"$lists9")"
    grep -rlE '^//! KARAT_TEST_SITES=.* KARAT_JOBS_BACKEND=inline( |$)' crates examples --include='*.rs' |
      sed -E 's#^.*/([^/]+)/tests/([^/]+)\.rs$#\1:\2#' | sort | diff - <(tr ' ' '\n' <<<"$CI_INLINE_TESTS" | sort) |
      sed -n 's/^< \(.*\)/\1 not in CI_INLINE_TESTS/p; s/^> \(.*\)/\1 is not an inline test/p'
    for t in $CI_INLINE_TESTS; do
      case " ${CI_HEAVY_DB_TESTS//$'\n'/ } $CI_HEAVY_CLI_TESTS " in *" $t "*) ;; *) echo "$t not a heavy test" ;; esac
    done
    while IFS=$'\t' read -r _ kind test step _; do
      [ "$kind" = log ] || continue
      case "$step" in rust-db) l=$CI_HEAVY_DB_TESTS ;; rust-cli) l=$CI_HEAVY_CLI_TESTS ;; *) continue ;; esac
      tr ' ' '\n' <<<"$l" | grep -q ":$test$" && echo "$test in $step" || echo "$test not in $step"
    done < <(grep -v '^#' scripts/ci-acceptance-map-m6.tsv)
  ) | tr '\n' ';'
}
check "9j real test lists" "$(wrong_lists9)" "doctor_acceptance4 in rust-db;release in rust-cli;"
check "9j an inline test leaves CI_INLINE_TESTS" "$(wrong_lists9 's/^CI_INLINE_TESTS="karat-cli:release /CI_INLINE_TESTS="/')" \
  "karat-cli:release not in CI_INLINE_TESTS;doctor_acceptance4 in rust-db;release in rust-cli;"
check "9j an inline test leaves the list of heavy tests" "$(wrong_lists9 's/ karat-cli:m6s16_apps_db karat-cli:m6s17/ karat-cli:m6s17/')" \
  "karat-cli:m6s16_apps_db not a heavy test;doctor_acceptance4 in rust-db;release in rust-cli;"
check "9j another test in CI_INLINE_TESTS" "$(wrong_lists9 's/^CI_INLINE_TESTS="/&karat-cli:admin /')" \
  "karat-cli:admin is not an inline test;doctor_acceptance4 in rust-db;release in rust-cli;"
check "9j an acceptance test moves to another step without its map line" \
  "$(wrong_lists9 's/^\(CI_HEAVY_CLI_TESTS="\)karat-cli:release /\1/; s/^\(CI_HEAVY_DB_TESTS="\)/\1karat-cli:release /')" \
  "doctor_acceptance4 in rust-db;release not in rust-cli;"

# 9l Start point of rust-cli (RUST_CLI_START): `bundle` waits for the bundle result or the end of the build step, `early`
# does not.
meta "" >"$tmp/9-meta.json"
start9() { # start9 POINT MARKER SECS: `<started before MARKER is made, SECS after the start> <started at the end>`
  local d="$tmp/9l"
  rm -rf "$d"
  mkdir "$d"
  (sleep "$3"; cp "$tmp/9-cargo.log" "$d/before"; : >"$d/$2") &
  CI_BUILD_LANE=1 START9=$1 LOG9=$d hp stage_rust-cli >/dev/null
  wait
  echo "$(grep -c '^ci_db_test_env' "$d/before" || true) $(grep -c '^ci_db_test_env' "$tmp/9-cargo.log" || true)"
}
check "9l bundle: waits for desk-bundle.rc" "$(start9 bundle desk-bundle.rc 0.6)" "0 1"
check "9l bundle: the build ends without a bundle" "$(start9 bundle build.done 0.6)" "0 1"
check "9l early: does not wait" "$(start9 early desk-bundle.rc 3)" "1 1"
point9="$(sed -n '/^RUST_CLI_START=/,/^case /p' scripts/ci.sh)"
check "9l default and a wrong value" "$(unset KARAT_CI_RUST_CLI_START; eval "$point9"; echo "$RUST_CLI_START") $(
  (KARAT_CI_RUST_CLI_START=x; eval "$point9") 2>&1; echo "$?")" "bundle ci: KARAT_CI_RUST_CLI_START=x: bundle or early
2"
# The concurrent checks of stage_rust (run_checks, S4 M6): no self-test is lost from the list.
checks9="$(sed -n '/^stage_rust() {/,/^}/p' scripts/ci.sh | sed -n '/^  run_checks /,/[^\\]$/p')"
check "9i stage_rust uses rust_cargo_test" "$(sed -n '/^stage_rust() {/,/^}/p' scripts/ci.sh | grep -c '^  rust_cargo_test$')" 1
for c in scripts/ci-parallel-test.sh scripts/ci-e2e-report-test.sh "scripts/karat-env.sh --self-test" \
  "node e2e/scripts/target-kind-selftest.ts" "scripts/report/ci-stats.py --self-test" "scripts/report/loc.py --self-test" \
  scripts/report/test-cost.sh "scripts/check-m4-docs.sh --self-test" "scripts/check-m5-docs.sh --self-test" \
  "scripts/check-m6-docs.sh --self-test" "scripts/demo-parity.sh --self-test" "scripts/appcycle.sh --self-test" \
  "scripts/migrate-parity.sh --self-test"; do
  check "9i run_checks contains $c" "$(grep -cF "$c" <<<"$checks9")" 1
done

# --- 6. Review G3 E-2: SIGTERM to ci.sh stops the whole process group of a stage -------------------------------------
# The child script imitates e2e-karat.sh: an EXIT trap (stop_both) and a background grandchild with a unique marker.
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
# Fake ci.sh: the real runner functions, the real traps (install_traps), fake stages that run child.sh.
set -euo pipefail
cd "$SIG_DIR"
source ./fn.sh
stamp=T rev=R logdir="$SIG_DIR/target/ci"
failed=0 oracle_dirty=0 opened_window=1 MILESTONE=M5
stage_groups=() slot_tokens=()
oracle_window_end() { echo "window closed" >>"$SIG_TRAPLOG"; }
ensure_karat_redis() { :; }
cargo() { :; }
bg_limit() { printf '600\tfake\n'; }
mkdir -p scripts
printf '#!/usr/bin/env bash\nexit 0\n' >scripts/karat-env.sh
chmod +x scripts/karat-env.sh
stage_difftest() { bash "$SIG_DIR/child.sh" foreground; }
stage_e2e-karat() { bash "$SIG_DIR/child.sh" background; }
stage_rust() { bash "$SIG_DIR/child.sh" rust; }
install_traps
run_stages "$@"
EOF2
chmod +x "$sig/child.sh" "$sig/ci.sh"
# sig_check NAME EXPECTED-TRAPS STAGE...: runs the fake ci.sh, waits until all grandchild markers appear, `kill -TERM`
# the pid of ci.sh, then all markers must be gone within ±3 seconds, ci.sh exits with 143, and the EXIT trap of the
# child script and the closing of the window run.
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
  check "6 $name markers start" "$(pgrep -fc "^$mark-" || true)" "$#"
  kill -TERM "$pid"
  # The fake ci.sh must exit by itself (at most CI_KILL_GRACE 5 s + a rest); if not, it is recorded as `stuck` and
  # killed so that the test does not hang.
  for ((i = 0; i < 100; i++)); do
    kill -0 "$pid" 2>/dev/null || break
    sleep 0.1
  done
  rc=0
  if kill -0 "$pid" 2>/dev/null; then
    kill -KILL "$pid" 2>/dev/null || true
    wait "$pid" 2>/dev/null || true
    rc=stuck
  else
    wait "$pid" || rc=$?
  fi
  for ((i = 0; i < 30; i++)); do
    [ "$(pgrep -fc "^$mark-" || true)" = 0 ] && break
    sleep 0.1
  done
  check "6 $name markers gone within 3 s" "$(pgrep -fc "^$mark-" || true)" 0
  check "6 $name rc of ci.sh" "$rc" 143
  check "6 $name EXIT trap of the child and the window" "$(sort "$sig/$name.trap" | tr '\n' '|')" "$want_trap"
  pkill -KILL -f "^$mark-" 2>/dev/null || true
}
sig_check pair "trap background|trap foreground|window closed|" difftest e2e-karat
sig_check serial "trap rust|window closed|" rust

# --- 7. M4 gate: milestone env and the real H5 mode (S18, review G4 C-2) ---------------------------------------------
# Default gate M6 (M6-D3; before that M5 since M5 was closed, S26b, M5-D3, and M4 since S18).
check "7 default MILESTONE" "$(sed -n 's/^MILESTONE="\${KARAT_MILESTONE:-\(M[0-9]*\)}"$/\1/p' scripts/ci.sh)" M6
mfn="$(sed -n '/^milestone_num() {/p; /^summary_get() {/p; /^apply_milestone_env() {/,/^}/p; /^d4_mode() {/,/^}/p;
  /^difftest_history() {/,/^}/p' scripts/ci.sh)"
for f in milestone_num summary_get apply_milestone_env d4_mode difftest_history; do
  grep -q "^$f() {" <<<"$mfn" || { echo "$f not found in scripts/ci.sh" >&2; exit 1; }
done
# menv MILESTONE: apply_milestone_env with the caller's env; prints `<status> <KARAT_STUB_REPORT> <DIFFTEST_KARAT_LOG>`
# (`-` = not set).
menv() {
  (
    eval "$mfn"
    MILESTONE="$1"
    st=0
    apply_milestone_env 2>/dev/null || st=$?
    echo "$st ${KARAT_STUB_REPORT-"-"} ${DIFFTEST_KARAT_LOG-"-"}"
  )
}
check "7a M4 removes KARAT_STUB_REPORT and DIFFTEST_KARAT_LOG=0" "$(KARAT_STUB_REPORT=1 DIFFTEST_KARAT_LOG=0 menv M4)" "0 - -"
check "7a M5 removes a DIFFTEST_KARAT_LOG with a path" "$(DIFFTEST_KARAT_LOG=/tmp/x.log menv M5)" "0 - -"
check "7b M4 KARAT_CI_DB_TESTS=0 is refused" "$(KARAT_CI_DB_TESTS=0 menv M4 | cut -d' ' -f1)" 2
check "7b M4 KARAT_CI_DB_TESTS=0 with permission" "$(KARAT_CI_DB_TESTS=0 KARAT_CI_ALLOW_NO_DB_TESTS=1 menv M4)" "0 - -"
check "7c M3 report mode and the env stay" "$(DIFFTEST_KARAT_LOG=0 KARAT_CI_DB_TESTS=0 menv M3)" "0 1 0"
# dh MILESTONE SUMMARY LOG: difftest_history; prints the status and then the history rows (name:result) separated by
# spaces.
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
printf '%s\n' 'Karat DB pool: 8 connections per site (K18)' \
  'Karat log: target/difftest/karat-serve.log (D-4 attribution strict for gated scenarios)' >"$log_on"
printf '%s\n' 'Karat DB pool: 8 connections per site (K18)' >"$log_off"
base='gate\tM4\nabove_gate\t6\nabove_gate_passed\t0\nd4_lines\t9\nkarat_501\t9\nkarat_only_5xx\t0\nmimic_5xx\t534\n'
tail_ok='difftest:above-gate:0/6 passed (not gated)|difftest:d4-log:strict 9 lines|difftest:5xx:501=9 karat-only=0 oracle-replicated=534|'
printf "${base}d4_mode\ton\n" >"$sum"
check "7d d4_mode on" "$(dh M4 "$sum" "$log_off")" "0 $tail_ok"
printf "${base}d4_mode\toff\n" >"$sum"
check "7d d4_mode off: fails even if an old log names the Karat log" "$(dh M4 "$sum" "$log_on" | cut -d' ' -f1)" 1
check "7d d4_mode off: honest history" "$(dh M4 "$sum" "$log_on" | grep -o 'difftest:d4-log:[^|]*')" \
  "difftest:d4-log:FAILED H5 off"
printf "$base" >"$sum"
check "7e no d4_mode, Karat log in the stage log" "$(dh M4 "$sum" "$log_on")" "0 $tail_ok"
check "7e no d4_mode, no Karat log: fails" "$(dh M4 "$sum" "$log_off" | cut -d' ' -f1)" 1
check "7e no d4_mode, no Karat log, M3: recorded as off" "$(dh M3 "$sum" "$log_off" | grep -o 'difftest:d4-log:[^|]*')" \
  "difftest:d4-log:off"
check "7f the gate of the summary is not M4" "$(dh M5 "$sum" "$log_on" | cut -d' ' -f1)" 1
check "7g missing summary M4" "$(dh M4 "$tmp/7-missing.tsv" "$log_on")" "1 difftest:summary:missing|"
check "7g missing summary M3" "$(dh M3 "$tmp/7-missing.tsv" "$log_on")" "0 difftest:summary:missing|"

# --- 10. M5 G2-fix-c: O2b profile ciopt -----------------------------------------------------------------------------
pfn="$(sed -n '/^ci_profile_init() {/,/^}/p' scripts/ci.sh)"
grep -q '^ci_profile_init() {' <<<"$pfn" || { echo "ci_profile_init not found in scripts/ci.sh" >&2; exit 1; }
# prof ENV ARGS: "<status> <CI_PROFILE> <KARAT_CI_PROFILE afterwards>" (ENV `-` = not set).
prof() {
  (
    eval "$pfn"
    if [ "$1" = - ]; then unset KARAT_CI_PROFILE; else export KARAT_CI_PROFILE="$1"; fi
    st=0
    ci_profile_init "$2" 2>/dev/null || st=$?
    echo "$st ${CI_PROFILE:-} ${KARAT_CI_PROFILE-unset}"
  )
}
check "10a full defaults to ciopt" "$(prof - full)" "0 ciopt unset"
check "10a the quick stages default to dev" "$(prof - 'rust audit')" "0 dev unset"
check "10a difftest alone defaults to dev" "$(prof - difftest)" "0 dev unset"
check "10a env dev wins over full" "$(prof dev full)" "0 dev unset"
check "10a env ciopt for difftest" "$(prof ciopt difftest)" "0 ciopt unset"
check "10a another value is refused" "$(prof release full | cut -d' ' -f1)" 2
sfn="$(sed -n '/^ciopt_cfg_sig() {/,/^}/p; /^ciopt_stale_reason() {/,/^}/p' scripts/difftest.sh)"
for f in ciopt_cfg_sig ciopt_stale_reason; do
  grep -q "^$f() {" <<<"$sfn" || { echo "$f not found in scripts/difftest.sh" >&2; exit 1; }
done
# stale DIR REV ROOT: "<status>:<reason>".
stale() {
  (
    eval "$sfn"
    r=0
    why="$(ciopt_stale_reason "$1" "$2" "$3")" || r=$?
    echo "$r:$why"
  )
}
# fx_ciopt ROOT: a fake tree (manifests, rust-toolchain.toml, two crate sources) and the target ROOT/t/ciopt with a
# binary, dep-info, and a fresh stamp for rev R1 (cfg= fingerprint from ciopt_cfg_sig). File times are set explicitly
# (sources older than the stamp).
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
check "10b fresh binary accepted" "$(stale "$r10/t/ciopt" R1 "$r10")" "0:"
check "10b another rev is refused" "$(stale "$r10/t/ciopt" R2 "$r10")" "1:stamp for rev R1, current tree R2"
check "10b empty rev is refused" "$(stale "$r10/t/ciopt" '' "$r10" | cut -d: -f1)" 1
touch -d '2026-12-01 10:06' "$r10/crates/b/src/lib.rs"
check "10b source newer than the stamp is refused" "$(stale "$r10/t/ciopt" R1 "$r10")" \
  "1:source file $r10/crates/b/src/lib.rs is newer than the stamp"
fx_ciopt "$r10"
touch -d '2026-12-01 10:06' "$r10/Cargo.lock"
check "10b newer Cargo.lock is refused" "$(stale "$r10/t/ciopt" R1 "$r10")" \
  "1:source file $r10/Cargo.lock is newer than the stamp"
fx_ciopt "$r10"
touch -d '2026-12-01 10:06' "$r10/crates/a/Cargo.toml"
check "10b newer Cargo.toml of a crate is refused" "$(stale "$r10/t/ciopt" R1 "$r10")" \
  "1:source file $r10/crates/a/Cargo.toml is newer than the stamp"
fx_ciopt "$r10"
rm "$r10/crates/b/src/lib.rs"
check "10b missing source is refused" "$(stale "$r10/t/ciopt" R1 "$r10")" \
  "1:source file $r10/crates/b/src/lib.rs is missing after the build"
fx_ciopt "$r10"
printf '#!/bin/sh\necho old\n' >"$r10/t/ciopt/karat"
touch -d '2026-12-01 09:00' "$r10/t/ciopt/karat"
check "10b old binary (other content, older mtime) is refused" "$(stale "$r10/t/ciopt" R1 "$r10")" \
  "1:content of binary $r10/t/ciopt/karat changed after the stamp"
fx_ciopt "$r10"
rm "$r10/t/ciopt/karat.stamp"
check "10b missing stamp is refused" "$(stale "$r10/t/ciopt" R1 "$r10" | cut -d' ' -f1-5)" "1:stamp $r10/t/ciopt/karat.stamp does not exist"
fx_ciopt "$r10"
rm "$r10/t/ciopt/karat.d"
check "10b missing dep-info is refused" \
  "$(stale "$r10/t/ciopt" R1 "$r10")" "1:dep-info $r10/t/ciopt/karat.d does not exist"
fx_ciopt "$r10"
rm "$r10/t/ciopt/karat"
check "10b missing binary is refused" "$(stale "$r10/t/ciopt" R1 "$r10")" "1:binary $r10/t/ciopt/karat does not exist"
# E11 (review G3, G3-fix-h): the toolchain and Cargo configuration of the project is part of the stamp fingerprint
# (content and existence).
cfg_now() { (eval "$sfn"; ciopt_cfg_sig "$1"); }
fx_ciopt "$r10"
check "10c the cfg fingerprint names all four files" "$(cfg_now "$r10" | sed 's/=[0-9a-f]\{64\}/=SHA/g')" \
  "rust-toolchain.toml=SHA rust-toolchain=- .cargo/config.toml=- .cargo/config=-"
sed -i '/^cfg=/d' "$r10/t/ciopt/karat.stamp"
touch -d '2026-12-01 10:05' "$r10/t/ciopt/karat.stamp"
check "10c stamp without cfg is refused" "$(stale "$r10/t/ciopt" R1 "$r10")" \
  "1:stamp $r10/t/ciopt/karat.stamp has no build configuration fingerprint cfg= (built before E11)"
fx_ciopt "$r10"
old_cfg="$(cfg_now "$r10")"
printf '[toolchain]\nchannel = "1.101.0"\n' >"$r10/rust-toolchain.toml"
touch -d '2026-12-01 09:00' "$r10/rust-toolchain.toml"
check "10c changed rust-toolchain.toml (older mtime) is refused" "$(stale "$r10/t/ciopt" R1 "$r10")" \
  "1:build configuration (rust-toolchain, .cargo/config) changed after the stamp: stamp '$old_cfg', now '$(cfg_now "$r10")'"
fx_ciopt "$r10"
rm "$r10/rust-toolchain.toml"
check "10c deleted rust-toolchain.toml is refused" "$(stale "$r10/t/ciopt" R1 "$r10" | cut -d: -f1-2)" \
  "1:build configuration (rust-toolchain, .cargo/config) changed after the stamp"
for f in .cargo/config.toml .cargo/config rust-toolchain; do
  fx_ciopt "$r10"
  before="$(cfg_now "$r10")"
  mkdir -p "$r10/.cargo"
  printf '[build]\nrustflags = ["-C", "target-cpu=native"]\n' >"$r10/$f"
  touch -d '2026-12-01 09:00' "$r10/$f"
  check "10c new $f is refused" "$(stale "$r10/t/ciopt" R1 "$r10")" \
    "1:build configuration (rust-toolchain, .cargo/config) changed after the stamp: stamp '$before', now '$(cfg_now "$r10")'"
  check "10c the fingerprint records $f" "$(cfg_now "$r10" | tr ' ' '\n' | grep -c "^$f=[0-9a-f]\{64\}$")" 1
done
fx_ciopt "$r10"
touch -d '2026-12-01 10:06' "$r10/rust-toolchain.toml"
check "10c rust-toolchain.toml that was only touched is accepted" "$(stale "$r10/t/ciopt" R1 "$r10")" "0:"
# stage_difftest with a fake difftest.sh: order of the background build, self-check, and oracle vs Karat.
dfn="$(take scripts/ci.sh history_line cache_oracle_hint ciopt_history self_check_history ciopt_lane_wait stage_difftest)"
# sd DIR PROFILE: runs stage_difftest in DIR; prints the status. Log of the fakes in DIR/fake.log, history in
# DIR/target/ci.
sd() {
  local dir="$1"
  rm -rf "$dir"
  mkdir -p "$dir/scripts" "$dir/target/ci"
  cat >"$dir/scripts/difftest.sh" <<'FAKE'
#!/usr/bin/env bash
now() { date +%s.%N; }
kind=ovk
if [ "${FAKE_CACHE:-0}" = 1 ]; then echo "FAILED: oracle worker cache cleaner (fake)" >&2; exit 2; fi
for a in "$@"; do case "$a" in --ciopt-build | --self-check) kind="$a" ;; esac; done
case "$kind" in
  --ciopt-build)
    echo "build-start $(now)" >>"$FAKE_LOG"
    sleep "${FAKE_BUILD_SLEEP:-1}"
    echo "build-end $(now)" >>"$FAKE_LOG"
    [ "${FAKE_BUILD_RC:-0}" = 0 ] || exit "$FAKE_BUILD_RC"
    echo "ciopt: t/ciopt/karat built for R in 7s"
    ;;
  --self-check)
    echo "self-start $(now) args=$* profile=${KARAT_CI_PROFILE:-}" >>"$FAKE_LOG"
    sleep "${FAKE_SELF_SLEEP:-1}"
    echo "self-end $(now)" >>"$FAKE_LOG"
    ;;
  *) echo "ovk-start $(now) args=$* profile=${KARAT_CI_PROFILE:-} nobuild=${KARAT_NO_BUILD:-}" >>"$FAKE_LOG" ;;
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
    [ -z "${SD_EXTRA:-}" ] || eval "$SD_EXTRA"
    ensure_karat_redis() { :; }
    milestone_num() { echo 5; }
    timing_history() { :; }
    jobs_history() { :; }
    sides_history() { :; }
    roundtrip_base_history() { :; }
    difftest_history() { :; }
    finalize_oracle() { :; }
    midnight_guard() { echo "guard $1" >>"$FAKE_LOG"; }
    st=0
    ( set -euo pipefail; "${SD_STAGE:-stage_difftest}" ) >"$logdir/${SD_LOG:-difftest}.log" 2>&1 || st=$?
    echo "$st"
  )
}
ts() { awk -v k="$2" '$1 == k { print $2 }' "$1/fake.log"; }
lt() { awk -v a="$1" -v b="$2" 'BEGIN { print (a < b) ? 1 : 0 }'; }
d="$tmp/10c"
check "10c ciopt: status" "$(FAKE_BUILD_SLEEP=2 FAKE_SELF_SLEEP=1 sd "$d" ciopt)" 0
check "10c build starts before the self-check ends (concurrent)" "$(lt "$(ts "$d" build-start)" "$(ts "$d" self-end)")" 1
check "10c oracle vs Karat after the build ends" "$(lt "$(ts "$d" build-end)" "$(ts "$d" ovk-start)")" 1
check "10c self-check without KARAT_CI_PROFILE" "$(grep -c '^self-start .* profile=$' "$d/fake.log")" 1
check "10c oracle vs Karat profile ciopt, KARAT_NO_BUILD=1" "$(grep -c '^ovk-start .* profile=ciopt nobuild=1$' "$d/fake.log")" 1
check "10c row difftest:profile" "$(cut -f3,4,5 "$d/target/ci/history.tsv" | grep '^difftest:profile' | sed 's/wait [0-9]*s/wait Ns/')" \
  "difftest:profile	ciopt ok wait Ns	7s"
check "10c wait >= 1 s (the build takes longer than the self-check)" \
  "$(cut -f3,4 "$d/target/ci/history.tsv" | sed -n 's/^difftest:profile	ciopt ok wait \([0-9]*\)s$/\1/p' | awk '{ print ($1 >= 1) ? 1 : 0 }')" 1
d="$tmp/10d"
check "10d build fails: the stage fails" "$(FAKE_BUILD_RC=3 FAKE_BUILD_SLEEP=0 FAKE_SELF_SLEEP=0 sd "$d" ciopt)" 1
check "10d row difftest:profile FAILED" "$(cut -f3,4,5 "$d/target/ci/history.tsv" | grep '^difftest:profile' | sed 's/wait [0-9]*s/wait Ns/')" \
  "difftest:profile	ciopt FAILED wait Ns	-"
d="$tmp/10e"
check "10e dev: status" "$(FAKE_SELF_SLEEP=0 sd "$d" dev)" 0
check "10e dev: no build" "$(grep -c '^build-' "$d/fake.log" || true)" 0
check "10e dev: oracle vs Karat profile dev" "$(grep -c '^ovk-start .* profile=dev nobuild=1$' "$d/fake.log")" 1
check "10e dev: row difftest:profile" "$(cut -f3,4 "$d/target/ci/history.tsv" | grep '^difftest:profile')" "difftest:profile	dev"
# R0B-3: both parts against the live oracle skip the scenarios with `oracle: oe`; difftest-self too.
check "10f --without-oe in both parts" "$(grep -c '^\(self\|ovk\)-start .* args=--without-oe ' "$d/fake.log")" 2
check "10f --without-oe in difftest-self" \
  "$(take scripts/ci.sh stage_difftest-self | grep -c 'scripts/difftest.sh --without-oe --self-check')" 1
# O9: self-check in its own lane (CI_SELF_OE=1) = the stage difftest goes straight to oracle vs Karat, without the
# self-check guard.
d="$tmp/10g"
check "10g CI_SELF_OE=1: status" "$(SD_EXTRA='CI_SELF_OE=1' sd "$d" dev)" 0
check "10g no self-check, still oracle vs Karat" "$(grep -c '^self-start' "$d/fake.log" || true) $(grep -c '^ovk-start' "$d/fake.log")" "0 1"
check "10g guard only for oracle-vs-karat" "$(grep '^guard' "$d/fake.log")" "guard oracle-vs-karat"
check "10g no self-check row" "$(cut -f3 "$d/target/ci/history.tsv" | grep -c 'self-check' || true)" 0
# O10: ciopt build in the step `build` (CI_BUILD_LANE=1): the stage difftest waits for $logdir/ciopt.rc and does not
# build itself.
d="$tmp/10h"
check "10h waits for the ciopt result of the build lane" "$(SD_EXTRA='CI_SELF_OE=1 CI_BUILD_LANE=1
  (sleep 1.5; echo lane-end "$(date +%s.%N)" >>"$FAKE_LOG"; echo 0 >"$logdir/ciopt.rc") &' sd "$d" ciopt)" 0
check "10h no build of its own" "$(grep -c '^build-' "$d/fake.log" || true)" 0
check "10h oracle vs Karat after the result of the lane" "$(lt "$(ts "$d" lane-end)" "$(ts "$d" ovk-start)")" 1
d="$tmp/10i"
check "10i ciopt of the build lane fails: the stage fails" "$(SD_EXTRA='CI_SELF_OE=1 CI_BUILD_LANE=1; echo 3 >"$logdir/ciopt.rc"' sd "$d" ciopt)" 1
check "10i row difftest:profile FAILED" "$(cut -f3,4 "$d/target/ci/history.tsv" | grep -c '^difftest:profile	ciopt FAILED wait ')" 1
d="$tmp/10j"
check "10j the build step dies without a result: the stage fails, it does not hang" \
  "$(SD_EXTRA='CI_SELF_OE=1 CI_BUILD_LANE=1; : >"$logdir/build.done"' sd "$d" ciopt)" 1

# M6 S3: when the oracle worker cache cleaner fails, the cause and the way to recover are named; other failures do not
# name them.
d="$tmp/10k"
check "10k oracle cache cleaner fails: the stage fails" "$(FAKE_CACHE=1 SD_EXTRA='CI_SELF_OE=1' sd "$d" dev)" 1
check "10k message names the redis-cache and the gunicorn restart" \
  "$(grep -c 'redis-cache of the live oracle died.*restart the oracle gunicorn' "$d/target/ci/difftest.log")" 1
check "10k history row" "$(cut -f3,4 "$d/target/ci/history.tsv" | grep -c '^cleaner:oracle-cache	FAILED oracle vs Karat ')" 1
d="$tmp/10l"
check "10l difftest-self: the failed cleaner is named" "$(FAKE_CACHE=1 SD_EXTRA="$(take scripts/ci.sh stage_difftest-self)" \
  SD_STAGE=stage_difftest-self SD_LOG=difftest-self sd "$d" dev) $(grep -c '^cleaner\|	cleaner:oracle-cache	FAILED self-check' "$d/target/ci/history.tsv")" "1 1"
check "10l no cleaner failure: no message" "$(grep -c 'redis-cache of the live oracle' "$tmp/10j/target/ci/difftest.log" || true)" 0

# --- 12. G4-fix-h (K-M5-74, K-M5-77, K-M5-73 b): midnight guard, G4A-5, isolation in the breakdown, cache cleaner ----
# The real midnight_guard of scripts/ci.sh with a fake clock (ci_now) and the real scripts/report/ci-stats.py on a fake
# history (offset of self-check 343-1800, oracle vs Karat 1763-2800 s): 22.00 WIB passes, 23.20 must be rerun (status 3,
# marker, history row), the override `off` is recorded and checks nothing, other values are refused.
gfn12="$(sed -n '/^history_line() {/p; /^ci_now() {/p; /^midnight_guard() {/,/^}/p' scripts/ci.sh)"
for f in history_line ci_now midnight_guard; do
  grep -q "^$f() {" <<<"$gfn12" || { echo "$f not found in scripts/ci.sh" >&2; exit 1; }
done
mg12() {
  local dir="$1" now="$2" part="$3"
  rm -rf "$dir"
  mkdir -p "$dir/target/ci/L" "$dir/scripts/report"
  cp scripts/report/ci-stats.py "$dir/scripts/report/"
  printf '%s\n' \
    "W	r1	gate	M5 oracle rust e2e-oracle audit difftest e2e-karat backup-rt rust-db	-" \
    "W	r1	oracle	ok	8s" "W	r1	rust	ok	300s" "W	r1	e2e-oracle	ok	322s" "W	r1	audit	ok	3s" \
    "W	r1	prepare:e2e-karat	ok	10s" "W	r1	difftest:self-check	ok	1400s" \
    "W	r1	difftest:profile	ciopt ok wait 20s	60s" "W	r1	difftest:oracle-vs-karat	ok	940s" \
    "X	r2	gate	M5 oracle rust e2e-oracle audit difftest e2e-karat backup-rt rust-db	-" \
    "X	r2	difftest:offset	self-check start 350 end 1800	-" \
    "X	r2	difftest:offset	oracle-vs-karat start 1800 end 2800	-" >"$dir/target/ci/history.tsv"
  (
    cd "$dir"
    eval "$gfn12"
    stamp=T rev=R logdir="$dir/target/ci/L" MILESTONE=M5
    ci_now() { TZ=Asia/Jakarta date -d "2026-12-19 $now" +%s; }
    st=0
    midnight_guard "$part" >"$dir/out.log" 2>&1 || st=$?
    echo "$st $([ -e "$logdir/must-be-rerun" ] && echo marker || echo -) $([ -e "$logdir/override-midnight" ] && echo override || echo -)"
  )
}
h12() { awk -F'\t' '$1 == "T" { print $3 ": " $4 }' "$1/target/ci/history.tsv" | cut -c1-58; }
d="$tmp/12a"
check "12a full 22:00 passes" "$(mg12 "$d" 22:00 full)" "0 - -"
check "12a row ok" "$(h12 "$d")" "guard:midnight: ok full: projection self-check 19 22:00:00"
d="$tmp/12b"
check "12b full 23:20 must be rerun" "$(mg12 "$d" 23:20 full)" "3 marker -"
check "12b row must be rerun" "$(h12 "$d" | cut -c1-37)" "guard:midnight: must be rerun full: p"
check "12b message MUST-BE-RERUN" "$(grep -c '^MUST-BE-RERUN: midnight guard' "$d/out.log")" 1
check "12b reason oracle-vs-karat" "$(awk -F'\t' '$4 ~ /crosses 00:00 WIB: oracle-vs-karat$/' "$d/target/ci/history.tsv" | wc -l)" 1
d="$tmp/12c"
check "12c oracle-vs-karat 23:40 at its start" "$(mg12 "$d" 23:40 oracle-vs-karat)" "3 marker -"
d="$tmp/12d"
check "12d self-check 23:30 at its start passes" "$(mg12 "$d" 23:30 self-check)" "0 - -"
d="$tmp/12e"
check "12e override off" "$(KARAT_CI_MIDNIGHT_GUARD=off mg12 "$d" 23:20 full)" "0 - override"
check "12e row override" "$(h12 "$d" | cut -c1-43)" "guard:midnight: override full (KARAT_CI_MID"
d="$tmp/12f"
check "12f another value is refused" "$(KARAT_CI_MIDNIGHT_GUARD=later mg12 "$d" 22:00 full)" "1 - -"
# The frame of ci.sh: refuse-to-start of `full` before install_traps (window), total `must be rerun` exit 75, override =
# total `invalid`, and both parts of stage_difftest and stage_difftest-self call the guard.
check "12g refuse-to-start before the window" \
  "$(awk '/^if \[ "\$\*" = full \]; then$/ { f = NR } /^install_traps$/ { i = NR } END { print (f && i && f < i) ? 1 : 0 }' scripts/ci.sh)" 1
check "12g the refuse-to-start block calls midnight_guard full and exits with 75" \
  "$(sed -n '/^if \[ "\$\*" = full \]; then$/,/^fi$/p' scripts/ci.sh | grep -c 'midnight_guard full || mg=\$?\|exit "\$(\[ "\$mg" = 3 \] && echo 75 || echo 2)"')" 2
check "12g total must be rerun and invalid" \
  "$(grep -c '^  history_line total "must be rerun" \|^\[ "\$total_res" = ok \] && \[ -e "\$logdir/override-midnight" \] && total_res=invalid$' scripts/ci.sh)" 2
check "12g guard in stage_difftest and difftest-self" \
  "$(sed -n '/^stage_difftest() {/,/^}/p; /^stage_difftest-self() {/,/^}/p' scripts/ci.sh | grep -c 'midnight_guard \(self-check\|oracle-vs-karat\) || mg=\$?')" 3
# The real stage_difftest (fake difftest.sh as in case 10) with a fake midnight_guard: self-check refused = status
# 75 without difftest.sh; oracle vs Karat refused = the self-check runs, oracle vs Karat does not; passed = offset rows.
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
      echo "guard $1" >>"$FAKE_LOG"
      case "$1" in self-check) return "${FAKE_MG_SELF:-0}" ;; *) return "${FAKE_MG_OVK:-0}" ;; esac
    }
    st=0
    ( set -euo pipefail; stage_difftest ) >"$dir/stage.log" 2>&1 || st=$?
    echo "$st $(grep -c '^difftest ' "$FAKE_LOG" || true)"
  )
}
d="$tmp/12h"
check "12h self-check refused: 75, no difftest.sh" "$(FAKE_MG_SELF=3 sd12 "$d")" "75 0"
check "12h self-check row must be rerun" "$(cut -f3,4 "$d/target/ci/history.tsv")" \
  "difftest:self-check	must be rerun (midnight guard)"
d="$tmp/12i"
check "12i oracle vs Karat refused: 75, self-check only" "$(FAKE_MG_OVK=3 sd12 "$d")" "75 1"
check "12i oracle-vs-karat row must be rerun" "$(cut -f3,4 "$d/target/ci/history.tsv" | grep '^difftest:oracle-vs-karat')" \
  "difftest:oracle-vs-karat	must be rerun (midnight guard)"
d="$tmp/12j"
check "12j passes: both parts run" "$(sd12 "$d")" "0 2"
check "12j order of the guards" "$(grep -c '^guard ' "$d/fake.log")" 2
check "12j offset rows" "$(cut -f3,4 "$d/target/ci/history.tsv" | grep -c '^difftest:offset	\(self-check\|oracle-vs-karat\) start [0-9]* end [0-9]*$')" 2
d="$tmp/12k"
check "12k guard error (status 1) = an ordinary failure" "$(FAKE_MG_SELF=1 sd12 "$d")" "1 0"
d="$tmp/12k2"
check "12k self-check fails, then oracle vs Karat refused: still FAILED (1)" "$(FAKE_DT_RC=1 FAKE_MG_OVK=3 sd12 "$d")" "1 1"
# The real report_stage: 75 + marker = `must be rerun` without hard_failed; 75 without the marker and other statuses =
# hard FAILED.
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
    [ "$2" = marker ] && : >"$logdir/must-be-rerun"
    report_stage difftest "$1" 5 >/dev/null
    echo "$(cut -f4 target/ci/history.tsv) $failed $hard_failed"
  )
}
check "12r 75 + marker" "$(rs12 75 marker)" "must be rerun 1 0"
check "12r 75 without a marker" "$(rs12 75 -)" "FAILED 1 1"
check "12r 1 + marker" "$(rs12 1 marker)" "FAILED 1 1"
check "12r 0" "$(rs12 0 -)" "ok 0 0"
check "12g total must be rerun only without a hard FAILED" \
  "$(grep -c '^if \[ -e "\$logdir/must-be-rerun" \] && \[ "\$hard_failed" = 0 \]; then$' scripts/ci.sh)" 1
# G4A-5: the real stage_e2e-karat with a fake e2e-karat.sh. Gate M5 without JSON = failed + a row; with JSON it passes;
# M4 without JSON stays as before (ci-e2e-report-test.sh). A log-based acceptance_history of karat (REPORT empty) is not
# affected.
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
printf 'mode\tgated\nh9_mode\tstrict\nh9_issues\t0\n' >"$E2E_KARAT_LOG_DIR/m4-report.txt"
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
check "12l M5 without JSON: fails" "$(e12 "$d" M5 0)" 1
check "12l rows report and acceptance:karat" "$(cut -f3,4 "$d/target/ci/history.tsv" | grep -c '^e2e-karat:report	missing or empty$\|^acceptance:karat	FAILED Playwright JSON report missing or empty$')" 2
d="$tmp/12m"
check "12m M5 with JSON: passes" "$(e12 "$d" M5 1)" 0
d="$tmp/12n"
check "12n M4 without JSON: still passes (gate < M5)" "$(e12 "$d" M4 0)" 0
check "12o the log-based acceptance_history is not affected" "$(
  cd "$tmp" && eval "$efn12" && milestone_num() { echo 5; } && history_line() { :; } &&
    ACCEPTANCE_ONLY=3 acceptance_history karat "" gated /dev/null && echo ok
)" ok
# K-M5-73 b: the opt-in isolation keys are part of difftest:breakdown.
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
    grep difftest:breakdown "$h" | tr '\t\n' ':|'
  )
}
check "12p isolation in the breakdown" "$(w7_iso)" \
  "difftest:breakdown:oracle-vs-karat reset=3x/1.5s end_pause=0.0s full_dbdiff=9.0s property=0.0s \
isolation=2x/1.7s/0failed|"
# K-M5-74: the real oracle_cache_step of scripts/difftest.sh with a fake cleaner: only for the live oracle in a window,
# not OE, not the Karat self-check; DIFFTEST_ORACLE_CACHE_CLEAR=0 and outside a window are skipped with a note; a
# cleaner that fails = status 1.
cfn12="$(sed -n '/^oracle_cache_step() {/,/^}/p' scripts/difftest.sh)"
grep -q '^oracle_cache_step() {' <<<"$cfn12" || { echo "oracle_cache_step not found in scripts/difftest.sh" >&2; exit 1; }
cc12() {
  local dir="$tmp/12q"
  rm -rf "$dir"
  mkdir -p "$dir/oracle/scripts"
  printf '#!/bin/sh\necho "clean $*" >>"%s/calls"\nexit "${FAKE_CLEAR_RC:-0}"\n' "$dir" >"$dir/oracle/scripts/oracle_cache_clear.sh"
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
check "12q window, oracle vs Karat" "$(FAKE_WINDOW=1 cc12 0 karat oracle)" \
  "0 clean --target live|timing oracle-cache 0 clear_global_cache|"
check "12q window, self-check of the oracle" "$(FAKE_WINDOW=1 cc12 0 self oracle)" "0 clean --target live|timing oracle-cache 0 clear_global_cache|"
check "12q self-check of Karat" "$(FAKE_WINDOW=1 cc12 0 self karat)" "0 "
check "12q OE" "$(FAKE_WINDOW=1 cc12 1 karat oracle)" "0 "
check "12q outside the window" "$(FAKE_WINDOW=0 cc12 0 karat oracle)" "0 "
check "12q DIFFTEST_ORACLE_CACHE_CLEAR=0" "$(DIFFTEST_ORACLE_CACHE_CLEAR=0 FAKE_WINDOW=1 cc12 0 karat oracle)" "0 "
check "12q cleaner fails" "$(FAKE_CLEAR_RC=1 FAKE_WINDOW=1 cc12 0 karat oracle)" "1 clean --target live|"
check "12q called before both karat-difftest runs" \
  "$(grep -c '^  oracle_cache_step || exit 2$\|^oracle_cache_step || exit 2$' scripts/difftest.sh)" 2

# --- 13. G4-fix-h wave 5b (K-M5-82 c): time limit of background stages, override of the oracle cache cleaner ---------
# background13 DIR STAGE: the result column of the row `background:<STAGE>`.
background13() { awk -F'\t' -v n="background:$2" '$3 == n { print $4 }' "$1/target/ci/history.tsv"; }
# 13a-13d run concurrently (separate directories, grandchild markers and results) so that this case adds little time to
# the stage `rust` (critical path `rust` || e2e-oracle).
# 13a Stuck like backup-rt R3 of the repeated G4 rehearsal: backup-rt (with a marked grandchild) exceeds the limit of
#     1 s in `difftest e2e-karat backup-rt rust-db` -> killed with its grandchild, FAILED time-limit, the other stages
#     ok, the run does not wait for the 30 s it is stuck.
mark13a="ci-bw-$$-13a"
FAKE_BG_LIMIT_backup_rt=1 FAKE_SLEEP=2 RUN_CI_EXTRA="stage_backup-rt() { bash -c 'exec -a $mark13a sleep 30'; }" \
  run_ci "$tmp/13a" difftest e2e-karat backup-rt rust-db >"$tmp/13a.res" &
p13a=$!
# 13b A background stage that ends before the limit is not touched, also if its guard wakes up when the stage has
#     already ended but is not reaped yet (e2e-karat 0.3 s, limit 1 s, difftest 2 s); the other guards (limit 60 s) are
#     stopped as soon as their stage ends, so they do not hold up the run.
FAKE_BG_LIMIT=60 FAKE_BG_LIMIT_e2e_karat=1 FAKE_SLEEP=2 FAKE_SLEEP_e2e_karat=0.3 \
  run_ci "$tmp/13b" difftest e2e-karat backup-rt rust-db >"$tmp/13b.res" &
p13b=$!
# 13c A stage that catches SIGTERM and then exits 0 is still FAILED time-limit.
FAKE_BG_LIMIT=1 FAKE_SLEEP=2 RUN_CI_EXTRA="stage_e2e-karat() { trap 'exit 0' TERM; sleep 30 & wait; }" \
  run_ci "$tmp/13c" difftest e2e-karat >"$tmp/13c.res" &
p13c=$!
# 13d A stage (and its grandchild) that ignores SIGTERM is killed with SIGKILL after CI_KILL_GRACE; its duration is
#     still recorded in the background row (the EXIT trap of a stage does not run on SIGKILL, the guard writes the
#     duration).
mark13d="ci-bw-$$-13d"
CI_KILL_GRACE=1 FAKE_BG_LIMIT=1 FAKE_SLEEP=2 \
  RUN_CI_EXTRA="stage_e2e-karat() { trap '' TERM; bash -c 'exec -a $mark13d sleep 30'; }" \
  run_ci "$tmp/13d" difftest e2e-karat >"$tmp/13d.res" &
p13d=$!
wait "$p13a" "$p13b" "$p13c" "$p13d" || true
d="$tmp/13a"
read -r f dur <"$tmp/13a.res" || true
check "13a failed" "$f" 1
check "13a the run does not wait for the hang (< 10 s)" "$([ "${dur:-99}" -lt 10 ] && echo yes || echo "no ($dur)")" yes
check "13a history" "$(hist "$d")" "difftest:ok e2e-karat:ok backup-rt:FAILED time-limit rust-db:ok"
check "13a background row" "$(background13 "$d" backup-rt)" "FAILED time-limit 1s (fake backup-rt)"
check "13a the other background rows stay ok" "$(background13 "$d" e2e-karat) $(background13 "$d" rust-db)" "ok ok"
check "13a the marked grandchild is dead" "$(pgrep -fc "^$mark13a" || true)" 0
check "13a limit message on the screen and in the log" \
  "$(grep -c '^ci: time limit backup-rt 1s (fake backup-rt; K-M5-82 c)$' "$d/out.txt") $(grep -c \
  '^ci: FAILED time-limit: backup-rt still runs after 1s; process group [0-9]* is killed (K-M5-82 c)$' \
  "$d/target/ci/backup-rt.log")" "1 1"
d="$tmp/13b"
read -r f dur <"$tmp/13b.res" || true
check "13b failed" "$f" 0
check "13b the guard does not hold up the run (< 10 s)" "$([ "${dur:-99}" -lt 10 ] && echo yes || echo "no ($dur)")" yes
check "13b history" "$(hist "$d")" "difftest:ok e2e-karat:ok backup-rt:ok rust-db:ok"
check "13b no time-limit marker" "$(find "$d/target/ci" -name '*.time-limit' | wc -l)" 0
d="$tmp/13c"
read -r f _ <"$tmp/13c.res" || true
check "13c failed" "$f" 1
check "13c history" "$(hist "$d")" "difftest:ok e2e-karat:FAILED time-limit"
d="$tmp/13d"
read -r f dur <"$tmp/13d.res" || true
check "13d failed" "$f" 1
check "13d history" "$(hist "$d")" "difftest:ok e2e-karat:FAILED time-limit"
check "13d the grandchild that ignores SIGTERM is dead" "$(pgrep -fc "^$mark13d" || true)" 0
check "13d background row with a duration" \
  "$(awk -F'\t' '$3 == "background:e2e-karat" && $5 ~ /^[0-9]+s$/ { print $4 }' "$d/target/ci/history.tsv")" \
  "FAILED time-limit 1s (fake e2e-karat)"
check "13d the run does not wait for the hang (< 10 s)" "$([ "${dur:-99}" -lt 10 ] && echo yes || echo "no ($dur)")" yes
pkill -KILL -f "^$mark13a|^$mark13d" 2>/dev/null || true
# 13e The real report_stage: the time-limit marker = hard FAILED whatever the status, the stage log is shown.
rs13() {
  local dir="$tmp/13e"
  rm -rf "$dir"
  mkdir -p "$dir/target/ci"
  echo "ci: FAILED time-limit: fake" >"$dir/target/ci/e2e-karat.log"
  (
    cd "$dir"
    eval "$rfn12"
    stamp=T rev=R logdir="$dir/target/ci" failed=0 hard_failed=0 oracle_dirty=0
    [ "$2" = marker ] && : >"$logdir/e2e-karat.time-limit"
    report_stage e2e-karat "$1" 5 >"$dir/out.txt"
    echo "$(cut -f4 target/ci/history.tsv) $failed $hard_failed $(grep -c 'FAILED time-limit: fake' "$dir/out.txt")"
  )
}
check "13e 0 + marker" "$(rs13 0 marker)" "FAILED time-limit 1 1 1"
check "13e 143 + marker" "$(rs13 143 marker)" "FAILED time-limit 1 1 1"
check "13e 0 without a marker" "$(rs13 0 -)" "ok 0 0 0"
# 13f The real bg_limit with the real scripts/report/ci-stats.py (p95 x2 of this gate) and a fixed fallback value if
#     ci-stats fails.
lfn13="$(sed -n '/^bg_limit() {/,/^}/p' scripts/ci.sh)"
grep -q '^bg_limit() {' <<<"$lfn13" || { echo "bg_limit not found in scripts/ci.sh" >&2; exit 1; }
bl13() {
  local dir="$tmp/13f"
  rm -rf "$dir"
  mkdir -p "$dir/target/ci" "$dir/scripts/report"
  [ "$1" = stats ] && cp scripts/report/ci-stats.py "$dir/scripts/report/"
  local i
  for i in 1 2 3 4; do
    printf 'S%s\tr\tgate\tM5 difftest backup-rt\t-\nS%s\tr\tbackground:backup-rt\tok\t%ss\n' "$i" "$i" \
      "$((300 + i * 10))"
  done >"$dir/target/ci/history.tsv"
  printf 'S9\tr\tgate\tM5 difftest backup-rt\t-\nS9\tr\tbackground:backup-rt\tFAILED\t3081s\n' >>"$dir/target/ci/history.tsv"
  (
    cd "$dir"
    eval "$lfn13"
    MILESTONE="$2"
    bg_limit backup-rt
  )
}
check "13f p95 x2 gate M5" "$(bl13 stats M5)" "680	p95 340 s x2 of 4 samples background:backup-rt ok gate M5"
check "13f too little history of gate M4" \
  "$(bl13 stats M4)" "1200	fixed 1200 s: 0 samples background:backup-rt ok gate M4 < 3"
check "13f ci-stats.py fails" "$(bl13 none M5 | cut -c1-48)" "1200	fixed 1200 s: ci-stats.py time-limit failed"
# 13g The real oracle_cache_override: DIFFTEST_ORACLE_CACHE_CLEAR=0 in a run with the stage difftest/difftest-self is
#     recorded and marked; other stages, the value 1, or no env are not.
ofn13="$(sed -n '/^history_line() {/p; /^oracle_cache_override() {/,/^}/p' scripts/ci.sh)"
grep -q '^oracle_cache_override() {' <<<"$ofn13" || { echo "oracle_cache_override not found" >&2; exit 1; }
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
    echo "$([ -e "$logdir/override-oracle-cache" ] && echo marker || echo -)|$(cut -f3,4 target/ci/history.tsv)"
  )
}
check "13g =0 full" "$(DIFFTEST_ORACLE_CACHE_CLEAR=0 oc13 oracle rust e2e-oracle audit difftest e2e-karat backup-rt rust-db)" \
  "marker|cleaner:oracle-cache	override DIFFTEST_ORACLE_CACHE_CLEAR=0 (oracle worker cache cleaner K-M5-74 skipped; run not valid for the gate)"
check "13g =0 difftest-self" "$(DIFFTEST_ORACLE_CACHE_CLEAR=0 oc13 difftest-self | cut -c1-28)" "marker|cleaner:oracle-cache	"
check "13g =0 without the stage difftest" "$(DIFFTEST_ORACLE_CACHE_CLEAR=0 oc13 rust audit)" "-|"
check "13g =1" "$(DIFFTEST_ORACLE_CACHE_CLEAR=1 oc13 difftest)" "-|"
check "13g no env" "$(unset DIFFTEST_ORACLE_CACHE_CLEAR; oc13 difftest)" "-|"
check "13g called in ci.sh after refuse-to-start and before install_traps" \
  "$(awk '/^if \[ "\$\*" = full \]; then$/ { f = NR } /^oracle_cache_override "\$\{stages\[@\]\}"$/ { o = NR }
    /^install_traps$/ { i = NR } END { print (f && o && i && f < o && o < i) ? 1 : 0 }' scripts/ci.sh)" 1
# 13h The real tail of ci.sh (after run_stages): the marker override-oracle-cache = total `invalid` (exit 0, the message
#     names the env), together with a midnight override both are named; FAILED stays FAILED; without a marker ok.
tfn13="$(sed -n '/^ci_t0=\$SECONDS$/,$p' scripts/ci.sh)"
grep -q '^exit "\$failed"$' <<<"$tfn13" || { echo "tail of ci.sh not found" >&2; exit 1; }
tl13() {
  local dir="$tmp/13h" m
  rm -rf "$dir"
  mkdir -p "$dir/target/ci"
  (
    cd "$dir"
    eval "$fn"
    stamp=T rev=R logdir="$dir/target/ci" failed="$1" hard_failed="$1" stage_ok=1 oracle_dirty=0 KARAT_RESTORE_LOG=/dev/null
    stages=(difftest) CI_FULL=0
    : >target/ci/history.tsv
    shift
    for m in "$@"; do : >"$logdir/$m"; done
    run_stages() { :; }
    acceptance_m6_history() { :; }
    close_window() { :; }
    restore_history() { :; }
    rc=0
    (eval "$tfn13") >"$dir/out.txt" 2>&1 || rc=$?
    echo "$rc $(cut -f3,4 target/ci/history.tsv | tr '\t' ' ')|$(cat "$dir/out.txt")"
  )
}
check "13h override cache" "$(tl13 0 override-oracle-cache)" \
  "0 total invalid|ci: PASSED for R, INVALID for the gate (DIFFTEST_ORACLE_CACHE_CLEAR=0)"
check "13h two overrides" "$(tl13 0 override-oracle-cache override-midnight)" \
  "0 total invalid|ci: PASSED for R, INVALID for the gate (KARAT_CI_MIDNIGHT_GUARD=off DIFFTEST_ORACLE_CACHE_CLEAR=0)"
check "13h override cache + FAILED" "$(tl13 1 override-oracle-cache)" "1 total FAILED|ci: FAILED for R"
check "13h no override" "$(tl13 0)" "0 total ok|ci: PASSED for R"

# --- 14. M6 S4: lane chains (O10), front and run time limits, empty lanes, lock/ports/disk/slots, memory samples, O9,
#     concurrent checks, M6 acceptance, schedule of the `oracle: oe` scenarios, nightly ----------------------------------
# drv14 DIR STAGE...: a fake ci.sh as its own process (the run guard uses $$): the real runner functions and tail of
# ci.sh (from `ci_t0=$SECONDS`), fake stages. Env: FAKE_FULL (CI_FULL), FAKE_EXTRA (code before the tail), and the env
# of run_ci. `<status> <seconds>` in DIR/rc, the screen in DIR/out.txt, history in DIR/target/ci/history.tsv.
mkdir -p "$tmp/14"
{
  printf '%s\n' "$fn"
  take scripts/ci.sh restore_history mem_sampler mem_history run_watchdog lane_scripts
} >"$tmp/14/fn.sh"
sed -n '/^ci_t0=\$SECONDS$/,$p' scripts/ci.sh >"$tmp/14/tail.sh"
sed -n '/^unset group_name$/p' scripts/ci.sh >"$tmp/14/head.sh"
cat >"$tmp/14/ci.sh" <<'EOF2'
#!/usr/bin/env bash
set -euo pipefail
cd "$DRV_DIR"
source "$DRV_SRC/fn.sh"
source "$DRV_SRC/head.sh"
stamp=T rev=R logdir=target/ci/L KARAT_RESTORE_LOG=/dev/null MILESTONE="${FAKE_MILESTONE:-M5}"
failed=0 hard_failed=0 stage_ok=0 oracle_dirty=0 opened_window=0 CI_NIGHTLY=0 CI_FULL="${FAKE_FULL:-0}"
stage_groups=() slot_tokens=() stages=("$@")
mkdir -p "$logdir/groups" scripts
: >target/ci/history.tsv
ensure_karat_redis() { :; }
ensure_pristine_db() { :; }
oe_list() { :; }
cargo() { mkdir -p target/debug; : >target/debug/karat-difftest; }
schedule_oe_history() { :; }
acceptance_m6_history() { :; }
bg_limit() {
  local v="FAKE_BG_LIMIT_${1//-/_}"
  printf '%s\tfake %s\n' "${!v:-${FAKE_BG_LIMIT:-600}}" "$1"
}
stage_fake() {
  local rc_var="FAKE_RC_${1//-/_}" sleep_var="FAKE_SLEEP_${1//-/_}"
  date +%s.%N >"$logdir/$1.start"
  bash -c "exec -a $DRV_MARK-$1 sleep ${!sleep_var:-${FAKE_SLEEP:-0.3}}"
  date +%s.%N >"$logdir/$1.end"
  case " ${FAKE_EMPTY:-} " in *" $1 "*) lane_empty "$1" fake ;; esac
  [ "$1" != difftest ] || : >"$logdir/oracle-restored"
  return "${!rc_var:-0}"
}
for s in $ALL_STAGES; do eval "stage_$s() { stage_fake $s; }"; done
stage_oracle-final() { : >"$logdir/oracle-restored"; echo restored; }
printf '#!/usr/bin/env bash\nexit 0\n' >scripts/karat-env.sh
chmod +x scripts/karat-env.sh
[ -z "${FAKE_EXTRA:-}" ] || eval "$FAKE_EXTRA"
install_traps
source "$DRV_SRC/tail.sh"
EOF2
export ALL_STAGES
drv14() {
  local d="$1" rc=0 t0
  shift
  mkdir -p "$d/target/ci/L"
  t0="$(date +%s.%N)"
  DRV_DIR="$d" DRV_SRC="$tmp/14" DRV_MARK="ci-14-$$-$(basename "$d")" \
    timeout -k 5 90 bash "$tmp/14/ci.sh" "$@" >"$d/out.txt" 2>&1 || rc=$?
  echo "$rc $(awk -v a="$t0" -v b="$(date +%s.%N)" 'BEGIN { printf "%d", b - a }')" >"$d/rc"
}
h14() { cut -f3,4 "$1/target/ci/history.tsv" | grep -v '^prepare:\|^background:' | tr '\t\n' ':|'; }
rc14() { cut -d' ' -f1 "$1/rc"; }
ov14() { # 1 if A ends before B starts
  awk -v e="$(cat "$1/target/ci/L/$2.end")" -v s="$(cat "$1/target/ci/L/$3.start")" 'BEGIN { print (e <= s) ? 1 : 0 }'
}
# The drv14 cases run concurrently: each has its own directory and marker.
# 14a Chains: a step that fails (e2e-karat), a step that hangs (scenarios-oe, limit 1 s), and a dependent step whose
#     predecessor failed (release -> scaffold) do not stop other steps in any lane.
FAKE_RC_e2e_karat=3 FAKE_SLEEP_scenarios_oe=60 FAKE_BG_LIMIT_scenarios_oe=1 FAKE_RC_release=1 FAKE_SLEEP_difftest=2 \
  CI_KILL_GRACE=1 drv14 "$tmp/14a" difftest self-check e2e-karat desk-newsite desk-demo-app newsite backup-rt \
  scenarios-oe app newsite-oe rust-db rust-cli build release scaffold &
# 14b Limit of a foreground stage in a full run: e2e-oracle hangs alone, the oracle is still restored by oracle-final,
#     the next stages still run, the run is FAILED.
FAKE_FULL=1 FAKE_BG_LIMIT_e2e_oracle=1 FAKE_SLEEP_e2e_oracle=60 CI_KILL_GRACE=1 drv14 "$tmp/14b" oracle e2e-oracle audit &
# 14c Run limit: the running foreground stage and lanes are killed, later stages do not start, the oracle is restored.
FAKE_FULL=1 FAKE_BG_LIMIT_run=2 FAKE_SLEEP=60 CI_KILL_GRACE=1 drv14 "$tmp/14c" difftest self-check desk-newsite newsite audit &
# 14d A foreground stage in an ordinary run (not full) has no time limit.
FAKE_BG_LIMIT_audit=1 FAKE_SLEEP_audit=2 drv14 "$tmp/14d" audit &
# 14d2 The stage name is not inherited by the stage process: another ci.sh inside it (this test in the stage rust) would
#      give that name to its own guard and then kill it at the run limit. Also if the name already comes from the env of
#      ci.sh itself (name=outside).
FAKE_EXTRA='stage_audit() { bash -c "echo name=\${group_name-none}"; }' drv14 "$tmp/14d2" audit &
group_name=outside FAKE_EXTRA='stage_audit() { bash -c "echo name=\${group_name-none}"; }' drv14 "$tmp/14d3" audit &
# 14d4 The run limit still works with a stage name from an outside env (the cause of the failure of 14c and 14f in run
# 20261222T033218Z).
group_name=rust FAKE_FULL=1 FAKE_BG_LIMIT_run=1 FAKE_SLEEP=60 CI_KILL_GRACE=1 drv14 "$tmp/14d4" difftest rust-db &
# 14e Empty: does not fail an ordinary run but is never `ok`; a full run at the M6 gate fails; all empty = exit 1;
#     an empty lane that exits non-zero is still FAILED.
FAKE_EMPTY="newsite app" drv14 "$tmp/14e1" difftest newsite app rust-db &
FAKE_EMPTY="newsite" FAKE_FULL=1 FAKE_MILESTONE=M6 drv14 "$tmp/14e2" difftest newsite rust-db &
FAKE_EMPTY="newsite app" drv14 "$tmp/14e3" newsite app &
FAKE_EMPTY="newsite" FAKE_RC_newsite=1 drv14 "$tmp/14e4" newsite audit &
FAKE_EMPTY="newsite" FAKE_FULL=1 drv14 "$tmp/14e5" difftest newsite rust-db &
# 14f A ci.sh that is stuck after the run limit is stopped by force.
FAKE_FULL=1 FAKE_BG_LIMIT_run=1 CI_RUN_GRACE=1 CI_KILL_GRACE=1 \
  FAKE_EXTRA='mem_history() { while :; do sleep 0.2; done; }; : >"$logdir/mem.tsv"' drv14 "$tmp/14f" audit &
wait
d="$tmp/14a"
check "14a rc" "$(rc14 "$d")" 1
check "14a history" "$(h14 "$d")" "difftest:ok|self-check:ok|e2e-karat:FAILED|desk-newsite:ok|desk-demo-app:ok|newsite:ok|\
backup-rt:ok|scenarios-oe:FAILED time-limit|app:ok|newsite-oe:ok|rust-db:ok|rust-cli:ok|build:ok|release:FAILED|scaffold:FAILED not run|\
total:FAILED|"
check "14a app after scenarios-oe is killed" "$([ -s "$d/target/ci/L/app.end" ] && echo ran)" ran
check "14a scaffold not run" "$([ -e "$d/target/ci/L/scaffold.start" ] && echo ran || echo no)" no
check "14a reason in the log of scaffold" "$(cat "$d/target/ci/L/scaffold.log")" "ci: scaffold not run: needs release, which failed"
check "14a chain in order" "$(ov14 "$d" e2e-karat desk-newsite)$(ov14 "$d" desk-newsite desk-demo-app)$(ov14 "$d" desk-demo-app newsite)" 111
check "14a does not wait for the stuck step (< 15 s)" "$([ "$(cut -d' ' -f2 "$d/rc")" -lt 15 ] && echo yes)" yes
d="$tmp/14b"
check "14b rc" "$(rc14 "$d")" 1
check "14b history" "$(h14 "$d")" \
  "oracle:ok|front:e2e-oracle:FAILED time-limit 1s (fake e2e-oracle)|e2e-oracle:FAILED time-limit|audit:ok|oracle-final:ok|total:FAILED|"
d="$tmp/14c"
check "14c rc" "$(rc14 "$d")" 1
check "14c history" \
  "$(h14 "$d" | sed 's/front:difftest:[^|]*|//')" "difftest:FAILED time-limit|self-check:FAILED time-limit|\
desk-newsite:FAILED time-limit|newsite:FAILED time-limit|audit:FAILED time-limit|oracle-final:ok|\
run:time-limit:FAILED 2s (fake run)|total:FAILED|"
check "14c the stages after the limit are not started" \
  "$(ls "$d/target/ci/L" | grep -c '^\(audit\|newsite\).start$' || true)" 0
check "14c does not wait for the stuck stage (< 15 s)" "$([ "$(cut -d' ' -f2 "$d/rc")" -lt 15 ] && echo yes)" yes
check "14d no limit outside a full run" "$(rc14 "$tmp/14d") $(h14 "$tmp/14d")" "0 audit:ok|total:ok|"
check "14d2 the stage name is not inherited" "$(cat "$tmp/14d2/target/ci/L/audit.log")" "name=none"
check "14d3 a stage name from an outside env is not passed on" "$(cat "$tmp/14d3/target/ci/L/audit.log")" "name=none"
check "14d4 the run limit works with a stage name from an outside env" \
  "$(rc14 "$tmp/14d4") $(h14 "$tmp/14d4" | sed 's/front:difftest:[^|]*|//')" \
  "1 difftest:FAILED time-limit|rust-db:FAILED time-limit|oracle-final:ok|\
run:time-limit:FAILED 1s (fake run)|total:FAILED|"
check "14e ordinary run: empty is recorded, not ok" "$(rc14 "$tmp/14e1") $(h14 "$tmp/14e1")" \
  "0 difftest:ok|newsite:empty|app:empty|rust-db:ok|lane:empty:newsite app|total:ok|"
check "14e the background rows are empty too" \
  "$(grep -c '	background:\(app\|newsite\)	empty	' "$tmp/14e1/target/ci/history.tsv")" 2
check "14e the screen names the empty lanes" "$(tail -n 1 "$tmp/14e1/out.txt")" \
  "ci: PASSED for R (empty lanes, not tested: newsite app)"
check "14e full at gate M6 fails" "$(rc14 "$tmp/14e2") $(h14 "$tmp/14e2")" \
  "1 difftest:ok|newsite:FAILED empty|rust-db:ok|lane:empty:newsite|total:FAILED|"
check "14e all empty is not passed" "$(rc14 "$tmp/14e3") $(h14 "$tmp/14e3")" \
  "1 newsite:empty|app:empty|lane:empty:newsite app|total:empty|"
check "14e an empty lane that fails is still FAILED" \
  "$(rc14 "$tmp/14e4") $(h14 "$tmp/14e4" | cut -d'|' -f1)" "1 newsite:FAILED"
check "14e full at gate M5: empty does not fail the run" "$(rc14 "$tmp/14e5") $(h14 "$tmp/14e5")" \
  "0 difftest:ok|newsite:empty|rust-db:ok|lane:empty:newsite|total:ok|"
check "14f a ci.sh that is stuck after the run limit is stopped" "$(rc14 "$tmp/14f") $(h14 "$tmp/14f")" "143 audit:ok|"
check "14 no fake process is left" "$(pgrep -fc "^ci-14-$$-" || true)" 0
pkill -KILL -f "^ci-14-$$-" 2>/dev/null || true

# 14g The lock ci-full.lock (M6-D28, interfaces.md 13); background guards and slot holders do not hold it.
lfn="$(take scripts/ci.sh without_lock drop_full_lock take_full_lock mem_sampler run_watchdog)"
k14="$tmp/14g"
mkdir -p "$k14/L/groups"
lock_file14="$k14/target/locks/ci-full.lock"
# holder14 MODE: a process that takes the lock MODE, runs the memory sampler, the run guard and a background process
# through without_lock like ci.sh, writes its status to $k14/MODE.ready, and then waits. PID in $pid14.
holder14() {
  local i
  (
    cd "$k14"
    exec bash -c 'set -euo pipefail
      eval "$1"; stamp=T logdir=L CI_MEM_POLL=0.2; st=0
      take_full_lock "$2" 2>/dev/null || st=$?
      if [ "$st" = 0 ]; then mem_sampler "$$" & run_watchdog 600 "$$" & without_lock bash -c "sleep 3 &"; fi
      echo "$st" >"$2.ready"; exec sleep 30' _ "$lfn" "$1"
  ) >/dev/null 2>&1 &
  pid14=$!
  for ((i = 0; i < 100; i++)); do
    [ ! -s "$k14/$1.ready" ] || break
    sleep 0.05
  done
}
lock14() { flock -n "$1" "$lock_file14" true && echo free || echo held; }
holder14 full
check "14g full holds the exclusive lock" "$(cat "$k14/full.ready") $(lock14 -s)" "0 held"
check "14g content of the lock: stamp and pid" "$(cut -d' ' -f1,2 "$lock_file14")" "T $pid14"
check "14g nightly is refused during full" "$(cd "$k14" && CI_FULL_LOCK_WAIT=1 bash -c 'eval "$1"; stamp=N
  take_full_lock nightly 2>/dev/null; echo $?' _ "$lfn")" 2
kill -KILL "$pid14"
wait "$pid14" 2>/dev/null || true
check "14g ci.sh dies: the sampler, the run guard and the process without the lock do not hold it" "$(lock14 -x)" free
holder14 nightly
check "14g nightly shares: a commit may, a full run may not" "$(cat "$k14/nightly.ready") $(lock14 -s) $(lock14 -x)" "0 free held"
kill -KILL "$pid14"
wait "$pid14" 2>/dev/null || true
check "14g order at the start of ci.sh: lock, disk, ports, and then the rev" \
  "$(grep -o '^  take_full_lock "\$1" || exit 2$\|^  disk_guard hard || exit 2$\|^  check_ci_ports || exit 2$\|^rev="\$(git' \
    scripts/ci.sh | tr '\n' '|')" \
  '  take_full_lock "$1" || exit 2|  disk_guard hard || exit 2|  check_ci_ports || exit 2|rev="$(git|'

# 14h Ports and disk.
pfn14="$(take scripts/ci.sh check_ci_ports port_listening port_holder require_port disk_guard; sed -n '/^CI_PORTS=/p' scripts/ci.sh)
$(sed -n '/^DISK_MIN_GB=/p; /^SCAFFOLD_TARGET_GB=/p; /^CI_RUN_HOME_GB=/p' scripts/harness.sh)
$(take scripts/harness.sh port_in_use)"
port14() { # port14 "USED-PORT...": check_ci_ports with a fake port_listening
  (
    eval "$pfn14"
    busy14=" $1 "
    port_listening() { [[ "$busy14" = *" $1 "* ]]; }
    port_holder() { echo "process-$1"; }
    check_ci_ports 2>&1 && echo free || echo "st=$?"
  )
}
check "14h ports free" "$(port14 "")" free
check "14h used ports are refused, their holders are named" "$(port14 "20094 8022 9999")" \
  "ci: CI ports already in use (M6-D6): 8022 process-8022; 20094 process-20094
st=2"
check "14h the port list of M6-D6 is complete" \
  "$(eval "$pfn14"; echo "$CI_PORTS")" "8021 8022 8023 $(seq -s ' ' 20080 20097)"
# A real port holder (a random port from the kernel) is named; after it lets go the port is accepted.
python3 -I -c 'import socket, time
s = socket.socket(); s.bind(("127.0.0.1", 0)); s.listen(); print(s.getsockname()[1], flush=True); time.sleep(30)' >"$tmp/14h.port" &
pid14=$!
for ((i = 0; i < 100; i++)); do
  [ ! -s "$tmp/14h.port" ] || break
  sleep 0.05
done
port="$(cat "$tmp/14h.port")"
check "14h require_port names the holder of the port" \
  "$(eval "$pfn14"; require_port "$port" backup-rt 2>&1 | sed "s/$port/PORT/; s/pid=$pid14,fd=[0-9]*/PID/" || true)" \
  "FAILED: port PORT for backup-rt is in use by python3,PID"
check "14h require_port fails" \
  "$(eval "$pfn14"; require_port "$port" x 2>/dev/null && echo passed || echo refused)" refused
kill "$pid14"
wait "$pid14" 2>/dev/null || true
# The SMTP sink listens on the gateway of the oracle network, not on 127.0.0.1.
python3 -I -c 'import socket, time
s = socket.socket(); s.bind(("127.0.0.2", 0)); s.listen(); print(s.getsockname()[1], flush=True); time.sleep(30)' >"$tmp/14h.other" &
pid14=$!
for ((i = 0; i < 100; i++)); do
  [ ! -s "$tmp/14h.other" ] || break
  sleep 0.05
done
lain="$(cat "$tmp/14h.other")"
check "14h a listener on another address is seen" \
  "$(eval "$pfn14"; CI_PORTS="$lain"; check_ci_ports 2>/dev/null && echo free || echo "st=$?")" st=2
kill "$pid14"
wait "$pid14" 2>/dev/null || true
check "14h the listener is gone" "$(eval "$pfn14"; CI_PORTS="$lain"; check_ci_ports 2>&1 && echo free)" free
check "14h require_port with a free port" "$(eval "$pfn14"; require_port "$port" x 2>&1 && echo passed)" passed
# K-M6-12: port 20094 is used by the Karat of backup-rt and of scenarios-oe, so both must be in one lane (never
# concurrent).
lanes20094() { awk '{ a = b = 0; for (i = 1; i <= NF; i++) { if ($i == "backup-rt") a = i; if ($i == "scenarios-oe") b = i }
  if (a) ka = NR; if (b) kb = NR } END { print (ka && ka == kb) ? "serial" : "concurrent" }'; }
check "14h backup-rt and scenarios-oe are serial" "$(eval "$fn"; pair_of difftest | lanes20094)" serial
check "14h the check refuses two lanes" "$(printf 'self-check\nbackup-rt app\nscenarios-oe\n' | lanes20094)" concurrent
check "14h both steps check 20094 before they start" \
  "$(take scripts/ci.sh stage_backup-rt stage_scenarios-oe | grep -c '^  require_port 20094 \(backup-rt\|scenarios-oe\)$')" 2
disk14() { # disk14 GB-ROOT GB-HOME hard|soft [STAGE...]: the default is the stages of `full`
  local root="$1" home="$2" mode="$3" stages=("${@:4}")
  [ "$#" -gt 3 ] || read -r -d '' -a stages <<<"$ALL_STAGES" || true
  mkdir -p "$tmp/14h"
  printf '#!/bin/sh\nfor m; do :; done\necho Avail\ncase "$m" in /) echo " %sG" ;; *) echo " %sG" ;; esac\n' "$root" "$home" >"$tmp/14h/df"
  chmod +x "$tmp/14h/df"
  (eval "$pfn14"; eval "${limit14:-}"; PATH="$tmp/14h:$PATH"; disk_guard "$mode" 2>&1 && echo continue || echo "st=$?")
}
check "14h enough disk space" "$(disk14 15 21 hard)" continue
check "14h / too small: full is refused" "$(disk14 14 40 hard)" "ci: not enough free disk space (M6-D24): / 14 of 15 GB
st=2"
# Meeting point CI-3: a /home that the scaffold lane refuses is also refused at the start of a run that has that lane.
check "14h /home too small for scaffold: full is refused" "$(disk14 40 20 hard)" \
  "ci: not enough free disk space (M6-D24): /home 20 of 21 GB
st=2"
check "14h run without scaffold" \
  "$(disk14 15 15 hard oracle flake; disk14 15 14 hard oracle flake | tail -n 1)" "continue
st=2"
check "14h the warning uses the condition of full" "$(disk14 15 20 soft rust audit)" \
  "ci: WARNING: not enough free disk space (M6-D24): /home 20 of 21 GB; ci.sh full will refuse to start
continue"
# Both guards read the same limit from harness.sh: change it there and both follow.
a5fn14="$(sed -n '/^[a-z_]*() { df -P -B1G /,/^fi$/p' scripts/m6-acceptance5.sh)"
a5disk14() { # a5disk14 GB-TARGET GB-WORK: the disk guard of m6-acceptance5.sh
  (
    eval "$pfn14"
    eval "${limit14:-}"
    target=target work=work
    df() { [ "$4" = target ] && printf 'h\n1 2 3 %s\n' "$gb_target" || printf 'h\n1 2 3 %s\n' "$gb_work"; }
    gb_target="$1" gb_work="$2"
    eval "$a5fn14" 2>/dev/null
    echo ran
  ) || echo "st=$?"
}
check "14h scaffold guard" "$(a5disk14 19 15; a5disk14 18 15; a5disk14 19 14)" "ran
st=2
st=2"
# UJI-1: the run writes to /home before the scaffold lane, so the threshold at the start = the threshold at the end + a
# reserve, whatever the limit.
reserve14() { # reserve14 LIMIT: the /home threshold of the start guard and of the scaffold guard, then their difference
  local limit14="$1" first last
  for ((first = 1; first < 60; first++)); do [ "$(disk14 60 "$first" hard)" != continue ] || break; done
  for ((last = 1; last < 60; last++)); do [ "$(a5disk14 "$last" 60)" != ran ] || break; done
  echo "$first $last $((first - last))"
}
check "14h start threshold = end threshold + reserve" "$(reserve14 :)" "21 19 2"
check "14h the scaffold limit changes in one place" "$(reserve14 SCAFFOLD_TARGET_GB=9)" "26 24 2"
check "14h the reserve changes in one place" "$(reserve14 CI_RUN_HOME_GB=5)" "24 19 5"
check "14h the mutation that drops the reserve is caught" \
  "$(pfn14="${pfn14/ + CI_RUN_HOME_GB/}"; reserve14 :)" "19 19 0"
check "14h the quick stages only warn" "$(disk14 3 3 soft | grep -c '^ci: WARNING\|^continue$')" 2

# 14i The OE and release slots are reserved once per run and released at the end together with a CI OE that was left
# behind.
sfn14="$(take scripts/ci.sh without_lock hold_slots release_slots)"
slot14() { # slot14 REFUSED-CLASS: status, tokens, and the recorded calls of res-lock.sh and oracle-sandbox.sh
  local d="$tmp/14i"
  rm -rf "$d"
  mkdir -p "$d/scripts" "$d/target/oe/ci2"
  printf '#!/bin/sh\necho "res-lock $1 $2" >>calls\n[ "$1" != hold ] || { [ "$2" != "%s" ] || exit 1; echo "tok-$4"; }\n' "$1" \
    >"$d/scripts/res-lock.sh"
  printf '#!/bin/sh\necho "oe $SANDBOX_STAGE $*" >>calls\n' >"$d/scripts/oracle-sandbox.sh"
  chmod +x "$d"/scripts/*.sh
  (
    cd "$d"
    eval "$sfn14"
    stamp=T logdir=L slot_tokens=() st=0
    unset CI_OE1_TOKEN CI_OE2_TOKEN
    hold_slots 2>/dev/null || st=$?
    echo "$st [${CI_OE1_TOKEN:-}] [${CI_OE2_TOKEN:-}] ${#slot_tokens[@]}"
    release_slots
    release_slots
    echo "left ${#slot_tokens[@]}"
    tr '\n' '|' <calls
  )
}
check "14i two oe slots and one release slot, released once" "$(slot14 none)" "0 [tok-ci-T-oe1] [tok-ci-T-oe2] 3
left 0
res-lock hold oe|res-lock hold oe|res-lock hold release|oe ci2 down --drop|res-lock release tok-ci-T-oe1|\
res-lock release tok-ci-T-oe2|res-lock release tok-ci-T-build|"
check "14i release slot not acquired: refused, the held ones are released" "$(slot14 release)" "2 [] [] 2
left 0
res-lock hold oe|res-lock hold oe|res-lock hold release|oe ci2 down --drop|res-lock release tok-ci-T-oe1|\
res-lock release tok-ci-T-oe2|"

# 14j Memory samples: name of the running stage, minimum per stage, marker below 1,536 MiB, no samples.
m14="$tmp/14j"
mkdir -p "$m14/L/groups" "$m14/target/ci"
mfn14="$(take scripts/ci.sh history_line mem_history)"
mem14() {
  (
    cd "$m14"
    eval "$mfn14"
    stamp=T rev=R logdir="$1"
    : >target/ci/history.tsv
    mem_history
    cut -f3,4 target/ci/history.tsv | tr '\t\n' ' |'
  )
}
printf '100\t4000\trust e2e-oracle \n110\t1535\trust \n120\t1536\tdifftest \n' >"$m14/L/mem.tsv"
check "14j minimum per stage" "$(mem14 L)" "mem:difftest min 1536 MiB of 1 samples|mem:e2e-oracle min 4000 MiB of 1 samples|\
mem:run min 1535 MiB of 3 samples, BELOW 1536 MiB|mem:rust min 1535 MiB of 2 samples, BELOW 1536 MiB|"
check "14j no samples" "$(mem14 missing)" "mem:run no samples|"
printf 'MemTotal: 9\nMemAvailable:   2097152 kB\n' >"$m14/meminfo"
echo difftest >"$m14/L/groups/1"
echo rust-db >"$m14/L/groups/2"
rm "$m14/L/mem.tsv"
(
  cd "$m14"
  eval "$lfn"
  logdir=L
  sleep 0.5 &
  p=$!
  CI_MEMINFO=meminfo CI_MEM_POLL=0.1 mem_sampler "$p" &
  wait
)
check "14j the sampler reads MemAvailable and the running stages" "$(cut -f2,3 "$m14/L/mem.tsv" | sort -u)" "2048	difftest rust-db "
check "14j the sampler records the free space of /home" "$(cut -f4 "$m14/L/mem.tsv" | grep -cvx '[0-9][0-9]*')" 0
check "14j the sampler touches the slot heartbeat" "$([ -e "$m14/L/slot.heartbeat" ] && echo yes)" yes

# 14k lane_scripts: no script = empty; some = recorded; all are run even if one fails.
lane14() { # lane14 SCRIPT:RC...: `<status> <empty?> <number of scripts that ran> <history>`
  local d="$tmp/14k" s
  rm -rf "$d"
  mkdir -p "$d/scripts" "$d/target/ci" "$d/L"
  for s in "$@"; do
    printf '#!/bin/sh\necho "ran $0 $* $M6_LOG_DIR $KARAT_NO_BUILD"\nexit %s\n' "${s#*:}" >"$d/scripts/${s%%:*}"
    chmod +x "$d/scripts/${s%%:*}"
  done
  (
    cd "$d"
    source "$tmp/14/fn.sh"
    stamp=T rev=R logdir=L st=0
    : >target/ci/history.tsv
    lane_scripts newsite a.sh=S7b b.sh=S17 >out 2>&1 || st=$?
    echo "$st [$(cat L/newsite.empty 2>/dev/null || echo filled)] $(grep -c '^ran ' out || true) $(cut -f3,4 target/ci/history.tsv | tr '\t\n' ' |')"
  )
}
check "14k no script: empty" "$(lane14)" "0 [S7b a.sh, S17 b.sh] 0 "
check "14k one script is missing: recorded" "$(lane14 b.sh:0)" "0 [filled] 1 newsite:missing S7b a.sh|"
check "14k a failing script does not stop the next one" "$(lane14 a.sh:2 b.sh:0)" "1 [filled] 2 "
check "14k arguments and env of a script" "$(lane14 a.sh:0 b.sh:0 >/dev/null; grep '^ran' "$tmp/14k/out" | head -n 1)" \
  "ran scripts/a.sh --ci L/a 1"
# A lane script that exists must know `--ci`: in G2 `migrate-parity.sh` refused it, so the step `migrate-oe` could
# never pass. `migrate-parity.sh` must be among those read, so that the pattern does not silently match nothing.
lane_files="$(sed -n '/^stage_.* lane_scripts /{s/.* lane_scripts [^ ]* //;s/=S[0-9a-z]*//g;s/[;}]//g;p}' scripts/ci.sh)"
check "14k the list of lane scripts is read" "$(grep -c 'migrate-parity.sh' <<<"$lane_files")" 1
for f in $lane_files; do
  [ ! -e "scripts/$f" ] || check "14k $f knows --ci" \
    "$(grep -qE -- '^ *--ci\)|= --ci \]' "scripts/$f" && echo yes || echo no)" yes
done

# 14l O9: the self-check step on OE-1. An OE that fails to start fails the step without falling back to the live oracle.
ofn14="$(take scripts/ci.sh history_line drop_full_lock require_port oe_session oe_verify oe_reset self_check_history self_check_oe \
  stage_self-check scenarios_oe oe_vs_karat stage_scenarios-oe lane_empty oe_lane_names oe_self_names)"
oe14() { # oe14 FUNCTION: runs FUNCTION with a fake oracle-sandbox.sh, difftest.sh, and MariaDB; prints its status
  local d="$tmp/14l"
  rm -rf "$d"
  mkdir -p "$d/scripts" "$d/target/ci" "$d/L" "$d/fixtures" "$d/scenarios/read"
  echo x >"$d/fixtures/verify-v9.sql"
  : | tee "$d/scenarios/read"/{a,b,z}.yaml
  cat >"$d/scripts/oracle-sandbox.sh" <<'FAKE'
#!/bin/sh
echo "oe $SANDBOX_STAGE $SANDBOX_DB $SANDBOX_HTTP_PORT/$SANDBOX_REDIS_PORT/$SANDBOX_SOCKETIO_PORT tok=$SANDBOX_SLOT_TOKEN $*" >>calls
# The first `down` (initial cleanup) always succeeds; only one after serve fails.
if [ "$1" = "${FAKE_OE_FAIL:-}" ] && { [ "$1" != down ] || [ -e started ]; }; then exit 1; fi
if [ "$1" = serve ]; then : >started; echo "export DIFFTEST_ORACLE_BASE=http://oe"; fi
exit 0
FAKE
  # FAKE_DT_RC_SELF only for calls with `--self-check`, FAKE_DT_RC for all of them.
  cat >"$d/scripts/difftest.sh" <<'FAKE'
#!/bin/sh
echo "difftest ${DIFFTEST_ORACLE_BASE:-LIVE} $*" >>calls
echo "${DIFFTEST_SUMMARY_OUT:-}" >>summary
echo "${DIFFTEST_SINK_PORT:-}" >sink
case "$1" in --self-check) exit "${FAKE_DT_RC_SELF:-${FAKE_DT_RC:-0}}" ;; esac
exit "${FAKE_DT_RC:-0}"
FAKE
  chmod +x "$d"/scripts/*.sh
  (
    cd "$d"
    eval "$ofn14"
    stamp=T rev=R logdir=L MILESTONE=M5 PROPERTY_SELF_CASES=7 ORACLE_DB_ROOT_PASSWORD=x ORACLE_DB_PORT=1
    CI_OE1_TOKEN=t1 CI_OE2_TOKEN=t2 st=0
    : >target/ci/history.tsv
    [ -z "${OE14_EXTRA:-}" ] || eval "$OE14_EXTRA"
    port_in_use() { [ "${FAKE_PORT_USED:-}" = "$1" ]; }
    port_holder() { echo fake; }
    midnight_guard() { return "${FAKE_MG:-0}"; }
    timing_history() { :; }
    jobs_history() { :; }
    ensure_karat_redis() { :; }
    pristine_manifest_file() { echo manifest; }
    difftest_bin() {
      echo "bin $1 ${*: -2}" >>calls
      [ "$1" != "${FAKE_BIN_FAIL:-}" ]
    }
    _mariadb_root() { # verification number FAKE_DIFF finds a difference
      local n
      n=$(($(cat n 2>/dev/null || echo 0) + 1))
      echo "$n" >n
      if [ "$n" = "${FAKE_DIFF:-0}" ]; then printf 'tabX\t1\t2\tDIFF\nTOTAL DIFF\t0\t1\tDIFF\n'; else printf 'TOTAL DIFF\t0\t0\tok\n'; fi
    }
    set +e
    (set -euo pipefail; "$1") >out 2>&1
    st=$?
    set -e
    echo "$st"
  )
}
check "14l self-check on the OE passes" "$(oe14 stage_self-check)" 0
check "14l order: OE up, self-check of all scenarios, reset, verification, down" \
  "$(sed 's/ karat_citest_m6oe 20080\/20081\/20082 tok=t1//' "$tmp/14l/calls" | tr '\n' '|')" \
  "oe ci1 down --drop|oe ci1 serve|oe ci1 worker|oe ci1 socketio|difftest http://oe --self-check --without-fresh --without app/ --property 7|\
bin reset-db --pristine karat_pristine|bin reset-db --manifest manifest|oe ci1 down --drop|"
check "14l OE-1 uses the CI ports, DB, and slot" "$(sed -n 2p "$tmp/14l/calls")" \
  "oe ci1 karat_citest_m6oe 20080/20081/20082 tok=t1 serve"
check "14l SMTP sink of OE-1" "$(cat "$tmp/14l/sink")" 20083
# An orphaned OE heartbeat (`sleep 60`) after the step is done does not hold ci-full.lock.
check "14l the run lock is free as soon as the OE step ends" "$(
  exec {full_lock_fd}<>"$tmp/14l.lock"
  flock -x "$full_lock_fd"
  oe14 stage_self-check
  exec {full_lock_fd}>&-
  flock -n -x "$tmp/14l.lock" true && echo free || echo held
)" "0
free"
check "14l two fixture verifications" "$(grep -c '^verify OE \(before\|after\): ' "$tmp/14l/out")" 2
check "14l history row" "$(cut -f3,4 "$tmp/14l/target/ci/history.tsv" | head -n 1)" "difftest:self-check	ok oe"
check "14l the OE fails to start: fails, does not fall back to the live oracle" \
  "$(FAKE_OE_FAIL=serve oe14 stage_self-check) $(grep -c '^difftest' "$tmp/14l/calls" || true) $(cut -f4 "$tmp/14l/target/ci/history.tsv" | head -n 1)" \
  "1 0 FAILED oe"
check "14l the worker fails: fails, the OE is taken down" \
  "$(FAKE_OE_FAIL=worker oe14 stage_self-check) $(tail -n 1 "$tmp/14l/calls" | grep -c 'down --drop$')" "1 1"
check "14l OE DB differs before the run: the self-check is not run" \
  "$(FAKE_DIFF=1 oe14 stage_self-check) $(grep -c '^difftest' "$tmp/14l/calls" || true)" "1 0"
check "14l OE DB differs after the reset: fails" "$(FAKE_DIFF=2 oe14 stage_self-check)" 1
check "14l the reset of the OE DB fails: fails" "$(FAKE_BIN_FAIL=reset-db oe14 stage_self-check)" 1
check "14l the self-check fails: fails, the OE is still reset and taken down" \
  "$(FAKE_DT_RC=1 oe14 stage_self-check) $(grep -c '^bin reset-db' "$tmp/14l/calls") $(tail -n 1 "$tmp/14l/calls" | grep -c 'down --drop$')" "1 2 1"
check "14l the OE cannot be taken down: fails" "$(FAKE_OE_FAIL=down oe14 stage_self-check)" 1
check "14l midnight guard: 75 without an OE" "$(FAKE_MG=3 oe14 stage_self-check) $([ -e "$tmp/14l/calls" ] && echo present || echo -)" "75 -"
# `oracle: oe` scenarios on OE-2: only the names of its part, self-check and then OE vs Karat, also if the step
# `self-check` is part of the run.
oe_list14='oe_list() { printf "read/a\t-\nread/b\t-\napp/c\t-\nsite/d\tfresh\n" >L/oe-list.tsv; }'
for v14 in 0 1; do
  check "14l scenarios-oe: self-check, then OE vs Karat (CI_SELF_OE=$v14)" \
    "$(OE14_EXTRA="$oe_list14; CI_SELF_OE=$v14 CI_SELF_OE2=1" oe14 stage_scenarios-oe) $(grep '^difftest' "$tmp/14l/calls")" \
    "0 difftest http://oe --self-check --only-exact read/a --only-exact read/b
difftest http://oe --milestone M5 --only-exact read/a --only-exact read/b"
done
check "14l scenarios-oe: two summaries for schedule_oe" "$(tr '\n' ' ' <"$tmp/14l/summary")" \
  "L/scenarios-oe-self-summary.tsv L/scenarios-oe-summary.tsv "
check "14l scenarios-oe: the self-check duration is recorded" "$(cut -f3,4 "$tmp/14l/target/ci/history.tsv")" "scenarios-oe:self-check	ok"
check "14l scenarios-oe uses OE-2" "$(sed -n 2p "$tmp/14l/calls")" "oe ci2 karat_citest_m6so 20095/20096/20097 tok=t2 serve"
check "14l the SMTP sink of OE-2 is not the one of the stage difftest" "$(cat "$tmp/14l/sink")" 20085
check "14l scenarios-oe fails if oracle vs Karat fails" \
  "$(FAKE_DT_RC=1 FAKE_DT_RC_SELF=0 OE14_EXTRA="$oe_list14; CI_SELF_OE=1" oe14 stage_scenarios-oe)" 1
check "14l scenarios-oe fails if only the self-check fails; OE vs Karat still runs" \
  "$(FAKE_DT_RC_SELF=1 OE14_EXTRA="$oe_list14; CI_SELF_OE=1" oe14 stage_scenarios-oe) $(grep -c '^difftest' "$tmp/14l/calls") $(
    cut -f3,4 "$tmp/14l/target/ci/history.tsv")" "1 2 scenarios-oe:self-check	FAILED"
# The self-check step leaves out that part if the step scenarios-oe is part of the run, and fails if its list cannot be
# used.
check "14l the self-check leaves out the scenarios of the step scenarios-oe" \
  "$(OE14_EXTRA="$oe_list14; CI_SELF_OE2=1" oe14 stage_self-check) $(grep '^difftest' "$tmp/14l/calls")" \
  "0 difftest http://oe --self-check --without-fresh --without app/ --without read/b --without read/a --property 7"
check "14l the self-check without the step scenarios-oe: all of them, without reading the list" \
  "$(OE14_EXTRA='oe_list() { return 1; }; CI_SELF_OE2=0' oe14 stage_self-check) $(grep '^difftest' "$tmp/14l/calls")" \
  "0 difftest http://oe --self-check --without-fresh --without app/ --property 7"
self14() { # self14 LIST [SCENARIO_FILE]: stage_self-check fails before the OE starts; prints status, OE, history row, message
  local st
  st="$(OE14_EXTRA="oe_list() { $1; }; CI_SELF_OE2=1${2:+; mkdir -p scenarios/${2%/*}; : >scenarios/$2}" oe14 stage_self-check)"
  echo "$st $([ -e "$tmp/14l/calls" ] && echo oe || echo -) $(cut -f4 "$tmp/14l/target/ci/history.tsv")"
  cat "$tmp/14l/out"
}
check "14l self-check: an ordinary scenario with the same prefix" "$(self14 'printf "read/a\t-\n" >L/oe-list.tsv' read/a_new.yaml)" \
  "1 - FAILED (scenarios-oe list)
FAILED: the OE-1 self-check loses scenarios that do not run in another OE lane:
  read/a_new is left out by --without read/a"
check "14l self-check: empty list" "$(self14 ': >L/oe-list.tsv')" "1 - FAILED (scenarios-oe list)
FAILED: no scenarios for the step scenarios-oe in L/oe-list.tsv"
check "14l self-check: unreadable list" "$(self14 'echo broken; return 1')" "1 - FAILED (scenarios-oe list)"
check "14l port 20094 still in use: fails before the OE starts (K-M6-12)" \
  "$(FAKE_PORT_USED=20094 OE14_EXTRA="$oe_list14" oe14 stage_scenarios-oe) $([ -e "$tmp/14l/calls" ] && echo oe || echo -) $(cat "$tmp/14l/out")" \
  "1 - FAILED: port 20094 for scenarios-oe is in use by fake"
check "14l no oracle: oe scenarios: empty, no OE" \
  "$(OE14_EXTRA='oe_list() { : >L/oe-list.tsv; }' oe14 stage_scenarios-oe) $([ -e "$tmp/14l/L/scenarios-oe.empty" ] && echo empty) $([ -e "$tmp/14l/calls" ] && echo oe || echo -)" \
  "0 empty -"
# The real stage lists of ci.sh: default, full, KARAT_CI_SELF_ON_LIVE=1, nightly.
list14="$(sed -n '/^stages=("\$@")$/,/^case .* CI_SELF_OE2=0 ;; esac$/p' scripts/ci.sh)"
stages14() {
  env -u KARAT_CI_SELF_ON_LIVE ${SELF_LIVE14:+KARAT_CI_SELF_ON_LIVE=1} bash -c 'set -euo pipefail; t="$1"; shift; eval "$t
:"
    [ -z "${OE2_14:-}" ] || { echo "$CI_SELF_OE2"; exit; }
    echo "$CI_SELF_OE $CI_SELF_LIVE $CI_NIGHTLY ${stages[*]}"' _ "$list14" "$@"
}
check "14l default" "$(stages14)" "0 0 0 rust audit"
check "14l full: self-check on the OE" "$(stages14 full)" "1 0 0 $full"
check "14l full KARAT_CI_SELF_ON_LIVE=1: no step self-check" "$(SELF_LIVE14=1 stages14 full)" "0 1 0 ${full/self-check /}"
check "14l nightly" "$(stages14 nightly)" "0 0 1 oracle migrate-oe flake property nfr8"
export OE2_14=1
check "14l the self-check moves to scenarios-oe only if that step is in the run" \
  "$(stages14 full)$(stages14 self-check)$(stages14 self-check scenarios-oe)$(stages14 newsite-oe)$(stages14 nightly)" 10100
unset OE2_14
check "14l a self-check on the live oracle is recorded" "$(grep -c '^\[ "\$CI_SELF_LIVE" = 0 \] || history_line self-check:source ' scripts/ci.sh)" 1

# 14m The feature desk-bundle and the concurrent checks.
cfn14="$(take scripts/ci.sh desk_bundle_guard run_checks)"
bundle14() {
  (
    eval "$cfn14"
    cargo() {
      printf '%s\n' "serde v1.0.0 [std]" "karat-cli v0.1.0 (/x) [default]" "${FAKE_TREE:-karat-web v0.1.0 (/x) [default]}"
      return "${FAKE_TREE_RC:-0}"
    }
    desk_bundle_guard 2>&1 && echo passed || echo "st=$?"
  )
}
check "14m without desk-bundle" "$(bundle14)" "desk-bundle is not a default feature (2 workspace crate lines checked)
passed"
check "14m active desk-bundle is refused" "$(FAKE_TREE='karat-web v0.1.0 (/x) [default,desk-bundle]' bundle14 | tail -n 2 | tr '\n' '|')" \
  "karat-web v0.1.0 (/x) [default,desk-bundle]|st=1|"
check "14m cargo tree fails: refused" "$(FAKE_TREE_RC=1 bundle14 | tail -n 1)" "st=1"
t14=$SECONDS
check "14m run_checks: all run, in order, a failure is read" \
  "$(eval "$cfn14"; run_checks "sleep 1.5; echo one" "sleep 1.5; echo two; exit 3" "sleep 1.5; echo three" && echo passed || echo "st=$?")" \
  "--- sleep 1.5; echo one: ok
one
--- sleep 1.5; echo two; exit 3: FAILED
two
--- sleep 1.5; echo three: ok
three
st=1"
check "14m run_checks concurrent (< 4 s)" "$([ $((SECONDS - t14)) -lt 4 ] && echo yes)" yes
# The Desk bundle from the bench's `sites/assets`: apps and their `node_modules` are symlinks, and `node_modules` has
# all npm packages. Only the allowlist of DEV-39 goes in.
b14="$tmp/14m"
allow14="$(sed -n '/^node_modules_paths=(/,/^)/{//!p}' scripts/karat-env.sh | xargs -n 1)"
for a in frappe other; do
  mkdir -p "$b14/apps/$a/public/dist" "$b14/apps/$a/node_modules"/{ace-builds,esbuild/bin,.cache} "$b14/assets"
  ln -s "$b14/apps/$a/public" "$b14/assets/$a"
  ln -s "$b14/apps/$a/node_modules" "$b14/apps/$a/public/node_modules"
  tee "$b14/apps/$a/public/dist/a.js"{,.map} "$b14/apps/$a/node_modules"/{ace-builds/package.json,esbuild/bin/x,.cache/x} <<<x >/dev/null
done
echo '{}' >"$b14/assets/assets.json"
want14="assets.json frappe/dist/a.js other/dist/a.js"
for p in $allow14; do
  case "$p" in *.js | *.css) ;; *) p="$p/content.js" ;; esac
  mkdir -p "$b14/apps/frappe/node_modules/${p%/*}"
  tee "$b14/apps/frappe/node_modules/$p"{,.map} <<<x >/dev/null
  want14+=" frappe/node_modules/$p"
done
check "14m bundle from the bench: only the allowlist of node_modules" \
  "$(scripts/vendor-upstream.sh --desk-bundle "$b14/assets" "$b14/bundle" >/dev/null; cut -c67- "$b14/bundle/MANIFEST.sha256")" \
  "$(tr ' ' '\n' <<<"$want14" | LC_ALL=C sort)"
check "14m bundle: a missing path of the allowlist is refused" "$(mv "$b14/apps/frappe/node_modules/qz-tray" "$b14/qz-tray"
  scripts/vendor-upstream.sh --desk-bundle "$b14/assets" "$b14/partial" >/dev/null 2>&1 &&
  echo passed || echo refused)" refused

# 14n M6 acceptance: FAILED fails the run at any gate; `missing` only a full run at the M6 gate.
afn14="$(take scripts/ci.sh history_line milestone_num acceptance_m6_history)"
acc14() { # acc14 GATE FULL OUTPUT [STATUS]: `<failed> <history>` with a fake ci-stats.py
  local d="$tmp/14n"
  mkdir -p "$d/scripts/report" "$d/target/ci"
  printf 'import sys\nprint("%s", end="")\nsys.exit(%s)\n' "$3" "${4:-0}" >"$d/scripts/report/ci-stats.py"
  (
    cd "$d"
    eval "$afn14"
    stamp=T rev=R logdir=L MILESTONE="$1" CI_FULL="$2" failed=0 hard_failed=0 stages=(newsite)
    : >target/ci/history.tsv
    acceptance_m6_history >/dev/null 2>&1
    echo "$failed $(cut -f3,4 target/ci/history.tsv | tr '\t\n' ' |')"
  )
}
check "14n ok" "$(acc14 M6 1 'acceptance-m6:3\tok\t1 s\n')" "0 acceptance-m6:3 ok 1 s|"
check "14n FAILED at gate M5" "$(acc14 M5 0 'acceptance-m6:3\tFAILED\tx\n')" "1 acceptance-m6:3 FAILED x|"
check "14n missing: full at gate M5 does not fail" "$(acc14 M5 1 'acceptance-m6:3\tmissing\tx\n' | cut -d' ' -f1)" 0
check "14n missing: full at gate M6 fails" "$(acc14 M6 1 'acceptance-m6:3\tmissing\tx\n' | cut -d' ' -f1)" 1
check "14n missing: a partial run at gate M6 does not fail" "$(acc14 M6 0 'acceptance-m6:3\tmissing\tx\n' | cut -d' ' -f1)" 0
check "14n the counter fails: the run fails" "$(acc14 M5 0 '' 2)" "1 acceptance-m6 FAILED could not be computed|"

# 14o Schedule of the `oracle: oe` scenarios (R0B-3) with the real ci-stats.py: every name in exactly one OE lane.
jfn14="$(take scripts/ci.sh history_line oe_list oe_lane_names oe_self_names schedule_oe schedule_oe_history; sed -n '/^OE_LANES=/p' scripts/ci.sh)"
sched14() { # sched14 plan|result LIST [LANE=NAME,NAME...]...: `<status or failed> <verdict line>`
  local d="$tmp/14o" mode="$1" l n
  rm -rf "$d"
  mkdir -p "$d/scripts/report" "$d/target/ci" "$d/L"
  cp scripts/report/ci-stats.py "$d/scripts/report/"
  printf "$2" >"$d/list"
  # Fake scenario files: all names in the lists, the dbdiff rules, the property specification, and FAKE_SCENARIO.
  for n in $(cut -f1 "$d/list" | sed 's/$/.yaml/') write/dbdiff.yaml property/filters.yaml ${FAKE_SCENARIO:-}; do
    mkdir -p "$d/scenarios/${n%/*}"
    : >"$d/scenarios/$n"
  done
  shift 2
  for l in "$@"; do
    printf 'dir\tx\t1\n' >"$d/L/${l%%=*}-summary.tsv"
    for n in $(tr ',' ' ' <<<"${l#*=}"); do printf 'ran\t%s\n' "$n" >>"$d/L/${l%%=*}-summary.tsv"; done
  done
  (
    cd "$d"
    eval "$jfn14"
    stamp=T rev=R logdir=L CI_SELF_OE="${FAKE_SELF_OE:-1}" failed=0 hard_failed=0 st=0
    : >target/ci/history.tsv
    difftest_bin() {
      cat list
      return "${FAKE_LIST_RC:-0}"
    }
    if [ "$mode" = plan ]; then
      schedule_oe plan >out 2>&1 || st=$?
      echo "$st $(tail -n 1 out | tr '\t' ' ')"
    else
      schedule_oe_history >out 2>&1
      echo "$failed $(cut -f3,4 target/ci/history.tsv | tr '\t' ' ')"
    fi
  )
}
D14='read/a\t-\napp/c\t-\nsite/d\tfresh\n'
check "14o plan: three lanes" "$(sched14 plan "$D14")" "0 schedule-oe ok 3 scenarios oracle: oe, 0 violations"
check "14o plan: an empty list fails" "$(sched14 plan ''; head -n 1 "$tmp/14o/out")" \
  "1 schedule-oe empty no scenarios oracle: oe
FAILED: no scenarios for the step scenarios-oe in L/oe-list.tsv"
check "14o plan: an ordinary scenario with the same prefix" \
  "$(FAKE_SCENARIO=read/a_new.yaml sched14 plan "$D14"; grep -v ^schedule "$tmp/14o/out")" \
  "1 schedule-oe ok 3 scenarios oracle: oe, 0 violations
FAILED: the OE-1 self-check loses scenarios that do not run in another OE lane:
  read/a_new is left out by --without read/a"
check "14o plan: a .yml file is a scenario too" "$(FAKE_SCENARIO=read/a_new.yml sched14 plan "$D14" | cut -c1)" 1
check "14o plan: the dbdiff rules and property/ are not scenarios" \
  "$(sched14 plan 'write/dbdif\t-\nproperty/filter\t-\n')" "0 schedule-oe ok 2 scenarios oracle: oe, 0 violations"
check "14o plan: another oracle: oe scenario with the same prefix" "$(sched14 plan 'read/a\t-\nread/a_new\t-\n')" \
  "0 schedule-oe ok 2 scenarios oracle: oe, 0 violations"
check "14o plan: a fresh scenario with the same prefix" "$(sched14 plan 'read/a\t-\nread/a_new\tfresh\n')" \
  "0 schedule-oe ok 2 scenarios oracle: oe, 0 violations"
# The rule that oe_self_names copies is still the one the harness uses.
check "14o the rule of --without and the scenario list in the harness" "$(
  sed -n '/^fn without_prefix/,/^}/p' crates/karat-difftest/src/main.rs |
    grep -c 'selected.retain(|l| prefix.is_empty() || !l.scenario.name.starts_with(prefix.as_str()));'
  sed -n '/^fn load_scenarios/,/^}/p' crates/karat-difftest/src/main.rs |
    grep -cF -e 'Some("yaml" | "yml")' -e '!r.starts_with(PROPERTY_DIR) && r != Path::new(dbdiff::CONFIG_FILE)'
  grep -c 'if sc.name != l.rel {' crates/karat-difftest/src/scenario.rs)" "1
2
1"
check "14o plan: a fresh app/ scenario matches two lanes" "$(sched14 plan 'app/c\tfresh\n')" \
  "1 schedule-oe FAILED 1 scenarios oracle: oe, 1 violations"
check "14o plan: a broken scenario file = failed" "$(FAKE_LIST_RC=2 sched14 plan 'read/a\t-\n')" "1 FAILED: karat-difftest --list-oe"
L14=(scenarios-oe=read/a app=app/c newsite-oe=site/d difftest-self=read/a,app/c,site/d difftest=read/z)
check "14o result: complete" "$(sched14 result "$D14" "${L14[@]}")" "0 schedule-oe ok 3 scenarios oracle: oe, 0 violations"
check "14o result: empty list" "$(sched14 result '' difftest=read/z)" "0 schedule-oe empty no scenarios oracle: oe"
check "14o result (a) does not run in any lane" "$(sched14 result "$D14" scenarios-oe=read/z "${L14[@]:1}")" \
  "1 schedule-oe FAILED 3 scenarios oracle: oe, 1 violations"
check "14o result (b) in two lanes" "$(sched14 result "$D14" scenarios-oe=read/a,app/c "${L14[@]:1}"; grep -c 'app/c ran in 2 lanes' "$tmp/14o/out")" \
  "1 schedule-oe FAILED 3 scenarios oracle: oe, 1 violations
1"
check "14o result (c) on the live oracle" "$(sched14 result "$D14" "${L14[@]:0:4}" difftest=read/a | cut -c1-20)" "1 schedule-oe FAILED"
check "14o result (c) self-check on the live oracle" "$(FAKE_SELF_OE=0 sched14 result "$D14" "${L14[@]}" | cut -c1-20)" "1 schedule-oe FAILED"
check "14o result (d) the summary of a lane is missing" "$(sched14 result "$D14" "${L14[@]:1}"; grep -c 'the summary of lane scenarios-oe is missing' "$tmp/14o/out")" \
  "1 schedule-oe FAILED 3 scenarios oracle: oe, 2 violations
1"
check "14o result: no self-check" "$(sched14 result "$D14" "${L14[@]:0:3}" difftest-self=read/a,app/c | cut -c1-20)" "1 schedule-oe FAILED"
check "14o result: the self-check of the own lane" \
  "$(sched14 result "$D14" "${L14[@]:0:3}" difftest-self=read/a,app/c newsite-oe-self=site/d)" "0 schedule-oe ok 3 scenarios oracle: oe, 0 violations"
# Since the self-check of scenarios-oe moved to OE-2, the self summary of that step must contain each of its names.
D14b='read/a\t-\nread/b\t-\n'
L14b=(scenarios-oe=read/a,read/b app= newsite-oe= difftest=read/z difftest-self=read/z)
check "14o result: the self-check of scenarios-oe is complete" \
  "$(sched14 result "$D14b" "${L14b[@]}" scenarios-oe-self=read/a,read/b)" \
  "0 schedule-oe ok 2 scenarios oracle: oe, 0 violations"
check "14o result: one scenario is missing from the self summary of scenarios-oe" \
  "$(sched14 result "$D14b" "${L14b[@]}" scenarios-oe-self=read/a
  grep -c 'read/b without a self-check' "$tmp/14o/out")" \
  "1 schedule-oe FAILED 2 scenarios oracle: oe, 1 violations
1"
check "14o result: the self summary of scenarios-oe is missing" "$(sched14 result "$D14b" "${L14b[@]}" | cut -c1-20)" "1 schedule-oe FAILED"
# K-M6-70: the self-check on OE-1 does not run app/*, so the summary of the app lane must exist.
check "14o result: the self-check of the lane app is missing" \
  "$(sched14 result "$D14" "${L14[@]:0:3}" difftest-self=read/a,site/d
  grep -c 'app/c without a self-check' "$tmp/14o/out")" \
  "1 schedule-oe FAILED 3 scenarios oracle: oe, 1 violations
1"
check "14o result: the self-check of the lane app is present" \
  "$(sched14 result "$D14" "${L14[@]:0:3}" difftest-self=read/a,site/d app-self=app/c)" "0 schedule-oe ok 3 scenarios oracle: oe, 0 violations"
check "14o installed in the stage rust and at the end of a full run" \
  "$(take scripts/ci.sh stage_rust | grep -c '^  schedule_oe plan$') $(grep -c '^\[ "\$CI_FULL" = 0 \] || schedule_oe_history$' scripts/ci.sh)" "1 1"

# 14p Nightly: scenarios changed since the base commit, `site: fresh` and app/* are left out and recorded, no changes =
# empty.
nfn14="$(take scripts/ci.sh history_line lane_empty flake_names oe_lane_names stage_flake)"
d="$tmp/14p"
mkdir -p "$d/scenarios/read" "$d/scenarios/property" "$d/scenarios/write" "$d/target/ci" "$d/L"
flake14() { # flake14 REV: stage_flake with the last `flake ok` at REV; output of the OE, then `<status> <history> <empty?>`
  (
    cd "$d"
    eval "$nfn14"
    stamp=T rev=R logdir=L CI_HIST_PREFIX=nightly: st=0
    rm -f L/*
    printf 'K\t%s\tnightly:flake\tok\t1s\nK\tzzz-dirty\tnightly:flake\tok\t1s\n' "$1" >target/ci/history.tsv
    oe_list() { printf 'read/c\tfresh\napp/d\t-\n' >L/oe-list.tsv; }
    oe_session() {
      shift 3
      echo "OE $*"
    }
    (set -euo pipefail; stage_flake) || st=$?
    echo "$st $(grep '^T' target/ci/history.tsv | cut -f3,4 | tr '\t' ' ' | sed "s/$1/BASE/") $([ -e L/flake.empty ] && echo empty || echo filled)"
  )
}
(
  cd "$d"
  export GIT_CONFIG_GLOBAL=/dev/null GIT_AUTHOR_NAME=t GIT_AUTHOR_EMAIL=t GIT_COMMITTER_NAME=t GIT_COMMITTER_EMAIL=t
  git init -q . 2>/dev/null
  echo 1 | tee scenarios/read/a.yaml >scenarios/read/removed.yaml
  git add scenarios
  git commit -qm base
  git rev-parse --short HEAD >base
  mkdir scenarios/app
  for f in read/a read/b read/c app/d property/p write/dbdiff; do echo 2 >"scenarios/$f.yaml"; done
  git rm -q scenarios/read/removed.yaml
  git add scenarios
  git commit -qm change
  git rev-parse --short HEAD >new
)
check "14p flake: changed scenarios three times" "$(flake14 "$(cat "$d/base")")" "OE --only-exact read/a --only-exact read/b
0 nightly:flake:baseline BASE, 2 scenarios changed, 2 site: fresh or app/ left out filled"
check "14p flake: no changes = empty" "$(flake14 "$(cat "$d/new")" | tail -n 1)" \
  "0 nightly:flake:baseline BASE, 0 scenarios changed, 0 site: fresh or app/ left out empty"
check "14p flake: no base commit = failed" "$(KARAT_FLAKE_BASE=deadbeef flake14 "$(cat "$d/new")" 2>/dev/null | tail -n 1 | cut -c1)" 1
check "14p flake_oe repeats three times on both sides" "$(take scripts/ci.sh flake_oe | grep -c -- '--repeat 3 "\$@"')" 2

# 14q difftest.sh: Karat's `socketio_port` follows the oracle side. A different port shows on every HTML page (G2 flake
# gate: search_link_query, 20082 against 9000).
d="$tmp/14q"
mkdir -p "$d/sites" "$d/oe" "$d/oe-without"
eval "$(take scripts/difftest.sh match_socketio_port)"
printf '{"db_port": 3320, "socketio_port": 9000}\n' >"$d/sites/common_site_config.json"
printf '{"socketio_port": 20082}\n' >"$d/oe/common_site_config.json"
printf '{"db_port": 1}\n' >"$d/oe-without/common_site_config.json"
sio14() { python3 -I -c 'import json,sys; c=json.load(open(sys.argv[1])); print(c["db_port"], c.get("socketio_port"))' "$d/sites/common_site_config.json"; }
match_socketio_port "$d/sites" "$d/oe/common_site_config.json"
check "14q Karat uses the port of the OE" "$(sio14)" "3320 20082"
match_socketio_port "$d/sites" "$d/oe-without/common_site_config.json"
check "14q OE without socket.io: the key is removed" "$(sio14)" "3320 None"
match_socketio_port "$d/sites" ""
check "14q live oracle: back to 9000" "$(sio14)" "3320 9000"
check "14q OE config missing = failed" \
  "$(match_socketio_port "$d/sites" "$d/missing.json" 2>/dev/null && echo passed || echo failed)" failed
check "14q called before karat serve" "$(grep -oE '^(match_socketio_port|set_karat_theme|start_karat_appending) "' scripts/difftest.sh | tr -d '\n')" \
  'match_socketio_port "set_karat_theme "start_karat_appending "'

# 14q K-M6-129: the config of an old site has no `karat_theme`, and without that key the theme is on. The oracle
# comparison turns it off, the browser tests of Karat turn it on, also if the DB is restored the fast way (karat-env.sh
# is not called).
(
  eval "$(take scripts/harness.sh set_karat_theme)"
  eval "$(take scripts/harness.sh restore_karat_db)"
  _check_db_name() { :; }
  _refuse_user_db() { :; }
  _mariadb_root() { echo 1; }
  restore_db_fast() { :; }
  flush_karat_redis() { :; }
  reset_karat_files() { :; }
  theme14() { python3 -I -c 'import json,sys; c=json.load(open(sys.argv[1])); print(c["db_port"], c.get("karat_theme"))' "$d/sites/common_site_config.json"; }
  mkdir -p "$d/sites/karat.localhost" && touch "$d/sites/karat.localhost/site_config.json"
  unset KARAT_THEME
  restore_karat_db karat_x "$d/sites" && theme14
  KARAT_THEME=1 restore_karat_db karat_x "$d/sites" && theme14
  set_karat_theme "$d/sites" 0 && theme14
  set_karat_theme "$d/missing" 0 2>/dev/null || echo failed
) >"$d/theme"
check "14q karat_theme: default 0, KARAT_THEME=1, 0 again, config missing = failed" "$(tr '\n' '|' <"$d/theme")" \
  "3320 0|3320 1|3320 0|failed|"
check "14q e2e-karat.sh turns the theme on before it restores the DB" \
  "$(grep -oE '^(export KARAT_THEME="\$\{KARAT_THEME:-1\}"|  restore_karat_db)' scripts/e2e-karat.sh | tr '\n' '|')" \
  'export KARAT_THEME="${KARAT_THEME:-1}"|  restore_karat_db|'

# 14r difftest.sh: the pristine DB of a `site: fresh` run comes from pristine.sh, not from the snapshot with fixtures; a
# failure = the run stops.
d="$tmp/14r"
mkdir -p "$d/fixtures/newsite-v16.63.1"
printf '#!/bin/sh\necho "pristine.sh $*"\nexit "${FAKE_PRISTINE_RC:-0}"\n' >"$d/fixtures/newsite-v16.63.1/pristine.sh"
chmod +x "$d/fixtures/newsite-v16.63.1/pristine.sh"
# pris14 DB: the real caller line of difftest.sh, then `continue` if the run does not stop; prints `<output> <status>`
pris14() {
  (
    cd "$d"
    set +e # not `|| st=$?`: there the inner `set -e` has no effect
    out="$(
      set -euo pipefail
      eval "$(take "$OLDPWD/scripts/difftest.sh" prepare_pristine)"
      ensure_pristine_db() { echo "ensure_pristine_db $*"; return "${FAKE_ENSURE_RC:-0}"; }
      DIFFTEST_PRISTINE_DB="$1"
      eval "$(grep '^\[ "\$DIFFTEST_RESET" != 0 \] && ' "$OLDPWD/scripts/difftest.sh")
echo continue"
    )"
    st=$?
    echo "$(tr '\n' ' ' <<<"$out")$st"
  )
}
check "14r fresh calls pristine.sh" "$(DIFFTEST_SITE=fresh DIFFTEST_RESET=all pris14 karat_x_fresh_pristine)" \
  "pristine.sh karat_x_fresh_pristine continue 0"
check "14r fresh, pristine.sh fails: stops, does not fall back to ensure_pristine_db" \
  "$(FAKE_PRISTINE_RC=1 DIFFTEST_SITE=fresh DIFFTEST_RESET=all pris14 karat_pristine)" "pristine.sh karat_pristine 2"
check "14r without fresh: ensure_pristine_db" "$(DIFFTEST_RESET=all pris14 karat_pristine)" "ensure_pristine_db karat_pristine continue 0"
check "14r fixture: ensure_pristine_db" "$(DIFFTEST_SITE=fixture DIFFTEST_RESET=karat pris14 karat_pristine)" \
  "ensure_pristine_db karat_pristine continue 0"
check "14r ensure_pristine_db fails: stops as before" "$(FAKE_ENSURE_RC=1 DIFFTEST_RESET=all pris14 karat_pristine)" \
  "ensure_pristine_db karat_pristine 1"
check "14r DIFFTEST_RESET=0: not prepared" "$(DIFFTEST_SITE=fresh DIFFTEST_RESET=0 pris14 karat_pristine)" "continue 0"
# The refusal of the real name: the default karat_pristine must not be used by a fresh run (refused before the DB is
# touched).
check "14r pristine.sh refuses karat_pristine" \
  "$(fixtures/newsite-v16.63.1/pristine.sh karat_pristine 2>&1; echo "$?")" \
  "pristine.sh: refusing 'karat_pristine': name pattern karat_*fresh_pristine
2"

# 14x difftest.sh: the SMTP sink of the run (S11b). A sink that fails to open does not stop the run; its process is
# always stopped.
d="$tmp/14x"
mkdir -p "$d/bin"
printf '#!/bin/sh\nfor net; do :; done\n[ "$net" = bridge ] || { echo "10.8.8.1 "; exit 0; }\nexit_code="${FAKE_DOCKER_RC:-0}"\n[ "$exit_code" != 0 ] || echo "10.9.9.1 fd00::1 "\nexit "$exit_code"\n' >"$d/bin/docker"
cat >"$d/bin/sink" <<'FAKE'
#!/bin/sh
echo "$*" >>calls
[ -z "${FAKE_SINK_FAIL:-}" ] || { echo "Error: listen: Address already in use" >&2; exit 1; }
echo "smtp-sink: ready $3"
exec sleep 60
FAKE
chmod +x "$d/bin/docker" "$d/bin/sink"
sink14() { # sink14 MODE: the real caller line of difftest.sh, then env, process, and process after the real cleanup
  rm -f "$d/calls"
  (
    cd "$d"
    export PATH="$d/bin:$PATH"
    set -euo pipefail
    eval "$(take "$OLDPWD/scripts/difftest.sh" sink_host start_sink stop_sink cleanup)"
    stop_worker() { :; }
    stop_karat() { :; }
    _ORACLE_SHARED_FD='' SINK_PID='' counter_snap='' bin=sink mode="$1"
    eval "$(sed -n '/^sink_port=/,/^start_sink /p' "$OLDPWD/scripts/difftest.sh")" >/dev/null 2>errors
    pid="$SINK_PID"
    echo "${DIFFTEST_SMTP_HOST:--}:${DIFFTEST_SMTP_PORT:--} ${DIFFTEST_SMTP_LOG:--}"
    [ -z "$pid" ] || { kill -0 "$pid" && echo alive; }
    cleanup
    [ -z "$pid" ] || kill -0 "$pid" 2>/dev/null || echo dead
  ) | tr '\n' ' '
}
check "14x self-check: 20083 on the default docker gateway, not the oracle network" "$(sink14 self)" \
  "10.9.9.1:20083 target/difftest/smtp-sink-20083.jsonl alive dead "
check "14x sink command" "$(cat "$d/calls")" "smtp-sink --listen 10.9.9.1:20083 --out target/difftest/smtp-sink-20083.jsonl"
check "14x oracle vs Karat: 20084" "$(sink14 karat)" "10.9.9.1:20084 target/difftest/smtp-sink-20084.jsonl alive dead "
check "14x port from the caller" "$(DIFFTEST_SINK_PORT=20085 sink14 karat)" \
  "10.9.9.1:20085 target/difftest/smtp-sink-20085.jsonl alive dead "
check "14x no default docker network: loopback" "$(FAKE_DOCKER_RC=1 sink14 self | cut -d' ' -f1)" "127.0.0.1:20083"
check "14x DIFFTEST_SINK_PORT=0: no sink" "$(DIFFTEST_SINK_PORT=0 sink14 self)$([ -e "$d/calls" ] && echo called)" "-:- - "
check "14x the sink of the caller is used" \
  "$(DIFFTEST_SMTP_HOST=h DIFFTEST_SMTP_PORT=1 DIFFTEST_SMTP_LOG=l sink14 self)$([ -e "$d/calls" ] && echo called)" "h:1 l "
check "14x port in use: recorded, the run goes on without a sink" "$(FAKE_SINK_FAIL=1 sink14 self)$(cat "$d/errors")" \
  "-:- - difftest: SMTP sink not open on 10.9.9.1:20083; scenarios that need it fail: Error: listen: Address already in use"
check "14x the sink starts after the cleanup trap and before karat-difftest" \
  "$(grep -oE '^(trap cleanup EXIT|start_sink "|  "\$bin" "\$@" \|\| rc)' scripts/difftest.sh | tr '\n' '|')" 'trap cleanup EXIT|start_sink "|  "$bin" "$@" || rc|'

# 14s The lanes newsite-oe and desk-newsite (S17), and the Desk bundle in the build step.
sfn17="$(take scripts/ci.sh stage_newsite-oe newsite_oe bundle_scenarios newsite_spec fresh_site clear_oe_cache oe_snapshot bundle_env bundle_host \
  stage_desk-newsite stage_build build_desk_bundle)
$(sed -n '/^NEWSITE_PRISTINE=/p' scripts/ci.sh)"
# Fakes on top of oe14: external commands record themselves; difftest.sh is overridden so that the env of a fresh run is
# recorded too.
oe17='eval "$sfn17"
  mkdir -p fixtures/newsite-v16.63.1 scripts/probe oracle/scripts e2e/node_modules/.bin target/oe/ci2 scenarios/read/meta scenarios/www \
    scenarios-bundle/www
  printf "steps:\n  - name: %s\n    request: x\n" User >scenarios/read/meta/getdoctype_user.yaml
  printf "  - name: %s\n    request: x\n" "ToDo Item" ${FAKE_TODO-ToDo} >scenarios/read/meta/getdoctype_all_1.yaml
  touch scenarios/www/assets.yaml scenarios/www/other.yaml scenarios/read/lifecycle_unknown_method.yaml scenarios-bundle/www/gz.yaml
  echo "name=oe-ci2" >target/oe/ci2/state
  for f in fixtures/newsite-v16.63.1/pristine.sh scripts/karat-env.sh oracle/scripts/oracle_cache_clear.sh; do
    printf "#!/bin/sh\necho \"%s \${KARAT_DB:+\$KARAT_DB }\$*\" >>calls\n" "$(basename "$f")" >"$f"
  done
  printf "#!/bin/sh\necho \"difftest \$DIFFTEST_SITE/\$DIFFTEST_RESTORE/\$DIFFTEST_RESET/\$DIFFTEST_PRISTINE_DB \${DIFFTEST_DB:--} \${DIFFTEST_ORACLE_BASE:-LIVE} \$(basename \$DIFFTEST_SUMMARY_OUT) \$*\" >>calls\nexit \${FAKE_DT_RC:-0}\n" >scripts/difftest.sh
  printf "#!/bin/sh\necho \"playwright \$TARGET \$E2E_SITE \${E2E_OE_SOCKETIO_PORT:--} \$(basename \$E2E_JSON_REPORT) \${ADMIN_PASSWORD:--}\" >>calls\nexit \${FAKE_PW_RC:-0}\n" >e2e/node_modules/.bin/playwright
  printf "#!/bin/sh\necho \"host.sh \${M6_BUNDLE_RC:-build} \$*\" >>calls\nmkdir -p \$M6_LOG_DIR\necho 0123456789abcdef >\$M6_LOG_DIR/binary.sha256\necho \"\${FAKE_STEP_LINE-  DEV   1. ToDo [200/200] (DEV-77)}\"\nexit \${FAKE_HOST_RC:-0}\n" >scripts/probe/host.sh
  printf "#!/bin/sh\necho bundle.sh >>calls\nmkdir -p target/desk-bundle\necho x >target/desk-bundle/karat\nexit \${FAKE_BUNDLE_RC:-0}\n" >scripts/probe/bundle.sh
  chmod +x fixtures/newsite-v16.63.1/*.sh scripts/*.sh scripts/probe/*.sh oracle/scripts/*.sh e2e/node_modules/.bin/*
  make() { :; }
  docker() { echo "docker $2 $3 $4 $5 $6" >>calls; }
  import_dump() { echo "import_dump $*" >>calls; }
  kill_idle_trx() { echo "kill_idle_trx $*" >>calls; }
  restore_karat_db() { echo "restore_karat_db $*" >>calls; }'
order17() { sed 's/ karat_citest_m6ns 20095\/20096\/20097 tok=t2//; s# [^ ]*/newsite-oe-scenarios # SCENARIOS #' "$tmp/14l/calls" | tr '\n' '|'; }
fresh17='bin reset-db --pristine karat_citest_fresh_pristine'
clear17='docker oe-ci2-redis redis-cli -p 20096 EVAL|oracle_cache_clear.sh --target oe'
check "14s newsite-oe passes" "$(OE14_EXTRA="$oe17" oe14 stage_newsite-oe)" 0
check "14s newsite-oe: fresh site first, then the OE with the fixture against the bundled binary, OE down" \
  "$(order17)" \
  "oe ci2 down --drop|oe ci2 serve|oe ci2 worker|oe ci2 socketio|pristine.sh karat_citest_fresh_pristine|\
karat-env.sh karat_citest_m6nk |$fresh17|$fresh17|$clear17|\
difftest fresh/0/all/karat_citest_fresh_pristine - http://oe newsite-oe-self-summary.tsv --self-check|\
difftest fresh/0/all/karat_citest_fresh_pristine karat_citest_m6nk http://oe newsite-oe-summary.tsv --milestone M5|\
$fresh17|$clear17|playwright oracle fresh 20097 newsite-oe.json admin|\
kill_idle_trx karat_citest_m6ns|import_dump karat_citest_m6ns fixtures/snapshot.sql.gz|$clear17|restore_karat_db karat_citest_m6sk var/sites-citest-m6sk|\
host.sh build --port 20094 --sites var/sites-citest-m6sk --app karat_fixtures -- target/debug/karat-difftest SCENARIOS \
--karat-url http://127.0.0.1:20094 --karat-host karat.localhost --karat-sites var/sites-citest-m6sk|oe ci2 down --drop|"
sk17="$(cd "$tmp/14l" && grep -o '[^ ]*/newsite-oe-scenarios' calls)"
check "14s newsite-oe: the subset and scenarios-bundle/ against the bundled binary" \
  "$(cd "$tmp/14l/$sk17" && find . -type f | sort | tr '\n' ' ')" \
  "./read/lifecycle_unknown_method.yaml ./read/meta/getdoctype_all_1.yaml ./read/meta/getdoctype_user.yaml ./www/assets.yaml ./www/gz.yaml "
check "14s newsite-oe: DEV-77 only in the ToDo step of the copy" \
  "$(cd "$tmp/14l" && diff scenarios/read/meta/getdoctype_all_1.yaml "$sk17/read/meta/getdoctype_all_1.yaml" | tr '\n' '|'
    grep -rl DEV-77 scenarios | wc -l)" "3a4|>     deviation: DEV-77|0"
check "14s newsite-oe: the ToDo step is missing: fails without running the subset" \
  "$(FAKE_TODO=Other OE14_EXTRA="$oe17" oe14 stage_newsite-oe) $(grep -c '^host.sh' "$tmp/14l/calls" || true)" "1 0"
check "14s newsite-oe: the ToDo step is the same as the oracle: fails" \
  "$(FAKE_STEP_LINE='  PASS  1. ToDo [200/200]' OE14_EXTRA="$oe17" oe14 stage_newsite-oe)" 1
for v in DT PW HOST; do
  check "14s newsite-oe fails if FAKE_${v}_RC, the rest still runs" \
    "$(eval "FAKE_${v}_RC=1"; export "FAKE_${v}_RC"; OE14_EXTRA="$oe17" oe14 stage_newsite-oe) \
$(grep -c '^\(difftest\|playwright\|host.sh\) ' "$tmp/14l/calls") $(tail -n 1 "$tmp/14l/calls" | grep -c 'down --drop$')" "1 4 1"
done
check "14s newsite-oe: the OE DB differs from the fixture before the subset: fails without running it" \
  "$(FAKE_DIFF=8 OE14_EXTRA="$oe17" oe14 stage_newsite-oe) $(grep -c '^host.sh' "$tmp/14l/calls" || true)" "1 0"
check "14s a DB outside the M6 CI is refused" "$(eval "$sfn17"; for f in fresh_site oe_snapshot; do $f karat_uji 2>&1; echo $?; done)" \
  "fresh_site: refusing 'karat_uji'
2
oe_snapshot: refusing 'karat_uji'
2"
check "14s oe_snapshot: leaked connections are cut, then DROP with a limit of 60 s, then the import" \
  "$(eval "$sfn17"; kill_idle_trx() { echo kill; }; import_dump() { echo import; }; _mariadb_root() { echo "$2" | head -n 1; }; oe_snapshot karat_citest_m6x)" \
  "kill
SET SESSION lock_wait_timeout = 60; DROP DATABASE IF EXISTS \`karat_citest_m6x\`;
import"
check "14s the binary that is used is recorded" "$(OE14_EXTRA="$oe17" oe14 stage_newsite-oe; grep newsite-oe:binary "$tmp/14l/target/ci/history.tsv" | cut -f3,4)" \
  "0
newsite-oe:binary	0123456789ab"
check "14s newsite-oe: port 20094 still in use: fails before the OE starts" \
  "$(FAKE_PORT_USED=20094 OE14_EXTRA="$oe17" oe14 stage_newsite-oe) $([ -e "$tmp/14l/calls" ] && echo oe || echo -)" "1 -"
check "14s desk-newsite: new site, bundled binary, no OE" \
  "$(OE14_EXTRA="$oe17" oe14 stage_desk-newsite) $(cut -d' ' -f1-7 "$tmp/14l/calls")" \
  "0 host.sh build --port 20091 --new-site karat_citest_m6nd --"
check "14s desk-newsite runs the wizard spec with the report of its step" \
  "$(grep -oE 'E2E_SITE=fresh|/desk-newsite.json|desk-newsite$' "$tmp/14l/calls" | tr '\n' ' ')" "E2E_SITE=fresh /desk-newsite.json desk-newsite "
check "14s desk-newsite fails" "$(FAKE_HOST_RC=1 OE14_EXTRA="$oe17" oe14 stage_desk-newsite)" 1
check "14s the step build is in the run: it waits for the binary and does not build it" \
  "$(OE14_EXTRA="$oe17; CI_BUILD_LANE=1" oe14 stage_desk-newsite) $(cut -d' ' -f2 "$tmp/14l/calls")" "0 $tmp/14l/L/desk-bundle.rc"
build17() { # build17 PROFILE: `<status> <ciopt.rc> <desk-bundle.rc> <calls> <history>`
  echo "$(OE14_EXTRA="$oe17; DIFFTEST_SITE= DIFFTEST_SUMMARY_OUT=x; export DIFFTEST_SUMMARY_OUT; CI_PROFILE=$1" oe14 stage_build) \
$(cat "$tmp/14l/L/ciopt.rc" 2>/dev/null || echo -) $(cat "$tmp/14l/L/desk-bundle.rc") $(cut -d' ' -f1 "$tmp/14l/calls" | tr '\n' ' ')\
$(cut -f3,4 "$tmp/14l/target/ci/history.tsv" | tr '\t' ' ')"
}
binary17="binary $(echo x | sha256sum | cut -c1-12)"
check "14s build: ciopt, then the bundle" "$(build17 ciopt)" "0 0 0 difftest bundle.sh build:desk-bundle ok $binary17"
check "14s build: a failed bundle fails the step" \
  "$(FAKE_BUNDLE_RC=2 build17 ciopt)" "1 0 2 difftest bundle.sh build:desk-bundle FAILED"
check "14s build: ciopt fails, the bundle is still built" \
  "$(FAKE_DT_RC=3 build17 ciopt)" "3 3 0 difftest bundle.sh build:desk-bundle ok $binary17"
check "14s build: the profile dev builds only the bundle" \
  "$(build17 dev)" "0 - 0 bundle.sh build:desk-bundle ok $binary17"
# bundle.sh: the result of the build step is read as it is; a step that ends without a result = failed, no waiting
# forever.
d="$tmp/14s"
mkdir -p "$d"
wait17() { M6_BUNDLE_RC="$d/desk-bundle.rc" timeout 10 scripts/probe/bundle.sh 2>&1 | head -n 1; }
echo 1 >"$d/desk-bundle.rc"
check "14s bundle.sh: failed build" "$(wait17)" "bundle: the build of the bundled binary failed"
rm "$d/desk-bundle.rc"
: >"$d/build.done"
check "14s bundle.sh: the build step ends without a result" "$(wait17)" "bundle: the build step ended without a bundled binary"
check "14s ci.sh drops the binary choice from the env" "$(sed -n '1,/^stages=/p' scripts/ci.sh | grep -c '^unset KARAT_BUNDLE_BIN M6_BUNDLE_RC$')" 1

# 14t The real scripts/probe/host.sh with a fake `karat`, harness and MariaDB: what is required fails the run.
d="$tmp/14t"
mkdir -p "$d/scripts/probe" "$d/var/apps/karat_fixtures" "$d/sites/karat.localhost"
touch "$d/var/apps/karat_fixtures/hooks.py"
cp scripts/probe/host.sh scripts/probe/tripwire.sh "$d/scripts/probe/"
echo '{}' >"$d/sites/karat.localhost/site_config.json"
printf '#!/bin/sh\necho "$PWD/karat"\n' >"$d/scripts/probe/bundle.sh"
cat >"$d/karat" <<'FAKE'
#!/bin/bash
echo "$1 var=$([ -e var ] && echo yes || echo no) apps=$(cd "$KARAT_APPS" && find . -name hooks.py -type f | cut -c3- | tr '\n' ,) assets=$(ls "$KARAT_ASSETS" | wc -l)" >>"$FAKE_LOG"
[ "$1" != "${FAKE_DECOY%%:*}" ] || "${FAKE_DECOY#*:}" --version || true
[ "$1" != new-site ] || exit "${FAKE_NEWSITE_RC:-0}"
[ "$1" != serve ] || printf '%s\n' '{"app files","app":"frappe","source_name":"embedded"}' \
  '{"Desk assets","source_name":"'"${FAKE_ASSET:-embedded}"'"}'
[ "$1" != "${FAKE_STUB:-}" ] || echo 'x Karat M1: feature'
trap 'exit 0' TERM
while :; do sleep 0.05; done
FAKE
cat >"$d/scripts/harness.sh" <<'FAKE'
ORACLE_DB_PORT=1 ORACLE_DB_ROOT_PASSWORD=x KARAT_REDIS_URL=redis://127.0.0.1:1
port_in_use() { return 1; }
ensure_karat_redis() { :; }
wait_ping() { sleep 0.4; }
KARAT_PID=
stop_karat() { [ -z "$KARAT_PID" ] || { kill "$KARAT_PID"; wait "$KARAT_PID"; KARAT_PID=; }; }
flush_karat_redis() { echo "flush $1" >>"$FAKE_LOG"; }
_mariadb_root() { [ "$1" != -e ] || echo "sql $2" >>"$FAKE_LOG"; }
FAKE
chmod +x "$d/karat" "$d"/scripts/probe/*.sh
host17() { # host17 ARG...: `<status> <FAILED line>`; the calls are in $d/log
  local st=0
  rm -rf "$d/log" "$d/L"
  FAKE_LOG="$d/log" TMPDIR="$tmp" M6_LOG_DIR="$d/L" "$d/scripts/probe/host.sh" --port 1 "$@" >"$d/out" 2>&1 || st=$?
  echo "$st $(grep -m 1 '^FAILED' "$d/out" | cut -d: -f1-2 | sed 's# /.*##' || true)"
}
site17=(--sites "$d/sites" --app karat_fixtures)
check "14t passes" "$(host17 "${site17[@]}" -- true)" "0 "
# find without -L: the binary does not read app files behind a symlink that leaves KARAT_APPS, so they are not counted
# here.
check "14t the binary sees only --app, no var/ and no assets" "$(sort "$d/log" | tr '\n' '|')" \
  "serve var=no apps=karat_fixtures/hooks.py, assets=0|worker var=no apps=karat_fixtures/hooks.py, assets=0|"
check "14t the sha256 of the binary is recorded" "$(cat "$d/L/binary.sha256")" "$(sha256sum <"$d/karat" | cut -d' ' -f1)"
check "14t env of COMMAND" "$(host17 "${site17[@]}" -- bash -c 'echo "$KARAT_URL $KARAT_SITES" >here'; cat "$d/here")" \
  "0 "$'\n'"http://karat.localhost:1 $d/sites"
check "14t COMMAND fails" "$(host17 "${site17[@]}" -- false)" "1 "
for b in python3 node mariadb mysql mariadb-dump mysqldump; do
  check "14t decoy $b" "$(FAKE_DECOY="worker:$b" host17 "${site17[@]}" -- true)" "1 FAILED: external program called"
done
check "14t a stub is called" "$(FAKE_STUB=worker host17 "${site17[@]}" -- true)" "1 FAILED: stub called"
check "14t assets not from the binary" "$(FAKE_ASSET=directory host17 "${site17[@]}" -- true | cut -c1-27)" "1 FAILED: start log without"
check "14t --app frappe is refused" "$(host17 --sites "$d/sites" --app frappe -- true) $(tail -n 1 "$d/out")" "2  probe/host: --app rejected: 'frappe'"
check "14t a DB outside M6 is refused" "$(host17 --new-site karat_uji -- true) $(tail -n 1 "$d/out")" "2  probe/host: DB name rejected: karat_uji"
check "14t --new-site: DB and Redis keys are dropped before and after" \
  "$(host17 --new-site karat_citest_m6nd -- true) $(cut -d' ' -f1-5 "$d/log" | sort | uniq -c | sed 's/^ *//' | tr '\n' '|')" \
  "0  2 flush karat_citest_m6nd|1 new-site var=no apps= assets=0|1 serve var=no apps= assets=0|2 sql DROP DATABASE IF EXISTS|1 worker var=no apps= assets=0|"
check "14t new-site fails: the DB is still dropped" \
  "$(FAKE_NEWSITE_RC=1 host17 --new-site karat_citest_m6nd -- true) $(tail -n 1 "$d/log")" "1  flush karat_citest_m6nd"
check "14t the work directory is removed" "$(ls -d "$tmp"/karat-probe.* 2>/dev/null | wc -l)" 0

# 14u K-M6-63 a, K-M6-70: the real steps `app` and `desk-demo-app` with fake scripts. `app` uses the slot OE-2.
# The binaries were built by prepare_pair ($logdir/demo-bins), except in the BUILD14 case.
sfn14u="$(take scripts/ci.sh demo_bins stage_app stage_desk-demo-app)"
app14() { # app14 [desk-demo-app] SCRIPT:RC...: `<status> <history>`; the output of the scripts is in $tmp/14u/out
  local step=app
  [ "$1" != desk-demo-app ] || { step="$1"; shift; }
  local d="$tmp/14u" s
  rm -rf "$d"
  mkdir -p "$d/scripts" "$d/target/ci" "$d/L"
  for s in "$@"; do
    printf '#!/bin/sh\necho "ran $0 $* $M6_LOG_DIR tok=$SANDBOX_SLOT_TOKEN ${DEMO_REPORT##*/14u/}"\nmkdir -p "$M6_LOG_DIR"\necho 88 >"$M6_LOG_DIR/rss"\nexit %s\n' "${s#*:}" >"$d/scripts/${s%%:*}"
    chmod +x "$d/scripts/${s%%:*}"
  done
  (
    cd "$d"
    source "$tmp/14/fn.sh"
    eval "$sfn14u"
    stamp=T rev=R logdir=L st=0 CI_OE1_TOKEN=one CI_OE2_TOKEN=two
    : >target/ci/history.tsv
    cargo() { echo "cargo $*"; return "$BUILD14"; }
    [ -n "${BUILD14:-}" ] || : >L/demo-bins
    "stage_$step" >out 2>&1 || st=$?
    echo "$st $(cut -f3,4 target/ci/history.tsv | tr '\t\n' ' |')"
  )
}
check "14u no demo-parity.sh: recorded" "$(app14 appcycle.sh:0)" "0 app:missing S19 demo-parity.sh|"
check "14u appcycle.sh uses the slot OE-2" "$(grep '^ran' "$tmp/14u/out")" "ran scripts/appcycle.sh --ci L/appcycle tok=two L/app"
check "14u appcycle.sh fails: the step fails, demo-parity.sh still runs" \
  "$(app14 appcycle.sh:1 demo-parity.sh:0) $(grep -c '^ran' "$tmp/14u/out")" "1  2"
check "14u demo-parity.sh fails: the step fails" "$(app14 appcycle.sh:0 demo-parity.sh:1)" "1 "
check "14u the report of demo-parity.sh has the name that acceptance and schedule_oe read" \
  "$(grep 'demo-parity' "$tmp/14u/out" | grep '^ran')" "ran scripts/demo-parity.sh --ci L/demo-parity tok=two L/app"
check "14u desk-demo-app: only the Karat spec, RSS recorded" \
  "$(app14 desk-demo-app demo-parity.sh:0) $(grep '^ran' "$tmp/14u/out")" \
  "0 desk-demo-app:rss 88 MiB| ran scripts/demo-parity.sh --desk --ci L/desk-demo-app tok= L/desk-demo-app"
check "14u desk-demo-app fails" "$(app14 desk-demo-app demo-parity.sh:1)" "1 desk-demo-app:rss 88 MiB|"
# K-M6-92 a: a step without a preceding prepare_pair (CI_SERIAL=1, a partial run) builds its binaries itself; a build
# that fails fails the step without running the old binary. prepare_pair records the binaries it builds.
bina14='cargo build -q -p karat-cli -p karat-difftest -p karat_demo'
for l14 in app desk-demo-app; do
  s14=(demo-parity.sh:0)
  [ "$l14" = app ] || s14=(desk-demo-app "${s14[@]}")
  app14 "${s14[@]}" >/dev/null
  check "14u $l14 after prepare_pair: no cargo" "$(grep -c '^cargo' "$tmp/14u/out" || true)" 0
  BUILD14=0 app14 "${s14[@]}" >/dev/null
  check "14u $l14 alone: built before its script" "$(grep -o "^$bina14\$\|^ran" "$tmp/14u/out" | tr '\n' '|')" "$bina14|ran|"
  check "14u $l14 the build fails: the step fails, the script does not run" \
    "$(BUILD14=101 app14 "${s14[@]}") $(grep -c '^ran' "$tmp/14u/out" || true)" "101  0"
done
prepared14u() { # prepared14u STEP RC_CARGO: `<status> <content of logdir>` of prepare_pair STEP, fake cargo and karat-env.sh
  local d="$tmp/14u-prepare" rc14="$2" st
  rm -rf "$d"
  mkdir -p "$d/scripts" "$d/L"
  printf '#!/bin/sh\n' >"$d/scripts/karat-env.sh"
  chmod +x "$d/scripts/karat-env.sh"
  # Not in a `||` condition, so that `set -e` applies as in start_group.
  set +e
  (
    set -e
    cd "$d"
    eval "$fn"
    logdir=L
    ensure_karat_redis() { :; }
    cargo() { return "$rc14"; }
    prepare_pair "$1"
  )
  st=$?
  set -e
  echo "$st $(ls "$d/L")"
}
for l14 in e2e-karat backup-rt; do
  check "14u prepare_pair $l14 records the demo app binaries" \
    "$(prepared14u "$l14" 0) $(prepared14u "$l14" 101)" "0 demo-bins 101 "
done
check "14u prepare_pair of another step does not record them" "$(prepared14u newsite 0)" "0 "
# Evidence of acceptance 2 from the output of both steps, judged by the real map and ci-stats.py. The fake scripts write
# the output format of the real scripts to the file name they get from ci.sh.
evidence14() { # evidence14 SCENARIO_VERDICT DEMO_PARITY_RESULT STEP...: the line acceptance-m6:2
  local root="$PWD" d="$tmp/14u-evidence" l
  rm -rf "$d"
  mkdir -p "$d/scripts" "$d/target/ci" "$d/L"
  printf '#!/bin/sh\nprintf "acceptance-m6:2\\tappcycle\\tok\\t9 steps\\n"\n' >"$d/scripts/appcycle.sh"
  cat >"$d/scripts/demo-parity.sh" <<'SH'
#!/bin/sh
mkdir -p "$M6_LOG_DIR"
echo 88 >"$M6_LOG_DIR/rss"
echo '{"suites":[{"title":"desk-demo-app.spec.ts","file":"desk-demo-app.spec.ts","specs":[{"title":"app demo","ok":true,"tests":[{"projectName":"desk","status":"expected","results":[{"status":"passed"}]}],"file":"desk-demo-app.spec.ts"}]}]}' >"$DEMO_REPORT.json"
[ "$1" != --desk ] || exit 0
echo "difftest oracle vs Karat: 127.0.0.1:20095 (oracle.localhost) vs 127.0.0.1:20094 (karat.localhost), 1 scenario, run 1"
echo "== app/x (scenarios/app/x.yaml) as Administrator, M6"
echo "  => $VERDICT (0.1 s)"
printf 'acceptance-m6:2\tdemo-parity\t%s\t1 scenario\n' "$RESULT"
SH
  chmod +x "$d/scripts"/*.sh
  export VERDICT="$1" RESULT="$2"
  shift 2
  (
    cd "$d"
    source "$tmp/14/fn.sh"
    eval "$sfn14u"
    stamp=T rev=R logdir=L CI_OE1_TOKEN=one CI_OE2_TOKEN=two
    : >target/ci/history.tsv
    : >L/demo-bins
    for l in "$@"; do "stage_$l" >"L/$l.log" 2>&1 || true; done
    python3 -I "$root/scripts/report/ci-stats.py" acceptance-m6 --map "$root/scripts/ci-acceptance-map-m6.tsv" --logdir L \
      --steps "$*" | grep '^acceptance-m6:2' | tr '\t' ' '
  )
}
check "14u acceptance 2 ok with all five pieces of evidence" \
  "$(evidence14 PASSED ok app desk-demo-app)" "acceptance-m6:2 ok \
desk-demo-app.spec.ts in desk-demo-app: 1 tests, 0 skipped; desk-demo-app.spec.ts in app: 1 tests, 0 skipped; \
app: 1 scenarios oracle vs Karat; appcycle: 9 steps; demo-parity: 1 scenario"
check "14u acceptance 2 FAILED if the parity fails" "$(evidence14 FAILED FAILED app desk-demo-app)" \
  "acceptance-m6:2 FAILED app: app/x; demo-parity: 1 scenario"
check "14u acceptance 2 missing without desk-demo-app" "$(evidence14 PASSED ok app)" \
  "acceptance-m6:2 missing step desk-demo-app is not in this run"
# The first step of a chain that has `app` and `desk-demo-app` builds karat-demo before the foreground stage starts.
for l14 in app desk-demo-app; do
  first14="$(eval "$fn"; pair_of difftest | awk -v l="$l14" '{ for (i = 1; i <= NF; i++) if ($i == l) print $1 }')"
  check "14u $first14 builds karat_demo for the step $l14" \
    "$(sed -n '/^prepare_pair() {/,/^}/p' scripts/ci.sh | sed -n "/^    ${first14:-missing})\$/,/;;/p" | grep -c 'cargo build .* -p karat_demo$')" 1
done

# 14v Playwright empties its result directory when it starts, and the default (e2e/test-results) belongs to the
# e2e-karat lane. A script that runs concurrently with it gives its own --output. Exceptions: e2e-karat.sh itself,
# script tests, and scripts outside a full run.
without_output() { # without_output SCRIPT...: calls of `playwright test` up to the closing bracket, without --output
  local f
  for f in "$@"; do
    case "$f" in */e2e-karat.sh | */e2e-oracle-local.sh | */bench.sh | *-test.sh) continue ;; esac
    grep -v '^ *#' "$f" | tr '\n' ' ' | grep -o 'playwright test[^)]*)' | grep -v -- ' --output "\$' | sed "s|^|$f: |" || true
  done
}
check "14v playwright test in another lane uses its own --output" "$(without_output scripts/*.sh)" ""
printf '(npx playwright test \\\n  --project=desk a.spec.ts) || x\n' >"$tmp/14v.sh"
check "14v a call without --output is seen" "$(without_output "$tmp/14v.sh" | grep -c 'a.spec.ts')" 1

# 14w The self-check starts before `rust` in a full run (early_start) and its lane is handed to the difftest pair
# (lane_adopt).
#     A fake cargo writes the binary `old`, the stage rust overwrites it in place with `new`; the self-check step
#     prints the content of the binary it was given after it is done.
early14='cargo() {
  mkdir -p target/debug
  [ -e target/debug/karat-difftest ] || echo old >target/debug/karat-difftest
  date +%s.%N >>"$logdir/cargo.log"
}
ensure_pristine_db() { echo "$1" >>"$logdir/pristine.log"; }
oe_list() { date +%s.%N >>"$logdir/oe_list.log"; }
stage_rust() {
  stage_fake rust
  mkdir -p target/debug
  echo new >target/debug/karat-difftest
  cat "$logdir"/groups/* >"$logdir/rust.groups"
}
stage_self-check() {
  local rc=0
  stage_fake self-check || rc=$?
  echo "binary=$(cat ${DIFFTEST_BIN:-/dev/null} ${KARAT_DIFFTEST_BIN:-/dev/null} | tr "\n" ,) nobuild=${KARAT_NO_BUILD:-}"
  return "$rc"
}'
core14="oracle rust e2e-oracle audit difftest self-check rust-db"
# 14w1 The real stage list of `full`, passed.
FAKE_FULL=1 FAKE_SLEEP_self_check=8 FAKE_SLEEP_rust=2 FAKE_SLEEP_e2e_karat=2 FAKE_EXTRA="$early14" drv14 "$tmp/14w1" $full &
# 14w2 The preparation fails. 14w3 The step fails before difftest starts. 14w4 Refused by the midnight guard.
FAKE_FULL=1 FAKE_EXTRA="$early14"$'\nensure_pristine_db() { echo "$1" >>"$logdir/pristine.log"; return 1; }' \
  drv14 "$tmp/14w2" $core14 &
FAKE_FULL=1 FAKE_RC_self_check=1 FAKE_EXTRA="$early14" drv14 "$tmp/14w3" $core14 &
FAKE_FULL=1 FAKE_EXTRA="$early14"$'\nstage_self-check() { : >"$logdir/must-be-rerun"; return 75; }' drv14 "$tmp/14w4" $core14 &
# 14w5 The time limit of the step runs out during `rust`. 14w6 The run limit runs out during `rust`.
FAKE_FULL=1 FAKE_BG_LIMIT_self_check=1 FAKE_SLEEP_self_check=60 FAKE_SLEEP_rust=3 CI_KILL_GRACE=1 \
  FAKE_EXTRA="$early14" drv14 "$tmp/14w5" $core14 &
FAKE_FULL=1 FAKE_BG_LIMIT_run=6 FAKE_SLEEP_self_check=60 FAKE_SLEEP_rust=60 CI_KILL_GRACE=1 FAKE_EXTRA="$early14" \
  drv14 "$tmp/14w6" $core14 &
# 14w7 ci.sh is stopped by a signal between the two pairs.
FAKE_FULL=1 FAKE_SLEEP_self_check=60 CI_KILL_GRACE=1 FAKE_EXTRA="main=\$\$; $early14"$'\nstage_audit() { kill -TERM "$main"; sleep 60; }' \
  drv14 "$tmp/14w7" $core14 &
# 14w8 CI_SERIAL=1. 14w9 KARAT_CI_SELF_ON_LIVE=1 (its stage is not in the list). 14w10 Partial stages, not full.
CI_SERIAL=1 FAKE_FULL=1 FAKE_EXTRA="$early14" drv14 "$tmp/14w8" $core14 &
FAKE_FULL=1 FAKE_EXTRA="$early14" drv14 "$tmp/14w9" ${core14/self-check /} &
FAKE_SLEEP_self_check=2 FAKE_EXTRA="$early14" drv14 "$tmp/14w10" $core14 &
wait
lt14() { # 1 if the time in file A is earlier than the one in file B
  awk -v a="$(head -n 1 "$1/target/ci/L/$2")" -v b="$(head -n 1 "$1/target/ci/L/$3")" 'BEGIN { print (a < b) ? 1 : 0 }'
}
background14() { awk -F'\t' '$3 == "background:self-check" { print $4 }' "$1/target/ci/history.tsv"; }
prepared14() { find "$1/target/ci/L" -name pristine.log -exec cat {} + | wc -l; }
d="$tmp/14w1"
check "14w1 rc" "$(rc14 "$d")" 0
check "14w1 history" "$(h14 "$d")" "$(for s in $full; do printf '%s:ok|' "$s"; done)total:ok|"
check "14w1 after oracle, before rust" "$(ov14 "$d" oracle self-check)$(lt14 "$d" self-check.start rust.start)" 11
check "14w1 one preparation, before rust" "$(prepared14 "$d") $(lt14 "$d" cargo.log rust.start)" "1 1"
check "14w1 the list of oracle: oe scenarios is read in the preparation, before rust" \
  "$(lt14 "$d" oe_list.log rust.start)" 1
check "14w1 still runs during audit and difftest" \
  "$(lt14 "$d" audit.end self-check.end)$(lt14 "$d" difftest.end self-check.end)" 11
check "14w1 e2e-karat stays with difftest" "$(lt14 "$d" difftest.start e2e-karat.end)$(ov14 "$d" audit e2e-karat)" 11
check "14w1 screen: one start" "$(grep -c '^ci: self-check parallel with rust ' "$d/out.txt") $(grep -c \
  '^ci: self-check parallel' "$d/out.txt")" "1 1"
check "14w1 stage name for mem_sampler and the run guard" "$(grep -cx self-check "$d/target/ci/L/rust.groups")" 1
check "14w1 the binary does not change with it" \
  "$(grep '^binary=' "$d/target/ci/L/self-check.log")" "binary=old,old, nobuild=1"
# Stage row = seconds since the difftest pair started, `background:` = its own duration.
check "14w1 stage row and background row" "$(awk -F'\t' '$3 == "self-check" { a = $5 + 0 } $3 == "background:self-check" { b = $5 + 0; n++ }
  END { print n, (a >= 1 && a < b && b >= 8) ? "yes" : a " " b }' "$d/target/ci/history.tsv")" "1 yes"
d="$tmp/14w2"
check "14w2 the preparation fails: only its step fails" "$(rc14 "$d") $(h14 "$d")" \
  "1 oracle:ok|rust:ok|e2e-oracle:ok|audit:ok|difftest:ok|self-check:FAILED|rust-db:ok|total:FAILED|"
check "14w2 not run, the preparation is not repeated" \
  "$([ -e "$d/target/ci/L/self-check.start" ] && echo ran || echo no) $(prepared14 "$d")" "no 1"
d="$tmp/14w3"
check "14w3 fails before difftest" "$(rc14 "$d") $(h14 "$d")" \
  "1 oracle:ok|rust:ok|e2e-oracle:ok|audit:ok|difftest:ok|self-check:FAILED|rust-db:ok|total:FAILED|"
check "14w3 background row, not repeated" "$(background14 "$d") $(prepared14 "$d")" "FAILED 1"
d="$tmp/14w4"
check "14w4 midnight guard: must be rerun" "$(rc14 "$d") $(h14 "$d")" \
  "75 oracle:ok|rust:ok|e2e-oracle:ok|audit:ok|difftest:ok|self-check:must be rerun|rust-db:ok|total:must be rerun|"
d="$tmp/14w5"
check "14w5 time limit of the step" "$(rc14 "$d") $(h14 "$d")" \
  "1 oracle:ok|rust:ok|e2e-oracle:ok|audit:ok|difftest:ok|self-check:FAILED time-limit|rust-db:ok|total:FAILED|"
check "14w5 background row" "$(background14 "$d")" "FAILED time-limit 1s (fake self-check)"
d="$tmp/14w6"
check "14w6 run limit" "$(rc14 "$d") $(h14 "$d" | sed 's/front:rust:[^|]*|//')" "1 oracle:ok|rust:FAILED time-limit|\
e2e-oracle:ok|audit:FAILED time-limit|difftest:FAILED time-limit|self-check:FAILED time-limit|rust-db:FAILED time-limit|\
oracle-final:ok|run:time-limit:FAILED 6s (fake run)|total:FAILED|"
check "14w6 difftest is not started" "$([ -e "$d/target/ci/L/difftest.start" ] && echo ran || echo no)" no
d="$tmp/14w7"
check "14w7 signal: the self-check is stopped too" "$(rc14 "$d") $(ls "$d/target/ci/L" | grep -c '^self-check\.\(start\|end\)$') $(
  pgrep -fc "^ci-14-$$-14w7-" || true)" "143 1 0"
d="$tmp/14w8"
check "14w8 CI_SERIAL=1: after difftest" "$(rc14 "$d") $(ov14 "$d" difftest self-check) $(prepared14 "$d") $(grep '^binary=' \
  "$d/target/ci/L/self-check.log")" "0 1 0 binary= nobuild="
d="$tmp/14w9"
check "14w9 self-check on the live oracle: not prepared" \
  "$(rc14 "$d") $(prepared14 "$d") $(ls "$d/target/ci/L" | grep -c \
  '^self-check' || true)" "0 0 0"
d="$tmp/14w10"
check "14w10 partial stages: together with difftest" "$(rc14 "$d") $(ov14 "$d" audit self-check)$(lt14 "$d" difftest.start self-check.end)" "0 11"
check "14w no fake process is left" "$(pgrep -fc "^ci-14-$$-" || true)" 0
pkill -KILL -f "^ci-14-$$-" 2>/dev/null || true

# --- 11. M5 S22: the real stage backup-rt (acceptance 5), other background stages concurrently with a fake load ------
bfn="$(take scripts/ci.sh stage_backup-rt acceptance_history require_port)
port_in_use() { [ \"\${FAKE_PORT_USED:-}\" = \"\$1\" ]; }
port_holder() { echo fake; }"
check "11 prepare_pair backup-rt builds karat-cli and karat-difftest" \
  "$(sed -n '/^prepare_pair() {/,/^}/p' scripts/ci.sh | grep -A2 '^    backup-rt)$' | grep -c 'cargo build -q -p karat-cli -p karat-difftest')" 1
# a5_dir DIR: the real acceptance map and ci-stats.py, a fake scripts/acceptance5.sh (FAKE_SLEEP seconds, FAKE_RC_a5)
# or, with CI_PARALLEL_A5_REAL=1, a wrapper of the real script. Both write <logdir>/backup-rt.start/.end for the
# overlap.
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
echo "slot=${SANDBOX_SLOT_TOKEN:-own}"
mkdir -p "$A5_LOG_DIR"
date +%s.%N >"$A5_LOG_DIR/../backup-rt.start"
sleep "${FAKE_SLEEP:-1}"
date +%s.%N >"$A5_LOG_DIR/../backup-rt.end"
if [ "${FAKE_RC_a5:-0}" = 0 ]; then printf 'acceptance:5\tok\t1 s, fake\n'; else printf 'acceptance:5\tFAILED\tfake\n'; fi
exit "${FAKE_RC_a5:-0}"
EOF2
  fi
  chmod +x "$1/scripts/acceptance5.sh"
}
hist11() { cut -f3,4 "$1/target/ci/history.tsv" | grep -v '^prepare:\|^background:\|^acceptance:' | tr '\t\n' ': ' | sed 's/ $//'; }
a5line() { cut -f3,4 "$1/target/ci/history.tsv" | grep '^acceptance:5' | cut -f2 | cut -d' ' -f1; }
if [ "${CI_PARALLEL_A5_REAL:-0}" = 1 ]; then
  d="$tmp/11r"
  a5_dir "$d"
  read -r f dur < <(FAKE_LOAD=1 FAKE_SLEEP="${CI_PARALLEL_A5_LOAD_SECS:-150}" RUN_CI_EXTRA="$bfn" \
    run_ci "$d" difftest e2e-karat backup-rt rust-db)
  check "11r failed (the real acceptance5.sh)" "$f" 0
  check "11r difftest || backup-rt" "$(overlap "$d" difftest backup-rt)" 1
  check "11r e2e-karat || backup-rt" "$(overlap "$d" e2e-karat backup-rt)" 1
  check "11r rust-db || backup-rt" "$(overlap "$d" rust-db backup-rt)" 1
  check "11r history" "$(hist11 "$d")" "difftest:ok e2e-karat:ok backup-rt:ok rust-db:ok"
  check "11r acceptance:5" "$(a5line "$d")" ok
  echo "11r wall time ${dur} s; summary of acceptance5.sh:"
  grep -E '^(=== |FAILED|acceptance:5)' "$d/target/ci/backup-rt.log" || true
  echo "ci-parallel-test: $pass passed, $fail failed"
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
check "11a wall time < 6 s" "$([ "$dur" -lt 6 ] && echo yes || echo "no ($dur)")" yes
check "11a history" "$(hist11 "$d")" "difftest:ok e2e-karat:ok backup-rt:ok rust-db:ok"
check "11a acceptance5.sh --ci, KARAT_NO_BUILD=1, logs in \$logdir/a5, stdin /dev/null" \
  "$(grep '^a5 ' "$d/target/ci/backup-rt.log")" \
  "a5 args=--ci KARAT_NO_BUILD=1 A5_LOG_DIR=$d/target/ci/a5 stdin=/dev/null"
check "11a no slot held by the run: it takes its own slot" "$(grep '^slot=' "$d/target/ci/backup-rt.log")" slot=own
check "11a row acceptance:5" "$(cut -f3,4 "$d/target/ci/history.tsv" | grep '^acceptance:')" "acceptance:5	ok 1 s, fake"
check "11a log of backup-rt is separate" "$(grep -c '^start ' "$d/target/ci/backup-rt.log" || true)" 0
d="$tmp/11b"
a5_dir "$d"
read -r f _ < <(FAKE_RC_a5=1 FAKE_SLEEP=1 RUN_CI_EXTRA="$bfn" run_ci "$d" difftest e2e-karat backup-rt rust-db)
check "11b acceptance5.sh fails: CI fails" "$f" 1
check "11b does not spread" "$(hist11 "$d")" "difftest:ok e2e-karat:ok backup-rt:FAILED rust-db:ok"
check "11b row acceptance:5 FAILED" "$(a5line "$d")" FAILED
# A full run already holds both OE slots: backup-rt uses the OE-2 token and does not wait for a new slot.
d="$tmp/11e"
a5_dir "$d"
read -r f _ < <(CI_OE1_TOKEN=oe-one CI_OE2_TOKEN=oe-two FAKE_SLEEP=0.2 RUN_CI_EXTRA="$bfn" run_ci "$d" difftest backup-rt)
check "11e backup-rt uses the slot OE-2 that the run holds" "$f $(grep '^slot=' "$d/target/ci/backup-rt.log")" "0 slot=oe-two"
d="$tmp/11d"
a5_dir "$d"
read -r f _ < <(FAKE_PORT_USED=20094 FAKE_SLEEP=0.2 RUN_CI_EXTRA="$bfn" run_ci "$d" difftest e2e-karat backup-rt rust-db)
check "11d port 20094 still in use: backup-rt fails without acceptance5.sh (K-M6-12)" \
  "$f $(hist11 "$d") $(grep -v '^ci:' "$d/target/ci/backup-rt.log")" \
  "1 difftest:ok e2e-karat:ok backup-rt:FAILED rust-db:ok FAILED: port 20094 for backup-rt is in use by fake"
d="$tmp/11c"
a5_dir "$d"
read -r f _ < <(FAKE_RC_difftest=1 FAKE_SLEEP=1 RUN_CI_EXTRA="$bfn" run_ci "$d" difftest e2e-karat backup-rt rust-db)
check "11c a failing difftest does not spread to backup-rt" "$(hist11 "$d")" "difftest:FAILED e2e-karat:ok backup-rt:ok rust-db:ok"

echo "ci-parallel-test: $pass passed, $fail failed"
[ "$fail" = 0 ]
