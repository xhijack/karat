//! Acceptance 3 of M5 (M5-D2 item 3, U8 b, FR-JOB-3, DEV-53): two `karat schedule` and one `karat worker` over a
//! private DB from pristine (`KARAT_TEST_SITES`), SJT Cron `* * * * * */2` `frappe.deferred_insert.save_to_db` with
//! `create_log` 1, `scheduler_tick_interval` 1, 40 seconds; `SIGSTOP` to the leader at second 8 and `SIGCONT` at second
//! 22 (pause > L + 2 x tick, L = 10 seconds). The checker [`check`] proves I0-I4 from the logs of the three processes,
//! samples of the Redis lease holder (`<db>|karat:sched:leader`), and the Scheduled Job Log rows. The checker is tested
//! with synthetic data: a log without a takeover, a double execution, a missing slot without a merge note, and a new
//! log after disable must fail.
//!
//! The worker log carries no slot: an execution is paired with its enqueue through `job_id`
//! (`<site>||scheduled_job||<sjt>`) and time order. The `enqueue_scheduled` script refuses to enqueue while the same
//! job is still queued or running (upstream dedup `scheduled_job_type.py:is_job_in_queue`), so every execution belongs
//! to the last enqueue before it starts.
//!
//! The line `acceptance:3<TAB><ok|FAILED><TAB><metrics>` is written straight to stdout (not captured by the test
//! harness) and read by `scripts/report/ci-stats.py acceptance` from the log of the `rust-db` stage (O8,
//! `scripts/ci-acceptance-map.tsv`).
//!
//! ```text
//! KARAT_DB=karat_m5s20_sched KARAT_SITES_DIR=var/sites-karat_m5s20_sched scripts/karat-env.sh
//! KARAT_TEST_SITES=$PWD/var/sites-karat_m5s20_sched cargo test -p karat-cli --test scheduler_two_procs
//! ```
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::io::Write as _;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const SAVE_TO_DB: &str = "frappe.deferred_insert.save_to_db";
const CRON: &str = "* * * * * */2";
const TICK: f64 = 1.0;
const PERIOD: f64 = 2.0;
/// `L = max(3 x tick, 10 seconds)` (`karat_jobs::scheduler::lease_ms`).
const LEASE: f64 = 10.0;
/// Tolerance for process scheduling on a shared host (seconds).
const SLACK: f64 = 1.0;

// ---------------------------------------------------------------------------------------------------------------
// Time
// ---------------------------------------------------------------------------------------------------------------

/// Days since 1970-01-01 for a proleptic Gregorian date (the `days_from_civil` algorithm).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// `YYYY-MM-DD[T ]HH:MM:SS[.ffffff][Z]` as epoch seconds (the zone is ignored: the caller adds the offset itself).
fn parse_ts(s: &str) -> Option<f64> {
    let s = s.trim().trim_end_matches('Z');
    let (date, time) = s.split_once(['T', ' '])?;
    let mut d = date.split('-').map(|p| p.parse::<i64>());
    let (y, mo, da) = (d.next()?.ok()?, d.next()?.ok()?, d.next()?.ok()?);
    let (hms, frac) = time.split_once('.').unwrap_or((time, ""));
    let mut t = hms.split(':').map(|p| p.parse::<i64>());
    let (h, mi, se) = (t.next()?.ok()?, t.next()?.ok()?, t.next()?.ok()?);
    let frac = if frac.is_empty() {
        0.0
    } else {
        format!("0.{frac}").parse::<f64>().ok()?
    };
    let secs = days_from_civil(y, mo, da) * 86_400 + h * 3600 + mi * 60 + se;
    Some(secs as f64 + frac)
}

fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

/// Decimal number in Indonesian style (comma), one digit.
fn id1(x: f64) -> String {
    format!("{x:.1}").replace('.', ",")
}

// ---------------------------------------------------------------------------------------------------------------
// Events and invariant checker
// ---------------------------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Refusal {
    /// "slot rejected by the lease" (the script re-checks the lease token).
    Lease,
    /// "Skipped queueing ... because it was found in queue" (dedup upstream).
    Dedup,
    /// "slot already enqueued" (slot guard).
    Slot,
}

#[derive(Debug, Clone, PartialEq)]
enum Ev {
    /// "leader lease taken" (`acquired`) or "leader lease lost".
    Lease { proc: usize, t: f64, acquired: bool },
    /// "slot enqueued"; `slot` = UTC epoch seconds.
    Enq {
        proc: usize,
        t: f64,
        sjt: String,
        slot: f64,
        job_id: String,
    },
    Refused {
        proc: usize,
        t: f64,
        sjt: String,
        slot: f64,
        kind: Refusal,
    },
    /// End of one scheduler tick (debug "tick scheduler"): leader or not, duration of the tick in seconds.
    Tick {
        proc: usize,
        t: f64,
        leader: bool,
        dur: f64,
    },
    /// Worker "job started".
    Start { t: f64, job_id: String },
    /// Worker "job finished" (`ok` = status `finished`).
    Finish { t: f64, job_id: String, ok: bool },
}

/// Parameters and observations of one run.
#[derive(Debug, Clone)]
struct Run {
    sjt: String,
    job_id: String,
    /// The process that got `SIGSTOP` (index of the scheduler log).
    stopped: usize,
    t_stop: f64,
    t_cont: f64,
    /// `karat scheduler disable` finished.
    t_disable: f64,
    /// Samples of `<db>|karat:sched:leader` (time, index of the holding process).
    holders: Vec<(f64, Option<usize>)>,
    /// SJLs of `sjt`: (creation UTC, status), sorted by creation.
    sjl: Vec<(f64, String)>,
    /// Number of SJLs when the queue is empty after disable, then 5 seconds later (I4).
    sjl_after_drain: usize,
    sjl_after_quiet: usize,
}

#[derive(Debug, Clone, Default, PartialEq)]
struct Metrics {
    takeover_s: f64,
    enq_new_in_pause: usize,
    enq: usize,
    executed: usize,
    merged: usize,
    dedup: usize,
    sjl: usize,
    grid: usize,
}

impl Metrics {
    fn line(&self) -> String {
        format!(
            "I0 takeover {} s, replacement enqueues during the pause {}; I1/I2 {} grid slots: {} executed, {} merged \
             (dedup {}); enqueues {}, SJL {}",
            id1(self.takeover_s),
            self.enq_new_in_pause,
            self.grid,
            self.executed,
            self.merged,
            self.dedup,
            self.enq,
            self.sjl
        )
    }
}

/// Result of the checker. `safety` (I0 split-brain, I1, I3, I4, merging at the takeover) always fails the run. `live`
/// (time of the takeover, enqueue by the successor, lease release, I2 slots in the stable window) assumes a stable
/// window; if `disturbed` is not empty (a stuck scheduler tick or a slow worker job because the host is busy), the run
/// does not meet that precondition and is repeated, not counted as passed.
#[derive(Debug, Clone, Default)]
struct Verdict {
    m: Metrics,
    safety: Vec<String>,
    live: Vec<String>,
    disturbed: Vec<String>,
}

