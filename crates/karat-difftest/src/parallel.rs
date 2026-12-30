//! `karat-difftest parallel` (H9, docs/m3/plan.md M3-D13 item 3, docs/m3/suite.md 2.5, docs/m3/naming.md 2.7).
//!
//! N concurrent inserts (`POST /api/resource/<DocType>`, one TCP connection per request, all tasks released
//! together) on one series key, then a check of the result against the target DB. Upstream locks the `tabSeries`
//! row with `SELECT … FOR UPDATE` in the request's transaction (`model/naming.py: getseries`), without a retry;
//! 1020/1213 is answered with 500 `QueryDeadlockError` (`database/mariadb/database.py: is_deadlocked`) and the
//! increment is rolled back too.
//!
//! | Variant | Auth | DocType, key | Gate |
//! | --- | --- | --- | --- |
//! | P1 | Administrator session | KT Series `KT-.####` (existing key) | N/N 2xx; on Karat also warm-up (K-M5-77) |
//! | P2 | Administrator session | KT Series `E2E-PAR-<uniq>-.####` (new key) | recorded |
//! | P3 | `user_limited` token | KT Submittable `KTS-.#####` | recorded (oracle: some 500 1020) |
//! | P4 | `user_limited` session | KT Submittable `KTS-.#####` | recorded |
//!
//! Invariants that are always checked (a violation = exit 1 in every variant): no duplicate names; the names of the
//! successful inserts = `{initial+1 … initial+success}` without gaps; `tabSeries.current` = initial + success; new
//! rows in the DB = the names of the successful inserts. These variants write the default series counters (`KT-`,
//! `KTS-`): against the oracle only in a CI window with a restore.

use crate::http::{CookieJar, HttpRequest, Target, send};
use crate::scenario::default_password;
use serde_json::{Value, json};
use sqlx::mysql::MySqlConnection;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

/// Variant of the parallel test.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum Variant {
    P1,
    P2,
    P3,
    P4,
}

/// How a request is authenticated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Auth {
    /// One login (`/api/method/login`), all requests use the same session cookie.
    Session { user: String },
    /// `Authorization: token <key>:<secret>` (`auth.py: validate_auth_via_api_keys`).
    Token {
        user: String,
        key: String,
        secret: String,
    },
}

impl Auth {
    fn describe(&self) -> String {
        match self {
            Auth::Session { user } => format!("session {user}"),
            Auth::Token { user, .. } => format!("token {user}"),
        }
    }
}

/// Plan of one variant.
#[derive(Debug, Clone)]
pub struct Plan {
    pub variant: Variant,
    pub doctype: String,
    pub auth: Auth,
    /// The `naming_series` that is sent (`None`: the DocType's default).
    pub naming_series: Option<String>,
    /// Key of the `tabSeries` row (the prefix before `.###`).
    pub key: String,
    pub digits: usize,
    /// Title of the i-th document: `<title_prefix><i>` (`e2e-par-<uniq>-`).
    pub title_prefix: String,
    /// All requests must be 2xx (gate of P1).
    pub all_success: bool,
    /// Body of one warm-up insert (not counted) before the initial `tabSeries` is read; `None` turns it off
    /// (`DIFFTEST_PARALLEL_WARMUP=0`). Its title is `e2e-parwarm-<uniq>` (outside `title_prefix`); P2 uses another key,
    /// `E2E-PARW-<uniq>-`, so that the key of P2 stays new. The reason: after an `isolation: reset` scenario (FLUSHALL
    /// of the oracle cache, `PUBLISH all` on Karat) the first request loads the meta inside the transaction before
    /// `getseries … FOR UPDATE`, so the oracle itself answers some requests with 500 `QueryDeadlockError` (1020,
    /// `innodb_snapshot_isolation`). The P1 gate measures the steady state, the same as an oracle with a warm cache.
    pub warmup: Option<Value>,
    /// Concurrent warm-up rounds after the warm-up insert (G3-fix-d; 0 = none): rounds of [`WARMUP_WIDTH`] inserts with
    /// the body `warmup` released together, repeated until one round (at the earliest round [`WARMUP_MIN_ROUNDS`]) is
    /// entirely 2xx, for at most this many rounds. The reason: one insert only warms up one gunicorn worker process of
    /// the oracle (2 workers x 4 threads). Per-process caches that do not go through Redis, mainly the controller class
    /// (`frappe/model/document.py: get_controller` -> `import_controller` reads `tabDocType` through
    /// `frappe.db.get_value`), are emptied in all workers by `frappe.clear_cache(doctype=…)`
    /// (`cache_manager.py: clear_doctype_cache` -> `ClientCache.erase_persistent_caches`, message
    /// `clear_persistent_cache`), e.g. after a KT Series Custom DocPerm is saved. A request in a cold worker opens its
    /// read view before `getseries … FOR UPDATE` and is then answered with 500 1020 (proven on the G3 OE: after
    /// `clear_cache(doctype="KT Series")` P1 gave 46/50 with one warm-up insert). Only for the gated variant (P1).
    pub warmup_rounds: usize,
    /// The warm-up is judged too (K-M5-77, review G4 G4E-4, revises K-M5-55): the warm-up insert and every concurrent
    /// round must be entirely 2xx, failures go into `Verdict::gate`. Set by [`Plan::for_target`]: only the gated
    /// variant against Karat. The reason for a warm-up (cold per-worker gunicorn caches) only applies to the oracle;
    /// without this judgment, a Karat failure in the first cold burst stays hidden in the "not counted" line.
    pub warmup_gated: bool,
}

