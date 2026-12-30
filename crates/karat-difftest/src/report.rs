//! Text report per scenario and the summary of the run.

use crate::runner::{ScenarioReport, StepStatus};
use crate::scenario::{Loaded, milestone_rank};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
use std::time::Duration;

/// The suite directory counted for acceptance (plan M2 U5: ≥150 `read/**` files with a milestone
/// ≤ M2, ≥100 of them handwritten).
pub const READ_PREFIX: &str = "read/";

/// Counts of one milestone in [`ReadTally`].
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct MsTally {
    pub files: usize,
    pub generated: usize,
    pub passed: usize,
}

/// Counter of `read/**` scenario files per milestone.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ReadTally {
    /// The key is `(rank, milestone)` so that `M10` comes after `M9`.
    by_ms: BTreeMap<(u32, String), MsTally>,
}

impl ReadTally {
    /// All loaded `read/**` files (`--check`).
    pub fn from_loaded(all: &[Loaded]) -> Self {
        let mut t = Self::default();
        for l in all {
            t.add(&l.rel, l.scenario.milestone(), l.generated, false);
        }
        t
    }

    /// One file; a name outside `read/` is ignored.
    pub fn add(&mut self, name: &str, milestone: &str, generated: bool, passed: bool) {
        if !name.starts_with(READ_PREFIX) {
            return;
        }
        let key = (
            milestone_rank(milestone).unwrap_or(u32::MAX),
            milestone.to_owned(),
        );
        let e = self.by_ms.entry(key).or_default();
        e.files += 1;
        e.generated += usize::from(generated);
        e.passed += usize::from(passed);
    }

    pub fn is_empty(&self) -> bool {
        self.by_ms.is_empty()
    }

    /// Cumulative counts for milestones ≤ `rank`.
    pub fn up_to(&self, rank: u32) -> MsTally {
        let mut t = MsTally::default();
        for (_, m) in self.by_ms.iter().filter(|((r, _), _)| *r <= rank) {
            t.files += m.files;
            t.generated += m.generated;
            t.passed += m.passed;
        }
        t
    }

    /// One line: per milestone, then cumulative. `with_pass` adds the number that passed (result of the run).
    pub fn render(&self, with_pass: bool) -> String {
        let pass = |m: &MsTally| {
            if with_pass {
                format!(", passed {}", m.passed)
            } else {
                String::new()
            }
        };
        let total = self.up_to(u32::MAX);
        let per: Vec<String> = self
            .by_ms
            .iter()
            .map(|((_, ms), m)| format!("{ms} {} (generated {}{})", m.files, m.generated, pass(m)))
            .collect();
        let cum: Vec<String> = self
            .by_ms
            .keys()
            .filter(|(r, _)| *r != u32::MAX)
            .map(|(r, ms)| {
                let m = self.up_to(*r);
                format!(
                    "≤{ms} {} (handwritten {}{})",
                    m.files,
                    m.files - m.generated,
                    pass(&m)
                )
            })
            .collect();
        format!(
            "{READ_PREFIX}**: {} files{}; per milestone {}; cumulative {}",
            total.files,
            pass(&total),
            per.join(", "),
            cum.join(", ")
        )
    }
}

/// A scenario decides the exit code when its milestone is ≤ the gate milestone (`--milestone`).
/// Without a gate, all scenarios decide.
pub fn is_gating(milestone: &str, gate: Option<u32>) -> bool {
    match gate {
        None => true,
        Some(g) => milestone_rank(milestone).is_none_or(|m| m <= g),
    }
}

/// [`render`] with the duration of the scenario on the verdict line (`  => PASSED (2,3 s)`, W7 docs/m5/ci.md 7.7).
pub fn render_timed(r: &ScenarioReport, gating: bool, elapsed: std::time::Duration) -> String {
    let mut s = render(r, gating);
    if s.ends_with('\n') {
        s.pop();
    }
    let secs = format!("{:.1}", elapsed.as_secs_f64()).replace('.', ",");
    let _ = writeln!(s, " ({secs} s)");
    s
}