impl Verdict {
    /// All errors regardless of disturbance (synthetic tests).
    fn all(&self) -> Vec<String> {
        self.safety.iter().chain(&self.live).cloned().collect()
    }

    /// Errors that fail this run.
    fn failures(&self) -> Vec<String> {
        if self.disturbed.is_empty() {
            self.all()
        } else {
            self.safety.clone()
        }
    }

    /// The run was disturbed by the host and its liveness errors cannot be judged: repeat it.
    fn retry(&self) -> bool {
        self.safety.is_empty() && !self.live.is_empty() && !self.disturbed.is_empty()
    }
}

/// One execution: the enqueue (slot) with the worker start/finish paired to it.
#[derive(Debug, Clone)]
struct Exec {
    t_enq: f64,
    slot: f64,
    start: Option<f64>,
    finish: Option<(f64, bool)>,
}

fn same(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-3
}

/// Host disturbance: a tick longer than the tolerance, a gap between ticks of one process above tick + tolerance
/// (except the process that got `SIGSTOP`, during the pause), and a worker job longer than one grid period.
fn disturbances(run: &Run, evs: &[Ev]) -> Vec<String> {
    let mut out = Vec::new();
    for p in 0..2 {
        let ticks: Vec<(f64, f64)> = evs
            .iter()
            .filter_map(|e| match e {
                Ev::Tick { proc, t, dur, .. } if *proc == p && *t <= run.t_disable => {
                    Some((*t, *dur))
                }
                _ => None,
            })
            .collect();
        let paused =
            |a: f64, b: f64| p == run.stopped && a < run.t_cont + SLACK && b > run.t_stop - SLACK;
        for (t, dur) in &ticks {
            if *dur > SLACK && !paused(t - dur, *t) {
                out.push(format!(
                    "tick of process {p} ended at {t:.2} and took {dur:.2} s"
                ));
            }
        }
        for w in ticks.windows(2) {
            let (a, b) = (w[0].0, w[1].0);
            if b - a > TICK + SLACK && !paused(a, b) {
                out.push(format!("process {p} without a tick {a:.2}..{b:.2}"));
            }
        }
    }
    let mut start = None;
    for e in evs {
        match e {
            Ev::Start { t, job_id } if *job_id == run.job_id => start = Some(*t),
            Ev::Finish { t, job_id, .. } if *job_id == run.job_id => {
                if let Some(st) = start.take()
                    && t - st > PERIOD
                {
                    out.push(format!("worker job {st:.2}..{t:.2} took {:.2} s", t - st));
                }
            }
            _ => {}
        }
    }
    out
}