/// Number of inserts per concurrent warm-up round: twice the oracle's gunicorn `workers x threads` (K18: 8), so
/// that every worker receives a request in the same round.
pub const WARMUP_WIDTH: usize = 16;
/// Minimum number of concurrent warm-up rounds before stopping is allowed (a round that is entirely 2xx did not
/// necessarily reach every worker; with two rounds the chance of a worker without a request is negligible).
pub const WARMUP_MIN_ROUNDS: usize = 2;

impl Variant {
    pub fn label(self) -> &'static str {
        match self {
            Variant::P1 => "P1",
            Variant::P2 => "P2",
            Variant::P3 => "P3",
            Variant::P4 => "P4",
        }
    }

    /// Plan of a variant; `uniq` = run marker (digits only), used in the titles and in the new key of P2.
    pub fn plan(self, uniq: &str) -> Plan {
        let title_prefix = format!("e2e-par-{uniq}-");
        let admin = Auth::Session {
            user: "Administrator".into(),
        };
        match self {
            Variant::P1 => Plan {
                variant: self,
                doctype: "KT Series".into(),
                auth: admin,
                naming_series: Some("KT-.####".into()),
                key: "KT-".into(),
                digits: 4,
                title_prefix,
                all_success: true,
                warmup: Some(warmup_body(uniq, Some("KT-.####"))),
                warmup_rounds: 6,
                warmup_gated: false,
            },
            Variant::P2 => Plan {
                variant: self,
                doctype: "KT Series".into(),
                auth: admin,
                naming_series: Some(format!("E2E-PAR-{uniq}-.####")),
                key: format!("E2E-PAR-{uniq}-"),
                digits: 4,
                title_prefix,
                all_success: false,
                warmup: Some(warmup_body(uniq, Some(&format!("E2E-PARW-{uniq}-.####")))),
                warmup_rounds: 0,
                warmup_gated: false,
            },
            Variant::P3 => Plan {
                variant: self,
                doctype: "KT Submittable".into(),
                auth: Auth::Token {
                    user: "user_limited@example.com".into(),
                    key: std::env::var("DIFFTEST_LIMITED_API_KEY")
                        .unwrap_or_else(|_| "ktlimitedkey001".into()),
                    secret: std::env::var("DIFFTEST_LIMITED_API_SECRET")
                        .unwrap_or_else(|_| "ktlimitedsec001".into()),
                },
                naming_series: None,
                key: "KTS-".into(),
                digits: 5,
                title_prefix,
                all_success: false,
                warmup: Some(warmup_body(uniq, None)),
                warmup_rounds: 0,
                warmup_gated: false,
            },
            Variant::P4 => Plan {
                variant: self,
                doctype: "KT Submittable".into(),
                auth: Auth::Session {
                    user: "user_limited@example.com".into(),
                },
                naming_series: None,
                key: "KTS-".into(),
                digits: 5,
                title_prefix,
                all_success: false,
                warmup: Some(warmup_body(uniq, None)),
                warmup_rounds: 0,
                warmup_gated: false,
            },
        }
    }
}

/// Body of the warm-up insert: a title outside the `title_prefix` of any variant.
fn warmup_body(uniq: &str, naming_series: Option<&str>) -> Value {
    let mut b = json!({ "title": format!("e2e-parwarm-{uniq}") });
    if let (Some(ns), Some(o)) = (naming_series, b.as_object_mut()) {
        o.insert("naming_series".into(), json!(ns));
    }
    b
}

impl Plan {
    /// Plan for the target of `parallel --target`: against Karat (`karat` = true) the warm-up of the gated variant (P1)
    /// is judged too (K-M5-77 G4E-4); against the oracle it is still not counted (K-M5-55: the oracle itself answers
    /// some 500 1020 in a cold worker).
    pub fn for_target(mut self, karat: bool) -> Self {
        self.warmup_gated = karat && self.all_success && self.warmup.is_some();
        self
    }

    fn body(&self, i: usize) -> Value {
        let mut b = json!({ "title": format!("{}{i}", self.title_prefix) });
        if let (Some(ns), Some(o)) = (&self.naming_series, b.as_object_mut()) {
            o.insert("naming_series".into(), json!(ns));
        }
        b
    }

    fn table(&self) -> String {
        format!("tab{}", self.doctype)
    }
}

/// Result of one request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    /// HTTP status, or `None` when it failed before a response (connection, timeout).
    pub status: Option<u16>,
    /// `data.name` of a 2xx response.
    pub name: Option<String>,
    /// `exc_type` of a failed response, or the message of a connection failure.
    pub error: Option<String>,
    /// Details of a failed response (G3-fix-d): the last line of the traceback (`exception`) and the deepest frame of
    /// `exc`, which the v1 oracle sends when tracebacks are allowed (`frappe/utils/response.py: report_error`,
    /// `is_traceback_allowed`: System Settings `allow_error_traceback` and a System User). `None` when there are none.
    pub detail: Option<String>,
}

impl Outcome {
    fn ok(&self) -> bool {
        self.status.is_some_and(|s| (200..300).contains(&s))
    }
}

/// Input of the judgment: the state of the DB before/after and the request results.
#[derive(Debug, Clone, Default)]
pub struct Observed {
    /// Result of the warm-up insert (`None`: not run). Not judged.
    pub warmup: Option<Outcome>,
    /// Concurrent warm-up rounds: (number of 2xx, number of requests) per round. Not judged.
    pub warmup_rounds: Vec<(usize, usize)>,
    /// `tabSeries.current` before (`None`: the key does not exist yet = 0), read after the warm-up.
    pub start: Option<i64>,
    pub end: Option<i64>,
    /// Names of the documents with the title `title_prefix*` in the DB after the test.
    pub db_names: Vec<String>,
    pub outcomes: Vec<Outcome>,
    pub elapsed: Duration,
}