pub fn render(r: &ScenarioReport, gating: bool) -> String {
    let mut s = String::new();
    let _ = writeln!(
        s,
        "== {} ({}) as {}, {}",
        r.name,
        r.path.display(),
        r.user,
        r.milestone
    );
    if let Some(e) = &r.setup_error {
        let _ = writeln!(s, "  FAILED setup: {e}");
    }
    for (i, st) in r.steps.iter().enumerate() {
        let tag = match st.status {
            StepStatus::Pass => "PASS",
            StepStatus::Fail => "FAIL",
            StepStatus::Deviation => "DEV ",
        };
        let http = st
            .http
            .map(|(a, b)| format!(" [{a}/{b}]"))
            .unwrap_or_default();
        let dev = st
            .deviation
            .as_ref()
            .filter(|_| st.status == StepStatus::Deviation)
            .map(|d| format!(" ({d})"))
            .unwrap_or_default();
        let _ = writeln!(s, "  {tag}  {}. {}{http}{dev}", i + 1, st.name);
        for line in &st.lines {
            let _ = writeln!(s, "        {line}");
        }
    }
    let verdict = match (r.failed(), gating) {
        (false, _) => "PASSED",
        (true, true) => "FAILED",
        (true, false) => "FAILED (outside the gate milestone, does not affect the exit code)",
    };
    let _ = writeln!(s, "  => {verdict}");
    s
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Summary {
    pub scenarios: usize,
    pub passed: usize,
    pub failed_gating: usize,
    pub failed_other: usize,
    pub steps_pass: usize,
    pub steps_fail: usize,
    pub steps_dev: usize,
    pub failed_names: Vec<String>,
    /// Unique `read/**` scenarios that were run: name → (milestone, generated, passed in all
    /// rounds of `--repeat`).
    read: BTreeMap<String, (String, bool, bool)>,
    /// Scenarios above the gate milestone (report mode, M4-D3): name → passed in all rounds.
    above: BTreeMap<String, bool>,
    /// H5: Karat D-4 log lines per scenario (maximum across the rounds).
    d4: BTreeMap<String, usize>,
    /// H11 (E-18): steps with a 501 on side B, a 5xx only on side B, and a 5xx on both sides (replicated from the
    /// oracle).
    http5xx: Http5xx,
}

/// Steps with a 5xx (H11, E-18), `scenario#n name [a/b]`.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Http5xx {
    pub karat_501: BTreeSet<String>,
    pub karat_only: BTreeSet<String>,
    pub mimic: BTreeSet<String>,
}

impl Http5xx {
    /// Classifies one step: 501 on side B; 5xx on side B only; 5xx on both sides (not a 501 on side B).
    pub fn add(&mut self, scenario: &str, index: usize, step: &str, (a, b): (u16, u16)) {
        let id = format!("{scenario}#{} {step} [{a}/{b}]", index + 1);
        if b == 501 {
            self.karat_501.insert(id);
        } else if b >= 500 && a < 500 {
            self.karat_only.insert(id);
        } else if a >= 500 && b >= 500 {
            self.mimic.insert(id);
        }
    }
}

impl Summary {
    pub fn add(&mut self, r: &ScenarioReport, gating: bool) {
        if r.name.starts_with(READ_PREFIX) {
            let e = self
                .read
                .entry(r.name.clone())
                .or_insert_with(|| (r.milestone.clone(), r.generated, true));
            e.2 &= !r.failed();
        }
        self.scenarios += 1;
        if !gating {
            *self.above.entry(r.name.clone()).or_insert(true) &= !r.failed();
        }
        let d4 = crate::logattr::count_lines(&r.steps);
        if d4 > 0 {
            let e = self.d4.entry(r.name.clone()).or_default();
            *e = (*e).max(d4);
        }
        for (i, st) in r.steps.iter().enumerate() {
            if let Some(http) = st.http {
                self.http5xx.add(&r.name, i, &st.name, http);
            }
        }
        match (r.failed(), gating) {
            (false, _) => self.passed += 1,
            (true, true) => {
                self.failed_gating += 1;
                self.failed_names.push(r.name.clone());
            }
            (true, false) => self.failed_other += 1,
        }
        for st in &r.steps {
            match st.status {
                StepStatus::Pass => self.steps_pass += 1,
                StepStatus::Fail => self.steps_fail += 1,
                StepStatus::Deviation => self.steps_dev += 1,
            }
        }
    }

    pub fn ok(&self) -> bool {
        self.failed_gating == 0
    }

    pub fn render(&self) -> String {
        let mut s = format!(
            "Summary: {} scenarios: {} passed, {} failed",
            self.scenarios, self.passed, self.failed_gating
        );
        if self.failed_other > 0 {
            let _ = write!(
                s,
                ", {} failed outside the gate milestone",
                self.failed_other
            );
        }
        let _ = write!(
            s,
            "; steps: {} PASS, {} FAIL, {} DEV",
            self.steps_pass, self.steps_fail, self.steps_dev
        );
        if !self.failed_names.is_empty() {
            let _ = write!(s, "\nFailed: {}", self.failed_names.join(", "));
        }
        let tally = self.read_tally();
        if !tally.is_empty() {
            let _ = write!(s, "\n{}", tally.render(true));
        }
        s
    }

    /// Unique scenarios above the gate: `(total, passing)`.
    pub fn above_gate(&self) -> (usize, usize) {
        (
            self.above.len(),
            self.above.values().filter(|ok| **ok).count(),
        )
    }

