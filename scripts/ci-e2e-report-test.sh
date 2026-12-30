#!/usr/bin/env bash
# Test of the e2e-karat summary that scripts/ci.sh reads (review G1 B-7). Without Karat, oracle or Playwright:
#  1. `stage_e2e-karat` (taken as it is from scripts/ci.sh) runs in a temporary directory with a
#     fake scripts/e2e-karat.sh. An old report in the log directory must not be read if the script exits early, and
#     E2E_KARAT_LOG_DIR is respected. Since S18 (H8, default gate M4) the report mode branch `e2e-karat:m4` is gone:
#     at a gate >= M4 a summary that is not gated, an H9 that is not strict, or a passed run without a summary
#     fails the stage.
#  2. The real scripts/e2e-karat.sh is called with port A = port B (the earliest exit point): the old report in
#     E2E_KARAT_LOG_DIR must already be deleted.
#  3. e2e/scripts/run-tagged.sh with a fake `npx`: without the `@M4` branch (finding of G3, S18) and without the `@M5`
#     branch (S26b, M5-D3; before, TARGET=karat with KARAT_MILESTONE < M5 ran `--grep-invert @M5` gated
#     and then `--grep @M5` in report mode). Every combination of TARGET/KARAT_MILESTONE = one gated run;
#     stage_e2e-karat no longer records `e2e-karat:m5` even if a summary of the old version has `m5_mode report`.
#  4. H9 of e2e-karat.sh (review G3 E-4): h9_two_process_selected and h9_scan are taken as they are, with a fake `npx`
#     and fake logs. Without arguments and with arguments that select desk-realtime-two.spec.ts (or when `--list` fails)
#     the log B item stays required; `--grep www-login` skips it, but a 'Karat M1:' line is still an issue.
#  5. H9 verdict of e2e-karat.sh (review G4 C-5): issues + gate >= M4 -> rc 1 and 'H9 FAILED'; issues + M3 -> rc 0 and a
#     report line; no issues -> rc 0. Taken from the function `h9_verdict MNUM MILESTONE ISSUE...` if it exists
#     (proposal C-5), otherwise from the block `if [ ${#h9[@]} -gt 0 ]; then ... fi` in the script body, as it is.
#     Weakening the threshold (e.g. `-ge 4` to `-ge 99`) makes this case fail.
# Usage: scripts/ci-e2e-report-test.sh (exit 0 = passed).
set -euo pipefail
cd "$(dirname "$0")/.."
root="$PWD"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/ci-e2e-report-test.XXXXXX")"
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

# --- 1. stage_e2e-karat from ci.sh -------------------------------------------------------------------------------
fn="$(sed -n '/^summary_get() {/p; /^milestone_num() {/p; /^stage_e2e-karat() {/,/^}/p;
  /^acceptance_history() {/,/^}/p' scripts/ci.sh)"
for f in summary_get milestone_num stage_e2e-karat acceptance_history; do
  grep -q "^$f() {" <<<"$fn" || { echo "$f not found in scripts/ci.sh" >&2; exit 1; }
done
sandbox="$tmp/repo"
mkdir -p "$sandbox/scripts" "$sandbox/target/e2e-karat" "$sandbox/target/ci"
cat >"$sandbox/scripts/e2e-karat.sh" <<'EOF'
#!/usr/bin/env bash
# Fake: FAKE_RC = the exit code; FAKE_WRITE=1 writes a new summary to the log directory (FAKE_MODE, FAKE_H9_MODE).
dir="${E2E_KARAT_LOG_DIR:-target/e2e-karat}"
if [ "${FAKE_WRITE:-0}" = 1 ]; then
  mkdir -p "$dir"
  printf 'target\tkarat\nmode\t%s\ngating_rc\t0\nh9_mode\t%s\nh9_issues\t0\n' "${FAKE_MODE:-gated}" \
    "${FAKE_H9_MODE:-strict}" >"$dir/m4-report.txt"