/// Judgment of one variant.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Verdict {
    /// Invariant violations (duplicate names, gaps, counter, DB rows).
    pub violations: Vec<String>,
    /// Gate failures of the variant (P1: not everything 2xx).
    pub gate: Vec<String>,
    pub success: usize,
    /// Failures per class: `"<status> <exc_type>"` → count.
    pub failures: BTreeMap<String, usize>,
    /// Failure details (`Outcome::detail`) → count; only printed, not judged.
    pub details: BTreeMap<String, usize>,
}

impl Verdict {
    pub fn ok(&self) -> bool {
        self.violations.is_empty() && self.gate.is_empty()
    }
}

/// Judges the results against the invariants and the gate of the variant.
pub fn judge(plan: &Plan, n: usize, o: &Observed) -> Verdict {
    let mut v = Verdict::default();
    let mut names: Vec<&str> = Vec::new();
    for out in &o.outcomes {
        if out.ok() {
            v.success += 1;
            match &out.name {
                Some(name) => names.push(name),
                None => v
                    .violations
                    .push("2xx response without data.name".to_owned()),
            }
        } else {
            let class = format!(
                "{} {}",
                out.status.map_or_else(|| "-".to_owned(), |s| s.to_string()),
                out.error.as_deref().unwrap_or("?")
            );
            *v.failures.entry(class).or_default() += 1;
            if let Some(d) = &out.detail {
                *v.details.entry(d.clone()).or_default() += 1;
            }
        }
    }
    let unique: BTreeSet<&str> = names.iter().copied().collect();
    if unique.len() != names.len() {
        let mut seen = BTreeSet::new();
        let dups: BTreeSet<&str> = names.iter().copied().filter(|n| !seen.insert(*n)).collect();
        v.violations.push(format!(
            "duplicate names: {}",
            dups.into_iter().collect::<Vec<_>>().join(", ")
        ));
    }
    let start = o.start.unwrap_or(0);
    let expected: BTreeSet<String> = (1..=v.success as i64)
        .map(|k| format!("{}{:0w$}", plan.key, start + k, w = plan.digits))
        .collect();
    let got: BTreeSet<String> = unique.iter().map(|s| (*s).to_owned()).collect();
    if got != expected {
        let missing: Vec<&String> = expected.difference(&got).collect();
        let extra: Vec<&String> = got.difference(&expected).collect();
        v.violations.push(format!(
            "successful names are not {}{:0w$}..+{} without gaps: missing {missing:?}, out of sequence {extra:?}",
            plan.key,
            start + 1,
            v.success,
            w = plan.digits
        ));
    }
    let end = o.end.unwrap_or(0);
    if end != start + v.success as i64 {
        v.violations.push(format!(
            "tabSeries.current `{}` {} -> {} (must be {})",
            plan.key,
            start,
            end,
            start + v.success as i64
        ));
    }
    let db: BTreeSet<String> = o.db_names.iter().cloned().collect();
    // One DB row per successful response: a duplicate name in the responses must not be hidden by a single row.
    if db.len() != o.db_names.len() || o.db_names.len() != names.len() || db != got {
        v.violations.push(format!(
            "DB rows ({}) differ from the successful names ({})",
            o.db_names.len(),
            names.len()
        ));
    }
    if plan.all_success && v.success != n {
        v.gate
            .push(format!("only {}/{n} requests 2xx (gate: all)", v.success));
    }
    if plan.warmup_gated {
        if let Some(w) = o.warmup.as_ref().filter(|w| !w.ok()) {
            v.gate.push(format!(
                "warm-up insert {} {} (Karat warm-up gate: 2xx)",
                w.status.map_or_else(|| "-".to_owned(), |x| x.to_string()),
                w.error.as_deref().unwrap_or("?")
            ));
        }
        for (i, (ok, all)) in o.warmup_rounds.iter().enumerate() {
            if ok != all {
                v.gate.push(format!(
                    "concurrent warm-up round {} only {ok}/{all} 2xx (Karat warm-up gate: all)",
                    i + 1
                ));
            }
        }
    }
    v
}

/// Report of one variant (printed by `render`).
#[derive(Debug, Clone)]
pub struct Report {
    pub plan: Plan,
    pub target: String,
    pub n: usize,
    /// Limit on requests that are open at the same time (`--in-flight`), `None` = all n concurrent.
    pub in_flight: Option<usize>,
    pub observed: Observed,
    pub verdict: Verdict,
}