    /// Number of D-4 lines (H5).
    pub fn d4_total(&self) -> usize {
        self.d4.values().sum()
    }

    pub fn http5xx(&self) -> &Http5xx {
        &self.http5xx
    }

    /// H5 summary: D-4 lines per scenario.
    pub fn render_d4(&self) -> String {
        let mut s = format!(
            "Karat D-4 log (H5): {} lines in {} scenarios",
            self.d4_total(),
            self.d4.len()
        );
        if !self.d4.is_empty() {
            let per: Vec<String> = self.d4.iter().map(|(n, c)| format!("{n} ({c})")).collect();
            let _ = write!(s, ": {}", per.join(", "));
        }
        s
    }

    /// H11 summary (E-18), printed separately from the pass/fail summary.
    pub fn render_5xx(&self) -> String {
        let h = &self.http5xx;
        let mut s = format!(
            "5xx (H11, E-18): 501 Karat {}, Karat-only 5xx {}, oracle-replicated 5xx {}",
            h.karat_501.len(),
            h.karat_only.len(),
            h.mimic.len()
        );
        for (label, set) in [
            ("501 Karat", &h.karat_501),
            ("Karat-only 5xx", &h.karat_only),
            ("oracle-replicated 5xx", &h.mimic),
        ] {
            for id in set {
                let _ = write!(s, "\n  {label}: {id}");
            }
        }
        s
    }

    /// `read/**` counter from the scenarios that were run.
    pub fn read_tally(&self) -> ReadTally {
        let mut t = ReadTally::default();
        for (name, (ms, generated, passed)) in &self.read {
            t.add(name, ms, *generated, *passed);
        }
        t
    }
}

/// Duration per scenario directory (M4-D3, G9): directory = the scenario name without the last segment.
#[derive(Debug, Default, Clone)]
pub struct DirDurations {
    by_dir: BTreeMap<String, (Duration, usize)>,
}

impl DirDurations {
    pub fn add(&mut self, scenario: &str, took: Duration) {
        let dir = scenario.rsplit_once('/').map_or("", |(d, _)| d);
        let e = self.by_dir.entry(dir.to_owned()).or_default();
        e.0 += took;
        e.1 += 1;
    }

    pub fn total(&self) -> Duration {
        self.by_dir.values().map(|(d, _)| *d).sum()
    }

    /// `Duration per directory: read/agg 1.2s (3), …; total …`.
    pub fn render(&self) -> String {
        let per: Vec<String> = self
            .by_dir
            .iter()
            .map(|(d, (t, n))| format!("{d} {:.1}s ({n})", t.as_secs_f64()))
            .collect();
        format!(
            "Duration per directory: {}; total {:.1}s",
            per.join(", "),
            self.total().as_secs_f64()
        )
    }