/// Checker for I0-I4 (M5-D2 item 3).
fn check(run: &Run, evs: &[Ev]) -> Verdict {
    let mut v = Verdict {
        disturbed: disturbances(run, evs),
        ..Verdict::default()
    };
    let other = 1 - run.stopped;

    // t0: the first lease is taken.
    let t0 = evs
        .iter()
        .filter_map(|e| match e {
            Ev::Lease {
                t, acquired: true, ..
            } => Some(*t),
            _ => None,
        })
        .fold(f64::INFINITY, f64::min);
    if !t0.is_finite() {
        v.live.push("I0: no leader lease was taken".to_owned());
        return v;
    }

    // ---- I0 takeover.
    let takeover = evs
        .iter()
        .filter_map(|e| match e {
            Ev::Lease {
                proc,
                t,
                acquired: true,
            } if *proc == other && *t > run.t_stop => Some(*t),
            _ => None,
        })
        .fold(f64::INFINITY, f64::min);
    let tk = if takeover.is_finite() {
        v.m.takeover_s = takeover - run.t_stop;
        if v.m.takeover_s > LEASE + TICK + SLACK {
            v.live.push(format!(
                "I0: takeover {:.2} s after SIGSTOP > L + tick ({LEASE} + {TICK}, tolerance {SLACK})",
                v.m.takeover_s
            ));
        }
        if takeover >= run.t_cont {
            v.live
                .push("I0: the takeover happened only after SIGCONT".to_owned());
        }
        let window: Vec<_> = run
            .holders
            .iter()
            .filter(|(t, _)| *t > takeover + 0.5 && *t < run.t_cont)
            .collect();
        if window.is_empty() {
            v.live.push(
                "I0: no sample of the Redis lease holder during the pause after the takeover"
                    .to_owned(),
            );
        }
        for (t, h) in window {
            if *h != Some(other) {
                v.live.push(format!(
                    "I0: the Redis lease holder at {t:.2} = {h:?}, not the replacement process {other}"
                ));
            }
        }
        takeover
    } else {
        v.live.push(format!(
            "I0: no takeover: process {other} did not take the lease after SIGSTOP of process {}",
            run.stopped
        ));
        f64::INFINITY
    };
    let mine = |e: &&Ev| match e {
        Ev::Enq { sjt, .. } | Ev::Refused { sjt, .. } => *sjt == run.sjt,
        Ev::Start { job_id, .. } | Ev::Finish { job_id, .. } => *job_id == run.job_id,
        Ev::Lease { .. } | Ev::Tick { .. } => true,
    };
    let evs: Vec<&Ev> = evs.iter().filter(mine).collect();
    v.m.enq_new_in_pause = evs
        .iter()
        .filter(|e| matches!(e, Ev::Enq { proc, t, .. } if *proc == other && *t >= tk && *t < run.t_cont))
        .count();
    if tk.is_finite() && v.m.enq_new_in_pause == 0 {
        v.live
            .push("I0: the replacement process enqueued no slot during the pause".to_owned());
    }
    let lost_after_cont = evs.iter().any(|e| {
        matches!(e, Ev::Lease { proc, t, acquired: false } if *proc == run.stopped && *t >= run.t_cont - 0.1)
    });
    if !lost_after_cont {
        v.live.push(format!(
            "I0: old process {} did not log the loss of the lease after SIGCONT",
            run.stopped
        ));
    }
    // The old process may only enqueue again after it validly takes the lease back (the successor stops renewing it); a
    // slot that the successor has already enqueued is caught by I1.
    let reacquired = |at: f64| {
        evs.iter().any(|e| {
            matches!(e, Ev::Lease { proc, t, acquired: true }
                if *proc == run.stopped && *t >= run.t_cont - 0.1 && *t <= at)
        })
    };
    for e in &evs {
        if let Ev::Enq { proc, t, slot, .. } = e
            && *proc == run.stopped
            && *t > run.t_stop + 0.2
            && !reacquired(*t)
        {
            v.safety.push(format!(
                "I0: old process {proc} enqueued slot {slot:.0} at {t:.2} after SIGSTOP without the lease"
            ));
        }
    }

    // ---- I1: at most one enqueue and one execution per slot.
    let mut execs: Vec<Exec> = evs
        .iter()
        .filter_map(|e| match e {
            Ev::Enq { t, slot, .. } => Some(Exec {
                t_enq: *t,
                slot: *slot,
                start: None,
                finish: None,
            }),
            _ => None,
        })
        .collect();
    execs.sort_by(|a, b| a.t_enq.total_cmp(&b.t_enq));
    v.m.enq = execs.len();
    let mut per_slot: BTreeMap<i64, usize> = BTreeMap::new();
    for x in &execs {
        *per_slot
            .entry((x.slot * 1000.0).round() as i64)
            .or_default() += 1;
    }
    for (s, n) in &per_slot {
        if *n > 1 {
            v.safety.push(format!(
                "I1: slot {} enqueued {n} times",
                *s as f64 / 1000.0
            ));
        }
    }
    let starts: Vec<f64> = evs
        .iter()
        .filter_map(|e| match e {
            Ev::Start { t, .. } => Some(*t),
            _ => None,
        })
        .collect();
    let finishes: Vec<(f64, bool)> = evs
        .iter()
        .filter_map(|e| match e {
            Ev::Finish { t, ok, .. } => Some((*t, *ok)),
            _ => None,
        })
        .collect();
    if let Some(first) = execs.first()
        && let Some(s) = starts.iter().find(|s| **s < first.t_enq - 0.05)
    {
        v.safety
            .push(format!("I1: execution at {s:.2} before the first enqueue"));
    }
    let n = execs.len();
    for k in 0..n {
        let lo = execs[k].t_enq - 0.05;
        let hi = execs.get(k + 1).map_or(f64::INFINITY, |x| x.t_enq - 0.05);
        let s: Vec<f64> = starts
            .iter()
            .copied()
            .filter(|t| *t >= lo && *t < hi)
            .collect();
        if s.len() > 1 {
            let after = if execs[k].t_enq >= run.t_cont {
                " (I3: after SIGCONT)"
            } else {
                ""
            };
            v.safety.push(format!(
                "I1: slot {:.0} executed {} times{after}",
                execs[k].slot,
                s.len()
            ));
        }
        if s.is_empty() {
            v.safety.push(format!(
                "I1: slot {:.0} enqueued at {:.2} without execution",
                execs[k].slot, execs[k].t_enq
            ));
        }
        if let Some(st) = s.first().copied() {
            execs[k].start = Some(st);
            execs[k].finish = finishes.iter().copied().find(|(t, _)| *t >= st && *t < hi);
        }
    }
    let executed: Vec<&Exec> = execs.iter().filter(|x| x.start.is_some()).collect();
    for x in &executed {
        match x.finish {
            None => v.safety.push(format!(
                "I1: the execution of slot {:.0} did not finish",
                x.slot
            )),
            Some((_, false)) => v
                .safety
                .push(format!("I1: the execution of slot {:.0} failed", x.slot)),
            Some(_) => {}
        }
    }
    // SJL: one per execution, `Complete`, created between the start and the finish of its execution.
    v.m.sjl = run.sjl.len();
    if run.sjl.len() != executed.len() {
        v.safety.push(format!(
            "I1: number of SJL {} != number of executed slots {}",
            run.sjl.len(),
            executed.len()
        ));
    } else {
        for (x, (c, status)) in executed.iter().zip(&run.sjl) {
            let st = x.start.unwrap_or(0.0);
            let fin = x.finish.map_or(f64::INFINITY, |f| f.0);
            if *c < st - SLACK || *c > fin + SLACK {
                v.safety.push(format!(
                    "I1: SJL {c:.2} outside the execution of slot {:.0} [{st:.2}, {fin:.2}]",
                    x.slot
                ));
            }
            if status != "Complete" {
                v.safety.push(format!(
                    "I1: the SJL of slot {:.0} has status {status}",
                    x.slot
                ));
            }
        }
    }

    // ---- I2: every grid slot in the stable window is executed exactly once or merged with a dedup note. Dedup note
    // per slot: the scheduler tried that slot while the job of the previous slot was still queued or running.
    let dedups: Vec<f64> = evs
        .iter()
        .filter_map(|e| match e {
            Ev::Refused {
                slot,
                kind: Refusal::Dedup,
                ..
            } => Some(*slot),
            _ => None,
        })
        .collect();
    v.m.dedup = dedups.len();
    // A slot g between two executed slots s_k < g < s_k+1 is validly merged if the execution of s_k only started
    // at/after g (`last_execution` is set at Start, so the next slot = the grid point after the start of s_k) and s_k
    // was delayed by the upstream dedup: there is a dedup note for s_k (the job of the previous slot was still queued
    // or running when s_k was due, or the job of s_k itself was still queued).
    let merged_ok = |g: f64| {
        executed
            .iter()
            .filter(|x| x.slot < g - 1e-3)
            .max_by(|a, b| a.slot.total_cmp(&b.slot))
            .is_some_and(|prev| {
                prev.start.is_some_and(|st| st >= g - 0.05)
                    && dedups.iter().any(|s| same(*s, prev.slot))
            })
    };
    let mut windows = vec![(t0 + PERIOD, run.t_stop)];
    if tk.is_finite() {
        windows.push((tk + TICK, run.t_disable - PERIOD));
    }
    for (lo, hi) in windows {
        let mut g = (lo / PERIOD).ceil() * PERIOD;
        while g < hi {
            v.m.grid += 1;
            let runs = executed.iter().filter(|x| same(x.slot, g)).count();
            if runs == 1 {
                v.m.executed += 1;
            } else if runs == 0 && merged_ok(g) {
                v.m.merged += 1;
            } else if runs == 0 {
                v.live.push(format!(
                    "I2: slot grid {g:.0} (stable window) is missing without a dedup merge record"
                ));
            }
            g += PERIOD;
        }
    }
    // Takeover window: at most one merged enqueue for the slots that were due while there was no leader.
    if tk.is_finite() {
        let merged_enq = execs
            .iter()
            .filter(|x| x.t_enq > run.t_stop + 0.2 && x.slot < tk)
            .count();
        if merged_enq > 1 {
            v.safety.push(format!(
                "I2: {merged_enq} merged enqueues in the takeover window [{:.2}, {:.2})",
                run.t_stop,
                tk + TICK
            ));
        }
    }

    // ---- I4: after disable there is no new enqueue and no new SJL.
    for x in &execs {
        if x.t_enq > run.t_disable + TICK + SLACK {
            v.safety.push(format!(
                "I4: slot {:.0} enqueued at {:.2} after scheduler disable ({:.2})",
                x.slot, x.t_enq, run.t_disable
            ));
        }
    }
    if run.sjl_after_quiet != run.sjl_after_drain {
        v.safety.push(format!(
            "I4: SJL grew from {} to {} within 5 seconds after scheduler disable",
            run.sjl_after_drain, run.sjl_after_quiet
        ));
    }
    v
}

// ---------------------------------------------------------------------------------------------------------------
// Parse log JSON `tracing-subscriber`
// ---------------------------------------------------------------------------------------------------------------

