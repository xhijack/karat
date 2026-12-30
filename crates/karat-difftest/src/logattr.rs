//! Attribution of Karat's D-4 log lines (H5, docs/m4/plan.md stage S3; M4-D3).
//!
//! A Karat D-4 stub writes `NotImplementedError: Karat M1: …` to the server log (tracing JSON,
//! `karat_http::pipeline`). The response of a stub can happen to equal the oracle after normalization, or the error
//! happens outside the response (an after-commit job), so the log is read per step: the log offset is recorded
//! before and after every step, and once more at the end of the scenario. Lines that appear before the first step
//! (setup login) are attributed to the first step, lines that appear before the next step (asynchronous effects) to
//! the previous step, and what is left at the end of the scenario to the last step.
//!
//! End of a scenario (O5, K-M5-58; ADR 0009 "Usulan O5"): with [`KaratLog::barrier`] the harness sends a marker
//! request ([`BARRIER_PATH`] with the header [`BARRIER_HEADER`]) to Karat. `karat serve` (env
//! `KARAT_LOG_BARRIER=1`, `karat_http::log_barrier`) waits until all of its registered tasks (the cycle of other
//! requests, after-response) are done and then writes the line [`BARRIER_MESSAGE`] before it answers, so once the
//! marker response arrives all lines from this scenario's tasks are in the log; worker jobs are proven done with
//! one zero reading of the Karat queue (a worker writes its error line before the ack). A missing marker line (a
//! server without the marker) or `idle=false` (a task still runs after Karat's wait limit) makes the last step fail
//! in strict mode ([`barrier_failure`]), and the harness then falls back to the pause [`END_PAUSE`]. Without
//! [`KaratLog::barrier`] (the way back `DIFFTEST_LOG_BARRIER=0`) and for scenarios with realtime steps (socket.io
//! handlers are not registered in Karat's tasks) the fixed pause [`END_PAUSE`] is used.
//!
//! Strictness (M4-D3): `--milestone` ≥ M4 and a gated scenario = a `FAILED D4-LOG` step (a DEV step stays DEV, and
//! its line is recorded as forgiven); otherwise a `D4-LOG (report)` line without a change of status. The parallel
//! test (`karat-difftest parallel`) and the property tests are not attributed.

use crate::report::is_gating;
use crate::runner::{StepReport, StepStatus};
use serde_json::Value;
use std::collections::BTreeMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Marker of a D-4 stub message (`karat_core` `NotImplementedError` "Karat M1: …").
pub const D4_MARK: &str = "Karat M1:";

/// Pause at the end of a scenario before the rest of the log is read (no marker, realtime scenario, or failed
/// marker).
pub const END_PAUSE: Duration = Duration::from_millis(200);

/// O5 marker request: `GET /api/method/ping` (Guest, no side effects) with the header [`BARRIER_HEADER`].
pub const BARRIER_PATH: &str = "/api/method/ping";
/// Header with the marker id (`karat_http::log_barrier::HEADER`).
pub const BARRIER_HEADER: &str = "X-Karat-Log-Barrier";
/// Message of the marker line (`karat_http::log_barrier::MESSAGE`).
pub const BARRIER_MESSAGE: &str = "log barrier";
/// Wait limit for the marker response: the task wait limit in Karat (`karat_http::tasks::DRAIN_TIMEOUT`, 30 s) + 10
/// s.
pub const BARRIER_TIMEOUT: Duration = Duration::from_secs(40);

/// The first gate milestone that is strict (M4-D3).
pub const STRICT_FROM: u32 = 4;

/// Prefix of a step report line.
pub const PREFIX_FAIL: &str = "FAILED D4-LOG";
pub const PREFIX_REPORT: &str = "D4-LOG (report)";
pub const PREFIX_EXCUSED: &str = "D4-LOG (excused";

/// Maximum length of the summary of one log line.
const MAX_SUMMARY: usize = 400;

/// Read limit per call (a log that grows unusually fast is read in pieces).
const MAX_READ: u64 = 16 * 1024 * 1024;

