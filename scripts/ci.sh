#!/usr/bin/env bash
# Karat's local CI (ADR 0001): replaces GitHub Actions, runs on the dev server.
#
#   scripts/ci.sh            fast stages: rust + audit (called by the pre-push hook)
#   scripts/ci.sh full       oracle-up (+ Karat's Redis) first, then the fast stages + e2e oracle + difftest + e2e Karat
#   scripts/ci.sh nightly    extra checks that are expensive (manual, not gate evidence)
#   scripts/ci.sh <stage>... specific stages: rust audit oracle e2e-oracle difftest difftest-self e2e-karat rust-db
#                            rust-cli, and the M6 lane steps (pair_of below)
#
# The stage rust runs the DB integration tests (`KARAT_TEST_SITES`) against the DB `karat_citest`, restored from the
# snapshot in every run, if the oracle's MariaDB and Karat's Redis are up (KARAT_CI_DB_TESTS=0 turns them off).
#
# The stages difftest and e2e-karat start Karat themselves (scripts/difftest.sh, scripts/e2e-karat.sh)
# after restoring the database from the snapshot. A Karat that is incomplete does fail there. Both
# require that Karat's Redis (127.0.0.1:6320, M2-D1) answers PING: Karat is fail-open, so a dead Redis does not
# show as an error.
#
# The result is judged for the commit HEAD, so the working tree must be clean (CI_ALLOW_DIRTY=1 to
# try things during development). Logs per stage in target/ci/<time>/, the summary in
# target/ci/history.tsv.
#
# M4 (docs/m4/plan.md stages S3 and S18, M4-D3, M4-D4, M4-D21, M4-D23, M4-D24; H8):
# - Default gate M4 from the closing of M4 (S18, K-G4-7) to S26b M5. Strictness follows KARAT_MILESTONE, which is
#   exported to the stages (scripts/e2e-karat.sh and e2e/scripts/run-tagged.sh read it). >= M4 (apply_milestone_env):
#   KARAT_STUB_REPORT is removed from the env (registry rules 7-9 are strict), an inherited DIFFTEST_KARAT_LOG is
#   removed so that scripts/difftest.sh always sets it to the `karat serve` log (H5 `FAILED D4-LOG` cannot be turned
#   off silently through DIFFTEST_KARAT_LOG=0; review G4 C-2), KARAT_CI_DB_TESTS=0 is refused (exit 2) unless
#   KARAT_CI_ALLOW_NO_DB_TESTS=1, which is recorded in history.tsv. H5 and H9 are strict, all specs (including `@M4`)
#   are gated on both targets. The H5 mode in history.tsv is taken from the real state of the run (d4_mode), not from
#   the milestone number. The stage rust also runs scripts/check-m4-docs.sh (M4-D23 b). < M4 (only to repeat an old
#   run): KARAT_STUB_REPORT=1 is exported; the report mode branches `@M4` (`difftest:m4`, `e2e-karat:m4`, run-tagged.sh
#   `--grep @M4` with its exit ignored) were removed by S18, so specs and scenarios are judged as usual. The row `gate`
#   in history.tsv records the milestone of every run.
# - Stages that write or restore the live oracle (e2e-oracle, difftest, difftest-self) run in the exclusive oracle
#   window (scripts/harness.sh oracle_window_begin; opened by the run itself if it is not inside a window, closed at the
#   end). Its last steps (M4-D4 a): restore_oracle (DB snapshot + files fixtures/files.tar), verify-v<n>.sql "TOTAL
#   DIFF" = 0, oracle counters = the pristine snapshot DB, and site files = fixtures/files-v4.sha256. stage_difftest
#   closes itself with those steps; other stages that write the oracle are closed by the stage `oracle-final`
#   automatically.
# - e2e-oracle and e2e-karat export E2E_SUBMITTABLE="KT Submittable" (M4-D4 c); e2e-oracle uses CI=1 (the globalSetup
#   counter guard is off because the oracle is restored at the end) and, when called from `full`, runs restore_oracle
#   first.
# - The time per stage is written to history.tsv; the stage difftest also records the time of its parts and the duration
#   per scenario directory ($logdir/difftest-summary.tsv, G9).
# - Disk (M4-D24): scripts/prune-target.sh only if CI_PRUNE=1 (ORCH at a gate, when there is no other build).
# - Time (K-G2-10, M4-D3): if `difftest` is directly followed by `e2e-karat` (the `full` order), e2e-karat runs parallel
#   with difftest (run_pair). e2e-karat does not touch the oracle (DB karat_dev, port 8021/8023, Redis prefix karat_dev)
#   and difftest uses the oracle, karat_difftest and port 8022, so the shared resources are only CPU and MariaDB. Other
#   shared resources are prepared serially first: the binaries karat-cli and karat-difftest are built once (then
#   KARAT_NO_BUILD=1), and `karat-env.sh` for karat_dev (copies var/assets and var/apps again, which the Karat of
#   difftest reads too, only if the tag marker changes, also with FORCE=1 since G2-fix-c) runs before difftest starts,
#   so that e2e-karat only has to restore its DB (E2E_KARAT_FORCE=0). The logs and statuses of the two stages stay
#   separate ($logdir/<stage>.log, a history.tsv row each), and a failure of either fails the CI. CI_SERIAL=1 goes back
#   to serial (e.g. if jitter makes realtime steps flaky).
# - Time (K-G3-6, M4-D3): `full` runs oracle, rust, e2e-oracle, audit, difftest, e2e-karat in this order, and e2e-oracle
#   runs parallel with rust (run_pair; the pairs are set by pair_of). The two share no site DB: rust uses the DB
#   karat_citest (restored from the snapshot), Karat's Redis with a test prefix, and the smoke port 18021, while
#   e2e-oracle uses the live oracle in a window (restore_oracle, then Playwright TARGET=oracle); the shared resources
#   are only CPU, MariaDB, and reads of the oracle container (karat-env.sh, gen-mimetypes.sh). Logs and statuses stay
#   separate, a failure of either fails the CI, CI_SERIAL=1 stays fully serial. Tested by scripts/ci-parallel-test.sh.
# - Signals (review G3 E-2): every stage (foreground and background) runs in its own process group
#   (start_group), stdin /dev/null. When ci.sh exits (EXIT, also INT/TERM through a trap) close_window sends SIGTERM to
#   the whole process group of every stage still alive (e2e-karat.sh, Playwright, karat serve, difftest), waits at
#   most CI_KILL_GRACE seconds (default 10), then SIGKILL; no stage becomes an orphan.
#
# M5 (docs/m5/plan.md stage S3, M5-D3, M5-D4 O7/O8/W7, M5-D5 k):
# - O7: prepare_pair e2e-karat calls karat-env.sh without FORCE (assets and app sources are only copied if the tag
#   marker changes; the DB is created if it does not exist); karat_dev is restored once by e2e-karat.sh
#   (restore_karat_db, fast since O1 S2). The duration of the preparation is recorded as `prepare:e2e-karat`.
# - O8: pair_of gives one or more background stages (difftest: e2e-karat and backup-rt if they are in the
#   stage list); run_pair runs one foreground stage + N background stages, with separate logs and statuses.
# - W7: difftest.sh writes the restore times (DIFFTEST_TIMING_OUT) -> `difftest:restore-oracle`/`restore-karat`; a TSV
#   summary for the self-check too ($logdir/difftest-self-summary.tsv) and the job wait keys -> `difftest:jobs-wait`.
# - M5-D3: `@M5` specs with TARGET=karat were first in report mode while the gate was < M5 (e2e/scripts/run-tagged.sh,
#   row `e2e-karat:m5 report rc=<n>`). S26b (closing of M5) raised the default gate to M5 and removed that branch with
#   the H9 log marker `@M5` of scripts/e2e-karat.sh: all specs are gated on both targets for every KARAT_MILESTONE.
# - Acceptance rows (data of the M5 report section 11): e2e-oracle/e2e-karat write a Playwright JSON report
#   (E2E_JSON_REPORT) and the stages rust/backup-rt print `acceptance:<n>` lines; acceptance_history maps both
#   through scripts/ci-acceptance-map.tsv to rows `acceptance:<n> <ok|FAILED|missing> <metric>`. The row `total` records
#   the wall time of the run (scripts/report/ci-stats.py).
# - M5-D5 k: finalize_oracle removes the dirty marker of the oracle (`oracle_dirty_clear`, scripts/harness.sh S2) only
#   if all its final steps pass.
#
# M5 stage S3b (docs/m5/plan.md section 3.2 S3b, M5-D4 O4/O8, K-M5-23; docs/m5/handoff-s03b.md):
# - O4: karat-difftest runs the oracle side and the Karat side concurrently in oracle vs Karat (DIFFTEST_SERIAL_SIDES=1
#   goes back to serial); the mode that really ran is recorded as `difftest:sides` from the summary (sides_history).
# - O8 (M5-D4, G1: the stage rust took longer than e2e-oracle): the heavy DB tests CI_HEAVY_DB_TESTS run in the
#   background stage `rust-db`, paired with difftest, if that stage is in the stage list (`full`); without it (fast
#   stages, `ci.sh rust`) the stage rust still runs all of them. No test is skipped (heavy_test_plan).
# - A background stage records its own duration `background:<stage>` (the history.tsv row of a background stage has the
#   duration of the pair).
# - G1B-5 (review G1): ROUNDTRIP_SCHEMA_BASE from the env is refused unless KARAT_CI_ALLOW_ROUNDTRIP_SCHEMA_BASE=1,
#   which is recorded as `difftest:roundtrip-base` (check_roundtrip_base).
# - The stage rust runs the self-test of the E2E target guard e2e/scripts/target-kind-selftest.ts (K-M5-20).
#
# M5 stage S22 (docs/m5/plan.md section 3.2 S22, M5-D2 item 5, O8; docs/m5/handoff-s22.md):
# - Background stage `backup-rt` (part of `full`, paired with difftest): scripts/acceptance5.sh --ci, acceptance 5 in
#   both directions on the OE of stage `ci2` (fixed ports M6-D6: Karat 20094, OE 20095-20097; DB
#   karat_citest_a5{k,o,b}). It does not hold the oracle window and does not touch the live oracle, karat_citest,
#   karat_difftest or karat_dev; it holds one OE slot of scripts/res-lock.sh. Run logs in $logdir/a5, the row
#   `acceptance:5` from the stage log.
#
# M5 stage G2-fix-c (M5-D4 O2b, K-M5-38, K-M5-40; docs/m5/ci.md 7.3, handoff-wave2 section 6):
# - O2b: the oracle vs Karat part of the stage difftest uses a Karat binary with the Cargo profile `ciopt`
#   (KARAT_CI_PROFILE, default `ciopt` for `full`, `dev` otherwise; ci_profile_init). The binary is built in the
#   background during the self-check (`scripts/difftest.sh --ciopt-build`, nice -n 19, log $logdir/ciopt-build.log) and
#   difftest.sh checks that it is fresh (stamp rev/sha256/dep-info; a stale binary is refused). A failed build = a
#   failed stage. The row `difftest:profile <profile> ...` records the build time and the wait after the self-check
#   (ciopt_history). e2e-karat stays on target/debug/karat (background, starts together with the self-check before the
#   ciopt build is done, not on the critical path).
#
# M5 stage G4-fix-h (K-M5-74, K-M5-77; review G4 G4E-3, G4E-5, G4A-5; docs/m5/handoff-g4fixh.md):
# - Midnight guard in the REFUSE-TO-START form (midnight_guard, projection `scripts/report/ci-stats.py midnight`):
#   `ci.sh full` refuses to start (before the oracle window and any stage) if the projected interval of the self-check
#   or of oracle vs Karat (minimum start and p95 end of the offsets from history.tsv, margin 300 s) contains 00.00 WIB,
#   and the self-check and oracle vs Karat parts of the stage difftest (also difftest-self) check again when they start.
#   Refused = the message `MUST-BE-RERUN`, the row `guard:midnight must be rerun ...`, the row `total must be rerun`,
#   exit 75 (not passed, not an ordinary FAILED). The offset of each part is recorded as
#   `difftest:offset <part> start <n> end <n>`. KARAT_CI_MIDNIGHT_GUARD=off is only for development: recorded as
#   `guard:midnight override ...` and the row `total` of that run is `invalid` (not `ok`), so it is not valid as a gate
#   run.
# - The oracle worker cache cleaner (oracle/scripts/oracle_cache_clear.sh) is called by scripts/difftest.sh before the
#   self-check and before oracle vs Karat in a window; its time is the W7 row `difftest:oracle-cache`.
# - G4A-5: at a gate >= M5 stage_e2e-karat fails if the Playwright JSON report of Karat does not exist or is empty
#   (`e2e-karat:report missing`), and a gated acceptance_history of the target karat fails with the row
#   `acceptance:karat FAILED ...` instead of staying silent.
# - The opt-in isolation of the full dbdiff (K-M5-73 b) is part of the row `difftest:breakdown`
#   (`isolation=<n>x/<s>s/<failed>failed`) if the summary has keys full_dbdiff_isolation*.
# - Wave 5b (K-M5-82 c; handoff-wave4 13.14 item 6): every background stage of run_pair has a hard time limit (bg_limit:
#   p95 of the ok durations `background:<stage>` at this gate x2, at least 600 s; history < 3 samples: fixed 1200 s;
#   `scripts/report/ci-stats.py time-limit`), guarded by stage_watchdog in its own process group. Over the limit: the
#   process group of the stage is killed (TERM, CI_KILL_GRACE, KILL) and the stage is `FAILED time-limit` in history.tsv
#   (the stage row and the row `background:<stage>`, which has the limit and its source). DIFFTEST_ORACLE_CACHE_CLEAR=0
#   (the oracle worker cache cleaner K-M5-74 is skipped) in a run with the stage difftest/difftest-self is recorded as
#   `cleaner:oracle-cache override ...` and makes the row `total` of the run `invalid` (pattern of
#   KARAT_CI_MIDNIGHT_GUARD=off).
#
# M6 stage S4 (docs/m6/plan.md 2.2 and 3.2 S4, M6-D4, M6-D24, M6-D28; docs/m6/ci.md 7.1; docs/m6/handoff-s04.md):
# - `full`: front `oracle`, `rust` || `e2e-oracle`, `audit`, `difftest`; concurrently with `difftest` six background
#   lanes (pair_of), each a chain of steps in order (O10, run_pair): `self-check` on OE-1 (O9); e2e-karat, the M6 specs
#   of Karat, and newsite; the OE-2 chain; rust-db; rust-cli; build, release, scaffold. Every `oracle: oe` scenario gets
#   its self-check in the OE-2 lane that also runs it against Karat (oe_self_names). A failed step does not stop the
#   next steps except those that depend on it (step_needs). `self-check`, the critical path of this run, starts earlier:
#   after `oracle`, next to `rust`, `e2e-oracle` and `audit` (early_start). KARAT_CI_SELF_ON_LIVE=1 returns the
#   self-check to the live oracle (recorded as `self-check:source`); an OE that fails to start fails the run, it never
#   falls back to that path by itself.
# - A lane that is not filled in yet calls lane_empty: its result is `empty` on the screen and in history.tsv, not `ok`;
#   at a gate >= M6 an empty lane fails a `full` run.
# - Hard time limits: foreground stage (front_limit), background step (bg_limit), and the whole run (run_watchdog,
#   budget x 1.5). Over the limit = `FAILED time-limit`; the live oracle is still restored by `oracle-final`.
# - Start of `full`: the exclusive lock target/locks/ci-full.lock (commit freeze, interfaces.md 13), free disk space
#   (disk_guard, its limit is in harness.sh), free CI ports, two `oe` slots and one `release` slot reserved until the
#   run ends. Steps in a lane do NOT take those slots again; the OEs use CI_OE1_TOKEN/CI_OE2_TOKEN through oe_session.
# - MemAvailable is sampled every 10 s ($logdir/mem.tsv); the minimum per stage in the rows `mem:<stage>`.
# - M6 acceptance evidence: rows `acceptance-m6:<n>` from scripts/ci-acceptance-map-m6.tsv (`acceptance:<n>` stays M5).
# - `ci.sh nightly` (manual, U21): the stages oracle, migrate-oe, flake, property, nfr8; all history rows start with
#   `nightly:`, at most 120 minutes, not gate evidence.
#
# Env for stage agents (private DB/ports, M4-D5): KARAT_CI_DB (default karat_citest) and KARAT_CI_SITES_DIR (default
# var/sites-citest) for the DB integration tests; KARAT_CI_SMOKE_PORT (default 18021) and KARAT_CI_SMOKE_SITES (default
# var/sites) for the `karat serve` smoke test.
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
# shellcheck source=scripts/harness.sh
source scripts/harness.sh
# The binary with the bundle is always the one that this run builds (scripts/probe/bundle.sh), not a choice of the
# caller's env.
unset KARAT_BUNDLE_BIN M6_BUNDLE_RC