impl Report {
    pub fn render(&self) -> String {
        let p = &self.plan;
        let v = &self.verdict;
        let o = &self.observed;
        let mut s = String::new();
        let _ = writeln!(
            s,
            "parallel {} {}: {} `{}` (key `{}`), {}, n={}{}",
            p.variant.label(),
            self.target,
            p.doctype,
            p.naming_series.as_deref().unwrap_or("default"),
            p.key,
            p.auth.describe(),
            self.n,
            self.in_flight.map_or_else(String::new, |k| format!(
                ", in-flight {}",
                workers(self.n, Some(k))
            ))
        );
        let fails = if v.failures.is_empty() {
            "-".to_owned()
        } else {
            v.failures
                .iter()
                .map(|(k, c)| format!("{c}x {k}"))
                .collect::<Vec<_>>()
                .join(", ")
        };
        let _ = writeln!(
            s,
            "  2xx {}/{}; failed: {fails}; tabSeries.current {} -> {}; DB rows {}; {:.2} s",
            v.success,
            self.n,
            o.start.map_or_else(|| "-".to_owned(), |x| x.to_string()),
            o.end.map_or_else(|| "-".to_owned(), |x| x.to_string()),
            o.db_names.len(),
            o.elapsed.as_secs_f64()
        );
        for (d, c) in v.details.iter().take(MAX_DETAILS) {
            let _ = writeln!(s, "  failure detail: {c}x {d}");
        }
        if v.details.len() > MAX_DETAILS {
            let _ = writeln!(
                s,
                "  failure detail: {} other details not printed",
                v.details.len() - MAX_DETAILS
            );
        }
        let counted = if p.warmup_gated {
            "judged, Karat gate"
        } else {
            "not counted"
        };
        if let Some(w) = &o.warmup {
            let _ = writeln!(
                s,
                "  warm-up ({counted}): {} {}",
                w.status.map_or_else(|| "-".to_owned(), |x| x.to_string()),
                w.name.as_deref().or(w.error.as_deref()).unwrap_or("?")
            );
        }
        if !o.warmup_rounds.is_empty() {
            let rounds = o
                .warmup_rounds
                .iter()
                .enumerate()
                .map(|(i, (ok, all))| format!("round {} {ok}/{all}", i + 1))
                .collect::<Vec<_>>()
                .join(", ");
            let _ = writeln!(s, "  concurrent warm-up ({counted}): {rounds} 2xx");
        }
        for l in v.violations.iter().chain(&v.gate) {
            let _ = writeln!(s, "  VIOLATION: {l}");
        }
        let _ = writeln!(
            s,
            "  => {}",
            if v.ok() {
                "PASSED"
            } else if v.violations.is_empty() {
                "FAILED (variant gate)"
            } else {
                "FAILED (invariant)"
            }
        );
        s
    }
}

/// Number of sender tasks: `in_flight` (limited to 1..=n), or n without a limit.
fn workers(n: usize, in_flight: Option<usize>) -> usize {
    in_flight.map_or(n, |k| k.clamp(1, n.max(1)))
}