fi
exit "${FAKE_RC:-0}"
EOF
chmod +x "$sandbox/scripts/e2e-karat.sh"
stale='mode\treport\nm4_passed\t1\nm4_failed\t5\nh9_mode\treport\nh9_issues\t7\n'
# run_stage: stage_e2e-karat at the gate FAKE_MILESTONE (default M4: cases 1a-1e test the M4 gate branch without the
# JSON report condition G4A-5; a gate >= M5, such as the default of ci.sh, is tested by cases 1f-1g); prints its exit
# code.
run_stage() {
  (
    cd "$sandbox"
    eval "$fn"
    MILESTONE="${FAKE_MILESTONE:-M4}"
    ensure_karat_redis() { :; }
    history_line() { printf '%s\t%s\n' "$1" "$2" >>target/ci/history.tsv; }
    logdir="$sandbox/target/ci"
    rc=0
    stage_e2e-karat 2>/dev/null || rc=$?
    echo "$rc"
  )
}
check "1 default MILESTONE of ci.sh" \
  "$(sed -n 's/^MILESTONE="\${KARAT_MILESTONE:-\(M[0-9]*\)}"$/\1/p' scripts/ci.sh)" M6
# M6-D3 (S26b, M5-D3): the defaults of e2e-karat.sh and run-tagged.sh are the same as in ci.sh.
check "1 default MILESTONE of e2e-karat.sh" \
  "$(sed -n 's/^milestone="\${KARAT_MILESTONE:-\(M[0-9]*\)}"$/\1/p' scripts/e2e-karat.sh)" M6
check "1 default MILESTONE of run-tagged.sh" \
  "$(sed -n 's/^milestone="\${KARAT_MILESTONE:-\(M[0-9]*\)}"$/\1/p' e2e/scripts/run-tagged.sh)" M6
check "1 ci.sh exports KARAT_MILESTONE" "$(grep -c '^export KARAT_MILESTONE="\$MILESTONE"$' scripts/ci.sh)" 1
# Only lines of code (comments may mention the history).
check "1 no branch e2e-karat:m4 or difftest:m4" \
  "$(grep -v '^[[:space:]]*#' scripts/ci.sh | grep -c 'e2e-karat:m4\|difftest:m4' || true)" 0
# S26b (M5-D3): no branch `e2e-karat:m5`, `m5_mode`, report `.m5.json`, or H9 marker `@M5`.
check "1 no branch e2e-karat:m5" \
  "$(grep -v '^[[:space:]]*#' scripts/ci.sh | grep -c 'e2e-karat:m5\|m5_mode\|m5_rc\|\.m5\.json' || true)" 0
check "1 no H9 marker @M5 in e2e-karat.sh" \
  "$(grep -v '^[[:space:]]*#' scripts/e2e-karat.sh | grep -c 'h9_mark\|h9_m5\|E2E_H9_' || true)" 0

# 1a. Early exit (rc 2) with an old report in the default directory: no summary, the old report is deleted.
printf "$stale" >"$sandbox/target/e2e-karat/m4-report.txt"
: >"$sandbox/target/ci/history.tsv"
rc="$(FAKE_RC=2 run_stage)"
check "1a rc" "$rc" 2
check "1a history" "$(cat "$sandbox/target/ci/history.tsv")" "$(printf 'e2e-karat:summary\tmissing')"
check "1a old report deleted" "$([ -e "$sandbox/target/e2e-karat/m4-report.txt" ] && echo present || echo gone)" gone

# 1b. A new report written by the script: it is read.
: >"$sandbox/target/ci/history.tsv"
rc="$(FAKE_WRITE=1 run_stage)"
check "1b rc" "$rc" 0
check "1b history" "$(cat "$sandbox/target/ci/history.tsv")" "$(printf 'e2e-karat:h9\tstrict 0 issues')"

# 1c. E2E_KARAT_LOG_DIR: the old report in that directory is not read, the new report is read from there.
custom="$tmp/private-log"
mkdir -p "$custom"
printf "$stale" >"$custom/m4-report.txt"
: >"$sandbox/target/ci/history.tsv"
rc="$(E2E_KARAT_LOG_DIR="$custom" FAKE_RC=2 run_stage)"
check "1c rc" "$rc" 2
check "1c history" "$(cat "$sandbox/target/ci/history.tsv")" "$(printf 'e2e-karat:summary\tmissing')"
: >"$sandbox/target/ci/history.tsv"
rm -f "$sandbox/target/e2e-karat/m4-report.txt"
rc="$(E2E_KARAT_LOG_DIR="$custom" FAKE_WRITE=1 run_stage)"
check "1c new report" "$(cat "$sandbox/target/ci/history.tsv")" "$(printf 'e2e-karat:h9\tstrict 0 issues')"
check "1c copy in the log directory" "$(awk -F'\t' '$1 == "mode" {print $2}' "$sandbox/target/ci/e2e-karat-m4-report.txt")" gated

