#!/usr/bin/env bash
# Playwright for all specs (docs/m4/plan.md M4-D3, docs/m5/plan.md M5-D3). Used by the `e2e` target in the Makefile and
# by scripts/e2e-karat.sh; run from the directory e2e/.
#
# Since M5 was closed (S26b, M5-D3; docs/m5/plan.md section 3.2 S26; the default CI gate is M6, M6-D3) the `@M4` and
# `@M5` specs are gated on both targets in one run. The branch with the `@M5` report mode (TARGET=karat and
# KARAT_MILESTONE < M5: `--grep-invert @M5` gated, then `--grep @M5 --pass-with-no-tests` with its exit recorded as
# `m5_rc` without deciding the exit of the script, plus the H9 log marker E2E_H9_MARK) was removed: no path runs a spec
# without judging its result any more, whatever the value of KARAT_MILESTONE. The history is in git
# (`git show 00c0ffe:e2e/scripts/run-tagged.sh`; the old `@M4` branch: `git show 39ba4b0:e2e/scripts/run-tagged.sh`,
# removed in S18).
#
# The summary is written to E2E_M4_REPORT (if set; scripts/e2e-karat.sh: target/e2e-karat/m4-report.txt) as
# `key<TAB>value` lines for scripts/ci.sh: target, milestone, mode (always `gated`), gating_rc. scripts/ci.sh
# fails the stage e2e-karat at a gate >= M4 if `mode` is not `gated` (a summary from an old version of this script).
# Arguments are passed on to `npx playwright test`.
set -euo pipefail
cd "$(dirname "$0")/.."

target="${TARGET:-oracle}"
milestone="${KARAT_MILESTONE:-M6}"
report="${E2E_M4_REPORT:-}"

rc=0
npx playwright test "$@" || rc=$?
if [ -n "$report" ]; then
  mkdir -p "$(dirname "$report")"
  printf 'target\t%s\nmilestone\t%s\nmode\tgated\ngating_rc\t%s\n' "$target" "$milestone" "$rc" >"$report"
fi
exit "$rc"