stages=("$@")
[ ${#stages[@]} -eq 0 ] && stages=(rust audit)
# oracle first so that the DB integration tests in the stage rust always have MariaDB (oracle-up is idempotent).
# K-G3-6: e2e-oracle directly after rust so that the two are paired (run_stages, pair_of).
# O9/O10 (S4 M6): after difftest, the steps of the six background lanes in the order of pair_of.
[ "${stages[*]}" = full ] && stages=(oracle rust e2e-oracle audit difftest self-check e2e-karat desk-newsite desk-demo-app newsite backup-rt scenarios-oe app newsite-oe rust-db rust-cli build release scaffold)
CI_NIGHTLY=0
if [ "$*" = nightly ]; then
  CI_NIGHTLY=1
  stages=(oracle migrate-oe flake property nfr8)
fi
# KARAT_CI_SELF_ON_LIVE=1 (ci.md 7.1, fallback U2): the self-check goes back to the live oracle inside stage_difftest.
CI_SELF_LIVE=0
if [ "$*" = full ] && [ "${KARAT_CI_SELF_ON_LIVE:-0}" = 1 ]; then
  CI_SELF_LIVE=1
  for s in "${!stages[@]}"; do [ "${stages[$s]}" != self-check ] || unset "stages[$s]"; done
  stages=("${stages[@]}")
fi
# CI_SELF_OE=1: the self-check runs in the step `self-check` of this run (OE-1), not in stage_difftest.
CI_SELF_OE=0
for s in "${stages[@]}"; do [ "$s" = self-check ] && CI_SELF_OE=1; done
# CI_SELF_OE2=1: the step `scenarios-oe` is part of this run and runs the self-check of its scenarios itself on OE-2, so
# the step `self-check` leaves them out. Without that step `self-check` still runs all of them.
case " ${stages[*]} " in *" scenarios-oe "*) CI_SELF_OE2=1 ;; *) CI_SELF_OE2=0 ;; esac
# Gate milestone: difftest scenarios above it are reported but do not decide the result of the stage. Default M6
# (M6-D3; before that M5 since M5 was closed, S26b, docs/m5/plan.md M5-D3 and section 3.2 S26; M4 since M4 was closed,
# S18, H8, M4-D3, docs/m4/decisions.md K-G4-7; M3 since M3 was closed, K23 docs/m3/handoff-keputusan.md; M2 since plan
# M2-D14); raise it when the acceptance of the next milestone becomes the gate. Exported so that scripts/e2e-karat.sh
# (H9) and e2e/scripts/run-tagged.sh use the same gate: both have a default of their own, so without the export H9
# could run with another milestone (note of the ORCH preparation after G4).
MILESTONE="${KARAT_MILESTONE:-M6}"
export KARAT_MILESTONE="$MILESTONE"
# Number of the gate milestone (M3 -> 3).
milestone_num() { local m="${MILESTONE#M}"; [[ "$m" =~ ^[0-9]+$ ]] && echo "$m" || echo 0; }
# apply_milestone_env: env whose strictness follows the gate (M4-D3). Status 2 if the env asks for a relaxation that is
# not valid at this gate. Tested by scripts/ci-parallel-test.sh case 7.
#  - Stub registry rules 7-9 (stub_registry, S14) are only printed below the M4 gate (KARAT_STUB_REPORT=1), strict
#    since M4.
#  - H5 (review G4 C-2): scripts/difftest.sh turns off the D-4 log attribution if DIFFTEST_KARAT_LOG=0 and uses another
#    path if it is set; at a gate >= M4 the variable is removed, so difftest.sh always uses the `karat serve` log of
#    that run.
#  - DB integration tests (including crates/karat-realtime/tests/two_process.rs, acceptance 2): KARAT_CI_DB_TESTS=0 at a
#    gate >= M4 is only valid with KARAT_CI_ALLOW_NO_DB_TESTS=1 (recorded in history.tsv by stage_rust).
apply_milestone_env() {
  if [ "$(milestone_num)" -lt 4 ]; then
    export KARAT_STUB_REPORT=1
    return 0
  fi
  unset KARAT_STUB_REPORT DIFFTEST_KARAT_LOG
  if [ "${KARAT_CI_DB_TESTS:-1}" != 1 ] && [ "${KARAT_CI_ALLOW_NO_DB_TESTS:-0}" != 1 ]; then
    echo "ci: KARAT_CI_DB_TESTS=${KARAT_CI_DB_TESTS} is refused at gate $MILESTONE (the DB integration tests are part of" \
      "the acceptance; KARAT_CI_ALLOW_NO_DB_TESTS=1 skips them on purpose, recorded in target/ci/history.tsv)" >&2
    return 2
  fi
  return 0
}
apply_milestone_env || exit 2
# ci_profile_init ARGS: CI_PROFILE (O2b, G2-fix-c) from KARAT_CI_PROFILE (`dev` or `ciopt`), default `ciopt` if ARGS =
# `full` and `dev` otherwise. KARAT_CI_PROFILE is removed from the env so that only the oracle vs Karat part of
# stage_difftest gets it (self-check, e2e-karat and other stages stay as before). Status 2 if the value is unknown.
# Tested by scripts/ci-parallel-test.sh case 10.
ci_profile_init() {
  CI_PROFILE="${KARAT_CI_PROFILE:-}"
  unset KARAT_CI_PROFILE
  if [ -z "$CI_PROFILE" ]; then
    if [ "$1" = full ]; then CI_PROFILE=ciopt; else CI_PROFILE=dev; fi
  fi
  case "$CI_PROFILE" in dev | ciopt) return 0 ;; esac
  echo "ci: KARAT_CI_PROFILE='$CI_PROFILE' is unknown (dev, ciopt)" >&2
  return 2
}
ci_profile_init "$*" || exit 2
# check_roundtrip_base (G1B-5 review G1, K-M5-23; S3b): ROUNDTRIP_SCHEMA_BASE (scripts/roundtrip.sh: the comparison DB
# for the `bench migrate` schema) is not passed on silently to the stage difftest. The default without the env = the
# oracle site DB after the same suite (H-C5, G1 decision docs/m5/handoff-wave1.md section 6); `pristine` lets oracle DDL
# through that Karat does not make (S2 R3b). Any value from the env is refused (status 2) unless
# KARAT_CI_ALLOW_ROUNDTRIP_SCHEMA_BASE=1 (an emergency knob by decision of ORCH/the gate), which stage_difftest records
# as `difftest:roundtrip-base` in history.tsv; an empty value is dropped. Tested by scripts/ci-parallel-test.sh case 9.
check_roundtrip_base() {
  if [ -z "${ROUNDTRIP_SCHEMA_BASE:-}" ]; then
    unset ROUNDTRIP_SCHEMA_BASE
    return 0
  fi
  if [ "${KARAT_CI_ALLOW_ROUNDTRIP_SCHEMA_BASE:-0}" != 1 ]; then
    echo "ci: ROUNDTRIP_SCHEMA_BASE=${ROUNDTRIP_SCHEMA_BASE} is refused (G1B-5: the default comparison DB of the roundtrip" \
      "schema = the oracle DB after the suite, H-C5; KARAT_CI_ALLOW_ROUNDTRIP_SCHEMA_BASE=1 is the emergency knob," \
      "recorded in target/ci/history.tsv)" >&2
    return 2
  fi
  export ROUNDTRIP_SCHEMA_BASE
  return 0
}
check_roundtrip_base || exit 2
# roundtrip_base_history: a roundtrip schema base that is not the default (only with the permission of
# check_roundtrip_base) is always recorded as `difftest:roundtrip-base` in history.tsv before scripts/roundtrip.sh
# (stage_difftest).
roundtrip_base_history() {
  [ -z "${ROUNDTRIP_SCHEMA_BASE:-}" ] ||
    history_line difftest:roundtrip-base "$ROUNDTRIP_SCHEMA_BASE (KARAT_CI_ALLOW_ROUNDTRIP_SCHEMA_BASE=1, G1B-5)"
}
# Property test of filters (M2-D15, `karat-difftest --property N`): the number of valid cases for the self-check (oracle
# vs oracle) and oracle vs Karat; 0 turns it off. It runs in the same karat-difftest process right after the DB restore,
# before the scenarios. Its gate follows MILESTONE (property = acceptance M2): as long as the gate is M1 a Karat failure
# is only reported, a self-check failure always fails the stage.
PROPERTY_SELF_CASES="${KARAT_PROPERTY_SELF_CASES:-200}"
PROPERTY_CASES="${KARAT_PROPERTY_CASES:-1000}"
# O8 (M5-D4, S3b): the heavy DB tests `<crate>:<test target>` moved from the stage rust to the background stage rust-db
# (paired with difftest) because the stage rust took longer than e2e-oracle in G1 (167-206 vs +-113-122 s,
# docs/m5/handoff-s03b.md). They are only deferred if their background step is part of this run (CI_HEAVY_DEFER).
# karat-cli:admin (S22, admin_db backup + restore +-47 s) is included since G4 (K-M5-61 f): in the M5 rehearsal
# 20261219T155714Z the stage rust took 370 s vs e2e-oracle in the background 322 s, rust-db in the background 210 s vs
# difftest +-2,700 s. O11 (S4 M6): all DB tests > 5 s according to the log of the stage rust of 22 Dec 2026.
# heavy_test_plan refuses a target that is no longer in the workspace; other DB tests over 5 s are reported as
# `rust:slow-tests` (ci-stats.py slow-tests). CI_HEAVY_CLI_TESTS (S17 M6): the longest tests, in the step rust-cli that
# runs concurrently with rust-db, so that no lane is longer than the self-check (docs/m6/ci.md section 9). The two steps
# use different KARAT_TEST_SITES DBs; any other DB that a test creates must be named after that DB.
CI_HEAVY_DB_TESTS="karat-db:schema_db karat-cli:scheduler_two_procs karat-cli:backup_restore karat-cli:admin
karat-cli:doctor_acceptance4 karat-cli:m6s07_newsite_db karat-cli:m6s07_install_db karat-cli:m6s07_install_app_db
karat-cli:m6s10_migrate_db karat-meta:m6s05_create_table_db karat-meta:m6s05_pack_form_db
karat-http:perm_two_appstate karat-http:customize_two_appstate karat-desk:g4fixu_user_save_side_writes_db
karat-desk:g3fixu_run_doc_method_db karat-desk:boot_db karat-desk:sidebar_db karat-perm:perm_db karat-perm:perm_write_db
karat-auth:auth_db karat-desk:m6s09_nested_db app_min:m6s06_app_min karat-doc:m6s09_doctype_db karat-doc:m6s09_dnr_ps_db
karat-http:customize_two_appstate_perm karat-desk:m6s13_query_report_db karat-doc:m6s15_workflow_db
karat-doc:m6k2_limits_db karat-email:m6s12_queue_db karat-desk:m6s12_account_db karat-difftest:dbdiff_db
karat-desk:m6s09_savedocs_docinfo karat-doc:m6s09_customize_guard_db karat-cli:m6s14_print_import_db"
CI_HEAVY_CLI_TESTS="karat-cli:release karat-cli:m6s16_apps_db karat-cli:m6s17_setup_wizard_db app_min:m6s16_app_min"
# Tests whose jobs run in place (KARAT_JOBS_BACKEND=inline), so that they leave no jobs in a Redis queue that
# has no worker. Both also pass without that value (23 Dec 2026). Not for all tests:
# karat-cli:g4fixj_backup_job skips itself with that value.
CI_INLINE_TESTS="karat-cli:release karat-cli:m6s16_apps_db"
# Start point of the rust-cli tests in a run that has `build`: `bundle` = after the build of the binary with the bundle
# is done, so that the memory peaks do not coincide; `early` = at once.
RUST_CLI_START="${KARAT_CI_RUST_CLI_START:-bundle}"
case "$RUST_CLI_START" in bundle | early) ;; *) echo "ci: KARAT_CI_RUST_CLI_START=$RUST_CLI_START: bundle or early" >&2; exit 2 ;; esac
# The heavy test steps that are part of this run; the tests of other steps stay in the stage rust.
CI_HEAVY_DEFER=
for s in "${stages[@]}"; do case "$s" in rust-db | rust-cli) CI_HEAVY_DEFER+=" $s" ;; esac; done

if [ -n "$(git status --porcelain)" ] && [ "${CI_ALLOW_DIRTY:-0}" != 1 ]; then
  echo "ci: the working tree is not clean; commit first or set CI_ALLOW_DIRTY=1" >&2
  git status --short >&2
  exit 2
fi