# 1d. Gate M4: a summary that is not gated or an H9 that is not strict (e2e-karat.sh/run-tagged.sh with another
# milestone) fails the stage even if Playwright passes; passed without a summary fails too.
: >"$sandbox/target/ci/history.tsv"
check "1d M4 mode report" "$(FAKE_WRITE=1 FAKE_MODE=report run_stage)" 1
check "1d M4 H9 report" "$(FAKE_WRITE=1 FAKE_H9_MODE=report run_stage)" 1
check "1d M4 passed without a summary" "$(FAKE_RC=0 run_stage)" 1
check "1d M4 failed without a summary keeps the original exit code" "$(FAKE_RC=3 run_stage)" 3
# 1e. Gate M3 (repeating an old run): H9 in report mode is recorded and does not fail.
: >"$sandbox/target/ci/history.tsv"
check "1e M3 H9 report" "$(FAKE_MILESTONE=M3 FAKE_WRITE=1 FAKE_H9_MODE=report run_stage)" 0
check "1e M3 history" "$(cat "$sandbox/target/ci/history.tsv")" "$(printf 'e2e-karat:h9\treport 0 issues')"
# 1f. S26b (M5-D3): a gate >= M5 (the default of ci.sh is M6) without the report mode branch `@M5`. A summary of the old
# version that still has `m5_mode report` no longer gives a row `e2e-karat:m5`; the JSON report of Playwright on Karat
# is required (G4A-5).
cat >"$sandbox/scripts/e2e-karat.sh" <<'EOF'
#!/usr/bin/env bash
dir="${E2E_KARAT_LOG_DIR:-target/e2e-karat}"
mkdir -p "$dir"
printf 'target\tkarat\nmode\tgated\ngating_rc\t0\nm5_mode\treport\nm5_rc\t1\nh9_mode\tstrict\nh9_issues\t0\n' \
  >"$dir/m4-report.txt"
[ "${FAKE_JSON:-1}" = 0 ] || printf '{"suites":[]}' >"$E2E_JSON_REPORT"
exit 0
EOF
: >"$sandbox/target/ci/history.tsv"
check "1f M5 rc" "$(FAKE_MILESTONE=M5 run_stage)" 0
check "1f M5 no row e2e-karat:m5" "$(cut -f1 "$sandbox/target/ci/history.tsv" | tr '\n' '|')" "e2e-karat:h9|"
: >"$sandbox/target/ci/history.tsv"
check "1f M5 fails without a JSON report" "$(FAKE_MILESTONE=M5 FAKE_JSON=0 run_stage)" 1
# 1g. Acceptance rows (data of the M5 report): the Playwright JSON report (E2E_JSON_REPORT of the stage) is mapped
# through scripts/ci-acceptance-map.tsv; a spec that does not exist yet = `missing`. Since S26b there is no separate
# `.m5.json` report: that file is not read even if it exists.
mkdir -p "$sandbox/scripts/report"
cp "$root/scripts/report/ci-stats.py" "$sandbox/scripts/report/"
printf '2\tspec\tdesk-user-role.spec.ts\tS18\n4\tspec\tdesk-timeline.spec.ts\tS19\n' >"$sandbox/scripts/ci-acceptance-map.tsv"
cat >"$sandbox/scripts/e2e-karat.sh" <<'EOF'
#!/usr/bin/env bash
dir="${E2E_KARAT_LOG_DIR:-target/e2e-karat}"
mkdir -p "$dir"
printf 'target\tkarat\nmode\tgated\ngating_rc\t0\nh9_mode\tstrict\nh9_issues\t0\n' >"$dir/m4-report.txt"
printf '{"suites":[{"file":"desk-user-role.spec.ts","specs":[{"tests":[{"status":"expected","results":[{"annotations":[{"type":"eventually","description":"grant\\t150"}]}]}]}]}]}' \
  >"$E2E_JSON_REPORT"
printf '{"suites":[{"file":"desk-timeline.spec.ts","specs":[{"tests":[{"status":"expected","results":[]}]}]}]}' \
  >"${E2E_JSON_REPORT%.json}.m5.json"
exit 0
EOF
: >"$sandbox/target/ci/history.tsv"
check "1g rc" "$(FAKE_MILESTONE=M5 run_stage)" 0
check "1g acceptance" "$(grep '^acceptance' "$sandbox/target/ci/history.tsv" | tr '\t\n' ':|')" \
  "acceptance:2:ok karat 1 tests, 0 skipped, latency p50 150 ms max 150 ms|acceptance:4:missing karat: spec desk-timeline.spec.ts is not in the report|"
