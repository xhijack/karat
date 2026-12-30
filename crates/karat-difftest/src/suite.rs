//! Scenario run order and full dbdiff points (M3-D13, K17 docs/m3/handoff-keputusan.md "Adendum orchestrator 3").
//!
//! With a gate milestone (`--milestone`), gated scenarios run first ([`gating_first`]) and the full dbdiff (H6) is
//! taken right after that group finishes, before the scenarios above the gate. Scenarios above the gate do not
//! determine the exit code, so their writes must not determine the full dbdiff either (Gate 3: `GET /desk`
//! user_limited in `write/api/csrf_user_desk` M4 writes only in the oracle). A `dbdiff (DB contents)` step that
//! belongs to a scenario above the gate still runs and is reported as outside the gate. Without a gate (all
//! scenarios gated) the full dbdiff is still taken after all scenarios. With `--repeat`, the point is in the last
//! round.
//!
//! Segment before a reset (review finding L7-04): an `isolation: reset` scenario restores **both** DBs to pristine
//! (`runner.rs:reset_side`, `dbdiff::reset_db`), so the effects of all earlier scenarios are gone before the full
//! dbdiff point. Therefore, in the last round, the full dbdiff is also taken right before every `isolation: reset`
//! scenario in the gated group if any scenario ran since the previous point. Every segment is compared with the
//! same rules and a segment that differs fails the run, so the writes of `auth/`, `desk/`, `read/` (without a
//! scenario dbdiff) and the deferred writes of `write/**` scenarios before the reset are compared too.
//!
//! Opt-in isolation (K-M5-73 b, review G4 G4E-1/G4E-2; G4 rehearsal W7b G4-A): a gated scenario that declares
//! `full_dbdiff: { isolate: DEV-n, reason }` (validated by the loader, `scenario.rs:validate_full_dbdiff`) leaves
//! DB content residue that DEV-n explains. As with scenarios above the gate (K17), that residue must not determine
//! the full dbdiff: a full dbdiff point is taken right before the scenario (segment L7-04; the residue of earlier
//! scenarios is still compared), and afterwards [`Exec::isolate`] compares the schema of both DBs (the schema is
//! not isolated) and restores both DBs to pristine. Other scenarios, including those with a `deviation` step but no
//! opt-in, stay part of the full dbdiff. Isolation applies in every round (the residue of early rounds must not
//! reach the point of the last round either) and is recorded per run ([`isolations_summary`], TSV key
//! `full_dbdiff_isolations`).
//!
//! `--repeat` with scenarios above the gate (C-M5-2 #18): the residue of the above-gate group of round N must not
//! enter a full dbdiff segment of the next round. Therefore, in every round except the last, a segment is taken at
//! the end of the gated group (the DB contents of that group are still compared) and both DBs are restored to
//! pristine after the above-gate group ([`Exec::restore`]). A failed restore fails the run.

use crate::dbdiff::FullReport;
use crate::report::{Summary, is_gating, render_timed};
use crate::runner::ScenarioReport;
use crate::scenario::{Isolation, Loaded, milestone_rank};
use std::future::Future;

/// Suite executor: one scenario, and the full dbdiff of both DBs in their state at that moment.
pub trait Exec {
    fn scenario(&mut self, l: &Loaded) -> impl Future<Output = ScenarioReport>;
    /// Full dbdiff (H6); `Err` = the dbdiff could not run (counts as failed).
    fn full_dbdiff(&mut self) -> impl Future<Output = Result<FullDbdiff, String>>;
    /// Opt-in isolation after scenario `l` (K-M5-73 b): compare the schema of both DBs (difference lines; empty =
    /// same), then restore both DBs to pristine. `Err` = the schema is not readable or the restore failed (counts as
    /// failed).
    fn isolate(&mut self, l: &Loaded) -> impl Future<Output = Result<Vec<String>, String>>;
    /// Restore both DBs to pristine without comparing anything (after a scenario with `seed:`, K-M6-13;
    /// end of a `--repeat` round, C-M5-2 #18).
    fn restore(&mut self) -> impl Future<Output = Result<(), String>>;
}

/// Result of the opt-in isolation of one scenario (K-M5-73 b).
#[derive(Debug)]
pub struct IsolationOutcome {
    pub scenario: String,
    /// The DEV that explains the residue (`full_dbdiff.isolate`).
    pub deviation: String,
    /// Schema difference lines of both DBs before the restore, or a schema/restore error.
    pub result: Result<Vec<String>, String>,
}

impl IsolationOutcome {
    pub fn ok(&self) -> bool {
        self.result.as_ref().is_ok_and(Vec::is_empty)
    }

    /// Report at its point.
    pub fn render(&self) -> String {
        let mut s = format!(
            "--- opt-in full dbdiff isolation (K-M5-73 b): {} ({}): the schemas of both DBs are compared, then both DBs \
             are restored to pristine; this scenario's DB content residue is not part of the next full dbdiff\n",
            self.scenario, self.deviation
        );
        match &self.result {
            Ok(lines) if lines.is_empty() => {
                s.push_str("  the schemas of both DBs are equal\n  => isolation PASSED\n")
            }
            Ok(lines) => {
                for l in lines {
                    s.push_str(&format!("  dbdiff schema (A = oracle, B = karat): {l}\n"));
                }
                s.push_str("  => isolation FAILED (schema differs)\n");
            }
            Err(e) => s.push_str(&format!(
                "  isolation could not run: {e}\n  => isolation FAILED\n"
            )),
        }
        s
    }
}

