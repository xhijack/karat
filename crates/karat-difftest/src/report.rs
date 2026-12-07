//! Laporan teks per skenario dan ringkasan run.

use crate::runner::{ScenarioReport, StepStatus};
use crate::scenario::milestone_rank;
use std::fmt::Write;

/// Skenario menentukan exit code bila milestone-nya ≤ milestone gerbang (`--milestone`).
/// Tanpa gerbang, semua skenario menentukan.
pub fn is_gating(milestone: &str, gate: Option<u32>) -> bool {
    match gate {
        None => true,
        Some(g) => milestone_rank(milestone).is_none_or(|m| m <= g),
    }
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
        let _ = writeln!(s, "  GAGAL setup: {e}");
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
        (false, _) => "LULUS",
        (true, true) => "GAGAL",
        (true, false) => "GAGAL (di luar milestone gerbang, tidak menentukan exit code)",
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
}

impl Summary {
    pub fn add(&mut self, r: &ScenarioReport, gating: bool) {
        self.scenarios += 1;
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
            "Ringkasan: {} skenario: {} lulus, {} gagal",
            self.scenarios, self.passed, self.failed_gating
        );
        if self.failed_other > 0 {
            let _ = write!(s, ", {} gagal di luar milestone gerbang", self.failed_other);
        }
        let _ = write!(
            s,
            "; langkah: {} PASS, {} FAIL, {} DEV",
            self.steps_pass, self.steps_fail, self.steps_dev
        );
        if !self.failed_names.is_empty() {
            let _ = write!(s, "\nGagal: {}", self.failed_names.join(", "));
        }
        s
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
            setup_error: None,
            steps: vec![StepReport {
                name: "langkah".into(),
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

    #[test]
    fn render_and_summary() {
        let r = rep(StepStatus::Fail, "M1");
        let text = render(&r, true);
        assert!(text.contains("FAIL  1. langkah [200/501]"), "{text}");
        assert!(text.contains("status: oracle=200 karat=501"));
        assert!(text.contains("=> GAGAL"));
        let mut sum = Summary::default();
        sum.add(&r, true);
        sum.add(&rep(StepStatus::Fail, "M3"), false);
        sum.add(&rep(StepStatus::Pass, "M1"), true);
        assert!(!sum.ok());
        assert_eq!((sum.passed, sum.failed_gating, sum.failed_other), (1, 1, 1));
        assert!(sum.render().contains("1 gagal di luar milestone gerbang"));
    }
}