rm -f "$sandbox/scripts/ci-acceptance-map.tsv"

# --- 2. real e2e-karat.sh: the old report is deleted before the earliest exit point --------------------------------
early="$tmp/early-log"
mkdir -p "$early"
printf "$stale" >"$early/m4-report.txt"
rc=0
E2E_KARAT_PORT=1 E2E_KARAT_PORT_B=1 E2E_KARAT_LOG_DIR="$early" "$root/scripts/e2e-karat.sh" >/dev/null 2>&1 || rc=$?
check "2 rc" "$rc" 2
check "2 old report deleted" "$([ -e "$early/m4-report.txt" ] && echo present || echo gone)" gone

# --- 3. real e2e/scripts/run-tagged.sh with a fake `npx` (finding of G3, S18) ----------------------------------------
# One gated run for every combination of TARGET/KARAT_MILESTONE (including TARGET=karat KARAT_MILESTONE=M3, which before
# ran `--grep @M4` in report mode with its exit ignored): exit = the exit of Playwright, arguments are passed on as they
# are, summary `mode gated`.
rt="$tmp/rt"
mkdir -p "$rt/e2e/scripts" "$rt/bin"
cp "$root/e2e/scripts/run-tagged.sh" "$rt/e2e/scripts/"
# fake npx: FAKE_NPX_RC = the exit code of every call.
cat >"$rt/bin/npx" <<'EOF'
#!/usr/bin/env bash
echo "$*" >>"$RT_CALLS"
exit "${FAKE_NPX_RC:-0}"
EOF
chmod +x "$rt/bin/npx"
export RT_CALLS="$rt/calls"
# Including TARGET=karat with KARAT_MILESTONE < M5 and empty (default), which before S26b made two runs.
for combo in karat:M4 karat:M3 oracle:M3 karat: karat:M5 oracle:M5 oracle:; do
  ms="${combo#*:}"
  for want in 0 1; do
    : >"$RT_CALLS"
    rc=0
    PATH="$rt/bin:$PATH" FAKE_NPX_RC="$want" TARGET="${combo%%:*}" KARAT_MILESTONE="$ms" \
      E2E_M4_REPORT="$rt/m4-report.txt" bash "$rt/e2e/scripts/run-tagged.sh" --project=desk >/dev/null 2>&1 || rc=$?
    check "3 $combo npx=$want rc" "$rc" "$want"
    check "3 $combo npx=$want calls" "$(tr '\n' '|' <"$RT_CALLS")" "playwright test --project=desk|"
    check "3 $combo npx=$want mode" "$(awk -F'\t' '$1 == "mode" {print $2}' "$rt/m4-report.txt")" gated
    check "3 $combo npx=$want gating_rc" "$(awk -F'\t' '$1 == "gating_rc" {print $2}' "$rt/m4-report.txt")" "$want"
    check "3 $combo npx=$want milestone" "$(awk -F'\t' '$1 == "milestone" {print $2}' "$rt/m4-report.txt")" "${ms:-M6}"
    check "3 $combo npx=$want no m5_mode" "$(grep -c '^m5_' "$rt/m4-report.txt" || true)" 0
  done
done
check "3 no branch @M4" "$(grep -v '^[[:space:]]*#' "$root/e2e/scripts/run-tagged.sh" | grep -c -- '@M4' || true)" 0
check "3 no branch @M5" \
  "$(grep -v '^[[:space:]]*#' "$root/e2e/scripts/run-tagged.sh" | grep -c -- '@M5\|E2E_H9_' || true)" 0

# --- 4. H9 of e2e-karat.sh: the log B item only if a two-process spec is selected (review G3 E-4) --------------------
h9fn="$(sed -n '/^h9_two_process_selected() {/,/^}/p; /^h9_scan() {/,/^}/p' scripts/e2e-karat.sh)"
for f in h9_two_process_selected h9_scan; do
  grep -q "^$f() {" <<<"$h9fn" || { echo "$f not found in scripts/e2e-karat.sh" >&2; exit 1; }