/// Summary line of the opt-in isolations (empty when there are none): the number, the scenarios, and those that
/// failed.
pub fn isolations_summary(isolations: &[IsolationOutcome]) -> Vec<String> {
    if isolations.is_empty() {
        return Vec::new();
    }
    let failed = isolations.iter().filter(|i| !i.ok()).count();
    let mut names: Vec<String> = isolations
        .iter()
        .map(|i| format!("{} ({})", i.scenario, i.deviation))
        .collect();
    names.dedup();
    let mut out = vec![format!(
        "opt-in full dbdiff isolation (K-M5-73 b): {} times, {} PASSED, {failed} FAILED: {}",
        isolations.len(),
        isolations.len() - failed,
        names.join(", ")
    )];
    out.extend(
        isolations
            .iter()
            .filter(|i| !i.ok())
            .map(|i| format!("  isolation FAILED: {} ({})", i.scenario, i.deviation)),
    );
    out
}

/// Full dbdiff result: the label of both DBs (`<db A> vs <db B>`) and its report.
#[derive(Debug, Default)]
pub struct FullDbdiff {
    pub label: String,
    pub report: FullReport,
}

/// Point in the run where the full dbdiff is taken.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FullPoint {
    /// There is a gate milestone (point = end of the gated group of the last round).
    pub gated: bool,
    /// Scenario executions before the point (all rounds).
    pub before: usize,
    /// Last scenario before the point.
    pub last: Option<String>,
    /// Scenario executions after the point (above the gate, last round); not part of the full dbdiff.
    pub after: usize,
    /// Segment L7-04: the `isolation: reset` scenario that runs right after this point (`None` = the main K17 point).
    pub reset_next: Option<String>,
    /// Executions since the previous reset or segment: the DB contents that this point compares.
    pub since: usize,
}

impl FullPoint {
    pub fn describe(&self) -> String {
        let last = self
            .last
            .as_deref()
            .map(|n| format!(", last {n}"))
            .unwrap_or_default();
        if let Some(reset) = &self.reset_next {
            return format!(
                "segment before reset {reset}: {} scenarios since the previous point{last}; the reset restores both DBs \
                 to pristine afterwards (L7-04)",
                self.since
            );
        }
        let since = if self.since < self.before {
            format!(
                "; DB contents = {} scenarios since the last reset (earlier ones: segments before reset)",
                self.since
            )
        } else {
            String::new()
        };
        if self.gated {
            format!(
                "taken after {} gated scenarios{last}; {} scenarios above the gate run afterwards and \
                 are not part of the full dbdiff{since}",
                self.before, self.after
            )
        } else {
            format!(
                "taken after all {} scenarios{last} (no gate milestone){since}",
                self.before
            )
        }
    }
}

/// A full dbdiff that was taken: the point and its result.
#[derive(Debug)]
pub struct FullOutcome {
    pub point: FullPoint,
    pub result: Result<FullDbdiff, String>,
}

impl FullOutcome {
    pub fn ok(&self) -> bool {
        self.result.as_ref().is_ok_and(|r| r.report.ok())
    }

    /// Complete report (printed at its point).
    pub fn render(&self) -> String {
        let kind = if self.point.reset_next.is_some() {
            "H6, L7-04"
        } else {
            "H6, K17"
        };
        let mut s = format!("--- full dbdiff ({kind}): {}\n", self.point.describe());
        match &self.result {
            Ok(r) => {
                s.push_str(&render_full(&r.label, &r.report));
            }
            Err(e) => {
                s.push_str(&format!(
                    "  full dbdiff could not run: {e}\n  => dbdiff FAILED\n"
                ));
            }
        }
        s
    }

    /// One line for the final summary of the run.
    pub fn summary_line(&self) -> String {
        format!(
            "full dbdiff: {} ({})",
            if self.ok() { "PASSED" } else { "FAILED" },
            self.point.describe()
        )
    }
}

/// Summary line of the L7-04 segments (empty when there are none): the number, with failed ones named one by one.
pub fn segments_summary(segments: &[FullOutcome]) -> Vec<String> {
    if segments.is_empty() {
        return Vec::new();
    }
    let failed: Vec<&FullOutcome> = segments.iter().filter(|f| !f.ok()).collect();
    let mut out = vec![format!(
        "full dbdiff segments before reset (L7-04): {} taken, {} PASSED, {} FAILED",
        segments.len(),
        segments.len() - failed.len(),
        failed.len()
    )];
    out.extend(failed.iter().map(|f| format!("  {}", f.summary_line())));
    out
}

/// Text of the full dbdiff report (also used by the `karat-difftest dbdiff` subcommand).
pub fn render_full(label: &str, rep: &FullReport) -> String {
    let mut s = format!(
        "full dbdiff {label}: {} tables, {} differ, {} excluded by rule\n",
        rep.tables,
        rep.differing.len(),
        rep.excluded.len()
    );
    if !rep.excluded.is_empty() {
        s.push_str(&format!("  excluded: {}\n", rep.excluded.join(", ")));
    }
    for l in &rep.lines {
        s.push_str(&format!("  {l}\n"));
    }
    s.push_str(&format!(
        "  => dbdiff {}\n",
        if rep.ok() { "PASSED" } else { "FAILED" }
    ));
    s
}

/// Result of a suite run.
#[derive(Debug, Default)]
pub struct Outcome {
    pub summary: Summary,
    /// `None` when the full dbdiff was not requested.
    pub full: Option<FullOutcome>,
    /// Full dbdiff right before every gated `isolation: reset` scenario of the last round (L7-04).
    pub segments: Vec<FullOutcome>,
    /// Opt-in isolation after scenarios with `full_dbdiff.isolate` (K-M5-73 b), all rounds.
    pub isolations: Vec<IsolationOutcome>,
    /// Errors of restoring both DBs ([`Exec::restore`]); not empty = the run fails.
    pub restore_errors: Vec<String>,
}

impl Outcome {
    pub fn ok(&self) -> bool {
        self.summary.ok()
            && self.full.as_ref().is_none_or(FullOutcome::ok)
            && self.segments.iter().all(FullOutcome::ok)
            && self.isolations.iter().all(IsolationOutcome::ok)
            && self.restore_errors.is_empty()
    }
}