# --- Guards at the start of a run (S4 M6) -----------------------------------------------------------------------------
# without_lock COMMAND...: runs a command without inheriting the fd of ci-full.lock (background processes that may live
# longer than the run, e.g. the slot holder of res-lock.sh; interfaces.md 13).
without_lock() {
  if [ -n "${full_lock_fd:-}" ]; then "$@" {full_lock_fd}>&-; else "$@"; fi
}
# drop_full_lock: closes the lock fd in a background subshell (a function, no exec) that is not a stage.
drop_full_lock() { [ -z "${full_lock_fd:-}" ] || exec {full_lock_fd}>&-; }
# take_full_lock MODE: `full` holds target/locks/ci-full.lock exclusively until this process ends (M6-D28): during that
# time commit-own.sh refuses commits. `nightly` holds it shared, so commits are still allowed but `full` cannot start. A
# lock held by another process is waited for at most 120 seconds.
take_full_lock() {
  local f=target/locks/ci-full.lock opt=-x
  [ "$1" = full ] || opt=-s
  mkdir -p target/locks
  exec {full_lock_fd}<>"$f"
  if ! flock -n "$opt" "$full_lock_fd"; then
    echo "ci: $f is held ($(head -c 200 "$f" 2>/dev/null)); waiting at most ${CI_FULL_LOCK_WAIT:-120} seconds" >&2
    if ! flock -w "${CI_FULL_LOCK_WAIT:-120}" "$opt" "$full_lock_fd"; then
      echo "ci: lock $f not acquired: another ci.sh full or a commit is running (M6-D28)" >&2
      return 2
    fi
  fi
  [ "$1" != full ] || printf '%s %s %s\n' "$stamp" "$$" "$(date +%Y-%m-%dT%H:%M:%S%z)" >"$f"
}
# disk_guard hard|soft: free space on `/` and `/home` >= DISK_MIN_GB (M6-D24). For a run that has `scaffold`, `/home`
# must also hold the release target of its project (SCAFFOLD_TARGET_GB) and what the run writes before that lane
# (CI_RUN_HOME_GB), so that m6-acceptance5.sh does not refuse in the last step. Hard (`full`, `nightly`): status 2; soft
# (fast stages, pre-push hook): a warning with the condition of `full`.
disk_guard() {
  local m free need bad=
  for m in / /home; do
    need=$DISK_MIN_GB
    if [ "$m" = /home ] && { [ "$1" = soft ] || [[ " ${stages[*]} " = *" scaffold "* ]]; }; then
      need=$((need + SCAFFOLD_TARGET_GB + CI_RUN_HOME_GB))
    fi
    free="$(df -BG --output=avail "$m" | tail -n 1 | tr -dc '0-9')"
    [ "${free:-0}" -ge "$need" ] || bad+="${bad:+, }$m ${free:-?} of $need GB"
  done
  [ -n "$bad" ] || return 0
  if [ "$1" = hard ]; then
    echo "ci: not enough free disk space (M6-D24): $bad" >&2
    return 2
  fi
  echo "ci: WARNING: not enough free disk space (M6-D24): $bad; ci.sh full will refuse to start" >&2
}
# port_holder PORT: the holder of a port for the error message (process name and pid, or Docker container).
port_holder() {
  local out
  out="$(ss -Hltnp "sport = :$1" 2>/dev/null | sed -n 's/.*users:((\(.*\)))$/\1/p' | tr -d '"' | sort -u | tr '\n' ' ')"
  [ -n "$out" ] || out="$(docker ps --filter "publish=$1" --format 'container {{.Names}}' 2>/dev/null | tr '\n' ' ')"
  out="${out% }"
  echo "${out:-not visible, maybe a process of another user}"
}
# require_port PORT STEP: the port must be free right before STEP (K-M6-12: 20094 is used in turn by backup-rt and
# scenarios-oe in the OE-2 lane).
require_port() {
  port_in_use "$1" || return 0
  echo "FAILED: port $1 for $2 is in use by $(port_holder "$1")" >&2
  return 1
}
# port_listening PORT: there is a listener on any address, including the gateway of the oracle network (SMTP sink).
port_listening() {
  [ -n "$(ss -Hltn "sport = :$1" 2>/dev/null)" ] || port_in_use "$1"
}
# check_ci_ports: all CI ports (M6-D6) are free before the first stage; otherwise a list of the ports in use and status
# 2.
CI_PORTS="8021 8022 8023 $(seq -s ' ' 20080 20097)"
check_ci_ports() {
  local p used=
  for p in $CI_PORTS; do
    if port_listening "$p"; then used+="${used:+; }$p $(port_holder "$p")"; fi
  done
  [ -n "$used" ] || return 0
  echo "ci: CI ports already in use (M6-D6): $used" >&2
  return 2
}
# hold_slots: reserves the slot `oe` twice and `release` once for the whole run (plan 2.2 item 1). The slots are tied to
# the heartbeat $logdir/slot.heartbeat, which mem_sampler touches, so they are released by themselves in <= 15 minutes if
# ci.sh dies without a trap.
slot_tokens=()
hold_slots() {
  local spec tok
  for spec in oe:oe1 oe:oe2 release:build; do
    if ! tok="$(without_lock scripts/res-lock.sh hold "${spec%%:*}" --label "ci-$stamp-${spec#*:}" \
      --heartbeat-file "$PWD/$logdir/slot.heartbeat")"; then
      echo "ci: slot ${spec%%:*} not acquired (scripts/res-lock.sh status)" >&2
      return 2
    fi
    slot_tokens+=("$tok")
  done
  export CI_OE1_TOKEN="${slot_tokens[0]}" CI_OE2_TOKEN="${slot_tokens[1]}"
}
# release_slots: takes down a CI OE that was left behind (its lane was killed before it could run `down`), then releases
# the slots.
release_slots() {
  local n tok
  [ ${#slot_tokens[@]} -gt 0 ] || return 0
  for n in 1 2; do
    [ ! -d "target/oe/ci$n" ] || SANDBOX_STAGE="ci$n" scripts/oracle-sandbox.sh down --drop ||
      echo "ci: WARNING: OE ci$n could not be taken down; SANDBOX_STAGE=ci$n scripts/oracle-sandbox.sh down --drop" >&2
  done
  for tok in "${slot_tokens[@]}"; do scripts/res-lock.sh release "$tok" >/dev/null || true; done
  slot_tokens=()
}
# mem_sampler PID: as long as process PID lives, touches the slot heartbeat every 10 s and writes
# `<epoch> <MiB> <running stages> <MiB free on /home>` to $logdir/mem.tsv (running stages = the content of
# $logdir/groups, start_group).
mem_sampler() {
  local mib home
  drop_full_lock
  while kill -0 "$1" 2>/dev/null; do
    touch "$logdir/slot.heartbeat"
    mib="$(awk '/^MemAvailable:/ { print int($2 / 1024) }' "${CI_MEMINFO:-/proc/meminfo}")"
    home="$(df -BM --output=avail /home | tail -n 1 | tr -dc '0-9')"
    printf '%s\t%s\t%s\t%s\n' "$(date +%s)" "$mib" \
      "$(cat "$logdir"/groups/* 2>/dev/null | sort -u | tr '\n' ' ' || true)" "$home" \
      >>"$logdir/mem.tsv"
    sleep "${CI_MEM_POLL:-10}"
  done
}
# mem_history: the minimum MemAvailable of the run and per stage into history.tsv. The limit of 1,536 MiB = the G1
# condition (plan 2.2 item 4); what is below it is marked, the decision belongs to the gate.
mem_history() {
  local name min n
  [ -s "$logdir/mem.tsv" ] || { history_line mem:run "no samples"; return 0; }
  while IFS=$'\t' read -r name min n; do
    history_line "mem:$name" "min $min MiB of $n samples$([ "$min" -ge 1536 ] || echo ', BELOW 1536 MiB')"
  done < <(awk -F'\t' '
    function add(k) { if (!(k in m) || $2 + 0 < m[k]) m[k] = $2 + 0; c[k]++ }
    { add("run"); k = split($3, a, " "); for (i = 1; i <= k; i++) add(a[i]) }
    END { for (k in m) printf "%s\t%d\t%d\n", k, m[k], c[k] }' "$logdir/mem.tsv" | sort)
}
# run_watchdog LIMIT PID: guard of the whole run (M6-D4), in its own process group. After LIMIT seconds: the marker
# $logdir/run.time-limit (stages that have not started are not run any more, run_expired) and every running stage is
# marked time-limit and then killed (TERM, CI_KILL_GRACE, KILL), except `oracle-final`. ci.sh itself keeps running so
# that the live oracle is restored and the total row is written; if it is still not done after CI_RUN_GRACE seconds,
# ci.sh is stopped (the TERM trap releases the window and the slots).
run_watchdog() {
  local limit="$1" main="$2" sig f name i
  drop_full_lock
  for ((i = 0; i < limit; i++)); do
    sleep 1
    kill -0 "$main" 2>/dev/null || return 0
  done
  : >"$logdir/run.time-limit"
  echo "ci: FAILED time-limit: the run exceeded ${limit}s; the running stages are killed"
  for sig in TERM KILL; do
    for f in "$logdir"/groups/*; do
      [ -e "$f" ] || continue
      name="$(cat "$f" 2>/dev/null || true)"
      case "$name" in '' | oracle-final) continue ;; esac
      : >"$logdir/$name.time-limit"
      kill -"$sig" -- "-${f##*/}" 2>/dev/null || true
    done
    [ "$sig" = KILL ] || sleep "${CI_KILL_GRACE:-10}"
  done
  sleep "${CI_RUN_GRACE:-1800}"
  echo "ci: the run is not finished ${CI_RUN_GRACE:-1800}s after the time limit; ci.sh is stopped"
  kill -TERM "$main"
}
run_expired() { [ -e "$logdir/run.time-limit" ]; }

stamp="$(date -u +%Y%m%dT%H%M%SZ)"
CI_HIST_PREFIX=
[ "$CI_NIGHTLY" = 0 ] || CI_HIST_PREFIX=nightly:
# The lock before `rev` is read: after this HEAD does not move during `full` (M6-D28).
if [ "$*" = full ] || [ "$CI_NIGHTLY" = 1 ]; then
  take_full_lock "$1" || exit 2
  disk_guard hard || exit 2
  check_ci_ports || exit 2
else
  disk_guard soft
fi
rev="$(git rev-parse --short HEAD)"
[ -n "$(git status --porcelain)" ] && rev="$rev-dirty"

# Disk guard (M4-D24): target/ is pruned only by ORCH at a gate (CI_PRUNE=1), because prune-target.sh deletes
# target/debug/incremental without the cargo lock while another agent may be building. Otherwise the free space is only
# reported.
if [ "${CI_PRUNE:-0}" = 1 ]; then
  scripts/prune-target.sh || true
else
  mkdir -p target
  free_gb="$(df -BG --output=avail target | tail -1 | tr -dc '0-9')"
  [ "${free_gb:-0}" -ge 8 ] ||
    echo "ci: WARNING: target/ has ${free_gb} GB of free disk space (< 8 GB, M4-D24, K-M6-5); prune at a gate: CI_PRUNE=1" >&2
fi
logdir="target/ci/$stamp"
mkdir -p "$logdir/groups"
# O1 (S2): a restore_oracle/restore_karat_db that falls back to a full import writes
# `restore:fallback<TAB>db<TAB>reason` to this file; it is copied to history.tsv at the end of the run
# (restore_history).
export KARAT_RESTORE_LOG="$PWD/$logdir/restore.tsv"
# The gate milestone and the stages of this run in history.tsv (S18): the closing stamp of a milestone must be matchable
# with its gate, not only with the result per stage.
printf '%s\t%s\t%s\t%s\t%s\n' "$stamp" "$rev" "${CI_HIST_PREFIX}gate" "$MILESTONE ${stages[*]}" - >>target/ci/history.tsv

# ci_db_test_env STAGE: env of the Redis and DB integration tests of the stages rust, rust-db and rust-cli (split from
# stage_rust by S3b, same content): KARAT_SITES, KARAT_TEST_REDIS, the DB karat_citest restored from the snapshot, and
# KARAT_TEST_SITES. Skipped DB tests are recorded as `<STAGE>:db-tests skipped (<reason>)` in history.tsv and fail a
# full run at a gate >= M4.
ci_db_test_env() {
  local stage="$1"
  # DB integration tests use the dev site if it exists (make karat-env); without it those tests are skipped.
  [ -d var/sites ] && export KARAT_SITES="$PWD/var/sites"
  # The Redis integration tests (random prefix `karat_test_<pid>_<n>|`, deleted afterwards) use Karat's Redis. Without
  # Redis (e.g. no Docker) those tests are skipped with a message, not failed.
  if ensure_karat_redis; then
    export KARAT_TEST_REDIS="$KARAT_REDIS_URL"
  else
    echo "WARNING: Karat's Redis is not running; the Redis integration tests are skipped"
  fi
  # The DB integration tests (`crates/*/tests/*_db.rs`, oracle goldens that read the snapshot DB) use a DB of their own
  # that is restored from the snapshot in every run, separate from karat_dev and karat_difftest. Before M2 was closed
  # KARAT_TEST_SITES was not set here, so those tests were skipped silently. These tests write sessions and Activity Log
  # (auth_db), so difftest must not use their DB at the same time.
  local ci_db="${KARAT_CI_DB:-karat_citest}" ci_sites="${KARAT_CI_SITES_DIR:-var/sites-citest}" why=
  [ "${KARAT_CI_DB_TESTS:-1}" = 1 ] || why="KARAT_CI_DB_TESTS=${KARAT_CI_DB_TESTS}"
  [ -n "$why" ] || [ -n "${KARAT_TEST_REDIS:-}" ] || why="Karat's Redis is not running"
  [ -n "$why" ] || oracle_running || why="the oracle's MariaDB is not running"
  if [ -z "$why" ]; then
    restore_karat_db "$ci_db" "$ci_sites"
    export KARAT_TEST_SITES="$PWD/$ci_sites"
    # The backup/restore round trip test (S21, karat-cli tests/backup_restore.rs:round_trip_db) needs a MariaDB root
    # login to create the target DB like bench `_new_site`/`setup_database`; without it that test is skipped silently
    # (G3).
    export KARAT_TEST_DB_ROOT_PASSWORD="$ORACLE_DB_ROOT_PASSWORD"
  else
    echo "WARNING: the DB integration tests are skipped ($why)"
    # Review G4 C-2: skipping the DB tests (including two_process.rs, acceptance 2) is no longer only a warning in the
    # log. At a gate >= M4 a `full` run (the stage oracle starts the oracle and Karat's Redis) fails; the fast stages
    # (pre-push hook) and KARAT_CI_ALLOW_NO_DB_TESTS=1 only record it in history.tsv.
    history_line "$stage:db-tests" "skipped ($why)"
    if [ "$(milestone_num)" -ge 4 ] && [ "${CI_FULL:-0}" = 1 ] && [ "${KARAT_CI_ALLOW_NO_DB_TESTS:-0}" != 1 ]; then
      echo "FAILED: the DB integration tests are required in a full run at gate $MILESTONE ($why)" >&2
      return 1
    fi
  fi
  return 0
}
# heavy_test_plan: the `cargo test` plan of the stages rust, rust-db and rust-cli from `cargo metadata --no-deps` (O8
# M5-D4, S3b). Lines:
#   heavy <step> <crate>:<target>     the tests CI_HEAVY_DB_TESTS (rust-db) and CI_HEAVY_CLI_TESTS (rust-cli) in the
#   workspace; tests <target>...                 all other integration test targets, for the stage rust.
# A heavy test that is not in the workspace, or is written twice in the two lists = the plan fails (S4 M6: a stale list
# must not be silent). All calls stay `--workspace`, so the dependency features are the same as in
# `cargo test --workspace` (no recompilation). The plan fails (status 1) if the selection per target is no longer
# equivalent to the default coverage of `cargo test`: another target with the same name as a heavy test, a target with
# `test = false`, or an example/bench with `test = true`. Tested by scripts/ci-parallel-test.sh case 9.
heavy_test_plan() {
  local meta
  meta="$(cargo metadata --no-deps --format-version 1)" || return 1
  python3 -I -c '
import json, sys
want = {}
heavy, tests, bad = [], [], []
for arg in sys.argv[1:]:
    step, _, names = arg.partition("=")
    for e in names.split():
        c, _, t = e.partition(":")
        own = want.setdefault(t, {})
        if c in own:
            bad.append(e + " (twice in the list of heavy tests)")
        elif set(own.values()) - {step}:
            bad.append(e + " (same name as a test of another step)")
        own[c] = step
meta = json.load(sys.stdin)
for p in sorted(meta["packages"], key=lambda p: p["name"]):
    for t in p["targets"]:
        kind, name, tested = t["kind"], t["name"], t.get("test", True)
        where = "%s:%s" % (p["name"], name)
        if "test" in kind:
            if name not in want:
                if name not in tests:
                    tests.append(name)
            elif p["name"] in want[name]:
                heavy.append((want[name][p["name"]], where))
            else:
                bad.append(where + " (same name as a heavy DB test)")
        elif "custom-build" in kind:
            continue
        elif "example" in kind or "bench" in kind:
            if tested:
                bad.append(where + " (example/bench test = true)")
        elif not tested:
            bad.append(where + " (test = false)")
for t in sorted(want):
    for c, step in sorted(want[t].items()):
        if (step, "%s:%s" % (c, t)) not in heavy:
            bad.append("%s:%s (in the test list of %s but not in the workspace)" % (c, t, step))
if bad:
    sys.exit("heavy_test_plan: the selection per target is not equivalent to cargo test --workspace: " + ", ".join(bad))
for h in heavy:
    print("heavy %s %s" % h)
print("tests " + " ".join(tests))
' "rust-db=$CI_HEAVY_DB_TESTS" "rust-cli=$CI_HEAVY_CLI_TESTS" <<<"$meta"
}
# heavy_cargo_test <crate>:<test>...: runs heavy tests; those in CI_INLINE_TESTS with KARAT_JOBS_BACKEND=inline.
heavy_cargo_test() {
  local item redis=() inline=() rc=0
  for item in "$@"; do
    case " $CI_INLINE_TESTS " in
      *" $item "*) inline+=(--test "${item#*:}") ;;
      *) redis+=(--test "${item#*:}") ;;
    esac
  done
  [ ${#redis[@]} -eq 0 ] ||
    env -u KARAT_ORACLE_WINDOW cargo test --no-fail-fast --workspace "${redis[@]}" </dev/null || rc=1
  [ ${#inline[@]} -eq 0 ] ||
    env -u KARAT_ORACLE_WINDOW KARAT_JOBS_BACKEND=inline cargo test --no-fail-fast --workspace "${inline[@]}" </dev/null || rc=1
  return "$rc"
}
# rust_cargo_test: all workspace tests in the stage rust (without the window token, see stage_rust), except the heavy
# tests whose background step is part of this run (CI_HEAVY_DEFER); heavy_stage runs those.
rust_cargo_test() {
  local plan kind step item here=() later= targs=() rc=0
  plan="$(heavy_test_plan)" || { echo "FAILED: no plan of the heavy DB tests (heavy_test_plan)" >&2; return 1; }
  while read -r kind step item; do
    [ "$kind" = heavy ] || continue
    case "$CI_HEAVY_DEFER " in
      *" $step "*) later+=" $step=$item" ;;
      *) here+=("$item") ;;
    esac
  done <<<"$plan"
  for item in $(sed -n 's/^tests //p' <<<"$plan"); do targs+=(--test "$item"); done
  env -u KARAT_ORACLE_WINDOW cargo test --no-fail-fast --workspace --lib --bins "${targs[@]}" || rc=1
  [ ${#here[@]} -eq 0 ] || heavy_cargo_test "${here[@]}" || rc=1
  env -u KARAT_ORACLE_WINDOW cargo test --workspace --doc || rc=1
  if [ -n "$later" ]; then
    echo "heavy DB tests deferred to a background step (O8):$later"
    history_line rust:heavy-tests "deferred:$later"
  fi
  return "$rc"
}
# desk_bundle_guard: the feature `desk-bundle` (embedded Desk assets) must not be active without being asked for in any
# workspace crate (plan M6 3.2 S4): dev and CI builds would carry the bundle in every compilation (NFR-6).
desk_bundle_guard() {
  local out bad
  out="$(cargo tree --workspace -e features --prefix none -f '{p} [{f}]')" || { echo "FAILED: cargo tree" >&2; return 1; }
  bad="$(grep -E '^karat.*desk-bundle' <<<"$out" | sort -u || true)"
  if [ -n "$bad" ]; then
    printf 'FAILED: desk-bundle is active as a default feature:\n%s\n' "$bad" >&2
    return 1
  fi
  echo "desk-bundle is not a default feature ($(grep -c '^karat' <<<"$out") workspace crate lines checked)"
}
# run_checks COMMAND...: light checks that do not depend on each other, concurrently; the output is printed in the order
# of the arguments. All of them run to the end; one that fails = status 1.
run_checks() {
  local d i=0 c pids=() rc=0
  d="$(mktemp -d)"
  for c in "$@"; do
    bash -c "$c" </dev/null >"$d/$i" 2>&1 &
    pids+=("$!")
    i=$((i + 1))
  done
  i=0
  for c in "$@"; do
    if wait "${pids[$i]}"; then echo "--- $c: ok"; else echo "--- $c: FAILED"; rc=1; fi
    cat "$d/$i"
    i=$((i + 1))
  done
  rm -rf "$d"
  return "$rc"
}
stage_rust() {
  ci_db_test_env rust
  cargo fmt --check
  desk_bundle_guard
  cargo clippy --workspace --all-targets -- -D warnings
  # Stub registry gate (K8, errata E-15): crates/karat-cli/tests/stub_registry.rs fails if a row of
  # docs/stubs.md has a milestone <= the gate in its column "Dihapus di". The default is the same as MILESTONE.
  export KARAT_STUB_GATE="${KARAT_STUB_GATE:-$MILESTONE}"
  echo "stub registry gate: KARAT_STUB_GATE=$KARAT_STUB_GATE${KARAT_STUB_REPORT:+ (KARAT_STUB_REPORT=1: rules 7-9 report only)}"
  # G1 M5: the Rust tests do not carry the oracle window token. `ci.sh full` runs inside a window (KARAT_ORACLE_WINDOW
  # is exported by oracle_window_begin), but the tests of the live oracle guard (e.g. dbdiff_db.rs
  # `reset_schema_aware_rebuild_and_mutation`: `reset_db` on a DB that is not `karat_*` must be NOT-RUN) assume a
  # process outside a window; the DB tests only use karat_citest, so the authority of the window is not needed here. O8
  # (S3b): heavy DB tests are deferred to rust-db and rust-cli if those steps are part of this run (rust_cargo_test,
  # heavy_test_plan).
  rust_cargo_test
  # Validation of the scenario schema only; the comparison with a server is in the stage difftest.
  cargo run -q -p karat-difftest -- --check scenarios
  # The matrix scenarios scenarios/read/filter/ must equal the generator output (docs/m2/plan.md S10).
  cargo run -q -p karat-difftest -- gen --check
  # Drift test of the Python `mimetypes` table of the oracle (S11 `scripts/gen-mimetypes.sh`, K-W3-7): only reads the
  # oracle backend container; without the oracle it is skipped with a warning, like the DB integration tests.
  if oracle_running; then
    scripts/gen-mimetypes.sh --check
  else
    echo "WARNING: the mimetypes drift test is skipped (the oracle is not running)"
  fi
  # Checks without oracle, Karat, DB or Playwright, concurrently (S4 M6): the ci.sh runner (K-G2-10, O10) and the
  # e2e-karat summary (review G1 B-7); the asset copy decision of karat-env.sh (G2-fix-c); the E2E target guard
  # (K-M5-20); the report tools; the negative tests of the M4, M5 and M6 document checkers (fake documents must be
  # rejected); the evidence scripts demo, app and migrate.
  run_checks scripts/ci-parallel-test.sh scripts/ci-e2e-report-test.sh "scripts/karat-env.sh --self-test" \
    "node e2e/scripts/target-kind-selftest.ts" "python3 -I scripts/report/ci-stats.py --self-test" \
    "python3 -I scripts/report/loc.py --self-test" scripts/report/test-cost.sh "scripts/check-m4-docs.sh --self-test" \
    "scripts/check-m5-docs.sh --self-test" "scripts/check-m6-docs.sh --self-test" "scripts/demo-parity.sh --self-test" \
    "scripts/appcycle.sh --self-test" "scripts/migrate-parity.sh --self-test"
  # R0B-3: the division of the `oracle: oe` scenarios over the OE lanes, in every run (the result is checked again at
  # the end of `full`).
  schedule_oe plan
  # M4 closing documents (M4-D23 b): the repo documents with the mode given by the line "Status dokumen" of
  # docs/m4/report.md (draft: blanks "diisi S18b" are only counted; pre-stamp: only stamp blanks may remain; final: no
  # blanks). The result is recorded in history.tsv.
  if [ "$(milestone_num)" -ge 4 ]; then
    local docs_out
    docs_out="$(scripts/check-m4-docs.sh 2>&1)" || { printf '%s\n' "$docs_out"; history_line rust:m4-docs FAILED; return 1; }
    printf '%s\n' "$docs_out"
    history_line rust:m4-docs "$(printf '%s\n' "$docs_out" | tail -n 1)"
  fi
  # M5 closing documents (M5-D23 a, M5-D3; S24): the repo documents. As long as docs/m5/report.md does not exist (G4
  # rehearsal) the checker runs in mode skeleton (`--final` and S26b reject it); after that the mode comes from the line
  # "Status dokumen" of the report (draft, pre-stamp, final; final matches the three stamps of the closing runs with
  # history.tsv, budget 55 minutes K-M5-60). History row: `rust:check-m5-docs <mode>, ...`.
  if [ "$(milestone_num)" -ge 5 ]; then
    local m5_out
    m5_out="$(scripts/check-m5-docs.sh 2>&1)" || {
      printf '%s\n' "$m5_out"
      history_line rust:check-m5-docs FAILED
      return 1
    }
    printf '%s\n' "$m5_out"
    history_line rust:check-m5-docs "$(printf '%s\n' "$m5_out" | tail -n 1 | sed 's/^check-m5-docs: mode //')"
  fi
  # M6 closing documents (S4; plan M6 section 11): mode skeleton until docs/m6/laporan.md exists (S22a, K-M6-12).
  local m6_out
  m6_out="$(scripts/check-m6-docs.sh 2>&1)" || {
    printf '%s\n' "$m6_out"
    history_line rust:check-m6-docs FAILED
    return 1
  }
  printf '%s\n' "$m6_out"
  history_line rust:check-m6-docs "$(printf '%s\n' "$m6_out" | tail -n 1 | sed 's/^check-m6-docs: mode //')"
  cargo build -q -p karat-cli
  # Smoke: karat serve answers ping and then stops cleanly on SIGTERM. The site is chosen from Host
  # (FR-SITE-2), so the ping uses the site karat.localhost from var/sites; without var/sites (before
  # make karat-env) it only checks that the server answers HTTP.
  local port="${KARAT_CI_SMOKE_PORT:-18021}" host=karat.localhost smoke_sites="${KARAT_CI_SMOKE_SITES:-var/sites}"
  KARAT_BIND="127.0.0.1:$port" KARAT_SITES="$smoke_sites" target/debug/karat serve &
  local pid=$!
  local body expect
  local curl_retry=(--retry 30 --retry-delay 1 --retry-connrefused --retry-all-errors)
  if [ -f "$smoke_sites/$host/site_config.json" ]; then
    expect='{"message":"pong"}'
    body="$(curl -fsS "${curl_retry[@]}" -H "Host: $host" "http://127.0.0.1:$port/api/method/ping")" ||
      { kill "$pid"; return 1; }
  else
    expect='HTTP 404'
    body="$(curl -sS "${curl_retry[@]}" -o /dev/null -w 'HTTP %{http_code}' -H "Host: $host" \
      "http://127.0.0.1:$port/api/method/ping")" || { kill "$pid"; return 1; }
  fi
  kill -TERM "$pid"
  wait "$pid"
  echo "ping: $body"
  test "$body" = "$expect"
  # O11: DB tests > 5 s that are not listed as heavy tests yet (a report, does not decide the result).
  local slow
  slow="$(python3 -I scripts/report/ci-stats.py slow-tests --log "$logdir/rust.log" \
    --list "$CI_HEAVY_DB_TESTS $CI_HEAVY_CLI_TESTS" || true)"
  [ -z "$slow" ] || history_line rust:slow-tests "$slow"
  # Acceptance 3 (S20, scheduler_two_procs) prints the line `acceptance:3` in the log of this stage, unless that test is
  # deferred to the stage rust-db (O8, S3b), which then records it from its own log.
  case "$CI_HEAVY_DEFER " in
    *" rust-db "*) ;;
    *) ACCEPTANCE_ONLY=3 acceptance_history karat "" gated "$logdir/rust.log" ;;
  esac
}
# heavy_stage STEP: the heavy DB tests of STEP (heavy_test_plan). It runs at the same time as difftest and other lanes,
# so those tests must use their own DB, ports and Redis prefix (not karat_dev/karat_difftest, 8021-8023). Compilation
# runs with `nice` and CARGO_BUILD_JOBS default 4 so that it does not take CPU from difftest, for the other heavy test
# steps of this run at the same time: a step that starts later compiles nothing and does not hold the build lock. The
# tests themselves run without nice (acceptance 3 is time-based) and do not hold that lock. No heavy tests in HEAD: ok
# with a note.
heavy_stage() {
  local stage="$1" plan kind step item heavy=() targs=()
  plan="$(heavy_test_plan)" || { echo "FAILED: no plan of the heavy DB tests (heavy_test_plan)" >&2; return 1; }
  while read -r kind step item; do
    [ "$kind" = heavy ] || continue
    [ "$step" != "$stage" ] || heavy+=("$item")
    case " $stage$CI_HEAVY_DEFER " in *" $step "*) targs+=(--test "${item#*:}") ;; esac
  done <<<"$plan"
  if [ ${#heavy[@]} -eq 0 ]; then
    echo "$stage: no heavy DB tests in the workspace"
    history_line "$stage:tests" "none in HEAD"
    return 0
  fi
  ci_db_test_env "$stage"
  export KARAT_STUB_GATE="${KARAT_STUB_GATE:-$MILESTONE}"
  CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-4}" nice -n 10 cargo test -q --workspace "${targs[@]}" --no-run </dev/null
  heavy_cargo_test "${heavy[@]}"
  history_line "$stage:tests" "${heavy[*]}"
}
# Background stage O8 (M5-D4, S3b): CI_HEAVY_DB_TESTS, paired with difftest (pair_of). The DB test env is the same as in
# the stage rust (the DB karat_citest is restored again; the stage rust is done before the difftest pair starts).
# Acceptance 3 (S20, scheduler_two_procs) is recorded from the log of this stage.
stage_rust-db() {
  heavy_stage rust-db
  ACCEPTANCE_ONLY=3 acceptance_history karat "" gated "$logdir/rust-db.log"
}
# Background step CI_HEAVY_CLI_TESTS (S17 M6), concurrently with rust-db. Its own DB and site directory, because
# app_min:m6s16_app_min writes to the KARAT_TEST_SITES DB, and other tests name their temporary DBs after that DB.
stage_rust-cli() {
  local KARAT_CI_DB="${KARAT_CI_DB:-karat_citest}_m6cli" KARAT_CI_SITES_DIR="${KARAT_CI_SITES_DIR:-var/sites-citest}-m6cli"
  local t0=$SECONDS
  if [ "$RUST_CLI_START" = bundle ] && [ "${CI_BUILD_LANE:-0}" = 1 ]; then
    until [ -e "$logdir/desk-bundle.rc" ] || [ -e "$logdir/build.done" ]; do sleep 1; done
  fi
  history_line rust-cli:start "$RUST_CLI_START" "$((SECONDS - t0))s"
  heavy_stage rust-cli
}
# Background stage O8 (M5-D4, S22): acceptance 5 (scripts/acceptance5.sh --ci), paired with difftest (pair_of). The
# binaries karat-cli and karat-difftest are built by prepare_pair (KARAT_NO_BUILD=1); the OE `ci2`, ports 20094-20097
# and DB karat_citest_a5{k,o,b} are cleaned up by that script itself (also leftovers of an interrupted run). The row
# `acceptance:5` is recorded from the log of this stage.
stage_backup-rt() {
  local rc=0
  require_port 20094 backup-rt
  # A full run already holds the OE-2 slot (hold_slots); without the token that script would wait for a slot that is
  # never released.
  SANDBOX_SLOT_TOKEN="${CI_OE2_TOKEN:-}" KARAT_NO_BUILD=1 A5_LOG_DIR="$logdir/a5" scripts/acceptance5.sh --ci </dev/null || rc=$?
  ACCEPTANCE_ONLY=5 acceptance_history karat "" gated "$logdir/backup-rt.log"
  return "$rc"
}

stage_audit() {
  command -v cargo-deny >/dev/null || { echo "cargo-deny is not installed: cargo install --locked cargo-deny"; return 1; }
  command -v cargo-audit >/dev/null || { echo "cargo-audit is not installed: cargo install --locked cargo-audit"; return 1; }
  cargo deny check
  cargo audit
}

stage_oracle() {
  make oracle-up
  make redis-up
}
# Specs must pass on the oracle, so all specs (including @M4) are gated (M4-D3). The wording of acceptance 1 is proven
# with KT Submittable (series KTS-, M4-D4 c); the globalSetup counter guard is off (CI=1) because this stage runs in a
# window and the oracle is restored afterwards (stage_difftest or oracle-final). From `full`: the oracle is restored
# first, so that the result does not depend on data of agents.
stage_e2e-oracle() {
  if [ "${CI_FULL:-0}" = 1 ]; then
    restore_oracle
  fi
  local rc=0 json
  json="$(cd "$logdir" && pwd)/e2e-oracle.json"
  E2E_JSON_REPORT="$json" E2E_SUBMITTABLE="KT Submittable" CI=1 make e2e TARGET=oracle || rc=$?
  acceptance_history oracle "$json" gated
  return "$rc"
}
# acceptance_history TARGET REPORT MODE [LOG...]: `acceptance:<n>` rows of history.tsv from a Playwright JSON report and
# the `acceptance:<n>` lines in LOG (scripts/report/ci-stats.py acceptance, map scripts/ci-acceptance-map.tsv). Report
# data, does not decide the result of the stage (the specs and tests are gated themselves). ACCEPTANCE_ONLY="3" limits
# the acceptance numbers (stage rust: 3; backup-rt S22: 5).
acceptance_history() {
  local target="$1" report="$2" mode="$3" args=() n res metric
  shift 3
  [ -f scripts/ci-acceptance-map.tsv ] || return 0
  # G4A-5 (review G4, K-M5-77): a gated Karat JSON report that is named but does not exist or is empty at a gate >= M5
  # is not a silent "no rows" (only log-based callers give an empty REPORT: the stages rust, rust-db, backup-rt).
  if [ "$target" = karat ] && [ "$mode" = gated ] && [ -n "$report" ] && [ ! -s "$report" ] &&
    [ "$(milestone_num)" -ge 5 ]; then
    history_line acceptance:karat "FAILED Playwright JSON report missing or empty"
    return 1
  fi
  [ -s "$report" ] && args+=(--report "$report" --target "$target" --mode "$mode")
  for l in "$@"; do args+=(--log "$l"); done
  for n in ${ACCEPTANCE_ONLY:-}; do args+=(--only "$n"); done
  [ ${#args[@]} -gt 0 ] || return 0
  python3 -I scripts/report/ci-stats.py acceptance --map scripts/ci-acceptance-map.tsv "${args[@]}" |
    while IFS=$'\t' read -r n res metric; do
      history_line "$n" "$res $metric"
    done || true
}
# Scenarios must pass against the oracle (self-check) and are used to judge Karat (oracle vs Karat).
# The self-check restores the oracle and prepares the pristine DB first (DIFFTEST_RESTORE=all): scenarios with
# `isolation: reset` (H8) run in order with a reset; without a restore their result is NOT-RUN (failed).
stage_difftest-self() {
  # K-M5-74: midnight guard when the self-check starts (must be rerun = status 75).
  local mg=0
  midnight_guard self-check || mg=$?
  [ "$mg" = 0 ] || return "$([ "$mg" = 3 ] && echo 75 || echo 1)"
  DIFFTEST_RESTORE=all scripts/difftest.sh --without-oe --self-check --property "$PROPERTY_SELF_CASES" ||
    { cache_oracle_hint self-check "$logdir/difftest-self.log"; return 1; }
}
# cache_oracle_hint PART LOG: a PART that failed because of oracle_cache_step in scripts/difftest.sh gets the cause and
# the way to recover (M6 S3: an oracle gunicorn worker that lost its Redis cache subscriber does not recover by itself).
cache_oracle_hint() {
  grep -qa '^FAILED: oracle worker cache cleaner' "$2" || return 0
  echo "FAILED: $1 did not run: the oracle worker cache cleaner failed (see the 'oracle-cache:' messages above). If a" \
    "worker has no subscriber, the redis-cache of the live oracle died or restarted and that worker keeps a stale cache." \
    "Repeating the run does not help: restart the oracle gunicorn in a gate window" \
    "(docs/difftest.md 'Redis cache yang restart')." >&2
  history_line cleaner:oracle-cache "FAILED $1 (did the oracle redis-cache die? restart its gunicorn in a gate window)"
}
# history_line NAME RESULT [DURATION]: an extra row in target/ci/history.tsv for a part of a stage (parallel test, round
# trip, M4 report, time of a stage part).
history_line() { printf '%s\t%s\t%s\t%s\t%s\n' "$stamp" "$rev" "${CI_HIST_PREFIX:-}$1" "$2" "${3:--}" >>target/ci/history.tsv; }
# summary_get FILE KEY: the value of the line `key<TAB>value` (the DIFFTEST_SUMMARY_OUT summary and m4-report.txt of
# e2e-karat).
summary_get() { awk -F'\t' -v k="$2" '$1 == k { print $2; exit }' "$1" 2>/dev/null || true; }
# ci_now: the clock of the midnight guard (epoch seconds); the tests replace this function (scripts/ci-parallel-test.sh
# case 12).
ci_now() { date +%s; }
# midnight_guard PART (K-M5-74; review G4 G4E-3, G4E-5): midnight guard in the refuse-to-start form. PART is `full`
# (start of `ci.sh full`), `self-check`, or `oracle-vs-karat` (when that part starts). The projection and the decision
# come from `scripts/report/ci-stats.py midnight` (history.tsv, gate MILESTONE). Status 0 passes (row
# `guard:midnight ok ...`), 3 must be rerun (message MUST-BE-RERUN, row `guard:midnight must be rerun ...`, marker
# $logdir/must-be-rerun), 1 the projection could not be computed or the value of KARAT_CI_MIDNIGHT_GUARD is unknown.
# KARAT_CI_MIDNIGHT_GUARD=off (development only): no check, the row `guard:midnight override ...` and the marker
# $logdir/override-midnight (the row `total` of the run becomes `invalid`). Tested by scripts/ci-parallel-test.sh
# case 12.
midnight_guard() {
  local part="$1" out rc=0 why
  case "${KARAT_CI_MIDNIGHT_GUARD:-on}" in
    on) ;;
    off)
      history_line guard:midnight "override $part (KARAT_CI_MIDNIGHT_GUARD=off; run not valid for the gate)"
      : >"$logdir/override-midnight"
      echo "ci: WARNING: midnight guard $part turned off (KARAT_CI_MIDNIGHT_GUARD=off): run not valid for the gate" >&2
      return 0
      ;;
    *)
      echo "ci: KARAT_CI_MIDNIGHT_GUARD='${KARAT_CI_MIDNIGHT_GUARD}' is unknown (on, off)" >&2
      return 1
      ;;
  esac
  out="$(python3 -I scripts/report/ci-stats.py midnight --history target/ci/history.tsv --part "$part" \
    --now "$(ci_now)" --milestone "$MILESTONE")" || rc=$?
  why="$(cut -f3 <<<"$out")"
  case "$rc" in
    0)
      echo "ci: midnight guard passed: $why"
      history_line guard:midnight "ok $why"
      ;;
    3)
      echo "MUST-BE-RERUN: midnight guard (K-M5-74): $why" >&2
      history_line guard:midnight "must be rerun $why"
      : >"$logdir/must-be-rerun"
      return 3
      ;;
    *)
      echo "FAILED: the midnight guard could not compute the projection of $part (rc=$rc)" >&2
      return 1
      ;;
  esac
}
# oracle_cache_override STAGE... (K-M5-82 c): DIFFTEST_ORACLE_CACHE_CLEAR=0 makes oracle_cache_step of
# scripts/difftest.sh skip the oracle worker cache cleaner K-M5-74 (G4-B) before the self-check and oracle vs Karat. If
# the run has the stage difftest or difftest-self (the only users of that env), the override is recorded in the row
# `cleaner:oracle-cache override ...` and the marker $logdir/override-oracle-cache, so that the row `total` of the run
# becomes `invalid` (pattern of KARAT_CI_MIDNIGHT_GUARD=off; check-m5-docs.sh --final requires `total ok`). Tested by
# scripts/ci-parallel-test.sh case 13.
oracle_cache_override() {
  local s
  [ "${DIFFTEST_ORACLE_CACHE_CLEAR:-1}" = 0 ] || return 0
  for s in "$@"; do
    case "$s" in
      difftest | difftest-self)
        history_line cleaner:oracle-cache \
          "override DIFFTEST_ORACLE_CACHE_CLEAR=0 (oracle worker cache cleaner K-M5-74 skipped; run not valid for the gate)"
        : >"$logdir/override-oracle-cache"
        echo "ci: WARNING: DIFFTEST_ORACLE_CACHE_CLEAR=0: oracle worker cache cleaner skipped: run not valid for the gate" >&2
        return 0
        ;;
    esac
  done
}
# difftest_bin ARG...: karat-difftest from HEAD (built by difftest.sh or here). A failed build is checked explicitly:
# callers use it in a `||` context (finalize_oracle), where `set -e` is off, so before, a failed build
# was ignored and the old binary ran (note of review G1 section 6, B8; tested by scripts/ci-parallel-test.sh).
difftest_bin() {
  cargo build -q -p karat-difftest || { echo "ci: building karat-difftest failed" >&2; return 1; }
  target/debug/karat-difftest "$@"
}

