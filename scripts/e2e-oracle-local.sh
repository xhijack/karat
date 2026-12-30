#!/usr/bin/env bash
# Playwright TARGET=oracle outside the CI (docs/m4/plan.md S4, M4-D21 b and c). Used by agents and developers who
# run specs against the live oracle:
#
#   1. the SHARED oracle lock (`oracle_lock_shared`, scripts/harness.sh): waits until a restore window of a gate ends
#      and holds back new windows during the run;
#   2. the Playwright lock /tmp/karat-e2e-oracle.lock (exclusive): one Playwright run against the oracle at a time,
#      because the specs log in as the same test users (workers: 1, see e2e/playwright.config.ts);
#   3. `npx playwright test` in e2e/ with TARGET=oracle and the globalSetup counter guard forced on
#      (E2E_COUNTER_GUARD=1): the run fails with "oracle counters shifted" if tabSeries, the Document Naming Rule
#      counter, autoincrement sequences, the number of Dashboard Settings or User Permission, or the summary of the
#      snapshot's seed documents (review G3 A-5, crates/karat-difftest/data/seed-docs.txt) changed.
#
# Usage:  scripts/e2e-oracle-local.sh [npx playwright test arguments ...]
#   without arguments: --project=desk --grep @M4 (draft M4 specs; the old desk-slice spec leaves e2e- documents behind).
# Env: E2E_ORACLE_LOCK (default /tmp/karat-e2e-oracle.lock), E2E_ORACLE_LOCK_WAIT (seconds, default 1800),
#      ORACLE_LOCK_WAIT (shared lock, see harness.sh), ORACLE_URL (default http://oracle.localhost:8020).
set -euo pipefail
cd "$(dirname "$0")/.."
# shellcheck source=scripts/harness.sh
source scripts/harness.sh

oracle_running || { echo "the oracle is not running (only the gate agent runs make oracle-up)" >&2; exit 2; }
make -s e2e/node_modules
oracle_lock_shared || exit 2

lock="${E2E_ORACLE_LOCK:-/tmp/karat-e2e-oracle.lock}"
wait="${E2E_ORACLE_LOCK_WAIT:-1800}"
case "$wait" in '' | *[!0-9]*) echo "E2E_ORACLE_LOCK_WAIT is not a number: '$wait'" >&2; exit 2 ;; esac
exec {e2e_fd}>>"$lock"
if ! flock -n "$e2e_fd"; then
  echo "another Playwright oracle run holds $lock; waiting at most $wait seconds" >&2
  flock -w "$wait" "$e2e_fd" || { echo "lock $lock not acquired within $wait seconds" >&2; exit 2; }
fi

[ $# -gt 0 ] || set -- --project=desk --grep @M4
cd e2e
rc=0
TARGET=oracle E2E_COUNTER_GUARD=1 npx playwright test "$@" || rc=$?
exit "$rc"