done
h9="$tmp/h9"
mkdir -p "$h9/repo/e2e" "$h9/bin" "$h9/logs"
# Fake `npx playwright test --list ...`: the list follows the --grep argument; FAKE_LIST_RC makes it fail; every call
# is recorded.
cat >"$h9/bin/npx" <<'EOF2'
#!/usr/bin/env bash
echo "$*" >>"$H9_CALLS"
[ "${FAKE_LIST_RC:-0}" = 0 ] || exit "$FAKE_LIST_RC"
echo "Listing tests:"
case "$*" in
  *"two processes"* | *realtime*) echo "  [desk] › desk-realtime-two.spec.ts:65:1 › two processes: list_update" ;;
  *www-login*) echo "  [www] › www-login.spec.ts:7:1 › /login and its assets without errors" ;;
esac
EOF2
chmod +x "$h9/bin/npx"
export H9_CALLS="$h9/calls"
selected() {
  (
    cd "$h9/repo"
    eval "$h9fn"
    PATH="$h9/bin:$PATH"
    if h9_two_process_selected "$@"; then echo yes; else echo no; fi
  )
}
: >"$H9_CALLS"
check "4 no arguments: log B required" "$(selected)" yes
check "4 no arguments: no --list" "$(wc -l <"$H9_CALLS" | tr -d ' ')" 0
check "4 --grep www-login: log B skipped" "$(selected --grep www-login)" no
check "4 --list uses the arguments and the projects of the run" "$(tail -n 1 "$H9_CALLS")" \
  "playwright test --list --project=reach --project=www --project=desk --grep www-login"
check "4 --grep 'two processes': log B required" "$(selected --grep 'two processes')" yes
check "4 --grep realtime: log B required" "$(selected --grep realtime)" yes
check "4 --list fails: log B required" "$(FAKE_LIST_RC=1 selected --grep www-login)" yes
scan() {
  (
    eval "$h9fn"
    h9_scan "$h9/logs" "$h9/logs/a.log" "$h9/logs/b.log" "$1" 2>/dev/null | wc -l | tr -d ' '
  )
}
: >"$h9/logs/a.log"
: >"$h9/logs/b.log"
check "4 log B empty, required: two issues" "$(scan 1)" 2
check "4 log B empty, skipped: no issues" "$(scan 0)" 0
printf '%s\n' '{"path":"/socket.io/"}' '{"path":"/api/method/frappe.desk.form.load.getdoc"}' >"$h9/logs/b.log"
check "4 log B complete: no issues" "$(scan 1)" 0
echo 'Karat M1: x is not supported yet' >"$h9/logs/a.log"
check "4 'Karat M1:' is an issue even if log B is skipped" "$(scan 0)" 1

# --- 5. H9 verdict of e2e-karat.sh (review G4 C-5) -------------------------------------------------------------------
verdict_fn="$(sed -n '/^h9_verdict() {/,/^}/p' scripts/e2e-karat.sh)"
verdict_block="$(sed -n '/^if \[ \${#h9\[@\]} -gt 0 \]; then$/,/^fi$/p' scripts/e2e-karat.sh)"
[ -n "$verdict_fn" ] || [ -n "$verdict_block" ] ||
  { echo "the H9 verdict (h9_verdict or the block if \${#h9[@]}) was not found in scripts/e2e-karat.sh" >&2; exit 1; }
# verdict MNUM ISSUE...: prints `<rc> <number of 'H9 FAILED' lines> <number of 'H9 (report' lines>`.
verdict() {
  (
    mnum="$1" milestone="M$1" check_b=1 rc=0 err="$tmp/h9-verdict.err"
    shift
    h9=("$@")
    if [ -n "$verdict_fn" ]; then
      eval "$verdict_fn"
      h9_verdict "$mnum" "$milestone" "${h9[@]}" >/dev/null 2>"$err" || rc=1
    else
      eval "$verdict_block" >/dev/null 2>"$err"
    fi
    echo "$rc $(grep -c '^H9 FAILED' "$err" || true) $(grep -c '^H9 (report' "$err" || true)"
  )
}
check "5 issue + M4: failed" "$(verdict 4 'a.log: 1 lines Karat M1:')" "1 1 0"
check "5 two issues + M5: failed" "$(verdict 5 'a.log: 1 lines Karat M1:' 'b.log: without getdoc')" "1 2 0"
check "5 issue + M3: report" "$(verdict 3 'a.log: 1 lines Karat M1:')" "0 0 1"
check "5 no issue + M4: passed" "$(verdict 4)" "0 0 0"

echo "ci-e2e-report-test: $pass passed, $fail failed"
[ "$fail" = 0 ]