/// With a gate milestone (oracle vs Karat `--milestone`): gated scenarios run first, scenarios above the gate after
/// them; the path order inside each group stays. A scenario above the gate that fails against Karat can leave
/// writes that exist only in the oracle (e.g. `write/api/csrf_user_desk` M4: `GET /desk` user_limited fills
/// `tabUser.last_known_versions` and documents only in the oracle), so that the dbdiff of a later gated scenario
/// fails too. All scenarios still run and are reported (Gate 3).
///
/// The above-gate group is sorted stably by milestone (M3 before M4), for the same reason: at the M2 gate (the CI
/// default before the close of M3) the M3 `write/**` scenarios no longer run after `csrf_user_desk` (M4).
pub fn gating_first(selected: Vec<&Loaded>, gate: Option<u32>) -> Vec<&Loaded> {
    if gate.is_none() {
        return selected;
    }
    let (mut first, mut rest): (Vec<_>, Vec<_>) = selected
        .into_iter()
        .partition(|l| is_gating(l.scenario.milestone(), gate));
    rest.sort_by_key(|l| milestone_rank(l.scenario.milestone()).unwrap_or(u32::MAX));
    first.extend(rest);
    first
}

/// Run `selected` (`repeat` rounds, order of [`gating_first`]) and, if `full`, the full dbdiff right after the
/// gated group of the last round (without a gate: after all scenarios), plus a segment right before every gated
/// `isolation: reset` scenario of the last round (L7-04). For a gated scenario with `full_dbdiff.isolate`
/// (K-M5-73 b): also a segment right before it, and [`Exec::isolate`] right after it (every round). The reports of
/// scenarios, full dbdiffs, and isolations are sent to `out` as they happen.
///
/// Scenarios with `seed:` (K-M6-13 item 4): both DBs are restored ([`Exec::restore`]) right after them, passed or
/// failed, so that the next scenario and the next run do not see the seeded rows. The full dbdiff segment is taken
/// first, so the residue of that scenario is still compared.
pub async fn drive<E: Exec>(
    exec: &mut E,
    selected: Vec<&Loaded>,
    gate: Option<u32>,
    repeat: u32,
    full: bool,
    out: &mut dyn FnMut(&str),
) -> Outcome {
    let order = gating_first(selected, gate);
    // Gated group = the prefix of `order` (gating_first).
    let boundary = order
        .iter()
        .position(|l| !is_gating(l.scenario.milestone(), gate))
        .unwrap_or(order.len());
    let rounds = repeat.max(1);
    let mut outcome = Outcome::default();
    let mut executed = 0usize;
    // `executed` at the last reset or segment: the DB contents at the next point = the executions after it.
    let mut since_from = 0usize;
    let mut last: Option<String> = None;
    for round in 0..rounds {
        if rounds > 1 {
            out(&format!("\n### round {}/{rounds}\n", round + 1));
        }
        let final_round = round + 1 == rounds;
        // C-M5-2 #18: this round is followed by another round and has an above-gate group.
        let restore = full && !final_round && boundary < order.len();
        for (i, l) in order.iter().enumerate() {
            if full && final_round && i == boundary && outcome.full.is_none() {
                let point = FullPoint {
                    gated: gate.is_some(),
                    before: executed,
                    last: last.clone(),
                    after: order.len() - i,
                    reset_next: None,
                    since: executed - since_from,
                };
                outcome.full = Some(take_full(exec, point, out).await);
            }
            if restore && i == boundary && executed > since_from {
                let point = FullPoint {
                    gated: gate.is_some(),
                    before: executed,
                    last: last.clone(),
                    after: 0,
                    reset_next: Some(format!(
                        "end of round {}/{rounds} (after the scenarios above the gate, C-M5-2 #18)",
                        round + 1
                    )),
                    since: executed - since_from,
                };
                outcome.segments.push(take_full(exec, point, out).await);
            }
            // K-M5-73 b: opt-in only for gated scenarios with the full dbdiff; above the gate the residue is
            // not compared anyway (K17).
            let isolate = l
                .scenario
                .full_dbdiff_isolate()
                .filter(|_| full && i < boundary);
            if l.scenario.isolation() == Isolation::Reset || isolate.is_some() {
                if full && final_round && i < boundary && executed > since_from {
                    let point = FullPoint {
                        gated: gate.is_some(),
                        before: executed,
                        last: last.clone(),
                        after: 0,
                        reset_next: Some(l.rel.clone()),
                        since: executed - since_from,
                    };
                    outcome.segments.push(take_full(exec, point, out).await);
                }
                since_from = executed;
            }
            let started = std::time::Instant::now();
            let report = exec.scenario(l).await;
            let gating = is_gating(&report.milestone, gate);
            out(&render_timed(&report, gating, started.elapsed()));
            outcome.summary.add(&report, gating);
            executed += 1;
            last = Some(report.name);
            if let Some(dev) = isolate {
                let iso = IsolationOutcome {
                    scenario: l.rel.clone(),
                    deviation: dev.to_owned(),
                    result: exec.isolate(l).await,
                };
                out(&iso.render());
                outcome.isolations.push(iso);
                // Both DBs are pristine again: the next point compares only the scenarios after this one.
                since_from = executed;
            } else if !l.scenario.seed.is_empty() {
                if full && final_round && i < boundary {
                    let point = FullPoint {
                        gated: gate.is_some(),
                        before: executed,
                        last: last.clone(),
                        after: 0,
                        reset_next: Some(format!("seed cleanup {}", l.rel)),
                        since: executed - since_from,
                    };
                    outcome.segments.push(take_full(exec, point, out).await);
                }
                match exec.restore().await {
                    Ok(()) => since_from = executed,
                    Err(e) => {
                        let e = format!("cleanup of seed rows of {} (K-M6-13): {e}", l.rel);
                        out(&format!("--- FAILED: {e}\n"));
                        outcome.restore_errors.push(e);
                    }
                }
            }
        }
        // Without an execution since the last restore (a scenario with `seed:`) both DBs are already pristine.
        if restore && executed > since_from {
            match exec.restore().await {
                Ok(()) => {
                    out(&format!(
                        "--- end of round {}/{rounds}: both DBs restored to pristine after {} scenarios above \
                         the gate (C-M5-2 #18)\n",
                        round + 1,
                        order.len() - boundary
                    ));
                    since_from = executed;
                }
                Err(e) => {
                    let e = format!(
                        "end of round {}/{rounds}: restore of both DBs failed: {e}; residue of scenarios above the gate can \
                         enter the full dbdiff of the next round",
                        round + 1
                    );
                    out(&format!("--- FAILED: {e}\n"));
                    outcome.restore_errors.push(e);
                }
            }
        }
    }
    if full && outcome.full.is_none() {
        let point = FullPoint {
            gated: gate.is_some(),
            before: executed,
            last: last.clone(),
            after: 0,
            reset_next: None,
            since: executed - since_from,
        };
        outcome.full = Some(take_full(exec, point, out).await);
    }
    outcome
}