/// Configuration of `--karat-log` (env `DIFFTEST_KARAT_LOG`).
#[derive(Debug, Clone)]
pub struct KaratLog {
    pub path: PathBuf,
    /// Gate milestone of the run (`--milestone`); `None` = report mode.
    pub gate: Option<u32>,
    /// O5 (K-M5-58): end of a scenario through the marker request, not the pause [`END_PAUSE`] (`--log-barrier`, env
    /// `DIFFTEST_LOG_BARRIER`; `scripts/difftest.sh` turns it on together with `KARAT_LOG_BARRIER=1` for
    /// `karat serve`).
    pub barrier: bool,
}

impl KaratLog {
    /// Is a scenario with milestone `milestone` judged strictly?
    pub fn strict_for(&self, milestone: &str) -> bool {
        self.gate.is_some_and(|g| g >= STRICT_FROM) && is_gating(milestone, self.gate)
    }

    pub fn mode(&self) -> &'static str {
        if self.gate.is_some_and(|g| g >= STRICT_FROM) {
            "strict for gated scenarios"
        } else {
            "report"
        }
    }

    /// How the end of a scenario waits for the rest of the log (printed by `main.rs`).
    pub fn end_mode(&self) -> &'static str {
        if self.barrier {
            "O5 log barrier (marker request + Karat job queue; realtime still uses END_PAUSE)"
        } else {
            "END_PAUSE pause of 200 ms (no O5 log barrier)"
        }
    }
}

/// An O5 marker line found in the log.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BarrierMark {
    /// All registered Karat tasks were done before the line was written.
    pub idle: bool,
    /// Registered tasks that were still running when the line was written.
    pub pending: u64,
    /// Karat's invalidation bus has processed all messages that were published before the marker (K-M6-111).
    pub bus: bool,
}

/// The JSON log line of marker `id` (`fields.message` = [`BARRIER_MESSAGE`], `fields.log_barrier` = `id`), `None`
/// when `line` is not that marker. An `idle` or `bus` that cannot be read counts as false (fail closed).
pub fn barrier_mark(line: &str, id: &str) -> Option<BarrierMark> {
    if !line.contains(BARRIER_MESSAGE) || !line.contains(id) {
        return None;
    }
    let v: Value = serde_json::from_str(line).ok()?;
    let f = v.get("fields")?;
    if f.get("message").and_then(Value::as_str) != Some(BARRIER_MESSAGE)
        || f.get("log_barrier").and_then(Value::as_str) != Some(id)
    {
        return None;
    }
    Some(BarrierMark {
        idle: f.get("idle").and_then(Value::as_bool).unwrap_or(false),
        pending: f.get("pending").and_then(Value::as_u64).unwrap_or(0),
        bus: f.get("bus").and_then(Value::as_bool).unwrap_or(false),
    })
}

/// Report line of a failed O5 marker (`why`) for the last step: `FAILED D4-LOG` in strict mode, otherwise a report.
/// A failed marker means that late D-4 lines of this scenario may not have been read yet, so strict mode must not
/// be green.
pub fn barrier_failure(strict: bool, why: &str) -> String {
    let prefix = if strict { PREFIX_FAIL } else { PREFIX_REPORT };
    format!("{prefix}{}: {why} (O5, K-M5-58)", Phase::After.note())
}

/// Log tail reader: complete lines since the last offset.
#[derive(Debug)]
pub struct LogTail {
    path: PathBuf,
    offset: u64,
    partial: Vec<u8>,
    /// The first read failure (reported once).
    pub error: Option<String>,
}

impl LogTail {
    /// Start at the current end of the file (file does not exist yet = offset 0).
    pub fn at_end(path: &Path) -> Self {
        let offset = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
        LogTail {
            path: path.to_path_buf(),
            offset,
            partial: Vec::new(),
            error: None,
        }
    }

    /// New complete lines since the previous call. A file that shrank (truncated/replaced) is read from the start.
    pub fn read_new(&mut self) -> Vec<String> {
        match self.try_read() {
            Ok(lines) => lines,
            Err(e) => {
                self.error.get_or_insert(e);
                Vec::new()
            }
        }
    }