# Last steps of every oracle window (M4-D4 a): restore the DB snapshot and the site files (restore_oracle), then
#  1. the newest fixtures/verify-v<n>.sql: the row "TOTAL DIFF" = 0;
#  2. the oracle counters (tabSeries, Document Naming Rule counters, autoincrement sequences; `karat-difftest counters`)
#     equal the pristine DB built from the same snapshot (ensure_pristine_db);
#  3. the oracle site files = fixtures/files-v4.sha256 (verify_files; without that file: a site without files).
# The marker $logdir/oracle-restored is written after restore_oracle succeeds (read by the stage loop).
finalize_oracle() {
  local rc=0 db sql out pristine base
  restore_oracle
  : >"$logdir/oracle-restored"
  db="$(oracle_db_name)"
  _check_db_name "$db"
  sql="$(ls fixtures/verify-v*.sql | sort -V | tail -n 1)"
  out="$(_mariadb_root -N "$db" <"$sql")" || { echo "FAILED: $sql could not be run" >&2; return 1; }
  printf '%s\n' "$out" | awk -F'\t' '$4 != "ok" { print "  DIFF: " $0 }'
  if printf '%s\n' "$out" | grep -qx $'TOTAL DIFF\t0\t0\tok'; then
    echo "verify oracle: $sql TOTAL DIFF 0"
  else
    echo "FAILED: verify oracle $sql: $(printf '%s\n' "$out" | grep '^TOTAL DIFF')" >&2
    rc=1
  fi
  pristine="${DIFFTEST_PRISTINE_DB:-karat_pristine}"
  ensure_pristine_db "$pristine"
  base="$logdir/counters-snapshot.tsv"
  difftest_bin counters --oracle-db "mysql://root:${ORACLE_DB_ROOT_PASSWORD}@127.0.0.1:${ORACLE_DB_PORT}/$pristine" \
    --out "$base" || rc=1
  difftest_bin counters --oracle-db "mysql://root:${ORACLE_DB_ROOT_PASSWORD}@127.0.0.1:${ORACLE_DB_PORT}/$db" \
    --compare "$base" || rc=1
  verify_files oracle || rc=1
  # O1 (S2, docs/m5/ci.md 7.2): checksum and schema fingerprint of the oracle DB = the pristine DB, and the pristine DB
  # = the manifest fixtures/pristine-v<n>.sums (pristine_manifest_file; empty if the manifest is for another snapshot,
  # e.g. before G1 v5).
  local manifest margs=()
  manifest="$(pristine_manifest_file 2>/dev/null || true)"
  [ -n "$manifest" ] && margs=(--manifest "$manifest")
  difftest_bin reset-db --admin-db "mysql://root:${ORACLE_DB_ROOT_PASSWORD}@127.0.0.1:${ORACLE_DB_PORT}" \
    --target "$db" --pristine "$pristine" --verify-only "${margs[@]}" || rc=1
  # M5-D5 k: the dirty marker `<lock>.dirty` (written by oracle_window_begin) is only removed if all final steps pass;
  # otherwise users of the shared lock are refused until the next window restores the oracle.
  if [ "$rc" = 0 ] && declare -F oracle_dirty_clear >/dev/null; then
    oracle_dirty_clear || rc=1
  fi
  return "$rc"
}
stage_oracle-final() { finalize_oracle; }
# The stage difftest (docs/m3/plan.md S4). Since the M3 gate:
#  1. restore_oracle + ensure_pristine_db, 2. self-check, 3. restore the oracle and the Karat DB again, 4. oracle vs
#     Karat
#  + full dbdiff, 5. parallel tests P1-P4 on oracle and Karat (P1 gated), 6. Karat is stopped (difftest.sh),
#  7. round trip test of the DB karat_difftest. Before M3: steps 1-4 without the full dbdiff. Since M4 (M4-D4 a): 8. the
#     final steps of the window (finalize_oracle), and the oracle vs Karat summary (DIFFTEST_SUMMARY_OUT: scenarios
#     above the gate, D-4 rows H5, 5xx H11, duration per directory) goes into history.tsv.
# timing_history FILE PART: W7 rows from DIFFTEST_TIMING_OUT of scripts/difftest.sh
# (`<step><TAB><seconds><TAB><method>`): `difftest:<step>` with the restore method (reset/fallback/full) and its
# duration, marked with the part of the run (self-check, oracle-vs-karat). Tested by scripts/ci-parallel-test.sh case 8.
timing_history() {
  local f="$1" part="$2" step secs how
  [ -s "$f" ] || return 0
  while IFS=$'\t' read -r step secs how; do
    [ -n "$step" ] || continue
    history_line "difftest:$step" "${how:--} $part" "${secs}s"
  done <"$f"
}
# jobs_history SUM PART: the W7 row `difftest:jobs-wait` from the jobs_* keys of the karat-difftest summary.
jobs_history() {
  local sum="$1" part="$2"
  [ -s "$sum" ] || return 0
  [ -n "$(summary_get "$sum" jobs_wait_count)" ] || return 0
  history_line difftest:jobs-wait \
    "$part $(summary_get "$sum" jobs_wait_count) wait, memo $(summary_get "$sum" jobs_memo_hits), old probe $(summary_get "$sum" jobs_fallback_reads)" \
    "$(summary_get "$sum" jobs_wait_seconds)s"
  # W4 (S2): the DIFFTEST_MYISAM mode of the run (`gate` by default since S9: differences are gated in the scenario
  # dbdiff; `report`: the way back dbdiff::compare_report) and the differences in non-transactional tables that are only
  # reported (handoff-wave2 section 9 item 6, G2-fix-c: this used to print "report" always, even in gate mode). A
  # summary without the key myisam_mode = `?`.
  if [ -n "$(summary_get "$sum" myisam_report_lines)" ]; then
    local myisam_mode
    myisam_mode="$(summary_get "$sum" myisam_mode)"
    history_line difftest:myisam \
      "${myisam_mode:-?} $part $(summary_get "$sum" myisam_report_scenarios) scenarios, $(summary_get "$sum" myisam_report_lines) report lines"
  fi
  # Breakdown of the other harness time (W7): reset, END_PAUSE, full dbdiff, property (seconds), and the O5 log barrier
  # (`log_barrier=<n>x/<seconds>s/<failed>failed`, only if the summary has log_barrier_* keys; G3-fix-h 3ca8ca3,
  # K-M5-61 e). Report data, does not decide the stage result.
  [ -n "$(summary_get "$sum" reset_count)" ] || return 0
  local barrier=""
  [ -z "$(summary_get "$sum" log_barrier_count)" ] ||
    barrier=" log_barrier=$(summary_get "$sum" log_barrier_count)x/$(summary_get "$sum" log_barrier_seconds)s/$(summary_get "$sum" log_barrier_failures)failed"
  # K-M5-73 b (G4-fix-h): opt-in isolation of the full dbdiff, only if the summary has its keys.
  [ -z "$(summary_get "$sum" full_dbdiff_isolations)" ] ||
    barrier="$barrier isolation=$(summary_get "$sum" full_dbdiff_isolations)x/$(summary_get "$sum" full_dbdiff_isolation_seconds)s/$(summary_get "$sum" full_dbdiff_isolation_failures)failed"
  history_line difftest:breakdown \
    "$part reset=$(summary_get "$sum" reset_count)x/$(summary_get "$sum" reset_seconds)s end_pause=$(summary_get "$sum" end_pause_seconds)s full_dbdiff=$(summary_get "$sum" full_dbdiff_seconds)s property=$(summary_get "$sum" property_seconds)s$barrier"
}
# sides_history SUM: the row `difftest:sides <concurrent|serial> <n> steps concurrent` from the keys sides_mode and
# concurrent_steps of the oracle vs Karat summary (O4, S3b), marked if DIFFTEST_SERIAL_SIDES comes from the env (the way
# back of O4). Report data, does not decide the stage result. Tested by scripts/ci-parallel-test.sh case 9.
sides_history() {
  local sum="$1" mode
  [ -s "$sum" ] || return 0
  mode="$(summary_get "$sum" sides_mode)"
  [ -n "$mode" ] || return 0
  history_line difftest:sides \
    "$mode $(summary_get "$sum" concurrent_steps) steps concurrent${DIFFTEST_SERIAL_SIDES:+ (DIFFTEST_SERIAL_SIDES=$DIFFTEST_SERIAL_SIDES)}"
}
# ciopt_history RC WAIT [LOG]: the row `difftest:profile` (O2b, G2-fix-c). ciopt: `ciopt <ok|FAILED> wait <n>s` with
# duration = build seconds from the line `ciopt: ... in <n>s` of the build log (`-` if it failed); wait = seconds after
# the self-check ends until the build ends (the critical path cost). dev: just `dev`. Tested by
# scripts/ci-parallel-test.sh case 10.
ciopt_history() {
  local rc="$1" waited="$2" log="${3:-}" secs
  if [ "$CI_PROFILE" != ciopt ]; then
    history_line difftest:profile dev
    return 0
  fi
  secs="$(sed -n 's/^ciopt: .* in \([0-9][0-9]*\)s$/\1/p' "$log" 2>/dev/null | tail -n 1)"
  history_line difftest:profile "ciopt $([ "$rc" = 0 ] && echo ok || echo FAILED) wait ${waited}s" "${secs:+${secs}s}"
}
stage_difftest() {
  local rc=0 t0 sum="$logdir/difftest-summary.tsv" res prof_pid= prof_rc=0 wait_t0 mg=0
  # --without-oe: `oracle: oe` scenarios run in the OE lanes (R0B-3, oe_lane_names), not against the live oracle. O9 (S4
  # M6): CI_SELF_OE=1 = the self-check runs in the background step `self-check` (OE-1), so this stage goes straight to
  # oracle vs Karat. Otherwise (the difftest stage alone, KARAT_CI_SELF_ON_LIVE=1) the self-check runs here, against the
  # live oracle. K-M5-74: midnight guard when the self-check starts, before the ciopt build (must be rerun = the stage
  # stops, status 75).
  if [ "${CI_SELF_OE:-0}" = 0 ]; then
    midnight_guard self-check || mg=$?
    if [ "$mg" != 0 ]; then
      history_line difftest:self-check "$([ "$mg" = 3 ] && echo 'must be rerun' || echo FAILED) (midnight guard)"
      return "$([ "$mg" = 3 ] && echo 75 || echo 1)"
    fi
  fi
  ensure_karat_redis
  # O2b (G2-fix-c): the ciopt binary is built in the background step `build` if that is part of this run (O10),
  # otherwise here, concurrently with the self-check (the self-check does not use Karat); this stage's process group
  # stops it too if ci.sh exits.
  if [ "$CI_PROFILE" = ciopt ] && [ "${CI_BUILD_LANE:-0}" = 0 ]; then
    scripts/difftest.sh --ciopt-build >"$logdir/ciopt-build.log" 2>&1 &
    prof_pid=$!
    echo "difftest: building profile ciopt in the background (pid $prof_pid, log $logdir/ciopt-build.log)"
  fi
  local off0
  if [ "${CI_SELF_OE:-0}" = 0 ]; then
    t0=$SECONDS
    off0=$((SECONDS - ${ci_t0:-0}))
    DIFFTEST_RESTORE=all DIFFTEST_SUMMARY_OUT="$logdir/difftest-self-summary.tsv" \
      DIFFTEST_TIMING_OUT="$logdir/difftest-self-timing.tsv" \
      scripts/difftest.sh --without-oe --self-check --property "$PROPERTY_SELF_CASES" ||
      { rc=1; cache_oracle_hint self-check "$logdir/difftest.log"; }
    self_check_history "$rc" "$t0" "$off0" ""
  fi
  wait_t0=$SECONDS
  if [ "$CI_PROFILE" = ciopt ]; then
    if [ -n "$prof_pid" ]; then wait "$prof_pid" || prof_rc=$?; else ciopt_lane_wait || prof_rc=$?; fi
    if [ "$prof_rc" != 0 ]; then
      echo "FAILED: build of profile ciopt (rc=$prof_rc); oracle vs Karat refuses a stale binary" >&2
      tail -n 30 "$logdir/ciopt-build.log" >&2 || true
      rc=1
    fi
  fi
  ciopt_history "$prof_rc" "$((SECONDS - wait_t0))" "$logdir/ciopt-build.log"
  # K-M5-74: midnight guard when oracle vs Karat starts.
  midnight_guard oracle-vs-karat || mg=$?
  if [ "$mg" != 0 ]; then
    history_line difftest:oracle-vs-karat "$([ "$mg" = 3 ] && echo 'must be rerun' || echo FAILED) (midnight guard)"
    # A self-check or ciopt build that already failed stays FAILED (status 1), not hidden by `must be rerun`.
    return "$([ "$mg" = 3 ] && [ "$rc" = 0 ] && echo 75 || echo 1)"
  fi
  t0=$SECONDS
  off0=$((SECONDS - ${ci_t0:-0}))
  res=ok
  if [ "$(milestone_num)" -ge 3 ]; then
    local par="$logdir/parallel.tsv" r
    : >"$par"
    KARAT_CI_PROFILE="$CI_PROFILE" DIFFTEST_RESTORE=all DIFFTEST_FULL_DBDIFF=1 DIFFTEST_PARALLEL="p1 p2 p3 p4" \
      DIFFTEST_PARALLEL_OUT="$par" DIFFTEST_SUMMARY_OUT="$sum" DIFFTEST_TIMING_OUT="$logdir/difftest-timing.tsv" \
      scripts/difftest.sh --without-oe --milestone "$MILESTONE" --property "$PROPERTY_CASES" ||
      { rc=1; res=FAILED; cache_oracle_hint "oracle vs Karat" "$logdir/difftest.log"; }
    history_line difftest:oracle-vs-karat "$res" "$((SECONDS - t0))s"
    history_line difftest:offset "oracle-vs-karat start $off0 end $((SECONDS - ${ci_t0:-0}))"
    timing_history "$logdir/difftest-timing.tsv" oracle-vs-karat
    jobs_history "$sum" oracle-vs-karat
    sides_history "$sum"
    while IFS=$'\t' read -r v t r; do
      history_line "difftest:parallel-$v-$t" "$([ "$r" = PASSED ] && echo ok || echo FAILED)"
    done <"$par"
    t0=$SECONDS
    roundtrip_base_history
    if ROUNDTRIP_LOG_DIR="$logdir/roundtrip" scripts/roundtrip.sh "${DIFFTEST_DB:-karat_difftest}"; then
      history_line difftest:roundtrip ok "$((SECONDS - t0))s"
    else
      history_line difftest:roundtrip FAILED "$((SECONDS - t0))s"
      rc=1
    fi
  else
    KARAT_CI_PROFILE="$CI_PROFILE" DIFFTEST_SUMMARY_OUT="$sum" \
      scripts/difftest.sh --without-oe --milestone "$MILESTONE" --property "$PROPERTY_CASES" || { rc=1; res=FAILED; }
    history_line difftest:oracle-vs-karat "$res" "$((SECONDS - t0))s"
  fi
  difftest_history "$sum" "$logdir/difftest.log" || rc=1
  # A subshell outside a condition, so that `set -e` applies in finalize_oracle and restore_oracle (see run_stage).
  local frc
  t0=$SECONDS
  set +e
  ( set -euo pipefail; finalize_oracle )
  frc=$?
  set -e
  if [ "$frc" = 0 ]; then
    history_line difftest:oracle-final ok "$((SECONDS - t0))s"
  else
    history_line difftest:oracle-final FAILED "$((SECONDS - t0))s"
    rc=1
  fi
  return "$rc"
}
# d4_mode SUM LOG: `on` if D-4 log attribution (H5, `--karat-log`) is active in the oracle vs Karat run, otherwise
# `off`. The main source is the key `d4_mode` of the DIFFTEST_SUMMARY_OUT summary (if karat-difftest writes it); the
# fallback is the line `Karat log: <path> (D-4 attribution ...)` that karat-difftest prints when --karat-log is active
# (main.rs, Karat side only; the oracle self-check does not print it), read from the stage log LOG.
d4_mode() {
  local m
  m="$(summary_get "$1" d4_mode)"
  if [ -n "$m" ]; then
    echo "$m"
  elif [ -n "${2:-}" ] && grep -q '^Karat log: .*(D-4 attribution ' "$2" 2>/dev/null; then
    echo on
  else
    echo off
  fi
}
# difftest_history SUM [LOG]: history.tsv rows from the summary of the oracle vs Karat run (M4-D3, H5, H11). Status 1 if
# at gate >= M4 the summary is missing, the summary's gate is not this run's gate, or H5 is off (review G4 C-2: the mode
# in history.tsv used to be derived from the milestone number, so a run with DIFFTEST_KARAT_LOG=0 was still recorded as
# `strict 0 lines`). Tested by scripts/ci-parallel-test.sh case 7.
difftest_history() {
  local sum="$1" log="${2:-}" mode rc=0
  if [ ! -s "$sum" ]; then
    history_line difftest:summary "missing"
    [ "$(milestone_num)" -lt 4 ]
    return
  fi
  history_line difftest:above-gate \
    "$(summary_get "$sum" above_gate_passed)/$(summary_get "$sum" above_gate) passed (not gated)"
  if [ "$(milestone_num)" -ge 4 ] && [ "$(summary_get "$sum" gate)" != "$MILESTONE" ]; then
    echo "FAILED: the difftest summary has gate '$(summary_get "$sum" gate)', not $MILESTONE" >&2
    rc=1
  fi
  if [ "$(d4_mode "$sum" "$log")" = on ]; then
    mode="$([ "$(milestone_num)" -ge 4 ] && echo strict || echo report)"
    history_line difftest:d4-log "$mode $(summary_get "$sum" d4_lines) lines"
  elif [ "$(milestone_num)" -ge 4 ]; then
    echo "FAILED: D-4 log attribution (H5) is off in the oracle vs Karat run at gate $MILESTONE (review G4 C-2)" >&2
    history_line difftest:d4-log "FAILED H5 off"
    rc=1
  else
    history_line difftest:d4-log "off"
  fi
  local h5="501=$(summary_get "$sum" karat_501)"
  h5="$h5 karat-only=$(summary_get "$sum" karat_only_5xx) oracle-replicated=$(summary_get "$sum" mimic_5xx)"
  history_line difftest:5xx "$h5"
  return "$rc"
}
stage_e2e-karat() {
  # The summary comes from the log directory that e2e-karat.sh uses, and is deleted first so that an early exit does not
  # read the report of an old run (review G1 B-7; tested by scripts/ci-e2e-report-test.sh).
  local rc=0 rep="${E2E_KARAT_LOG_DIR:-target/e2e-karat}/m4-report.txt" json
  json="$(cd "$logdir" && pwd)/e2e-karat.json"
  rm -f "$rep" "$json"
  ensure_karat_redis
  E2E_JSON_REPORT="$json" E2E_SUBMITTABLE="KT Submittable" scripts/e2e-karat.sh || rc=$?
  # G4A-5 (review G4, K-M5-77): without the Karat JSON report there are no Karat side rows for acceptance 1, 2, 4 at
  # all. Below M5 this stays silent as before; a nonzero exit code of e2e-karat.sh is not overwritten.
  if [ ! -s "$json" ] && [ "$(milestone_num)" -ge 5 ]; then
    history_line e2e-karat:report "missing or empty"
    echo "FAILED: the e2e-karat JSON report is missing or empty (G4A-5, gate $MILESTONE)" >&2
    if [ "$rc" = 0 ]; then
      rc=1
    fi
  fi
  acceptance_history karat "$json" gated || rc=1
  # H9 (the summary is written by e2e-karat.sh and run-tagged.sh). The `@M4` report mode branch (`e2e-karat:m4`) was
  # removed in S18 and the `@M5` branch (`e2e-karat:m5`) in S26b (M5-D3): all specs are always gated. At gate >= M4 the
  # summary must exist and state that the specs are gated and H9 is strict; otherwise e2e-karat.sh or run-tagged.sh ran
  # with another milestone (the env was not inherited) and the stage fails.
  if [ -s "$rep" ]; then
    cp "$rep" "$logdir/e2e-karat-m4-report.txt"
    history_line e2e-karat:h9 "$(summary_get "$rep" h9_mode) $(summary_get "$rep" h9_issues) issues"
    if [ "$(milestone_num)" -ge 4 ]; then
      if [ "$(summary_get "$rep" mode)" != gated ]; then
        echo "FAILED: the e2e-karat summary has mode '$(summary_get "$rep" mode)', not gated (gate $MILESTONE)" >&2
        rc=1
      fi
      if [ "$(summary_get "$rep" h9_mode)" != strict ]; then
        echo "FAILED: the e2e-karat summary has H9 '$(summary_get "$rep" h9_mode)', not strict (gate $MILESTONE)" >&2
        rc=1
      fi
    fi
  else
    history_line e2e-karat:summary "missing"
    if [ "$(milestone_num)" -ge 4 ] && [ "$rc" = 0 ]; then
      echo "FAILED: e2e-karat.sh passed without an H9 summary (gate $MILESTONE)" >&2
      rc=1
    fi
  fi
  return "$rc"
}