/// Scheduler event from one log line of process `proc`; `tz` is filled from `tz_offset_s` of the enqueue line.
fn parse_sched_line(proc: usize, line: &str, tz: &mut Option<f64>) -> Option<Ev> {
    let v = karat_core::json::orjson_loads(line).ok()?;
    let t = parse_ts(v.get("timestamp")?.as_str()?)?;
    let f = v.get("fields")?;
    let msg = f.get("message")?.as_str()?;
    let s = |k: &str| f.get(k).and_then(|x| x.as_str()).map(str::to_owned);
    let slot_local = f
        .get("slot_ms")
        .and_then(|x| x.as_i64())
        .map(|ms| ms as f64 / 1000.0);
    if let Some(off) = f.get("tz_offset_s").and_then(|x| x.as_i64()) {
        *tz = Some(off as f64);
    }
    match msg {
        "leader lease taken" => Some(Ev::Lease {
            proc,
            t,
            acquired: true,
        }),
        "leader lease lost" => Some(Ev::Lease {
            proc,
            t,
            acquired: false,
        }),
        "tick scheduler" => Some(Ev::Tick {
            proc,
            t,
            leader: f.get("leader").and_then(|x| x.as_bool()).unwrap_or(false),
            dur: f.get("dur_ms").and_then(|x| x.as_f64()).unwrap_or(0.0) / 1000.0,
        }),
        "slot enqueued" => Some(Ev::Enq {
            proc,
            t,
            sjt: s("sjt")?,
            slot: slot_local?,
            job_id: s("job_id")?,
        }),
        _ => {
            let kind = match f.get("kind").and_then(|x| x.as_str()) {
                Some("dedup") => Refusal::Dedup,
                Some("slot") => Refusal::Slot,
                _ if msg.starts_with("slot rejected by the lease") => Refusal::Lease,
                _ => return None,
            };
            Some(Ev::Refused {
                proc,
                t,
                sjt: s("sjt")?,
                slot: slot_local?,
                kind,
            })
        }
    }
}

fn parse_worker_line(line: &str) -> Option<Ev> {
    let v = karat_core::json::orjson_loads(line).ok()?;
    let t = parse_ts(v.get("timestamp")?.as_str()?)?;
    let f = v.get("fields")?;
    let job_id = f.get("job_id")?.as_str()?.to_owned();
    match f.get("message")?.as_str()? {
        "job started" => Some(Ev::Start { t, job_id }),
        "job finished" => Some(Ev::Finish {
            t,
            job_id,
            ok: f.get("status").and_then(|x| x.as_str()) == Some("finished"),
        }),
        _ => None,
    }
}

/// Events from the logs of the two schedulers and the worker; slots and SJL times are normalised to UTC through
/// `tz_offset_s`.
fn parse_logs(sched: [&str; 2], worker: &str) -> (Vec<Ev>, f64) {
    let mut tz = None;
    let mut evs = Vec::new();
    for (proc, text) in sched.iter().enumerate() {
        evs.extend(
            text.lines()
                .filter_map(|l| parse_sched_line(proc, l, &mut tz)),
        );
    }
    let off = tz.unwrap_or(0.0);
    for e in &mut evs {
        if let Ev::Enq { slot, .. } | Ev::Refused { slot, .. } = e {
            *slot -= off;
        }
    }
    evs.extend(worker.lines().filter_map(parse_worker_line));
    (evs, off)
}

// ---------------------------------------------------------------------------------------------------------------
// Tests of the checker with synthetic data
// ---------------------------------------------------------------------------------------------------------------

/// [`check`] with all errors (regardless of host disturbance).
fn chk(run: &Run, evs: &[Ev]) -> (Metrics, Vec<String>) {
    let v = check(run, evs);
    (v.m.clone(), v.all())
}

const SJT: &str = "sjt-x";
const JOB: &str = "s.localhost||scheduled_job||sjt-x";

fn enq(proc: usize, t: f64, slot: f64) -> Ev {
    Ev::Enq {
        proc,
        t,
        sjt: SJT.into(),
        slot,
        job_id: JOB.into(),
    }
}

fn exec(evs: &mut Vec<Ev>, sjl: &mut Vec<(f64, String)>, proc: usize, t: f64, slot: f64) {
    evs.push(enq(proc, t, slot));
    evs.push(Ev::Start {
        t: t + 0.05,
        job_id: JOB.into(),
    });
    evs.push(Ev::Finish {
        t: t + 0.3,
        job_id: JOB.into(),
        ok: true,
    });
    sjl.push((t + 0.1, "Complete".into()));
}

/// A correct synthetic run: A leads from 100, SIGSTOP 108.5, B takes the lease at 118.2 and enqueues one merged slot
/// (110), A wakes up at 122.5 and records the loss of the lease, disable at 140.
fn good() -> (Run, Vec<Ev>) {
    let mut evs = vec![Ev::Lease {
        proc: 0,
        t: 100.0,
        acquired: true,
    }];
    let mut sjl = Vec::new();
    for s in [100.0, 102.0, 104.0, 106.0, 108.0] {
        exec(&mut evs, &mut sjl, 0, s + 0.02, s);
    }
    evs.push(Ev::Lease {
        proc: 1,
        t: 118.2,
        acquired: true,
    });
    // Merged slot: next_grid(last_execution 108.07) = 110, enqueued at the takeover.
    exec(&mut evs, &mut sjl, 1, 118.21, 110.0);
    // next_grid(118,26) = 120.
    let mut s = 120.0;
    while s < 140.0 {
        exec(&mut evs, &mut sjl, 1, s + 0.02, s);
        s += 2.0;
    }
    evs.push(Ev::Lease {
        proc: 0,
        t: 123.0,
        acquired: false,
    });
    evs.push(Ev::Refused {
        proc: 0,
        t: 122.9,
        sjt: SJT.into(),
        slot: 122.0,
        kind: Refusal::Lease,
    });
    let holders = (0..80)
        .map(|i| {
            let t = 100.25 + f64::from(i) * 0.5;
            (t, Some(if t < 118.2 { 0 } else { 1 }))
        })
        .collect();
    let n = sjl.len();
    let run = Run {
        sjt: SJT.into(),
        job_id: JOB.into(),
        stopped: 0,
        t_stop: 108.5,
        t_cont: 122.5,
        t_disable: 140.0,
        holders,
        sjl,
        sjl_after_drain: n,
        sjl_after_quiet: n,
    };
    (run, evs)
}

#[test]
fn checker_passes_for_correct_synthetic_run() {
    let (run, evs) = good();
    let (m, errs) = chk(&run, &evs);
    assert!(errs.is_empty(), "{errs:#?}");
    assert!((m.takeover_s - 9.7).abs() < 1e-6, "{m:?}");
    // Merged slot 110 (118.21), 120, and 122 before SIGCONT 122.5.
    assert_eq!(m.enq_new_in_pause, 3);
    assert_eq!(m.merged, 0);
    assert_eq!(m.sjl, m.enq);
    assert!(m.line().starts_with("I0 takeover 9,7 s"), "{}", m.line());
}