    fn try_read(&mut self) -> Result<Vec<String>, String> {
        let mut f = match std::fs::File::open(&self.path) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(format!("{}: {e}", self.path.display())),
        };
        let len = f
            .metadata()
            .map_err(|e| format!("{}: {e}", self.path.display()))?
            .len();
        if len < self.offset {
            self.offset = 0;
            self.partial.clear();
        }
        let mut lines = Vec::new();
        while self.offset < len {
            f.seek(SeekFrom::Start(self.offset))
                .map_err(|e| format!("{}: {e}", self.path.display()))?;
            let want = (len - self.offset).min(MAX_READ);
            let mut buf = Vec::new();
            let got = (&mut f)
                .take(want)
                .read_to_end(&mut buf)
                .map_err(|e| format!("{}: {e}", self.path.display()))?;
            if got == 0 {
                break;
            }
            self.offset += got as u64;
            self.partial.extend_from_slice(&buf);
            while let Some(pos) = self.partial.iter().position(|b| *b == b'\n') {
                let line: Vec<u8> = self.partial.drain(..=pos).collect();
                lines.push(String::from_utf8_lossy(&line[..pos]).into_owned());
            }
        }
        Ok(lines)
    }
}

/// Summary of a D-4 log line (`None` when it is not D-4). Tracing JSON: `<METHOD> <path>: <error>`; otherwise the
/// raw line.
pub fn d4_summary(line: &str) -> Option<String> {
    if !line.contains(D4_MARK) {
        return None;
    }
    let text = match serde_json::from_str::<Value>(line) {
        Ok(v) => {
            let s = |p: &str| v.pointer(p).and_then(Value::as_str);
            let msg = s("/fields/error")
                .or_else(|| s("/fields/message"))
                .unwrap_or(line);
            let path = s("/fields/path").or_else(|| s("/span/path"));
            match (s("/span/method"), path) {
                (Some(m), Some(p)) => format!("{m} {p}: {msg}"),
                (None, Some(p)) => format!("{p}: {msg}"),
                _ => msg.to_owned(),
            }
        }
        Err(_) => line.trim().to_owned(),
    };
    Some(truncate(&text, MAX_SUMMARY))
}

fn truncate(s: &str, max: usize) -> String {
    if s.len() <= max {
        return s.to_owned();
    }
    let mut end = max;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…", &s[..end])
}

/// Origin of a line relative to its target step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// Before the first step (scenario setup: login, reset).
    Setup,
    /// During the step.
    Step,
    /// After the step (before the next step, or in the pause at the end of the scenario).
    After,
}

impl Phase {
    fn note(self) -> &'static str {
        match self {
            Phase::Setup => " [scenario setup]",
            Phase::Step => "",
            Phase::After => " [after steps]",
        }
    }
}

/// D-4 lines per scenario step index.
#[derive(Debug, Default)]
pub struct Attribution {
    pub by_step: BTreeMap<usize, Vec<(Phase, String)>>,
}

impl Attribution {
    /// Record the log lines `lines` (only those that are D-4) for step `step`.
    pub fn add(&mut self, step: usize, phase: Phase, lines: &[String]) {
        for s in lines.iter().filter_map(|l| d4_summary(l)) {
            self.by_step.entry(step).or_default().push((phase, s));
        }
    }

    pub fn is_empty(&self) -> bool {
        self.by_step.is_empty()
    }
}

/// Apply the attribution to the step reports (`steps` = scenario steps, without the dbdiff step). `strict`: steps
/// that are not DEV become FAIL. Attribution for an index outside `steps` is returned as lines (for `setup_error`).
pub fn apply(steps: &mut [StepReport], attr: Attribution, strict: bool) -> Vec<String> {
    let mut orphan = Vec::new();
    for (i, found) in attr.by_step {
        let Some(st) = steps.get_mut(i) else {
            orphan.extend(
                found
                    .into_iter()
                    .map(|(p, s)| format!("{PREFIX_REPORT}{}: {s}", p.note())),
            );
            continue;
        };
        let prefix = match (strict, st.status) {
            (false, _) => PREFIX_REPORT.to_owned(),
            (true, StepStatus::Deviation) => format!(
                "{PREFIX_EXCUSED} {})",
                st.deviation.as_deref().unwrap_or("deviation")
            ),
            (true, _) => {
                st.status = StepStatus::Fail;
                PREFIX_FAIL.to_owned()
            }
        };
        for (p, s) in found {
            st.lines.push(format!("{prefix}{}: {s}", p.note()));
        }
    }
    orphan
}

/// Number of D-4 lines in the step reports (used by the run summary).
pub fn count_lines(steps: &[StepReport]) -> usize {
    steps
        .iter()
        .flat_map(|s| &s.lines)
        .filter(|l| is_d4_line(l))
        .count()
}