# --- M6 lanes (S4) ----------------------------------------------------------------------------------------------------
# lane_empty STEP OWNER: a step body that is not filled in yet. report_stage records it as `empty`, not `ok`.
lane_empty() {
  echo "$1: EMPTY, nothing was tested (owner or reason: $2)"
  printf '%s\n' "$2" >"$logdir/$1.empty"
}
# lane_scripts STEP SCRIPT=OWNER...: run every M6 acceptance script that exists already with `--ci` (log in
# $logdir/<script name>, env M6_LOG_DIR); all of them run even if one fails. Scripts that do not exist yet are recorded;
# none at all = an empty step. The scripts print `acceptance-m6:<n><TAB><source><TAB><ok|FAILED><TAB><metric>` to
# stdout.
lane_scripts() {
  local step="$1" item f ran=0 rc=0 missing=
  shift
  for item in "$@"; do
    f="scripts/${item%%=*}"
    if [ ! -x "$f" ]; then
      missing+="${missing:+, }${item#*=} ${item%%=*}"
      continue
    fi
    ran=1
    echo "=== $step: $f --ci"
    KARAT_NO_BUILD=1 M6_LOG_DIR="$logdir/$(basename "$f" .sh)" "$f" --ci </dev/null || { echo "FAILED: $f"; rc=1; }
  done
  [ "$ran" = 1 ] || { lane_empty "$step" "$missing"; return 0; }
  [ -z "$missing" ] || { echo "$step: missing: $missing"; history_line "$step:missing" "$missing"; }
  return "$rc"
}
# oe_session N DB COMMAND...: run COMMAND with the Nth CI OE (1 = ports 20080-20082, 2 = 20095-20097) up on a new DB
# from the snapshot, with worker and socket.io, the env DIFFTEST_ORACLE_*/E2E_* from oracle-sandbox.sh, and a heartbeat
# every 60 s. The slot comes from CI_OE<N>_TOKEN (hold_slots); without it (the step is run on its own) serve takes a
# slot itself. OE_SERVE_ARGS = extra `serve` arguments (e.g. `--app-mount <dir>`). The OE is always taken down together
# with its DB; failing to take it down = failed. Do not call this in an `if`/`||` condition: `set -e` inside it does not
# apply there (see run_stage).
oe_session() {
  local n="$1" db="$2" http redis sio token sink
  shift 2
  case "$n" in
    1) http=20080 redis=20081 sio=20082 token="${CI_OE1_TOKEN:-}" sink=20083 ;;
    2) http=20095 redis=20096 sio=20097 token="${CI_OE2_TOKEN:-}" sink=20085 ;;
    *) echo "oe_session: unknown CI OE: $n" >&2; return 2 ;;
  esac
  (
    set -euo pipefail
    export SANDBOX_STAGE="ci$n" SANDBOX_DB="$db" SANDBOX_HTTP_PORT="$http" SANDBOX_REDIS_PORT="$redis" \
      SANDBOX_SOCKETIO_PORT="$sio" SANDBOX_KARAT_SITES="${KARAT_CI_SITES_DIR:-var/sites-citest}"
    [ -z "$token" ] || export SANDBOX_SLOT_TOKEN="$token"
    # The SMTP sink of difftest.sh in this OE. The `difftest` stage runs concurrently and uses 20084.
    export DIFFTEST_SINK_PORT="$sink"
    beat=
    trap 'st=$?; [ -z "$beat" ] || kill "$beat" 2>/dev/null || true
      scripts/oracle-sandbox.sh down --drop || { [ "$st" != 0 ] || st=1; }; exit "$st"' EXIT
    scripts/oracle-sandbox.sh down --drop
    # shellcheck disable=SC2086
    out="$(scripts/oracle-sandbox.sh serve ${OE_SERVE_ARGS:-})"
    eval "$out"
    # A `sleep` orphaned after the heartbeat is stopped must not hold ci-full.lock.
    (drop_full_lock; while sleep 60; do scripts/oracle-sandbox.sh heartbeat || exit 1; done) &
    beat=$!
    scripts/oracle-sandbox.sh worker
    out="$(scripts/oracle-sandbox.sh socketio)"
    eval "$out"
    "$@"
  )
}
# oe_verify DB WHEN: the latest fixtures/verify-v<n>.sql on the OE DB must give `TOTAL DIFF` 0.
oe_verify() {
  local sql out
  sql="$(ls fixtures/verify-v*.sql | sort -V | tail -n 1)"
  out="$(_mariadb_root -N "$1" <"$sql")"
  if grep -qx $'TOTAL DIFF\t0\t0\tok' <<<"$out"; then
    echo "verify OE $2: $sql TOTAL DIFF 0"
    return 0
  fi
  awk -F'\t' '$4 != "ok" { print "  DIFF: " $0 }' <<<"$out"
  echo "FAILED: verify OE $2 ($sql on $1)" >&2
  return 1
}
# oe_reset DB: return the OE DB to the pristine content and match it against its manifest (the same way as
# finalize_oracle).
oe_reset() {
  local pristine="${DIFFTEST_PRISTINE_DB:-karat_pristine}" manifest margs=()
  local admin="mysql://root:${ORACLE_DB_ROOT_PASSWORD}@127.0.0.1:${ORACLE_DB_PORT}"
  manifest="$(pristine_manifest_file 2>/dev/null || true)"
  [ -z "$manifest" ] || margs=(--manifest "$manifest")
  difftest_bin reset-db --admin-db "$admin" --target "$1" --pristine "$pristine" || return 1
  difftest_bin reset-db --admin-db "$admin" --target "$1" --pristine "$pristine" --verify-only "${margs[@]}"
}
# self_check_history RESULT START OFFSET SOURCE: the history.tsv row of the self-check (live or OE).
self_check_history() {
  history_line difftest:self-check "$([ "$1" = 0 ] && echo ok || echo FAILED)${4:+ $4}" "$((SECONDS - $2))s"
  history_line difftest:offset "self-check start $3 end $((SECONDS - ${ci_t0:-0}))"
  timing_history "$logdir/difftest-self-timing.tsv" self-check
  jobs_history "$logdir/difftest-self-summary.tsv" self-check
}
# oe_list: write the list of `oracle: oe` scenarios (`<name><TAB><fresh|->`, karat-difftest --list-oe) to
# $logdir/oe-list.tsv once per run. A broken scenario file = failed, not an empty list.
oe_list() {
  local f="$logdir/oe-list.tsv"
  [ ! -e "$f" ] || return 0
  difftest_bin --list-oe >"$f.$BASHPID" || { echo "FAILED: karat-difftest --list-oe" >&2; return 1; }
  mv "$f.$BASHPID" "$f"
}
# oe_lane_names LANE: the names of the scenarios in $logdir/oe-list.tsv that belong to LANE. Each lane judges for
# itself, so a scenario that matches two lanes (e.g. `site: fresh` in app/) is caught by schedule_oe plan.
OE_LANES="scenarios-oe app newsite-oe"
oe_lane_names() {
  case "$1" in
    app) awk -F'\t' '$1 ~ /^app\//{ print $1 }' "$logdir/oe-list.tsv" ;;
    newsite-oe) awk -F'\t' '$2 == "fresh" { print $1 }' "$logdir/oe-list.tsv" ;;
    scenarios-oe) awk -F'\t' '$1 !~ /^app\// && $2 != "fresh" { print $1 }' "$logdir/oe-list.tsv" ;;
    *) echo "oe_lane_names: unknown lane: $1" >&2; return 2 ;;
  esac
}
# oe_self_names: scenarios whose self-check runs in the scenarios-oe step, not in OE-1; one name per line. The order is
# descending: `--without` with no match is rejected, so a name that starts with another name of the list must come
# first. `--without` matches prefixes (`starts_with`, without_prefix, crates/karat-difftest/src/main.rs:1697). An
# ordinary scenario that is caught by this fails the stage and is named, and so does a list that is empty or unreadable.
# The list of all scenarios follows the rules of load_scenarios (main.rs:1535): *.yaml and *.yml in scenarios/ except
# property/ and write/dbdiff.yaml. A scenario name always equals its path (scenario.rs:789, checked in every run).
oe_self_names() {
  local names all hit
  oe_list || return 1
  names="$(oe_lane_names scenarios-oe)" || return 1
  if [ -z "$names" ]; then
    echo "FAILED: no scenarios for the step scenarios-oe in $logdir/oe-list.tsv" >&2
    return 1
  fi
  all="$(find scenarios \( -name '*.yaml' -o -name '*.yml' \) ! -path 'scenarios/property/*' \
    ! -path scenarios/write/dbdiff.yaml -printf '%P\n')" || return 1
  hit="$(awk -F'\t' 'FILENAME == ARGV[1] { lead[$0]; next } FILENAME == ARGV[2] { oe[$1]; next } { sub(/\.ya?ml$/, "") }
    !($0 in oe) { for (p in lead) if (index($0, p) == 1) print $0 " is left out by --without " p }' \
    <(printf '%s\n' "$names") "$logdir/oe-list.tsv" <(printf '%s\n' "$all"))" || return 1
  if [ -n "$hit" ]; then
    echo "FAILED: the OE-1 self-check loses scenarios that do not run in another OE lane:" >&2
    sed 's/^/  /' <<<"$hit" >&2
    return 1
  fi
  LC_ALL=C sort -r <<<"$names"
}
# schedule_oe plan|result (R0B-3): every `oracle: oe` scenario is in exactly one OE lane. `plan` (rust stage, every
# run) judges the split made by oe_lane_names and oe_self_names; `result` (end of a `full` run) judges the `ran` lines
# of the difftest summaries: lanes $logdir/<lane>-summary.tsv, self-check $logdir/{difftest,<lane>}-self-summary.tsv,
# live oracle $logdir/difftest-summary.tsv. A lane that has a share but no summary = failed.
schedule_oe() {
  local lane f rc=0 args=()
  oe_list || return 1
  if [ "$1" = plan ]; then oe_self_names >/dev/null || rc=1; fi
  for lane in $OE_LANES; do
    if [ "$1" = plan ]; then
      f="$logdir/oe-plan-$lane.tsv"
      oe_lane_names "$lane" | sed 's/^/ran\t/' >"$f"
      [ ! -s "$f" ] || args+=(--lane "$lane=$f")
    else
      f="$logdir/$lane-summary.tsv"
      if [ -n "$(oe_lane_names "$lane")" ] || [ -e "$f" ]; then args+=(--lane "$lane=$f"); fi
      [ ! -e "$logdir/$lane-self-summary.tsv" ] || args+=(--self "$logdir/$lane-self-summary.tsv")
    fi
  done
  if [ "$1" = result ]; then
    args+=(--self "$logdir/difftest-self-summary.tsv" --live "$logdir/difftest-summary.tsv")
    [ "${CI_SELF_OE:-0}" = 1 ] || args+=(--live "$logdir/difftest-self-summary.tsv")
  fi
  python3 -I scripts/report/ci-stats.py schedule-oe --list "$logdir/oe-list.tsv" "${args[@]}" || rc=1
  return "$rc"
}
# schedule_oe_history: the result of schedule_oe to history.tsv (`schedule-oe`); a violation fails the run.
schedule_oe_history() {
  local out rc=0
  out="$(schedule_oe result 2>&1)" || rc=$?
  printf '%s\n' "$out" >"$logdir/schedule-oe.log"
  if [ "$rc" = 0 ]; then
    history_line schedule-oe "$(tail -n 1 <<<"$out" | cut -f2,3 | tr '\t' ' ')"
    return 0
  fi
  echo "ci: FAILED schedule of the oracle: oe scenarios (R0B-3)"
  sed 's/^/    /' <<<"$out"
  history_line schedule-oe "FAILED $(tail -n 1 <<<"$out" | cut -f3)"
  failed=1 hard_failed=1
}
# Background step `self-check` (O9, U2 a; docs/adr/0009): oracle vs oracle scenarios in OE-1, concurrently with oracle
# vs Karat on the live oracle. Before and after it the OE DB must equal the fixture (oe_verify; the latter after
# oe_reset). The OE-1 DB has the fixture without the sample app, so `site: fresh` scenarios (M6-D11) and `app/*`
# (K-M6-70) are left out. The other `oracle: oe` scenarios are left out through arguments (stage_self-check), because
# this step is on the critical path of a `full` run. The newsite-oe, app and scenarios-oe lanes run their own
# self-check; schedule_oe fails the run if their results are missing.
self_check_oe() {
  local rc=0
  oe_verify "$SANDBOX_DB" before
  DIFFTEST_RESTORE=all DIFFTEST_SUMMARY_OUT="$logdir/difftest-self-summary.tsv" \
    DIFFTEST_TIMING_OUT="$logdir/difftest-self-timing.tsv" \
    scripts/difftest.sh --self-check --without-fresh --without app/ "$@" \
    --property "$PROPERTY_SELF_CASES" || rc=1
  oe_reset "$SANDBOX_DB"
  oe_verify "$SANDBOX_DB" after
  return "$rc"
}
stage_self-check() {
  local mg=0 rc n names args=() t0=$SECONDS off0=$((SECONDS - ${ci_t0:-0}))
  midnight_guard self-check || mg=$?
  if [ "$mg" != 0 ]; then
    history_line difftest:self-check "$([ "$mg" = 3 ] && echo 'must be rerun' || echo FAILED) (midnight guard)"
    return "$([ "$mg" = 3 ] && echo 75 || echo 1)"
  fi
  if [ "${CI_SELF_OE2:-0}" = 1 ]; then
    names="$(oe_self_names)" || {
      history_line difftest:self-check "FAILED (scenarios-oe list)"
      return 1
    }
    while read -r n; do args+=(--without "$n"); done <<<"$names"
    echo "self-check: $((${#args[@]} / 2)) oracle: oe scenarios run in the step scenarios-oe"
  fi
  set +e
  oe_session 1 karat_citest_m6oe self_check_oe "${args[@]}"
  rc=$?
  set -e
  self_check_history "$rc" "$t0" "$off0" oe
  return "$rc"
}
# The serial build lane (plan 2.2): first the ciopt binary for oracle vs Karat (stage_difftest waits for it through
# $logdir/ciopt.rc), then the Desk bundle, release, and scaffold. The `release` slot is already held by ci.sh full.
stage_build() {
  local rc=0
  if [ "$CI_PROFILE" = ciopt ]; then
    KARAT_CIOPT_JOBS="${KARAT_CIOPT_JOBS:-2}" scripts/difftest.sh --ciopt-build >"$logdir/ciopt-build.log" 2>&1 || rc=$?
    echo "$rc" >"$logdir/ciopt.rc.tmp"
    mv "$logdir/ciopt.rc.tmp" "$logdir/ciopt.rc"
    tail -n 30 "$logdir/ciopt-build.log"
  fi
  build_desk_bundle || rc=1
  return "$rc"
}
# build_desk_bundle: the release binary with Desk assets (scripts/probe/bundle.sh), after ciopt. Its result is in
# $logdir/desk-bundle.rc, which the steps that use it wait for through bundle_env.
build_desk_bundle() {
  local rc=0 t0=$SECONDS
  scripts/probe/bundle.sh >"$logdir/desk-bundle-build.log" 2>&1 || rc=$?
  echo "$rc" >"$logdir/desk-bundle.rc.tmp"
  mv "$logdir/desk-bundle.rc.tmp" "$logdir/desk-bundle.rc"
  tail -n 30 "$logdir/desk-bundle-build.log"
  if [ "$rc" = 0 ]; then
    history_line build:desk-bundle "ok binary $(sha256sum <target/desk-bundle/karat | cut -c1-12)" "$((SECONDS - t0))s"
  else
    history_line build:desk-bundle FAILED "$((SECONDS - t0))s"
  fi
  return "$rc"
}
# bundle_env: if the `build` step is part of this run, scripts/probe/bundle.sh waits for its result; otherwise it builds
# itself.
bundle_env() {
  [ "${CI_BUILD_LANE:-0}" = 0 ] || export M6_BUNDLE_RC="$PWD/$logdir/desk-bundle.rc"
}
# ciopt_lane_wait: wait for the ciopt result of the `build` step; a step that ended without a result (killed) = failed.
ciopt_lane_wait() {
  until [ -s "$logdir/ciopt.rc" ]; do
    if [ -e "$logdir/build.done" ] && [ ! -s "$logdir/ciopt.rc" ]; then
      echo "the build step ended without a ciopt result" >&2
      return 1
    fi
    sleep 1
  done
  return "$(cat "$logdir/ciopt.rc")"
}
# An acceptance script named in lane_scripts hooks itself up as soon as its file lands; until then it is recorded as
# missing. `app` (K-M6-63 a) uses OE-2, in order with the other users of OE-2 in its chain.
stage_newsite() { bundle_env; lane_scripts newsite m6-acceptance3.sh=S7b m6-acceptance1.sh=S17; }
# Both versions of the release test app are built here, not in prepare_pair: step preparation holds up the other lanes,
# and the build lane is serial anyway.
stage_release() { CARGO_BUILD_JOBS=2 scripts/m6-acceptance6.sh --build && lane_scripts release m6-acceptance6.sh=S18; }
stage_scaffold() { lane_scripts scaffold m6-acceptance5.sh=S20; }
# demo_bins: the three binaries of the `app` and `desk-demo-app` steps from HEAD, because their scripts use the binaries
# as they are. Skipped if prepare_pair already built them in this run, so that the step does not wait for the cargo
# build lock next to rust-db and rust-cli (K-M6-92 a).
demo_bins() { [ -e "$logdir/demo-bins" ] || cargo build -q -p karat-cli -p karat-difftest -p karat_demo; }
# DEMO_REPORT: $logdir/app.json (M6 acceptance map) and $logdir/app{,-self}-summary.tsv (schedule_oe) from
# demo-parity.sh.
stage_app() {
  demo_bins && SANDBOX_SLOT_TOKEN="${CI_OE2_TOKEN:-}" DEMO_REPORT="$PWD/$logdir/app" \
    lane_scripts app appcycle.sh=S16 demo-parity.sh=S19
}
# bundle_host STEP ARGUMENT...: scripts/probe/host.sh, then the row `STEP:binary <sha256>` of the binary really used.
bundle_host() {
  local rc=0 step="$1"
  shift
  M6_LOG_DIR="$logdir/$step-host" scripts/probe/host.sh "$@" || rc=$?
  history_line "$step:binary" "$(cut -c1-12 "$logdir/$step-host/binary.sha256" 2>/dev/null || echo missing)"
  return "$rc"
}
# newsite_spec STEP: SPEC = the setup wizard spec command, JSON report in $logdir/STEP.json (M6
# acceptance map). It has its own result directory: Playwright empties that when it starts, and the two lanes run
# concurrently.
newsite_spec() {
  make -s e2e/node_modules
  SPEC=(env E2E_SITE=fresh CI=1 E2E_COUNTER_GUARD=0 E2E_JSON_REPORT="$PWD/$logdir/$1.json"
    e2e/node_modules/.bin/playwright test --config e2e/playwright.config.ts --project desk
    --output "$PWD/$logdir/$1-playwright" desk-newsite)
}
# M6 acceptance 1, Karat side: the setup wizard spec on a site made by `karat new-site`, a bundled binary without var/.
stage_desk-newsite() {
  require_port 20091 desk-newsite
  bundle_env
  newsite_spec desk-newsite
  TARGET=karat bundle_host desk-newsite --port 20091 --new-site karat_citest_m6nd -- "${SPEC[@]}"
}
# The newsite-oe lane (M6 acceptance 1) in OE-2: `site: fresh` scenarios, the setup wizard spec on the OE, then the
# bundled binary against an OE with the fixture. The last one restores the snapshot to the OE DB, and comes at the very
# end because it waits for the `build` step.
NEWSITE_PRISTINE=karat_citest_fresh_pristine
# fresh_site DB: the content of the CI DB = a site made by `bench new-site` ($NEWSITE_PRISTINE). The fixture tables are
# dropped first because `reset-db` refuses to drop more than 40 tables.
fresh_site() {
  local drops
  case "$1" in karat_citest_m6*) ;; *) echo "fresh_site: refusing '$1'" >&2; return 2 ;; esac
  drops="$(_mariadb_root -N -B -e "SELECT CONCAT('DROP ', IF(TABLE_TYPE = 'SEQUENCE', 'SEQUENCE', 'TABLE'), ' \`$1\`.\`',
    TABLE_NAME, '\`;') FROM information_schema.TABLES WHERE TABLE_SCHEMA = '$1' AND TABLE_NAME NOT IN
    (SELECT TABLE_NAME FROM information_schema.TABLES WHERE TABLE_SCHEMA = '$NEWSITE_PRISTINE')")" || return 1
  [ -z "$drops" ] || _mariadb_root -e "SET lock_wait_timeout = 60; $drops" || return 1
  difftest_bin reset-db --admin-db "mysql://root:${ORACLE_DB_ROOT_PASSWORD}@127.0.0.1:${ORACLE_DB_PORT}" \
    --target "$1" --pristine "$NEWSITE_PRISTINE"
}
# clear_oe_cache: after the OE DB content is replaced from outside, drop its Redis (except the `rq:*` queues) and the
# gunicorn process cache.
clear_oe_cache() {
  docker exec "$(sed -n 's/^name=//p' "target/oe/$SANDBOX_STAGE/state")-redis" redis-cli -p "$SANDBOX_REDIS_PORT" EVAL \
    "for _, k in ipairs(redis.call('KEYS', '*')) do if string.sub(k, 1, 3) ~= 'rq:' then redis.call('UNLINK', k) end end" 0
  oracle/scripts/oracle_cache_clear.sh --target oe
}
# oe_snapshot DB: the OE DB content back to the snapshot with the fixture. Sleeping connections that hold table locks
# are cut first, and a DROP that is still blocked fails within 60 s (the lock_wait_timeout of that server is 86,400).
oe_snapshot() {
  case "$1" in karat_citest_m6*) ;; *) echo "oe_snapshot: refusing '$1'" >&2; return 2 ;; esac
  kill_idle_trx "$1"
  _mariadb_root -e "SET SESSION lock_wait_timeout = 60; DROP DATABASE IF EXISTS \`$1\`;
    CREATE DATABASE \`$1\` CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci;"
  import_dump "$1" fixtures/snapshot.sql.gz
}
# bundle_scenarios DIR: scenarios for the bundled binary: scenarios-bundle/ and the subset of scenarios/ that reads app
# files and assets. DEV-77 applies only without the app source, so the ToDo step is marked in this copy only, not in
# scenarios/.
bundle_scenarios() {
  rm -rf "$1"
  mkdir -p "$1"
  cp -r scenarios-bundle/. "$1/" || return 1
  (cd scenarios && tar -cf - read/meta/getdoctype_*.yaml www/assets.yaml read/lifecycle_unknown_method.yaml) |
    tar -xf - -C "$1" || return 1
  sed -i '/^  - name: ToDo$/a\    deviation: DEV-77' "$1"/read/meta/getdoctype_all_*.yaml
  [ "$(cat "$1"/read/meta/*.yaml | grep -c '^    deviation: DEV-77$')" = 1 ] ||
    { echo "bundle_scenarios: not exactly one ToDo step" >&2; return 1; }
}
newsite_oe() {
  local rc=0 sk="$logdir/newsite-oe-scenarios" fresh=(env DIFFTEST_SITE=fresh DIFFTEST_RESTORE=0 DIFFTEST_RESET=all
    DIFFTEST_PRISTINE_DB="$NEWSITE_PRISTINE")
  fixtures/newsite-v16.63.1/pristine.sh "$NEWSITE_PRISTINE"
  KARAT_DB=karat_citest_m6nk KARAT_SITES_DIR=var/sites-citest-m6nk scripts/karat-env.sh
  fresh_site karat_citest_m6nk
  fresh_site "$SANDBOX_DB"
  clear_oe_cache
  DIFFTEST_SUMMARY_OUT="$logdir/newsite-oe-self-summary.tsv" "${fresh[@]}" scripts/difftest.sh --self-check || rc=1
  DIFFTEST_SUMMARY_OUT="$logdir/newsite-oe-summary.tsv" DIFFTEST_DB=karat_citest_m6nk DIFFTEST_PORT=20094 \
    DIFFTEST_SITES_DIR=var/sites-citest-m6nk "${fresh[@]}" scripts/difftest.sh --milestone "$MILESTONE" || rc=1

  fresh_site "$SANDBOX_DB"
  clear_oe_cache
  newsite_spec newsite-oe
  TARGET=oracle E2E_OE_SOCKETIO_PORT="$SANDBOX_SOCKETIO_PORT" ADMIN_PASSWORD=admin "${SPEC[@]}" || rc=1

  oe_snapshot "$SANDBOX_DB"
  oe_verify "$SANDBOX_DB" "after the snapshot"
  clear_oe_cache
  restore_karat_db karat_citest_m6sk var/sites-citest-m6sk
  bundle_scenarios "$sk" || return 1
  bundle_host newsite-oe --port 20094 --sites var/sites-citest-m6sk --app karat_fixtures -- target/debug/karat-difftest \
    "$sk" --karat-url http://127.0.0.1:20094 --karat-host karat.localhost --karat-sites var/sites-citest-m6sk |
    tee "$logdir/newsite-oe-bundle.log" || rc=1
  grep -q '^  DEV .* ToDo \[.*(DEV-77)' "$logdir/newsite-oe-bundle.log" ||
    { echo "FAILED: the ToDo step is the same as the oracle, DEV-77 does not apply any more"; rc=1; }
  return "$rc"
}
stage_newsite-oe() {
  local rc
  require_port 20094 newsite-oe
  ensure_karat_redis
  bundle_env
  set +e
  oe_session 2 karat_citest_m6ns newsite_oe
  rc=$?
  set -e
  return "$rc"
}
# M6 acceptance 2, Karat side: the sample app spec against `karat-demo`. The peak RSS of the process is recorded.
stage_desk-demo-app() {
  local rc=0 d="$logdir/desk-demo-app"
  demo_bins || return
  M6_LOG_DIR="$d" DEMO_REPORT="$PWD/$d" scripts/demo-parity.sh --desk --ci || rc=$?
  history_line desk-demo-app:rss "$(cat "$d/rss" 2>/dev/null || echo missing) MiB"
  return "$rc"
}
# `oracle: oe` scenarios on the ordinary fixture (R0B-3) in OE-2: self-check, then OE vs Karat. The self-check is here
# to keep the `self-check` step in OE-1 shorter (docs/m6/ci.md 9.3); its duration is in the history row
# `scenarios-oe:self-check`.
scenarios_oe() {
  local rc=0 st=0 t0=$SECONDS
  oe_verify "$SANDBOX_DB" before
  DIFFTEST_RESTORE=all DIFFTEST_SUMMARY_OUT="$logdir/scenarios-oe-self-summary.tsv" \
    scripts/difftest.sh --self-check "$@" || st=1 rc=1
  history_line scenarios-oe:self-check "$([ "$st" = 0 ] && echo ok || echo FAILED)" "$((SECONDS - t0))s"
  DIFFTEST_SUMMARY_OUT="$logdir/scenarios-oe-summary.tsv" oe_vs_karat --milestone "$MILESTONE" "$@" || rc=1
  return "$rc"
}
stage_scenarios-oe() {
  local names n rc args=()
  oe_list
  names="$(oe_lane_names scenarios-oe)"
  if [ -z "$names" ]; then
    lane_empty scenarios-oe "no oracle: oe scenarios yet; the first one comes from S2"
    return 0
  fi
  while read -r n; do args+=(--only-exact "$n"); done <<<"$names"
  require_port 20094 scenarios-oe
  ensure_karat_redis
  set +e
  oe_session 2 karat_citest_m6so scenarios_oe "${args[@]}"
  rc=$?
  set -e
  return "$rc"
}

# --- `ci.sh nightly` (M6-D4, U21): expensive extra checks, all on an OE -----------------------------------------------
# Manual only, outside a gate run, and do not run it past 00:00 WIB (daily values of the oracle, K-M5-74).
# oe_vs_karat ARGUMENT...: difftest of the running OE vs Karat with the CI's own DB, sites directory, and port.
oe_vs_karat() {
  DIFFTEST_RESTORE=all DIFFTEST_DB=karat_citest_m6sk DIFFTEST_SITES_DIR=var/sites-citest-m6sk DIFFTEST_PORT=20094 \
    scripts/difftest.sh "$@"
}
# flake_names BASE: names of the scenarios added or changed since commit BASE. `write/dbdiff.yaml` is the dbdiff rules
# file and `property/` belongs to the property test; neither is a scenario.
flake_names() {
  git diff --name-only --diff-filter=d "$1" HEAD -- scenarios |
    sed -n '/^scenarios\/property\//d; /^scenarios\/write\/dbdiff\.yaml$/d; s#^scenarios/\(.*\)\.yaml$#\1#p'
}
flake_oe() {
  local rc=0
  DIFFTEST_RESTORE=all scripts/difftest.sh --self-check --repeat 3 "$@" || rc=1
  oe_vs_karat --milestone "$MILESTONE" --repeat 3 "$@" || rc=1
  return "$rc"
}
# Flake gate: scenarios changed since KARAT_FLAKE_BASE (default: the last `flake ok` rev, or the M5 stamp) three times
# in a row, oracle vs oracle and oracle vs Karat.
stage_flake() {
  local base="${KARAT_FLAKE_BASE:-}" names=() args=() n rc
  [ -n "$base" ] || base="$(awk -F'\t' '$3 ~ /^(nightly:)?flake$/ && $4 == "ok" && $2 !~ /-dirty$/ { r = $2 } END { print r }' \
    target/ci/history.tsv)"
  base="${base:-c333aec}"
  git rev-parse -q --verify "$base^{commit}" >/dev/null || { echo "FAILED: no such flake base commit: $base" >&2; return 1; }
  # `site: fresh` and app/* have no ordinary run (lanes newsite-oe and app); the ones left out are recorded.
  oe_list
  mapfile -t names < <(flake_names "$base" | grep -vxF -f <(oe_lane_names newsite-oe; oe_lane_names app; echo) || true)
  history_line flake:baseline "$base, ${#names[@]} scenarios changed, $(flake_names "$base" |
    grep -cxF -f <(oe_lane_names newsite-oe; oe_lane_names app; echo) || true) site: fresh or app/ left out"
  if [ ${#names[@]} -eq 0 ]; then
    lane_empty flake "no scenarios changed since $base"
    return 0
  fi
  for n in "${names[@]}"; do args+=(--only-exact "$n"); done
  set +e
  oe_session 1 karat_citest_m6oe flake_oe "${args[@]}"
  rc=$?
  set -e
  return "$rc"
}
property_oe() {
  local n="${KARAT_NIGHTLY_PROPERTY:-5000}" rc=0
  DIFFTEST_RESTORE=all scripts/difftest.sh --self-check --property-only --property "$n" || rc=1
  oe_vs_karat --property-only --property "$n" || rc=1
  return "$rc"
}
stage_property() {
  local rc
  set +e
  oe_session 1 karat_citest_m6oe property_oe
  rc=$?
  set -e
  return "$rc"
}
# Builds by itself: `nightly` and `ci.sh migrate-oe` have no other step that builds, and migrate-parity.sh uses the
# binary as it is, so a binary of an old commit would be recorded as `ok` for HEAD.
stage_migrate-oe() { karat_bins && SANDBOX_SLOT_TOKEN="${CI_OE1_TOKEN:-}" lane_scripts migrate-oe migrate-parity.sh=S10; }
karat_bins() { cargo build -q -p karat-cli -p karat-difftest; }
# NFR-8 (U19): data, not a gate. The row `nfr8:data` = the main metrics for 10 sites; everything is in
# $logdir/nfr8/nfr8.tsv.
stage_nfr8() {
  local rc=0
  scripts/nfr8.sh --self-test && karat_bins || return 1
  lane_scripts nfr8 nfr8.sh=S21 || rc=1
  [ ! -s "$logdir/nfr8/nfr8.tsv" ] || history_line nfr8:data "$(awk -F'\t' '
    $1 ~ /^(site|vmrss_(start|idle)|round_robin_(rps|p99)|one_site_rps|db_connections_peak|wrong_answers)$/ {
      printf "%s%s=%s", s, $1, $2; s = " " }' "$logdir/nfr8/nfr8.tsv")"
  return "$rc"
}

for s in "${stages[@]}"; do
  if ! declare -F "stage_$s" >/dev/null; then echo "ci: unknown stage: $s" >&2; exit 2; fi
done

# M4-D4 a, M4-D21 a: a stage that writes to or restores the live oracle holds the exclusive oracle window.
writes_oracle() { case "$1" in e2e-oracle | difftest | difftest-self | oracle-final) return 0 ;; esac; return 1; }
need_window=0
for s in "${stages[@]}"; do writes_oracle "$s" && need_window=1; done
opened_window=0
# --- Stage process groups (review G3 E-2) ----------------------------------------------------------------------------
# Foreground stages used to run in the process group of ci.sh, and close_window only sent SIGTERM to the PID of the
# run_pair subshell, so `kill <pid ci.sh>` left e2e-karat.sh (Playwright, two karat serve on 8021/8023), difftest, and
# their children alive as orphans; the next run could then collide on ports or on the restore of karat_dev.
stage_groups=()
# The stage name for start_group comes only from its callers in this file. A value from the outer env (ci.sh inside a
# stage of another ci.sh) is dropped here: `unset` in start_group only uncovers that outer value again.
unset group_name
# start_group LOG new|append FN ARG...: `FN ARG...` in a subshell with `set -euo pipefail` in the background, with its
# own process group (a short `set -m`; PGID = PID of the subshell) and stdin /dev/null. The subshell is deliberately not
# written in an `if`/`||` condition (see run_stage). The PID is in $group_pid and recorded in stage_groups until
# wait_group.
start_group() {
  local log="$1" mode="$2"
  shift 2
  set -m
  if [ "$mode" = append ]; then
    ( unset group_name; set -euo pipefail; "$@" ) </dev/null >>"$log" 2>&1 &
  else
    ( unset group_name; set -euo pipefail; "$@" ) </dev/null >"$log" 2>&1 &
  fi
  group_pid=$!
  set +m
  stage_groups+=("$group_pid")
  # $logdir/groups/<pgid> = the stage name (group_name from the caller, not inherited by the stage), read by mem_sampler
  # and run_watchdog.
  if [ -n "${group_name:-}" ]; then
    mkdir -p "$logdir/groups"
    printf '%s\n' "$group_name" >"$logdir/groups/$group_pid"
  fi
}
# wait_group PID: wait for the stage PID without triggering `set -e`; its exit status is in $group_status. A trapped
# signal (INT/TERM) breaks `wait` at once, then the trap exits and close_window stops the groups that are still
# recorded.
wait_group() {
  local g keep=()
  set +e
  wait "$1"
  group_status=$?
  set -e
  for g in "${stage_groups[@]}"; do
    [ "$g" = "$1" ] || keep+=("$g")
  done
  stage_groups=("${keep[@]}")
  rm -f "$logdir/groups/$1"
}
# group_alive PGID: is there still a process (not a zombie) in that process group?
group_alive() { ps -e -o pgid=,stat= | awk -v g="$1" '$1 == g && $2 !~ /^Z/ { f = 1 } END { exit !f }'; }
# kill_groups: SIGTERM to every stage process group still recorded (so EXIT traps of children, e.g. stop_both in
# e2e-karat.sh, get to run), wait at most CI_KILL_GRACE seconds, then SIGKILL and reap.
kill_groups() {
  local g i alive
  [ ${#stage_groups[@]} -gt 0 ] || return 0
  for g in "${stage_groups[@]}"; do
    kill -TERM -- "-$g" 2>/dev/null || true
  done
  for ((i = 0; i < ${CI_KILL_GRACE:-10} * 5; i++)); do
    alive=0
    for g in "${stage_groups[@]}"; do
      if group_alive "$g"; then alive=1; fi
    done
    [ "$alive" = 1 ] || break
    sleep 0.2
  done
  for g in "${stage_groups[@]}"; do
    # The leader PID gets SIGKILL too: if the subshell did not become a group leader after all (job control failed), the
    # `wait` below must not hang.
    kill -KILL -- "-$g" 2>/dev/null || true
    kill -KILL "$g" 2>/dev/null || true
    wait "$g" 2>/dev/null || true
  done
  stage_groups=()
}
close_window() {
  # Foreground and background stages still alive when ci.sh exits are stopped with their whole process group (review G3
  # E-2), before the oracle window is released.
  kill_groups
  release_slots
  if [ "$opened_window" = 1 ]; then
    oracle_window_end || true
    opened_window=0
  fi
}
# install_traps: EXIT -> close_window; INT/TERM -> exit 130/143 (EXIT runs too). With a trap, the `wait` in wait_group
# breaks as soon as a signal arrives, instead of waiting for the stage to end.
install_traps() {
  trap close_window EXIT
  trap 'exit 130' INT
  trap 'exit 143' TERM
}
# K-M5-74 (G4-B): the midnight guard refuses to start `full`, before the oracle window and any stage.
if [ "$*" = full ]; then
  mg=0
  midnight_guard full || mg=$?
  if [ "$mg" != 0 ]; then
    history_line total "$([ "$mg" = 3 ] && echo 'must be rerun' || echo FAILED)" 0s
    exit "$([ "$mg" = 3 ] && echo 75 || echo 2)"
  fi
fi
oracle_cache_override "${stages[@]}"
install_traps
# S4 M6: memory sampler (which also touches the slot heartbeat), then the OE and release slots, before the oracle
# window.
if [ "$*" = full ] || [ "$CI_NIGHTLY" = 1 ]; then
  : >"$logdir/slot.heartbeat"
  start_group "$logdir/mem-sampler.log" new mem_sampler "$$"
  hold_slots || { history_line total "not started (slot)" 0s; exit 2; }
fi
[ "$CI_SELF_LIVE" = 0 ] || history_line self-check:source "live oracle (KARAT_CI_SELF_ON_LIVE=1)"
if [ "$need_window" = 1 ]; then
  if inside_oracle_window; then
    echo "ci: inside the oracle window $(oracle_window_token)"
  else
    oracle_window_begin "ci-$stamp" >/dev/null || { echo "ci: oracle window not acquired (M4-D21 a)" >&2; exit 2; }
    opened_window=1
  fi
fi
# From `full`: e2e-oracle restores the oracle first.
CI_FULL=0
[ "$*" = full ] && CI_FULL=1
export CI_FULL

failed=0
hard_failed=0
stage_ok=0 # 1 as soon as one stage is `ok` (not `empty`)
oracle_dirty=0
# report_stage STAGE STATUS DURATION: the stage result to the screen and history.tsv, `failed`, and the dirty oracle
# marker. Status 75 with the marker $logdir/must-be-rerun (midnight guard K-M5-74) = `must be rerun`; otherwise `FAILED`
# (also `hard_failed`, which keeps the total row FAILED even if the marker exists). The marker $logdir/STAGE.time-limit
# (stage_watchdog, K-M5-82 c) = `FAILED time-limit` whatever the status is (a stage that catches SIGTERM and then exits
# 0 still fails). S4 M6: STAGE.not-run (skip_step) = FAILED; STAGE.empty (lane_empty) with status 0 = `empty`.
report_stage() {
  local s="$1" st="$2" dur="$3" result
  if [ -e "$logdir/$s.time-limit" ]; then
    result="FAILED time-limit"
    failed=1
    hard_failed=1
  elif [ -e "$logdir/$s.not-run" ]; then
    result="FAILED not run"
    failed=1
    hard_failed=1
  elif [ "$st" = 0 ] && [ -e "$logdir/$s.empty" ]; then
    result=empty
    # At gate >= M6 every lane of a full run must have content (M6-D3).
    if [ "${CI_FULL:-0}" = 1 ] && [ "$(milestone_num)" -ge 6 ]; then
      result="FAILED empty"
      failed=1
      hard_failed=1
    fi
  elif [ "$st" = 0 ]; then
    result=ok
    stage_ok=1
  elif [ "$st" = 75 ] && [ -e "$logdir/must-be-rerun" ]; then
    result="must be rerun"
    failed=1
  else
    result=FAILED
    failed=1
    hard_failed=1
  fi
  echo "$result (${dur}s, log $logdir/$s.log)"
  printf '%s\t%s\t%s\t%s\t%ss\n' "$stamp" "$rev" "${CI_HIST_PREFIX:-}$s" "$result" "$dur" >>target/ci/history.tsv
  [ "${result%% *}" = FAILED ] && tail -n 30 "$logdir/$s.log" | sed 's/^/    /'
  # Was the oracle written by this stage and not yet restored by the final step (finalize_oracle)?
  if [ -e "$logdir/oracle-restored" ]; then
    oracle_dirty=0
  elif writes_oracle "$s"; then
    oracle_dirty=1
  fi
  return 0
}
# front_limit STAGE (M6-D4, C-M5-2 row 15): the hard time limit of the foreground stages of a `full` or `nightly` run,
# with the same output form as bg_limit: max(p95 x 1.5, floor per stage) from `ci-stats.py time-limit --front`. Other
# runs: empty (a fast stage after a big change compiles from scratch).
front_limit() {
  [ "${CI_FULL:-0}" = 1 ] || [ "${CI_NIGHTLY:-0}" = 1 ] || return 0
  bg_limit "$1" 4800 --front
}
# front_start STAGE / front_end STAGE: start stage_<STAGE> and its time limit guard; wait for both. The stage status is
# in $front_status. An exceeded limit is recorded as `front:<STAGE> FAILED time-limit <limit> (<source>)`.
front_start() {
  local s="$1"
  rm -f "$logdir/oracle-restored"
  group_name="$s" start_group "$logdir/$s.log" new "stage_$s"
  front_pid=$group_pid
  front_guard=
  front_lim="$(front_limit "$s")"
  [ -n "$front_lim" ] || return 0
  start_group "$logdir/$s.log" append stage_watchdog "$s" "$front_pid" "${front_lim%%$'\t'*}"
  front_guard=$group_pid
}
front_end() {
  wait_group "$front_pid"
  front_status=$group_status
  [ -n "$front_guard" ] || return 0
  [ -e "$logdir/$1.time-limit" ] || kill -TERM -- "-$front_guard" 2>/dev/null || true
  wait_group "$front_guard"
  [ ! -e "$logdir/$1.time-limit" ] ||
    history_line "front:$1" "FAILED time-limit ${front_lim%%$'\t'*}s (${front_lim#*$'\t'})"
}
# skip_step STAGE time-limit|not-run REASON: a stage that must not be started; report_stage records it as
# FAILED.
skip_step() {
  echo "ci: $1 not run: $3" >>"$logdir/$1.log"
  : >"$logdir/$1.$2"
  : >"$logdir/$1.done"
}
# run_stage STAGE: run stage_<STAGE> in a subshell with `set -euo pipefail` (start_group, its own process group), then
# wait. That subshell is deliberately not written in an `if`/`||` condition: bash ignores `set -e` in every command that
# is evaluated as a condition (also inside the subshell), so a stage used to fail only if its LAST command failed (e.g.
# a `cargo test` that failed in the middle of stage_rust was still `ok` as long as the smoke ping passed).
run_stage() {
  local s="$1" start=$SECONDS front_pid front_guard front_lim front_status=1
  printf 'ci: %-12s ... ' "$s"
  if run_expired && [ "$s" != oracle-final ]; then
    skip_step "$s" time-limit "the time limit of the run has passed"
  else
    front_start "$s"
    front_end "$s"
  fi
  report_stage "$s" "$front_status" "$((SECONDS - start))"
}
# pair_of A: the background lanes of A, one per line; each lane = a chain of steps that run in order (O10). K-G2-10:
# e2e-karat with difftest; K-G3-6: e2e-oracle with rust; O8 M5-D4: backup-rt and rust-db with difftest; S17 M6:
# rust-cli; plan M6 2.2: the rest. run_stages only pairs stages that directly follow A in the stage list in this order.
# Status 1 if A has no background lane. backup-rt and scenarios-oe must be in the same lane: Karat uses port 20094 in
# both (K-M6-12).
pair_of() {
  case "$1" in
    difftest)
      echo self-check
      echo e2e-karat desk-newsite desk-demo-app newsite
      echo backup-rt scenarios-oe app newsite-oe
      echo rust-db
      echo rust-cli
      echo build release scaffold
      ;;
    rust) echo e2e-oracle ;;
    *) return 1 ;;
  esac
}
# step_needs STEP: the other steps in the same lane whose result must be `ok` (or `empty`) first.
step_needs() {
  case "$1" in
    scaffold) echo release ;;
  esac
}
# prepare_pair B: serial preparation before background stage B. e2e-karat (K-G2-10, see the file header): Karat's Redis,
# the karat-cli, karat-difftest and karat-demo binaries (the `desk-demo-app` step in its chain) from HEAD, then the
# assets, app source and DB karat_dev through karat-env.sh WITHOUT FORCE (O7: assets and app source are copied again
# only if the tag marker changed, the DB is created if it does not exist; karat_dev is restored once, by e2e-karat.sh).
# backup-rt (S22): Karat's Redis and the same three binaries (a no-op if e2e-karat already built them; the `app` step,
# K-M6-63 a). Both record the three binaries in $logdir/demo-bins for demo_bins. self-check (O9): the same binary and
# the pristine DB, so that this step and difftest do not build them at the same time. Other steps need no preparation.
# The self-check uses a copy of the karat-difftest binary (target/ci-bin), because the `rust` stage next to it may
# relink the one in target/debug.
prepare_pair() {
  case "$1" in
    e2e-karat)
      ensure_karat_redis
      cargo build -q -p karat-cli -p karat-difftest -p karat_demo
      : >"$logdir/demo-bins"
      FORCE=0 KARAT_DB="${E2E_KARAT_DB:-karat_dev}" KARAT_SITES_DIR="${E2E_KARAT_SITES_DIR:-var/sites}" scripts/karat-env.sh
      ;;
    backup-rt)
      ensure_karat_redis
      cargo build -q -p karat-cli -p karat-difftest -p karat_demo
      : >"$logdir/demo-bins"
      ;;
    self-check)
      cargo build -q -p karat-cli -p karat-difftest
      oe_list # here, so that the step does not wait for the cargo build lock of the stage `rust`
      mkdir -p target/ci-bin
      cp --remove-destination target/debug/karat-difftest target/ci-bin/karat-difftest
      ensure_pristine_db "${DIFFTEST_PRISTINE_DB:-karat_pristine}"
      ;;
    *) : ;;
  esac
}
# pair_stage B: the body of background stage B with the env of its pair. e2e-karat: ALLOW_KARAT_DEV=1, because with
# E2E_KARAT_FORCE=0 scripts/e2e-karat.sh restores its DB through restore_karat_db, which refuses karat_dev without that
# permission (G3 finding: the first parallel run failed with "refusing to restore karat_dev"); the serial path restores
# karat_dev through `FORCE=1 karat-env.sh` without the same guard. timed_pair_stage B: pair_stage B, then the background
# stage's own duration to $logdir/B.secs through the EXIT trap of the start_group subshell (also on failure); run_pair
# records it as `background:<B>` (S3b: the row of a background stage holds the duration of the pair).
timed_pair_stage() {
  pair_t0=$SECONDS
  pair_name="$1"
  trap 'echo "$((SECONDS - pair_t0))" >"$logdir/$pair_name.secs"' EXIT
  pair_stage "$1"
}
pair_stage() {
  case "$1" in
    e2e-karat) ALLOW_KARAT_DEV=1 KARAT_NO_BUILD=1 E2E_KARAT_FORCE=0 "stage_$1" ;;
    self-check)
      KARAT_NO_BUILD=1 DIFFTEST_BIN=target/ci-bin/karat-difftest KARAT_DIFFTEST_BIN=target/ci-bin/karat-difftest "stage_$1"
      ;;
    scenarios-oe | newsite-oe) KARAT_NO_BUILD=1 "stage_$1" ;;
    *) "stage_$1" ;;
  esac
}
# bg_limit B [FALLBACK [--front]] (K-M5-82 c; handoff-wave4 13.14 item 6): the hard time limit of background stage B,
# printed as `<seconds><TAB><source>` from `scripts/report/ci-stats.py time-limit` (the rules and the floor per stage
# are there). If ci-stats.py fails or its output is not a number: FALLBACK (default 1200 s) with a note.
bg_limit() {
  local out n def="${2:-1200}"
  # shellcheck disable=SC2086
  out="$(python3 -I scripts/report/ci-stats.py time-limit --history target/ci/history.tsv --stage "$1" \
    --milestone "$MILESTONE" ${3:-} 2>&1)" || true
  n="$(cut -f2 <<<"$out" | head -n 1)"
  if [ "$(cut -f1 <<<"$out" | head -n 1)" = time-limit ] && [[ "$n" =~ ^[0-9]+$ ]] && [ "$n" -gt 0 ]; then
    cut -f2,3 <<<"$out" | head -n 1
  else
    printf '%s\tfixed %s s: ci-stats.py time-limit failed (%s)\n' "$def" "$def" "$(head -c 200 <<<"$out" | tr '\t\n' '  ')"
  fi
}
# stage_watchdog B PGID LIMIT (K-M5-82 c): the time limit guard of background stage B (process group PGID), run by
# run_pair through start_group in its own process group. After LIMIT seconds, if the leader of group B is still running
# (not a zombie: a stage that ended but was not yet reaped by run_pair is not touched), write the marker
# $logdir/B.time-limit, send SIGTERM to the whole group B (EXIT traps of children get to run), wait at most
# CI_KILL_GRACE seconds, then SIGKILL. The stage duration goes to $logdir/B.secs if the EXIT trap of timed_pair_stage
# had no chance to write it (SIGKILL).
stage_watchdog() {
  local b="$1" g="$2" limit="$3" t0=$SECONDS st i
  # Per second, so that the guard ends too (and releases the ci-full.lock fd) when its stage ends without ci.sh.
  for ((i = 0; i < limit; i++)); do
    sleep 1
    kill -0 "$g" 2>/dev/null || return 0
  done
  st="$(ps -o stat= -p "$g" 2>/dev/null || true)"
  st="${st//[[:space:]]/}"
  case "$st" in "" | Z*) return 0 ;; esac
  : >"$logdir/$b.time-limit"
  echo "ci: FAILED time-limit: $b still runs after ${limit}s; process group $g is killed (K-M5-82 c)"
  kill -TERM -- "-$g" 2>/dev/null || true
  for ((i = 0; i < ${CI_KILL_GRACE:-10} * 5; i++)); do
    group_alive "$g" || break
    sleep 0.2
  done
  kill -KILL -- "-$g" 2>/dev/null || true
  [ -s "$logdir/$b.secs" ] || echo "$((SECONDS - t0))" >"$logdir/$b.secs"
}
# proc_done PID: has the child PID ended (a zombie, not yet reaped)?
proc_done() {
  local l
  { read -r l <"/proc/$1/stat"; } 2>/dev/null || return 0
  l="${l##*) }"
  [ "${l%% *}" = Z ]
}
# lane_next I: start the next step of lane I (local variables of run_pair): the serial prepare_pair preparation in that
# step's log, then timed_pair_stage and stage_watchdog. A step that must not run (run time limit, a step it needs
# failed, preparation failed) is recorded as failed right away and the lane goes on to the step after it.
lane_next() {
  local i="$1" b need t0 lim st
  lane_pid[i]=
  while [ -n "${lane_queue[i]}" ]; do
    b="${lane_queue[i]%% *}"
    lane_queue[i]="${lane_queue[i]#"$b"}"
    lane_queue[i]="${lane_queue[i]# }"
    echo "ci: $b parallel with $a (K-G2-10, K-G3-6, O8, O10; log $logdir/$b.log)"
    step_rc[$b]=1
    need="$(step_needs "$b")"
    if run_expired; then
      skip_step "$b" time-limit "the time limit of the run has passed"
    elif [ -n "$need" ] && [ "${step_rc[$need]:-0}" != 0 ]; then
      skip_step "$b" not-run "needs $need, which failed"
    else
      t0=$SECONDS
      group_name="$b" start_group "$logdir/$b.log" new prepare_pair "$b"
      wait_group "$group_pid"
      st=$group_status
      [ "$b" = e2e-karat ] && history_line "prepare:$b" "$([ "$st" = 0 ] && echo ok || echo FAILED)" "$((SECONDS - t0))s"
      if [ "$st" = 0 ]; then
        lim="$(bg_limit "$b")"
        step_limit[$b]="$lim"
        echo "ci: time limit $b ${lim%%$'\t'*}s (${lim#*$'\t'}; K-M5-82 c)"
        group_name="$b" start_group "$logdir/$b.log" append timed_pair_stage "$b"
        lane_step[i]=$b
        lane_pid[i]=$group_pid
        start_group "$logdir/$b.log" append stage_watchdog "$b" "$group_pid" "${lim%%$'\t'*}"
        lane_guard[i]=$group_pid
        return 0
      fi
      echo "ci: preparation of $b failed; $b is not run" >>"$logdir/$b.log"
      : >"$logdir/$b.done"
    fi
    step_end[$b]=$((SECONDS - start))
  done
}
# lane_done I: the step of lane I ended: status, its time limit guard, and end time.
lane_done() {
  local i="$1" b
  b="${lane_step[i]}"
  wait_group "${lane_pid[i]}"
  step_rc[$b]=$group_status
  # A guard that already fired is left to finish (SIGKILL for the rest of the group after CI_KILL_GRACE); otherwise it
  # is stopped.
  if [ -e "$logdir/$b.time-limit" ]; then
    step_rc[$b]=1
  else
    kill -TERM -- "-${lane_guard[i]}" 2>/dev/null || true
  fi
  wait_group "${lane_guard[i]}"
  step_end[$b]=$((SECONDS - start))
  : >"$logdir/$b.done"
}
# early_start A STAGE...: in `full`, the self-check starts before A = `rust` (its preparation is serial, like the first
# step of the other lanes), then keeps running across the stages in between with its own time limit guard. Its process
# stays recorded in stage_groups and $logdir/groups, so the trap, run_watchdog, and mem_sampler treat it like any other
# step. Its state is in early_* (local to run_stages), until run_pair difftest takes over its lane (lane_adopt). STAGE =
# the rest of the stage list from A on. Other runs (some of the stages, CI_SERIAL=1, self-check on the live oracle):
# nothing starts early.
early_start() {
  local a="$1" start=$SECONDS lane_queue=(self-check) lane_pid=() lane_guard=() lane_step=() lim
  local -A step_rc=() step_end=() step_limit=()
  shift
  if [ "$a" != rust ] || [ "${CI_FULL:-0}" != 1 ] || [ "${CI_SERIAL:-0}" = 1 ]; then return 0; fi
  case " $* " in *' difftest self-check '*) ;; *) return 0 ;; esac
  lane_next 0
  early_step=self-check
  early_pid="${lane_pid[0]}"
  early_guard="${lane_guard[0]:-}"
  early_rc="${step_rc[self-check]}"
  early_limit="${step_limit[self-check]:-}"
}
# lane_adopt I: the first step of lane I is the early_start step that is already running, already ended, or failed to
# prepare.
lane_adopt() {
  local i="$1" b="$early_step"
  early_step=
  lane_queue[i]="${lane_queue[i]#"$b"}"
  lane_queue[i]="${lane_queue[i]# }"
  step_rc[$b]=$early_rc
  step_limit[$b]=$early_limit
  step_end[$b]=0
  lane_step[i]=$b
  lane_guard[i]=$early_guard
  lane_pid[i]=$early_pid
  [ -n "$early_pid" ] || lane_next "$i"
}
# run_pair A LANE...: every LANE (a chain of steps separated by spaces) in the background, concurrently with stage A in
# the foreground (O8, O10): one step per lane runs at a time, and the log and status of every step are separate (its own
# process group). The preparation of each lane's first step (prepare_pair, in the step log) is serial before A starts,
# and its duration is recorded as `prepare:<B>` for e2e-karat (W7); if it fails, that step fails without being run and
# the others run as usual. difftest uses the binaries built by prepare_pair (KARAT_NO_BUILD=1). K-M5-82 c: every step is
# guarded by stage_watchdog with the bg_limit limit; one that exceeds the limit is killed and recorded as
# `FAILED time-limit` (the stage row) and as `background:<B> FAILED time-limit <limit>s (<source>)`. The row of a
# background stage holds the seconds from the start of the pair until that step ended; `background:<B>` holds its own
# duration.
run_pair() {
  local a="$1" start=$SECONDS b i busy res lim
  local front_pid front_guard front_lim front_status front_run=1
  shift
  local lane_queue=("$@") lane_pid=() lane_guard=() lane_step=() steps="$*" CI_BUILD_LANE=0
  local -A step_rc=() step_end=() step_limit=()
  case " $steps " in *' build '*) CI_BUILD_LANE=1 ;; esac
  for ((i = 0; i < ${#lane_queue[@]}; i++)); do
    if [ -n "$early_step" ] && [ "${lane_queue[i]%% *}" = "$early_step" ]; then lane_adopt "$i"; else lane_next "$i"; fi
  done
  local front_t0=$SECONDS
  if run_expired; then
    skip_step "$a" time-limit "the time limit of the run has passed"
    front_run=0
    printf 'ci: %-12s ... ' "$a"
    report_stage "$a" 1 0
  else
    if [ "$a" = difftest ]; then KARAT_NO_BUILD=1 front_start "$a"; else front_start "$a"; fi
    echo "ci: $a started (log $logdir/$a.log)"
  fi
  while :; do
    busy=0
    if [ "$front_run" = 1 ]; then
      if proc_done "$front_pid"; then
        front_end "$a"
        front_run=0
        printf 'ci: %-12s ... ' "$a"
        report_stage "$a" "$front_status" "$((SECONDS - front_t0))"
      else
        busy=1
      fi
    fi
    for ((i = 0; i < ${#lane_queue[@]}; i++)); do
      [ -n "${lane_pid[i]:-}" ] || continue
      if proc_done "${lane_pid[i]}"; then
        lane_done "$i"
        lane_next "$i"
      fi
      [ -z "${lane_pid[i]}" ] || busy=1
    done
    [ "$busy" = 1 ] || break
    sleep 0.2
  done
  for b in $steps; do
    if [ -s "$logdir/$b.secs" ]; then
      if [ -e "$logdir/$b.time-limit" ]; then
        lim="${step_limit[$b]:-}"
        res="FAILED time-limit ${lim%%$'\t'*}s (${lim#*$'\t'})"
      elif [ "${step_rc[$b]}" != 0 ]; then
        res=FAILED
      elif [ -e "$logdir/$b.empty" ]; then
        res=empty
      else
        res=ok
      fi
      history_line "background:$b" "$res" "$(cat "$logdir/$b.secs")s"
    fi
    printf 'ci: %-12s ... ' "$b"
    report_stage "$b" "${step_rc[$b]}" "${step_end[$b]}"
  done
}
# run_stages STAGE...: stages in order; the pair_of background stages that directly follow their foreground stage (in
# pair_of order, some may be left out: `difftest e2e-karat`, `difftest self-check newsite rust-db`, `rust e2e-oracle`)
# go through run_pair unless CI_SERIAL=1. In `full`, the self-check has already started before `rust` (early_start).
run_stages() {
  local i=0 n=$# all=("$@") cands c j lanes lane line early_step='' early_pid='' early_guard='' early_rc='' early_limit=''
  while [ "$i" -lt "$n" ]; do
    lanes=()
    j=$((i + 1))
    if [ "${CI_SERIAL:-0}" != 1 ] && cands="$(pair_of "${all[$i]}")"; then
      while read -r line; do
        lane=
        for c in $line; do
          if [ "${all[$j]:-}" = "$c" ]; then
            lane+="${lane:+ }$c"
            j=$((j + 1))
          fi
        done
        [ -z "$lane" ] || lanes+=("$lane")
      done <<<"$cands"
    fi
    early_start "${all[$i]}" "${all[@]:$i}"
    if [ ${#lanes[@]} -gt 0 ]; then
      run_pair "${all[$i]}" "${lanes[@]}"
    else
      run_stage "${all[$i]}"
    fi
    i=$j
  done
}
# acceptance_m6_history: `acceptance-m6:<n>` rows for the acceptance items whose source is in the steps of this run
# (scripts/ci-acceptance-map-m6.tsv, `ci-stats.py acceptance-m6`). `FAILED` fails the run at any gate; anything other
# than `ok` fails a `full` run at gate >= M6 (M6-D3).
acceptance_m6_history() {
  local out n res metric
  if ! out="$(python3 -I scripts/report/ci-stats.py acceptance-m6 --map scripts/ci-acceptance-map-m6.tsv \
    --logdir "$logdir" --steps "${stages[*]}")"; then
    echo "ci: FAILED: the M6 acceptance could not be computed (ci-stats.py acceptance-m6)" >&2
    history_line acceptance-m6 "FAILED could not be computed"
    failed=1 hard_failed=1
    return 0
  fi
  while IFS=$'\t' read -r n res metric; do
    [ -n "$n" ] || continue
    history_line "$n" "$res $metric"
    if [ "$res" = FAILED ] || { [ "$res" != ok ] && [ "${CI_FULL:-0}" = 1 ] && [ "$(milestone_num)" -ge 6 ]; }; then
      echo "ci: $n $res $metric"
      failed=1 hard_failed=1
    fi
  done <<<"$out"
}
# restore_history FILE: the rows `restore:fallback <db> <reason>` (S2, KARAT_RESTORE_LOG) to history.tsv.
restore_history() {
  local kind db why
  [ -s "$1" ] || return 0
  while IFS=$'\t' read -r kind db why; do
    [ -n "$kind" ] && history_line "$kind" "$db $why"
  done <"$1"
}
ci_t0=$SECONDS
# Guard of the whole run (M6-D4): `full` gate budget x 1.5; `nightly` 120 minutes.
run_lim=
[ "${CI_FULL:-0}" = 0 ] || run_lim="$(front_limit run)"
[ "${CI_NIGHTLY:-0}" = 0 ] || run_lim=$'7200\tci.sh nightly'
if [ -n "$run_lim" ]; then
  echo "ci: run time limit ${run_lim%%$'\t'*}s (${run_lim#*$'\t'})"
  start_group "$logdir/run-watchdog.log" new run_watchdog "${run_lim%%$'\t'*}" "$$"
fi
run_stages "${stages[@]}"
# The final step of the window (M4-D4 a) if the last stage that writes to the oracle does not close itself.
[ "$oracle_dirty" = 1 ] && run_stage oracle-final
if [ -e "$logdir/run.time-limit" ]; then
  history_line run:time-limit "FAILED ${run_lim%%$'\t'*}s (${run_lim#*$'\t'})"
  failed=1 hard_failed=1
fi
[ "$CI_FULL" = 0 ] || schedule_oe_history
acceptance_m6_history
[ ! -e "$logdir/mem.tsv" ] || mem_history
close_window
restore_history "$KARAT_RESTORE_LOG"
# Wall time of the run (W7, budget 45 minutes; 55 minutes for the M5 gate, K-M5-60; scripts/report/ci-stats.py).
# K-M5-74: a midnight guard that refuses part of a stage = `must be rerun` (exit 75); an override of the guard =
# `invalid`.
if [ -e "$logdir/must-be-rerun" ] && [ "$hard_failed" = 0 ]; then
  history_line total "must be rerun" "$((SECONDS - ci_t0))s"
  echo "ci: MUST-BE-RERUN for $rev (midnight guard K-M5-74; not passed)"
  exit 75
fi
total_res="$([ "$failed" = 0 ] && echo ok || echo FAILED)"
# Empty lanes are named in the total and on the screen; a run in which every stage is empty tested nothing, so it did
# not pass.
empty=()
for s in "${stages[@]}"; do [ ! -e "$logdir/$s.empty" ] || empty+=("$s"); done
[ ${#empty[@]} = 0 ] || history_line lane:empty "${empty[*]}"
if [ "$total_res" = ok ] && [ ${#empty[@]} -gt 0 ] && [ "$stage_ok" = 0 ]; then
  history_line total empty "$((SECONDS - ci_t0))s"
  echo "ci: EMPTY for $rev: nothing was tested (${empty[*]})"
  exit 1
fi
[ "$total_res" = ok ] && [ -e "$logdir/override-midnight" ] && total_res=invalid
# K-M5-82 c: DIFFTEST_ORACLE_CACHE_CLEAR=0 (oracle_cache_override) also makes the run invalid for the gate.
[ "$total_res" = ok ] && [ -e "$logdir/override-oracle-cache" ] && total_res=invalid
history_line total "$total_res" "$((SECONDS - ci_t0))s"

if [ "$total_res" = invalid ]; then
  why=()
  [ -e "$logdir/override-midnight" ] && why+=(KARAT_CI_MIDNIGHT_GUARD=off)
  [ -e "$logdir/override-oracle-cache" ] && why+=(DIFFTEST_ORACLE_CACHE_CLEAR=0)
  echo "ci: PASSED for $rev, INVALID for the gate (${why[*]})"
elif [ "$failed" = 0 ]; then
  echo "ci: PASSED for $rev${empty[*]:+ (empty lanes, not tested: ${empty[*]})}"
else
  echo "ci: FAILED for $rev"
fi
exit "$failed"