async fn take_full<E: Exec>(
    exec: &mut E,
    point: FullPoint,
    out: &mut dyn FnMut(&str),
) -> FullOutcome {
    let full = FullOutcome {
        point,
        result: exec.full_dbdiff().await,
    };
    out(&full.render());
    full
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::runner::{StepReport, StepStatus};
    use std::collections::BTreeSet;
    use std::path::PathBuf;

    fn loaded(rel: &str, milestone: &str) -> Loaded {
        loaded_iso(rel, milestone, "shared")
    }

    fn loaded_reset(rel: &str, milestone: &str) -> Loaded {
        loaded_iso(rel, milestone, "reset")
    }

    fn loaded_iso(rel: &str, milestone: &str, isolation: &str) -> Loaded {
        let yaml = format!(
            "name: {rel}\nmilestone: {milestone}\nisolation: {isolation}\nsteps:\n  - name: x\n    request: {{ method: GET, path: /x }}\n    expect_same: [status]\n"
        );
        loaded_yaml(rel, &yaml)
    }

    /// Reset scenario with a `deviation: DEV-46` step; `opt_in` adds `full_dbdiff.isolate` (K-M5-73 b).
    fn loaded_dev(rel: &str, opt_in: bool) -> Loaded {
        let iso = if opt_in {
            "full_dbdiff: { isolate: DEV-46, reason: tabFile residue DEV-46 }\n"
        } else {
            ""
        };
        let yaml = format!(
            "name: {rel}\nmilestone: M5\nisolation: reset\n{iso}steps:\n  - name: x\n    request: {{ method: GET, path: /x }}\n    expect_same: [status]\n    deviation: DEV-46\n"
        );
        loaded_yaml(rel, &yaml)
    }

    fn loaded_yaml(rel: &str, yaml: &str) -> Loaded {
        Loaded {
            path: PathBuf::from(format!("scenarios/{rel}.yaml")),
            rel: rel.to_owned(),
            scenario: serde_yaml_ng::from_str(yaml).unwrap(),
            generated: false,
        }
    }

    #[test]
    fn gating_scenarios_run_first_without_dropping_any() {
        let all = [
            loaded("read/a", "M2"),
            loaded("write/api/csrf_user_desk", "M4"),
            loaded("write/api/doc_method", "M3"),
            loaded("write/b", "M3"),
            loaded("www/c", "M1"),
        ];
        let refs: Vec<&Loaded> = all.iter().collect();
        let names = |v: Vec<&Loaded>| v.iter().map(|l| l.rel.clone()).collect::<Vec<_>>();
        assert_eq!(
            names(gating_first(refs.clone(), Some(3))),
            [
                "read/a",
                "write/api/doc_method",
                "write/b",
                "www/c",
                "write/api/csrf_user_desk"
            ]
        );
        assert_eq!(
            names(gating_first(refs.clone(), Some(2))),
            [
                "read/a",
                "www/c",
                "write/api/doc_method",
                "write/b",
                "write/api/csrf_user_desk"
            ]
        );
        // Above the gate: ordered by milestone, stable (the path order inside one milestone stays).
        assert_eq!(
            names(gating_first(refs.clone(), Some(1))),
            [
                "www/c",
                "read/a",
                "write/api/doc_method",
                "write/b",
                "write/api/csrf_user_desk"
            ]
        );
        // Without a gate (self-check, no --milestone) the path order as is.
        assert_eq!(
            names(gating_first(refs, None)),
            [
                "read/a",
                "write/api/csrf_user_desk",
                "write/api/doc_method",
                "write/b",
                "www/c"
            ]
        );
    }

    /// Imitation of two DBs: every scenario adds rows to the oracle and/or Karat side according to its name
    /// (`…oracle_only` only the oracle, `…karat_only` only Karat, others both); an `isolation: reset` scenario empties
    /// both DBs first (pristine, `runner.rs:reset_side`). The full dbdiff compares the contents. A name that contains
    /// `schema_karat` also adds a column only in the Karat schema. `isolate` (K-M5-73 b) compares the schema, then
    /// empties both DBs.
    #[derive(Default)]
    struct Fake {
        dbs: [BTreeSet<String>; 2],
        schemas: [BTreeSet<String>; 2],
        ran: Vec<String>,
        /// `ran.len()` when the full dbdiff is taken.
        full_at: Vec<usize>,
        /// `ran.len()` when the isolation runs.
        isolated_at: Vec<usize>,
        /// `ran.len()` when both DBs are restored ([`Exec::restore`]).
        restored_at: Vec<usize>,
        restore_error: Option<String>,
    }

    impl Exec for Fake {
        async fn scenario(&mut self, l: &Loaded) -> ScenarioReport {
            let name = l.scenario.name.clone();
            if l.scenario.isolation() == Isolation::Reset {
                self.dbs = Default::default();
                self.schemas = Default::default();
            }
            let row = format!("row-{name}-{}", self.ran.len());
            if !name.ends_with("karat_only") {
                self.dbs[0].insert(row.clone());
            }
            if !name.ends_with("oracle_only") {
                self.dbs[1].insert(row);
            }
            if name.contains("schema_karat") {
                self.schemas[1].insert(format!("column-{name}"));
            }
            self.ran.push(name.clone());
            ScenarioReport {
                name,
                path: l.path.clone(),
                user: "Administrator".into(),
                milestone: l.scenario.milestone().to_owned(),
                generated: false,
                setup_error: None,
                steps: vec![StepReport {
                    name: "x".into(),
                    status: StepStatus::Pass,
                    http: Some((200, 200)),
                    deviation: None,
                    lines: Vec::new(),
                }],
            }
        }

        async fn full_dbdiff(&mut self) -> Result<FullDbdiff, String> {
            self.full_at.push(self.ran.len());
            let [a, b] = &self.dbs;
            let mut report = FullReport {
                tables: 1,
                ..FullReport::default()
            };
            if a != b {
                report.differing.push("tabFake".into());
                for r in a.symmetric_difference(b) {
                    report.lines.push(format!("dbdiff[tabFake]: {r}"));
                }
            }
            let [sa, sb] = &self.schemas;
            for c in sa.symmetric_difference(sb) {
                report.lines.push(format!("dbdiff schema: {c}"));
            }
            Ok(FullDbdiff {
                label: "oracle_db vs karat_db".into(),
                report,
            })
        }

        async fn isolate(&mut self, _l: &Loaded) -> Result<Vec<String>, String> {
            self.isolated_at.push(self.ran.len());
            let [sa, sb] = &self.schemas;
            let lines = sa
                .symmetric_difference(sb)
                .map(|c| format!("schema: {c}"))
                .collect();
            self.dbs = Default::default();
            self.schemas = Default::default();
            Ok(lines)
        }

        async fn restore(&mut self) -> Result<(), String> {
            self.restored_at.push(self.ran.len());
            if let Some(e) = &self.restore_error {
                return Err(e.clone());
            }
            self.dbs = Default::default();
            self.schemas = Default::default();
            Ok(())
        }
    }

    fn run(fake: &mut Fake, all: &[Loaded], gate: Option<u32>, repeat: u32) -> (Outcome, String) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let mut text = String::new();
        let refs: Vec<&Loaded> = all.iter().collect();
        let outcome = rt.block_on(drive(fake, refs, gate, repeat, true, &mut |s| {
            text.push_str(s)
        }));
        (outcome, text)
    }

    /// K17: writes of scenarios above the gate (on one side only) do not affect the full dbdiff; those scenarios still
    /// run and are reported after the dbdiff point.
    #[test]
    fn above_gate_writes_do_not_affect_full_dbdiff() {
        let all = [
            loaded("write/api/csrf_user_desk_oracle_only", "M4"),
            loaded("write/a", "M3"),
            loaded("read/b", "M2"),
        ];
        let mut fake = Fake::default();
        let (outcome, text) = run(&mut fake, &all, Some(3), 1);
        assert_eq!(
            fake.ran,
            ["write/a", "read/b", "write/api/csrf_user_desk_oracle_only"]
        );
        assert_eq!(fake.full_at, [2]);
        let full = outcome.full.as_ref().unwrap();
        assert!(full.ok(), "{text}");
        assert_eq!(
            full.point,
            FullPoint {
                gated: true,
                before: 2,
                last: Some("read/b".into()),
                after: 1,
                reset_next: None,
                since: 2,
            }
        );
        assert!(outcome.ok());
        // The report names the point and the number of scenarios after it, before the reports of the scenarios above
        // the gate.
        let at = text
            .find(
                "--- full dbdiff (H6, K17): taken after 2 gated scenarios, last read/b; \
                            1 scenarios above the gate",
            )
            .unwrap();
        assert!(
            at < text
                .find("== write/api/csrf_user_desk_oracle_only")
                .unwrap(),
            "{text}"
        );
        assert!(
            full.summary_line()
                .starts_with("full dbdiff: PASSED (taken after 2")
        );
        // The differences of scenarios above the gate stay in the DB (not hidden, only outside the point).
        assert_ne!(fake.dbs[0], fake.dbs[1]);
    }

    /// K17: a difference left by a gated scenario is still detected by the full dbdiff.
    #[test]
    fn gating_scenario_difference_still_detected() {
        let all = [
            loaded("write/a", "M3"),
            loaded("write/b_karat_only", "M3"),
            loaded("write/api/csrf_user_desk", "M4"),
        ];
        let mut fake = Fake::default();
        let (outcome, text) = run(&mut fake, &all, Some(3), 1);
        assert_eq!(fake.full_at, [2]);
        let full = outcome.full.as_ref().unwrap();
        assert!(!full.ok());
        assert!(!outcome.ok(), "a failed full dbdiff fails the run");
        assert!(outcome.summary.ok(), "all scenarios passed");
        assert!(
            text.contains("dbdiff[tabFake]: row-write/b_karat_only-1"),
            "{text}"
        );
        assert!(text.contains("=> dbdiff FAILED"), "{text}");
        assert!(full.summary_line().starts_with("full dbdiff: FAILED"));
    }

    /// Without a gate milestone (all scenarios gated): the full dbdiff comes after all scenarios, including the writes
    /// of the last scenario.
    #[test]
    fn without_gate_full_dbdiff_after_all() {
        let all = [
            loaded("write/a", "M3"),
            loaded("write/api/csrf_user_desk_oracle_only", "M4"),
        ];
        let mut fake = Fake::default();
        let (outcome, text) = run(&mut fake, &all, None, 1);
        assert_eq!(fake.full_at, [2]);
        let full = outcome.full.as_ref().unwrap();
        assert!(!full.ok());
        assert_eq!(
            full.point,
            FullPoint {
                gated: false,
                before: 2,
                last: Some("write/api/csrf_user_desk_oracle_only".into()),
                after: 0,
                reset_next: None,
                since: 2,
            }
        );
        assert!(text.contains("taken after all 2 scenarios"), "{text}");
    }

    /// `--repeat`: the main point is at the end of the gated group of the last round; without scenarios above the gate
    /// it is at the end of the run. C-M5-2 #18: the residue of above-gate scenarios of round 1 is not part of the round
    /// 2 point, but the DB contents of the gated group of round 1 are still compared in its segment. Without `full`, no
    /// full dbdiff or restore.
    #[test]
    fn repeat_and_no_above_gate() {
        let all = [
            loaded("write/a", "M3"),
            loaded("write/api/csrf_user_desk_oracle_only", "M4"),
        ];
        let mut fake = Fake::default();
        let (outcome, text) = run(&mut fake, &all, Some(3), 2);
        assert_eq!(fake.ran.len(), 4);
        // Round 1: segment after write/a (1), restore after the M4 scenario (2). Round 2: main point (3).
        assert_eq!(fake.full_at, [1, 3]);
        assert_eq!(fake.restored_at, [2]);
        let full = outcome.full.as_ref().unwrap();
        assert_eq!((full.point.after, full.point.since), (1, 1));
        assert!(outcome.ok(), "{text}");
        assert!(
            text.contains(
                "--- end of round 1/2: both DBs restored to pristine after 1 scenarios above \
                 the gate (C-M5-2 #18)"
            ),
            "{text}"
        );

        // A failed restore fails the run even though all points are equal.
        let quiet = [loaded("write/a", "M3"), loaded("write/m4", "M4")];
        let mut fake = Fake {
            restore_error: Some("reset is not configured".into()),
            ..Fake::default()
        };
        let (outcome, text) = run(&mut fake, &quiet, Some(3), 2);
        assert!(
            outcome.full.as_ref().unwrap().ok() && outcome.segments.iter().all(FullOutcome::ok)
        );
        assert!(!outcome.ok(), "{text}");
        assert!(
            text.contains("restore of both DBs failed: reset is not configured"),
            "{text}"
        );

        // A difference of the gated group of round 1 is visible in its segment, before the restore removes it.
        let bad = [loaded("write/b_karat_only", "M3"), loaded("write/m4", "M4")];
        let mut fake = Fake::default();
        let (outcome, text) = run(&mut fake, &bad, Some(3), 2);
        assert!(!outcome.segments[0].ok(), "{text}");
        assert!(
            text.contains("segment before reset end of round 1/2"),
            "{text}"
        );

        // Three rounds: restore after rounds 1 and 2, not after the last round.
        let mut fake = Fake::default();
        run(&mut fake, &all, Some(3), 3);
        assert_eq!(fake.restored_at, [2, 4]);

        let only_gating = [loaded("write/a", "M3")];
        let mut fake = Fake::default();
        let (outcome, _) = run(&mut fake, &only_gating, Some(3), 1);
        assert_eq!(fake.full_at, [1]);
        assert!(outcome.full.as_ref().unwrap().ok());

        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let mut fake = Fake::default();
        let refs: Vec<&Loaded> = only_gating.iter().collect();
        let outcome = rt.block_on(drive(&mut fake, refs, Some(3), 1, false, &mut |_| {}));
        assert!(outcome.full.is_none());
        assert!(fake.full_at.is_empty());
        let mut fake = Fake::default();
        let refs: Vec<&Loaded> = all.iter().collect();
        rt.block_on(drive(&mut fake, refs, Some(3), 2, false, &mut |_| {}));
        assert!(fake.restored_at.is_empty());
    }

    /// A full dbdiff that cannot run counts as failed.
    #[test]
    fn full_dbdiff_error_fails_run() {
        let out = FullOutcome {
            point: FullPoint {
                gated: true,
                before: 1,
                last: None,
                after: 0,
                reset_next: None,
                since: 1,
            },
            result: Err("Karat database is not configured".into()),
        };
        assert!(!out.ok());
        assert!(out.render().contains("could not run: Karat database"));
        let outcome = Outcome {
            summary: Summary::default(),
            full: Some(out),
            segments: Vec::new(),
            isolations: Vec::new(),
            restore_errors: Vec::new(),
        };
        assert!(!outcome.ok());
    }

    /// L7-04: a reset restores both DBs to pristine, so a difference left by a scenario before the reset (here `desk/…`
    /// without a scenario dbdiff) is visible only to the full dbdiff segment right before the reset; the main K17 point
    /// at the end of the gated group still passes.
    #[test]
    fn reset_segments_catch_differences_erased_by_reset() {
        let all = [
            loaded("desk/a_karat_only", "M1"),
            loaded_reset("write/harness/reset_x", "M3"),
            loaded("write/b", "M3"),
            loaded_reset("write/naming/reset_y", "M3"),
            loaded_reset("write/naming/reset_z", "M3"),
            loaded("write/c", "M3"),
            loaded("write/api/csrf_user_desk_oracle_only", "M4"),
        ];
        let mut fake = Fake::default();
        let (outcome, text) = run(&mut fake, &all, Some(3), 1);
        // Before reset_x (1 execution), reset_y (3), reset_z (4: reset_y itself), then the main point (6).
        assert_eq!(fake.full_at, [1, 3, 4, 6]);
        assert_eq!(outcome.segments.len(), 3);
        assert!(!outcome.segments[0].ok());
        assert!(outcome.segments[1].ok() && outcome.segments[2].ok());
        let full = outcome.full.as_ref().unwrap();
        assert!(full.ok(), "{text}");
        assert_eq!(full.point.since, 2);
        assert!(outcome.summary.ok());
        assert!(!outcome.ok(), "a failed segment fails the run");
        assert!(
            text.contains(
                "--- full dbdiff (H6, L7-04): segment before reset write/harness/reset_x: 1 scenarios since \
                 the previous point, last desk/a_karat_only"
            ),
            "{text}"
        );
        assert!(
            text.contains("dbdiff[tabFake]: row-desk/a_karat_only-0"),
            "{text}"
        );
        assert!(
            text.contains("DB contents = 2 scenarios since the last reset"),
            "{text}"
        );
        let summary = segments_summary(&outcome.segments);
        assert_eq!(
            summary[0],
            "full dbdiff segments before reset (L7-04): 3 taken, 2 PASSED, 1 FAILED"
        );
        assert_eq!(summary.len(), 2);
        assert!(summary[1].contains("reset_x"), "{summary:?}");
        // Without the segments (before L7-04) this run is falsely green: the main point does not see the `desk/…`
        // difference.
        assert!(outcome.summary.ok() && full.ok());
    }

    /// L7-04: segments only in the last round and only if there is a scenario since the previous reset; reset scenarios
    /// above the gate and runs without `full` take no segments.
    #[test]
    fn reset_segments_only_final_round_and_gating() {
        let all = [loaded("write/a", "M3"), loaded_reset("write/r", "M3")];
        let mut fake = Fake::default();
        let (outcome, _) = run(&mut fake, &all, Some(3), 2);
        // Round 1: a, r. Round 2: a, [segment: 2 executions since the reset of round 1, namely r itself and a], r, then
        // the main point.
        assert_eq!(fake.full_at, [3, 4]);
        assert_eq!(outcome.segments.len(), 1);
        assert_eq!(outcome.segments[0].point.since, 2);
        assert!(outcome.ok());

        // First reset without an earlier scenario: no segment.
        let first = [loaded_reset("write/r", "M3"), loaded("write/a", "M3")];
        let mut fake = Fake::default();
        let (outcome, _) = run(&mut fake, &first, Some(3), 1);
        assert_eq!(fake.full_at, [2]);
        assert!(outcome.segments.is_empty());
        assert!(segments_summary(&outcome.segments).is_empty());

        // Reset scenario above the gate: no segment.
        let above = [loaded("write/a", "M3"), loaded_reset("write/m4", "M4")];
        let mut fake = Fake::default();
        let (outcome, _) = run(&mut fake, &above, Some(3), 1);
        assert_eq!(fake.full_at, [1]);
        assert!(outcome.segments.is_empty());

        // Without `full`.
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let mut fake = Fake::default();
        let refs: Vec<&Loaded> = all.iter().collect();
        let outcome = rt.block_on(drive(&mut fake, refs, Some(3), 1, false, &mut |_| {}));
        assert!(outcome.segments.is_empty() && fake.full_at.is_empty());
    }

    /// K-M5-73 (c), review G4 G4E-1/G4E-2, suite tests (i)-(iv): opt-in isolation drops only the DB content residue of
    /// the scenario that declares it. (i) the residue of an opt-in scenario does not fail the next full dbdiff; (ii)
    /// the residue of a scenario with a DEV step WITHOUT opt-in still fails it; (iii) the residue of a scenario without
    /// a DEV still fails it;
    /// (iv) the point before the opt-in scenario catches the residue of earlier scenarios.
    #[test]
    fn opt_in_isolation_only_for_scenarios_declaring_it() {
        // (i): the only difference comes from the opt-in scenario (Karat only).
        let all = [
            loaded("write/a", "M5"),
            loaded_dev("write/file/remove_attach_karat_only", true),
            loaded("write/b", "M5"),
            loaded_reset("write/r", "M5"),
            loaded("write/c", "M5"),
        ];
        let mut fake = Fake::default();
        let (outcome, text) = run(&mut fake, &all, Some(5), 1);
        assert!(outcome.ok(), "{text}");
        // Point before the opt-in scenario (1 execution), isolation after it (2), segment before write/r (only write/b,
        // 3), main point (5).
        assert_eq!(fake.full_at, [1, 3, 5]);
        assert_eq!(fake.isolated_at, [2]);
        assert_eq!(outcome.segments[1].point.since, 1, "{text}");
        assert_eq!(outcome.isolations.len(), 1);
        assert!(
            text.contains(
                "--- opt-in full dbdiff isolation (K-M5-73 b): write/file/remove_attach_karat_only (DEV-46)"
            ),
            "{text}"
        );
        assert_eq!(
            isolations_summary(&outcome.isolations)[0],
            "opt-in full dbdiff isolation (K-M5-73 b): 1 times, 1 PASSED, 0 FAILED: \
             write/file/remove_attach_karat_only (DEV-46)"
        );

        // (ii): the same scenario, with a DEV step, WITHOUT opt-in: its residue fails the next segment.
        let all = [
            loaded("write/a", "M5"),
            loaded_dev("write/file/remove_attach_karat_only", false),
            loaded("write/b", "M5"),
            loaded_reset("write/r", "M5"),
        ];
        let mut fake = Fake::default();
        let (outcome, text) = run(&mut fake, &all, Some(5), 1);
        assert!(fake.isolated_at.is_empty());
        assert!(outcome.isolations.is_empty());
        assert!(!outcome.ok(), "{text}");
        let failed: Vec<_> = outcome.segments.iter().filter(|f| !f.ok()).collect();
        assert_eq!(failed.len(), 1, "{text}");
        assert_eq!(failed[0].point.reset_next.as_deref(), Some("write/r"));
        assert!(
            text.contains("dbdiff[tabFake]: row-write/file/remove_attach_karat_only-1"),
            "{text}"
        );

        // (iii): a scenario without a DEV that leaves a difference, after the opt-in scenario: still fails (isolation
        // does not spread to the next scenario).
        let all = [
            loaded_dev("write/file/remove_attach_karat_only", true),
            loaded("write/b_karat_only", "M5"),
            loaded_reset("write/r", "M5"),
        ];
        let mut fake = Fake::default();
        let (outcome, text) = run(&mut fake, &all, Some(5), 1);
        assert!(!outcome.ok(), "{text}");
        assert_eq!(fake.full_at, [2, 3]);
        assert!(!outcome.segments[0].ok());
        assert!(text.contains("row-write/b_karat_only-1"), "{text}");
        assert!(
            !text.contains("row-write/file/remove_attach_karat_only-0"),
            "opt-in residue is discarded: {text}"
        );

        // (iv): the residue of a scenario before the opt-in scenario is caught by the point right before it.
        let all = [
            loaded("desk/a_karat_only", "M5"),
            loaded_dev("write/file/remove_attach", true),
        ];
        let mut fake = Fake::default();
        let (outcome, text) = run(&mut fake, &all, Some(5), 1);
        assert_eq!(fake.full_at, [1, 2]);
        assert!(!outcome.segments[0].ok(), "{text}");
        assert_eq!(
            outcome.segments[0].point.reset_next.as_deref(),
            Some("write/file/remove_attach")
        );
        assert!(text.contains("row-desk/a_karat_only-0"), "{text}");
        assert!(outcome.full.as_ref().unwrap().ok(), "{text}");
        assert!(!outcome.ok());
    }

    /// K-M5-73 (b): isolation does not drop the schema (a schema difference of the opt-in scenario = isolation FAILED);
    /// an opt-in scenario above the gate or without `full` is not isolated; with `--repeat` isolation runs in every
    /// round, so the residue of early rounds does not carry over to the segments of the last round.
    #[test]
    fn opt_in_isolation_schema_rounds_and_gate() {
        let all = [
            loaded("write/a", "M5"),
            loaded_dev("write/custom_field/schema_karat", true),
            loaded("write/b", "M5"),
        ];
        let mut fake = Fake::default();
        let (outcome, text) = run(&mut fake, &all, Some(5), 1);
        assert_eq!(outcome.isolations.len(), 1);
        assert!(!outcome.isolations[0].ok(), "{text}");
        assert!(!outcome.ok());
        assert!(
            text.contains(
                "dbdiff schema (A = oracle, B = karat): schema: column-write/custom_field/schema_karat"
            ),
            "{text}"
        );
        assert!(
            text.contains("=> isolation FAILED (schema differs)"),
            "{text}"
        );
        assert_eq!(isolations_summary(&outcome.isolations).len(), 2);

        // Above the gate (gate M4, scenario M5): not isolated, no full dbdiff over it.
        let all = [
            loaded("write/a", "M4"),
            loaded_dev("write/file/remove_attach_karat_only", true),
        ];
        let mut fake = Fake::default();
        let (outcome, _) = run(&mut fake, &all, Some(4), 1);
        assert!(fake.isolated_at.is_empty());
        assert_eq!(fake.full_at, [1]);
        assert!(outcome.ok());

        // Without `full` (self-check): not isolated.
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let mut fake = Fake::default();
        let refs: Vec<&Loaded> = all.iter().collect();
        let outcome = rt.block_on(drive(&mut fake, refs, None, 1, false, &mut |_| {}));
        assert!(fake.isolated_at.is_empty() && outcome.isolations.is_empty());

        // --repeat 2: isolation in both rounds; the segment of round 2 before the opt-in scenario holds only write/a.
        let all = [
            loaded("write/a", "M5"),
            loaded_dev("write/file/remove_attach_karat_only", true),
        ];
        let mut fake = Fake::default();
        let (outcome, text) = run(&mut fake, &all, Some(5), 2);
        assert_eq!(fake.isolated_at, [2, 4]);
        assert_eq!(fake.full_at, [3, 4]);
        assert_eq!(outcome.segments[0].point.since, 1, "{text}");
        assert!(outcome.ok(), "{text}");
    }

    /// K-M6-13 item 4: both DBs are restored right after a scenario with `seed:` (every round, also above the gate,
    /// also at the end of the run), its residue is still compared first, and a failed restore fails the run.
    #[test]
    fn seed_cleaned_up_after_scenario() {
        let seeded = |rel: &str, milestone: &str| {
            loaded_yaml(
                rel,
                &format!(
                    "name: {rel}\nmilestone: {milestone}\nisolation: reset\noracle: oe\nseed:\n  - {{ table: tabServer Script, values: {{ name: s }} }}\nsteps:\n  - name: x\n    request: {{ method: GET, path: /x }}\n    expect_same: [status]\n"
                ),
            )
        };
        let all = [
            loaded("write/a", "M6"),
            seeded("write/s", "M6"),
            loaded("write/b", "M6"),
            seeded("write/s7", "M7"),
        ];
        let mut fake = Fake::default();
        let (outcome, text) = run(&mut fake, &all, Some(6), 2);
        assert!(outcome.ok(), "{text}");
        assert_eq!(fake.restored_at, [2, 4, 6, 8]);
        // Round 1: end of the gated group (3). Last round: before the reset of the seed scenario (5), before
        // its cleanup (6), main point (7).
        assert_eq!(fake.full_at, [3, 5, 6, 7]);

        // One-sided residue of a scenario with a seed is visible in its segment, not silently deleted.
        let all = [seeded("write/s_karat_only", "M6"), loaded("write/b", "M6")];
        let mut fake = Fake::default();
        let (outcome, text) = run(&mut fake, &all, Some(6), 1);
        assert!(!outcome.ok(), "{text}");
        assert!(!outcome.segments[0].ok(), "{text}");
        assert!(outcome.full.as_ref().unwrap().ok(), "{text}");
        assert!(text.contains("seed cleanup write/s_karat_only"), "{text}");

        let all = [seeded("write/s", "M6"), loaded("write/b", "M6")];
        let mut fake = Fake {
            restore_error: Some("reset broken".into()),
            ..Fake::default()
        };
        let (outcome, text) = run(&mut fake, &all, Some(6), 1);
        assert!(!outcome.ok(), "{text}");
        assert!(
            text.contains("FAILED: cleanup of seed rows of write/s (K-M6-13): reset broken"),
            "{text}"
        );
    }
}