    /// TSV `dir<TAB>seconds<TAB>scenarios`.
    pub fn tsv(&self) -> String {
        self.by_dir
            .iter()
            .map(|(d, (t, n))| format!("{d}\t{:.3}\t{n}\n", t.as_secs_f64()))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runner::StepReport;
    use std::path::PathBuf;

    fn rep(status: StepStatus, milestone: &str) -> ScenarioReport {
        ScenarioReport {
            name: "desk/x".into(),
            path: PathBuf::from("scenarios/desk/x.yaml"),
            user: "Administrator".into(),
            milestone: milestone.into(),
            generated: false,
            setup_error: None,
            steps: vec![StepReport {
                name: "step".into(),
                status,
                http: Some((200, 501)),
                deviation: None,
                lines: vec!["status: oracle=200 karat=501".into()],
            }],
        }
    }

    #[test]
    fn gating_by_milestone() {
        assert!(is_gating("M1", None));
        assert!(is_gating("M1", Some(1)));
        assert!(!is_gating("M3", Some(1)));
    }

    /// W7: the verdict line carries the duration of the scenario (decimal comma), the rest of the report equals
    /// `render`.
    #[test]
    fn render_timed_adds_duration() {
        let r = rep(StepStatus::Pass, "M1");
        let plain = render(&r, true);
        let timed = render_timed(&r, true, std::time::Duration::from_millis(2_340));
        assert!(timed.ends_with("  => PASSED (2,3 s)\n"), "{timed}");
        assert_eq!(timed.replace(" (2,3 s)", ""), plain);
    }

    #[test]
    fn render_and_summary() {
        let r = rep(StepStatus::Fail, "M1");
        let text = render(&r, true);
        assert!(text.contains("FAIL  1. step [200/501]"), "{text}");
        assert!(text.contains("status: oracle=200 karat=501"));
        assert!(text.contains("=> FAILED"));
        let mut sum = Summary::default();
        sum.add(&r, true);
        sum.add(&rep(StepStatus::Fail, "M3"), false);
        sum.add(&rep(StepStatus::Pass, "M1"), true);
        assert!(!sum.ok());
        assert_eq!((sum.passed, sum.failed_gating, sum.failed_other), (1, 1, 1));
        assert!(sum.render().contains("1 failed outside the gate milestone"));
        // Without read/ scenarios there is no counter line.
        assert!(!sum.render().contains("read/**"));
    }

    #[test]
    fn summary_5xx_d4_and_above_gate() {
        let mut sum = Summary::default();
        let mut r = rep(StepStatus::Fail, "M4");
        r.steps.push(StepReport {
            name: "fake".into(),
            status: StepStatus::Pass,
            http: Some((500, 500)),
            deviation: None,
            lines: vec!["D4-LOG (report): GET /x: Karat M1: y".into()],
        });
        r.steps.push(StepReport {
            name: "karat-only".into(),
            status: StepStatus::Fail,
            http: Some((200, 502)),
            deviation: None,
            lines: vec!["FAILED D4-LOG: z".into()],
        });
        r.steps.push(StepReport {
            name: "without http".into(),
            status: StepStatus::Pass,
            http: None,
            deviation: None,
            lines: Vec::new(),
        });
        // Two rounds: counted once.
        sum.add(&r, false);
        sum.add(&r, false);
        sum.add(&rep(StepStatus::Pass, "M3"), true);
        assert_eq!(sum.above_gate(), (1, 0));
        assert_eq!(sum.d4_total(), 2);
        assert!(
            sum.render_d4().ends_with(": desk/x (2)"),
            "{}",
            sum.render_d4()
        );
        let h = sum.http5xx();
        assert_eq!(
            h.karat_501.iter().collect::<Vec<_>>(),
            ["desk/x#1 step [200/501]"]
        );
        assert_eq!(h.karat_only.len(), 1);
        assert_eq!(
            h.mimic.iter().collect::<Vec<_>>(),
            ["desk/x#2 fake [500/500]"]
        );
        let text = sum.render_5xx();
        assert!(
            text.starts_with(
                "5xx (H11, E-18): 501 Karat 1, Karat-only 5xx 1, oracle-replicated 5xx 1"
            ),
            "{text}"
        );
        assert!(text.contains("\n  Karat-only 5xx: desk/x#3 karat-only [200/502]"));
        let mut d = DirDurations::default();
        d.add("desk/limited/a", Duration::from_millis(1500));
        d.add("desk/limited/b", Duration::from_millis(500));
        d.add("read/c", Duration::from_secs(1));
        assert_eq!(
            d.render(),
            "Duration per directory: desk/limited 2.0s (2), read 1.0s (1); total 3.0s"
        );
        assert_eq!(d.tsv(), "desk/limited\t2.000\t2\nread\t1.000\t1\n");
    }

    fn read_rep(name: &str, ms: &str, generated: bool, ok: bool) -> ScenarioReport {
        let mut r = rep(
            if ok {
                StepStatus::Pass
            } else {
                StepStatus::Fail
            },
            ms,
        );
        r.name = name.into();
        r.generated = generated;
        r
    }

    #[test]
    fn read_tally_per_milestone_and_cumulative() {
        let mut sum = Summary::default();
        for round in 0..2 {
            sum.add(&read_rep("read/a", "M1", false, true), true);
            sum.add(&read_rep("read/perm/b", "M2", false, true), true);
            // Failed only in the second round: still counted as not passed.
            sum.add(&read_rep("read/filter/c", "M2", true, round == 0), true);
            sum.add(&read_rep("read/d", "M10", false, true), false);
            sum.add(&read_rep("desk/e", "M1", false, true), true);
        }
        let t = sum.read_tally();
        assert_eq!(
            t.up_to(2),
            MsTally {
                files: 3,
                generated: 1,
                passed: 2
            }
        );
        assert_eq!(t.up_to(u32::MAX).files, 4);
        let line = sum.render();
        assert!(
            line.contains(
                "read/**: 4 files, passed 3; per milestone M1 1 (generated 0, passed 1), \
                 M2 2 (generated 1, passed 1), M10 1 (generated 0, passed 1); \
                 cumulative ≤M1 1 (handwritten 1, passed 1), ≤M2 3 (handwritten 2, passed 2), \
                 ≤M10 4 (handwritten 3, passed 3)"
            ),
            "{line}"
        );
        // Version of --check without the number that passed.
        let mut s = ReadTally::default();
        s.add("read/a", "M2", false, false);
        s.add("www/a", "M2", false, false);
        assert_eq!(
            s.render(false),
            "read/**: 1 files; per milestone M2 1 (generated 0); cumulative ≤M2 1 (handwritten 1)"
        );
    }
}