/// Runs one variant against `target` (HTTP) and `conn` (the DB of the same target site).
///
/// `in_flight` (K19): at most this many requests are open at the same time; the next request is sent as soon as a
/// response arrives. This imitates the oracle's gunicorn queue (`workers × threads` requests are processed
/// concurrently, the rest waits) for a target that does not limit concurrent requests (Karat: only the DB pool is
/// limited, K18). `None` = all n requests are released together.
pub async fn run(
    plan: &Plan,
    target: &Target,
    conn: &mut MySqlConnection,
    n: usize,
    in_flight: Option<usize>,
    timeout: Duration,
) -> Result<Report, String> {
    let mut headers = vec![
        ("Accept".to_owned(), "application/json".to_owned()),
        ("Content-Type".to_owned(), "application/json".to_owned()),
    ];
    let mut jar = CookieJar::default();
    match &plan.auth {
        Auth::Session { user } => {
            login(target, &mut jar, user, timeout).await?;
            if let Some(c) = jar.header() {
                headers.push(("Cookie".into(), c));
            }
        }
        Auth::Token { key, secret, .. } => {
            headers.push(("Authorization".into(), format!("token {key}:{secret}")));
        }
    }
    let path = format!(
        "/api/resource/{}",
        crate::encode::request_target(&plan.doctype).trim_start_matches('/')
    );
    let warmup = match &plan.warmup {
        None => None,
        Some(body) => {
            let req = HttpRequest {
                method: "POST".into(),
                target: path.clone(),
                headers: headers.clone(),
                body: body.to_string().into_bytes(),
            };
            Some(outcome(send(target, &req, timeout).await))
        }
    };
    let mut warmup_rounds = Vec::new();
    if let Some(body) = plan.warmup.as_ref().filter(|_| plan.warmup_rounds > 0) {
        let req = HttpRequest {
            method: "POST".into(),
            target: path.clone(),
            headers: headers.clone(),
            body: body.to_string().into_bytes(),
        };
        for round in 1..=plan.warmup_rounds {
            let outs = burst(target, &req, WARMUP_WIDTH, timeout).await;
            let ok = outs.iter().filter(|o| o.ok()).count();
            warmup_rounds.push((ok, outs.len()));
            if warmup_round_done(round, ok, outs.len()) {
                break;
            }
        }
    }
    let start = series_current(conn, &plan.key).await?;
    let reqs: Arc<Vec<HttpRequest>> = Arc::new(
        (0..n)
            .map(|i| HttpRequest {
                method: "POST".into(),
                target: path.clone(),
                headers: headers.clone(),
                body: plan.body(i + 1).to_string().into_bytes(),
            })
            .collect(),
    );
    // One task per slot; every task takes the next request until none are left. Without `in_flight` there are n tasks
    // with one request each (all released together).
    let go = Arc::new(AtomicBool::new(false));
    let next = Arc::new(AtomicUsize::new(0));
    let mut tasks = Vec::new();
    for _ in 0..workers(n, in_flight) {
        let (target, go, next, reqs) = (target.clone(), go.clone(), next.clone(), reqs.clone());
        tasks.push(tokio::spawn(async move {
            while !go.load(Ordering::Acquire) {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
            let mut done = Vec::new();
            loop {
                let i = next.fetch_add(1, Ordering::AcqRel);
                let Some(req) = reqs.get(i) else { break };
                done.push((i, outcome(send(&target, req, timeout).await)));
            }
            done
        }));
    }
    // Give all tasks the chance to wait at the gate, then release them together.
    tokio::time::sleep(Duration::from_millis(50)).await;
    let t0 = Instant::now();
    go.store(true, Ordering::Release);
    let mut slots: Vec<Option<Outcome>> = vec![None; n];
    let mut task_err = None;
    for t in tasks {
        match t.await {
            Ok(done) => {
                for (i, o) in done {
                    if let Some(s) = slots.get_mut(i) {
                        *s = Some(o);
                    }
                }
            }
            Err(e) => task_err = Some(format!("task: {e}")),
        }
    }
    let outcomes: Vec<Outcome> = slots
        .into_iter()
        .map(|o| {
            o.unwrap_or_else(|| Outcome {
                status: None,
                name: None,
                error: Some(
                    task_err
                        .clone()
                        .unwrap_or_else(|| "task: did not run".into()),
                ),
                detail: None,
            })
        })
        .collect();
    let elapsed = t0.elapsed();
    if matches!(plan.auth, Auth::Session { .. }) {
        logout(target, &jar, timeout).await;
    }
    let end = series_current(conn, &plan.key).await?;
    let db_names = names_like(conn, &plan.table(), &plan.title_prefix).await?;
    let observed = Observed {
        warmup,
        warmup_rounds,
        start,
        end,
        db_names,
        outcomes,
        elapsed,
    };
    let verdict = judge(plan, n, &observed);
    Ok(Report {
        plan: plan.clone(),
        target: format!("{} ({})", target.label, target.addr),
        n,
        in_flight,
        observed,
        verdict,
    })
}

/// Concurrent warm-up round `round` (starting at 1) with `ok` of `all` requests 2xx ends the warm-up.
fn warmup_round_done(round: usize, ok: usize, all: usize) -> bool {
    round >= WARMUP_MIN_ROUNDS && ok == all
}

/// `width` copies of `req` released together (one connection per request), for a concurrent warm-up round.
async fn burst(
    target: &Target,
    req: &HttpRequest,
    width: usize,
    timeout: Duration,
) -> Vec<Outcome> {
    let go = Arc::new(AtomicBool::new(false));
    let tasks: Vec<_> = (0..width)
        .map(|_| {
            let (target, go, req) = (target.clone(), go.clone(), req.clone());
            tokio::spawn(async move {
                while !go.load(Ordering::Acquire) {
                    tokio::time::sleep(Duration::from_millis(1)).await;
                }
                outcome(send(&target, &req, timeout).await)
            })
        })
        .collect();
    tokio::time::sleep(Duration::from_millis(50)).await;
    go.store(true, Ordering::Release);
    let mut outs = Vec::with_capacity(width);
    for t in tasks {
        outs.push(t.await.unwrap_or_else(|e| Outcome {
            status: None,
            name: None,
            error: Some(format!("task: {e}")),
            detail: None,
        }));
    }
    outs
}

fn outcome(r: Result<crate::http::HttpResponse, crate::http::HttpError>) -> Outcome {
    match r {
        Err(e) => Outcome {
            status: None,
            name: None,
            error: Some(e.to_string()),
            detail: None,
        },
        Ok(resp) => {
            let body: Value = serde_json::from_slice(&resp.body).unwrap_or(Value::Null);
            let ok = (200..300).contains(&resp.status);
            Outcome {
                status: Some(resp.status),
                name: ok
                    .then(|| body.pointer("/data/name").and_then(Value::as_str))
                    .flatten()
                    .map(str::to_owned),
                error: (!ok).then(|| {
                    body.get("exc_type")
                        .and_then(Value::as_str)
                        .map_or_else(|| "?".to_owned(), str::to_owned)
                }),
                detail: if ok { None } else { failure_detail(&body) },
            }
        }
    }
}

/// At most this many different failure details are printed per variant.
const MAX_DETAILS: usize = 5;

/// Details of a failed response (G3-fix-d): `exception` (v1, last line of the traceback) plus the three deepest
/// frames of the first traceback in `exc` (a JSON string with a list of tracebacks,
/// `frappe/utils/response.py: build_response` from `frappe.local.error_log`), with paths cut after `/apps/`. A
/// response without either: `None`.
fn failure_detail(body: &Value) -> Option<String> {
    let exception = body
        .get("exception")
        .and_then(Value::as_str)
        .map(|e| e.chars().take(300).collect::<String>());
    let frames = body
        .get("exc")
        .and_then(Value::as_str)
        .and_then(|exc| serde_json::from_str::<Vec<String>>(exc).ok())
        .and_then(|tbs| tbs.into_iter().next())
        .map(|tb| traceback_frames(&tb, 3))
        .filter(|f| !f.is_empty());
    match (exception, frames) {
        (None, None) => None,
        (Some(e), None) => Some(e),
        (None, Some(f)) => Some(format!("@ {f}")),
        (Some(e), Some(f)) => Some(format!("{e} @ {f}")),
    }
}

/// The `n` deepest frames of a Python traceback (`  File "<path>", line <n>, in <function>`), deepest first,
/// separated by ` < `.
fn traceback_frames(tb: &str, n: usize) -> String {
    let frames: Vec<String> = tb
        .lines()
        .filter_map(|l| {
            let rest = l.trim_start().strip_prefix("File \"")?;
            let (path, rest) = rest.split_once("\", line ")?;
            let (line, func) = rest.split_once(", in ")?;
            let short = path
                .rsplit_once("/apps/")
                .map(|(_, p)| p)
                .or_else(|| path.strip_prefix("apps/"))
                .unwrap_or(path);
            Some(format!("{short}:{line} {func}"))
        })
        .collect();
    frames
        .iter()
        .rev()
        .take(n)
        .cloned()
        .collect::<Vec<_>>()
        .join(" < ")
}

async fn series_current(conn: &mut MySqlConnection, key: &str) -> Result<Option<i64>, String> {
    let v: Option<Option<i64>> =
        sqlx::query_scalar("SELECT CAST(`current` AS SIGNED) FROM `tabSeries` WHERE `name` = ?")
            .bind(key)
            .fetch_optional(&mut *conn)
            .await
            .map_err(|e| format!("tabSeries: {e}"))?;
    Ok(v.flatten())
}

async fn names_like(
    conn: &mut MySqlConnection,
    table: &str,
    prefix: &str,
) -> Result<Vec<String>, String> {
    let q = crate::dbdiff::quote(table).map_err(|e| e.to_string())?;
    let like = format!(
        "{}%",
        prefix
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_")
    );
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT `name` FROM {q} WHERE `title` LIKE ? ORDER BY `name`"
    )))
    .bind(like)
    .fetch_all(&mut *conn)
    .await
    .map_err(|e| format!("{table}: {e}"))
}

