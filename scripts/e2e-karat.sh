#!/usr/bin/env bash
# Desk Playwright against Karat (M1 acceptance; docs/m1/gaps.md G5, G6; M4: docs/m4/plan.md S4 H9, M4-D2, M4-D3).
# Used by `make e2e-karat` and the CI stage `e2e-karat`:
#
#   1. Restore the site: `FORCE=1 scripts/karat-env.sh` (DB karat_dev from the snapshot; assets and app source only if
#      the tag marker changed, G2-fix-c; the keys `karat_dev|*` in Karat's Redis are cleared after the DB restore,
#      M2-D2).
#   2. Build karat-cli, run TWO `target/debug/karat serve` processes with the same DB, sites, and Redis: A on
#      KARAT_BIND=127.0.0.1:8021,[::1]:8021 (karat.localhost resolves to ::1 on this server, D-10) for KARAT_URL, and B
#      on port E2E_KARAT_PORT_B (default 8023) for KARAT_URL_B (the two-process realtime spec FR-RT-4,
#      requireSecondProcess in e2e/tests/helpers.ts). Karat is restarted every time the DB is restored (D-1, G7).
#   3. Wait for the ping of both processes, then Playwright TARGET=karat through e2e/scripts/run-tagged.sh: the projects
#      `reach` (Chromium reaches karat.localhost, G6), `www`, and `desk`. All specs (including `@M4` and `@M5`) are
#      gated in one run whatever KARAT_MILESTONE is (the `@M4` report mode branch was removed in S18, `@M5` in S26b,
#      M5-D3), with a summary in target/e2e-karat/m4-report.txt for scripts/ci.sh.
#   4. H9: `grep -n 'Karat M1:'` in the logs of BOTH processes, and log B must contain a `/socket.io` handshake and
#      `getdoc`. Strict (exit 1) if KARAT_MILESTONE >= M4, only printed (and recorded in m4-report.txt) below that. The
#      log B item applies only if the run selects desk-realtime-two.spec.ts (the only spec that uses KARAT_URL_B): a run
#      with arguments (`--grep ...`, a spec path) is checked first with `npx playwright test --list`, and if that spec
#      is not selected the log B item is skipped (`h9_b_skipped 1` in m4-report.txt; review G3 E-4: a passing
#      `--grep www-login` run used to exit 1 with "without handshake /socket.io"). A run without arguments (CI) and a
#      run that selects that spec stay strict; a failing `--list` stays strict too. The 'Karat M1:' item always applies.
#   5. Stop both processes (also through the EXIT trap). M5-D9 g (S10): with KARAT_JOBS_BACKEND=redis (default since the
#      S10 switch commit; `inline` = DEV-29) one `karat worker` for the same DB and sites directory is started too
#      (ALLOW_KARAT_DEV=1), and its log karat-worker.log is part of H9 like logs A/B. The `@M5` log boundary
#      (h9-m5-mark.txt, G1 M5; the part of the log after the `@M5` report run was only reported) was removed in S26b
#      together with the report mode branch of run-tagged.sh: the whole logs of all three processes decide the H9
#      verdict.
#
# Env (defaults for the CI):
#   E2E_KARAT_PORT=8021  E2E_KARAT_PORT_B=8023  E2E_KARAT_DB=karat_dev  E2E_KARAT_SITES_DIR=var/sites
#   E2E_KARAT_FORCE=1    1: FORCE=1 karat-env.sh (assets and app source are copied too only if the tag changed; force
#                        the copy with FORCE_ASSETS=1);
#                        0: only the DB is restored (to test the harness with a private DB, not karat_dev)
#   KARAT_MILESTONE      default M6 (the same as scripts/ci.sh, M6-D3)
#   E2E_KARAT_LOG_DIR    default target/e2e-karat (the logs of both processes and m4-report.txt); parallel agents with a
#                        private DB use their own directory so that the CI log is not overwritten
# Extra arguments are passed on to `npx playwright test`.
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
# shellcheck source=scripts/harness.sh
source scripts/harness.sh