/// Report lines made by [`apply`].
pub fn is_d4_line(l: &str) -> bool {
    l.starts_with(PREFIX_FAIL) || l.starts_with(PREFIX_REPORT) || l.starts_with(PREFIX_EXCUSED)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use std::io::Write;

    const JSON_D4: &str = r#"{"timestamp":"2026-12-11T02:19:04.988329Z","level":"ERROR","fields":{"message":"exception","exc_type":"NotImplementedError","error":"NotImplementedError: Karat M1: field reportview berbentuk ekspresi SQL","path":"/api/resource/KT Simple"},"target":"karat_http::pipeline","span":{"method":"GET","path":"/api/resource/KT%20Simple","queries":0,"site":"karat.localhost","user":"user_limited@example.com","name":"request"}}"#;
    const JSON_OK: &str = r#"{"timestamp":"2026-12-11T02:19:05Z","level":"INFO","fields":{"message":"request selesai"},"target":"karat_http::pipeline"}"#;

    fn step(status: StepStatus, dev: Option<&str>) -> StepReport {
        StepReport {
            name: "x".into(),
            status,
            http: Some((200, 200)),
            deviation: dev.map(str::to_owned),
            lines: Vec::new(),
        }
    }

    #[test]
    fn json_and_raw_line_summary() {
        assert_eq!(
            d4_summary(JSON_D4).unwrap(),
            "GET /api/resource/KT Simple: NotImplementedError: Karat M1: field reportview berbentuk ekspresi SQL"
        );
        assert!(d4_summary(JSON_OK).is_none());
        assert_eq!(
            d4_summary("  ERROR Karat M1: mentah  ").unwrap(),
            "ERROR Karat M1: mentah"
        );
        let long = format!("Karat M1: {}", "é".repeat(400));
        let s = d4_summary(&long).unwrap();
        assert!(s.ends_with('…') && s.len() <= MAX_SUMMARY + '…'.len_utf8());
    }

    #[test]
    fn strict_gate_only_from_m4_and_when_gated() {
        let log = |gate| KaratLog {
            path: PathBuf::from("x"),
            gate,
            barrier: false,
        };
        assert!(!log(None).strict_for("M1"));
        assert!(!log(Some(3)).strict_for("M1"));
        assert!(log(Some(4)).strict_for("M3"));
        assert!(log(Some(4)).strict_for("M4"));
        // Scenarios above the gate are not gated: report only.
        assert!(!log(Some(4)).strict_for("M5"));
        assert_eq!(log(Some(3)).mode(), "report");
    }

    /// Fake log: lines are written bit by bit like a server does, including half-finished lines and file truncation.
    #[test]
    fn log_tail_per_step() {
        let dir = std::env::temp_dir().join(format!("karat-logattr-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("karat-serve.log");
        std::fs::write(&path, format!("{JSON_D4}\n")).unwrap();
        // Lines from before the scenario are not included.
        let mut tail = LogTail::at_end(&path);
        assert!(tail.read_new().is_empty());
        let mut f = std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap();
        write!(f, "{JSON_OK}\n{}", &JSON_D4[..20]).unwrap();
        assert_eq!(tail.read_new(), [JSON_OK]);
        writeln!(f, "{}", &JSON_D4[20..]).unwrap();
        assert_eq!(tail.read_new(), [JSON_D4]);
        drop(f);
        std::fs::write(&path, "Karat M1: baru\n").unwrap();
        assert_eq!(tail.read_new(), ["Karat M1: baru"]);
        assert!(tail.error.is_none());
        std::fs::remove_dir_all(&dir).unwrap();
        // File does not exist: empty without an error.
        let mut gone = LogTail::at_end(&dir.join("tidak-ada.log"));
        assert!(gone.read_new().is_empty() && gone.error.is_none());
    }

    #[test]
    fn strict_report_and_dev_attribution() {
        let mut attr = Attribution::default();
        attr.add(0, Phase::Setup, &[JSON_D4.to_owned(), JSON_OK.to_owned()]);
        attr.add(1, Phase::Step, &[JSON_D4.to_owned()]);
        attr.add(2, Phase::After, &[JSON_D4.to_owned()]);
        attr.add(9, Phase::After, &[JSON_D4.to_owned()]);
        assert!(!attr.is_empty());
        let mut steps = vec![
            step(StepStatus::Pass, None),
            step(StepStatus::Deviation, Some("DEV-31")),
            step(StepStatus::Pass, None),
            step(StepStatus::Pass, None),
        ];
        let orphan = apply(&mut steps, attr, true);
        assert_eq!(steps[0].status, StepStatus::Fail);
        assert!(steps[0].lines[0].starts_with("FAILED D4-LOG [scenario setup]: GET "));
        assert_eq!(steps[1].status, StepStatus::Deviation);
        assert!(steps[1].lines[0].starts_with("D4-LOG (excused DEV-31): "));
        assert_eq!(steps[2].status, StepStatus::Fail);
        assert!(steps[2].lines[0].starts_with("FAILED D4-LOG [after steps]: "));
        assert_eq!(steps[3].status, StepStatus::Pass);
        assert_eq!(orphan.len(), 1);
        assert_eq!(count_lines(&steps), 3);

        // Report mode: the status does not change.
        let mut attr = Attribution::default();
        attr.add(0, Phase::Step, &[JSON_D4.to_owned()]);
        let mut steps = vec![step(StepStatus::Pass, None)];
        assert!(apply(&mut steps, attr, false).is_empty());
        assert_eq!(steps[0].status, StepStatus::Pass);
        assert!(steps[0].lines[0].starts_with("D4-LOG (report): GET "));
        assert!(is_d4_line(&steps[0].lines[0]));
    }

    /// O5: Karat's marker line (the `tracing_subscriber` JSON shape of `karat_http::log_barrier::mark`) is recognized
    /// only for the exact id and message; an `idle` that is missing or not a bool = not idle (fail closed).
    #[test]
    fn o5_marker_line() {
        let line = |id: &str, idle: &str| {
            format!(
                r#"{{"timestamp":"2026-12-19T08:00:00.000000Z","level":"INFO","fields":{{"message":"log barrier","log_barrier":"{id}","idle":{idle},"pending":2}},"target":"karat_http::log_barrier","span":{{"method":"GET","path":"/api/method/ping","name":"request"}},"spans":[]}}"#
            )
        };
        assert_eq!(
            barrier_mark(&line("o5-1-7", "true"), "o5-1-7"),
            Some(BarrierMark {
                idle: true,
                pending: 2,
                bus: false
            })
        );
        assert_eq!(
            barrier_mark(&line("o5-1-7", "false"), "o5-1-7").map(|m| m.idle),
            Some(false)
        );
        assert_eq!(
            barrier_mark(&line("o5-1-7", "\"ya\""), "o5-1-7").map(|m| m.idle),
            Some(false)
        );
        let bus = line("o5-1-7", "true").replace(r#""idle""#, r#""bus":true,"idle""#);
        assert!(barrier_mark(&bus, "o5-1-7").is_some_and(|m| m.bus));
        // Another id (an earlier scenario) or an id that is only a prefix: not this marker.
        assert_eq!(barrier_mark(&line("o5-1-7", "true"), "o5-1-8"), None);
        assert_eq!(barrier_mark(&line("o5-1-71", "true"), "o5-1-7"), None);
        assert_eq!(barrier_mark(JSON_OK, "o5-1-7"), None);
        assert_eq!(barrier_mark("log barrier o5-1-7", "o5-1-7"), None);
        assert_eq!(
            barrier_failure(true, "x"),
            "FAILED D4-LOG [after steps]: x (O5, K-M5-58)"
        );
        assert!(barrier_failure(false, "x").starts_with(PREFIX_REPORT));
        assert!(is_d4_line(&barrier_failure(true, "x")));
    }

    /// O5 contract with `karat-http` (without a dependency between the crates): the marker's message, header, and path
    /// equal `crates/karat-http/src/log_barrier.rs`.
    #[test]
    fn marker_contract_with_karat_http() {
        let src = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../karat-http/src/log_barrier.rs"
        ));
        assert!(src.contains(&format!("pub const MESSAGE: &str = \"{BARRIER_MESSAGE}\";")));
        assert!(src.contains(&format!(
            "pub const HEADER: &str = \"{}\";",
            BARRIER_HEADER.to_ascii_lowercase()
        )));
        assert!(src.contains("pub const ENV: &str = \"KARAT_LOG_BARRIER\";"));
        assert!(src.contains(&format!("`{} {BARRIER_PATH}`", "GET")));
        assert!(src.contains("        bus,\n"));
    }
}