#[test]
fn checker_fails_without_takeover() {
    let (mut run, evs) = good();
    // Log without a takeover: the second process never takes the lease.
    let evs: Vec<Ev> = evs
        .into_iter()
        .filter(|e| !matches!(e, Ev::Lease { proc: 1, .. }))
        .collect();
    run.holders.retain(|(t, _)| *t < 108.5);
    let (_, errs) = chk(&run, &evs);
    assert!(errs.iter().any(|e| e.contains("no takeover")), "{errs:#?}");
    // An old process that keeps enqueuing after SIGSTOP (never really stopped) fails too.
    let (run2, mut evs2) = good();
    evs2.push(enq(0, 124.05, 124.0));
    let (_, errs2) = chk(&run2, &evs2);
    assert!(
        errs2.iter().any(|e| e.contains("old process 0 enqueued")),
        "{errs2:#?}"
    );
    assert!(
        errs2.iter().any(|e| e.contains("I1: slot 124")),
        "{errs2:#?}"
    );
}

#[test]
fn checker_fails_on_double_execution_after_sigcont() {
    let (run, mut evs) = good();
    evs.push(Ev::Start {
        t: 126.2,
        job_id: JOB.into(),
    });
    evs.push(Ev::Finish {
        t: 126.4,
        job_id: JOB.into(),
        ok: true,
    });
    let (_, errs) = chk(&run, &evs);
    assert!(
        errs.iter()
            .any(|e| e.contains("slot 126 executed 2 times (I3: after SIGCONT)")),
        "{errs:#?}"
    );
}

#[test]
fn checker_fails_on_missing_slot_unless_merged_by_dedup() {
    let (mut run, evs) = good();
    // The job of slot 128 runs until 133.9: the scheduler records dedup for slot 130 (130.03-133.03), slot 130 is only
    // enqueued at 134.03 and starts at 134.08, so the next slot is 136; 132 and 134 are merged as upstream does.
    let mut evs: Vec<Ev> = evs
        .into_iter()
        .filter(|e| match e {
            Ev::Enq { slot, .. } => !(130.0..135.0).contains(slot),
            Ev::Start { t, .. } | Ev::Finish { t, .. } => !(130.0..135.0).contains(t),
            _ => true,
        })
        .collect();
    run.sjl.retain(|(t, _)| !(130.0..135.0).contains(t));
    for e in &mut evs {
        if let Ev::Finish { t, .. } = e
            && same(*t, 128.32)
        {
            *t = 133.9;
        }
    }
    let mut sjl = Vec::new();
    exec(&mut evs, &mut sjl, 1, 134.03, 130.0);
    run.sjl.extend(sjl);
    run.sjl.sort_by(|a, b| a.0.total_cmp(&b.0));
    run.sjl_after_drain = run.sjl.len();
    run.sjl_after_quiet = run.sjl.len();
    // Without the dedup note: 132 and 134 are missing without a merge note.
    let (_, errs) = chk(&run, &evs);
    assert!(
        errs.iter().any(|e| e.contains("slot grid 132")),
        "{errs:#?}"
    );
    assert!(
        errs.iter().any(|e| e.contains("slot grid 134")),
        "{errs:#?}"
    );
    for t in [130.03, 131.03, 132.03, 133.03] {
        evs.push(Ev::Refused {
            proc: 1,
            t,
            sjt: SJT.into(),
            slot: 130.0,
            kind: Refusal::Dedup,
        });
    }
    let (m, errs) = chk(&run, &evs);
    assert!(errs.is_empty(), "{errs:#?}");
    assert_eq!(m.merged, 2);
    assert_eq!(m.dedup, 4);
    // A dedup for another slot does not justify the merge.
    for e in &mut evs {
        if let Ev::Refused { slot, .. } = e {
            *slot = 128.0;
        }
    }
    let (_, errs) = chk(&run, &evs);
    assert!(
        errs.iter().any(|e| e.contains("slot grid 132")),
        "{errs:#?}"
    );
}

#[test]
fn checker_fails_on_new_log_after_disable() {
    let (mut run, mut evs) = good();
    run.sjl_after_quiet += 1;
    evs.push(enq(1, 143.0, 142.0));
    let (_, errs) = chk(&run, &evs);
    assert!(errs.iter().any(|e| e.contains("I4: SJL grew")), "{errs:#?}");
    assert!(
        errs.iter().any(|e| e.contains("I4: slot 142 enqueued")),
        "{errs:#?}"
    );
}

#[test]
fn old_process_may_enqueue_after_retaking_lease() {
    let (run, mut evs) = good();
    // The successor hangs after 130 (does not renew the lease); the old process validly takes the lease back at 141.
    evs.retain(|e| match e {
        Ev::Enq { t, .. } | Ev::Start { t, .. } | Ev::Finish { t, .. } => *t < 140.0,
        _ => true,
    });
    evs.push(Ev::Lease {
        proc: 0,
        t: 141.0,
        acquired: true,
    });
    let mut run = Run {
        t_disable: 150.0,
        ..run
    };
    let mut sjl = Vec::new();
    exec(&mut evs, &mut sjl, 0, 141.02, 140.0);
    run.sjl.retain(|(t, _)| *t < 140.0);
    run.sjl.extend(sjl);
    run.sjl_after_drain = run.sjl.len();
    run.sjl_after_quiet = run.sjl.len();
    let v = check(&run, &evs);
    assert!(v.safety.is_empty(), "{:#?}", v.safety);
    // Without a lease taken back, an enqueue by the old process is split-brain.
    evs.retain(|e| !matches!(e, Ev::Lease { proc: 0, t, .. } if same(*t, 141.0)));
    let v = check(&run, &evs);
    assert!(
        v.safety.iter().any(|e| e.contains("without the lease")),
        "{:#?}",
        v.safety
    );
}

#[test]
fn host_disturbed_run_is_retried_not_passed() {
    let (run, mut evs) = good();
    // A tick of the successor hangs for 7 seconds and slots 130-134 are missing: liveness errors, run disturbed,
    // repeated.
    for t in (101..140).map(f64::from) {
        let p = if t < 118.0 { 0 } else { 1 };
        if !(130.0..137.0).contains(&t) {
            evs.push(Ev::Tick {
                proc: p,
                t: t + 0.01,
                leader: true,
                dur: 0.01,
            });
        }
    }
    evs.retain(|e| match e {
        Ev::Enq { slot, .. } => !(130.0..135.0).contains(slot),
        Ev::Start { t, .. } | Ev::Finish { t, .. } => !(130.0..135.0).contains(t),
        _ => true,
    });
    let mut run = run;
    run.sjl.retain(|(t, _)| !(130.0..135.0).contains(t));
    run.sjl_after_drain = run.sjl.len();
    run.sjl_after_quiet = run.sjl.len();
    let v = check(&run, &evs);
    assert!(v.safety.is_empty(), "{:#?}", v.safety);
    assert!(
        v.live.iter().any(|e| e.contains("slot grid 130")),
        "{:#?}",
        v.live
    );
    assert!(
        v.disturbed
            .iter()
            .any(|e| e.contains("process 1 without a tick 129.01..137.01")),
        "{:#?}",
        v.disturbed
    );
    assert!(v.retry() && v.failures().is_empty());
    // Without a disturbance, the liveness errors fail the run.
    evs.retain(|e| !matches!(e, Ev::Tick { .. }));
    let v = check(&run, &evs);
    assert!(!v.retry() && !v.failures().is_empty());
}