# h9_two_process_selected ARG...: 0 if a Playwright run with the arguments ARG... selects desk-realtime-two.spec.ts (the
# two-process spec that fills the log of process B), 1 if not. Without arguments all specs are selected. `--list` only
# collects tests (without globalSetup and without a server); if it fails, the spec counts as selected so that H9 stays
# strict (review G3 E-4).
h9_two_process_selected() {
  [ $# -gt 0 ] || return 0
  local list
  list="$(cd e2e && TARGET=karat npx playwright test --list --project=reach --project=www --project=desk "$@" 2>/dev/null)" ||
    return 0
  grep -q 'desk-realtime-two\.spec\.ts' <<<"$list"
}
# h9_scan TMPDIR LOG_A LOG_B CHECK_B: H9 issues, one per line on stdout (details to stderr): 'Karat M1:' lines in both
# logs, and if CHECK_B=1 the /socket.io handshake and getdoc in log B. Both functions are tested without a server by
# scripts/ci-e2e-report-test.sh case 4 (taken as they are with sed).
h9_scan() {
  local tmp="$1" log_a="$2" log_b="$3" check_b="$4" log n
  for log in "$log_a" "$log_b"; do
    if grep -n 'Karat M1:' "$log" >"$tmp/h9-tmp.txt" 2>/dev/null; then
      n="$(wc -l <"$tmp/h9-tmp.txt")"
      echo "H9: $n 'Karat M1:' lines in $log" >&2
      head -n 20 "$tmp/h9-tmp.txt" >&2
      echo "$log: $n lines Karat M1:"
    fi
  done
  rm -f "$tmp/h9-tmp.txt"
  if [ "$check_b" = 1 ]; then
    grep -q '"path":"/socket.io/"' "$log_b" 2>/dev/null || echo "$log_b: without handshake /socket.io"
    grep -q '"path":"/api/method/frappe.desk.form.load.getdoc"' "$log_b" 2>/dev/null || echo "$log_b: without getdoc"
  fi
  return 0
}
# h9_verdict MNUM MILESTONE ISSUE...: the H9 verdict on the issues from h9_scan (review G4 C-5). Without issues: status
# 0. With issues: MNUM >= 4 prints `H9 FAILED: <issue>` to stderr and gives status 1; below that
# `H9 (report, KARAT_MILESTONE=<m>): <issue>` and status 0. Tested by scripts/ci-e2e-report-test.sh case 5 (taken as it
# is with sed).
h9_verdict() {
  local mnum="$1" milestone="$2" i
  shift 2
  [ $# -gt 0 ] || return 0
  if [ "$mnum" -ge 4 ]; then
    for i in "$@"; do echo "H9 FAILED: $i" >&2; done
    return 1
  fi
  for i in "$@"; do echo "H9 (report, KARAT_MILESTONE=$milestone): $i" >&2; done
  return 0
}

port="${E2E_KARAT_PORT:-8021}"
port_b="${E2E_KARAT_PORT_B:-8023}"
db="${E2E_KARAT_DB:-karat_dev}"
_refuse_user_db "$db" || exit 2
# `dbQuery` in e2e/tests/helpers.ts (TARGET=karat, docs/m5/plan.md S3) reads the DB of this run.
export E2E_KARAT_DB="$db"
sites="${E2E_KARAT_SITES_DIR:-var/sites}"
milestone="${KARAT_MILESTONE:-M6}"
mnum="${milestone#M}"
[[ "$mnum" =~ ^[0-9]+$ ]] || mnum=0
# The old summary is deleted before any exit point (review G1 B-7): scripts/ci.sh reads this file after the script ends,
# so an early exit must not leave the report of the previous run behind.
logdir="${E2E_KARAT_LOG_DIR:-target/e2e-karat}"
mkdir -p "$logdir"
# Absolute: run-tagged.sh runs in e2e/.
report="$(cd "$logdir" && pwd)/m4-report.txt"
rm -f "$report"

[ "$port" != "$port_b" ] || { echo "E2E_KARAT_PORT and E2E_KARAT_PORT_B must differ ($port)" >&2; exit 2; }
oracle_running || { echo "the oracle's MariaDB is not running: make oracle-up" >&2; exit 2; }
# The Karat theme is on as in a new site, so that all Desk specs test it (K-M6-129); KARAT_THEME=0 turns it off.
# Exported for karat-env.sh and restore_karat_db.
export KARAT_THEME="${KARAT_THEME:-1}"
if [ "${E2E_KARAT_FORCE:-1}" = 1 ]; then
  FORCE=1 KARAT_DB="$db" KARAT_SITES_DIR="$sites" scripts/karat-env.sh
else
  restore_karat_db "$db" "$sites"
fi
# Karat's Redis must run and the Karat config must point to it (M2-D1).
check_sites_redis "$sites"
ensure_karat_redis
for p in "$port" "$port_b"; do
  if port_in_use "$p"; then
    echo "port $p is already in use by another process; stop it first" >&2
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
# M5-D9 g (S10): the Karat queue backend (exported to both serve processes and the worker).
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
  echo "--- tail of $log_a" >&2
  tail -n 20 "$log_a" >&2 || true
  exit 1
fi
start_karat "127.0.0.1:$port_b,[::1]:$port_b" "$sites" "$log_b"
pid_b="$KARAT_PID"
: >"$log_w"
if [ "$KARAT_JOBS_BACKEND" = redis ]; then
  # The start_karat pattern (scripts/harness.sh): the oracle shared lock is not inherited; the CI harness DB is allowed
  # (M5-D9 f).
  (
    [ -z "$_ORACLE_SHARED_FD" ] || exec {_ORACLE_SHARED_FD}>&-
    exec env KARAT_SITES="$sites" KARAT_APPS="${KARAT_APPS:-var/apps}" ALLOW_KARAT_DEV=1 target/debug/karat worker
  ) >"$log_w" 2>&1 &
  pid_w=$!
  echo "karat worker pid $pid_w sites $sites (log $log_w)"
fi
if ! wait_ping "http://127.0.0.1:$port_b" karat.localhost; then
  echo "--- tail of $log_b" >&2
  tail -n 20 "$log_b" >&2 || true
  exit 1
fi
# G6: report which address answers. Chromium itself is tested by the `reach` project.
for p in "$port" "$port_b"; do
  for addr in 127.0.0.1 '[::1]'; do
    if curl -fsS -m 2 -g -H "Host: karat.localhost" "http://$addr:$p/api/method/ping" >/dev/null 2>&1; then
      echo "ping $addr:$p ok"
    else
      echo "WARNING: Karat does not answer on $addr:$p" >&2
    fi
  done
done

rc=0
(cd e2e && TARGET=karat KARAT_URL="http://karat.localhost:$port" KARAT_URL_B="http://karat.localhost:$port_b" \
  KARAT_MILESTONE="$milestone" E2E_M4_REPORT="$report" \
  bash scripts/run-tagged.sh --project=reach --project=www --project=desk "$@") || rc=$?
stop_both

# H9 (M4-D2 items 1-2, M4-D3): the whole logs of both processes and the worker log (the `@M5` boundary was removed in
# S26b, M5-D3).
h9_gate_a="$log_a"
h9_gate_b="$log_b"
h9_gate_w="$log_w"
h9=()
mapfile -t h9 < <(h9_scan "$logdir" "$h9_gate_a" "$h9_gate_b" "$check_b")
# Worker log (S10): 'Karat M1:' lines of jobs are H9 issues too (H9 scans all logs of Karat processes, plan section
# 4.3).
mapfile -t -O "${#h9[@]}" h9 < <(h9_scan "$logdir" "$h9_gate_w" /dev/null 0)
[ "$check_b" = 1 ] || echo "H9: log B skipped (the arguments of the run do not select desk-realtime-two.spec.ts: $*)"
if [ ${#h9[@]} -gt 0 ]; then
  h9_verdict "$mnum" "$milestone" "${h9[@]}" || rc=1
elif [ "$check_b" = 1 ]; then
  echo "H9: both logs are free of 'Karat M1:', log B contains /socket.io and getdoc"
else
  echo "H9: both logs are free of 'Karat M1:'"
fi
mkdir -p "$(dirname "$report")"
{
  [ -f "$report" ] || printf 'target\tkarat\nmilestone\t%s\n' "$milestone"
  printf 'h9_mode\t%s\n' "$([ "$mnum" -ge 4 ] && echo strict || echo report)"
  printf 'h9_issues\t%s\n' "${#h9[@]}"
  [ "$check_b" = 1 ] || printf 'h9_b_skipped\t1\n'
  for i in "${h9[@]}"; do printf 'h9_issue\t%s\n' "$i"; done
} >>"$report"
exit "$rc"