async fn login(
    target: &Target,
    jar: &mut CookieJar,
    user: &str,
    timeout: Duration,
) -> Result<(), String> {
    let pwd = default_password(user).ok_or_else(|| format!("password of `{user}` is not known"))?;
    let req = HttpRequest {
        method: "POST".into(),
        target: "/api/method/login".into(),
        headers: vec![
            ("Accept".into(), "application/json".into()),
            ("Content-Type".into(), "application/json".into()),
        ],
        body: json!({"usr": user, "pwd": pwd}).to_string().into_bytes(),
    };
    let resp = send(target, &req, timeout)
        .await
        .map_err(|e| format!("login {user}: {e}"))?;
    if resp.status != 200 {
        return Err(format!("login {user}: status {}", resp.status));
    }
    for (k, v) in &resp.headers {
        if k.eq_ignore_ascii_case("set-cookie") {
            jar.apply(v);
        }
    }
    Ok(())
}

async fn logout(target: &Target, jar: &CookieJar, timeout: Duration) {
    let Some(cookie) = jar.header() else {
        return;
    };
    let req = HttpRequest {
        method: "POST".into(),
        target: "/api/method/logout".into(),
        headers: vec![
            ("Accept".into(), "application/json".into()),
            ("Cookie".into(), cookie),
        ],
        body: Vec::new(),
    };
    let _ = send(target, &req, timeout).await;
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn ok(name: &str) -> Outcome {
        Outcome {
            status: Some(200),
            name: Some(name.into()),
            error: None,
            detail: None,
        }
    }

    fn err(status: u16, exc: &str) -> Outcome {
        Outcome {
            status: Some(status),
            name: None,
            error: Some(exc.into()),
            detail: None,
        }
    }

    /// G3-fix-d: concurrent warm-up rounds only for the gated variant (P1), at least two rounds, stopping at the first
    /// round that is entirely 2xx; the rounds are printed and not judged.
    #[test]
    fn concurrent_warmup_rounds_only_for_gated_variant() {
        assert_eq!(Variant::P1.plan("9").warmup_rounds, 6);
        for v in [Variant::P2, Variant::P3, Variant::P4] {
            assert_eq!(v.plan("9").warmup_rounds, 0, "{v:?}");
        }
        assert!(!warmup_round_done(1, 16, 16));
        assert!(!warmup_round_done(2, 15, 16));
        assert!(warmup_round_done(2, 16, 16));
        assert!(warmup_round_done(3, 16, 16));
        let p = Variant::P1.plan("1");
        let mut o = observed(Some(2), Some(3), &["KT-0003"], vec![ok("KT-0003")]);
        o.warmup_rounds = vec![(12, 16), (16, 16)];
        let v = judge(&p, 1, &o);
        assert!(v.ok(), "{v:?}");
        let r = Report {
            plan: p,
            target: "oracle".into(),
            n: 1,
            in_flight: None,
            observed: o,
            verdict: v,
        };
        assert!(
            r.render()
                .contains("  concurrent warm-up (not counted): round 1 12/16, round 2 16/16 2xx\n"),
            "{}",
            r.render()
        );
    }

    /// G3-fix-d: details of an oracle 500 are taken from `exception` and the deepest frame of `exc`; printed, not
    /// judged.
    #[test]
    fn failure_detail_from_oracle_traceback() {
        let tb = "Traceback (most recent call last):\n  File \"apps/frappe/frappe/app.py\", line 120, in application\n    response = frappe.api.handle(request)\n  File \"/home/frappe/frappe-bench/apps/frappe/frappe/model/naming.py\", line 418, in getseries\n    .run()\n  File \"/home/frappe/frappe-bench/apps/frappe/frappe/database/database.py\", line 330, in sql\n    raise frappe.QueryDeadlockError(e) from e\nfrappe.exceptions.QueryDeadlockError: (1020, \"Record has changed since last read in table 'tabSeries'\")\n";
        let body = json!({
            "exc_type": "QueryDeadlockError",
            "exception": "frappe.exceptions.QueryDeadlockError: (1020, \"Record has changed since last read in table 'tabSeries'\")",
            "exc": serde_json::to_string(&vec![tb]).unwrap(),
        });
        assert_eq!(
            failure_detail(&body).unwrap(),
            "frappe.exceptions.QueryDeadlockError: (1020, \"Record has changed since last read in table 'tabSeries'\") @ frappe/frappe/database/database.py:330 sql < frappe/frappe/model/naming.py:418 getseries < frappe/frappe/app.py:120 application"
        );
        assert_eq!(failure_detail(&json!({"exc_type": "X"})), None);
        let p = Variant::P1.plan("1");
        let mut e = err(500, "QueryDeadlockError");
        e.detail = Some("d".into());
        let o = observed(Some(2), Some(3), &["KT-0003"], vec![ok("KT-0003"), e]);
        let v = judge(&p, 2, &o);
        assert_eq!(v.details.get("d"), Some(&1));
        let r = Report {
            plan: p,
            target: "oracle".into(),
            n: 2,
            in_flight: None,
            observed: o,
            verdict: v,
        };
        assert!(
            r.render().contains("  failure detail: 1x d\n"),
            "{}",
            r.render()
        );
    }

    /// K-M5-77 (review G4 G4E-4): against Karat the P1 warm-up is judged; a concurrent round that is not N/N 2xx and a
    /// failed warm-up insert become gate failures. Against the oracle and for ungated variants it is still not counted.
    #[test]
    fn karat_warmup_rounds_are_gated() {
        let p1k = Variant::P1.plan("1").for_target(true);
        assert!(p1k.warmup_gated);
        assert!(!Variant::P1.plan("1").for_target(false).warmup_gated);
        for v in [Variant::P2, Variant::P3, Variant::P4] {
            assert!(!v.plan("1").for_target(true).warmup_gated, "{v:?}");
        }
        let mut no_warm = Variant::P1.plan("1");
        no_warm.warmup = None;
        assert!(!no_warm.for_target(true).warmup_gated);
        // The case of the proxy evidence from review G4: round 1 0/16, round 2 12/16, round 3 16/16, then 50/50.
        let mut o = observed(Some(2), Some(3), &["KT-0003"], vec![ok("KT-0003")]);
        o.warmup = Some(ok("KT-0002"));
        o.warmup_rounds = vec![(0, 16), (12, 16), (16, 16)];
        let v = judge(&p1k, 1, &o);
        assert!(!v.ok(), "{v:?}");
        assert!(v.violations.is_empty(), "{v:?}");
        assert_eq!(
            v.gate,
            vec![
                "concurrent warm-up round 1 only 0/16 2xx (Karat warm-up gate: all)".to_owned(),
                "concurrent warm-up round 2 only 12/16 2xx (Karat warm-up gate: all)".to_owned(),
            ]
        );
        let r = Report {
            plan: p1k.clone(),
            target: "karat".into(),
            n: 1,
            in_flight: None,
            observed: o.clone(),
            verdict: v,
        };
        let out = r.render();
        assert!(
            out.contains("  concurrent warm-up (judged, Karat gate): round 1 0/16, round 2 12/16, round 3 16/16 2xx\n"),
            "{out}"
        );
        assert!(out.contains("  => FAILED (variant gate)\n"), "{out}");
        // The oracle with the same observation: still passes (K-M5-55).
        assert!(judge(&Variant::P1.plan("1").for_target(false), 1, &o).ok());
        // A single failed warm-up insert on Karat.
        o.warmup = Some(err(500, "QueryDeadlockError"));
        o.warmup_rounds = vec![(16, 16), (16, 16)];
        assert_eq!(
            judge(&p1k, 1, &o).gate,
            vec!["warm-up insert 500 QueryDeadlockError (Karat warm-up gate: 2xx)".to_owned()]
        );
        // The whole Karat warm-up is 2xx: passes.
        o.warmup = Some(ok("KT-0002"));
        assert!(judge(&p1k, 1, &o).ok());
    }

    fn observed(
        start: Option<i64>,
        end: Option<i64>,
        names: &[&str],
        outs: Vec<Outcome>,
    ) -> Observed {
        Observed {
            warmup: None,
            warmup_rounds: Vec::new(),
            start,
            end,
            db_names: names.iter().map(|s| (*s).to_owned()).collect(),
            outcomes: outs,
            elapsed: Duration::from_millis(300),
        }
    }

    #[test]
    fn plans_match_m3_d13() {
        let p1 = Variant::P1.plan("17651800004201");
        assert_eq!(
            (p1.doctype.as_str(), p1.key.as_str(), p1.digits),
            ("KT Series", "KT-", 4)
        );
        assert!(p1.all_success);
        assert_eq!(
            p1.body(7),
            json!({"title": "e2e-par-17651800004201-7", "naming_series": "KT-.####"})
        );
        let p2 = Variant::P2.plan("9");
        assert_eq!(p2.key, "E2E-PAR-9-");
        assert_eq!(p2.naming_series.as_deref(), Some("E2E-PAR-9-.####"));
        let p3 = Variant::P3.plan("9");
        assert!(matches!(p3.auth, Auth::Token { .. }));
        assert_eq!(
            (p3.key.as_str(), p3.digits, p3.table().as_str()),
            ("KTS-", 5, "tabKT Submittable")
        );
        assert_eq!(p3.body(1), json!({"title": "e2e-par-9-1"}));
        assert!(
            matches!(Variant::P4.plan("9").auth, Auth::Session { ref user } if user == "user_limited@example.com")
        );
    }

    /// K19: without `--in-flight` all n are released together; with a limit, the number of tasks = the limit (1..=n).
    #[test]
    fn in_flight_bounds_sender_tasks() {
        assert_eq!(workers(50, None), 50);
        assert_eq!(workers(50, Some(8)), 8);
        assert_eq!(workers(50, Some(80)), 50);
        assert_eq!(workers(50, Some(0)), 1);
        assert_eq!(workers(1, Some(8)), 1);
    }

    #[test]
    fn warmup_stays_outside_measured_titles_and_new_key() {
        let p1 = Variant::P1.plan("9");
        assert_eq!(
            p1.warmup,
            Some(json!({"title": "e2e-parwarm-9", "naming_series": "KT-.####"}))
        );
        // P2 tests a new key: the warm-up must not create the key `E2E-PAR-9-`.
        let p2 = Variant::P2.plan("9");
        assert_eq!(
            p2.warmup,
            Some(json!({"title": "e2e-parwarm-9", "naming_series": "E2E-PARW-9-.####"}))
        );
        for v in [Variant::P1, Variant::P2, Variant::P3, Variant::P4] {
            let p = v.plan("9");
            let w = p.warmup.as_ref().unwrap();
            let title = w["title"].as_str().unwrap();
            assert!(!title.starts_with(&p.title_prefix), "{title}");
        }
        let p2_series = p2.warmup.as_ref().unwrap()["naming_series"]
            .as_str()
            .unwrap();
        assert!(!p2_series.starts_with(&p2.key), "{p2_series}");
        assert_eq!(
            Variant::P3.plan("9").warmup,
            Some(json!({"title": "e2e-parwarm-9"}))
        );
    }

    #[test]
    fn p1_all_success_contiguous_passes() {
        let p = Variant::P1.plan("1");
        let o = observed(
            Some(2),
            Some(5),
            &["KT-0004", "KT-0003", "KT-0005"],
            vec![ok("KT-0005"), ok("KT-0003"), ok("KT-0004")],
        );
        let v = judge(&p, 3, &o);
        assert!(v.ok(), "{v:?}");
        assert_eq!(v.success, 3);
    }

    #[test]
    fn p1_gate_requires_all_2xx_but_invariants_hold() {
        let p = Variant::P1.plan("1");
        let o = observed(
            Some(2),
            Some(4),
            &["KT-0003", "KT-0004"],
            vec![ok("KT-0003"), err(500, "QueryDeadlockError"), ok("KT-0004")],
        );
        let v = judge(&p, 3, &o);
        assert!(v.violations.is_empty(), "{v:?}");
        assert_eq!(v.gate, vec!["only 2/3 requests 2xx (gate: all)".to_owned()]);
        assert_eq!(v.failures.get("500 QueryDeadlockError"), Some(&1));
        // P3 is not gated: 1020 failures are only recorded.
        let p3 = Variant::P3.plan("1");
        let o = observed(
            Some(7),
            Some(8),
            &["KTS-00008"],
            vec![ok("KTS-00008"), err(500, "QueryDeadlockError")],
        );
        assert!(judge(&p3, 2, &o).ok());
    }

    #[test]
    fn duplicates_gaps_counter_and_rows_are_violations() {
        let p = Variant::P1.plan("1");
        let o = observed(
            Some(2),
            Some(4),
            &["KT-0003"],
            vec![ok("KT-0003"), ok("KT-0003")],
        );
        let v = judge(&p, 2, &o);
        let joined = v.violations.join("\n");
        assert!(joined.contains("duplicate names: KT-0003"), "{joined}");
        assert!(joined.contains("without gaps"), "{joined}");
        assert!(joined.contains("DB rows (1)"), "{joined}");
        // Gap: KT-0003, KT-0005; the counter jumps.
        let o = observed(
            Some(2),
            Some(5),
            &["KT-0003", "KT-0005"],
            vec![ok("KT-0003"), ok("KT-0005")],
        );
        let v = judge(&p, 2, &o);
        assert!(
            v.violations
                .iter()
                .any(|l| l.contains("missing [\"KT-0004\"]")),
            "{v:?}"
        );
        assert!(
            v.violations
                .iter()
                .any(|l| l.contains("2 -> 5 (must be 4)")),
            "{v:?}"
        );
        // New key (P2): initial None = 0.
        let p2 = Variant::P2.plan("9");
        let o = observed(
            None,
            Some(2),
            &["E2E-PAR-9-0001", "E2E-PAR-9-0002"],
            vec![ok("E2E-PAR-9-0002"), ok("E2E-PAR-9-0001")],
        );
        assert!(judge(&p2, 2, &o).ok());
        // 2xx without a name.
        let o = observed(
            None,
            Some(1),
            &[],
            vec![Outcome {
                status: Some(200),
                name: None,
                error: None,
                detail: None,
            }],
        );
        assert!(
            judge(&p2, 1, &o)
                .violations
                .iter()
                .any(|l| l.contains("without data.name"))
        );
    }

    #[test]
    fn outcome_reads_name_and_exc_type() {
        let r = crate::http::HttpResponse {
            status: 200,
            headers: vec![],
            body: br#"{"data":{"name":"KT-0003"}}"#.to_vec(),
            window: None,
        };
        assert_eq!(outcome(Ok(r)), ok("KT-0003"));
        let r = crate::http::HttpResponse {
            status: 500,
            headers: vec![],
            body: br#"{"exc_type":"QueryDeadlockError"}"#.to_vec(),
            window: None,
        };
        assert_eq!(outcome(Ok(r)), err(500, "QueryDeadlockError"));
        let r = crate::http::HttpResponse {
            status: 501,
            headers: vec![],
            body: b"x".to_vec(),
            window: None,
        };
        assert_eq!(outcome(Ok(r)), err(501, "?"));
    }
}