#[test]
fn parse_time_and_log() {
    assert_eq!(parse_ts("1970-01-01T00:00:01Z"), Some(1.0));
    assert_eq!(parse_ts("2026-12-15T16:48:00.5Z"), Some(1_797_353_280.5));
    assert_eq!(parse_ts("2026-12-15 23:48:00"), Some(1_797_378_480.0));
    let a = r#"{"timestamp":"2026-12-15T16:48:00.945037Z","level":"INFO","fields":{"message":"slot enqueued","site":"s","sjt":"sjt-x","method":"m","slot":"2026-12-15 23:48:00","slot_ms":1797378480000,"tz_offset_s":25200,"job_id":"s||scheduled_job||sjt-x","queue":"default","queue_len":1,"token":"1:a"},"target":"scheduler"}
{"timestamp":"2026-12-15T16:48:03.5Z","level":"ERROR","fields":{"message":"Skipped queueing m because it was found in queue for s","site":"s","sjt":"sjt-x","slot":"2026-12-15 23:48:00","slot_ms":1797378480000,"kind":"dedup","token":"1:a"},"target":"scheduler"}
{"timestamp":"2026-12-15T16:48:04Z","level":"INFO","fields":{"message":"leader lease taken","site":"s","token":"1:a","previous":"","lease_ms":10000},"target":"scheduler"}"#;
    let w = r#"{"timestamp":"2026-12-15T16:48:01Z","level":"INFO","fields":{"message":"job started","site":"s","job_id":"s||scheduled_job||sjt-x","method":"m","queue":"default","attempts":1},"target":"karat_jobs::worker"}
{"timestamp":"2026-12-15T16:48:02Z","level":"INFO","fields":{"message":"job finished","job_id":"s||scheduled_job||sjt-x","method":"m","queue":"default","status":"finished","attempts":1,"retries":0,"ms":3},"target":"karat_jobs::worker"}"#;
    let (evs, off) = parse_logs([a, ""], w);
    assert_eq!(off, 25200.0);
    assert_eq!(evs.len(), 5);
    let Ev::Enq { slot, .. } = &evs[0] else {
        panic!("{evs:?}");
    };
    assert_eq!(*slot, parse_ts("2026-12-15T16:48:00Z").unwrap());
    assert!(matches!(
        evs[1],
        Ev::Refused {
            kind: Refusal::Dedup,
            ..
        }
    ));
    assert!(matches!(evs[2], Ev::Lease { acquired: true, .. }));
    assert!(matches!(evs[4], Ev::Finish { ok: true, .. }));
}

// ---------------------------------------------------------------------------------------------------------------
// Black-box test (gated by the DB)
// ---------------------------------------------------------------------------------------------------------------

/// DBs that this test must not change (the scheduler gets enabled, other SJTs are stopped for a while).
const REFUSED_DBS: [&str; 3] = ["karat_dev", "karat_difftest", "karat_pristine"];

struct Proc {
    child: Child,
    log: PathBuf,
}

impl Proc {
    fn text(&self) -> String {
        std::fs::read_to_string(&self.log).unwrap_or_default()
    }

    fn signal(&self, sig: &str) {
        let st = Command::new("kill")
            .args([sig, &self.child.id().to_string()])
            .status()
            .expect("kill");
        assert!(st.success(), "kill {sig} failed");
    }

    fn stop(mut self) {
        let _ = Command::new("kill")
            .args(["-CONT", &self.child.id().to_string()])
            .status();
        let _ = Command::new("kill")
            .args(["-TERM", &self.child.id().to_string()])
            .status();
        let until = now() + 15.0;
        while now() < until {
            if let Ok(Some(_)) = self.child.try_wait() {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct Env {
    bin: PathBuf,
    sites: PathBuf,
    apps: PathBuf,
    site: String,
    dir: PathBuf,
}

impl Env {
    fn cmd(&self) -> Command {
        let mut c = Command::new(&self.bin);
        c.arg("--sites")
            .arg(&self.sites)
            .arg("--apps")
            .arg(&self.apps)
            .env("RUST_LOG", "info,scheduler=debug")
            .env("KARAT_DB_MAX_CONNECTIONS", "4")
            .env("KARAT_JOBS_BACKEND", "redis")
            // The CI DB `karat_citest` (restored from the snapshot on every run) is among the DBs guarded against
            // worker/schedule.
            .env("ALLOW_KARAT_DEV", "1");
        c
    }

    fn spawn(&self, name: &str, args: &[&str]) -> Proc {
        let log = self.dir.join(format!("{name}.log"));
        let out = std::fs::File::create(&log).expect("log");
        let err = out.try_clone().expect("log");
        let child = self
            .cmd()
            .args(args)
            .stdin(Stdio::null())
            .stdout(out)
            .stderr(err)
            .spawn()
            .expect("spawn karat");
        Proc { child, log }
    }

    fn run(&self, args: &[&str]) -> String {
        let out = self
            .cmd()
            .arg("--site")
            .arg(&self.site)
            .args(args)
            .output()
            .expect("karat");
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        assert!(
            out.status.success(),
            "karat {args:?}: {text}{}",
            String::from_utf8_lossy(&out.stderr)
        );
        text
    }
}

/// Process token from the first log line `karat schedule started`.
fn token_of(text: &str) -> Option<String> {
    text.lines().find_map(|l| {
        let v = karat_core::json::orjson_loads(l).ok()?;
        let f = v.get("fields")?;
        (f.get("message")?.as_str()? == "karat schedule started")
            .then(|| f.get("token")?.as_str().map(str::to_owned))
            .flatten()
    })
}

async fn rows(
    site: &karat_core::Site,
    sql: &str,
    params: &[karat_core::Value],
) -> Vec<karat_db::Row> {
    let mut c = karat_db::detached::pool(site)
        .acquire()
        .await
        .expect("DB connection");
    karat_db::sql_conn(&mut c, sql, params).await.expect(sql)
}

async fn exec_sql(site: &karat_core::Site, sql: &str, params: &[karat_core::Value]) {
    let mut c = karat_db::detached::pool(site)
        .acquire()
        .await
        .expect("DB connection");
    karat_db::execute_conn(&mut c, sql, params)
        .await
        .expect(sql);
}

fn text(v: Option<&karat_core::Value>) -> Option<String> {
    use karat_core::Value;
    match v? {
        Value::Null => None,
        Value::Str(s) => Some(s.clone()),
        Value::Int(n) => Some(n.to_string()),
        Value::Float(f) => Some(f.to_string()),
        other => {
            let j = other.to_json();
            Some(j.as_str().map_or_else(|| j.to_string(), str::to_owned))
        }
    }
}

/// `now_datetime()` in the site's system time zone (System Settings `time_zone`, empty = Asia/Kolkata) as DB text.
async fn local_now(site: &karat_core::Site) -> String {
    let tz = rows(
        site,
        "select `value` from `tabSingles` where `doctype` = 'System Settings' and `field` = 'time_zone'",
        &[],
    )
    .await
    .first()
    .and_then(|r| text(r.get("value")))
    .filter(|t| !t.is_empty())
    .unwrap_or_else(|| "Asia/Kolkata".to_owned());
    let utc = karat_core::Clock::now_utc(&karat_core::SystemClock);
    let local = karat_core::clock::utc_to_zone(utc, &tz).expect("system time zone");
    karat_core::value::py_str_datetime(&local)
}

/// One attempt of 40 seconds: prepare the SJT, enable the scheduler, two schedulers + a worker, SIGSTOP/SIGCONT to the
/// leader, disable, let the queue drain, then check the logs.
async fn attempt(env: &Env, site: &karat_core::Site, db: &str, sjt: &str) -> Verdict {
    std::fs::create_dir_all(&env.dir).expect("dir log");
    site.cache
        .delete_pattern("karat:sched:*")
        .await
        .expect("redis");
    site.cache
        .delete_pattern("karat:jobs:*")
        .await
        .expect("redis");
    let now_local = local_now(site).await;
    exec_sql(
        site,
        "update `tabScheduled Job Type` set `stopped` = 0, `frequency` = 'Cron', `cron_format` = ?, \
         `create_log` = 1, `last_execution` = ? where `name` = ?",
        &[CRON.into(), now_local.into(), sjt.into()],
    )
    .await;
    exec_sql(
        site,
        "delete from `tabScheduled Job Log` where `scheduled_job_type` = ?",
        &[sjt.into()],
    )
    .await;
    let enabled = env.run(&["scheduler", "enable"]);
    assert!(
        enabled.contains(&format!("Scheduler is enabled for site {}", env.site)),
        "{enabled}"
    );
    let job_id = format!("{}||scheduled_job||{sjt}", env.site);

    // Processes: the worker, scheduler A (the first leader), then scheduler B.
    let worker = env.spawn("worker", &["worker"]);
    let a = env.spawn("schedule-a", &["schedule"]);
    let until = now() + 20.0;
    while !a.text().contains("leader lease taken") {
        assert!(
            now() < until,
            "scheduler A did not take the lease: {}",
            a.text()
        );
        std::thread::sleep(Duration::from_millis(100));
    }
    let t_start = now();
    let b = env.spawn("schedule-b", &["schedule"]);
    let sr = karat_jobs::scheduler::SchedRedis::new(
        karat_jobs::queue::RedisClients::default().get(karat_jobs::queue::redis_queue_url(site)),
        db.to_owned(),
    );
    let mut holders = Vec::new();
    let mut tokens: [Option<String>; 2] = [None, None];
    let sample = |holders: &mut Vec<(f64, Option<usize>)>,
                  tokens: &mut [Option<String>; 2],
                  h: Option<String>| {
        if tokens[0].is_none() {
            tokens[0] = token_of(&a.text());
        }
        if tokens[1].is_none() {
            tokens[1] = token_of(&b.text());
        }
        let who = h.and_then(|h| tokens.iter().position(|t| t.as_deref() == Some(h.as_str())));
        holders.push((now(), who));
        who
    };
    // Timetable: SIGSTOP at second 8, SIGCONT at second 22 (mid-second, between ticks), finish at second 40.
    let base = t_start.floor();
    let (t_stop_at, t_cont_at, t_end_at) = (base + 8.5, base + 22.5, base + 40.0);
    while now() < t_stop_at {
        let h = sr.holder().await.expect("holder");
        sample(&mut holders, &mut tokens, h);
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    let h = sr.holder().await.expect("holder");
    let leader = sample(&mut holders, &mut tokens, h).expect("leader before SIGSTOP");
    let procs = [&a, &b];
    let t_stop = now();
    procs[leader].signal("-STOP");
    while now() < t_cont_at {
        let h = sr.holder().await.expect("holder");
        sample(&mut holders, &mut tokens, h);
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    let t_cont = now();
    procs[leader].signal("-CONT");
    while now() < t_end_at {
        let h = sr.holder().await.expect("holder");
        sample(&mut holders, &mut tokens, h);
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    let disabled = env.run(&["scheduler", "disable"]);
    let t_disable = now();
    assert!(disabled.contains("Scheduler is disabled"), "{disabled}");

    // I4: wait until the queue is empty and the last job is done, then the SJLs do not grow for 5 seconds.
    let count_sjl = || async {
        rows(
            site,
            "select count(*) as `n` from `tabScheduled Job Log` where `scheduled_job_type` = ?",
            &[sjt.into()],
        )
        .await
        .first()
        .and_then(|r| text(r.get("n")))
        .unwrap_or_default()
    };
    let until = now() + 60.0;
    loop {
        let w = worker.text();
        let started = w.matches("\"job started\"").count();
        let done = w.matches("\"job finished\"").count();
        let mut queued = 0;
        for q in [
            karat_core::jobs::QueueName::Short,
            karat_core::jobs::QueueName::Default,
            karat_core::jobs::QueueName::Long,
        ] {
            queued += sr.queue_len(q).await.expect("queue_len");
        }
        if started == done && queued == 0 {
            break;
        }
        assert!(
            now() < until,
            "the queue is not empty 60 seconds after disable"
        );
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    let sjl_after_drain = count_sjl().await;
    tokio::time::sleep(Duration::from_secs(5)).await;
    let sjl_after_quiet = count_sjl().await;

    let (ta, tb, tw) = (a.text(), b.text(), worker.text());
    a.stop();
    b.stop();
    worker.stop();

    let (evs, tz) = parse_logs([&ta, &tb], &tw);
    let sjl = rows(
        site,
        "select cast(`creation` as char) as `c`, `status` from `tabScheduled Job Log` \
         where `scheduled_job_type` = ? order by `creation`",
        &[sjt.into()],
    )
    .await
    .iter()
    .filter_map(|r| {
        Some((
            parse_ts(&text(r.get("c"))?)? - tz,
            text(r.get("status")).unwrap_or_default(),
        ))
    })
    .collect();
    let run = Run {
        sjt: sjt.to_owned(),
        job_id,
        stopped: leader,
        t_stop,
        t_cont,
        t_disable,
        holders,
        sjl,
        sjl_after_drain: sjl_after_drain.parse().unwrap_or(0),
        sjl_after_quiet: sjl_after_quiet.parse().unwrap_or(usize::MAX),
    };
    check(&run, &evs)
}

/// Maximum number of attempts before a run that keeps being disturbed by the host is declared failed.
const ATTEMPTS: usize = 3;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn acceptance3_two_schedulers_one_worker() {
    let Ok(src) = std::env::var("KARAT_TEST_SITES") else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let src = PathBuf::from(src);
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let common_text = std::fs::read_to_string(src.join("common_site_config.json")).expect("common");
    let mut common = karat_core::json::orjson_loads(&common_text).expect("common json");
    let site_name = common
        .get("default_site")
        .and_then(|v| v.as_str())
        .unwrap_or("karat.localhost")
        .to_owned();

    // Temporary sites directory: the site config is copied, `scheduler_tick_interval` 1 only in the copy.
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("acceptance3-{}", std::process::id()));
    let sites_dir = dir.join("sites");
    std::fs::create_dir_all(sites_dir.join(&site_name)).expect("tmp");
    std::fs::copy(
        src.join(&site_name).join("site_config.json"),
        sites_dir.join(&site_name).join("site_config.json"),
    )
    .expect("site_config");
    common["scheduler_tick_interval"] = 1.into();
    std::fs::write(
        sites_dir.join("common_site_config.json"),
        karat_core::json::as_json(&common),
    )
    .expect("common");

    let sites = karat_db::Sites::new(sites_dir.clone());
    let site = sites.get(&site_name).await.expect("site");
    let db = site.config.str("db_name").unwrap_or_default().to_owned();
    assert!(
        !REFUSED_DBS.contains(&db.as_str()),
        "acceptance 3 changes DB {db}; use a private DB from pristine (scripts/karat-env.sh)"
    );

    // Test SJT: the standard `save_to_db` SJT is changed to a 2-second Cron with logging; other SJTs are stopped for a
    // while.
    let sjt_rows = rows(
        &site,
        "select `name`, `method`, `stopped`, `frequency`, `cron_format`, `create_log`, \
         cast(`last_execution` as char) as `last_execution` from `tabScheduled Job Type`",
        &[],
    )
    .await;
    let target = sjt_rows
        .iter()
        .find(|r| text(r.get("method")).as_deref() == Some(SAVE_TO_DB))
        .expect("SJT save_to_db");
    let sjt = text(target.get("name")).expect("SJT name");
    // The System Settings rows of `tabSingles` as they are (read order without ORDER BY, `modified`):
    // `karat scheduler enable/disable` rewrites `enable_scheduler` and `modified`
    // (`utils/scheduler.py:toggle_scheduler` -> `frappe.db.set_single_value`), so another DB test in the same DB
    // (`karat-meta --test dbutil_db` `get_singles_dict`, which comes later when the rust-db stage is not part of a
    // `ci.sh` run) sees a `modified` that differs from the oracle if the rows are not put back (G3 M5, same as
    // `tests/dev_smoke.rs`).
    let ss_rows = rows(
        &site,
        "select `field`, `value` from `tabSingles` where `doctype` = 'System Settings'",
        &[],
    )
    .await;
    let started_db = local_now(&site).await;
    exec_sql(
        &site,
        "update `tabScheduled Job Type` set `stopped` = 1 where `name` != ?",
        &[sjt.clone().into()],
    )
    .await;

    let mut outcome = None;
    let mut notes = Vec::new();
    for n in 1..=ATTEMPTS {
        let env = Env {
            bin: PathBuf::from(env!("CARGO_BIN_EXE_karat")),
            sites: sites_dir.clone(),
            apps: repo.join("var/apps"),
            site: site_name.clone(),
            dir: dir.join(format!("percobaan-{n}")),
        };
        let v = attempt(&env, &site, &db, &sjt).await;
        if v.retry() && n < ATTEMPTS {
            notes.push(format!(
                "attempt {n} disturbed by the host ({}; liveness not assessed: {})",
                v.disturbed.join(", "),
                v.live.join("; ")
            ));
            continue;
        }
        if !v.disturbed.is_empty() {
            notes.push(format!(
                "attempt {n} disturbed by the host: {}",
                v.disturbed.join(", ")
            ));
        }
        outcome = Some((n, v));
        break;
    }
    let (n, v) = outcome.expect("attempt");

    // Restore the SJTs, delete the test SJLs and the Redis keys of this DB.
    for r in &sjt_rows {
        let name = text(r.get("name")).unwrap_or_default();
        let col = |k: &str| r.get(k).cloned().unwrap_or(karat_core::Value::Null);
        exec_sql(
            &site,
            "update `tabScheduled Job Type` set `stopped` = ?, `frequency` = ?, `cron_format` = ?, \
             `create_log` = ?, `last_execution` = ? where `name` = ?",
            &[
                col("stopped"),
                col("frequency"),
                col("cron_format"),
                col("create_log"),
                col("last_execution"),
                name.into(),
            ],
        )
        .await;
    }
    exec_sql(
        &site,
        "delete from `tabScheduled Job Log` where `scheduled_job_type` = ? and `creation` >= ?",
        &[sjt.clone().into(), started_db.into()],
    )
    .await;
    // System Settings goes back to the original rows in the original order (delete, then insert again one by one), then
    // the L1 Single of other processes is dropped through the invalidation bus.
    exec_sql(
        &site,
        "delete from `tabSingles` where `doctype` = 'System Settings'",
        &[],
    )
    .await;
    for r in &ss_rows {
        exec_sql(
            &site,
            "insert into `tabSingles` (`doctype`, `field`, `value`) values ('System Settings', ?, ?)",
            &[
                r.get("field").cloned().unwrap_or(karat_core::Value::Null),
                r.get("value").cloned().unwrap_or(karat_core::Value::Null),
            ],
        )
        .await;
    }
    let _ = karat_db::singles::clear_cache(&site, "System Settings").await;
    site.cache
        .delete_pattern("karat:sched:*")
        .await
        .expect("redis");
    site.cache
        .delete_pattern("karat:jobs:*")
        .await
        .expect("redis");

    // A last run that is still disturbed and has liveness errors does not pass.
    let mut errs = v.failures();
    if v.retry() {
        errs.extend(v.live.iter().cloned());
        errs.push(format!("host disturbed in all {ATTEMPTS} attempts"));
    }
    let verdict = if errs.is_empty() { "ok" } else { "FAILED" };
    let line = format!("acceptance:3\t{verdict}\t{}; attempt {n}\n", v.m.line());
    let mut out = std::io::stdout();
    for note in &notes {
        let _ = writeln!(out, "acceptance 3: {note}");
    }
    let _ = out.write_all(line.as_bytes());
    let _ = out.flush();
    if errs.is_empty() {
        let _ = std::fs::remove_dir_all(&dir);
    }
    assert!(
        errs.is_empty(),
        "acceptance 3 failed ({}):\n{}\nlog: {}",
        v.m.line(),
        errs.join("\n"),
        dir.display()
    );
}
