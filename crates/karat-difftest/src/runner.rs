//! Runs one scenario on both sides and compares the results per step.
//!
//! Order within a step: render the request per side (variables of that side), send it to side A and then
//! side B (serial, not parallel: parallel Administrator logins can give a 500 on the oracle), apply
//! `Set-Cookie` to the jar (except for a step with an explicit `Cookie` header, K-G1-5), take `capture`, mask,
//! normalize shared tokens, sort the `unordered`/`unordered_keys` paths, compare every `expect_same` path, then
//! `db_check`.
//!
//! `deviation` forgives the differences of a step (status `DEV`), except: `error_shape` differences (ADR 0002),
//! a body on `HEAD`, mistakes in how the step is written, and all differences in a self-check. `ignore` (after
//! `capture`) drops the named body keys from both sides in all modes; the rest of the step stays strict.
//!
//! Additions of M3 (stage S3, docs/m3/plan.md M3-D12, docs/m3/suite.md H1-H5/H7):
//!
//! - `${uniq}` per scenario execution: the same on both sides for oracle vs Karat, `<uniq>a`/`<uniq>b` in a
//!   self-check, where both are masked as `<UNIQ>` on both sides.
//! - Value masks per side: `sha256(sid)` `<SID_HASH>`, client IP `<CLIENT_IP>` (learned from `tabUser.last_ip`
//!   after the setup login when the scenario has `db_check` or dbdiff; Guest/token scenarios use the last IP that
//!   the side learned), DB name `<DB>`. `db_check` dumps are masked too.
//! - `volatile` (only in a self-check, or with `DIFFTEST_VOLATILE=always`): matches of the scenario's regexes →
//!   `<Sn>`.
//! - `db_check.settle`: waits until the oracle's RQ job queue is idle (read-only,
//!   `docker compose exec redis-queue`), then repeats the dump until both sides are equal or the time limit is
//!   reached.
//! - `db_check.decrypt`: Fernet tokens are decrypted with the site's `encryption_key` before sorting and comparing.
//!
//! Additions of M3 stage S4 (docs/m3/plan.md M3-D12/M3-D13, docs/m3/suite.md H6/H8):
//!
//! - Scenario dbdiff (`write/**` or `db_diff: auto`; `--db-diff`): the changes in the DB content per side during
//!   the scenario's steps (after the setup login, before the teardown logout, oracle job queue idle;
//!   [`crate::dbdiff`]) are compared and reported as an extra step `dbdiff`. A `shared` self-check does not run it
//!   (both sides use one DB).
//! - `isolation: reset`: changed tables are restored from the pristine DB and the side's cache is flushed before
//!   the login ([`ResetSetup`]). Without permission to restore (live oracle) the scenario is reported as `NOT-RUN`,
//!   never as passed. A self-check runs in order: reset, all steps of side A, reset, all steps of side B
//!   (recorded), then a comparison per step over the recordings (`Replay`).
//!
//! O4 of M5 (stage S3b, docs/m5/plan.md M5-D4, docs/m5/ci.md 6.1 item 9 and 7.5): in oracle vs Karat the content of
//! each phase of a scenario runs concurrently on both sides (`tokio::join!`): reset (one admin connection per side,
//! after the job queues of both sides are idle), setup login, dbdiff snapshot, requests and realtime steps, end of
//! the dbdiff, and teardown logout. The boundaries between phases and between steps stay serial, so the request
//! order per side, the H5 log attribution per step, and the O3 queue memo do not change; the comparison starts
//! after both sides are finished. A failure on one side does not hide the other side (both are reported). A
//! self-check stays in order (one oracle serves both sides; parallel Administrator logins to the same oracle can
//! give a 500). [`Options::serial_sides`] (`DIFFTEST_SERIAL_SIDES=1`, `--serial-sides`) goes back to the old
//! behaviour of running in order. The final dbdiff of a `ddl: true` scenario stays in order (rare; schema snapshot
//! and pristine).

use crate::db::{self, DbError, DumpRow};
use crate::dbdiff::{self, Delta, Snapshot};
use crate::diff::{Labels, diff_opt, drift};
use crate::encode::{form_body, query_string, request_target};
use crate::fsdiff::FsSource;
use crate::http::{CookieJar, HttpRequest, HttpResponse, Target, send};
use crate::logattr::{self, Attribution, KaratLog, LogTail, Phase};
use crate::normalize::{
    Bound, SideNorm, apply_volatile, build_doc, build_doc_checked, mask, mask_plain,
    normalize_pair, placeholders_in, sort_keys_at, sort_unordered,
};
use crate::oracle_jobs;
use crate::path::{ExpectPath, Root};
use crate::scenario::{
    Capture, DbCheck, ExpectMail, FsCheck, Isolation, Loaded, RealtimeStep, SEED_TABLES, Scenario,
    SeedRow, Step, default_password,
};
use crate::smtp_sink::{Mailbox, summary};
use crate::template::{SmtpSink, Vars, render_str, render_value, value_text};
use indexmap::IndexMap;
use regex::Regex;
use serde_json::{Value, json};
use sqlx::mysql::{MySqlConnectOptions, MySqlConnection};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Default tolerance for timestamp drift (seconds).
pub const DEFAULT_TS_TOLERANCE: u64 = 300;

/// Pause between dumps when `settle` repeats.
pub const DEFAULT_SETTLE_POLL: Duration = Duration::from_millis(250);

/// Limit on waiting for an idle oracle job queue before the final dbdiff checksum (M3-D12: `settle` ≤ 5 s).
pub const DEFAULT_JOBS_SETTLE: Duration = Duration::from_millis(5000);

/// Limit on waiting for an idle oracle job queue before an `isolation: reset` reset (H8). Not the scenario `settle`
/// of M3-D12: a reset is only valid when no job writes after the tables are restored (gaps V12), and the queue left
/// by the previous shared scenario can take longer than 5 s. Example from gate G2: the self-check of
/// `write/linked/cancel_all_hash` (both sides oracle, no dbdiff that waits for the queue) left ±20
/// `model/delete_doc.py:delete_dynamic_links` jobs (±0.27 s per job, one RQ worker), so the reset of
/// `write/linked/cancel_all_submittable` after it failed with "not idle" at a limit of 5 s. Waiting longer does not
/// loosen any comparison. Since K-M6-27 also the limit for the oracle queue in `db_check` and dbdiff
/// ([`Runner::wait_oracle_jobs`]).
pub const DEFAULT_RESET_JOBS_SETTLE: Duration = Duration::from_secs(60);

/// Tick of the oracle's scheduler: `frappe/utils/scheduler.py: DEFAULT_SCHEDULER_TICK` (4 minutes;
/// `scheduler_tick_interval` is not set in `oracle/`). `sleep_duration` aligns the tick to multiples of 4 minutes
/// of the wall clock (`now.replace(second=0)` and then `enqueue_events_for_all_sites`), so a tick falls on a Unix
/// second that is a multiple of 240, plus a fraction of a second and the time of `frappe.init`/`connect`.
pub const ORACLE_SCHEDULER_TICK_SECS: u64 = 240;

/// Repeat of the G4 dress rehearsal (R2 `20261220T004710Z`): a scenario that calls `activate_scheduler`
/// ([`crate::scenario::scheduler_reason`], e.g. `write/jobs/scheduled_job_type_stop`) leaves `enable_scheduler` at
/// 1 from the activation step until the reset of the next scenario. A tick inside that window enqueues ±40
/// `run_scheduled_job` (`enqueue_events`: all Scheduled Job Types of the snapshot are due), so the scenario's
/// dbdiff fails with "oracle job queue not idle" and the writes of those jobs exist on only one side. After the
/// reset of that scenario (scheduler off again), the runner delays it when the next tick is less than
/// [`SCHEDULER_TICK_BEFORE`] away (the scenario takes ±5 s in a self-check, ±3 s in oracle vs Karat, plus the reset
/// of the next scenario) or when [`SCHEDULER_TICK_AFTER`] has not passed yet since the last tick. Since M6 also
/// scenarios that create an email queue or a Prepared Report, which scheduled jobs process on the oracle side only.
/// No comparison is loosened.
pub const SCHEDULER_TICK_BEFORE: Duration = Duration::from_secs(30);

/// Tail after the tick boundary (see [`SCHEDULER_TICK_BEFORE`]): the scheduler reads `enable_scheduler` ±0-2 s
/// after a multiple of 240 s.
pub const SCHEDULER_TICK_AFTER: Duration = Duration::from_secs(8);

/// How long to delay a scenario that turns on the oracle's scheduler at the Unix second `now_unix` (see
/// [`SCHEDULER_TICK_BEFORE`]): `None` when it is safe, otherwise until [`SCHEDULER_TICK_AFTER`] after the nearest
/// tick.
pub fn scheduler_tick_wait(now_unix: f64) -> Option<Duration> {
    let tick = ORACLE_SCHEDULER_TICK_SECS as f64;
    let since = now_unix.rem_euclid(tick);
    let until = tick - since;
    let after = SCHEDULER_TICK_AFTER.as_secs_f64();
    if since < after {
        Some(Duration::from_secs_f64(after - since))
    } else if until < SCHEDULER_TICK_BEFORE.as_secs_f64() {
        Some(Duration::from_secs_f64(until + after))
    } else {
        None
    }
}

pub use crate::oracle_jobs::DEFAULT_ORACLE_COMPOSE;

/// Name of the report step of the scenario dbdiff.
pub const DBDIFF_STEP: &str = "dbdiff (DB contents)";

/// Fake dump for runner tests: `(side, table, where) -> rows` (not sorted again yet).
pub type FakeDb =
    Arc<dyn Fn(usize, &str, Option<&str>) -> Result<Vec<DumpRow>, DbError> + Send + Sync>;

/// Fake job queue reader for runner tests: number of pending jobs.
pub type FakeJobs = Arc<dyn Fn() -> Result<u64, String> + Send + Sync>;

/// Fake ids of the oracle's web connections that are still working ([`WebProbe::Fake`]).
pub type FakeWeb = Arc<dyn Fn() -> Result<Vec<u64>, String> + Send + Sync>;

/// Fake dbdiff changes for runner tests: side → changes (called at the end of the scenario or of a side's phase).
pub type FakeDelta = Arc<dyn Fn(usize) -> Result<Delta, String> + Send + Sync>;

/// Fake reset/cache flush for runner tests: side → result.
pub type FakeReset = Arc<dyn Fn(usize) -> Result<(), String> + Send + Sync>;

/// Fake planter of `seed:` rows (tests): side number and the planted rows.
pub type FakeSeed = Arc<dyn Fn(usize, &[SeedRow]) -> Result<(), String> + Send + Sync>;

/// Scenario dbdiff policy (`--db-diff`, `DIFFTEST_DBDIFF`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, clap::ValueEnum)]
pub enum DbDiffPolicy {
    /// `write/**` and scenarios with `db_diff: auto` (M3-D13 item 1).
    #[default]
    Auto,
    /// No dbdiff (e.g. a run without restoring an oracle that another agent is writing to).
    Off,
    /// All scenarios except `db_diff: off` (to measure the cost for `desk/**`, plan section 5.1).
    All,
}

/// Inputs of `isolation: reset` (H8).
#[derive(Clone)]
pub struct ResetSetup {
    /// Admin connection to the MariaDB server that holds the pristine DB and the target DBs, or a test fake.
    pub admin: ResetDb,
    /// DB pristine (`scripts/harness.sh: ensure_pristine_db`).
    pub pristine: String,
    /// Per side: the target DB and the cache flusher, or the reason why a reset is not allowed (e.g. live oracle).
    pub sides: [Result<ResetSide, String>; 2],
}

#[derive(Clone)]
pub enum ResetDb {
    Mysql(Box<MySqlConnectOptions>),
    Fake(FakeReset, FakeSeed),
}

#[derive(Clone)]
pub struct ResetSide {
    pub db: String,
    pub flush: CacheFlush,
    /// Restore of the site files of this side (H3, M4-D1): `None` = not configured (before `fixtures/files.tar`
    /// existed).
    pub files: Option<FilesReset>,
    /// This side is the live oracle (the site DB of `oracle.localhost` in the compose project `karat-oracle`): DB
    /// reset, `FLUSHALL`, and file restore only inside an oracle window (M5-D18 h item 1, [`live_oracle_fence`]).
    pub live_oracle: bool,
}

/// Live oracle guard (M5-D18 h item 1, M5-D5 l): DB reset, `FLUSHALL` on `redis-cache`, and file restore of a live
/// oracle side only when this process carries the token of the active window (`fsrestore::inside_oracle_window`). A
/// side that uses the oracle's compose project (cache flusher or files through `docker compose`) counts as a live
/// oracle even when `live_oracle` is false. The error message starts with `NOT-RUN`.
pub fn live_oracle_fence(side: &ResetSide, inside_window: bool) -> Result<(), String> {
    let compose = matches!(side.flush, CacheFlush::OracleCompose(_))
        || matches!(side.files, Some(FilesReset::Oracle { .. }));
    // `fsrestore::is_live_oracle_db` (S2): a DB without the prefix `karat_` = the site DB of a live oracle made by
    // `bench new-site`.
    let live_db = crate::fsrestore::is_live_oracle_db(&side.db);
    if (side.live_oracle || compose || live_db) && !inside_window {
        return Err(format!(
            "NOT-RUN: reset/flush of the live oracle ({}) outside the oracle window (M5-D18 h, M5-D5 l: \
             oracle_window_begin first, then export KARAT_ORACLE_WINDOW)",
            side.db
        ));
    }
    Ok(())
}

/// `seed:` guard (K-M6-13 item 1): a live oracle side is rejected **also inside an oracle window**; otherwise the
/// same as [`live_oracle_fence`]. A planted Server Script row can run Python code in the oracle's process (M6-D5).
fn seed_fence(side: &ResetSide) -> Result<(), String> {
    live_oracle_fence(side, false).map_err(|_| {
        format!(
            "DB `{}` belongs to the live oracle; `seed:` is only for OE (K-M6-13)",
            side.db
        )
    })
}

/// Restore of one side's site file directory from `fixtures/files.tar` before an `isolation: reset` scenario (H3).
/// The call site of `fsrestore::reset_files(side, sites, tar)`, which belongs to S2, is in [`reset_files`].
#[derive(Clone)]
pub enum FilesReset {
    /// Local Karat site: `<sites>/<host>/{public,private}/files`.
    Karat {
        sites: PathBuf,
        host: String,
        tar: PathBuf,
    },
    /// The oracle's `backend` container (compose project), only when restoring the oracle is allowed
    /// (`DIFFTEST_RESET=all`).
    Oracle {
        project: String,
        host: String,
        tar: PathBuf,
    },
    /// Another local site directory: the site of an ephemeral oracle (OE, `DIFFTEST_ORACLE_FILES`, M5-D18 h item 2),
    /// with `site_config.json`, `public/files`, `private/files`.
    Local {
        site_dir: PathBuf,
        tar: PathBuf,
    },
    Fake(FakeReset),
}

/// Context of one side for a realtime step (M4-D1, `sio::run_step(&RealtimeStep, &SideCtx) -> StepResult`).
/// Built by the runner per side per step; the `RealtimeStep` is already rendered with the variables of that side.
#[derive(Debug, Clone)]
pub struct SideCtx {
    /// The side (address, `Host`, `Origin`). socket.io namespace = `/<host>`.
    pub target: Target,
    /// `Cookie` header with the session of the socket user (`realtime.as`, a runner login with a separate jar); `None`
    /// = Guest.
    pub socket_cookie: Option<String>,
    /// Request of the step (the trigger, in the session of the scenario user), sent after all `subscribe` calls are
    /// acked.
    pub trigger: HttpRequest,
    /// Timeout per HTTP request.
    pub timeout: Duration,
}

/// Result of a realtime step on one side: the response of the trigger and the collected events (in order of
/// arrival, `{"event": <name>, "data": <arguments>}`), which become the path root `realtime`.
#[derive(Debug, Clone)]
pub struct RealtimeOutput {
    pub response: HttpResponse,
    pub events: Vec<Value>,
}

/// Result of `sio::run_step`; `Err` = the step failed on that side (the message goes into the report).
pub type StepResult = Result<RealtimeOutput, String>;

/// Difference after - before per `redis_check` entry (an error in either reading becomes the error of that entry).
fn redis_deltas(
    before: Vec<Result<i64, String>>,
    after: Vec<Result<i64, String>>,
) -> Vec<Result<i64, String>> {
    before
        .into_iter()
        .zip(after)
        .map(|(b, a)| match (b, a) {
            (Ok(b), Ok(a)) => Ok(a - b),
            (Err(e), _) => Err(format!("before step: {e}")),
            (_, Err(e)) => Err(format!("after step: {e}")),
        })
        .collect()
}

/// Report lines of one `redis_check` entry (empty = equal): `delta: same` compares the differences of both sides, a
/// number requires the difference on both sides to be exactly that number. A read error on any side = different.
pub fn compare_redis(
    check: &crate::scenario::RedisCheck,
    got: [Result<i64, String>; 2],
    labels: Labels<'_>,
) -> Vec<String> {
    use crate::scenario::RedisDelta;
    let what = format!("redis_check `{}` ({})", check.key, check.kind.command());
    let [a, b] = got;
    match (a, b) {
        (Ok(a), Ok(b)) => {
            let ok = match check.delta {
                RedisDelta::Same => a == b,
                RedisDelta::Exact(n) => a == n && b == n,
            };
            if ok {
                Vec::new()
            } else {
                let want = match check.delta {
                    RedisDelta::Same => String::new(),
                    RedisDelta::Exact(n) => format!(", expected {n}"),
                };
                vec![format!(
                    "{what}: difference {}={a} {}={b}{want}",
                    labels.a, labels.b
                )]
            }
        }
        (a, b) => [(a, labels.a), (b, labels.b)]
            .into_iter()
            .filter_map(|(r, l)| r.err().map(|e| format!("{what} in {l}: {e}")))
            .collect(),
    }
}

/// Call site of the socket.io polling client (H4, M4-D1): `crate::sio::run_step` (S4, 8a7a550).
pub async fn run_realtime(step: &RealtimeStep, ctx: &SideCtx) -> StepResult {
    crate::sio::run_step(step, ctx).await
}

/// Call site of the file restore (H3, M4-D1): `crate::fsrestore::reset_files` (S2) with the site directory of that
/// side (Karat: `<sites>/<host>`; oracle: `ORACLE_SITES_DIR/<host>` in the `backend` container). Only called when
/// `fixtures/files.tar` is configured (`main.rs:reset_setup`), so reset scenarios from before G1 are not affected.
pub async fn reset_files(files: &FilesReset) -> Result<String, String> {
    use crate::fsrestore::{FsSide, ORACLE_SITES_DIR};
    let (side, site_dir, tar) = match files {
        FilesReset::Fake(f) => return f(usize::MAX).map(|()| "files: fake".to_owned()),
        FilesReset::Karat { sites, host, tar } => (FsSide::Local, sites.join(host), tar.clone()),
        FilesReset::Local { site_dir, tar } => (FsSide::Local, site_dir.clone(), tar.clone()),
        FilesReset::Oracle { project, host, tar } => (
            FsSide::OracleCompose {
                project: project.clone(),
            },
            PathBuf::from(ORACLE_SITES_DIR).join(host),
            tar.clone(),
        ),
    };
    let r = tokio::task::spawn_blocking(move || {
        crate::fsrestore::reset_files(&side, &site_dir, Some(&tar))
    })
    .await
    .map_err(|e| format!("file restore: {e}"))?
    .map_err(|e| format!("file restore: {e}"))?;
    Ok(format!(
        "files: {} tar members, {} files",
        r.members, r.files
    ))
}

/// How the cache of one side is flushed after the tables are reset.
#[derive(Clone)]
pub enum CacheFlush {
    /// `FLUSHALL` on the oracle's `redis-cache` in this compose project (only with `DIFFTEST_RESET=all`).
    OracleCompose(String),
    /// OE Redis over TCP (`DIFFTEST_ORACLE_REDIS`, M5-D18 h item 2): all keys except the RQ queue `rq:*`
    /// ([`oracle_jobs::flush_oe_cache`]); an OE uses one Redis for both cache and queue.
    OeRedis(String),
    /// The keys `<db>|*` in Karat's Redis + `PUBLISH <db>|karat:invalidate {"kind":"all"}`.
    KaratRedis {
        addr: String,
        db: String,
    },
    Fake(FakeReset),
}

/// Fake `redis_check` reader for runner tests: (side, command, full key) → number of elements.
pub type FakeRedis = Arc<dyn Fn(usize, &str, &str) -> Result<i64, String> + Send + Sync>;

/// Redis source of `redis_check` for one side (G2-fix-c, request from handoff-s09 section 3). The keys that are
/// read are always `<db>|<key>` (the prefix of upstream's `RedisWrapper.make_key`; Karat uses the same DB prefix)
/// and only with read commands (`LLEN`/`ZCARD`).
#[derive(Clone)]
pub enum RedisSource {
    /// Redis over TCP: OE (`DIFFTEST_ORACLE_REDIS`, cache and queue in one Redis) or Karat (the site's `redis_cache`).
    Tcp {
        addr: String,
        db: String,
    },
    /// `redis-cache` of the live oracle through `docker compose exec` (compose project), only inside an oracle window.
    OracleCompose {
        project: String,
        db: String,
    },
    Fake(FakeRedis),
}

/// Source of the `db_check` dumps.
#[derive(Clone)]
pub enum DbSource {
    /// MariaDB connections from [`Config::a_db`]/[`Config::b_db`].
    Mysql,
    Fake(FakeDb),
}

/// How to wait for the oracle's asynchronous jobs before `settle`.
#[derive(Clone)]
pub enum JobsProbe {
    /// No waiting (`DIFFTEST_ORACLE_JOBS=off`): `settle` only repeats the dump until both sides are equal.
    Off,
    /// `docker compose -p <Options::oracle_compose> exec -T redis-queue sh -c …` per reading (read-only;
    /// `DIFFTEST_ORACLE_JOBS=docker`, the way back from O3).
    Docker,
    /// O3 (default): one persistent `redis-cli` process in `redis-queue` (`EVAL_RO`), falls back to
    /// [`JobsProbe::Docker`] when it dies or hangs ([`oracle_jobs::QueueProbe`]).
    Persistent,
    /// OE Redis over TCP (`DIFFTEST_ORACLE_REDIS`, M5-D18 h item 2): `EVAL_RO` [`oracle_jobs::JOBS_LUA`]
    /// ([`oracle_jobs::pending_jobs_tcp`]).
    Redis(String),
    Fake(FakeJobs),
}

/// How to know that the oracle's web process has finished working, including after the response
/// ([`Runner::wait_after_response`]).
#[derive(Clone)]
pub enum WebProbe {
    /// No waiting (Karat self-check: there is no oracle).
    Off,
    /// Connections to the oracle DB that are still working, except the runner's own ([`db::busy_connections`]).
    Db,
    Fake(FakeWeb),
}

/// A boxed future (`Box`, without the `futures` dependency).
pub type BoxFuture<'a, T> = std::pin::Pin<Box<dyn std::future::Future<Output = T> + Send + 'a>>;

/// Schema difference of one side against the pristine DB: normalized report lines (without DB names, A = pristine,
/// B = the side's DB).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SchemaReport {
    pub lines: Vec<String>,
}

/// Schema dbdiff of a `ddl: true` scenario (docs/m5/plan.md stage S3, M5-D18; implementation [`SchemaDumpDiff`] on
/// top of `schema::SchemaDump::diff` of S2). Called per side after the scenario's steps, before the teardown
/// logout: the schema difference of the DB `target` against the DB `pristine` (both on the server of the admin
/// reset connection); the runner then compares the lines of both sides in the step [`SCHEMA_STEP`].
pub trait SchemaDiffer: Send + Sync {
    fn delta<'a>(
        &'a self,
        admin: &'a MySqlConnectOptions,
        pristine: &'a str,
        target: &'a str,
    ) -> BoxFuture<'a, Result<SchemaReport, String>>;
}

/// Without a schema reader (tests): a `ddl: true` scenario fails in the step [`SCHEMA_STEP`] instead of passing
/// silently.
pub struct NoSchemaDiff;

impl SchemaDiffer for NoSchemaDiff {
    fn delta<'a>(
        &'a self,
        _admin: &'a MySqlConnectOptions,
        _pristine: &'a str,
        _target: &'a str,
    ) -> BoxFuture<'a, Result<SchemaReport, String>> {
        Box::pin(async { Err("schema dbdiff is not configured (NoSchemaDiff)".to_owned()) })
    }
}

/// Default schema reader: `schema::SchemaDump::load` of the pristine DB and of the side's DB through one admin
/// connection, then `SchemaDump::diff` (A = pristine, B = side; S2 normalizes the DB names).
pub struct SchemaDumpDiff;

impl SchemaDiffer for SchemaDumpDiff {
    fn delta<'a>(
        &'a self,
        admin: &'a MySqlConnectOptions,
        pristine: &'a str,
        target: &'a str,
    ) -> BoxFuture<'a, Result<SchemaReport, String>> {
        Box::pin(async move {
            use crate::schema::SchemaDump;
            let mut conn = db::connect(admin).await.map_err(|e| e.to_string())?;
            let p = SchemaDump::load(&mut conn, pristine)
                .await
                .map_err(|e| format!("pristine schema {pristine}: {e}"))?;
            let t = SchemaDump::load(&mut conn, target)
                .await
                .map_err(|e| format!("schema {target}: {e}"))?;
            let deltas = p.diff(&t);
            Ok(SchemaReport {
                // K-M5-73 (a): columns and tables that exist on one side carry their definition and position
                // (`schema::delta_lines`).
                lines: crate::schema::delta_lines(&deltas),
            })
        })
    }
}

/// Snapshot for the content dbdiff of a `ddl: true` scenario. A `WITH CONSISTENT SNAPSHOT` transaction
/// ([`Snapshot`]) cannot be used: reading a table with DDL through the snapshot fails with ERROR 1412 "Table
/// definition has changed", or (a table rebuilt with `ALGORITHM=COPY`, not deterministic in MariaDB 11.8) returns
/// the **current** content without an error. So the "before" content of each table comes from one of two sources
/// that the DDL of this side does not touch:
///
/// - a table that is proven equal to pristine at `begin` (`CHECKSUM TABLE`, the same measure of equality as the
///   detection of changed tables; the side has just been reset) is read from the pristine DB at `finish` (K-M5-45
///   d);
/// - any other table (written by the setup login after the reset, without a checksum, a sequence, or not InnoDB) is
///   copied at `begin` (C-M5-2 #1, review G4 E4).
///
/// A table that is created during the scenario has no "before" content: all its rows are `added`.
pub struct DdlSnapshot {
    pristine: MySqlConnection,
    before: dbdiff::Checksums,
    pre_rows: std::collections::BTreeMap<String, Vec<DumpRow>>,
    /// Non-transactional tables and the W4 mode (`dbdiff::MyisamMode`, the same as `dbdiff::Snapshot::begin`).
    non_tx: std::collections::BTreeSet<String>,
    mode: dbdiff::MyisamMode,
}

impl DdlSnapshot {
    /// `opts` = the side's DB, `pristine` = the pristine DB on the same server.
    pub async fn begin(
        opts: &MySqlConnectOptions,
        pristine: &MySqlConnectOptions,
    ) -> Result<Self, DbError> {
        let mode = dbdiff::MyisamMode::from_env()?;
        let mut conn = db::connect(opts).await?;
        let mut pristine = db::connect(pristine).await?;
        let before = dbdiff::checksum_all(&mut conn, None).await?;
        let sums = dbdiff::checksum_all(&mut pristine, None).await?;
        let non_tx: std::collections::BTreeSet<String> = sqlx::query_scalar::<_, String>(
            "SELECT TABLE_NAME FROM information_schema.TABLES WHERE TABLE_SCHEMA = DATABASE() \
             AND TABLE_TYPE = 'BASE TABLE' AND COALESCE(ENGINE, '') <> 'InnoDB'",
        )
        .fetch_all(&mut conn)
        .await?
        .into_iter()
        .collect();
        let mut pre_rows = std::collections::BTreeMap::new();
        for (t, sum) in &before.tables {
            let pristine_now = sum.is_some() && sums.tables.get(t) == Some(sum);
            if !pristine_now || before.sequences.contains(t) || non_tx.contains(t) {
                pre_rows.insert(t.clone(), db::fetch_rows(&mut conn, t, None, None).await?);
            }
        }
        Ok(Self {
            pristine,
            before,
            pre_rows,
            non_tx,
            mode,
        })
    }

    /// Changes from "before" → the current state in `after`.
    pub async fn finish(mut self, after: &mut MySqlConnection) -> Result<Delta, DbError> {
        let now = dbdiff::checksum_all(after, None).await?;
        let mut delta = Delta {
            lifecycle: dbdiff::table_lifecycle(&self.before, &now),
            ..Delta::default()
        };
        for t in self.before.changed(&now) {
            let before = match self.pre_rows.remove(&t) {
                Some(rows) => rows,
                None if self.before.tables.contains_key(&t) => {
                    db::fetch_rows(&mut self.pristine, &t, None, None).await?
                }
                None => Vec::new(),
            };
            let after_rows = if now.tables.contains_key(&t) {
                db::fetch_rows(after, &t, None, None).await?
            } else {
                Vec::new()
            };
            let td = dbdiff::TableDelta::between(before, after_rows);
            // W4 (S2): non-transactional tables are only reported in the mode `Report`, the same as dbdiff::Snapshot.
            if self.non_tx.contains(&t) && self.mode == dbdiff::MyisamMode::Report {
                delta.report.insert(t, td);
            } else {
                delta.tables.insert(t, td);
            }
        }
        Ok(delta)
    }
}

/// dbdiff snapshot of one side.
enum Snap {
    Plain(Snapshot),
    Ddl(DdlSnapshot),
}

/// Name of the report step of the schema dbdiff of a `ddl: true` scenario.
pub const SCHEMA_STEP: &str = "dbdiff (schema)";

/// Runner options outside [`Config`] (read from env by [`Options::from_env`]; tests install fakes).
#[derive(Clone)]
pub struct Options {
    /// Prefix of `${uniq}`; the runner adds the number of the scenario execution.
    pub uniq_base: String,
    pub db: DbSource,
    pub jobs: JobsProbe,
    pub web: WebProbe,
    /// Oracle compose project for the job queue reader and the `encryption_key` fallback (`None`: without docker).
    pub oracle_compose: Option<String>,
    /// `encryption_key` for `decrypt`; `None` = find it automatically (see [`Runner::encryption_key`]).
    pub encryption_key: Option<String>,
    /// `volatile` also in oracle vs Karat (`DIFFTEST_VOLATILE=always`, for a run without restoring the oracle; CI does
    /// not use it).
    pub volatile_always: bool,
    pub settle_poll: Duration,
    /// Scenario dbdiff policy.
    pub db_diff: DbDiffPolicy,
    /// Rules of `scenarios/write/dbdiff.yaml`.
    pub dbdiff_cfg: Arc<dbdiff::Config>,
    /// Fake source of changes (tests); `None` = MariaDB snapshot.
    pub fake_delta: Option<FakeDelta>,
    /// `isolation: reset`; `None` = not configured (reset scenarios are `NOT-RUN`).
    pub reset: Option<ResetSetup>,
    /// Limit on waiting for the Karat job queue before the final dbdiff checksum. For the oracle queue see
    /// `reset_jobs_settle`.
    pub jobs_settle: Duration,
    /// Limit on waiting for both queues before an `isolation: reset` reset, and the lowest limit for the oracle queue
    /// in every other wait ([`DEFAULT_RESET_JOBS_SETTLE`]).
    pub reset_jobs_settle: Duration,
    /// File sources of `fs_check` per side (H2, set by `main.rs`); `None` = a step with `fs_check` fails with a
    /// message.
    pub fs: [Option<FsSource>; 2],
    /// Attribution of Karat's D-4 log lines per step (H5, `--karat-log`); `None` = off.
    pub karat_log: Option<KaratLog>,
    /// `Loaded::rel` of legacy shared scenarios that insert into a DocType with a counter
    /// (`guard::DenyReport::legacy_rels`, M4-D21 d). Filled by `main.rs` only when a live oracle takes part in the run
    /// and is not restored (`DIFFTEST_RESTORE` is not `all`); these scenarios are then `NOT-RUN`, like
    /// `isolation: reset` without a restore (review G1 B-5).
    pub counter_refuse: std::collections::BTreeSet<String>,
    /// Schema dbdiff of `ddl: true` scenarios (default [`SchemaDumpDiff`]).
    pub schema: Arc<dyn SchemaDiffer>,
    /// Checker of the oracle window token for [`live_oracle_fence`] (default `fsrestore::inside_oracle_window`; tests
    /// install a fake).
    pub inside_window: fn() -> bool,
    /// Job queue of the Karat side (W5, `jobs_karat::select`, set by `main.rs`), waited for concurrently with the
    /// oracle queue.
    pub karat_jobs: Arc<dyn crate::jobs_karat::KaratJobsProbe>,
    /// O4 (S3b): `false` (default) = sides A and B concurrently in oracle vs Karat; `true` = in order as before O4
    /// (`DIFFTEST_SERIAL_SIDES=1`, `--serial-sides`; the way back). A self-check always runs in order.
    pub serial_sides: bool,
    /// Redis sources of `redis_check` per side (G2-fix-c, set by `main.rs`); `None` = a step with `redis_check` fails
    /// with a message.
    pub redis: [Option<RedisSource>; 2],
    /// SMTP sink of this run (`${smtp_host}`/`${smtp_port}`); a scenario that uses it is rejected without a sink.
    pub smtp: Option<SmtpSink>,
    /// JSONL record of that sink, read by steps with `expect_mail`; without it those scenarios are rejected.
    pub smtp_log: Option<PathBuf>,
}

/// Value of a `clap`-style env flag (`FalseyValueParser`, the same as `--serial-sides` in `main.rs`): empty, `0`,
/// `false`, `no`, `off`, `n`, `f` (case-insensitive) = false; anything else is true.
pub fn env_flag(value: Option<&str>) -> bool {
    match value.map(|v| v.trim().to_ascii_lowercase()) {
        None => false,
        Some(v) => !matches!(v.as_str(), "" | "0" | "false" | "no" | "off" | "n" | "f"),
    }
}

/// Execution mode of the sides in this run (O4), for the log and the TSV summary (`sides_mode`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidesMode {
    /// Oracle vs Karat, both sides concurrently (O4, default).
    Concurrent,
    /// Oracle vs Karat in order (`DIFFTEST_SERIAL_SIDES=1`).
    Serial,
    /// Self-check: always in order.
    SelfCheck,
}

impl SidesMode {
    /// Keywords in the TSV summary and `history.tsv`: `concurrent`, `serial`, `self-check`.
    pub fn key(self) -> &'static str {
        match self {
            Self::Concurrent => "concurrent",
            Self::Serial => "serial",
            Self::SelfCheck => "self-check",
        }
    }
}

/// Breakdown of the harness time of one run, except waiting for jobs (W7, docs/m5/ci.md 7.7): `isolation: reset`
/// resets, the `END_PAUSE` pause of H5, and the O5 log barrier.
#[derive(Debug, Clone, Default)]
pub struct HarnessStats {
    /// Side resets (every `reset_side`, including the two phases of an in-order self-check) and their wall-clock
    /// seconds (including the wait for the queue before the reset).
    pub reset_count: u64,
    pub reset_seconds: f64,
    /// Seconds of the `logattr::END_PAUSE` pause at the end of a scenario (only with `--karat-log`; with the O5 log
    /// barrier only for realtime scenarios and failed markers).
    pub end_pause_seconds: f64,
    /// O5 (K-M5-58): markers sent at the end of a scenario and after a reset (K-M6-111), their wall-clock seconds
    /// (marker request, reading the log, and the Karat job queue), and failed markers (line not found, `idle=false`,
    /// `bus=false`, or a failed request).
    pub log_barrier_count: u64,
    pub log_barrier_seconds: f64,
    pub log_barrier_failures: u64,
    /// W4 report mode (S2 `dbdiff::compare_report`): scenarios and difference lines of non-transactional tables that
    /// are only reported (`difftest:myisam report`) and do not fail the run.
    pub myisam_report_scenarios: u64,
    pub myisam_report_lines: u64,
    /// O4 (S3b): steps whose requests were sent to both sides concurrently (0 in a self-check and with `serial_sides`),
    /// evidence of the mode that really ran, for the TSV summary (`concurrent_steps`).
    pub concurrent_steps: u64,
    /// Delays of scenarios that turn on the oracle's scheduler ([`scheduler_tick_wait`]) and their seconds.
    pub scheduler_tick_waits: u64,
    pub scheduler_tick_seconds: f64,
    /// Waits for the oracle's work after its earlier responses before a step that can write (K-M6-139), and their
    /// wall-clock seconds.
    pub step_settle_count: u64,
    pub step_settle_seconds: f64,
}

/// Breakdown of the waits for job queues in one run (W7, `jobs_wait_*` in the TSV summary).
#[derive(Debug, Clone, Default)]
pub struct JobsStats {
    /// Waits that really read the queue.
    pub waits: u64,
    /// Waits that returned at once because the idle memo was still valid (O3).
    pub memo_hits: u64,
    /// Wall-clock seconds of the waits that read the queue.
    pub seconds: f64,
    /// Readings through the persistent process and through the old probe (`docker compose exec`).
    pub persistent_reads: u64,
    pub fallback_reads: u64,
    /// Notes about falling back to the old probe.
    pub notes: Vec<String>,
}

impl Options {
    /// From env: `DIFFTEST_ORACLE_JOBS` (`off`, `docker` = the old probe per reading, default the persistent probe O3),
    /// `DIFFTEST_ORACLE_COMPOSE` (default `karat-oracle`), `DIFFTEST_ENCRYPTION_KEY`, `DIFFTEST_VOLATILE` (`always`),
    /// `DIFFTEST_DBDIFF` (`off`/`all`), `DIFFTEST_SERIAL_SIDES` (O4, [`env_flag`]). The dbdiff rules and the reset are
    /// set by `main.rs`.
    pub fn from_env(run_id: &str) -> Self {
        let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
        Self {
            uniq_base: uniq_base(run_id, std::process::id()),
            db: DbSource::Mysql,
            jobs: match env("DIFFTEST_ORACLE_JOBS").as_deref() {
                Some("off") => JobsProbe::Off,
                Some("docker") => JobsProbe::Docker,
                _ => JobsProbe::Persistent,
            },
            web: WebProbe::Db,
            oracle_compose: Some(
                env("DIFFTEST_ORACLE_COMPOSE").unwrap_or_else(|| DEFAULT_ORACLE_COMPOSE.to_owned()),
            ),
            encryption_key: env("DIFFTEST_ENCRYPTION_KEY"),
            volatile_always: env("DIFFTEST_VOLATILE").as_deref() == Some("always"),
            settle_poll: DEFAULT_SETTLE_POLL,
            db_diff: match env("DIFFTEST_DBDIFF").as_deref() {
                Some("off") => DbDiffPolicy::Off,
                Some("all") => DbDiffPolicy::All,
                _ => DbDiffPolicy::Auto,
            },
            dbdiff_cfg: Arc::new(dbdiff::Config::default()),
            fake_delta: None,
            reset: None,
            jobs_settle: DEFAULT_JOBS_SETTLE,
            reset_jobs_settle: DEFAULT_RESET_JOBS_SETTLE,
            fs: [None, None],
            karat_log: None,
            counter_refuse: Default::default(),
            schema: Arc::new(SchemaDumpDiff),
            inside_window: crate::fsrestore::inside_oracle_window,
            karat_jobs: Arc::new(crate::jobs_karat::NoKaratJobs),
            serial_sides: env_flag(std::env::var("DIFFTEST_SERIAL_SIDES").ok().as_deref()),
            redis: [None, None],
            smtp: None,
            smtp_log: None,
        }
    }
}

/// Prefix of `${uniq}`: `run_id` (Unix seconds) and then a 5-digit pid, so that two processes that start in the
/// same second (parallel agents against the live oracle) do not collide. Digits only: safe for names, series keys,
/// and URLs.
pub fn uniq_base(run_id: &str, pid: u32) -> String {
    format!("{run_id}{:05}", pid % 100_000)
}

#[derive(Debug, Clone)]
pub struct Config {
    pub a: Target,
    pub b: Target,
    pub a_db: Option<MySqlConnectOptions>,
    pub b_db: Option<MySqlConnectOptions>,
    pub dump_dir: Option<PathBuf>,
    pub run_id: String,
    pub timeout: Duration,
    /// Both sides are the oracle: `deviation` does not forgive differences (the steps must be identical).
    pub self_check: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepStatus {
    Pass,
    Fail,
    /// Different, but the step refers to a registered deviation.
    Deviation,
}

#[derive(Debug, Clone)]
pub struct StepReport {
    pub name: String,
    pub status: StepStatus,
    /// HTTP statuses of sides A and B when both answer.
    pub http: Option<(u16, u16)>,
    pub deviation: Option<String>,
    pub lines: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct ScenarioReport {
    pub name: String,
    pub path: PathBuf,
    pub user: String,
    pub milestone: String,
    /// A file made by the generator (`Loaded::generated`).
    pub generated: bool,
    pub setup_error: Option<String>,
    pub steps: Vec<StepReport>,
}

impl ScenarioReport {
    pub fn failed(&self) -> bool {
        self.setup_error.is_some() || self.steps.iter().any(|s| s.status == StepStatus::Fail)
    }
}

#[derive(Clone)]
struct Side {
    target: Target,
    jar: CookieJar,
    vars: Vars,
    norm: SideNorm,
    /// Value masks of the side (`<UNIQ>`, `<DB>`, `<CLIENT_IP>`) that [`Side::reset_norm`] installs again.
    value_masks: Vec<(String, &'static str, Bound)>,
    volatile: Option<Regex>,
    /// CSRF token of this jar's session when it was seen in a response (`frappe.csrf_token = "..."` on a Desk page);
    /// used by [`teardown_logout`]. Cleared when the `sid` of the jar changes.
    csrf: Option<String>,
    /// Every non-Guest `sid` that this side ever received through `Set-Cookie` (setup login, scenario steps, including
    /// steps with an explicit `Cookie`), in the order in which they were first seen, with the last CSRF token seen for
    /// each. [`teardown_logout`] logs out all of them (review G3 E-1: it used to be only the last jar `sid` of a
    /// non-Guest scenario, so a Guest scenario that logs in during its steps, e.g. `auth/login_variants`, left an
    /// Administrator session in `tabSessions` on both sides; `frappe/sessions.py:Session.start` creates a new session
    /// on every login).
    sessions: Vec<SeenSession>,
}

/// A session that one side ever received (see [`Side::sessions`]).
#[derive(Clone, Debug, PartialEq, Eq)]
struct SeenSession {
    sid: String,
    csrf: Option<String>,
}

/// Inputs of [`Side::new`] that the runner determines per scenario execution.
struct SideSetup<'a> {
    run_id: &'a str,
    /// `${uniq}` of this side.
    uniq: &'a str,
    /// `${uniq}` values that are masked as `<UNIQ>` on this side (self-check: both sides; oracle vs Karat: none).
    uniq_masks: &'a [String],
    db_name: Option<String>,
    volatile: Option<Regex>,
    smtp: Option<&'a SmtpSink>,
}

impl Side {
    fn new(target: &Target, sc: &Scenario, setup: &SideSetup<'_>) -> Result<Self, String> {
        let mut vars = Vars::new();
        vars.insert("host".into(), json!(target.host));
        vars.insert("origin".into(), json!(target.origin));
        vars.insert("user".into(), json!(sc.user()));
        vars.insert("run_id".into(), json!(setup.run_id));
        vars.insert("uniq".into(), json!(setup.uniq));
        if let Some(smtp) = setup.smtp {
            smtp.add_vars(&mut vars);
        }
        // The scenario's `vars` are rendered in order: they may use built-in variables (`e2e-${uniq}-x`) and earlier
        // ones.
        for (name, value) in &sc.vars {
            if crate::scenario::BUILTIN_VARS.contains(&name.as_str()) {
                continue; // rejected by `--check`; built-in variables win as before M3
            }
            let v = render_value(value, &vars).map_err(|e| format!("vars.{name}: {e}"))?;
            vars.insert(name.clone(), v);
        }
        let mut value_masks: Vec<(String, &'static str, Bound)> = setup
            .uniq_masks
            .iter()
            .map(|u| (u.clone(), "<UNIQ>", Bound::None))
            .collect();
        if let Some(db) = &setup.db_name {
            value_masks.push((db.clone(), "<DB>", Bound::Ident));
        }
        let mut side = Self {
            target: target.clone(),
            jar: CookieJar::default(),
            vars,
            norm: SideNorm::default(),
            value_masks,
            volatile: setup.volatile.clone(),
            csrf: None,
            sessions: Vec::new(),
        };
        side.reset_norm();
        Ok(side)
    }

    /// New normalization (placeholders start at 1 again) with the same cookie jar; the `sid` and value masks of the
    /// side stay.
    fn reset_norm(&mut self) {
        self.norm = SideNorm::new(&self.target.host, &self.target.origin);
        if let Some(sid) = self.jar.get("sid") {
            self.norm.add_sid(sid);
        }
        for (v, ph, bound) in &self.value_masks {
            self.norm.add_value_mask(v, ph, *bound);
        }
        self.norm.set_volatile(self.volatile.clone());
    }

    /// A new value mask that stays for the whole scenario (e.g. the client IP after the login).
    fn add_value_mask(&mut self, value: &str, placeholder: &'static str, bound: Bound) {
        self.norm.add_value_mask(value, placeholder, bound);
        self.value_masks
            .push((value.to_owned(), placeholder, bound));
    }

    /// Applies the `Set-Cookie` of a response to the jar; the value of `sid` becomes the secret `<SID>` (and its
    /// `sha256` the secret `<SID_HASH>`).
    ///
    /// A CSRF token in a response body of this jar's session is kept for [`teardown_logout`] (new session: the old
    /// token is dropped).
    fn absorb_cookies(&mut self, resp: &HttpResponse) {
        let before = self.jar.get("sid").map(str::to_owned);
        let mut jar = std::mem::take(&mut self.jar);
        self.apply_set_cookies(&mut jar, resp);
        self.jar = jar;
        if self.jar.get("sid") != before.as_deref() {
            self.csrf = None;
        }
        if let Some(token) = csrf_in_body(&resp.body) {
            if let Some(sid) = self.jar.get("sid")
                && let Some(seen) = self.sessions.iter_mut().find(|s| s.sid == sid)
            {
                seen.csrf = Some(token.clone());
            }
            self.csrf = Some(token);
        }
    }

    /// A copy of the side for another session (socket `realtime.as`): an empty jar, no token, and no list of scenario
    /// sessions, so that [`teardown_logout`] of the copy only logs out its own session.
    fn fresh_session(&self) -> Self {
        let mut s = self.clone();
        s.jar = CookieJar::default();
        s.csrf = None;
        s.sessions = Vec::new();
        s
    }

    /// `Set-Cookie` of a response into `jar`; every `sid` becomes the mask `<SID>` of this side.
    fn apply_set_cookies(&mut self, jar: &mut CookieJar, resp: &HttpResponse) {
        for (k, v) in &resp.headers {
            if k.eq_ignore_ascii_case("set-cookie") {
                jar.apply(v);
                if let Some(sid) = v
                    .strip_prefix("sid=")
                    .and_then(|r| r.split(';').next())
                    .filter(|s| !s.is_empty())
                {
                    self.norm.add_sid(sid);
                    if sid != "Guest" && !self.sessions.iter().any(|s| s.sid == sid) {
                        self.sessions.push(SeenSession {
                            sid: sid.to_owned(),
                            csrf: None,
                        });
                    }
                }
            }
        }
    }

    /// `Set-Cookie` of the response of a scenario step; returns the content of the step's `cookies` root.
    ///
    /// K-G1-5 (review G1 B-2, handoff-s01.md "Temuan" 2): a step with an explicit `Cookie` ([`explicit_cookie`]) does
    /// not update the scenario's jar. The oracle answers a token request without cookies with `Set-Cookie: sid=Guest`;
    /// that cookie used to overwrite the scenario's session, so the following steps ran as Guest
    /// (`write/api/doc_method` steps 27-55). The `cookies` root of the step is still the scenario's jar plus the
    /// `Set-Cookie` of its response (the same as before K-G1-5), but only as a copy; a new `sid` is still masked.
    fn absorb_step_cookies(&mut self, resp: &HttpResponse, explicit: bool) -> Value {
        if explicit {
            let mut view = self.jar.clone();
            self.apply_set_cookies(&mut view, resp);
            view.snapshot()
        } else {
            self.absorb_cookies(resp);
            self.jar.snapshot()
        }
    }
}

/// The step carries its own `Cookie` header (at scenario or step level, name case-insensitive, including
/// `Cookie: ""`): that request does not use the scenario's jar ([`build_request`] does not add the jar), so the
/// `Set-Cookie` of its response belongs to another session and must not overwrite the scenario's session (K-G1-5,
/// `docs/m4/decisions.md`).
///
/// A step with `Authorization` but without an explicit `Cookie` still carries the scenario's jar like a browser, so
/// the `Set-Cookie` of its response is still applied like in a browser (e.g. `auth/authorization_with_session`: a
/// wrong token deletes the session cookies and the next step then uses an explicit `Cookie: sid=${sid}`). A token
/// step that must not touch the scenario's session writes `Cookie: ""` (M3 convention, `write/api/doc_method`).
fn explicit_cookie(sc: &Scenario, step: &Step) -> bool {
    sc.headers
        .keys()
        .chain(step.request.headers.keys())
        .any(|k| k.eq_ignore_ascii_case("cookie"))
}

/// Fixed session for the `--property` mode (M2-D15, stage S10): one login per user on both sides, then
/// step by step with the same cookies. Normalization is reset per step, so every step
/// equals a scenario with one step (a failed case is printed as a ready-to-paste scenario).
pub struct Session {
    loaded: Loaded,
    sides: [Side; 2],
}

impl Session {
    pub fn scenario(&self) -> &Scenario {
        &self.loaded.scenario
    }
}

/// Runs scenarios; keeps the DB connections for `db_check` during one run.
pub struct Runner {
    cfg: Config,
    opts: Options,
    conns: [Option<MySqlConnection>; 2],
    /// Number of the next scenario execution (part of `${uniq}`).
    seq: u64,
    /// `encryption_key` found by the first search (`decrypt`).
    key: Option<Result<String, String>>,
    /// Admin reset connections per side (O4: both sides are reset concurrently; in-order runs and self-checks use slot
    /// 0) and the state of the pristine DB (read once).
    admin: [Option<MySqlConnection>; 2],
    pristine: Option<dbdiff::Pristine>,
    /// The recording of the side phases while an in-order self-check is being compared.
    replay: Option<Replay>,
    /// Last client IP learned per side (`tabUser.last_ip` of the scenario user after the setup login). The client IP is
    /// fixed during the run (oracle: docker gateway, Karat: `127.0.0.1`), so scenarios without a setup login (Guest,
    /// API token) use this IP for the `last_ip` of other users that the logins of earlier scenarios wrote (Gate 3).
    client_ips: [Option<String>; 2],
    /// Values of `capture` with `secret` per side `(value, placeholder)` since the last reset of that side. The full
    /// dbdiff installs the same masks as the scenario dbdiff of the scenario that declares them
    /// ([`Runner::secret_masks`]): values that a scenario declares to be different per side (the UUID of DEV-2,
    /// microseconds of `creation` in a name) are not compared literally in the full DB, just as inside the window of
    /// their scenario (review finding L7-04).
    secrets: [Vec<(String, String)>; 2],
    /// D-4 log attribution of the running scenario (H5); `None` outside [`Runner::run`].
    log: Option<LogRun>,
    /// The running scenario has `ddl: true` and `isolation: reset`: the content dbdiff uses [`DdlSnapshot`] and
    /// the step [`SCHEMA_STEP`] is added.
    ddl_run: bool,
    /// O3 memo: the job queues (oracle and Karat) are proven idle and there was no request, login/logout, reset, or
    /// realtime step since then; the next wait returns at once. A job cannot appear by itself after idle (docs/m5/
    /// ci.md 6.1 item 6), so the memo is only valid until the next interaction with a server.
    jobs_idle_valid: bool,
    /// The previous scenario ended without waiting for the job queue (dbdiff off): its jobs may still be running and
    /// must not fall into the dbdiff window of the next scenario ([`Runner::leave`], K-M6-50).
    jobs_left: bool,
    /// Oracle DB connections that do not belong to a request ([`Runner::settle_before_write`]): those of running jobs.
    job_conns: Vec<u64>,
    /// Persistent probe of the oracle queue (created on the first wait, [`JobsProbe::Persistent`]).
    queue_probe: Option<oracle_jobs::QueueProbe>,
    jobs_stats: JobsStats,
    harness_stats: HarnessStats,
    /// Scenario with `seed:` whose planted rows may still be in the DB: set before planting, cleared by the next reset
    /// that succeeds without planting. While it is set, `shared` scenarios are rejected (K-M6-13 item 4).
    seed_left: Option<String>,
    /// Number of the next O5 marker (id `o5-<uniq_base>-<n>`, unique per harness process).
    barrier_seq: u64,
    /// Sink emails of the running scenario (or side phase); only when there is a step with `expect_mail`.
    mailbox: Option<Mailbox>,
}

/// State of the log attribution of one scenario execution (H5).
struct LogRun {
    tail: LogTail,
    attr: Attribution,
}

/// Recorded `db_check` dumps per `(step, db_check)`.
type Dumps = HashMap<(usize, usize), Result<Vec<DumpRow>, String>>;

/// Recording of an in-order self-check (`isolation: reset`): responses and dumps per step per side.
struct Replay {
    resps: [Vec<Result<Exchange, String>>; 2],
    /// `(step, db_check)` → raw rows.
    dumps: [Dumps; 2],
    /// `(step, db_check)` → failure of waiting for oracle jobs (`settle`).
    waits: [HashMap<(usize, usize), String>; 2],
    /// `(step, fs_check)` → state of the file.
    fs: [FsStates; 2],
    /// `(step, redis_check)` → difference in the number of elements.
    redis: [RedisDeltas; 2],
    /// Step with `expect_mail` → emails of that side.
    mail: [HashMap<usize, SideMail>; 2],
}

/// Emails of one side for one step, or the reason why that step failed.
type SideMail = Result<Vec<Value>, String>;

/// Recorded `redis_check` differences per `(step, redis_check)`.
type RedisDeltas = HashMap<(usize, usize), Result<i64, String>>;

/// Recorded `fs_check` file states per `(step, fs_check)`: `sha256` or `None` (does not exist).
type FsStates = HashMap<(usize, usize), Result<Option<String>, String>>;

/// Result of one side phase of an in-order self-check.
#[derive(Default)]
struct SideRecord {
    login: Option<HttpResponse>,
    ip: Option<String>,
    resps: Vec<Result<Exchange, String>>,
    dumps: Dumps,
    waits: HashMap<(usize, usize), String>,
    fs: FsStates,
    redis: RedisDeltas,
    mail: HashMap<usize, SideMail>,
    /// Emails at the end of the phase that no step expected.
    mail_left: Option<String>,
    delta: Option<Result<Delta, String>>,
    /// Schema difference of this phase against pristine (`ddl: true` scenario).
    schema: Option<Result<SchemaReport, String>>,
}

impl Runner {
    pub fn new(cfg: Config) -> Self {
        let opts = Options::from_env(&cfg.run_id);
        Self::with_options(cfg, opts)
    }

    pub fn with_options(cfg: Config, opts: Options) -> Self {
        Self {
            cfg,
            opts,
            conns: [None, None],
            seq: 0,
            key: None,
            admin: [None, None],
            pristine: None,
            replay: None,
            client_ips: [None, None],
            secrets: [Vec::new(), Vec::new()],
            log: None,
            ddl_run: false,
            jobs_idle_valid: false,
            jobs_left: false,
            job_conns: Vec::new(),
            queue_probe: None,
            jobs_stats: JobsStats::default(),
            harness_stats: HarnessStats::default(),
            seed_left: None,
            barrier_seq: 0,
            mailbox: None,
        }
    }

    /// Breakdown of resets, `END_PAUSE`, and the O5 log barrier so far (W7).
    pub fn harness_stats(&self) -> HarnessStats {
        self.harness_stats.clone()
    }

    /// Breakdown of the waits for job queues so far (W7).
    pub fn jobs_stats(&self) -> JobsStats {
        let mut st = self.jobs_stats.clone();
        if let Some(p) = &self.queue_probe {
            st.persistent_reads = p.persistent_reads;
            st.fallback_reads = p.fallback_reads;
            st.notes = p.notes.clone();
        }
        st
    }

    /// Invalidates the O3 idle memo: called before every interaction with a server (request, login/logout, reset,
    /// realtime).
    fn touch(&mut self) {
        self.jobs_idle_valid = false;
    }

    /// End of the scenario's steps, before the teardown logout: records jobs that are not proven finished, then
    /// [`Runner::touch`]. Example: `dnr_property_setter_moved` (dbdiff off) deletes a document, and the oracle's
    /// `delete_dynamic_links` deletes its Version after the initial dbdiff snapshot of `field_autoname`.
    fn leave(&mut self) {
        self.jobs_left |= !self.jobs_idle_valid;
        self.touch();
    }

    /// O4: do sides A and B run concurrently? Only in oracle vs Karat without [`Options::serial_sides`], and not while
    /// the recordings of an in-order self-check are compared.
    pub fn concurrent_sides(&self) -> bool {
        !self.cfg.self_check && !self.opts.serial_sides && self.replay.is_none()
    }

    /// Execution mode of the sides in this run (O4), for the log and the summary.
    pub fn sides_mode(&self) -> SidesMode {
        if self.cfg.self_check {
            SidesMode::SelfCheck
        } else if self.opts.serial_sides {
            SidesMode::Serial
        } else {
            SidesMode::Concurrent
        }
    }

    /// `secret` masks per side since the last reset, for the full dbdiff (see the field `secrets`).
    pub fn secret_masks(&self) -> [Vec<(String, String)>; 2] {
        self.secrets.clone()
    }

    pub fn config(&self) -> &Config {
        &self.cfg
    }

    /// Both sides for one scenario execution: a new `${uniq}`, the `<UNIQ>`/`<DB>` masks, and `volatile`.
    fn new_sides(&mut self, sc: &Scenario) -> Result<[Side; 2], String> {
        self.seq += 1;
        let uniq = format!("{}{}", self.opts.uniq_base, self.seq);
        let (ua, ub, masks) = if self.cfg.self_check {
            let (a, b) = (format!("{uniq}a"), format!("{uniq}b"));
            let m = vec![a.clone(), b.clone()];
            (a, b, m)
        } else {
            (uniq.clone(), uniq, Vec::new())
        };
        let volatile =
            if (self.cfg.self_check || self.opts.volatile_always) && !sc.volatile.is_empty() {
                let joined = sc
                    .volatile
                    .iter()
                    .map(|r| format!("(?:{r})"))
                    .collect::<Vec<_>>()
                    .join("|");
                Some(Regex::new(&joined).map_err(|e| format!("volatile: {e}"))?)
            } else {
                None
            };
        let db_a = self.cfg.a_db.as_ref().and_then(db::database_name);
        let db_b = self.cfg.b_db.as_ref().and_then(db::database_name);
        let a = Side::new(
            &self.cfg.a,
            sc,
            &SideSetup {
                run_id: &self.cfg.run_id,
                uniq: &ua,
                uniq_masks: &masks,
                db_name: db_a,
                volatile: volatile.clone(),
                smtp: self.opts.smtp.as_ref(),
            },
        )?;
        let b = Side::new(
            &self.cfg.b,
            sc,
            &SideSetup {
                run_id: &self.cfg.run_id,
                uniq: &ub,
                uniq_masks: &masks,
                db_name: db_b,
                volatile,
                smtp: self.opts.smtp.as_ref(),
            },
        )?;
        Ok([a, b])
    }

    /// Runs one scenario. With `--karat-log` (H5), the D-4 lines in Karat's log are attributed to their step: the tail
    /// of the log is read before and after every step ([`Runner::run_step`]) and once more at the end of the scenario,
    /// after the O5 log barrier ([`Runner::log_barrier`], [`KaratLog::barrier`]) or the [`logattr::END_PAUSE`] pause
    /// (without a barrier, for a scenario with a realtime step, or when the barrier failed).
    pub async fn run(&mut self, l: &Loaded) -> ScenarioReport {
        let Some(klog) = self.opts.karat_log.clone() else {
            return self.run_scenario(l).await;
        };
        self.log = Some(LogRun {
            tail: LogTail::at_end(&klog.path),
            attr: Attribution::default(),
        });
        let mut report = self.run_scenario(l).await;
        let Some(mut run) = self.log.take() else {
            return report;
        };
        let mut tail = Vec::new();
        let barrier = if klog.barrier {
            Some(self.log_barrier(&mut run.tail, &mut tail).await)
        } else {
            None
        };
        // Karat's socket.io handlers are not registered in `karat_http::tasks`, so the marker does not wait for them.
        let realtime = l.scenario.steps.iter().any(|st| st.realtime.is_some());
        if !matches!(barrier, Some(Ok(()))) || realtime {
            tokio::time::sleep(logattr::END_PAUSE).await;
            self.harness_stats.end_pause_seconds += logattr::END_PAUSE.as_secs_f64();
        }
        let n = l.scenario.steps.len().min(report.steps.len());
        tail.extend(run.tail.read_new());
        let phase = if n == 0 { Phase::Setup } else { Phase::After };
        run.attr.add(n.saturating_sub(1), phase, &tail);
        let strict = klog.strict_for(l.scenario.milestone());
        if let Some(Err(why)) = &barrier {
            // Fail closed, also for DEV steps: without the marker, a late D-4 line that belongs to any step of
            // this scenario could be read by the next scenario.
            let line = logattr::barrier_failure(strict, why);
            match report.steps[..n].last_mut() {
                Some(last) => {
                    if strict {
                        last.status = StepStatus::Fail;
                    }
                    last.lines.push(line);
                }
                None => {
                    report.setup_error = Some(match report.setup_error.take() {
                        Some(e) => format!("{e}; {line}"),
                        None => line,
                    });
                }
            }
        }
        let orphan = logattr::apply(&mut report.steps[..n], run.attr, strict);
        if !orphan.is_empty() {
            let joined = orphan.join("; ");
            report.setup_error = Some(match report.setup_error.take() {
                Some(e) => format!("{e}; {joined}"),
                None => joined,
            });
        }
        if let Some(e) = run.tail.error
            && let Some(first) = report.steps.first_mut()
        {
            // A log that cannot be read must not make the strict mode falsely green.
            let prefix = if strict {
                first.status = StepStatus::Fail;
                logattr::PREFIX_FAIL
            } else {
                logattr::PREFIX_REPORT
            };
            first
                .lines
                .push(format!("{prefix}: Karat log is not readable: {e}"));
        }
        report
    }

    /// O5 (K-M5-58; ADR 0009 "Usulan O5"): log barrier at the end of a scenario. Sends [`logattr::BARRIER_PATH`] with
    /// the header [`logattr::BARRIER_HEADER`] to the Karat side (`cfg.b`; Karat self-check: the same process as side
    /// A), then looks for the marker line in the log tail `tail` (the lines read are appended to `lines` for the
    /// attribution). `karat serve` (`karat_http::log_barrier`) writes that line after all its registered tasks are
    /// finished and before it answers, so as soon as the response arrives, all request-cycle and after-response lines
    /// of this scenario are in the log.
    ///
    /// Worker jobs: after the marker no request cycle can enqueue anything more, so one reading of the Karat queue with
    /// the value zero is enough. A job moves from the queue to the `started` registry atomically (`karat-jobs`
    /// `lua/dequeue.lua`) and the worker writes its error line before the ack (`karat_jobs::worker::run_job`,
    /// `finish`), so zero means that all job lines of this scenario are written. When it is not zero, wait for idle as
    /// usual ([`oracle_jobs::wait_idle`], limit [`Options::jobs_settle`]). An O3 idle memo that is still valid means
    /// that there was no interaction after the queue was proven empty. The marker request itself (Guest without
    /// cookies, `ping`) does not enqueue a job, so it does not invalidate the memo.
    async fn log_barrier(
        &mut self,
        tail: &mut LogTail,
        lines: &mut Vec<String>,
    ) -> Result<(), String> {
        let start = Instant::now();
        self.barrier_seq += 1;
        let id = format!("o5-{}-{}", self.opts.uniq_base, self.barrier_seq);
        let r = self.log_barrier_at(&id, tail, lines).await;
        self.harness_stats.log_barrier_count += 1;
        self.harness_stats.log_barrier_seconds += start.elapsed().as_secs_f64();
        if r.is_err() {
            self.harness_stats.log_barrier_failures += 1;
        }
        r
    }

    async fn log_barrier_at(
        &mut self,
        id: &str,
        tail: &mut LogTail,
        lines: &mut Vec<String>,
    ) -> Result<(), String> {
        let req = HttpRequest {
            method: "GET".into(),
            target: logattr::BARRIER_PATH.into(),
            headers: vec![(logattr::BARRIER_HEADER.into(), id.to_owned())],
            body: Vec::new(),
        };
        let status = send(&self.cfg.b, &req, logattr::BARRIER_TIMEOUT)
            .await
            .map_err(|e| {
                format!(
                    "log barrier {id}: marker request to {} failed: {e}",
                    self.cfg.b.label
                )
            })?
            .status;
        let from = lines.len();
        lines.extend(tail.read_new());
        match lines[from..]
            .iter()
            .find_map(|l| logattr::barrier_mark(l, id))
        {
            None => {
                return Err(format!(
                    "log barrier {id}: marker line is not in the Karat log after HTTP response {status} \
                     (`karat serve` without KARAT_LOG_BARRIER=1, RUST_LOG above info, or --karat-log is not the log of \
                     this process)"
                ));
            }
            Some(m) if !m.idle => {
                return Err(format!(
                    "log barrier {id}: {} Karat tasks still running after the marker wait limit (idle=false)",
                    m.pending
                ));
            }
            Some(m) if !m.bus => {
                return Err(format!(
                    "log barrier {id}: the Karat invalidation bus did not answer within the marker wait limit (bus=false)"
                ));
            }
            Some(_) => {}
        }
        if self.jobs_idle_valid {
            return Ok(());
        }
        let karat = self.opts.karat_jobs.clone();
        let label = karat.label();
        let queued = karat
            .pending()
            .await
            .map_err(|e| format!("log barrier {id}: job queue {label}: {e}"))?;
        if queued > 0 {
            let deadline = Instant::now() + self.opts.jobs_settle;
            oracle_jobs::wait_idle(|| karat.pending(), deadline)
                .await
                .map_err(|e| format!("log barrier {id}: job queue {label}: {e}"))?;
        }
        Ok(())
    }

    /// After a reset of the Karat side: waits until `karat serve` has processed the invalidation message of
    /// [`dbdiff::flush_karat_redis`], through an O5 marker request ([`Runner::log_barrier`]). Redis answers `PUBLISH`
    /// as soon as the message is delivered, not when Karat has emptied its L1, so a login that follows immediately
    /// could use the System Settings from before the reset (K-M6-111). Without a marker: a fixed pause of
    /// [`logattr::END_PAUSE`].
    async fn settle_karat_cache(&mut self) -> Result<(), String> {
        let log = self
            .opts
            .karat_log
            .as_ref()
            .filter(|l| l.barrier)
            .map(|l| l.path.clone());
        let Some(path) = log else {
            tokio::time::sleep(logattr::END_PAUSE).await;
            return Ok(());
        };
        let mut tail = LogTail::at_end(&path);
        self.log_barrier(&mut tail, &mut Vec::new()).await
    }

    async fn run_scenario(&mut self, l: &Loaded) -> ScenarioReport {
        let sc = &l.scenario;
        let mut report = ScenarioReport {
            name: sc.name.clone(),
            path: l.path.clone(),
            user: sc.user().to_owned(),
            milestone: sc.milestone().to_owned(),
            generated: l.generated,
            setup_error: None,
            steps: Vec::new(),
        };
        if self.opts.counter_refuse.contains(&l.rel) {
            // Review G1 B-5: inserting into a DocType with a counter (M4-D21 d) shifts the counters of the live oracle;
            // the counter guard only detects it after it has happened. Reported as failed, without any request.
            report.setup_error = Some(
                "NOT-RUN: inserts into a DocType with a counter (M4-D21 d) on a live oracle that is not restored; \
                 requires DIFFTEST_RESTORE=all"
                    .to_owned(),
            );
            return report;
        }
        if self.opts.smtp.is_none() && crate::scenario::uses_smtp_sink(sc) {
            report.setup_error = Some(
                "NOT-RUN: requires the run's SMTP sink (`DIFFTEST_SMTP_HOST` and `DIFFTEST_SMTP_PORT`)"
                    .to_owned(),
            );
            return report;
        }
        if self.opts.smtp_log.is_none() && sc.steps.iter().any(|s| s.expect_mail.is_some()) {
            report.setup_error = Some(
                "NOT-RUN: expect_mail requires the log of the run's SMTP sink (`DIFFTEST_SMTP_LOG`)"
                    .to_owned(),
            );
            return report;
        }
        let reset = sc.isolation() == Isolation::Reset;
        self.ddl_run = reset && sc.ddl;
        if reset && let Err(why) = self.reset_ready() {
            // H8: without a restore, a scenario must not touch shared counters of a live oracle. Reported as a
            // failure so that the exit code is not falsely green (docs/m3/suite.md pitfall 4).
            report.setup_error = Some(format!("NOT-RUN: isolation: reset {why}"));
            return report;
        }
        let problems = crate::scenario::seed_problems(sc);
        if !problems.is_empty() {
            report.setup_error = Some(format!("NOT-RUN: seed: {}", problems.join("; ")));
            return report;
        }
        if !sc.seed.is_empty() {
            if let Err(why) = self.seed_ready() {
                report.setup_error = Some(format!("NOT-RUN: seed: {why}"));
                return report;
            }
            self.seed_left = Some(sc.name.clone());
        } else if !reset && let Some(from) = &self.seed_left {
            report.setup_error = Some(format!(
                "NOT-RUN: `seed:` rows of scenario {from} are not restored yet (K-M6-13)"
            ));
            return report;
        }
        let dbdiff = self.dbdiff_on(l);
        let mut sides = match self.new_sides(sc) {
            Ok(s) => s,
            Err(e) => {
                report.setup_error = Some(e);
                return report;
            }
        };
        // The delay comes after the reset (scheduler off), not before: the activation of the previous scenario (e.g.
        // `--repeat`) stays committed until this reset.
        let tick_guard = crate::scenario::scheduler_reason(sc);
        if reset && self.cfg.self_check {
            self.run_sequential(l, sides, dbdiff, tick_guard, &mut report)
                .await;
            return report;
        }
        let db_compare = dbdiff || sc.steps.iter().any(|s| !s.db_check.is_empty());
        if ip_probe_needed(sc.user() == "Guest", reset, db_compare, &self.client_ips) {
            // K-M5-66 item 5: before the reset, so that the login probe leaves no residue.
            self.probe_client_ips(sc).await;
        }
        if reset && let Err(e) = self.reset_pair(&sc.seed).await {
            report.setup_error = Some(e);
            return report;
        }
        if let Some(why) = &tick_guard {
            self.scheduler_tick_guard(&sc.name, why).await;
        }
        // A reset has already waited for the queue; without a reset, wait for the jobs of the previous scenario before
        // the initial dbdiff snapshot.
        if dbdiff
            && self.jobs_left
            && let Err(e) = self
                .wait_oracle_jobs(Instant::now() + self.opts.jobs_settle)
                .await
        {
            report.setup_error = Some(format!("jobs of the previous scenario: {e}"));
            return report;
        }
        if sc.user() != "Guest" {
            self.touch();
            let errs = login_sides(
                &mut sides,
                sc.user(),
                self.cfg.timeout,
                self.concurrent_sides(),
            )
            .await;
            if !errs.is_empty() {
                report.setup_error = Some(errs.join("; "));
                return report;
            }
        }
        if db_compare {
            let user = (sc.user() != "Guest").then(|| sc.user());
            self.learn_client_ip(&mut sides, user).await;
        }
        let mut snaps: [Option<Result<Option<Snap>, String>>; 2] = [None, None];
        if dbdiff {
            if self.concurrent_sides() {
                // O4: the "before" snapshots of both sides concurrently (a new connection per side).
                let (a, b) = tokio::join!(self.dbdiff_begin(0), self.dbdiff_begin(1));
                snaps = [Some(a), Some(b)];
            } else {
                for (i, slot) in snaps.iter_mut().enumerate() {
                    *slot = Some(self.dbdiff_begin(i).await);
                }
            }
        }
        let hosts = [0, 1].map(|i| Some(sides[i].target.host.clone()));
        if let Err(e) = self.open_mailbox(sc, hosts) {
            report.setup_error = Some(e);
            return report;
        }
        for (i, step) in sc.steps.iter().enumerate() {
            let r = self.run_step(l, i, step, &mut sides).await;
            report.steps.push(r);
        }
        if let Some(e) = self.mail_left().await {
            fail_last(&mut report, e);
        }
        // The changes are taken before the teardown logout: dbdiff window = only the scenario's steps (the setup
        // login/logout writes tabSessions/tabActivity Log/tabUser outside the scenario).
        let mut deltas = Vec::with_capacity(2);
        if dbdiff {
            deltas.extend(self.dbdiff_end_pair(snaps).await);
        }
        // The schema is read before the teardown logout, after the oracle job queue is idle (dbdiff_end or here).
        let schemas = if self.ddl_run {
            let mut out = Vec::with_capacity(2);
            for i in 0..2 {
                out.push(self.schema_delta(i).await);
            }
            Some(out)
        } else {
            None
        };
        // Also for Guest scenarios: a login in their steps creates a session (review G3 E-1); without a session the
        // teardown sends nothing.
        self.leave();
        teardown_sides(&mut sides, self.cfg.timeout, self.concurrent_sides()).await;
        if dbdiff {
            let rb = deltas.pop().unwrap_or_else(|| Err("-".into()));
            let ra = deltas.pop().unwrap_or_else(|| Err("-".into()));
            let tol = sc.ts_tolerance.unwrap_or(DEFAULT_TS_TOLERANCE) as f64;
            let st = self.dbdiff_report([ra, rb], &mut sides, tol).await;
            report.steps.push(st);
        }
        if let Some(mut s) = schemas {
            let b = s.pop().unwrap_or_else(|| Err("-".into()));
            let a = s.pop().unwrap_or_else(|| Err("-".into()));
            report.steps.push(self.schema_report([a, b]));
        }
        self.ddl_run = false;
        report
    }

    /// Schema difference of side `i` against the pristine DB (`ddl: true` scenario). Self-check: one DB (side A) for
    /// both phases.
    async fn schema_delta(&mut self, i: usize) -> Result<SchemaReport, String> {
        if self.is_oracle_side(i) {
            self.wait_oracle_jobs(Instant::now() + self.opts.jobs_settle)
                .await?;
        }
        let r = self
            .opts
            .reset
            .clone()
            .ok_or_else(|| "schema dbdiff requires a configured isolation: reset".to_owned())?;
        let idx = if self.cfg.self_check { 0 } else { i };
        let side = r.sides[idx].clone()?;
        let admin = match &r.admin {
            ResetDb::Mysql(o) => (**o).clone(),
            ResetDb::Fake(..) => MySqlConnectOptions::new(),
        };
        self.opts.schema.delta(&admin, &r.pristine, &side.db).await
    }

    /// Step [`SCHEMA_STEP`]: the schema differences of both sides against pristine must be equal line by line.
    fn schema_report(&self, deltas: [Result<SchemaReport, String>; 2]) -> StepReport {
        let labels = [&self.cfg.a.label, &self.cfg.b.label];
        let mut lines = Vec::new();
        match &deltas {
            [Ok(a), Ok(b)] => {
                for (only, label, other) in [
                    (&a.lines, labels[0], &b.lines),
                    (&b.lines, labels[1], &a.lines),
                ] {
                    for l in only.iter().filter(|l| !other.contains(l)) {
                        lines.push(format!("schema only in {label} (against pristine): {l}"));
                    }
                }
            }
            _ => {
                for (label, d) in labels.iter().zip(&deltas) {
                    if let Err(e) = d {
                        lines.push(format!("schema dbdiff in {label}: {e}"));
                    }
                }
            }
        }
        StepReport {
            name: SCHEMA_STEP.to_owned(),
            status: if lines.is_empty() {
                StepStatus::Pass
            } else {
                StepStatus::Fail
            },
            http: None,
            deviation: None,
            lines,
        }
    }

    /// Does the scenario dbdiff apply? (`--db-diff`, the scenario's `db_diff`, default `write/**`; in a self-check only
    /// when it runs in order).
    fn dbdiff_on(&self, l: &Loaded) -> bool {
        let sc = &l.scenario;
        let mode = sc.db_diff.as_ref().map(crate::scenario::DbDiff::mode);
        if self.opts.db_diff == DbDiffPolicy::Off || mode == Some(crate::scenario::DbDiffMode::Off)
        {
            return false;
        }
        if self.cfg.self_check && sc.isolation() != Isolation::Reset {
            return false; // both sides write the same DB in an interleaved way
        }
        mode == Some(crate::scenario::DbDiffMode::Auto)
            || self.opts.db_diff == DbDiffPolicy::All
            || l.rel.starts_with("write/")
    }

    /// Can `isolation: reset` run? A self-check only needs side A (one DB).
    fn reset_ready(&self) -> Result<(), String> {
        let Some(r) = &self.opts.reset else {
            return Err(
                "requires a pristine DB (DIFFTEST_PRISTINE_DB) and restore (DIFFTEST_RESTORE=all)"
                    .to_owned(),
            );
        };
        let need: &[usize] = if self.cfg.self_check { &[0] } else { &[0, 1] };
        for &i in need {
            if let Err(why) = &r.sides[i] {
                let label = if i == 0 {
                    &self.cfg.a.label
                } else {
                    &self.cfg.b.label
                };
                return Err(format!("in {label}: {why}"));
            }
        }
        Ok(())
    }

    /// None of the sides that will get planted rows is a live oracle ([`seed_fence`]); checked before any side is
    /// touched.
    fn seed_ready(&self) -> Result<(), String> {
        let Some(r) = &self.opts.reset else {
            return Err("reset is not configured".to_owned());
        };
        let need = if self.cfg.self_check { 1 } else { 2 };
        for side in &r.sides[..need] {
            seed_fence(side.as_ref()?)?;
        }
        Ok(())
    }

    /// Label of side `i` (`oracle`, `karat`, `oracle#2`) for error messages.
    fn side_label(&self, i: usize) -> &str {
        if i == 0 {
            &self.cfg.a.label
        } else {
            &self.cfg.b.label
        }
    }

    /// Resets both sides before the login of an `isolation: reset` scenario in oracle vs Karat (H8); error
    /// `reset <label>: <message>`. In order (`serial_sides`): side A and then side B, stopping at the first failure
    /// (the behaviour before O4). O4: [`Runner::reset_pair_concurrent`]. W7 breakdown: two resets, the wall-clock
    /// seconds of the pair. `seed` is planted on both sides ([`reset_exec`]).
    async fn reset_pair(&mut self, seed: &[SeedRow]) -> Result<(), String> {
        if !self.concurrent_sides() {
            for i in 0..2 {
                if let Err(e) = self.reset_side(i, seed).await {
                    return Err(format!("reset {}: {e}", self.side_label(i)));
                }
            }
            self.seed_reset_done(seed);
            return Ok(());
        }
        let start = Instant::now();
        let r = self.reset_pair_concurrent(seed).await;
        self.harness_stats.reset_count += 2;
        self.harness_stats.reset_seconds += start.elapsed().as_secs_f64();
        if r.is_ok() {
            self.seed_reset_done(seed);
        }
        r
    }

    /// All sides were just reset: without `seed`, the planted rows of the previous scenario are gone.
    fn seed_reset_done(&mut self, seed: &[SeedRow]) {
        if seed.is_empty() {
            self.seed_left = None;
        }
    }

    /// O4: resets both sides concurrently. First the checks of both sides that have no effect (side configuration, live
    /// oracle guard M5-D18 h): when one of them fails, no side is reset and all errors are reported. Then one wait
    /// until the job queues are idle (the same as the in-order path: the wait in the reset of side A covers the oracle
    /// and Karat queues, W5, before side A and side B are reset), one read of the pristine DB, and the restore of the
    /// DB, cache, and files of each side runs concurrently through its own admin connection. A failure on one side does
    /// not cancel the other side; both are reported.
    async fn reset_pair_concurrent(&mut self, seed: &[SeedRow]) -> Result<(), String> {
        let Some(r) = self.opts.reset.clone() else {
            return Err(format!(
                "reset {}: reset is not configured",
                self.side_label(0)
            ));
        };
        let inside = (self.opts.inside_window)();
        let mut errs = Vec::new();
        let mut cfgs: [Option<ResetSide>; 2] = [None, None];
        for (i, cfg) in cfgs.iter_mut().enumerate() {
            match r.sides[i]
                .clone()
                .and_then(|side| live_oracle_fence(&side, inside).map(|()| side))
            {
                Ok(side) => *cfg = Some(side),
                Err(e) => errs.push(format!("reset {}: {e}", self.side_label(i))),
            }
        }
        let [Some(sa), Some(sb)] = cfgs else {
            return Err(errs.join("; "));
        };
        // Oracle (and Karat) jobs that are still running could write after the reset (gaps V12).
        let deadline = Instant::now() + self.opts.reset_jobs_settle;
        if let Err(e) = self.wait_oracle_jobs(deadline).await {
            return Err(format!("reset {}: {e}", self.side_label(0)));
        }
        if let Err(e) = self.ensure_pristine(&r).await {
            return Err(format!("reset {}: {e}", self.side_label(0)));
        }
        let [slot_a, slot_b] = &mut self.admin;
        let pristine = self.pristine.as_ref();
        let (ra, rb) = tokio::join!(
            reset_exec(&r.admin, slot_a, pristine, &sa, 0, seed),
            reset_exec(&r.admin, slot_b, pristine, &sb, 1, seed),
        );
        // O3: a reset (DB, cache, files) invalidates the idle queue memo.
        self.touch();
        for (i, res) in [ra, rb].into_iter().enumerate() {
            match res {
                // The DB of this side is pristine again: the `secret` values of earlier scenarios are no longer in the
                // DB.
                Ok(_) => self.secrets[i].clear(),
                Err(e) => errs.push(format!("reset {}: {e}", self.side_label(i))),
            }
        }
        if !errs.is_empty() {
            return Err(errs.join("; "));
        }
        for (i, side) in [&sa, &sb].into_iter().enumerate() {
            if matches!(side.flush, CacheFlush::KaratRedis { .. }) {
                self.settle_karat_cache()
                    .await
                    .map_err(|e| format!("reset {}: {e}", self.side_label(i)))?;
            }
        }
        Ok(())
    }

    /// [`Runner::reset_side_inner`] with the W7 time breakdown.
    async fn reset_side(&mut self, i: usize, seed: &[SeedRow]) -> Result<String, String> {
        let start = Instant::now();
        let r = self.reset_side_inner(i, seed).await;
        self.harness_stats.reset_count += 1;
        self.harness_stats.reset_seconds += start.elapsed().as_secs_f64();
        r
    }

    /// H8: waits for oracle jobs, restores the tables of side `i` from pristine, then flushes the cache of that side
    /// (in-order path and self-check; one admin connection, slot 0, as before O4).
    async fn reset_side_inner(&mut self, i: usize, seed: &[SeedRow]) -> Result<String, String> {
        let Some(r) = self.opts.reset.clone() else {
            return Err("reset is not configured".to_owned());
        };
        let side = r.sides[i].clone()?;
        // M5-D18 h item 1: the second guard, at the point of execution (the first is in `main.rs:reset_setup`).
        live_oracle_fence(&side, (self.opts.inside_window)())?;
        if self.is_oracle_side(i) {
            // Oracle jobs that are still running could write after the reset (gaps V12).
            self.wait_oracle_jobs(Instant::now() + self.opts.reset_jobs_settle)
                .await?;
        }
        self.ensure_pristine(&r).await?;
        let summary = reset_exec(
            &r.admin,
            &mut self.admin[0],
            self.pristine.as_ref(),
            &side,
            i,
            seed,
        )
        .await?;
        // The DB of this side is pristine again: the `secret` values of earlier scenarios are no longer in the DB.
        self.secrets[i].clear();
        // O3: a reset (DB, cache, files) invalidates the idle queue memo.
        self.touch();
        if matches!(side.flush, CacheFlush::KaratRedis { .. }) {
            self.settle_karat_cache().await?;
        }
        Ok(summary)
    }

    /// State of the pristine DB (read once per run through the admin connection of slot 0); fakes do not need it.
    async fn ensure_pristine(&mut self, r: &ResetSetup) -> Result<(), String> {
        let ResetDb::Mysql(opts) = &r.admin else {
            return Ok(());
        };
        if self.pristine.is_some() {
            return Ok(());
        }
        let conn = open_admin(&mut self.admin[0], opts).await?;
        let p = dbdiff::load_pristine(conn, &r.pristine)
            .await
            .map_err(|e| e.to_string())?;
        self.pristine = Some(p);
        Ok(())
    }

    /// Side `i` is the oracle (asynchronous RQ jobs): side A, or both sides in a self-check.
    fn is_oracle_side(&self, i: usize) -> bool {
        i == 0 || self.cfg.self_check
    }

    /// Delays the scenario `name`, which depends on the tick of the oracle's scheduler (`why`,
    /// [`crate::scenario::scheduler_reason`]), until it is far from a tick ([`scheduler_tick_wait`]).
    async fn scheduler_tick_guard(&mut self, name: &str, why: &str) {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default();
        let Some(wait) = scheduler_tick_wait(now.as_secs_f64()) else {
            return;
        };
        println!(
            "  oracle scheduler tick pause before {name} ({why}, tick {ORACLE_SCHEDULER_TICK_SECS} s): \
             {:.1} s",
            wait.as_secs_f64()
        );
        tokio::time::sleep(wait).await;
        self.harness_stats.scheduler_tick_waits += 1;
        self.harness_stats.scheduler_tick_seconds += wait.as_secs_f64();
    }

    /// The "before" dbdiff snapshot of side `i` (`None` when the source of changes is a fake). Only reads `self`, so O4
    /// can take the snapshots of both sides concurrently.
    async fn dbdiff_begin(&self, i: usize) -> Result<Option<Snap>, String> {
        if self.opts.fake_delta.is_some() {
            return Ok(None);
        }
        let opts = if i == 0 {
            &self.cfg.a_db
        } else {
            &self.cfg.b_db
        };
        let Some(opts) = opts.clone() else {
            return Err(
                "the database of this side is not configured (--oracle-db / --karat-db / --karat-sites)"
                    .to_owned(),
            );
        };
        if self.ddl_run {
            let r = self.opts.reset.as_ref().ok_or("reset is not configured")?;
            let ResetDb::Mysql(admin) = &r.admin else {
                return Err("ddl dbdiff requires a MariaDB admin connection".to_owned());
            };
            let pristine = (**admin).clone().database(&r.pristine);
            return DdlSnapshot::begin(&opts, &pristine)
                .await
                .map(|s| Some(Snap::Ddl(s)))
                .map_err(|e| e.to_string());
        }
        Snapshot::begin(&opts)
            .await
            .map(|s| Some(Snap::Plain(s)))
            .map_err(|e| e.to_string())
    }

    /// Changes of both sides since [`Runner::dbdiff_begin`] (end of the scenario). In order: [`Runner::dbdiff_end`] for
    /// side A (waits until the oracle and Karat job queues are idle) and then side B. O4: one wait for the queues when
    /// any side has a snapshot (the in-order path waits before side A, so side B also finishes after the queues are
    /// idle), then `Snapshot::finish` of both sides concurrently, each through its own DB connection; an error of the
    /// wait becomes an error of side A as in the in-order path. `ddl: true` scenarios and fake changes still use the
    /// in-order path.
    async fn dbdiff_end_pair(
        &mut self,
        snaps: [Option<Result<Option<Snap>, String>>; 2],
    ) -> [Result<Delta, String>; 2] {
        let plain = |s: &Option<Result<Option<Snap>, String>>| {
            !matches!(s, Some(Ok(Some(Snap::Ddl(_)))) | Some(Ok(None)))
        };
        if !self.concurrent_sides() || self.opts.fake_delta.is_some() || !snaps.iter().all(plain) {
            let mut out = Vec::with_capacity(2);
            for (i, slot) in snaps.into_iter().enumerate() {
                out.push(match slot {
                    Some(Ok(snap)) => self.dbdiff_end(i, snap).await,
                    Some(Err(e)) => Err(e),
                    None => Err("snapshot was not taken".to_owned()),
                });
            }
            let b = out.pop().unwrap_or_else(|| Err("-".into()));
            let a = out.pop().unwrap_or_else(|| Err("-".into()));
            return [a, b];
        }
        let [sa, sb] = snaps;
        let take = |s: Option<Result<Option<Snap>, String>>| -> Result<Snapshot, String> {
            match s {
                Some(Ok(Some(Snap::Plain(snap)))) => Ok(snap),
                Some(Err(e)) => Err(e),
                Some(Ok(_)) => Err("snapshot is missing".to_owned()),
                None => Err("snapshot was not taken".to_owned()),
            }
        };
        let (mut sa, sb) = (take(sa), take(sb));
        if sa.is_ok() || sb.is_ok() {
            let deadline = Instant::now() + self.opts.jobs_settle;
            if let Err(e) = self.wait_oracle_jobs(deadline).await {
                sa = Err(e);
            }
        }
        let [ca, cb] = &mut self.conns;
        let (ra, rb) = tokio::join!(
            finish_plain(ca, self.cfg.a_db.as_ref(), sa),
            finish_plain(cb, self.cfg.b_db.as_ref(), sb),
        );
        [ra, rb]
    }

    /// Changes of side `i` since [`Runner::dbdiff_begin`], after the oracle job queue is idle.
    async fn dbdiff_end(&mut self, i: usize, snap: Option<Snap>) -> Result<Delta, String> {
        if self.is_oracle_side(i) {
            self.wait_oracle_jobs(Instant::now() + self.opts.jobs_settle)
                .await?;
        }
        if let Some(f) = &self.opts.fake_delta {
            return f(i);
        }
        let snap = snap.ok_or_else(|| "snapshot is missing".to_owned())?;
        let r = match snap {
            Snap::Plain(snap) => {
                let conn = self.conn(i).await.map_err(|e| e.to_string())?;
                snap.finish(conn).await.map_err(|e| e.to_string())
            }
            Snap::Ddl(snap) => {
                let conn = self.conn(i).await.map_err(|e| e.to_string())?;
                snap.finish(conn).await.map_err(|e| e.to_string())
            }
        };
        if r.is_err() {
            self.conns[i] = None;
        }
        r
    }

    /// dbdiff report step from the changes of both sides (`tol` = the scenario's timestamp drift limit, L7-05).
    async fn dbdiff_report(
        &mut self,
        deltas: [Result<Delta, String>; 2],
        sides: &mut [Side; 2],
        tol: f64,
    ) -> StepReport {
        let labels_owned = [self.cfg.a.label.clone(), self.cfg.b.label.clone()];
        let labels = Labels {
            a: &labels_owned[0],
            b: &labels_owned[1],
        };
        let cfg = self.opts.dbdiff_cfg.clone();
        let key = if cfg.tables.values().any(|r| !r.decrypt.is_empty()) {
            self.encryption_key().await.ok()
        } else {
            None
        };
        let mut lines = Vec::new();
        let mut na = sides[0].norm.clone();
        let mut nb = sides[1].norm.clone();
        let mut report_lines = Vec::new();
        match &deltas {
            [Ok(a), Ok(b)] => {
                lines = dbdiff::compare(
                    [a, b],
                    &cfg,
                    [&mut na, &mut nb],
                    key.as_deref(),
                    labels,
                    tol,
                );
                // W4 report mode (S2): differences in non-transactional tables are recorded and do not decide the
                // status of the step.
                report_lines = dbdiff::compare_report(
                    [a, b],
                    &cfg,
                    [&mut na, &mut nb],
                    key.as_deref(),
                    labels,
                    tol,
                );
            }
            _ => {
                for (label, d) in [labels.a, labels.b].iter().zip(&deltas) {
                    if let Err(e) = d {
                        lines.push(format!("dbdiff in {label}: {e}"));
                    }
                }
            }
        }
        if !lines.is_empty() {
            let mut legend = Vec::new();
            for ph in placeholders_in(&lines.join("\n")) {
                let ra = na.raw_of(&ph).unwrap_or("-");
                let rb = nb.raw_of(&ph).unwrap_or("-");
                legend.push(format!(
                    "legend {ph}: {}={ra:?} {}={rb:?}",
                    labels.a, labels.b
                ));
            }
            lines.extend(legend);
        }
        let status = if lines.is_empty() {
            StepStatus::Pass
        } else {
            StepStatus::Fail
        };
        if !report_lines.is_empty() {
            self.harness_stats.myisam_report_scenarios += 1;
            self.harness_stats.myisam_report_lines += report_lines.len() as u64;
            lines.extend(report_lines);
        }
        StepReport {
            name: DBDIFF_STEP.to_owned(),
            status,
            http: None,
            deviation: None,
            lines,
        }
    }

    /// Self-check of `isolation: reset` (H8): reset, phase of side A, reset, phase of side B, then compare the
    /// recordings.
    async fn run_sequential(
        &mut self,
        l: &Loaded,
        initial: [Side; 2],
        dbdiff: bool,
        tick_guard: Option<String>,
        report: &mut ScenarioReport,
    ) {
        let mut recs = Vec::with_capacity(2);
        for (i, init) in initial.iter().enumerate() {
            if let Err(e) = self.reset_side(0, &l.scenario.seed).await {
                report.setup_error = Some(format!("reset before phase {}: {e}", init.target.label));
                return;
            }
            self.seed_reset_done(&l.scenario.seed);
            // One delay for both phases (phase B and the reset after it are still within SCHEDULER_TICK_BEFORE).
            if i == 0
                && let Some(why) = &tick_guard
            {
                self.scheduler_tick_guard(&l.scenario.name, why).await;
            }
            let mut side = init.clone();
            match self.record_side(l, i, &mut side, dbdiff).await {
                Ok(r) => recs.push(r),
                Err(e) => {
                    report.setup_error = Some(e);
                    return;
                }
            }
        }
        let rb = recs.pop().unwrap_or_default();
        let ra = recs.pop().unwrap_or_default();
        let mut sides = initial;
        for (side, rec) in sides.iter_mut().zip([&ra, &rb]) {
            if let Some(resp) = &rec.login {
                side.absorb_cookies(resp);
            }
        }
        for (i, (side, rec)) in sides.iter_mut().zip([&ra, &rb]).enumerate() {
            if let Some(ip) = &rec.ip {
                self.client_ips[i] = Some(ip.clone());
            }
            if let Some(ip) = &self.client_ips[i] {
                side.add_value_mask(ip, "<CLIENT_IP>", Bound::Ip);
            }
        }
        let SideRecord {
            resps: resps_a,
            dumps: dumps_a,
            waits: waits_a,
            fs: fs_a,
            redis: redis_a,
            mail: mail_a,
            mail_left: left_a,
            delta: delta_a,
            schema: schema_a,
            ..
        } = ra;
        let SideRecord {
            resps: resps_b,
            dumps: dumps_b,
            waits: waits_b,
            fs: fs_b,
            redis: redis_b,
            mail: mail_b,
            mail_left: left_b,
            delta: delta_b,
            schema: schema_b,
            ..
        } = rb;
        self.replay = Some(Replay {
            resps: [resps_a, resps_b],
            dumps: [dumps_a, dumps_b],
            waits: [waits_a, waits_b],
            fs: [fs_a, fs_b],
            redis: [redis_a, redis_b],
            mail: [mail_a, mail_b],
        });
        for (i, step) in l.scenario.steps.iter().enumerate() {
            let r = self.run_step(l, i, step, &mut sides).await;
            report.steps.push(r);
        }
        self.replay = None;
        for e in [left_a, left_b].into_iter().flatten() {
            fail_last(report, e);
        }
        if dbdiff {
            let none = || Err("difference was not recorded".to_owned());
            let tol = l.scenario.ts_tolerance.unwrap_or(DEFAULT_TS_TOLERANCE) as f64;
            let st = self
                .dbdiff_report(
                    [delta_a.unwrap_or_else(none), delta_b.unwrap_or_else(none)],
                    &mut sides,
                    tol,
                )
                .await;
            report.steps.push(st);
        }
        if self.ddl_run {
            let none = || Err("schema was not recorded".to_owned());
            let st =
                self.schema_report([schema_a.unwrap_or_else(none), schema_b.unwrap_or_else(none)]);
            report.steps.push(st);
        }
    }

    /// One side phase of an in-order self-check: login, steps (response, `capture`, `db_check` dump), logout, changes.
    async fn record_side(
        &mut self,
        l: &Loaded,
        i: usize,
        side: &mut Side,
        dbdiff: bool,
    ) -> Result<SideRecord, String> {
        let sc = &l.scenario;
        let mut rec = SideRecord::default();
        if sc.user() != "Guest" {
            self.touch();
            let resp = login(side, sc.user(), self.cfg.timeout)
                .await
                .map_err(|e| format!("login {} in {}: {e}", sc.user(), side.target.label))?;
            rec.login = Some(resp);
            if dbdiff || sc.steps.iter().any(|s| !s.db_check.is_empty()) {
                rec.ip = self.read_client_ip(i, sc.user()).await;
            }
        }
        let snap = if dbdiff {
            match self.dbdiff_begin(i).await {
                Ok(s) => s,
                Err(e) => {
                    rec.delta = Some(Err(e));
                    None
                }
            }
        } else {
            None
        };
        let mut hosts = [None, None];
        hosts[i] = Some(side.target.host.clone());
        self.open_mailbox(sc, hosts)?;
        for (idx, step) in sc.steps.iter().enumerate() {
            let req = match build_request(sc, step, side) {
                Ok(r) => r,
                Err(e) => {
                    // The comparison builds the request again and reports the same mistake.
                    rec.resps
                        .push(Err(format!("cannot build the request: {e}")));
                    continue;
                }
            };
            self.settle_before_write(sc, step).await;
            let before = self.redis_counts(i, step, side).await;
            self.touch();
            let res = exchange(sc, step, side, req, self.cfg.timeout).await;
            let Ok(x) = &res else {
                rec.resps.push(res);
                continue;
            };
            if !step.redis_check.is_empty() {
                let after = self.redis_counts(i, step, side).await;
                for (ci, d) in redis_deltas(before, after).into_iter().enumerate() {
                    rec.redis.insert((idx, ci), d);
                }
            }
            if step.expect_mail.is_some() {
                let [mail] = self.collect_mail(step, [i]).await;
                rec.mail.insert(idx, mail);
            }
            let resp = &x.resp;
            let jar_view = side.absorb_step_cookies(resp, explicit_cookie(sc, step));
            if let Ok(mut doc) = build_doc(resp.status, &resp.headers, &resp.body, jar_view) {
                if let Some(Ok(mail)) = rec.mail.get(&idx) {
                    doc[Root::Mail.key()] = Value::Array(mail.clone());
                }
                for (name, cap) in &step.capture {
                    if let Ok(v) = capture(&doc, cap) {
                        side.vars.insert(name.clone(), v);
                    }
                }
            }
            rec.resps.push(res);
            for (ci, check) in step.db_check.iter().enumerate() {
                let w = match check.where_clause().map(|w| render_str(w, &side.vars)) {
                    Some(Err(_)) => continue, // reported during the comparison
                    Some(Ok(w)) => Some(w),
                    None => None,
                };
                if let Some(ms) = check.settle()
                    && let Err(e) = self
                        .wait_oracle_jobs(Instant::now() + Duration::from_millis(ms))
                        .await
                {
                    rec.waits.insert((idx, ci), e);
                }
                let rows = self
                    .dump(i, check.table(), w.as_deref(), check.columns())
                    .await
                    .map_err(|e| e.to_string());
                rec.dumps.insert((idx, ci), rows);
            }
            for (fi, check) in step.fs_check.iter().enumerate() {
                let st = self.fs_state(i, &check.path, &side.vars).await;
                rec.fs.insert((idx, fi), st);
            }
        }
        rec.mail_left = self.mail_left().await;
        if dbdiff && rec.delta.is_none() {
            rec.delta = Some(self.dbdiff_end(i, snap).await);
        }
        if self.ddl_run {
            rec.schema = Some(self.schema_delta(i).await);
        }
        self.leave();
        teardown_logout(side, self.cfg.timeout).await;
        Ok(rec)
    }

    /// Opens a [`Session`] for the user of the scenario `loaded` (its steps are ignored): login on both sides.
    pub async fn open_session(&mut self, loaded: Loaded) -> Result<Session, String> {
        let sc = &loaded.scenario;
        let mut sides = self.new_sides(sc)?;
        self.touch();
        if sc.user() != "Guest" {
            let errs = login_sides(
                &mut sides,
                sc.user(),
                self.cfg.timeout,
                self.concurrent_sides(),
            )
            .await;
            if let Some(e) = errs.into_iter().next() {
                return Err(e);
            }
        }
        Ok(Session { loaded, sides })
    }

    /// Runs one step in the session (`index` is only for the names of the `--dump` files).
    pub async fn run_session_step(
        &mut self,
        session: &mut Session,
        index: usize,
        step: &Step,
    ) -> StepReport {
        for side in &mut session.sides {
            side.reset_norm();
        }
        self.run_step(&session.loaded, index, step, &mut session.sides)
            .await
    }

    /// Logs out both sides (the result is ignored).
    pub async fn close_session(&mut self, mut session: Session) {
        self.touch();
        teardown_sides(
            &mut session.sides,
            self.cfg.timeout,
            self.concurrent_sides(),
        )
        .await;
    }

    async fn run_step(
        &mut self,
        l: &Loaded,
        index: usize,
        step: &Step,
        sides: &mut [Side; 2],
    ) -> StepReport {
        // O3: the request (and the realtime step) of this step invalidates the idle queue memo.
        self.touch();
        // H5: lines since the previous step (or the scenario setup) belong to the previous step.
        if let Some(run) = &mut self.log {
            let lines = run.tail.read_new();
            let (at, phase) = match index.checked_sub(1) {
                Some(prev) => (prev, Phase::After),
                None => (0, Phase::Setup),
            };
            run.attr.add(at, phase, &lines);
        }
        let rep = self.run_step_inner(l, index, step, sides).await;
        if let Some(run) = &mut self.log {
            let lines = run.tail.read_new();
            run.attr.add(index, Phase::Step, &lines);
        }
        // The request window (evidence for the time prefix of hash names, `normalize::ReqWindow`) only applies to the
        // response and `db_check` of this step, not to the next step or the dbdiff at the end of the scenario.
        for side in sides.iter_mut() {
            side.norm.set_window(None);
        }
        rep
    }

    async fn run_step_inner(
        &mut self,
        l: &Loaded,
        index: usize,
        step: &Step,
        sides: &mut [Side; 2],
    ) -> StepReport {
        let sc = &l.scenario;
        let labels_owned = [self.cfg.a.label.clone(), self.cfg.b.label.clone()];
        let labels = Labels {
            a: &labels_owned[0],
            b: &labels_owned[1],
        };
        let mut rep = StepReport {
            name: step.name.clone(),
            status: StepStatus::Fail,
            http: None,
            deviation: step.deviation.clone(),
            lines: Vec::new(),
        };

        let mut resps = Vec::with_capacity(2);
        // Socket events per side (a `realtime` step), which become the `realtime` root of the response document.
        let mut events: [Option<Vec<Value>>; 2] = [None, None];
        // `redis_check` (G2-fix-c): the difference per side measured by this run (not a self-check recording).
        let mut redis_live: [Vec<Result<i64, String>>; 2] = [Vec::new(), Vec::new()];
        let concurrent = self.concurrent_sides();
        if concurrent {
            // O4: the requests of both sides are built first (build errors are reported per side, without sending
            // anything) and then sent concurrently; so is the realtime step (socket, subscribe, trigger, and pause per
            // side run at the same time). Send errors of both sides are reported (a failure on one side does not hide
            // the other side).
            let mut reqs = Vec::with_capacity(2);
            for side in sides.iter() {
                match build_request(sc, step, side) {
                    Ok(r) => reqs.push(Some(r)),
                    Err(e) => {
                        rep.lines.push(format!(
                            "{}: cannot build the request: {e}",
                            side.target.label
                        ));
                        reqs.push(None);
                    }
                }
            }
            let (Some(Some(rb)), Some(Some(ra))) = (reqs.pop(), reqs.pop()) else {
                return rep;
            };
            self.settle_before_write(sc, step).await;
            let timeout = self.cfg.timeout;
            let (ba, bb) = tokio::join!(
                self.redis_counts(0, step, &sides[0]),
                self.redis_counts(1, step, &sides[1]),
            );
            let (xa, xb) = tokio::join!(
                exchange(sc, step, &sides[0], ra, timeout),
                exchange(sc, step, &sides[1], rb, timeout),
            );
            if !step.redis_check.is_empty() {
                let (aa, ab) = tokio::join!(
                    self.redis_counts(0, step, &sides[0]),
                    self.redis_counts(1, step, &sides[1]),
                );
                redis_live = [redis_deltas(ba, aa), redis_deltas(bb, ab)];
            }
            self.harness_stats.concurrent_steps += 1;
            for (si, res) in [xa, xb].into_iter().enumerate() {
                match res {
                    Ok(x) => {
                        resps.push(x.resp);
                        events[si] = x.events;
                    }
                    Err(e) => rep.lines.push(format!("{}: {e}", sides[si].target.label)),
                }
            }
            if !rep.lines.is_empty() {
                return rep;
            }
        }
        // In order (self-check, self-check recording, `serial_sides`): side A is sent and answered first, then side B.
        for (si, side) in sides.iter().enumerate().filter(|_| !concurrent) {
            let req = match build_request(sc, step, side) {
                Ok(r) => r,
                Err(e) => {
                    rep.lines.push(format!(
                        "{}: cannot build the request: {e}",
                        side.target.label
                    ));
                    return rep;
                }
            };
            let res = match &self.replay {
                Some(r) => r.resps[si]
                    .get(index)
                    .cloned()
                    .unwrap_or_else(|| Err("response was not recorded".to_owned())),
                None => {
                    self.settle_before_write(sc, step).await;
                    // In order: the Redis difference of each side is measured around the request of that side only.
                    let before = self.redis_counts(si, step, side).await;
                    let res = exchange(sc, step, side, req, self.cfg.timeout).await;
                    if !step.redis_check.is_empty() {
                        let after = self.redis_counts(si, step, side).await;
                        redis_live[si] = redis_deltas(before, after);
                    }
                    res
                }
            };
            match res {
                Ok(x) => {
                    resps.push(x.resp);
                    events[si] = x.events;
                }
                Err(e) => {
                    rep.lines.push(format!("{}: {e}", side.target.label));
                    return rep;
                }
            }
        }
        // Emails of this step from the sink, which become the `mail` root of the response document.
        let mut mails: [Option<Vec<Value>>; 2] = [None, None];
        if step.expect_mail.is_some() {
            let got = match &self.replay {
                Some(r) => [0, 1].map(|si| {
                    let mail = r.mail[si].get(&index).cloned();
                    mail.unwrap_or_else(|| Err("email was not recorded".to_owned()))
                }),
                None => self.collect_mail(step, [0, 1]).await,
            };
            for (slot, mail) in mails.iter_mut().zip(got) {
                match mail {
                    Ok(mail) => *slot = Some(mail),
                    Err(e) if rep.lines.contains(&e) => {}
                    Err(e) => rep.lines.push(e),
                }
            }
            if !rep.lines.is_empty() {
                rep.http = Some((resps[0].status, resps[1].status));
                return rep;
            }
        }
        let [ra, rb] = [&resps[0], &resps[1]];
        rep.http = Some((ra.status, rb.status));
        // K29 (G5-INT-2): a `make_autoname("hash")` name made by this request carries the time prefix of its window.
        for (side, resp) in sides.iter_mut().zip([ra, rb]) {
            side.norm.set_window(resp.window);
        }
        // Differences that `deviation` never forgives (see the module documentation).
        let mut hard_fail = false;
        if step.request.method == "HEAD" {
            for (side, resp) in sides.iter().zip([ra, rb]) {
                if !resp.body.is_empty() {
                    hard_fail = true;
                    rep.lines.push(format!(
                        "HEAD: body is not empty in {} ({} bytes)",
                        side.target.label,
                        resp.body.len()
                    ));
                }
            }
        }

        // Stage 1: raw document + capture.
        let mut parsed = Vec::with_capacity(2);
        // H6: a JSON body that fails to parse is recorded and no longer silent (it does not decide the status of the
        // step).
        let mut warnings = Vec::new();
        let explicit = explicit_cookie(sc, step);
        let extra = events.iter_mut().zip(&mut mails);
        for ((side, resp), (ev, mail)) in sides.iter_mut().zip([ra, rb]).zip(extra) {
            let jar_view = side.absorb_step_cookies(resp, explicit);
            match build_doc_checked(resp.status, &resp.headers, &resp.body, jar_view) {
                Ok((mut d, warn)) => {
                    if let Some(w) = warn {
                        warnings.push(format!("WARNING {}: {w}", side.target.label));
                    }
                    if let (Some(ev), Value::Object(m)) = (ev.take(), &mut d) {
                        m.insert(Root::Realtime.key().to_owned(), Value::Array(ev));
                    }
                    if let Some(mail) = mail.take() {
                        d[Root::Mail.key()] = Value::Array(mail);
                    }
                    parsed.push(d);
                }
                Err(e) => {
                    rep.lines.push(e.to_string());
                    return rep;
                }
            }
        }
        for (name, cap) in &step.capture {
            for (i, (side, doc)) in sides.iter_mut().zip(&parsed).enumerate() {
                match capture(doc, cap) {
                    Ok(v) => {
                        if let Some(ph) = cap.secret() {
                            let (text, ph) = (value_text(&v), format!("<{ph}>"));
                            side.norm.add_secret(&text, &ph);
                            self.secrets[i].push((text, ph));
                        }
                        side.vars.insert(name.clone(), v);
                    }
                    Err(e) => rep
                        .lines
                        .push(format!("capture `{name}` in {}: {e}", side.target.label)),
                }
            }
        }

        // `ignore`: body keys that are not deterministic on the oracle are dropped from both sides (also `raw`, also
        // self-check).
        let mut ignored = Vec::with_capacity(step.ignore.len());
        for ig in &step.ignore {
            match ExpectPath::parse(&ig.path) {
                Ok(p) if crate::ignore::valid_path(&p) => ignored.push(p),
                Ok(_) => {
                    hard_fail = true;
                    rep.lines.push(format!(
                        "ignore `{}`: must be rooted at body and end in a key",
                        ig.path
                    ));
                }
                Err(e) => {
                    hard_fail = true;
                    rep.lines.push(format!("ignore `{}`: {e}", ig.path));
                }
            }
        }
        for doc in &mut parsed {
            crate::ignore::apply(doc, &ignored);
        }

        // `listdir_order` (K12): the `os.listdir` order is made canonical on both sides (also `raw`, also self-check).
        let mut listdir = Vec::with_capacity(step.listdir_order.len());
        for e in &step.listdir_order {
            match ExpectPath::parse(&e.path) {
                Ok(path) if crate::listdir::valid_path(&path) => {
                    listdir.push(crate::listdir::Entry { path, form: e.form });
                }
                Ok(_) => {
                    hard_fail = true;
                    rep.lines.push(format!(
                        "listdir_order `{}`: must be rooted at body (no $keys/$len)",
                        e.path
                    ));
                }
                Err(err) => {
                    hard_fail = true;
                    rep.lines.push(format!("listdir_order `{}`: {err}", e.path));
                }
            }
        }
        for (label, doc) in [labels.a, labels.b].into_iter().zip(&mut parsed) {
            for p in crate::listdir::apply(doc, &listdir) {
                hard_fail = true;
                rep.lines.push(format!("{p} in {label}"));
            }
        }

        // Stages 2 and 3: masks and then tokens.
        let mut prepared = parsed;
        let site_file = crate::normalize::is_site_file_path(&step.request.path);
        for (side, doc) in sides.iter_mut().zip(prepared.iter_mut()) {
            // H7: of the nginx ETag of an uploaded file only the size part is compared.
            if site_file && let Err(e) = crate::normalize::mask_file_etag(doc) {
                rep.lines.push(e.to_string());
                return rep;
            }
            if let Some(mail) = doc.get_mut(Root::Mail.key()) {
                crate::mime_norm::mask(mail);
            }
            if let Err(e) = mask(doc, &side.norm) {
                rep.lines.push(e.to_string());
                return rep;
            }
            apply_volatile(doc, &mut side.norm);
        }
        let mut na = prepared[0].clone();
        let mut nb = prepared[1].clone();
        {
            let [sa, sb] = sides_mut(sides);
            if let Err(e) = normalize_pair(&mut na, &mut nb, &mut sa.norm, &mut sb.norm) {
                rep.lines.push(e.to_string());
                return rep;
            }
        }
        let mut unordered = Vec::new();
        for p in &step.unordered {
            match ExpectPath::parse(p) {
                Ok(path) => {
                    sort_unordered(&mut na, &path);
                    sort_unordered(&mut nb, &path);
                    unordered.push(path);
                }
                Err(e) => {
                    hard_fail = true;
                    rep.lines.push(format!("unordered `{p}`: {e}"));
                }
            }
        }
        for p in &step.unordered_keys {
            match ExpectPath::parse(p) {
                Ok(path) => {
                    for (label, doc) in [(labels.a, &mut na), (labels.b, &mut nb)] {
                        if sort_keys_at(doc, &path) > 0 {
                            hard_fail = true;
                            rep.lines.push(format!(
                                "unordered_keys `{p}`: array in {label}; did you mean `{p}[*]`?"
                            ));
                        }
                    }
                }
                Err(e) => {
                    hard_fail = true;
                    rep.lines.push(format!("unordered_keys `{p}`: {e}"));
                }
            }
        }
        // M5-D18 h: number tolerance per path (`Retry-After` 3600 vs 3599) before the comparison.
        for (p, n) in &step.tolerance {
            match ExpectPath::parse(p) {
                Ok(path) => align_within_tolerance(&na, &mut nb, &path, *n),
                Err(e) => {
                    hard_fail = true;
                    rep.lines.push(format!("tolerance `{p}`: {e}"));
                }
            }
        }
        let tol = sc.ts_tolerance.unwrap_or(DEFAULT_TS_TOLERANCE) as f64;

        let mut body_failed = false;
        let mut raw_lines = Vec::new();
        for p in &step.expect_same {
            let path = match ExpectPath::parse(p) {
                Ok(path) => path,
                Err(e) => {
                    hard_fail = true;
                    rep.lines.push(format!("path `{p}`: {e}"));
                    continue;
                }
            };
            let (va, vb) = (path.extract(&na), path.extract(&nb));
            // A misspelled field name is empty on both sides, so it looks equal.
            if path.root == Root::Mail
                && va.as_ref().is_none_or(Value::is_null)
                && vb.as_ref().is_none_or(Value::is_null)
                && !crate::mime_norm::is_bare_newlines(&path)
            {
                hard_fail = true;
                rep.lines.push(format!("`{p}`: empty on both sides"));
                continue;
            }
            let d = diff_opt(p, va.as_ref(), vb.as_ref(), labels);
            if d.is_empty() {
                let in_unordered = unordered.iter().any(|u| u.covers(&path));
                if !in_unordered
                    && let (Some(x), Some(y)) =
                        (path.extract(&prepared[0]), path.extract(&prepared[1]))
                {
                    drift(p, &x, &y, tol, labels, &mut rep.lines);
                }
            } else if path.root == Root::Raw {
                raw_lines = d;
            } else {
                body_failed |= path.root == Root::Body;
                // ADR 0002: the error shape must be equal even when a deviation forgives its text (Tier B).
                hard_fail |= path.root == Root::ErrorShape;
                rep.lines.extend(d);
            }
        }
        if !raw_lines.is_empty() {
            if body_failed {
                // A raw difference almost always follows from a body difference that is already reported; keep it
                // short.
                rep.lines
                    .push("raw: differs (see the body difference above)".to_owned());
            } else {
                rep.lines.extend(raw_lines);
            }
        }

        for (ci, check) in step.db_check.iter().enumerate() {
            self.db_check(check, (index, ci), sides, tol, labels, &mut rep.lines)
                .await;
        }
        for (fi, check) in step.fs_check.iter().enumerate() {
            self.fs_check(check, (index, fi), sides, labels, &mut rep.lines)
                .await;
        }
        for (ci, check) in step.redis_check.iter().enumerate() {
            let got = |si: usize| -> Result<i64, String> {
                match &self.replay {
                    Some(r) => r.redis[si]
                        .get(&(index, ci))
                        .cloned()
                        .unwrap_or_else(|| Err("difference was not captured".to_owned())),
                    None => redis_live[si]
                        .get(ci)
                        .cloned()
                        .unwrap_or_else(|| Err("difference was not measured".to_owned())),
                }
            };
            rep.lines
                .extend(compare_redis(check, [got(0), got(1)], labels));
        }

        if let Some(dir) = &self.cfg.dump_dir {
            dump_step(dir, l, index, &labels_owned, &na, &nb);
        }

        if !rep.lines.is_empty() {
            let mut legend = Vec::new();
            for ph in placeholders_in(&rep.lines.join("\n")) {
                let ra = sides[0].norm.raw_of(&ph).unwrap_or("-");
                let rb = sides[1].norm.raw_of(&ph).unwrap_or("-");
                legend.push(format!(
                    "legend {ph}: {}={ra:?} {}={rb:?}",
                    labels.a, labels.b
                ));
            }
            rep.lines.extend(legend);
        }
        let excused = step.deviation.is_some() && !self.cfg.self_check && !hard_fail;
        rep.status = match (rep.lines.is_empty(), excused) {
            (true, _) => StepStatus::Pass,
            (false, true) => StepStatus::Deviation,
            (false, false) => StepStatus::Fail,
        };
        rep.lines.extend(warnings);
        rep
    }

    /// Starts reading the sink's record from its end, when the scenario has a step with `expect_mail`.
    fn open_mailbox(&mut self, sc: &Scenario, hosts: [Option<String>; 2]) -> Result<(), String> {
        let wanted = sc.steps.iter().any(|s| s.expect_mail.is_some());
        self.mailbox = match &self.opts.smtp_log {
            Some(log) if wanted => {
                Some(Mailbox::open(log, hosts.each_ref().map(Option::as_deref))?)
            }
            _ => None,
        };
        Ok(())
    }

    /// Emails of a step with `expect_mail` for the sides in `want`: waits until the job queue is empty, then reads the
    /// sink until every side has `count` emails or `settle_ms` is used up.
    async fn collect_mail<const N: usize>(
        &mut self,
        step: &Step,
        want: [usize; N],
    ) -> [SideMail; N] {
        let expect = step.expect_mail.unwrap_or(ExpectMail {
            count: 0,
            settle_ms: 0,
        });
        let deadline = Instant::now() + Duration::from_millis(expect.settle_ms);
        if let Err(e) = self.wait_oracle_jobs(deadline).await {
            return want.map(|_| Err(format!("expect_mail: {e}")));
        }
        let labels = [&self.cfg.a.label, &self.cfg.b.label];
        let Some(mailbox) = &mut self.mailbox else {
            return want.map(|_| Err("expect_mail: the SMTP sink log was not opened".to_owned()));
        };
        loop {
            if let Err(e) = mailbox.read() {
                // The host does not point to a side, so the known counts per side show which side is short.
                let counts = want.map(|side| {
                    let n = mailbox.count(side);
                    format!("{} {n} of {}", labels[side], expect.count)
                });
                let e = format!("expect_mail: {e} (known emails: {})", counts.join(", "));
                return want.map(|_| Err(e.clone()));
            }
            let done = want.iter().all(|side| mailbox.count(*side) >= expect.count);
            if done || Instant::now() >= deadline {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        want.map(|side| {
            let mails = mailbox.take(side);
            if mails.len() == expect.count {
                return Ok(mails);
            }
            let list: Vec<String> = mails.iter().map(summary).collect();
            Err(format!(
                "expect_mail: {} sent {} emails, expected {}: [{}]",
                labels[side],
                mails.len(),
                expect.count,
                list.join(", ")
            ))
        })
    }

    /// Closes the sink's record at the end of the scenario. `Some` = reason of the failure: an email that no step
    /// expected, or a queue that does not become empty.
    async fn mail_left(&mut self) -> Option<String> {
        self.mailbox.as_ref()?;
        let waited = self
            .wait_oracle_jobs(Instant::now() + self.opts.jobs_settle)
            .await;
        let mut mailbox = self.mailbox.take()?;
        if let Err(e) = waited.and_then(|()| mailbox.read()) {
            return Some(format!("expect_mail: end of scenario: {e}"));
        }
        let left: Vec<String> = [&self.cfg.a.label, &self.cfg.b.label]
            .into_iter()
            .enumerate()
            .filter_map(|(side, label)| {
                let list: Vec<String> = mailbox.take(side).iter().map(summary).collect();
                (!list.is_empty()).then(|| format!("{label} sent [{}]", list.join(", ")))
            })
            .collect();
        (!left.is_empty()).then(|| {
            let list = left.join("; ");
            format!("expect_mail: emails not expected by any step: {list}")
        })
    }

    /// Number of elements of every `redis_check` key of the step on side `i` (empty when the step has no
    /// `redis_check`).
    async fn redis_counts(&self, i: usize, step: &Step, side: &Side) -> Vec<Result<i64, String>> {
        let mut out = Vec::with_capacity(step.redis_check.len());
        for check in &step.redis_check {
            out.push(self.redis_count(i, check, &side.vars).await);
        }
        out
    }

    /// `LLEN`/`ZCARD` of `<db>|<key>` in the Redis source of side `i` (read-only). A live oracle only inside a window.
    async fn redis_count(
        &self,
        i: usize,
        check: &crate::scenario::RedisCheck,
        vars: &Vars,
    ) -> Result<i64, String> {
        let key = render_str(&check.key, vars).map_err(|e| e.to_string())?;
        let cmd = check.kind.command();
        match &self.opts.redis[i] {
            None => Err("the Redis source of this side is not configured".to_owned()),
            Some(RedisSource::Fake(f)) => f(i, cmd, &key),
            Some(RedisSource::Tcp { addr, db }) => {
                crate::oracle_jobs::redis_int_tcp(addr, &[cmd, &format!("{db}|{key}")]).await
            }
            Some(RedisSource::OracleCompose { project, db }) => {
                if !(self.opts.inside_window)() {
                    return Err(
                        "NOT-RUN: read of the live oracle redis-cache outside the oracle window (M5-D18 h)"
                            .to_owned(),
                    );
                }
                crate::oracle_jobs::redis_int_compose(project, &[cmd, &format!("{db}|{key}")]).await
            }
        }
    }

    /// H2: state of the file of one `fs_check` entry on both sides (the recording in an in-order self-check).
    async fn fs_check(
        &mut self,
        check: &FsCheck,
        at: (usize, usize),
        sides: &[Side; 2],
        labels: Labels<'_>,
        lines: &mut Vec<String>,
    ) {
        let mut states = Vec::with_capacity(2);
        for (i, side) in sides.iter().enumerate() {
            let label = if i == 0 { labels.a } else { labels.b };
            let st = match &self.replay {
                Some(r) => r.fs[i]
                    .get(&at)
                    .cloned()
                    .unwrap_or_else(|| Err("file state was not recorded".to_owned())),
                None => self.fs_state(i, &check.path, &side.vars).await,
            };
            match st {
                Ok(s) => states.push(s),
                Err(e) => {
                    lines.push(format!("fs_check `{}` in {label}: {e}", check.path));
                    return;
                }
            }
        }
        lines.extend(crate::fsdiff::compare(
            &check.path,
            check.sha256.as_deref(),
            check.absent,
            [&states[0], &states[1]],
            [labels.a, labels.b],
        ));
    }

    /// `sha256` of the file `path` (rendered with the side's variables) on side `i`, `None` when it does not exist.
    async fn fs_state(&self, i: usize, path: &str, vars: &Vars) -> Result<Option<String>, String> {
        let rel = render_str(path, vars).map_err(|e| e.to_string())?;
        let src = self.opts.fs[i].as_ref().ok_or_else(|| {
            "the file source of this side is not configured (oracle: compose project; Karat: --karat-sites)".to_owned()
        })?;
        crate::fsdiff::read_state(src, i, &rel).await
    }

    async fn db_check(
        &mut self,
        check: &DbCheck,
        at: (usize, usize),
        sides: &mut [Side; 2],
        tol: f64,
        labels: Labels<'_>,
        lines: &mut Vec<String>,
    ) {
        let table = check.table();
        let mut wheres: [Option<String>; 2] = [None, None];
        for (i, side) in sides.iter().enumerate() {
            match check.where_clause().map(|w| render_str(w, &side.vars)) {
                Some(Err(e)) => {
                    lines.push(format!("db_check {table} in {}: {e}", side.target.label));
                    return;
                }
                Some(Ok(w)) => wheres[i] = Some(w),
                None => {}
            }
        }
        // H5: the oracle's asynchronous writes (RQ jobs after the commit) must be finished first; without this, an
        // intermediate state that happens to be the same on both sides (e.g. a Version not yet deleted on either side)
        // passes as "equal". In-order self-check: the dump was already taken in its side phase (after waiting for the
        // jobs), a single attempt.
        let replaying = self.replay.is_some();
        if let Some(r) = &self.replay {
            for w in &r.waits {
                if let Some(e) = w.get(&at) {
                    lines.push(format!("db_check {table}: {e}"));
                }
            }
        }
        let deadline = check
            .settle()
            .filter(|_| !replaying)
            .map(|ms| Instant::now() + Duration::from_millis(ms));
        if let Some(dl) = deadline
            && let Err(e) = self.wait_oracle_jobs(dl).await
        {
            lines.push(format!("db_check {table}: {e}"));
        }
        loop {
            let attempt = match self.db_attempt(check, at, &wheres, sides, labels).await {
                Ok(a) => a,
                Err(errs) => {
                    lines.extend(errs);
                    return;
                }
            };
            let path = format!("db[{table}]");
            let d = diff_opt(
                &path,
                Some(&attempt.norm[0]),
                Some(&attempt.norm[1]),
                labels,
            );
            let expired = deadline.is_none_or(|dl| Instant::now() >= dl);
            if d.is_empty() || expired || replaying || !attempt.notes.is_empty() {
                let [sa, sb] = attempt.side_norm;
                sides[0].norm = sa;
                sides[1].norm = sb;
                lines.extend(attempt.notes);
                if d.is_empty() {
                    drift(&path, &attempt.raw[0], &attempt.raw[1], tol, labels, lines);
                } else {
                    if let Some(ms) = check.settle().filter(|_| !replaying) {
                        lines.push(format!("db[{table}]: still differs after settle {ms} ms"));
                    }
                    lines.extend(d);
                }
                return;
            }
            tokio::time::sleep(self.opts.settle_poll).await;
        }
    }

    /// One dump of both sides: rows → `decrypt` → H1 sort (key masked per side) → masks → `volatile` → paired
    /// normalization. The normalization uses a copy of the side's state; the caller only installs it for the last
    /// attempt (`settle` does not shift the placeholder numbers).
    async fn db_attempt(
        &mut self,
        check: &DbCheck,
        at: (usize, usize),
        wheres: &[Option<String>; 2],
        sides: &[Side; 2],
        labels: Labels<'_>,
    ) -> Result<DbAttempt, Vec<String>> {
        let table = check.table();
        let mut notes = Vec::new();
        let mut raw = Vec::with_capacity(2);
        let mut norms = Vec::with_capacity(2);
        for (i, side) in sides.iter().enumerate() {
            let label = if i == 0 { labels.a } else { labels.b };
            let recorded = self.replay.as_ref().map(|r| r.dumps[i].get(&at).cloned());
            let mut rows = match recorded {
                Some(Some(r)) => {
                    r.map_err(|e| vec![format!("db_check {table} in {label}: {e}")])?
                }
                Some(None) => {
                    return Err(vec![format!(
                        "db_check {table} in {label}: dump was not recorded"
                    )]);
                }
                None => self
                    .dump(i, table, wheres[i].as_deref(), check.columns())
                    .await
                    .map_err(|e| vec![format!("db_check {table} in {label}: {e}")])?,
            };
            if !check.decrypt().is_empty() {
                match self.encryption_key().await {
                    Ok(key) => decrypt_rows(&mut rows, check.decrypt(), &key, |msg| {
                        notes.push(format!("db_check {table} in {label}: {msg}"));
                    }),
                    Err(e) => notes.push(format!("db_check {table}: decrypt: {e}")),
                }
            }
            let norm = side.norm.clone();
            let mut dump = db::finish(&mut rows, &|s: &str| {
                norm.mask_str(s).unwrap_or_else(|| s.to_owned())
            });
            let mut norm = norm;
            mask_plain(&mut dump, &norm);
            apply_volatile(&mut dump, &mut norm);
            raw.push(dump);
            norms.push(norm);
        }
        let (mut da, mut db) = (raw[0].clone(), raw[1].clone());
        let mut nb = norms.pop().unwrap_or_default();
        let mut na = norms.pop().unwrap_or_default();
        normalize_pair(&mut da, &mut db, &mut na, &mut nb).map_err(|e| vec![e.to_string()])?;
        let rb = raw.pop().unwrap_or_default();
        let ra = raw.pop().unwrap_or_default();
        Ok(DbAttempt {
            raw: [ra, rb],
            norm: [da, db],
            side_norm: [na, nb],
            notes,
        })
    }

    async fn dump(
        &mut self,
        side: usize,
        table: &str,
        where_clause: Option<&str>,
        columns: Option<&[String]>,
    ) -> Result<Vec<DumpRow>, DbError> {
        if let DbSource::Fake(f) = &self.opts.db {
            let mut rows = f(side, table, where_clause)?;
            if let Some(cols) = columns {
                for r in &mut rows {
                    r.values.retain(|k, _| cols.contains(k));
                }
            }
            return Ok(rows);
        }
        let conn = self.conn(side).await?;
        let r = db::fetch_rows(conn, table, where_clause, columns).await;
        if r.is_err() {
            // The connection may be broken; open it again on the next use.
            self.conns[side] = None;
        }
        r
    }

    /// Autocommit connection to the DB of side `side` (opened once, reopened after an error).
    async fn conn(&mut self, side: usize) -> Result<&mut MySqlConnection, DbError> {
        let opts = if side == 0 {
            &self.cfg.a_db
        } else {
            &self.cfg.b_db
        };
        open_conn(&mut self.conns[side], opts.as_ref()).await
    }

    /// H2: the client IP of each side from `tabUser.last_ip` of the scenario user (written by the setup login:
    /// `sessions.py: update_user_metadata`) becomes the mask `<CLIENT_IP>`. The oracle sees the docker gateway, Karat
    /// `127.0.0.1` (M2-D17). A failure to read the DB is ignored: the next `db_check` reports it by itself. Without a
    /// user (Guest/token scenario) or when `last_ip` is empty, the IP that the side learned in an earlier scenario is
    /// used (`client_ips`).
    async fn learn_client_ip(&mut self, sides: &mut [Side; 2], user: Option<&str>) {
        for (i, side) in sides.iter_mut().enumerate() {
            if let Some(user) = user
                && let Some(ip) = self.read_client_ip(i, user).await
            {
                self.client_ips[i] = Some(ip);
            }
            if let Some(ip) = &self.client_ips[i] {
                side.add_value_mask(ip, "<CLIENT_IP>", Bound::Ip);
            }
        }
    }

    /// K-M5-66 item 5 (G4 dress rehearsal W8): a Guest scenario with `isolation: reset` that compares DB content (e.g.
    /// `write/auth/login_lockout`, `tabActivity Log.ip_address`) used to depend on an earlier scenario with a user in
    /// the same run for the `<CLIENT_IP>` mask; in a subset without such a scenario the IPs of the oracle (docker
    /// gateway) and Karat (`127.0.0.1`) were not masked. This probe logs in [`IP_PROBE_USER`] on both sides, reads its
    /// `last_ip` ([`Self::learn_client_ip`], `frappe/auth.py:LoginManager.post_login`, the same column as with a setup
    /// login), and then logs out. Called before the reset of the scenario (the reset restores the residue of the
    /// login). A failed login is only printed: the scenario dbdiff then reports the different IPs by itself, nothing is
    /// hidden.
    async fn probe_client_ips(&mut self, sc: &Scenario) {
        let mut probe = match self.new_sides(sc) {
            Ok(s) => s,
            Err(e) => {
                println!("  note: <CLIENT_IP> probe did not run: {e}");
                return;
            }
        };
        self.touch();
        let concurrent = self.concurrent_sides();
        let errs = login_sides(&mut probe, IP_PROBE_USER, self.cfg.timeout, concurrent).await;
        if errs.is_empty() {
            self.learn_client_ip(&mut probe, Some(IP_PROBE_USER)).await;
        }
        teardown_sides(&mut probe, self.cfg.timeout, concurrent).await;
        let learned: Vec<String> = self
            .client_ips
            .iter()
            .zip([&self.cfg.a.label, &self.cfg.b.label])
            .map(|(ip, label)| format!("{label}={}", ip.as_deref().unwrap_or("?")))
            .collect();
        println!(
            "  <CLIENT_IP> probe (K-M5-66 item 5, login {IP_PROBE_USER} before reset): {}{}",
            learned.join(", "),
            if errs.is_empty() {
                String::new()
            } else {
                format!("; {}", errs.join("; "))
            }
        );
    }

    /// `tabUser.last_ip` of the user in the DB of side `i` (empty/failed = `None`).
    async fn read_client_ip(&mut self, i: usize, user: &str) -> Option<String> {
        let where_clause = format!("`name` = '{}'", user.replace('\'', "''"));
        let cols = ["last_ip".to_owned()];
        let rows = self
            .dump(i, "tabUser", Some(&where_clause), Some(&cols))
            .await
            .ok()?;
        match rows.first().and_then(|r| r.values.get("last_ip")) {
            Some(Value::String(ip)) if !ip.trim().is_empty() => Some(ip.trim().to_owned()),
            _ => None,
        }
    }

    /// Waits until the oracle's RQ job queue is idle, for at most [`Options::jobs_settle`] (used before the full
    /// dbdiff, K17).
    pub async fn settle_oracle_jobs(&mut self) -> Result<(), String> {
        self.wait_oracle_jobs(Instant::now() + self.opts.jobs_settle)
            .await
    }

    /// Opt-in isolation of the full dbdiff (K-M5-73 b, `suite::Exec::isolate`): restores both DBs, caches, and files to
    /// pristine after a scenario with `full_dbdiff.isolate`, through the same path as the reset before an
    /// `isolation: reset` scenario (H8; live oracle guard M5-D18 h, wait for the job queue). Self-check: side A only
    /// (one DB).
    pub async fn isolate_reset(&mut self) -> Result<(), String> {
        self.reset_ready().map_err(|e| format!("reset {e}"))?;
        if self.cfg.self_check {
            self.reset_side(0, &[])
                .await
                .map_err(|e| format!("reset {}: {e}", self.side_label(0)))?;
            self.seed_reset_done(&[]);
            return Ok(());
        }
        self.reset_pair(&[]).await
    }

    /// Leftover `seed:` rows of an earlier run whose process was killed before it could restore the DB (K-M6-13; e.g.
    /// the hard time limit of `scripts/ci.sh`): any row in [`SEED_TABLES`]. The fixture snapshot and newsite do not
    /// contain them. Called once before the first scenario. When there are any, both DBs are restored
    /// ([`Runner::isolate_reset`]); without an available reset the run is rejected. A live oracle side is not checked:
    /// `seed:` is never written there ([`seed_fence`]). Returns the note lines to print.
    pub async fn restore_seed_leftovers(
        &mut self,
        live_oracle: bool,
    ) -> Result<Vec<String>, String> {
        let mut notes = Vec::new();
        let mut left = Vec::new();
        let sides = if self.cfg.self_check { 1 } else { 2 };
        for i in 0..sides {
            let db = if i == 0 {
                &self.cfg.a_db
            } else {
                &self.cfg.b_db
            };
            if db.is_none() || (i == 0 && live_oracle) {
                continue;
            }
            for table in SEED_TABLES {
                let rows = self.dump(i, table, None, Some(&["name".to_owned()])).await;
                let label = self.side_label(i);
                match rows {
                    Ok(rows) if rows.is_empty() => {}
                    Ok(rows) => {
                        let names: Vec<String> = rows
                            .iter()
                            .map(|r| match r.values.get("name") {
                                Some(Value::String(s)) => s.clone(),
                                other => format!("{other:?}"),
                            })
                            .collect();
                        left.push(format!("{label} {table}: {}", names.join(", ")));
                    }
                    Err(e) => notes.push(format!(
                        "warning: `seed:` leftovers in {label} cannot be checked: {table}: {e}"
                    )),
                }
            }
        }
        if left.is_empty() {
            return Ok(notes);
        }
        let left = left.join("; ");
        self.isolate_reset().await.map_err(|e| {
            format!(
                "NOT-RUN: leftover rows in `seed:` tables ({left}), e.g. from a run that was killed, and the DB cannot \
                 be restored: {e}. Restore the DB or run with DIFFTEST_RESET=all (K-M6-13)"
            )
        })?;
        notes.push(format!(
            "leftover rows in `seed:` tables ({left}), e.g. from a run that was killed: the DB is restored to pristine before \
             the first scenario (K-M6-13)"
        ));
        Ok(notes)
    }

    /// Waits until the oracle's RQ job queue and the Karat job queue are idle (two zero readings in a row for each)
    /// until `deadline`, concurrently (`tokio::join!`, W5); both must succeed. `deadline` only binds the Karat queue.
    /// The oracle queue may take up to [`Options::reset_jobs_settle`] (K-M6-27): how long it takes is not behaviour
    /// under test, and one RQ worker runs the jobs of both sides of a self-check in turn. Example: `delete_bulk` with
    /// 11 items + 11 `delete_dynamic_links` per side finished in 13.3 seconds in the fourth run of gate G1, and in 7
    /// seconds on a quiet machine. O3 memo: when the queues are already proven idle and there was no interaction with a
    /// server since then ([`Runner::touch`]), returns at once. The work after responses is waited for first, because it
    /// can write the DB and enqueue jobs; the time it takes does not reduce `deadline`.
    async fn wait_oracle_jobs(&mut self, deadline: Instant) -> Result<(), String> {
        if self.jobs_idle_valid {
            self.jobs_stats.memo_hits += 1;
            return Ok(());
        }
        let start = Instant::now();
        self.wait_after_response(start + self.opts.reset_jobs_settle)
            .await?;
        let deadline = deadline + start.elapsed();
        let karat = self.opts.karat_jobs.clone();
        let karat_wait = async move {
            let label = karat.label();
            oracle_jobs::wait_idle(|| karat.pending(), deadline)
                .await
                .map_err(|e| format!("{label}: {e}"))
        };
        let oracle_deadline = deadline.max(Instant::now() + self.opts.reset_jobs_settle);
        let (a, b) = tokio::join!(self.wait_oracle_queue(oracle_deadline), karat_wait);
        self.jobs_stats.waits += 1;
        self.jobs_stats.seconds += start.elapsed().as_secs_f64();
        a?;
        b?;
        self.jobs_idle_valid = true;
        self.jobs_left = false;
        Ok(())
    }

    /// Waits until the work after the responses of both sides is finished (K-M6-134). `Session.update` writes
    /// `tabUser.last_active` and `tabSessions` after the response is sent (`frappe/app.py: sync_database`), and the job
    /// queue does not contain it: on a busy machine the final dbdiff checksum of one side was read before its write.
    /// Oracle: no web connection that is still working ([`WebProbe`], until `deadline`). Karat: the O5 marker request
    /// ([`Runner::log_barrier`]) when it is active; without it nothing is waited for.
    async fn wait_after_response(&mut self, deadline: Instant) -> Result<(), String> {
        while let Some(ids) = self.busy_web().await? {
            if oracle_jobs::web_idle(ids.len(), deadline)? {
                break;
            }
            tokio::time::sleep(oracle_jobs::WEB_IDLE_GAP).await;
        }
        match self.opts.karat_log.as_ref().filter(|l| l.barrier) {
            Some(log) => {
                let mut tail = LogTail::at_end(&log.path);
                self.log_barrier(&mut tail, &mut Vec::new()).await
            }
            None => Ok(()),
        }
    }

    /// One reading of the ids of the oracle's DB connections that are still working ([`WebProbe`]); `None` = there is
    /// nothing to read (no oracle, or no DB connection to it).
    async fn busy_web(&mut self) -> Result<Option<Vec<u64>>, String> {
        match &self.opts.web {
            WebProbe::Off => Ok(None),
            WebProbe::Db if self.cfg.a_db.is_none() => Ok(None),
            WebProbe::Db => {
                let r = match self.conn(0).await {
                    Ok(conn) => db::busy_connections(conn, oracle_jobs::WEB_ABANDONED).await,
                    Err(e) => Err(e),
                };
                if r.is_err() {
                    self.conns[0] = None;
                }
                r.map(Some).map_err(|e| format!("oracle_web_idle: {e}"))
            }
            WebProbe::Fake(f) => f().map(Some),
        }
    }

    /// Before a step that can write: waits until the oracle has finished the work after its earlier responses
    /// (K-M6-139). A client that sends the next request at once can collide with it: `rename_doc` empties the site
    /// cache (`frappe/model/rename_doc.py`), so the next request writes `tabSessions` and `tabUser` after its response
    /// (`frappe/sessions.py: get_session_data`, `Session.update`), and a second rename that updates `tabUser` in that
    /// moment is answered with 500 `QueryDeadlockError` (1020). Which of the two happens depends only on the load of
    /// the machine.
    ///
    /// The connections of jobs look the same, and a scenario may send steps while a job runs. Frappe opens one
    /// connection per request before its response, so only connections that exist when this wait begins can belong to an
    /// earlier request; those that appear later, or that were left when the previous step was sent, belong to jobs
    /// (`job_conns`). A job that connected during the last request cannot be told apart: when the job queue is not
    /// empty, the wait ends after [`oracle_jobs::STEP_JOB_CAP`]. This wait never fails a step: a probe error or a
    /// timeout is reported by the waits before the DB is read ([`Runner::wait_after_response`]).
    ///
    /// A `ddl: true` scenario also waits until the job queue is empty, before and after the connections (K-M6-146). Its
    /// steps alter tables and metadata, and a job of an earlier step that is still running then fails or writes old
    /// metadata back to Redis (`frappe/utils/global_search.py: rebuild_for_doctype`,
    /// `frappe/core/doctype/user/user.py: create_contact`), depending only on the load of the machine.
    async fn settle_before_write(&mut self, sc: &Scenario, step: &Step) {
        if matches!(step.request.method.as_str(), "GET" | "HEAD" | "OPTIONS") {
            return;
        }
        let start = Instant::now();
        if sc.ddl {
            self.drain_oracle_queue(start).await;
        }
        let mut web: Option<Vec<u64>> = None;
        let mut next_queue_read = start + oracle_jobs::STEP_JOB_CAP;
        while let Ok(Some(ids)) = self.busy_web().await {
            let left = match web.take() {
                None => ids
                    .iter()
                    .copied()
                    .filter(|id| !self.job_conns.contains(id))
                    .collect(),
                Some(mut web) => {
                    web.retain(|id| ids.contains(id));
                    web
                }
            };
            let mut done = left.is_empty() || start.elapsed() >= self.opts.reset_jobs_settle;
            if !done && Instant::now() >= next_queue_read {
                done = !matches!(self.oracle_queue_len().await, Ok(0));
                next_queue_read = Instant::now() + oracle_jobs::STEP_JOB_CAP;
            }
            if done {
                self.job_conns = ids;
                break;
            }
            web = Some(left);
            tokio::time::sleep(oracle_jobs::STEP_WEB_GAP).await;
        }
        if sc.ddl {
            self.drain_oracle_queue(start).await;
        }
        self.harness_stats.step_settle_count += 1;
        self.harness_stats.step_settle_seconds += start.elapsed().as_secs_f64();
    }

    /// Waits until one reading of the oracle's job queue is zero, at most `reset_jobs_settle` after `start` (K-M6-146).
    /// One reading is enough: a job is in the queue, in `rq:wip:*`, or still marked `queued` until it has finished. A
    /// probe error ends the wait; it is reported by the waits before the DB is read.
    async fn drain_oracle_queue(&mut self, start: Instant) {
        while matches!(self.oracle_queue_len().await, Ok(n) if n > 0)
            && start.elapsed() < self.opts.reset_jobs_settle
        {
            tokio::time::sleep(oracle_jobs::STEP_JOB_GAP).await;
        }
    }

    /// One reading of the number of the oracle's jobs that are not finished (0 without a probe).
    async fn oracle_queue_len(&mut self) -> Result<u64, String> {
        match (&self.opts.jobs, &self.opts.oracle_compose) {
            (JobsProbe::Off, _) | (JobsProbe::Docker | JobsProbe::Persistent, None) => Ok(0),
            (JobsProbe::Fake(f), _) => f(),
            (JobsProbe::Redis(addr), _) => oracle_jobs::pending_jobs_tcp(addr).await,
            (JobsProbe::Docker, Some(project)) => oracle_jobs::pending_jobs(project).await,
            (JobsProbe::Persistent, Some(project)) => {
                let probe = self
                    .queue_probe
                    .get_or_insert_with(|| oracle_jobs::QueueProbe::docker(project));
                oracle_jobs::Pending::pending(probe).await
            }
        }
    }

    /// Waits for the oracle's RQ queue only (see [`Runner::wait_oracle_jobs`]).
    async fn wait_oracle_queue(&mut self, deadline: Instant) -> Result<(), String> {
        match &self.opts.jobs {
            JobsProbe::Off => Ok(()),
            JobsProbe::Fake(f) => {
                let f = f.clone();
                oracle_jobs::wait_idle(|| std::future::ready(f()), deadline).await
            }
            JobsProbe::Docker => {
                let Some(project) = self.opts.oracle_compose.clone() else {
                    return Ok(());
                };
                oracle_jobs::wait_idle(|| oracle_jobs::pending_jobs(&project), deadline).await
            }
            JobsProbe::Redis(addr) => {
                let addr = addr.clone();
                oracle_jobs::wait_idle(|| oracle_jobs::pending_jobs_tcp(&addr), deadline).await
            }
            JobsProbe::Persistent => {
                let Some(project) = self.opts.oracle_compose.clone() else {
                    return Ok(());
                };
                let probe = self
                    .queue_probe
                    .get_or_insert_with(|| oracle_jobs::QueueProbe::docker(&project));
                oracle_jobs::wait_idle_on(probe, deadline).await
            }
        }
    }

    /// `encryption_key` for `decrypt` (searched once per run): the option/`DIFFTEST_ENCRYPTION_KEY`, then the config of
    /// the Karat site (`DIFFTEST_KARAT_SITES`, default `var/sites-difftest`; host `DIFFTEST_KARAT_HOST`, default
    /// `karat.localhost`), then the oracle's `site_config.json` through `docker compose exec backend cat` (read-only).
    /// Both sides use the same key (`scripts/karat-env.sh` copies the oracle's key, M2-D19).
    async fn encryption_key(&mut self) -> Result<String, String> {
        if let Some(k) = &self.key {
            return k.clone();
        }
        let found = self.find_encryption_key().await;
        self.key = Some(found.clone());
        found
    }

    async fn find_encryption_key(&self) -> Result<String, String> {
        if let Some(k) = &self.opts.encryption_key {
            return Ok(k.clone());
        }
        let env = |k: &str, d: &str| {
            std::env::var(k)
                .ok()
                .filter(|v| !v.is_empty())
                .unwrap_or_else(|| d.to_owned())
        };
        let sites = PathBuf::from(env("DIFFTEST_KARAT_SITES", "var/sites-difftest"));
        let host = env("DIFFTEST_KARAT_HOST", "karat.localhost");
        if let Ok(Some(k)) = db::encryption_key_from_site(&sites, &host) {
            return Ok(k);
        }
        let Some(project) = &self.opts.oracle_compose else {
            return Err(format!(
                "encryption_key is missing (DIFFTEST_ENCRYPTION_KEY, {}/{host}/site_config.json)",
                sites.display()
            ));
        };
        let path = format!(
            "/home/frappe/frappe-bench/sites/{}/site_config.json",
            self.cfg.a.host
        );
        let out = oracle_jobs::read_backend_file(project, &path).await?;
        serde_json::from_str::<Value>(&out)
            .ok()
            .and_then(|v| {
                v.get("encryption_key")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
            })
            .filter(|k| !k.is_empty())
            .ok_or_else(|| format!("encryption_key is missing from the oracle {path}"))
    }
}

/// Result of one attempt at a `db_check` dump.
struct DbAttempt {
    /// Masked dump per side before tokens (for the timestamp drift check).
    raw: [Value; 2],
    /// Normalized dump.
    norm: [Value; 2],
    /// Normalization state of the side after this attempt.
    side_norm: [SideNorm; 2],
    /// Problems that fail the step even when the content is equal (failed decryption).
    notes: Vec<String>,
}

/// H7: replaces the Fernet tokens in the columns `cols` with their plaintext (`utils/password.py: decrypt`). A
/// token that cannot be decrypted is left as it is and reported through `note` (the step fails, no panic); `NULL`
/// is skipped.
fn decrypt_rows(rows: &mut [DumpRow], cols: &[String], key: &str, mut note: impl FnMut(String)) {
    for (i, r) in rows.iter_mut().enumerate() {
        for col in cols {
            match r.values.get_mut(col) {
                None => note(format!("decrypt `{col}`: column is not in the dump")),
                Some(Value::String(s)) => match karat_auth::crypto::fernet_decrypt(s, key) {
                    Ok(plain) => *s = plain,
                    Err(e) => note(format!("decrypt `{col}` row {i}: {e}")),
                },
                Some(_) => {}
            }
        }
    }
}

/// Autocommit connection in `slot` to the DB `opts` (opened once, reopened after an error; [`Runner::conn`]).
async fn open_conn<'c>(
    slot: &'c mut Option<MySqlConnection>,
    opts: Option<&MySqlConnectOptions>,
) -> Result<&'c mut MySqlConnection, DbError> {
    let Some(opts) = opts else {
        return Err(DbError::SiteConfig {
            path: "-".into(),
            msg: "the database of this side is not configured (--oracle-db / --karat-db / --karat-sites)"
                .into(),
        });
    };
    if slot.is_none() {
        *slot = Some(db::connect(opts).await?);
    }
    slot.as_mut()
        .ok_or_else(|| DbError::NoTable("(connection)".to_owned()))
}

/// Admin reset connection in `slot` (opened once; dropped by [`reset_exec`] when the DB reset fails).
async fn open_admin<'c>(
    slot: &'c mut Option<MySqlConnection>,
    opts: &MySqlConnectOptions,
) -> Result<&'c mut MySqlConnection, String> {
    if slot.is_none() {
        *slot = Some(db::connect(opts).await.map_err(|e| e.to_string())?);
    }
    slot.as_mut()
        .ok_or_else(|| "no admin connection".to_owned())
}

/// Restore of one side (H8) after the job queue is idle: tables from the pristine DB through the admin connection
/// `slot` (`dbdiff::reset_db`, the connection is dropped on failure), the scenario's `seed:` rows
/// (`dbdiff::insert_seed`, K-M6-13; before the cache, so that the first request reads the planted rows), the side's
/// cache, then the site files (H3, `fsrestore::reset_files`). Used by the in-order path
/// ([`Runner::reset_side_inner`]) and by O4 ([`Runner::reset_pair_concurrent`]).
async fn reset_exec(
    admin: &ResetDb,
    slot: &mut Option<MySqlConnection>,
    pristine: Option<&dbdiff::Pristine>,
    side: &ResetSide,
    i: usize,
    seed: &[SeedRow],
) -> Result<String, String> {
    if !seed.is_empty() {
        seed_fence(side)?;
    }
    let summary = match admin {
        ResetDb::Fake(f, plant) => {
            f(i)?;
            if !seed.is_empty() {
                plant(i, seed)?;
            }
            format!("{}: fake", side.db)
        }
        ResetDb::Mysql(opts) => {
            let Some(p) = pristine else {
                return Err("pristine DB is not readable".to_owned());
            };
            let conn = open_admin(slot, opts).await?;
            let done = async {
                let st = dbdiff::reset_db(conn, &side.db, p).await?;
                if !seed.is_empty() {
                    dbdiff::insert_seed(conn, &side.db, p, seed).await?;
                }
                Ok::<_, dbdiff::ResetError>(st)
            };
            match done.await {
                Ok(st) => format!(
                    "{}: {} tables, {} sequences, {} seed rows",
                    side.db,
                    st.tables.len(),
                    st.sequences.len(),
                    seed.len()
                ),
                Err(e) => {
                    *slot = None;
                    return Err(e.to_string());
                }
            }
        }
    };
    match &side.flush {
        CacheFlush::OracleCompose(project) => oracle_jobs::flush_oracle_cache(project).await?,
        CacheFlush::OeRedis(addr) => {
            oracle_jobs::flush_oe_cache(addr).await?;
        }
        CacheFlush::KaratRedis { addr, db } => {
            dbdiff::flush_karat_redis(addr, db).await?;
        }
        CacheFlush::Fake(f) => f(i)?,
    }
    // H3: the site files also go back to the content of the snapshot (M4-D1, `fsrestore::reset_files`, which belongs
    // to S2).
    Ok(match &side.files {
        Some(files) => format!("{summary}; {}", reset_files(files).await?),
        None => summary,
    })
}

/// O4: `Snapshot::finish` of one side through the connection `slot` (dropped on failure), or the snapshot/wait
/// error of that side.
async fn finish_plain(
    slot: &mut Option<MySqlConnection>,
    opts: Option<&MySqlConnectOptions>,
    snap: Result<Snapshot, String>,
) -> Result<Delta, String> {
    let snap = snap?;
    let conn = open_conn(slot, opts).await.map_err(|e| e.to_string())?;
    let r = snap.finish(conn).await.map_err(|e| e.to_string());
    if r.is_err() {
        *slot = None;
    }
    r
}

/// User of the `<CLIENT_IP>` probe ([`Runner::probe_client_ips`]): its login writes `tabUser.last_ip` on both
/// sides.
const IP_PROBE_USER: &str = "Administrator";

/// Is the `<CLIENT_IP>` probe needed? Only for a Guest scenario (without a setup login that teaches the IP) that
/// compares DB content (dbdiff or `db_check`), has `isolation: reset` (the reset before the first step restores the
/// residue of the probe's login), and when the IP of either side was not learned by an earlier scenario (K-M5-66
/// item 5).
fn ip_probe_needed(
    guest: bool,
    reset: bool,
    db_compare: bool,
    known: &[Option<String>; 2],
) -> bool {
    guest && reset && db_compare && known.iter().any(Option::is_none)
}

/// Setup login on both sides (O4: concurrent; in order when `concurrent` is false). The errors per side are ordered
/// A and then B, in the format `login <user> in <label>: <message>`; both sides are always tried.
async fn login_sides(
    sides: &mut [Side; 2],
    user: &str,
    timeout: Duration,
    concurrent: bool,
) -> Vec<String> {
    let results = if concurrent {
        let [a, b] = sides_mut(sides);
        let (ra, rb) = tokio::join!(login(a, user, timeout), login(b, user, timeout));
        [ra, rb]
    } else {
        let [a, b] = sides_mut(sides);
        let ra = login(a, user, timeout).await;
        let rb = login(b, user, timeout).await;
        [ra, rb]
    };
    results
        .into_iter()
        .zip(sides.iter())
        .filter_map(|(r, side)| {
            r.err()
                .map(|e| format!("login {user} in {}: {e}", side.target.label))
        })
        .collect()
}

/// Teardown logout on both sides ([`teardown_logout`]; O4: concurrent).
async fn teardown_sides(sides: &mut [Side; 2], timeout: Duration, concurrent: bool) {
    let [a, b] = sides_mut(sides);
    if concurrent {
        tokio::join!(teardown_logout(a, timeout), teardown_logout(b, timeout));
    } else {
        teardown_logout(a, timeout).await;
        teardown_logout(b, timeout).await;
    }
}

fn sides_mut(sides: &mut [Side; 2]) -> [&mut Side; 2] {
    let [a, b] = sides;
    [a, b]
}

/// `Step::tolerance` (M5-D18 h): a number leaf at `path` in the document of side B that has the same kind as on
/// side A (both JSON numbers, or both strings with an ordinary decimal number) and a difference `<= tol` is set to
/// the value of side A, so the `expect_same` comparison after it passes; a difference above the tolerance, a
/// different kind, a different shape (array length, object), or something that is not a number is left as it is and
/// reported by the normal diff. Example: `headers.retry-after` `["3600"]` vs `["3599"]` with tolerance 5 is equal,
/// `["3600"]` vs `["60"]` is different (`frappe/rate_limiter.py: rate_limit`: `Retry-After` = `max(ttl, 1)` of the
/// key `rl:*`, one second less every second).
fn align_within_tolerance(a: &Value, b: &mut Value, path: &ExpectPath, tol: u64) {
    let Some(va) = path.extract(a) else {
        return;
    };
    if let Some(vb) = path.get_all_mut(b).into_iter().next() {
        align_leaf(&va, vb, tol as f64);
    }
}

fn align_leaf(a: &Value, b: &mut Value, tol: f64) {
    match (a, &mut *b) {
        (Value::Array(xs), Value::Array(ys)) if xs.len() == ys.len() => {
            for (x, y) in xs.iter().zip(ys.iter_mut()) {
                align_leaf(x, y, tol);
            }
        }
        (Value::Number(x), Value::Number(y)) => {
            if let (Some(x), Some(y)) = (x.as_f64(), y.as_f64())
                && (x - y).abs() <= tol
            {
                *b = a.clone();
            }
        }
        (Value::String(x), Value::String(y)) => {
            if let (Some(x), Some(y)) = (plain_decimal(x), plain_decimal(y))
                && (x - y).abs() <= tol
            {
                *b = a.clone();
            }
        }
        _ => {}
    }
}

/// Ordinary decimal number (`-?\d+(\.\d+)?`, without spaces, an exponent, `inf`, or `NaN`), e.g. the value of the
/// header `Retry-After`.
fn plain_decimal(s: &str) -> Option<f64> {
    let digits = s.strip_prefix('-').unwrap_or(s);
    let (int, frac) = match digits.split_once('.') {
        Some((i, f)) => (i, Some(f)),
        None => (digits, None),
    };
    let all_digits = |t: &str| !t.is_empty() && t.bytes().all(|c| c.is_ascii_digit());
    if !all_digits(int) || frac.is_some_and(|f| !all_digits(f)) {
        return None;
    }
    s.parse().ok()
}

/// Headers of the step (scenario and then step; names are case-insensitive).
fn merged_headers(
    sc: &Scenario,
    step: &Step,
    vars: &Vars,
) -> Result<IndexMap<String, (String, String)>, String> {
    let mut out: IndexMap<String, (String, String)> = IndexMap::new();
    for (k, v) in sc.headers.iter().chain(&step.request.headers) {
        let v = render_str(v, vars).map_err(|e| e.to_string())?;
        out.insert(k.to_ascii_lowercase(), (k.clone(), v));
    }
    Ok(out)
}

fn build_request(sc: &Scenario, step: &Step, side: &Side) -> Result<HttpRequest, String> {
    let r = &step.request;
    let vars = &side.vars;
    let mut target = render_str(&r.path, vars).map_err(|e| e.to_string())?;
    if let Some(q) = &r.query {
        let q = render_value(q, vars).map_err(|e| e.to_string())?;
        if let Value::Object(m) = q {
            let qs = query_string(&m);
            if !qs.is_empty() {
                target.push(if target.contains('?') { '&' } else { '?' });
                target.push_str(&qs);
            }
        }
    }
    let mut headers = merged_headers(sc, step, vars)?;
    let (body, default_ct) = if let Some(j) = &r.json {
        let v = render_value(j, vars).map_err(|e| e.to_string())?;
        (v.to_string().into_bytes(), Some("application/json"))
    } else if let Some(f) = &r.form {
        let v = render_value(f, vars).map_err(|e| e.to_string())?;
        let body = v.as_object().map(form_body).unwrap_or_default();
        (
            body.into_bytes(),
            Some("application/x-www-form-urlencoded; charset=UTF-8"),
        )
    } else if let Some(b) = &r.body {
        (
            render_str(b, vars).map_err(|e| e.to_string())?.into_bytes(),
            None,
        )
    } else if let Some(m) = &r.multipart {
        // H1: the boundary is deterministic, so the body also determines `Content-Type`.
        let enc = crate::multipart::build(m, vars).map_err(|e| e.to_string())?;
        if !headers.contains_key("content-type") {
            headers.insert(
                "content-type".into(),
                ("Content-Type".into(), enc.content_type),
            );
        }
        (enc.body, None)
    } else {
        (Vec::new(), None)
    };
    if let Some(ct) = default_ct
        && !headers.contains_key("content-type")
    {
        headers.insert(
            "content-type".into(),
            ("Content-Type".into(), ct.to_owned()),
        );
    }
    if !headers.contains_key("cookie")
        && let Some(c) = side.jar.header()
    {
        headers.insert("cookie".into(), ("Cookie".into(), c));
    }
    Ok(HttpRequest {
        method: r.method.clone(),
        target: request_target(&target),
        headers: headers.into_values().collect(),
        body,
    })
}

/// Fails the last step (also one with `deviation`) for a reason that only becomes known at the end of the scenario.
fn fail_last(report: &mut ScenarioReport, line: String) {
    if let Some(last) = report.steps.last_mut() {
        last.status = StepStatus::Fail;
        last.lines.push(line);
    }
}

/// Result of one step on one side: the HTTP response and, for a `realtime` step, the socket events.
#[derive(Debug, Clone)]
struct Exchange {
    resp: HttpResponse,
    events: Option<Vec<Value>>,
}

/// Sends the request of a step. A step with `realtime` (H4) goes through [`run_realtime`]: the socket of this side
/// is opened as `realtime.as` (without `as` or the same as the scenario user: the scenario's session; `Guest`:
/// without cookies; another user: login with a separate jar and then logout), and `req` becomes its trigger.
async fn exchange(
    sc: &Scenario,
    step: &Step,
    side: &Side,
    req: HttpRequest,
    timeout: Duration,
) -> Result<Exchange, String> {
    let Some(rt) = &step.realtime else {
        let resp = send(&side.target, &req, timeout)
            .await
            .map_err(|e| e.to_string())?;
        return Ok(Exchange { resp, events: None });
    };
    let rt = render_realtime(rt, &side.vars)?;
    let mut socket_side = None;
    let socket_cookie = match rt.as_user.as_deref().filter(|u| !u.is_empty()) {
        None => side.jar.header(),
        Some(u) if u == sc.user() => side.jar.header(),
        Some("Guest") => None,
        Some(u) => {
            let mut s = side.fresh_session();
            login(&mut s, u, timeout)
                .await
                .map_err(|e| format!("login socket {u}: {e}"))?;
            let c = s.jar.header();
            socket_side = Some(s);
            c
        }
    };
    let ctx = SideCtx {
        target: side.target.clone(),
        socket_cookie,
        trigger: req,
        timeout,
    };
    let out = run_realtime(&rt, &ctx).await;
    if let Some(mut s) = socket_side {
        teardown_logout(&mut s, timeout).await;
    }
    let out = out?;
    Ok(Exchange {
        resp: out.response,
        events: Some(out.events),
    })
}

/// `RealtimeStep` with `${...}` rendered with the variables of the side.
fn render_realtime(rt: &RealtimeStep, vars: &Vars) -> Result<RealtimeStep, String> {
    let str_ = |s: &str| render_str(s, vars).map_err(|e| format!("realtime: {e}"));
    let mut subscribe = Vec::with_capacity(rt.subscribe.len());
    for emit in &rt.subscribe {
        let mut args = Vec::with_capacity(emit.len());
        for a in emit {
            args.push(render_value(a, vars).map_err(|e| format!("realtime.subscribe: {e}"))?);
        }
        subscribe.push(args);
    }
    Ok(RealtimeStep {
        as_user: rt.as_user.as_deref().map(str_).transpose()?,
        subscribe,
        expect_events: rt.expect_events.clone(),
        matches: rt
            .matches
            .iter()
            .map(|m| str_(m))
            .collect::<Result<_, _>>()?,
        within_ms: rt.within_ms,
        require: rt.require.clone(),
        expect_none: rt.expect_none,
        forbid: rt.forbid.clone(),
        count: rt.count.clone(),
    })
}

#[derive(Debug, thiserror::Error)]
enum CaptureError {
    #[error("{0}")]
    Path(#[from] crate::path::PathError),
    #[error("path `{0}` does not exist")]
    Missing(String),
    #[error("regex: {0}")]
    Regex(#[from] regex::Error),
    #[error("regex `{0}` does not match")]
    NoMatch(String),
}

fn capture(doc: &Value, cap: &Capture) -> Result<Value, CaptureError> {
    let path = ExpectPath::parse(cap.path())?;
    let v = path
        .extract(doc)
        .ok_or_else(|| CaptureError::Missing(cap.path().to_owned()))?;
    let Some(re) = cap.regex() else {
        return Ok(v);
    };
    let text = match &v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    };
    let re = regex::Regex::new(re)?;
    let c = re
        .captures(&text)
        .ok_or_else(|| CaptureError::NoMatch(re.as_str().to_owned()))?;
    let m = c.get(1).or_else(|| c.get(0));
    Ok(Value::String(
        m.map(|m| m.as_str().to_owned()).unwrap_or_default(),
    ))
}

/// Setup login (not compared). Tried again on a 5xx or a failed connection (gaps J1). A successful response is
/// returned (an in-order self-check records it).
async fn login(side: &mut Side, user: &str, timeout: Duration) -> Result<HttpResponse, String> {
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
    let mut last = String::new();
    for attempt in 0..3 {
        if attempt > 0 {
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
        match send(&side.target, &req, timeout).await {
            Ok(resp) if resp.status == 200 => {
                side.absorb_cookies(&resp);
                return Ok(resp);
            }
            // A 501 (D-4, not supported yet) does not change on a retry.
            Ok(resp) if matches!(resp.status, 500 | 502..=504) => {
                last = format!("status {}", resp.status);
            }
            Ok(resp) => {
                let body: String = String::from_utf8_lossy(&resp.body)
                    .chars()
                    .take(200)
                    .collect();
                return Err(format!("status {}: {body}", resp.status));
            }
            Err(e) => last = e.to_string(),
        }
    }
    Err(last)
}

/// CSRF token on a Desk page (`frappe/www/desk.html`: `frappe.csrf_token = "{{ csrf_token }}";`), or None.
fn csrf_in_body(body: &[u8]) -> Option<String> {
    const MARK: &[u8] = b"csrf_token = \"";
    let start = body.windows(MARK.len()).position(|w| w == MARK)? + MARK.len();
    let len = body[start..].iter().position(|b| *b == b'"')?;
    let token = std::str::from_utf8(&body[start..start + len]).ok()?;
    (!token.is_empty() && token.bytes().all(|b| b.is_ascii_alphanumeric()))
        .then(|| token.to_owned())
}

/// Logout at the end of a scenario so that sessions do not pile up. Its result is ignored.
///
/// All sessions that this side ever received ([`Side::sessions`]) are logged out one by one, including sessions
/// from the login steps of Guest scenarios and old sessions whose `sid` was replaced by a later login (review G3
/// E-1: `frappe/auth.py: LoginManager.post_login` -> `frappe/sessions.py:Session.start`/`insert_session_record`
/// creates a new `tabSessions` row on every login, and the old row stays until `frappe/handler.py:logout` or until
/// it expires). The current session of the jar is sent with the whole jar and the jar's CSRF token; other sessions
/// only with `sid=<sid>`. A session that is already dead (logged out by a scenario step) is answered as Guest
/// without writing anything. A side without sessions sends no request.
///
/// `frappe/handler.py:logout` is POST only, and `frappe/auth.py:HTTPRequest.validate_csrf_token` rejects it
/// (`CSRFTokenError`) when the session already has a `csrf_token` (`frappe/sessions.py:get_csrf_token`, created
/// when `/desk` is opened) but the header `X-Frappe-CSRF-Token` does not match. A teardown without a token used to
/// leave a session in the live oracle's `tabSessions` for every scenario that opens `/desk` (G2-fix). A token seen
/// in the scenario's responses is sent; when the logout is still rejected with `CSRFTokenError` (400), the token is
/// taken from `/desk` and the logout is tried once more.
async fn teardown_logout(side: &mut Side, timeout: Duration) {
    let mut sessions = std::mem::take(&mut side.sessions);
    let current = side
        .jar
        .get("sid")
        .filter(|s| *s != "Guest")
        .map(str::to_owned);
    if let Some(sid) = &current
        && !sessions.iter().any(|s| &s.sid == sid)
    {
        sessions.push(SeenSession {
            sid: sid.clone(),
            csrf: None,
        });
    }
    for seen in sessions {
        let (cookie, csrf) = if current.as_deref() == Some(seen.sid.as_str()) {
            (
                side.jar
                    .header()
                    .unwrap_or_else(|| format!("sid={}", seen.sid)),
                side.csrf.clone().or(seen.csrf),
            )
        } else {
            (format!("sid={}", seen.sid), seen.csrf)
        };
        logout_session(&side.target, &cookie, csrf.as_deref(), timeout).await;
    }
}

/// One logout of [`teardown_logout`]: POST `logout` with `cookie` and the token `csrf`; on a 400
/// (`CSRFTokenError`), the token is taken from that session's `/desk` and the logout is tried once more.
async fn logout_session(target: &Target, cookie: &str, csrf: Option<&str>, timeout: Duration) {
    let logout = |csrf: Option<&str>| {
        let mut headers = vec![
            ("Accept".to_owned(), "application/json".to_owned()),
            ("Cookie".to_owned(), cookie.to_owned()),
        ];
        if let Some(t) = csrf {
            headers.push(("X-Frappe-CSRF-Token".to_owned(), t.to_owned()));
        }
        HttpRequest {
            method: "POST".into(),
            target: "/api/method/logout".into(),
            headers,
            body: Vec::new(),
        }
    };
    let first = send(target, &logout(csrf), timeout).await;
    // Only `CSRFTokenError` (400) is retried: `/desk` creates a session token when there is none yet (and writes
    // Notification Settings for `user_nosettings`), so it is not opened for other failures.
    if !first.as_ref().is_ok_and(|r| r.status == 400) {
        return;
    }
    let desk = HttpRequest {
        method: "GET".into(),
        target: "/desk".into(),
        headers: vec![
            ("Accept".into(), "text/html".into()),
            ("Cookie".into(), cookie.to_owned()),
        ],
        body: Vec::new(),
    };
    let token = match send(target, &desk, timeout).await {
        Ok(r) => csrf_in_body(&r.body),
        Err(_) => None,
    };
    if let Some(t) = token.filter(|t| csrf != Some(t.as_str())) {
        let _ = send(target, &logout(Some(&t)), timeout).await;
    }
}

fn dump_step(
    dir: &std::path::Path,
    l: &Loaded,
    index: usize,
    labels: &[String; 2],
    a: &Value,
    b: &Value,
) {
    let sdir = dir.join(l.scenario.name.replace('/', "__"));
    if let Err(e) = std::fs::create_dir_all(&sdir) {
        eprintln!("warning: cannot create {}: {e}", sdir.display());
        return;
    }
    for (label, v) in labels.iter().zip([a, b]) {
        let label = label.replace(['/', '#'], "_");
        let file = sdir.join(format!("{:02}-{label}.json", index + 1));
        let text = serde_json::to_string_pretty(v).unwrap_or_default();
        if let Err(e) = std::fs::write(&file, text) {
            eprintln!("warning: cannot write {}: {e}", file.display());
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicU64, Ordering::SeqCst};

    fn scenario(yaml: &str) -> Scenario {
        serde_yaml_ng::from_str(yaml).unwrap()
    }

    /// K-M5-66 item 5: the `<CLIENT_IP>` probe only runs for a Guest scenario with a reset that compares DB content,
    /// and when the IP of either side is not learned yet (before: no probe, so the W8 subset `write/auth/login_lockout`
    /// failed on `tabActivity Log.ip_address` 10.0.2.1 vs 127.0.0.1 when no earlier scenario had a user).
    #[test]
    fn probe_client_ip_only_guest_reset_without_ip() {
        let none: [Option<String>; 2] = [None, None];
        let half = [Some("10.0.2.1".to_owned()), None];
        let both = [Some("10.0.2.1".to_owned()), Some("127.0.0.1".to_owned())];
        assert!(ip_probe_needed(true, true, true, &none));
        assert!(ip_probe_needed(true, true, true, &half));
        assert!(
            !ip_probe_needed(true, true, true, &both),
            "IP is already learned"
        );
        assert!(
            !ip_probe_needed(false, true, true, &none),
            "the setup login learns a non-Guest user"
        );
        assert!(
            !ip_probe_needed(true, false, true, &none),
            "without a reset the probe login leaves residue"
        );
        assert!(
            !ip_probe_needed(true, true, false, &none),
            "without dbdiff/db_check the IP is not compared"
        );
    }

    #[test]
    fn request_is_built_like_desk() {
        let sc = scenario(
            r#"
name: desk/x
as: Administrator
headers: { Accept: application/json, X-Requested-With: XMLHttpRequest }
steps:
  - name: a
    request:
      method: QUERY
      path: /api/method/frappe.desk.reportview.get
      headers: { Origin: "${origin}", accept: "application/json, text/javascript" }
      form: { doctype: KT Simple, fields: ["`tabKT Simple`.`name`"], start: 0 }
    expect_same: [status]
  - name: b
    request:
      method: GET
      path: /api/method/frappe.desk.form.load.getdoc
      query: { doctype: KT Simple, name: "${docname}", _: "1" }
    expect_same: [status]
"#,
        );
        let t = Target::new("oracle", "http://127.0.0.1:8020", "oracle.localhost").unwrap();
        let setup = SideSetup {
            run_id: "r1",
            uniq: "r1001",
            uniq_masks: &[],
            db_name: None,
            volatile: None,
            smtp: None,
        };
        let mut side = Side::new(&t, &sc, &setup).unwrap();
        side.jar.apply("sid=abc; Path=/");
        let req = build_request(&sc, &sc.steps[0], &side).unwrap();
        assert_eq!(req.method, "QUERY");
        assert_eq!(
            String::from_utf8(req.body).unwrap(),
            "doctype=KT+Simple&fields=%5B%22%60tabKT+Simple%60.%60name%60%22%5D&start=0"
        );
        let h: Vec<(String, String)> = req.headers;
        assert_eq!(
            h[0],
            ("accept".into(), "application/json, text/javascript".into())
        );
        assert!(h.contains(&("Origin".into(), "http://oracle.localhost:8020".into())));
        assert!(h.contains(&(
            "Content-Type".into(),
            "application/x-www-form-urlencoded; charset=UTF-8".into()
        )));
        assert!(h.contains(&("Cookie".into(), "sid=abc".into())));

        assert!(build_request(&sc, &sc.steps[1], &side).is_err());
        side.vars.insert("docname".into(), json!("d6135g609s"));
        let req = build_request(&sc, &sc.steps[1], &side).unwrap();
        assert_eq!(
            req.target,
            "/api/method/frappe.desk.form.load.getdoc?doctype=KT%20Simple&name=d6135g609s&_=1"
        );
    }

    #[test]
    fn capture_with_regex_and_missing_path() {
        let doc = json!({"raw": "<script>frappe.csrf_token = \"abc123\";</script>", "body": {"docs": [{"name": "x"}]}});
        let cap: Capture = serde_yaml_ng::from_str(
            r#"{ path: raw, regex: 'csrf_token = "([^"]+)"', secret: CSRF }"#,
        )
        .unwrap();
        assert_eq!(capture(&doc, &cap).unwrap(), json!("abc123"));
        let cap = Capture::Path("body.docs[0].name".into());
        assert_eq!(capture(&doc, &cap).unwrap(), json!("x"));
        let cap = Capture::Path("body.docs[1].name".into());
        assert!(matches!(capture(&doc, &cap), Err(CaptureError::Missing(_))));
    }

    /// Fake response: `(status, header, body)` per `(method, target)`.
    type Respond =
        std::sync::Arc<dyn Fn(&str, &str) -> (u16, Vec<(String, String)>, String) + Send + Sync>;

    fn request_complete(buf: &[u8]) -> bool {
        let Some(end) = buf.windows(4).position(|w| w == b"\r\n\r\n") else {
            return false;
        };
        let head = String::from_utf8_lossy(&buf[..end]).to_ascii_lowercase();
        let len = head
            .lines()
            .find_map(|l| l.strip_prefix("content-length:"))
            .and_then(|v| v.trim().parse::<usize>().ok())
            .unwrap_or(0);
        buf.len() >= end + 4 + len
    }

    /// Fake HTTP/1.1 server on a random port (only the tokio feature `net`). Returns its URL.
    async fn fake_server(respond: Respond) -> String {
        fake_server_head(Arc::new(move |m: &str, t: &str, _: &str| respond(m, t))).await
    }

    /// A fake response that also sees the raw request head (request line and headers).
    type RespondHead = std::sync::Arc<
        dyn Fn(&str, &str, &str) -> (u16, Vec<(String, String)>, String) + Send + Sync,
    >;

    /// Like [`fake_server`], with the request head passed to `respond`.
    async fn fake_server_head(respond: RespondHead) -> String {
        use std::io::ErrorKind::WouldBlock;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            while let Ok((sock, _)) = listener.accept().await {
                let respond = respond.clone();
                tokio::spawn(async move {
                    let mut buf = Vec::new();
                    let mut tmp = [0u8; 4096];
                    while !request_complete(&buf) && sock.readable().await.is_ok() {
                        match sock.try_read(&mut tmp) {
                            Ok(0) => break,
                            Ok(n) => buf.extend_from_slice(&tmp[..n]),
                            Err(e) if e.kind() == WouldBlock => {}
                            Err(_) => break,
                        }
                    }
                    let head = String::from_utf8_lossy(&buf).into_owned();
                    let mut parts = head.split(' ');
                    let method = parts.next().unwrap_or_default().to_owned();
                    let target = parts.next().unwrap_or_default().to_owned();
                    let (status, headers, body) = respond(&method, &target, &head);
                    let mut out = format!("HTTP/1.1 {status} X\r\n");
                    for (k, v) in headers {
                        out.push_str(&format!("{k}: {v}\r\n"));
                    }
                    out.push_str(&format!(
                        "Content-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    ));
                    if method != "HEAD" {
                        out.push_str(&body);
                    }
                    let mut data = out.as_bytes();
                    while !data.is_empty() && sock.writable().await.is_ok() {
                        match sock.try_write(data) {
                            Ok(n) => data = &data[n..],
                            Err(e) if e.kind() == WouldBlock => {}
                            Err(_) => break,
                        }
                    }
                });
            }
        });
        format!("http://{addr}")
    }

    fn json_resp(
        status: u16,
        body: &str,
        extra: &[(&str, &str)],
    ) -> (u16, Vec<(String, String)>, String) {
        let mut h = vec![("Content-Type".to_owned(), "application/json".to_owned())];
        h.extend(
            extra
                .iter()
                .map(|(a, b)| ((*a).to_owned(), (*b).to_owned())),
        );
        (status, h, body.to_owned())
    }

    async fn run_pair(a: Respond, b: Respond, yaml: &str, self_check: bool) -> ScenarioReport {
        let (ua, ub) = (fake_server(a).await, fake_server(b).await);
        let cfg = Config {
            a: Target::new("oracle", &ua, "oracle.localhost").unwrap(),
            b: Target::new("karat", &ub, "karat.localhost").unwrap(),
            a_db: None,
            b_db: None,
            dump_dir: None,
            run_id: "1".into(),
            timeout: Duration::from_secs(10),
            self_check,
        };
        let l = Loaded {
            path: PathBuf::from("scenarios/read/x.yaml"),
            rel: "read/x".into(),
            scenario: serde_yaml_ng::from_str(yaml).unwrap(),
            generated: false,
        };
        Runner::new(cfg).run(&l).await
    }

    /// Test Fernet key of `karat-auth` (`crypto.rs`) and two different tokens for the same plaintext
    /// (`cryptography` 50.0.2 in the oracle container: `Fernet._encrypt_from_parts(b"research-secret", t, iv)`).
    const FKEY: &str = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8=";
    const TOKEN_A: &str = "gAAAAABlU_EAAAAAAAAAAAAAAAAAAAAAAE-VLv1LmmtoHIRfNyl-r0pd4BTUDge3N2cswX8ewqgIY9b0Ah0KnXkZwNY3R7WskQ==";
    const TOKEN_B: &str = "gAAAAABpNoJgEBESExQVFhcYGRobHB0eHyQ28qAnDAXixikeBKfuHuR3YgjUFN_NL5rnzO7caG2k9gLsRrlpquSJvm_8LEJhRA==";

    fn test_opts(db: Option<FakeDb>, jobs: Option<FakeJobs>) -> Options {
        Options {
            uniq_base: uniq_base("1765180000", 42),
            db: db.map_or(DbSource::Mysql, DbSource::Fake),
            jobs: jobs.map_or(JobsProbe::Off, JobsProbe::Fake),
            web: WebProbe::Off,
            oracle_compose: None,
            encryption_key: Some(FKEY.into()),
            volatile_always: false,
            settle_poll: Duration::from_millis(20),
            // Old tests without MariaDB; dbdiff tests use `fake_delta`.
            db_diff: DbDiffPolicy::Off,
            dbdiff_cfg: Arc::new(dbdiff::Config::default()),
            fake_delta: None,
            reset: None,
            jobs_settle: Duration::from_millis(200),
            reset_jobs_settle: Duration::from_millis(200),
            fs: [None, None],
            karat_log: None,
            counter_refuse: Default::default(),
            schema: Arc::new(NoSchemaDiff),
            // Without a window token: the live oracle guard M5-D18 h is active in all tests.
            inside_window: || false,
            karat_jobs: Arc::new(crate::jobs_karat::NoKaratJobs),
            // O4 default (oracle vs Karat concurrently); tests of the in-order path set `true`.
            serial_sides: false,
            redis: [None, None],
            smtp: None,
            smtp_log: None,
        }
    }

    /// One fake dump row (H1 key from `creation`/`idx` when present).
    fn drow(pairs: &[(&str, Option<&str>)]) -> DumpRow {
        let mut values = serde_json::Map::new();
        let mut key = db::OrderKey::default();
        for (k, v) in pairs {
            values.insert((*k).to_owned(), v.map_or(Value::Null, |s| json!(s)));
            match *k {
                "creation" => key.creation = v.map(str::to_owned),
                "idx" => key.idx = v.and_then(|s| s.parse().ok()),
                _ => {}
            }
        }
        DumpRow { key, values }
    }

    /// Like [`run_pair`], with runner options, named DBs (`<DB>` mask), and the scenario path `rel`.
    async fn run_with(
        a: Respond,
        b: Respond,
        rel: &str,
        yaml: &str,
        self_check: bool,
        opts: Options,
    ) -> (Runner, ScenarioReport) {
        let (ua, ub) = (fake_server(a).await, fake_server(b).await);
        let cfg = Config {
            a: Target::new("oracle", &ua, "oracle.localhost").unwrap(),
            b: Target::new("karat", &ub, "karat.localhost").unwrap(),
            a_db: Some(MySqlConnectOptions::new().database("_3e181f3821d6dfc2")),
            b_db: Some(MySqlConnectOptions::new().database(if self_check {
                "_3e181f3821d6dfc2"
            } else {
                "karat_m3s03"
            })),
            dump_dir: None,
            run_id: "1765180000".into(),
            timeout: Duration::from_secs(10),
            self_check,
        };
        let l = Loaded {
            path: PathBuf::from(format!("scenarios/{rel}.yaml")),
            rel: rel.into(),
            scenario: serde_yaml_ng::from_str(yaml).unwrap(),
            generated: false,
        };
        let mut r = Runner::with_options(cfg, opts);
        let rep = r.run(&l).await;
        (r, rep)
    }

    fn statuses(r: &ScenarioReport) -> Vec<StepStatus> {
        r.steps.iter().map(|s| s.status).collect()
    }

    const ONE_CHECK: &str = r#"
name: write/harness/x
milestone: M3
steps:
  - name: delete
    request: { method: DELETE, path: /api/resource/KT Simple/x }
    expect_same: [status]
    db_check:
      - { table: tabVersion, where: "docname = 'x'", settle: 2000 }
"#;

    /// Fake Karat queue reader (W5): the number of jobs comes from a function, readings are counted.
    struct FakeKaratJobs(FakeJobs);

    impl crate::jobs_karat::KaratJobsProbe for FakeKaratJobs {
        fn pending<'a>(&'a self) -> crate::jobs_karat::BoxFuture<'a, Result<u64, String>> {
            let r = (self.0)();
            Box::pin(async move { r })
        }

        fn label(&self) -> String {
            "karat_m5s03|karat:jobs".into()
        }
    }

    const TWO_STEPS_TWO_CHECKS: &str = r#"
name: write/harness/x
milestone: M3
steps:
  - name: delete
    request: { method: DELETE, path: /api/resource/KT Simple/x }
    expect_same: [status]
    db_check:
      - { table: tabVersion, where: "docname = 'x'", settle: 2000 }
      - { table: tabComment, where: "reference_name = 'x'", settle: 2000 }
  - name: delete again
    request: { method: DELETE, path: /api/resource/KT Simple/y }
    expect_same: [status]
    db_check:
      - { table: tabVersion, where: "docname = 'y'", settle: 2000 }
"#;

    /// O3: idle queue memo. The second wait in the same step does not read the queue again; the request of the next
    /// step invalidates the memo; a job that appears after a request is still waited for. W5: the Karat queue is read
    /// concurrently and must be idle too.
    #[tokio::test]
    async fn idle_memo_invalidated_by_request_and_new_job_still_awaited() {
        use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
        let probes = Arc::new(AtomicU64::new(0));
        let p = probes.clone();
        // The 3rd reading (wait of the second step, after a new request) sees one new job.
        let jobs: FakeJobs = Arc::new(move || Ok(if p.fetch_add(1, SeqCst) == 2 { 1 } else { 0 }));
        let karat = Arc::new(AtomicU64::new(0));
        let k = karat.clone();
        let mut opts = test_opts(Some(Arc::new(|_, _, _| Ok(Vec::new()))), Some(jobs));
        opts.karat_jobs = Arc::new(FakeKaratJobs(Arc::new(move || {
            k.fetch_add(1, SeqCst);
            Ok(0)
        })));
        let (runner, r) = run_with(
            fixed(202, "{}", &[]),
            fixed(202, "{}", &[]),
            "write/harness/x",
            TWO_STEPS_TWO_CHECKS,
            false,
            opts,
        )
        .await;
        assert_eq!(statuses(&r), [StepStatus::Pass, StepStatus::Pass]);
        // Step 1: 2 readings (zero, zero), the second db_check from the memo. Step 2: 1 (job), 0, 0 = 3 readings.
        assert_eq!(probes.load(SeqCst), 5);
        assert_eq!(karat.load(SeqCst), 4, "Karat queue: two zeros per wait");
        let st = runner.jobs_stats();
        assert_eq!((st.waits, st.memo_hits), (2, 1));

        // Without the memo (mutation control): every db_check reads again, so there are more readings.
        let probes = Arc::new(AtomicU64::new(0));
        let p = probes.clone();
        let jobs: FakeJobs = Arc::new(move || {
            p.fetch_add(1, SeqCst);
            Ok(0)
        });
        let (_, r) = run_with(
            fixed(202, "{}", &[]),
            fixed(202, "{}", &[]),
            "write/harness/x",
            &TWO_STEPS_TWO_CHECKS.replace(
                "      - { table: tabComment, where: \"reference_name = 'x'\", settle: 2000 }\n",
                "",
            ),
            false,
            test_opts(Some(Arc::new(|_, _, _| Ok(Vec::new()))), Some(jobs)),
        )
        .await;
        assert_eq!(statuses(&r), [StepStatus::Pass, StepStatus::Pass]);
        assert_eq!(probes.load(SeqCst), 4, "two waits, two reads each");

        // Karat queue busy: the wait fails even though the oracle queue is idle.
        let mut opts = test_opts(
            Some(Arc::new(|_, _, _| Ok(Vec::new()))),
            Some(Arc::new(|| Ok(0))),
        );
        opts.karat_jobs = Arc::new(FakeKaratJobs(Arc::new(|| Ok(2))));
        opts.jobs_settle = Duration::from_millis(100);
        let (_, r) = run_with(
            fixed(202, "{}", &[]),
            fixed(202, "{}", &[]),
            "write/harness/x",
            ONE_CHECK,
            false,
            opts,
        )
        .await;
        assert_eq!(statuses(&r), [StepStatus::Fail]);
        assert!(
            r.steps[0]
                .lines
                .iter()
                .any(|l| l.contains("karat_m5s03|karat:jobs")),
            "{:?}",
            r.steps[0].lines
        );
    }

    /// K-M6-50: a scenario with dbdiff off does not wait for the queue at its end, so the next scenario with dbdiff
    /// waits before the initial snapshot. After a scenario that has already waited there are no extra readings, and a
    /// queue that never becomes idle fails the scenario without sending a request.
    #[tokio::test]
    async fn jobs_of_scenario_without_dbdiff_awaited_before_first_snapshot() {
        let yaml = |path: &str, mode: &str| {
            format!(
                "name: write/insert/x\nmilestone: M3\ndb_diff: {mode}\nsteps:\n  - name: a\n    \
                 request: {{ method: GET, path: /{path} }}\n    expect_same: [status]\n"
            )
        };
        let load = |path: &str, mode: &str| Loaded {
            path: PathBuf::from("scenarios/write/insert/x.yaml"),
            rel: "write/insert/x".into(),
            scenario: serde_yaml_ng::from_str(&yaml(path, mode)).unwrap(),
            generated: false,
        };
        let off = "{ mode: off, reason: test }";
        // Order of events: requests to side A (path) and queue readings ("job"/"nol").
        let log: Arc<std::sync::Mutex<Vec<String>>> = Arc::default();
        // A job of the first scenario is still running at the first reading after it.
        let busy = Arc::new(std::sync::atomic::AtomicU64::new(1));
        let setup = |busy: Arc<std::sync::atomic::AtomicU64>| {
            use std::sync::atomic::Ordering::SeqCst;
            let l = log.clone();
            let mut opts = test_opts(
                None,
                Some(Arc::new(move || {
                    let n = busy
                        .try_update(SeqCst, SeqCst, |n| Some(n.saturating_sub(1)))
                        .unwrap_or(0);
                    let n = n.min(1);
                    l.lock()
                        .unwrap()
                        .push(if n == 0 { "nol" } else { "job" }.into());
                    Ok(n)
                })),
            );
            opts.db_diff = DbDiffPolicy::Auto;
            opts.fake_delta = Some(delta_of([("KT-0003", "e2e-a"), ("KT-0003", "e2e-a")]));
            opts.jobs_settle = Duration::from_secs(5);
            opts
        };
        let l = log.clone();
        let a: Respond = Arc::new(move |_: &str, target: &str| {
            l.lock().unwrap().push(target.to_owned());
            json_resp(200, "{}", &[])
        });
        let take = || std::mem::take(&mut *log.lock().unwrap());

        let (mut r, first) = run_with(
            a.clone(),
            echo(),
            "write/insert/x",
            &yaml("satu", off),
            false,
            setup(busy),
        )
        .await;
        assert_eq!(statuses(&first), [StepStatus::Pass]);
        assert_eq!(take(), ["/satu"]);
        let second = r.run(&load("dua", "auto")).await;
        assert_eq!(statuses(&second), [StepStatus::Pass, StepStatus::Pass]);
        assert_eq!(take(), ["job", "nol", "nol", "/dua", "nol", "nol"]);
        let third = r.run(&load("tiga", "auto")).await;
        assert_eq!(statuses(&third), [StepStatus::Pass, StepStatus::Pass]);
        assert_eq!(take(), ["/tiga", "nol", "nol"]);

        // The queue never becomes idle.
        let mut opts = setup(Arc::new(std::sync::atomic::AtomicU64::new(u64::MAX)));
        opts.jobs_settle = Duration::from_millis(100);
        let (mut r, _) =
            run_with(a, echo(), "write/insert/x", &yaml("satu", off), false, opts).await;
        take();
        let second = r.run(&load("dua", "auto")).await;
        let why = second.setup_error.unwrap_or_default();
        assert!(why.contains("jobs of the previous scenario"), "{why}");
        assert!(!take().iter().any(|e| e == "/dua"));
    }

    /// K-M6-134: the final changes are only read after the oracle's web process has closed the connection of the last
    /// request, and before that the job queue is not judged yet (the work after a response can enqueue).
    #[tokio::test]
    async fn dbdiff_waits_for_oracle_web_work_after_response() {
        let yaml = "name: write/insert/x\nmilestone: M3\nsteps:\n  - name: a\n    \
                    request: { method: GET, path: /satu }\n    expect_same: [status]\n";
        let log: Arc<std::sync::Mutex<Vec<String>>> = Arc::default();
        let setup = |busy: u64, settle: Duration| {
            let left = Arc::new(AtomicU64::new(busy));
            let push = |what: &'static str| {
                let l = log.clone();
                move || l.lock().unwrap().push(what.to_owned())
            };
            let (job, web, sent) = (push("queue"), push("web busy"), push("web done"));
            let mut opts = test_opts(
                None,
                Some(Arc::new(move || {
                    job();
                    Ok(0)
                })),
            );
            opts.web = WebProbe::Fake(Arc::new(move || {
                let n = left.load(SeqCst);
                if n == 0 {
                    sent();
                } else {
                    left.store(n - 1, SeqCst);
                    web();
                }
                Ok(if n == 0 { Vec::new() } else { vec![7] })
            }));
            let delta = delta_of([("KT-0003", "e2e-a"), ("KT-0003", "e2e-a")]);
            let l = log.clone();
            opts.fake_delta = Some(Arc::new(move |i| {
                l.lock().unwrap().push(format!("difference {i}"));
                delta(i)
            }));
            opts.db_diff = DbDiffPolicy::Auto;
            opts.reset_jobs_settle = settle;
            opts
        };
        let l = log.clone();
        let a: Respond = Arc::new(move |_: &str, target: &str| {
            l.lock().unwrap().push(target.to_owned());
            json_resp(200, "{}", &[])
        });
        let (_, r) = run_with(
            a.clone(),
            echo(),
            "write/insert/x",
            yaml,
            false,
            setup(2, Duration::from_secs(5)),
        )
        .await;
        assert_eq!(statuses(&r), [StepStatus::Pass; 2], "{:#?}", r.steps);
        assert_eq!(
            std::mem::take(&mut *log.lock().unwrap()),
            [
                "/satu",
                "web busy",
                "web busy",
                "web done",
                "queue",
                "queue",
                "difference 0",
                "difference 1"
            ]
        );

        // A connection that does not get closed fails the scenario instead of being read as is.
        let (_, r) = run_with(
            a,
            echo(),
            "write/insert/x",
            yaml,
            false,
            setup(u64::MAX, Duration::from_millis(60)),
        )
        .await;
        assert_eq!(statuses(&r), [StepStatus::Pass, StepStatus::Fail]);
        let why = r.steps[1].lines.join("\n");
        assert!(why.contains("oracle_web_idle"), "{why}");
        assert!(!log.lock().unwrap().iter().any(|e| e == "difference 0"));
    }

    /// K-M6-139: a step that can write is only sent after the oracle's web process has finished the work after its
    /// earlier responses; a GET step does not wait. The connection of a job that starts during the wait is not waited
    /// for, also by the next step, and a job that is as old as the request delays the step only up to the cap. A
    /// connection that never closes does not fail the step.
    #[tokio::test]
    async fn writing_step_waits_for_oracle_web_work_of_earlier_steps() {
        let yaml = "name: write/insert/x\nmilestone: M3\nsteps:\n  - name: read\n    \
                    request: { method: GET, path: /read }\n    expect_same: [status]\n  - name: write\n    \
                    request: { method: POST, path: /write }\n    expect_same: [status]\n  - name: again\n    \
                    request: { method: POST, path: /again }\n    expect_same: [status]\n";
        let log: Arc<std::sync::Mutex<Vec<String>>> = Arc::default();
        let l = log.clone();
        let a: Respond = Arc::new(move |_: &str, target: &str| {
            l.lock().unwrap().push(target.to_owned());
            json_resp(200, "{}", &[])
        });
        // The readings of the connection ids (the last one repeats) and the length of the job queue.
        let setup = |readings: &'static [&'static [u64]], jobs: u64, settle: Duration| {
            let next = AtomicU64::new(0);
            let (l, q) = (log.clone(), log.clone());
            let mut opts = test_opts(
                None,
                Some(Arc::new(move || {
                    q.lock().unwrap().push("queue".to_owned());
                    Ok(jobs)
                })),
            );
            opts.web = WebProbe::Fake(Arc::new(move || {
                let k = usize::try_from(next.fetch_add(1, SeqCst)).unwrap();
                let ids = readings[k.min(readings.len() - 1)];
                l.lock().unwrap().push(format!("web {ids:?}"));
                Ok(ids.to_vec())
            }));
            opts.reset_jobs_settle = settle;
            opts
        };
        let long = Duration::from_secs(30);
        let short = Duration::from_millis(20);
        type Case = (
            &'static [&'static [u64]],
            u64,
            Duration,
            &'static [&'static str],
        );
        let cases: [Case; 4] = [
            // The request's connection (5) closes; the queue is not asked.
            (
                &[&[5], &[5], &[]],
                1,
                long,
                &["/read", "web [5]", "web []", "/write", "web []", "/again"],
            ),
            // A job (6) connects while the request still works, and keeps running.
            (
                &[&[5], &[5, 6], &[6]],
                1,
                long,
                &[
                    "/read",
                    "web [5]",
                    "web [5, 6]",
                    "web [6]",
                    "/write",
                    "web [6]",
                    "/again",
                ],
            ),
            // A job that connected during the last request: the queue decides after the cap, once.
            (
                &[&[6]],
                1,
                long,
                &["/read", "web [6]", "queue", "/write", "web [6]", "/again"],
            ),
            // Never closes and there is no job: only until the time limit.
            (
                &[&[5]],
                0,
                short,
                &["/read", "web [5]", "/write", "web [5]", "/again"],
            ),
        ];
        for (readings, jobs, settle, want) in cases {
            let start = Instant::now();
            let opts = setup(readings, jobs, settle);
            let (runner, r) =
                run_with(a.clone(), echo(), "write/insert/x", yaml, false, opts).await;
            assert_eq!(statuses(&r), [StepStatus::Pass; 3], "{:#?}", r.steps);
            assert!(
                start.elapsed() < Duration::from_secs(8),
                "{:?}",
                start.elapsed()
            );
            assert_eq!(runner.harness_stats().step_settle_count, 2);
            let mut log = std::mem::take(&mut *log.lock().unwrap());
            log.dedup();
            assert_eq!(log, want, "{readings:?}");
        }
    }

    /// K-M6-146: a step of a `ddl: true` scenario that can write is only sent when the oracle's job queue is empty; a
    /// GET step does not wait, and a queue that never becomes empty or cannot be read does not fail the step.
    #[tokio::test]
    async fn writing_step_of_a_ddl_scenario_waits_for_the_job_queue() {
        let yaml = |ddl: bool| {
            format!(
                "name: write/doctype/x\nmilestone: M5\nddl: {ddl}\nsteps:\n  - name: read\n    \
                 request: {{ method: GET, path: /read }}\n    expect_same: [status]\n  - name: write\n    \
                 request: {{ method: POST, path: /write }}\n    expect_same: [status]\n"
            )
        };
        let log: Arc<std::sync::Mutex<Vec<String>>> = Arc::default();
        let l = log.clone();
        let a: Respond = Arc::new(move |_: &str, target: &str| {
            l.lock().unwrap().push(target.to_owned());
            json_resp(200, "{}", &[])
        });
        type Reading = Result<u64, &'static str>;
        type Case = (bool, &'static [Reading], Duration, &'static [&'static str]);
        let (long, short) = (Duration::from_secs(30), Duration::from_millis(20));
        let cases: [Case; 4] = [
            (
                true,
                &[Ok(2), Ok(1), Ok(0)],
                long,
                &["/read", "queue 2", "queue 1", "queue 0", "/write"],
            ),
            (false, &[Ok(2)], long, &["/read", "/write"]),
            (true, &[Ok(1)], short, &["/read", "queue 1", "/write"]),
            (true, &[Err("gone")], long, &["/read", "error", "/write"]),
        ];
        for (ddl, readings, settle, want) in cases {
            let next = AtomicU64::new(0);
            let q = log.clone();
            let mut opts = test_opts(
                None,
                Some(Arc::new(move || {
                    let k = usize::try_from(next.fetch_add(1, SeqCst)).unwrap();
                    let r = readings[k.min(readings.len() - 1)];
                    q.lock().unwrap().push(match r {
                        Ok(n) => format!("queue {n}"),
                        Err(_) => "error".to_owned(),
                    });
                    r.map_err(str::to_owned)
                })),
            );
            opts.reset_jobs_settle = settle;
            let (runner, r) = run_with(
                a.clone(),
                echo(),
                "write/doctype/x",
                &yaml(ddl),
                false,
                opts,
            )
            .await;
            assert_eq!(statuses(&r), [StepStatus::Pass; 2], "{:#?}", r.steps);
            assert_eq!(runner.harness_stats().step_settle_count, 1);
            let mut log = std::mem::take(&mut *log.lock().unwrap());
            log.dedup();
            assert_eq!(log, want, "ddl {ddl} {readings:?}");
        }
    }

    #[tokio::test]
    async fn settle_waits_for_oracle_jobs_then_redumps_until_equal() {
        use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
        // Oracle jobs: 2 busy readings and then idle. Oracle dump: the Version still exists in the first 2 dumps
        // (the job only runs after idle was read), Karat (synchronous, DEV-29) is already empty.
        let probes = Arc::new(AtomicU64::new(0));
        let dumps = Arc::new(AtomicU64::new(0));
        let (p, d) = (probes.clone(), dumps.clone());
        let jobs: FakeJobs = Arc::new(move || Ok(if p.fetch_add(1, SeqCst) < 2 { 1 } else { 0 }));
        let db: FakeDb = Arc::new(move |side, _, _| {
            if side == 0 && d.fetch_add(1, SeqCst) < 2 {
                Ok(vec![drow(&[
                    ("name", Some("umv75k0a0b")),
                    ("docname", Some("x")),
                ])])
            } else {
                Ok(Vec::new())
            }
        });
        let (_, r) = run_with(
            fixed(202, r#"{"message":"ok"}"#, &[]),
            fixed(202, r#"{"message":"ok"}"#, &[]),
            "write/harness/x",
            ONE_CHECK,
            false,
            test_opts(Some(db), Some(jobs)),
        )
        .await;
        assert_eq!(statuses(&r), [StepStatus::Pass], "{:?}", r.steps[0].lines);
        assert!(probes.load(SeqCst) >= 4, "two busy + two idle");
        assert_eq!(dumps.load(SeqCst), 3, "dump is repeated until equal");

        // Without settle: the first dump is compared as is (intermediate state) and fails.
        let d2 = Arc::new(AtomicU64::new(0));
        let dd = d2.clone();
        let db: FakeDb = Arc::new(move |side, _, _| {
            if side == 0 && dd.fetch_add(1, SeqCst) < 2 {
                Ok(vec![drow(&[
                    ("name", Some("umv75k0a0b")),
                    ("docname", Some("x")),
                ])])
            } else {
                Ok(Vec::new())
            }
        });
        let (_, r) = run_with(
            fixed(202, "{}", &[]),
            fixed(202, "{}", &[]),
            "write/harness/x",
            &ONE_CHECK.replace(", settle: 2000", ""),
            false,
            test_opts(Some(db), None),
        )
        .await;
        assert_eq!(statuses(&r), [StepStatus::Fail]);
    }

    #[tokio::test]
    async fn settle_reports_timeout_and_busy_jobs() {
        // The oracle never deletes: the difference is reported after the time limit.
        let db: FakeDb = Arc::new(|side, _, _| {
            Ok(if side == 0 {
                vec![drow(&[
                    ("name", Some("umv75k0a0b")),
                    ("docname", Some("x")),
                ])]
            } else {
                Vec::new()
            })
        });
        let yaml = ONE_CHECK.replace("settle: 2000", "settle: 150");
        let started = Instant::now();
        let (_, r) = run_with(
            fixed(202, "{}", &[]),
            fixed(202, "{}", &[]),
            "write/harness/x",
            &yaml,
            false,
            test_opts(Some(db), None),
        )
        .await;
        assert!(started.elapsed() >= Duration::from_millis(150));
        assert_eq!(statuses(&r), [StepStatus::Fail]);
        let lines = r.steps[0].lines.join("\n");
        assert!(
            lines.contains("still differs after settle 150 ms"),
            "{lines}"
        );
        assert!(lines.contains("db[tabVersion]"), "{lines}");
        // The oracle job queue never becomes idle: fails even though the dumps are equal (an intermediate state cannot
        // be trusted).
        let jobs: FakeJobs = Arc::new(|| Ok(3));
        let empty: FakeDb = Arc::new(|_, _, _| Ok(Vec::new()));
        let (_, r) = run_with(
            fixed(202, "{}", &[]),
            fixed(202, "{}", &[]),
            "write/harness/x",
            &yaml,
            false,
            test_opts(Some(empty.clone()), Some(jobs)),
        )
        .await;
        assert_eq!(statuses(&r), [StepStatus::Fail]);
        assert!(
            r.steps[0].lines[0].contains("not idle when the timeout expired (3 jobs)"),
            "{:?}",
            r.steps[0].lines
        );
        // The queue reader fails (docker not available): fails with its reason.
        let jobs: FakeJobs = Arc::new(|| Err("docker: permission denied".into()));
        let (_, r) = run_with(
            fixed(202, "{}", &[]),
            fixed(202, "{}", &[]),
            "write/harness/x",
            &yaml,
            false,
            test_opts(Some(empty), Some(jobs)),
        )
        .await;
        assert_eq!(statuses(&r), [StepStatus::Fail]);
        assert!(r.steps[0].lines[0].contains("oracle_jobs_idle: docker: permission denied"));
    }

    /// K-M6-27: an oracle queue that only becomes empty after `settle` (here ±800 ms against 150 ms) is still waited
    /// for; a Karat queue that is just as slow still fails the step.
    #[tokio::test]
    async fn settle_binds_karat_queue_not_oracle() {
        let slow = || {
            let calls = AtomicU64::new(0);
            move || Ok(u64::from(calls.fetch_add(1, SeqCst) < 4))
        };
        let yaml = ONE_CHECK.replace("settle: 2000", "settle: 150");
        for (slow_oracle, want) in [(true, StepStatus::Pass), (false, StepStatus::Fail)] {
            let empty: FakeDb = Arc::new(|_, _, _| Ok(Vec::new()));
            let mut opts = if slow_oracle {
                test_opts(Some(empty), Some(Arc::new(slow())))
            } else {
                test_opts(Some(empty), None)
            };
            if !slow_oracle {
                opts.karat_jobs = Arc::new(FakeKaratJobs(Arc::new(slow())));
            }
            opts.reset_jobs_settle = Duration::from_secs(10);
            let (_, r) = run_with(
                fixed(202, "{}", &[]),
                fixed(202, "{}", &[]),
                "write/harness/x",
                &yaml,
                false,
                opts,
            )
            .await;
            assert_eq!(
                statuses(&r),
                [want],
                "slow oracle: {slow_oracle}: {:?}",
                r.steps[0].lines
            );
        }
    }

    const VOLATILE: &str = r#"
name: write/naming/x
milestone: M3
volatile: ['KTS-\d{5}']
steps:
  - name: insert
    request: { method: POST, path: /api/resource/KT Submittable }
    expect_same: [status, body, raw]
"#;

    #[tokio::test]
    async fn volatile_only_in_self_check() {
        let a = || fixed(200, r#"{"data":{"name":"KTS-00010","title":"x"}}"#, &[]);
        let b = || fixed(200, r#"{"data":{"name":"KTS-00011","title":"x"}}"#, &[]);
        let run = |self_check: bool, always: bool| async move {
            let mut o = test_opts(None, None);
            o.volatile_always = always;
            run_with(a(), b(), "write/naming/x", VOLATILE, self_check, o)
                .await
                .1
        };
        let r = run(true, false).await;
        assert_eq!(statuses(&r), [StepStatus::Pass], "{:?}", r.steps[0].lines);
        // Oracle vs Karat: literal (the counters are equal after a restore).
        let r = run(false, false).await;
        assert_eq!(statuses(&r), [StepStatus::Fail]);
        assert!(
            r.steps[0].lines[0].contains("KTS-00010"),
            "{:?}",
            r.steps[0].lines
        );
        // DIFFTEST_VOLATILE=always (run without restoring the oracle).
        let r = run(false, true).await;
        assert_eq!(statuses(&r), [StepStatus::Pass]);
        // Without volatile in the scenario, even a self-check fails.
        let mut o = test_opts(None, None);
        o.volatile_always = true;
        let (_, r) = run_with(
            a(),
            b(),
            "write/naming/x",
            &VOLATILE.replace("volatile: ['KTS-\\d{5}']\n", ""),
            true,
            o,
        )
        .await;
        assert_eq!(statuses(&r), [StepStatus::Fail]);
    }

    /// A server that echoes the request target in the body (to see the `${uniq}` that was sent).
    fn echo() -> Respond {
        Arc::new(|_: &str, target: &str| {
            json_resp(200, &json!({"target": target}).to_string(), &[])
        })
    }

    #[tokio::test]
    async fn uniq_is_per_execution_literal_or_masked() {
        let yaml = r#"
name: write/harness/x
milestone: M3
vars: { t: "e2e-${uniq}-nama" }
steps:
  - name: a
    request: { method: GET, path: "/x/${t}" }
    expect_same: [status, body, raw]
"#;
        // Self-check: different values per side, both <UNIQ>.
        let (mut runner, r) = run_with(
            echo(),
            echo(),
            "write/harness/x",
            yaml,
            true,
            test_opts(None, None),
        )
        .await;
        assert_eq!(statuses(&r), [StepStatus::Pass], "{:?}", r.steps[0].lines);
        // Oracle vs Karat: the same on both sides, unique per scenario execution.
        let (_, r) = run_with(
            echo(),
            echo(),
            "write/harness/x",
            yaml,
            false,
            test_opts(None, None),
        )
        .await;
        assert_eq!(statuses(&r), [StepStatus::Pass]);
        let l = Loaded {
            path: PathBuf::from("scenarios/write/harness/x.yaml"),
            rel: "write/harness/x".into(),
            scenario: serde_yaml_ng::from_str(yaml).unwrap(),
            generated: false,
        };
        let s1 = runner.new_sides(&l.scenario).unwrap();
        let s2 = runner.new_sides(&l.scenario).unwrap();
        let t = |s: &Side| s.vars["t"].as_str().unwrap().to_owned();
        // uniq_base("1765180000", 42) = "176518000000042", then the execution number (1 is used by the run above).
        assert_eq!(t(&s1[0]), "e2e-1765180000000422a-nama");
        assert_eq!(t(&s1[1]), "e2e-1765180000000422b-nama");
        assert_eq!(t(&s2[0]), "e2e-1765180000000423a-nama");
        // Self-check: both values are masked on both sides (a list that contains documents of the other side stays
        // symmetric).
        let mut v = json!({"a": t(&s1[0]), "b": t(&s1[1])});
        mask_plain(&mut v, &s1[1].norm);
        assert_eq!(v, json!({"a": "e2e-<UNIQ>-nama", "b": "e2e-<UNIQ>-nama"}));
    }

    #[tokio::test]
    async fn decrypt_compares_plaintext() {
        let yaml = r#"
name: write/validate/x
milestone: M3
steps:
  - name: save
    request: { method: GET, path: /x }
    expect_same: [status]
    db_check:
      - { table: __Auth, where: "doctype = 'KT Types'", decrypt: [password] }
"#;
        let fake = |ta: &'static str, tb: &'static str| -> FakeDb {
            Arc::new(move |side, _, _| {
                let tok = if side == 0 { ta } else { tb };
                Ok(vec![drow(&[
                    ("doctype", Some("KT Types")),
                    ("name", Some("e2e-1-p")),
                    ("fieldname", Some("password")),
                    ("password", Some(tok)),
                    ("encrypted", Some("1")),
                ])])
            })
        };
        let run = |db: FakeDb, yaml: String| async move {
            run_with(
                fixed(200, "{}", &[]),
                fixed(200, "{}", &[]),
                "write/validate/x",
                &yaml,
                false,
                test_opts(Some(db), None),
            )
            .await
            .1
        };
        // Different tokens (random IV and time per side), the same plaintext.
        let r = run(fake(TOKEN_A, TOKEN_B), yaml.to_owned()).await;
        assert_eq!(statuses(&r), [StepStatus::Pass], "{:?}", r.steps[0].lines);
        // Without decrypt: the tokens are compared as is.
        let r = run(
            fake(TOKEN_A, TOKEN_B),
            yaml.replace(", decrypt: [password]", ""),
        )
        .await;
        assert_eq!(statuses(&r), [StepStatus::Fail]);
        // Broken token: an explicit difference, no panic, even when both sides are broken in the same way.
        let r = run(fake("bukan-token", "bukan-token"), yaml.to_owned()).await;
        assert_eq!(statuses(&r), [StepStatus::Fail]);
        assert!(
            r.steps[0]
                .lines
                .iter()
                .any(|l| l.contains("decrypt `password` row 0: InvalidToken")),
            "{:?}",
            r.steps[0].lines
        );
    }

    /// Server with login/logout (cookie `sid`) and fixed responses for other paths.
    fn with_login(sid: &'static str, body: &'static str) -> Respond {
        Arc::new(move |_: &str, target: &str| {
            if target == "/api/method/login" {
                let cookie = format!("sid={sid}; Expires=Mon, 14 Dec 2026 07:02:49 GMT; Path=/");
                json_resp(
                    200,
                    r#"{"message":"Logged In"}"#,
                    &[("Set-Cookie", cookie.as_str())],
                )
            } else {
                json_resp(200, body, &[])
            }
        })
    }

    /// Value of the request header `name` (case-insensitive) from the raw head.
    fn head_header(head: &str, name: &str) -> Option<String> {
        head.split("\r\n\r\n")
            .next()?
            .lines()
            .skip(1)
            .find_map(|l| {
                let (k, v) = l.split_once(':')?;
                k.trim()
                    .eq_ignore_ascii_case(name)
                    .then(|| v.trim().to_owned())
            })
    }

    /// Frappe-style server for K-G1-5: login gives `sid=<sid>`; a request with `Authorization` (token) is answered with
    /// `Set-Cookie: sid=Guest` like the oracle (`curl` with a token to `get_logged_user`); `/api/method/logout` gives
    /// `sid=Guest`. `get_logged_user` answers with the user from `Authorization` or from the `sid` cookie. The `Cookie`
    /// header of every `get_logged_user` request is recorded.
    fn frappe_like(sid: &'static str, seen: Arc<Mutex<Vec<String>>>) -> RespondHead {
        Arc::new(move |_: &str, target: &str, head: &str| {
            let guest = "sid=Guest; Expires=Mon, 14 Dec 2099 07:02:49 GMT; Max-Age=612000; HttpOnly; Path=/";
            if target == "/api/method/login" {
                let cookie = format!("sid={sid}; Expires=Mon, 14 Dec 2099 07:02:49 GMT; Path=/");
                return json_resp(
                    200,
                    r#"{"message":"Logged In"}"#,
                    &[("Set-Cookie", cookie.as_str())],
                );
            }
            if target == "/api/method/logout" {
                return json_resp(200, "{}", &[("Set-Cookie", guest)]);
            }
            let cookie = head_header(head, "cookie").unwrap_or_default();
            seen.lock().unwrap().push(cookie.clone());
            if head_header(head, "authorization").is_some() {
                return json_resp(
                    200,
                    r#"{"message":"user_limited@example.com"}"#,
                    &[("Set-Cookie", guest)],
                );
            }
            let user = if cookie.contains(&format!("sid={sid}")) {
                "Administrator"
            } else {
                "Guest"
            };
            json_resp(200, &format!(r#"{{"message":"{user}"}}"#), &[])
        })
    }

    /// K-G1-5 (review G1 B-2): `Set-Cookie: sid=Guest` from a step with an explicit `Cookie` (token steps in the style
    /// of `write/api/doc_method`) does not overwrite the scenario's jar; the next step still sends the `sid` of the
    /// scenario user. A step without an explicit `Cookie` (a token that carries the jar, logout) still updates the jar
    /// like a browser. The `cookies` root of the explicit step = jar + `Set-Cookie`.
    #[tokio::test]
    async fn explicit_cookie_step_does_not_overwrite_scenario_jar() {
        const SID_A: &str = "aaaaaaaaaa1111111111aaaaaaaaaa1111111111aaaaaaaaaa111111";
        const SID_B: &str = "bbbbbbbbbb2222222222bbbbbbbbbb2222222222bbbbbbbbbb222222";
        let yaml = r#"
name: read/x
as: Administrator
steps:
  - name: session
    request: { method: GET, path: /api/method/frappe.auth.get_logged_user }
    expect_same: [status, body]
  - name: token
    request:
      method: GET
      path: /api/method/frappe.auth.get_logged_user
      headers: { Authorization: "token k:s", Cookie: "" }
    expect_same: [status, body, headers.set-cookie, cookies]
  - name: explicit cookie only
    request:
      method: GET
      path: /api/method/frappe.auth.get_logged_user
      headers: { cookie: "sid=Guest" }
    expect_same: [status, body]
  - name: session again
    request: { method: GET, path: /api/method/frappe.auth.get_logged_user }
    expect_same: [status, body, cookies]
  - name: token without an explicit Cookie (the jar is sent, Set-Cookie applies as in a browser)
    request:
      method: GET
      path: /api/method/frappe.auth.get_logged_user
      headers: { authorization: "token k:s" }
    expect_same: [status, body]
  - name: logout updates the jar
    request: { method: POST, path: /api/method/logout }
    expect_same: [status, cookies]
  - name: after logout
    request: { method: GET, path: /api/method/frappe.auth.get_logged_user }
    expect_same: [status, body]
"#;
        let (seen_a, seen_b) = (Arc::default(), Arc::default());
        let (ua, ub) = (
            fake_server_head(frappe_like(SID_A, Arc::clone(&seen_a))).await,
            fake_server_head(frappe_like(SID_B, Arc::clone(&seen_b))).await,
        );
        let cfg = Config {
            a: Target::new("oracle", &ua, "oracle.localhost").unwrap(),
            b: Target::new("karat", &ub, "karat.localhost").unwrap(),
            a_db: None,
            b_db: None,
            dump_dir: None,
            run_id: "1".into(),
            timeout: Duration::from_secs(10),
            self_check: false,
        };
        let l = Loaded {
            path: PathBuf::from("scenarios/read/x.yaml"),
            rel: "read/x".into(),
            scenario: serde_yaml_ng::from_str(yaml).unwrap(),
            generated: false,
        };
        let r = Runner::new(cfg).run(&l).await;
        assert!(r.setup_error.is_none(), "{:?}", r.setup_error);
        for st in &r.steps {
            assert_eq!(st.status, StepStatus::Pass, "{}: {:?}", st.name, st.lines);
        }
        for (seen, sid) in [(&seen_a, SID_A), (&seen_b, SID_B)] {
            let seen: Vec<String> = seen.lock().unwrap().clone();
            let own = format!("sid={sid}");
            // 1 session, 2 explicit `Cookie: ""`, 3 explicit cookie, 4 session, 5 token + scenario jar, 7 after logout.
            assert_eq!(seen.len(), 6, "{seen:?}");
            assert_eq!(seen[0], own);
            assert_eq!(seen[1], "");
            assert_eq!(seen[2], "sid=Guest");
            assert_eq!(
                seen[3], own,
                "sid=Guest of a step with an explicit Cookie does not overwrite the jar"
            );
            assert_eq!(
                seen[4], own,
                "a token step without an explicit Cookie carries the scenario jar"
            );
            assert_eq!(
                seen[5], "sid=Guest",
                "logout without explicit headers still updates the jar"
            );
        }
    }

    /// Frappe-style server for the CSRF teardown: login gives a `sid`; `/desk` (and `/app/tanpa-token`, which creates a
    /// token without printing it) gives the session a `csrf_token`; a logout POST is rejected with 400 when the session
    /// has a token and the header `X-Frappe-CSRF-Token` does not match (`frappe/auth.py:validate_csrf_token`). `log`
    /// records the results of the logouts.
    fn csrf_like(log: Arc<Mutex<Vec<String>>>) -> RespondHead {
        let token: Arc<Mutex<Option<&'static str>>> = Arc::default();
        Arc::new(move |_: &str, target: &str, head: &str| {
            const TOKEN: &str = "c0ffee11deadbeef";
            match target {
                "/api/method/login" => json_resp(
                    200,
                    r#"{"message":"Logged In"}"#,
                    &[("Set-Cookie", "sid=s1; Path=/")],
                ),
                "/desk" => {
                    *token.lock().unwrap() = Some(TOKEN);
                    let html = format!("<script>frappe.csrf_token = \"{TOKEN}\";</script>");
                    (200, vec![("Content-Type".into(), "text/html".into())], html)
                }
                "/app/tanpa-token" => {
                    *token.lock().unwrap() = Some(TOKEN);
                    json_resp(200, "{}", &[])
                }
                "/api/method/logout" => {
                    let sent = head_header(head, "x-frappe-csrf-token");
                    let saved = *token.lock().unwrap();
                    if saved.is_some_and(|t| sent.as_deref() != Some(t)) {
                        log.lock().unwrap().push(format!("400 {sent:?}"));
                        return json_resp(400, r#"{"exc_type":"CSRFTokenError"}"#, &[]);
                    }
                    log.lock().unwrap().push(format!("200 {sent:?}"));
                    json_resp(200, "{}", &[("Set-Cookie", "sid=Guest; Path=/")])
                }
                _ => json_resp(200, "{}", &[]),
            }
        })
    }

    /// The teardown logout carries the CSRF token of the session (a session that opened `/desk` used to stay in the
    /// oracle's `tabSessions`): a token from a scenario response is used directly; a token that was not seen is taken
    /// from `/desk` after a 400.
    #[tokio::test]
    async fn teardown_logout_carries_csrf_token() {
        for (path, want) in [
            ("/desk", vec!["200 Some(\"c0ffee11deadbeef\")"]),
            (
                "/app/tanpa-token",
                vec!["400 None", "200 Some(\"c0ffee11deadbeef\")"],
            ),
            ("/api/method/ping", vec!["200 None"]),
        ] {
            let yaml = format!(
                "name: read/x\nas: Administrator\nsteps:\n  - name: a\n    request: {{ method: GET, path: {path} }}\n    expect_same: [status]\n"
            );
            let log_a: Arc<Mutex<Vec<String>>> = Arc::default();
            let log_b: Arc<Mutex<Vec<String>>> = Arc::default();
            let (ua, ub) = (
                fake_server_head(csrf_like(Arc::clone(&log_a))).await,
                fake_server_head(csrf_like(Arc::clone(&log_b))).await,
            );
            let cfg = Config {
                a: Target::new("oracle", &ua, "oracle.localhost").unwrap(),
                b: Target::new("karat", &ub, "karat.localhost").unwrap(),
                a_db: None,
                b_db: None,
                dump_dir: None,
                run_id: "1".into(),
                timeout: Duration::from_secs(10),
                self_check: false,
            };
            let l = Loaded {
                path: PathBuf::from("scenarios/read/x.yaml"),
                rel: "read/x".into(),
                scenario: serde_yaml_ng::from_str(&yaml).unwrap(),
                generated: false,
            };
            let r = Runner::new(cfg).run(&l).await;
            assert!(r.setup_error.is_none(), "{:?}", r.setup_error);
            for log in [&log_a, &log_b] {
                assert_eq!(*log.lock().unwrap(), want, "{path}");
            }
        }
        assert_eq!(
            csrf_in_body(b"x frappe.csrf_token = \"ab12\"; y").as_deref(),
            Some("ab12")
        );
        assert_eq!(csrf_in_body(b"csrf_token = \"\""), None);
        assert_eq!(csrf_in_body(b"csrf_token = \"a b\""), None);
        assert_eq!(csrf_in_body(b"tanpa"), None);
    }

    /// Frappe-style login server for review G3 E-1: every `POST /api/method/login` gives a new `sid` (`s1`, `s2`, ...;
    /// `frappe/sessions.py:Session.start`), `/desk` prints the CSRF token of the session, and `logout` records the
    /// `sid` and token that were sent.
    fn multi_login(log: Arc<Mutex<Vec<String>>>) -> RespondHead {
        let next: Arc<Mutex<u32>> = Arc::default();
        Arc::new(move |_: &str, target: &str, head: &str| match target {
            "/api/method/login" => {
                let mut n = next.lock().unwrap();
                *n += 1;
                let cookie = format!("sid=s{}; Path=/", *n);
                json_resp(
                    200,
                    r#"{"message":"Logged In"}"#,
                    &[("Set-Cookie", cookie.as_str())],
                )
            }
            "/desk" => {
                let html = "<script>frappe.csrf_token = \"tok2\";</script>".to_owned();
                (200, vec![("Content-Type".into(), "text/html".into())], html)
            }
            "/api/method/logout" => {
                let cookie = head_header(head, "cookie").unwrap_or_default();
                let csrf = head_header(head, "x-frappe-csrf-token");
                log.lock().unwrap().push(format!("{cookie} {csrf:?}"));
                json_resp(200, "{}", &[("Set-Cookie", "sid=Guest; Path=/")])
            }
            _ => json_resp(200, "{}", &[]),
        })
    }

    /// Review G3 E-1: a Guest scenario (without `as:`) that logs in during its steps used to never be logged out, and
    /// for other scenarios only the last `sid` of the jar was logged out. Now every session that the side received is
    /// logged out once: the old session replaced by the second login (`sid=s1`), the current session of the jar with
    /// its CSRF token (`s2`), and the session from a step with an explicit `Cookie: ""` that does not enter the jar
    /// (`s3`). A scenario without a login sends no logout.
    #[tokio::test]
    async fn teardown_logs_out_all_sessions_also_guest_scenarios() {
        let yaml_login = r#"
name: read/x
steps:
  - { name: login 1, request: { method: POST, path: /api/method/login, json: { usr: a, pwd: b } }, expect_same: [status] }
  - { name: login 2, request: { method: POST, path: /api/method/login, json: { usr: a, pwd: b } }, expect_same: [status] }
  - { name: desk, request: { method: GET, path: /desk }, expect_same: [status] }
  - name: explicit login
    request: { method: POST, path: /api/method/login, headers: { Cookie: "" }, json: { usr: a, pwd: b } }
    expect_same: [status]
"#;
        let yaml_guest = r#"
name: read/x
steps:
  - { name: ping, request: { method: GET, path: /api/method/ping }, expect_same: [status] }
"#;
        for (yaml, want) in [
            (
                yaml_login,
                vec!["sid=s1 None", "sid=s2 Some(\"tok2\")", "sid=s3 None"],
            ),
            (yaml_guest, vec![]),
        ] {
            let log_a: Arc<Mutex<Vec<String>>> = Arc::default();
            let log_b: Arc<Mutex<Vec<String>>> = Arc::default();
            let (ua, ub) = (
                fake_server_head(multi_login(Arc::clone(&log_a))).await,
                fake_server_head(multi_login(Arc::clone(&log_b))).await,
            );
            let cfg = Config {
                a: Target::new("oracle", &ua, "oracle.localhost").unwrap(),
                b: Target::new("karat", &ub, "karat.localhost").unwrap(),
                a_db: None,
                b_db: None,
                dump_dir: None,
                run_id: "1".into(),
                timeout: Duration::from_secs(10),
                self_check: false,
            };
            let l = Loaded {
                path: PathBuf::from("scenarios/read/x.yaml"),
                rel: "read/x".into(),
                scenario: serde_yaml_ng::from_str(yaml).unwrap(),
                generated: false,
            };
            let r = Runner::new(cfg).run(&l).await;
            assert!(r.setup_error.is_none(), "{:?}", r.setup_error);
            for log in [&log_a, &log_b] {
                assert_eq!(*log.lock().unwrap(), want);
            }
        }
    }

    #[test]
    fn explicit_cookie_detects_scenario_and_step_headers() {
        let sc = scenario(
            r#"
name: read/x
steps:
  - { name: a, request: { method: GET, path: /a }, expect_same: [status] }
  - { name: b, request: { method: GET, path: /b, headers: { COOKIE: "" } }, expect_same: [status] }
  - { name: c, request: { method: GET, path: /c, headers: { Authorization: "token a:b" } }, expect_same: [status] }
  - { name: d, request: { method: GET, path: /d, headers: { Accept: text/html } }, expect_same: [status] }
"#,
        );
        let got: Vec<bool> = sc.steps.iter().map(|st| explicit_cookie(&sc, st)).collect();
        assert_eq!(got, [false, true, false, false]);
        let sc = scenario(
            r#"
name: read/x
headers: { cookie: "" }
steps:
  - { name: a, request: { method: GET, path: /a }, expect_same: [status] }
"#,
        );
        assert!(explicit_cookie(&sc, &sc.steps[0]));
    }

    #[tokio::test]
    async fn client_ip_sid_hash_and_db_name_are_masked_per_side() {
        const SID_A: &str = "aaaaaaaaaa1111111111aaaaaaaaaa1111111111aaaaaaaaaa111111";
        const SID_B: &str = "bbbbbbbbbb2222222222bbbbbbbbbb2222222222bbbbbbbbbb222222";
        let yaml = r#"
name: write/harness/x
as: Administrator
milestone: M3
steps:
  - name: a
    request: { method: GET, path: /x }
    expect_same: [status, body]
    db_check:
      - { table: tabSessions, where: "user = 'Administrator'" }
"#;
        let db: FakeDb = Arc::new(|side, table, where_clause| {
            let (ip, sid) = if side == 0 {
                ("10.0.2.1", SID_A)
            } else {
                ("127.0.0.1", SID_B)
            };
            Ok(match table {
                "tabUser" => {
                    assert_eq!(where_clause, Some("`name` = 'Administrator'"));
                    vec![drow(&[
                        ("last_ip", Some(ip)),
                        ("name", Some("Administrator")),
                    ])]
                }
                _ => vec![drow(&[
                    ("user", Some("Administrator")),
                    ("sid", Some(karat_auth::session::hash_sid(sid).as_str())),
                    (
                        "sessiondata",
                        Some(format!("{{\"session_ip\":\"{ip}\"}}").as_str()),
                    ),
                ])],
            })
        });
        let a = with_login(
            SID_A,
            r#"{"exception":"(1146, \"Table '_3e181f3821d6dfc2.tabNope' doesn't exist\")"}"#,
        );
        let b = with_login(
            SID_B,
            r#"{"exception":"(1146, \"Table 'karat_m3s03.tabNope' doesn't exist\")"}"#,
        );
        let (_, r) = run_with(
            a,
            b,
            "write/harness/x",
            yaml,
            false,
            test_opts(Some(db), None),
        )
        .await;
        // The client IP (`tabUser.last_ip` after the login), sha256(sid), and the DB name in a 1146 message are masked
        // per side.
        assert_eq!(statuses(&r), [StepStatus::Pass], "{:?}", r.steps[0].lines);
    }

    /// The client IP learned by a scenario with a login is used by the next Guest/token scenarios (without a setup
    /// login): the `tabUser.last_ip` of other users written by earlier logins is masked per side, other values are
    /// still compared.
    #[tokio::test]
    async fn client_ip_remembered_for_guest_scenarios() {
        let admin = r#"
name: write/harness/x
as: Administrator
milestone: M3
steps:
  - name: a
    request: { method: GET, path: /x }
    expect_same: [status]
    db_check:
      - { table: tabUser, where: "name = 'Administrator'", columns: [name, last_ip] }
"#;
        let guest = |extra: &str| {
            format!(
                r#"
name: write/harness/y
milestone: M3
steps:
  - name: a
    request: {{ method: GET, path: /x }}
    expect_same: [status]
    db_check:
      - {{ table: tabUser, where: "name = 'user_limited@example.com'{extra}", columns: [name, last_ip] }}
"#
            )
        };
        let db: FakeDb = Arc::new(|side, table, where_clause| {
            assert_eq!(table, "tabUser");
            let ip = if side == 0 { "10.0.2.1" } else { "127.0.0.1" };
            let user = if where_clause.is_some_and(|w| w.contains("Administrator")) {
                "Administrator"
            } else {
                "user_limited@example.com"
            };
            // The clause ` and 1` marks the case of a really different IP on the Karat side.
            let ip = if side == 1 && where_clause.is_some_and(|w| w.contains(" and 1")) {
                "127.0.0.2"
            } else {
                ip
            };
            Ok(vec![drow(&[("name", Some(user)), ("last_ip", Some(ip))])])
        });
        let a = with_login(
            "cccccccccc3333333333cccccccccc3333333333cccccccccc333333",
            r#"{"message":"ok"}"#,
        );
        let b = with_login(
            "dddddddddd4444444444dddddddddd4444444444dddddddddd444444",
            r#"{"message":"ok"}"#,
        );
        let (mut r, rep) = run_with(
            a,
            b,
            "write/harness/x",
            admin,
            false,
            test_opts(Some(db), None),
        )
        .await;
        assert_eq!(
            statuses(&rep),
            [StepStatus::Pass],
            "{:?}",
            rep.steps[0].lines
        );
        for (extra, want) in [("", StepStatus::Pass), ("' and 1 and '1", StepStatus::Fail)] {
            let l = Loaded {
                path: PathBuf::from("scenarios/write/harness/y.yaml"),
                rel: "write/harness/y".into(),
                scenario: serde_yaml_ng::from_str(&guest(extra)).unwrap(),
                generated: false,
            };
            let rep = r.run(&l).await;
            assert_eq!(statuses(&rep), [want], "{extra}: {:?}", rep.steps[0].lines);
        }
    }

    const RESET_YAML: &str = r#"
name: write/naming/x
milestone: M3
isolation: reset
steps:
  - name: a
    request: { method: POST, path: /api/resource/KT%20Series }
    expect_same: [status, body]
  - name: b
    request: { method: POST, path: /api/resource/KT%20Series }
    expect_same: [status, body]
"#;

    /// Legacy shared scenario (M3) that inserts into a DocType with a counter (KT Series), for the tests of
    /// `counter_refuse`.
    const SHARED_COUNTER_YAML: &str = r#"
name: write/naming/x
milestone: M3
steps:
  - name: a
    request: { method: POST, path: /api/resource/KT%20Series }
    expect_same: [status, body]
"#;

    /// "Counter" server: every POST increases a shared counter and returns its name; recorded in `log`.
    fn counter_server(
        label: &'static str,
        n: Arc<AtomicU64>,
        log: Arc<Mutex<Vec<String>>>,
    ) -> Respond {
        Arc::new(move |method: &str, target: &str| {
            if target.starts_with("/api/method/login") || target.starts_with("/api/method/logout") {
                return json_resp(200, r#"{"message":"ok"}"#, &[]);
            }
            let v = n.fetch_add(1, SeqCst) + 1;
            log.lock().unwrap().push(format!("{label} {method} {v}"));
            json_resp(
                200,
                &json!({"data": {"name": format!("KT-{v:04}")}}).to_string(),
                &[],
            )
        })
    }

    fn fake_reset(
        n: Arc<AtomicU64>,
        log: Arc<Mutex<Vec<String>>>,
        what: &'static str,
    ) -> FakeReset {
        Arc::new(move |i| {
            if what == "db" {
                n.store(0, SeqCst);
            }
            log.lock().unwrap().push(format!("reset-{what} {i}"));
            Ok(())
        })
    }

    fn fake_seed(log: Arc<Mutex<Vec<String>>>) -> FakeSeed {
        Arc::new(move |i, rows| {
            let names: Vec<_> = rows.iter().map(|r| r.values["name"].clone()).collect();
            log.lock()
                .unwrap()
                .push(format!("plant {i} {}", json!(names)));
            Ok(())
        })
    }

    fn reset_setup(
        n: &Arc<AtomicU64>,
        log: &Arc<Mutex<Vec<String>>>,
        b: Result<(), &str>,
    ) -> ResetSetup {
        let side = |db: &str| ResetSide {
            db: db.to_owned(),
            flush: CacheFlush::Fake(fake_reset(n.clone(), log.clone(), "cache")),
            files: None,
            live_oracle: false,
        };
        ResetSetup {
            admin: ResetDb::Fake(
                fake_reset(n.clone(), log.clone(), "db"),
                fake_seed(log.clone()),
            ),
            pristine: "karat_m3s04_pristine".into(),
            sides: [
                // The fake side A is not a live oracle DB (prefix `karat_`): the guard M5-D18 h is tested separately.
                Ok(side("karat_m3s04_oracle")),
                b.map(|()| side("karat_m3s04")).map_err(str::to_owned),
            ],
        }
    }

    #[tokio::test]
    async fn isolation_reset_without_restore_is_not_run() {
        // Without a pristine DB: NOT-RUN, failed (not falsely green), without any request.
        let n = Arc::new(AtomicU64::new(7));
        let log = Arc::new(Mutex::new(Vec::new()));
        let (_, r) = run_with(
            counter_server("A", n.clone(), log.clone()),
            counter_server("B", n.clone(), log.clone()),
            "write/naming/x",
            RESET_YAML,
            true,
            test_opts(None, None),
        )
        .await;
        assert!(r.failed());
        assert!(r.steps.is_empty());
        let e = r.setup_error.unwrap();
        assert!(
            e.starts_with("NOT-RUN: isolation: reset requires a pristine DB"),
            "{e}"
        );
        // Live oracle without permission to restore (DIFFTEST_RESET=karat): the oracle side is rejected with its
        // reason.
        let mut opts = test_opts(None, None);
        let mut setup = reset_setup(&n, &log, Ok(()));
        setup.sides[0] = Err("live oracle, restore is not allowed".into());
        opts.reset = Some(setup);
        let (_, r) = run_with(
            counter_server("A", n.clone(), log.clone()),
            counter_server("B", n.clone(), log.clone()),
            "write/naming/x",
            RESET_YAML,
            false,
            opts,
        )
        .await;
        assert_eq!(
            r.setup_error.as_deref(),
            Some("NOT-RUN: isolation: reset in oracle: live oracle, restore is not allowed")
        );
        assert!(log.lock().unwrap().is_empty());
        assert_eq!(n.load(SeqCst), 7);
    }

    /// Review G1 B-5: a legacy shared scenario that inserts into a DocType with a counter is rejected before any
    /// request when `counter_refuse` contains it (live oracle without a restore); other scenarios still run.
    #[tokio::test]
    async fn counter_legacy_refused_without_oracle_restore() {
        let n = Arc::new(AtomicU64::new(7));
        let log = Arc::new(Mutex::new(Vec::new()));
        let mut opts = test_opts(None, None);
        opts.counter_refuse.insert("write/naming/x".to_owned());
        let (_, r) = run_with(
            counter_server("A", n.clone(), log.clone()),
            counter_server("B", n.clone(), log.clone()),
            "write/naming/x",
            SHARED_COUNTER_YAML,
            false,
            opts.clone(),
        )
        .await;
        assert!(r.failed());
        assert!(r.steps.is_empty());
        assert_eq!(
            r.setup_error.as_deref(),
            Some(
                "NOT-RUN: inserts into a DocType with a counter (M4-D21 d) on a live oracle that is not restored; \
                 requires DIFFTEST_RESTORE=all"
            )
        );
        assert!(log.lock().unwrap().is_empty());
        assert_eq!(n.load(SeqCst), 7);
        // Another scenario (different rel) still runs.
        let (_, r) = run_with(
            counter_server("A", n.clone(), log.clone()),
            counter_server("B", n.clone(), log.clone()),
            "write/naming/y",
            SHARED_COUNTER_YAML,
            false,
            opts,
        )
        .await;
        assert!(r.setup_error.is_none(), "{:?}", r.setup_error);
        assert!(!log.lock().unwrap().is_empty());
    }

    /// L7-04: values of `capture` with `secret` are collected per side for the full dbdiff and dropped when that side
    /// is reset.
    #[tokio::test]
    async fn secret_masks_accumulate_until_reset() {
        const SECRET_YAML: &str = r#"
name: write/harness/s
milestone: M3
steps:
  - name: a
    request: { method: POST, path: /api/resource/KT%20Series }
    expect_same: [status]
    capture:
      nm: { path: body.data.name, secret: NM }
"#;
        let n = Arc::new(AtomicU64::new(0));
        let log = Arc::new(Mutex::new(Vec::new()));
        let mut opts = test_opts(None, None);
        opts.reset = Some(reset_setup(&n, &log, Ok(())));
        let (mut r, rep) = run_with(
            counter_server("A", n.clone(), log.clone()),
            counter_server("B", n.clone(), log.clone()),
            "write/harness/s",
            SECRET_YAML,
            false,
            opts,
        )
        .await;
        assert!(rep.setup_error.is_none(), "{:?}", rep.setup_error);
        let m = r.secret_masks();
        assert_eq!(m[0], [("KT-0001".to_owned(), "<NM>".to_owned())]);
        assert_eq!(m[1], [("KT-0002".to_owned(), "<NM>".to_owned())]);
        // An `isolation: reset` scenario restores both DBs: the masks of earlier scenarios are dropped.
        let l = Loaded {
            path: PathBuf::from("scenarios/write/naming/x.yaml"),
            rel: "write/naming/x".into(),
            scenario: serde_yaml_ng::from_str(RESET_YAML).unwrap(),
            generated: false,
        };
        r.run(&l).await;
        assert!(r.secret_masks().iter().all(Vec::is_empty));
    }

    /// M5-D18 h item 1: a live oracle side without a window token is not reset and not flushed, and the scenario is
    /// `NOT-RUN` without any request; with the token of an active window the reset runs.
    #[tokio::test]
    async fn live_oracle_fence_reset_without_token_not_run() {
        let n = Arc::new(AtomicU64::new(5));
        let log = Arc::new(Mutex::new(Vec::new()));
        let mut opts = test_opts(None, None);
        let mut setup = reset_setup(&n, &log, Ok(()));
        if let Ok(side) = &mut setup.sides[0] {
            side.live_oracle = true;
        }
        opts.reset = Some(setup);
        let (_, r) = run_with(
            counter_server("A", n.clone(), log.clone()),
            counter_server("B", n.clone(), log.clone()),
            "write/naming/x",
            RESET_YAML,
            false,
            opts.clone(),
        )
        .await;
        let e = r.setup_error.clone().unwrap_or_default();
        assert!(e.contains("NOT-RUN") && e.contains("oracle window"), "{e}");
        assert!(r.failed());
        assert!(log.lock().unwrap().is_empty(), "{:?}", log.lock().unwrap());
        assert_eq!(n.load(SeqCst), 5);
        // A self-check (both sides are the live oracle) is also rejected, before the phase of side A.
        let (_, r) = run_with(
            counter_server("A", n.clone(), log.clone()),
            counter_server("B", n.clone(), log.clone()),
            "write/naming/x",
            RESET_YAML,
            true,
            opts.clone(),
        )
        .await;
        assert!(r.setup_error.unwrap_or_default().contains("NOT-RUN"));
        assert!(log.lock().unwrap().is_empty());
        // Inside a window: the reset of the live oracle side runs.
        opts.inside_window = || true;
        let (_, r) = run_with(
            counter_server("A", n.clone(), log.clone()),
            counter_server("B", n.clone(), log.clone()),
            "write/naming/x",
            RESET_YAML,
            false,
            opts,
        )
        .await;
        assert!(r.setup_error.is_none(), "{:?}", r.setup_error);
        assert_eq!(log.lock().unwrap()[..2], ["reset-db 0", "reset-cache 0"]);
    }

    /// Fake schema reader: DB of the side → difference against pristine.
    type SchemaFn = dyn Fn(&str) -> Result<SchemaReport, String> + Send + Sync;
    struct FakeSchema(Arc<SchemaFn>);

    impl SchemaDiffer for FakeSchema {
        fn delta<'a>(
            &'a self,
            _admin: &'a MySqlConnectOptions,
            pristine: &'a str,
            target: &'a str,
        ) -> BoxFuture<'a, Result<SchemaReport, String>> {
            let r = if pristine == "karat_m3s04_pristine" {
                (self.0)(target)
            } else {
                Err(format!("wrong pristine: {pristine}"))
            };
            Box::pin(async move { r })
        }
    }

    const DDL_YAML: &str = r#"
name: write/customize/x
milestone: M5
isolation: reset
ddl: true
steps:
  - name: a
    request: { method: POST, path: /api/resource/KT%20Series }
    expect_same: [status]
"#;

    fn schema_of(lines: &[&str]) -> Result<SchemaReport, String> {
        Ok(SchemaReport {
            lines: lines.iter().map(|l| (*l).to_owned()).collect(),
        })
    }

    /// docs/m5/plan.md stage S3: a `ddl: true` scenario gets the step `dbdiff (schema)`, which compares the schema
    /// differences of both sides against pristine; a reset scenario without `ddl` does not.
    #[tokio::test]
    async fn ddl_adds_schema_dbdiff_step() {
        let col = "column `tabKT Customize`.`x` only in B";
        let run = |schema: Arc<dyn SchemaDiffer>, yaml: &'static str, self_check: bool| async move {
            let n = Arc::new(AtomicU64::new(5));
            let log = Arc::new(Mutex::new(Vec::new()));
            let mut opts = test_opts(None, None);
            opts.reset = Some(reset_setup(&n, &log, Ok(())));
            opts.schema = schema;
            let (_, r) = run_with(
                counter_server("A", n.clone(), log.clone()),
                counter_server("B", n.clone(), log.clone()),
                "write/customize/x",
                yaml,
                self_check,
                opts,
            )
            .await;
            r
        };
        let same: Arc<dyn SchemaDiffer> =
            Arc::new(FakeSchema(Arc::new(move |_| schema_of(&[col]))));
        let r = run(same.clone(), DDL_YAML, false).await;
        assert!(r.setup_error.is_none(), "{:?}", r.setup_error);
        let last = r.steps.last().unwrap();
        assert_eq!(last.name, SCHEMA_STEP);
        assert_eq!(last.status, StepStatus::Pass, "{:?}", last.lines);
        // Self-check: both phases read the DB of side A.
        let seen = Arc::new(Mutex::new(Vec::new()));
        let s2 = seen.clone();
        let rec: Arc<dyn SchemaDiffer> = Arc::new(FakeSchema(Arc::new(move |db| {
            s2.lock().unwrap().push(db.to_owned());
            schema_of(&[col])
        })));
        let r = run(rec, DDL_YAML, true).await;
        assert_eq!(r.steps.last().unwrap().status, StepStatus::Pass);
        assert_eq!(
            *seen.lock().unwrap(),
            ["karat_m3s04_oracle", "karat_m3s04_oracle"]
        );
        // Side B without the column: fails with the line that is only on side A.
        let diff: Arc<dyn SchemaDiffer> = Arc::new(FakeSchema(Arc::new(move |db| {
            if db == "karat_m3s04" {
                schema_of(&[])
            } else {
                schema_of(&[col])
            }
        })));
        let r = run(diff, DDL_YAML, false).await;
        let last = r.steps.last().unwrap();
        assert_eq!(last.status, StepStatus::Fail);
        assert!(
            last.lines[0].contains("schema only in") && last.lines[0].contains(col),
            "{:?}",
            last.lines
        );
        // The reader fails: failed, not passed.
        let r = run(Arc::new(NoSchemaDiff), DDL_YAML, false).await;
        assert_eq!(r.steps.last().unwrap().status, StepStatus::Fail);
        // Reset without ddl: no schema step.
        let r = run(same, RESET_YAML, false).await;
        assert!(r.steps.iter().all(|s| s.name != SCHEMA_STEP));
    }

    /// DB integration test of `DdlSnapshot` + `SchemaDumpDiff` (`ddl: true` scenario): temporary DBs `<db>_s3p`
    /// (pristine) and `<db>_s3t` (side) on the server of the test site, with `ALTER TABLE ADD COLUMN`, inserts, and a
    /// new DocType table between `begin` and `finish`. The "before" content comes from pristine, a table that is
    /// created only has `added` rows, and the schema difference names the new column and table. Needs
    /// `KARAT_TEST_SITES` (the pattern of `tests/dbdiff_db.rs`; admin `KARAT_TEST_ADMIN_DB`, default the oracle's
    /// root); skipped without it.
    #[tokio::test]
    async fn ddl_snapshot_and_schema_against_real_db() {
        let Some(sites) = std::env::var_os("KARAT_TEST_SITES") else {
            eprintln!("skipped: KARAT_TEST_SITES is not set");
            return;
        };
        let site = db::options_from_site(std::path::Path::new(&sites), "karat.localhost").unwrap();
        let base = db::database_name(&site).unwrap();
        let admin = match std::env::var("KARAT_TEST_ADMIN_DB") {
            Ok(url) => db::options_from_url(&url).unwrap(),
            Err(_) => db::options_from_url(&format!(
                "mysql://root:karat-oracle@{}:{}",
                site.get_host(),
                site.get_port()
            ))
            .unwrap(),
        };
        let (p, t) = (format!("{base}_s3p"), format!("{base}_s3t"));
        let mut c = db::connect(&admin).await.unwrap();
        for d in [&p, &t] {
            sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
                "DROP DATABASE IF EXISTS `{d}`; CREATE DATABASE `{d}`; \
                 CREATE TABLE `{d}`.`tabKT Customize` (name varchar(140) PRIMARY KEY, title varchar(140)) ENGINE=InnoDB; \
                 CREATE TABLE `{d}`.`tabNote` (name varchar(140) PRIMARY KEY) ENGINE=InnoDB; \
                 INSERT INTO `{d}`.`tabKT Customize` VALUES ('a', 'A'); INSERT INTO `{d}`.`tabNote` VALUES ('n1')"
            )))
            .execute(&mut c)
            .await
            .unwrap();
        }
        let topts = admin.clone().database(&t);
        let popts = admin.clone().database(&p);
        let snap = DdlSnapshot::begin(&topts, &popts).await.unwrap();
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
            "ALTER TABLE `{t}`.`tabKT Customize` ADD COLUMN custom_x int NOT NULL DEFAULT 0; \
             INSERT INTO `{t}`.`tabKT Customize` VALUES ('b', 'B', 7); INSERT INTO `{t}`.`tabNote` VALUES ('n2'); \
             CREATE TABLE `{t}`.`tabKT6 Baru` (name varchar(140) PRIMARY KEY) ENGINE=InnoDB; \
             INSERT INTO `{t}`.`tabKT6 Baru` VALUES ('k1'), ('k2'); \
             CREATE TABLE `{t}`.`tabKT6 Kosong` (name varchar(140) PRIMARY KEY) ENGINE=InnoDB; \
             CREATE SEQUENCE `{t}`.`kt6_baru_id_seq` CACHE 0 ENGINE=InnoDB"
        )))
        .execute(&mut c)
        .await
        .unwrap();
        let schema = SchemaDumpDiff.delta(&admin, &p, &t).await.unwrap();
        let mut after = db::connect(&topts).await.unwrap();
        let delta = snap.finish(&mut after).await;
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
            "DROP DATABASE IF EXISTS `{p}`; DROP DATABASE IF EXISTS `{t}`"
        )))
        .execute(&mut c)
        .await
        .unwrap();
        let delta = delta.unwrap();
        for want in [
            "custom_x",
            "tabKT6 Baru",
            "tabKT6 Kosong",
            "kt6_baru_id_seq",
        ] {
            assert!(
                schema.lines.iter().any(|l| l.contains(want)),
                "{want}: {schema:?}"
            );
        }
        // Table with DDL: all rows change shape (new column), before from pristine (1 row), after 2 rows.
        let kt = &delta.tables["tabKT Customize"];
        assert_eq!((kt.removed.len(), kt.added.len()), (1, 2), "{kt:?}");
        // Table without DDL: only the new row.
        let note = &delta.tables["tabNote"];
        assert_eq!((note.removed.len(), note.added.len()), (0, 1), "{note:?}");
        // Table that is created: no "before" content; one without rows is still recorded as created.
        let born = &delta.tables["tabKT6 Baru"];
        assert_eq!((born.removed.len(), born.added.len()), (0, 2), "{born:?}");
        assert_eq!(
            delta.lifecycle.iter().collect::<Vec<_>>(),
            [
                "new kt6_baru_id_seq",
                "new tabKT6 Baru",
                "new tabKT6 Kosong"
            ]
        );
    }

    /// K-M5-45 (d) and C-M5-2 #1 (review G4 E4): a table that is ALTERed and then goes back to the pristine schema (ADD
    /// and then DROP COLUMN with `ALGORITHM=COPY`, the pattern of `write/customize/unique_orphan` without the last
    /// step) is not in the schema difference, and a consistent snapshot over it answers ERROR 1412 or the current
    /// content without an error. "Before" is still correct, both for a table that equals pristine at `begin` and for
    /// one that already differs (written by the setup login). Temporary DBs `<db>_k45p`/`<db>_k45t`; needs
    /// `KARAT_TEST_SITES`, skipped without it.
    #[tokio::test]
    async fn ddl_snapshot_tables_return_to_pristine_schema() {
        let Some(sites) = std::env::var_os("KARAT_TEST_SITES") else {
            eprintln!("skipped: KARAT_TEST_SITES is not set");
            return;
        };
        let site = db::options_from_site(std::path::Path::new(&sites), "karat.localhost").unwrap();
        let base = db::database_name(&site).unwrap();
        let admin = match std::env::var("KARAT_TEST_ADMIN_DB") {
            Ok(url) => db::options_from_url(&url).unwrap(),
            Err(_) => db::options_from_url(&format!(
                "mysql://root:karat-oracle@{}:{}",
                site.get_host(),
                site.get_port()
            ))
            .unwrap(),
        };
        let (p, t) = (format!("{base}_k45p"), format!("{base}_k45t"));
        let exec = |sql: String| sqlx::raw_sql(sqlx::AssertSqlSafe(sql));
        let setup = format!(
            "DROP DATABASE IF EXISTS `{p}`; DROP DATABASE IF EXISTS `{t}`; CREATE DATABASE `{p}`; CREATE DATABASE `{t}`; \
             CREATE TABLE `{p}`.`tabKT Customize` (name varchar(140) PRIMARY KEY, title varchar(140)) ENGINE=InnoDB; \
             CREATE TABLE `{p}`.`tabNote` (name varchar(140) PRIMARY KEY) ENGINE=InnoDB; \
             INSERT INTO `{p}`.`tabKT Customize` VALUES ('a', 'A'); INSERT INTO `{p}`.`tabNote` VALUES ('n1'); \
             CREATE TABLE `{t}`.`tabKT Customize` LIKE `{p}`.`tabKT Customize`; CREATE TABLE `{t}`.`tabNote` LIKE `{p}`.`tabNote`; \
             INSERT INTO `{t}`.`tabKT Customize` SELECT * FROM `{p}`.`tabKT Customize`; \
             INSERT INTO `{t}`.`tabNote` SELECT * FROM `{p}`.`tabNote`"
        );
        // ADD and then DROP COLUMN between `begin` and `finish`: final schema = pristine. `ALGORITHM=COPY` rebuilds the
        // table, `INSTANT` does not.
        let alter_back = |alg: &str| {
            format!(
                "ALTER TABLE `{t}`.`tabKT Customize` ADD COLUMN custom_x int NOT NULL DEFAULT 0, ALGORITHM={alg}; \
                 INSERT INTO `{t}`.`tabKT Customize` (name, title) VALUES ('b', 'B'); \
                 ALTER TABLE `{t}`.`tabKT Customize` DROP COLUMN custom_x, ALGORITHM={alg}; \
                 INSERT INTO `{t}`.`tabNote` VALUES ('n2')"
            )
        };
        let topts = admin.clone().database(&t);
        let run = |extra_before: Option<String>, alter: String| {
            let (admin, topts, p, t, setup) = (
                admin.clone(),
                topts.clone(),
                p.clone(),
                t.clone(),
                setup.clone(),
            );
            async move {
                let mut c = db::connect(&admin).await.unwrap();
                exec(setup).execute(&mut c).await.unwrap();
                if let Some(sql) = extra_before {
                    exec(sql).execute(&mut c).await.unwrap();
                }
                let popts = admin.clone().database(&p);
                let snap = DdlSnapshot::begin(&topts, &popts).await.unwrap();
                exec(alter).execute(&mut c).await.unwrap();
                let schema = SchemaDumpDiff.delta(&admin, &p, &t).await.unwrap();
                let mut after = db::connect(&topts).await.unwrap();
                (schema, snap.finish(&mut after).await)
            }
        };
        let mut results = Vec::new();
        for _ in 0..3 {
            results.push(run(None, alter_back("COPY")).await);
        }
        // tabNote differs from pristine at `begin` (n0 is in "before").
        let (_, note_snap) = run(
            Some(format!("INSERT INTO `{t}`.`tabNote` VALUES ('n0')")),
            alter_back("COPY"),
        )
        .await;
        // tabKT Customize differs from pristine at `begin` and is then rebuilt: "before" contains `z`, not the pristine
        // content (two `added` rows) or the current content (zero rows).
        let mut kt_dirty = Vec::new();
        for alg in ["INSTANT", "COPY", "COPY", "COPY"] {
            let dirty = format!("INSERT INTO `{t}`.`tabKT Customize` VALUES ('z', 'Z')");
            kt_dirty.push(run(Some(dirty), alter_back(alg)).await.1);
        }
        let mut c = db::connect(&admin).await.unwrap();
        exec(format!(
            "DROP DATABASE IF EXISTS `{p}`; DROP DATABASE IF EXISTS `{t}`"
        ))
        .execute(&mut c)
        .await
        .unwrap();
        for (schema, delta) in results {
            assert!(schema.lines.is_empty(), "{schema:?}");
            let delta = delta.unwrap();
            for table in ["tabKT Customize", "tabNote"] {
                let d = &delta.tables[table];
                assert_eq!((d.removed.len(), d.added.len()), (0, 1), "{table}: {d:?}");
            }
        }
        let delta = note_snap.unwrap();
        for table in ["tabKT Customize", "tabNote"] {
            let d = &delta.tables[table];
            assert_eq!((d.removed.len(), d.added.len()), (0, 1), "{table}: {d:?}");
        }
        for delta in kt_dirty {
            let kt = &delta.unwrap().tables["tabKT Customize"];
            assert_eq!((kt.removed.len(), kt.added.len()), (0, 1), "{kt:?}");
        }
    }

    #[test]
    fn live_oracle_fence_recognizes_compose_project() {
        let side = |flush: CacheFlush, files: Option<FilesReset>, live: bool| ResetSide {
            db: "karat_m5s03_oe".into(),
            flush,
            files,
            live_oracle: live,
        };
        let fake: FakeReset = Arc::new(|_| Ok(()));
        // A cache flusher through the oracle's compose project = live oracle even when `live_oracle` is false.
        let compose = side(
            CacheFlush::OracleCompose("karat-oracle".into()),
            None,
            false,
        );
        assert!(
            live_oracle_fence(&compose, false)
                .unwrap_err()
                .starts_with("NOT-RUN")
        );
        assert!(live_oracle_fence(&compose, true).is_ok());
        let files = side(
            CacheFlush::Fake(fake.clone()),
            Some(FilesReset::Oracle {
                project: "lain".into(),
                host: "oracle.localhost".into(),
                tar: "f.tar".into(),
            }),
            false,
        );
        assert!(live_oracle_fence(&files, false).is_err());
        // OE and Karat: the guard does not apply.
        let oe = side(
            CacheFlush::OeRedis("127.0.0.1:19803".into()),
            Some(FilesReset::Local {
                site_dir: "/tmp/oe".into(),
                tar: "f.tar".into(),
            }),
            false,
        );
        assert!(live_oracle_fence(&oe, false).is_ok());
        assert!(
            live_oracle_fence(&side(CacheFlush::Fake(fake.clone()), None, true), false).is_err()
        );
        // A DB without the prefix `karat_` = the site DB of a live oracle (`fsrestore::is_live_oracle_db`, S2).
        let mut live_db = side(CacheFlush::Fake(fake), None, false);
        live_db.db = "_3e181f3821d6dfc2".into();
        assert!(live_oracle_fence(&live_db, false).is_err());
        assert!(live_oracle_fence(&live_db, true).is_ok());
    }

    #[tokio::test]
    async fn isolation_reset_resets_both_sides_before_login() {
        let n = Arc::new(AtomicU64::new(5));
        let log = Arc::new(Mutex::new(Vec::new()));
        let mut opts = test_opts(None, None);
        opts.reset = Some(reset_setup(&n, &log, Ok(())));
        // The order across sides, A and then B (interleaved shared counter), is only certain in the in-order path; O4
        // is tested in `o4_reset_first_then_order_per_side` and tests/runner_o4.rs.
        opts.serial_sides = true;
        let (_, r) = run_with(
            counter_server("A", n.clone(), log.clone()),
            counter_server("B", n.clone(), log.clone()),
            "write/naming/x",
            RESET_YAML,
            false,
            opts,
        )
        .await;
        assert!(r.setup_error.is_none(), "{:?}", r.setup_error);
        // Both sides are reset before the first request; the shared counter of the test server is then interleaved.
        let log = log.lock().unwrap().clone();
        assert_eq!(
            log[..4],
            ["reset-db 0", "reset-cache 0", "reset-db 1", "reset-cache 1"]
        );
        assert_eq!(log[4..], ["A POST 1", "B POST 2", "A POST 3", "B POST 4"]);
        assert_eq!(statuses(&r), [StepStatus::Fail, StepStatus::Fail]);
    }

    /// O4 (S3b): the resets of both sides finish before the first request; after that the request order per side is
    /// fixed (A1 before A2, B1 before B2), while the order across sides is free (the test server's shared counter is no
    /// longer certain to be interleaved).
    #[tokio::test]
    async fn o4_reset_first_then_order_per_side() {
        let n = Arc::new(AtomicU64::new(5));
        let log = Arc::new(Mutex::new(Vec::new()));
        let mut opts = test_opts(None, None);
        opts.reset = Some(reset_setup(&n, &log, Ok(())));
        let (runner, r) = run_with(
            counter_server("A", n.clone(), log.clone()),
            counter_server("B", n.clone(), log.clone()),
            "write/naming/x",
            RESET_YAML,
            false,
            opts,
        )
        .await;
        assert!(r.setup_error.is_none(), "{:?}", r.setup_error);
        assert_eq!(runner.sides_mode(), SidesMode::Concurrent);
        assert_eq!(runner.harness_stats().concurrent_steps, 2);
        assert_eq!(runner.harness_stats().reset_count, 2);
        let log = log.lock().unwrap().clone();
        let mut resets = log[..4].to_vec();
        resets.sort();
        assert_eq!(
            resets,
            ["reset-cache 0", "reset-cache 1", "reset-db 0", "reset-db 1"]
        );
        for side in ["A", "B"] {
            let seen: Vec<&String> = log[4..].iter().filter(|l| l.starts_with(side)).collect();
            assert_eq!(seen.len(), 2, "{log:?}");
        }
        assert_eq!(log.len(), 8, "{log:?}");
    }

    /// Report key for comparing the O4 mode with the in-order mode: setup errors and, per step, the name, status, HTTP,
    /// and lines.
    fn report_key(r: &ScenarioReport) -> Vec<String> {
        let mut out = vec![format!("setup {:?}", r.setup_error)];
        for s in &r.steps {
            out.push(format!(
                "{} {:?} {:?} {:?}",
                s.name, s.status, s.http, s.lines
            ));
        }
        out
    }

    /// O4 (S3b, docs/m5/ci.md 7.5 "korpus replay"): a corpus of scenarios against deterministic fake servers (without
    /// state shared across sides) gives identical reports in concurrent and in-order mode, including steps that pass,
    /// fail, `deviation`, `ignore`, `unordered`, chained captures, `HEAD`, and shape errors.
    #[tokio::test]
    async fn o4_corpus_identical_concurrent_and_sequential() {
        use StepStatus::{Deviation as D, Fail as F, Pass as P};
        let corpus: Vec<(Respond, Respond, &str, Vec<StepStatus>)> = vec![
            (
                echo(),
                echo(),
                r#"
name: read/o4/echo
as: Guest
steps:
  - name: a
    request: { method: GET, path: "/api/method/ping", query: { u: "${uniq}" } }
    capture: { t: body.target }
    expect_same: [status, body]
  - name: b
    request: { method: GET, path: "/api/method/x", query: { prev: "${t}" } }
    expect_same: [status, body]
"#,
                vec![P, P],
            ),
            (
                fixed(200, r#"{"message":{"a":1,"b":[3,1,2]}}"#, &[]),
                fixed(200, r#"{"message":{"a":2,"b":[1,2,3]}}"#, &[]),
                r#"
name: read/o4/beda
as: Guest
steps:
  - name: differs
    request: { method: GET, path: /api/method/x }
    expect_same: [status, body]
  - name: order
    request: { method: GET, path: /api/method/x }
    unordered: [body.message.b]
    expect_same: [body.message.b]
  - name: ignore
    request: { method: GET, path: /api/method/x }
    ignore: [{ path: body.message.a, deviation: DEV-1 }]
    expect_same: [body.message.a]
"#,
                vec![F, P, P],
            ),
            (
                fixed(
                    417,
                    r#"{"exc_type":"ValidationError","_server_messages":"[\"a\"]"}"#,
                    &[],
                ),
                fixed(
                    417,
                    r#"{"exc_type":"ValidationError","_server_messages":"[\"b\"]"}"#,
                    &[],
                ),
                r#"
name: read/o4/dev
as: Guest
steps:
  - name: dev
    request: { method: GET, path: /api/method/x }
    deviation: DEV-1
    expect_same: [status, body]
  - name: head
    request: { method: HEAD, path: /api/method/x }
    expect_same: [status]
"#,
                vec![D, P],
            ),
        ];
        for (a, b, yaml, want) in corpus {
            let mut keys = Vec::new();
            for serial in [false, true] {
                let mut opts = test_opts(None, None);
                opts.serial_sides = serial;
                let (runner, r) =
                    run_with(a.clone(), b.clone(), "read/o4/x", yaml, false, opts).await;
                assert_eq!(
                    runner.harness_stats().concurrent_steps,
                    if serial { 0 } else { r.steps.len() as u64 },
                    "{yaml}"
                );
                assert_eq!(statuses(&r), want, "serial={serial} {yaml}: {:#?}", r.steps);
                keys.push(report_key(&r));
            }
            assert_eq!(keys[0], keys[1], "{yaml}");
        }
    }

    /// O4 (S3b): a self-check stays in order even when `serial_sides` is false (one oracle serves both sides).
    #[tokio::test]
    async fn o4_self_check_stays_sequential() {
        let (runner, r) = run_with(
            echo(),
            echo(),
            "read/o4/x",
            "name: read/o4/x\nas: Guest\nsteps:\n  - name: a\n    request: { method: GET, path: /api/method/x }\n    expect_same: [status, body]\n",
            true,
            test_opts(None, None),
        )
        .await;
        assert_eq!(runner.sides_mode(), SidesMode::SelfCheck);
        assert!(!runner.concurrent_sides());
        assert_eq!(runner.harness_stats().concurrent_steps, 0);
        assert_eq!(statuses(&r), [StepStatus::Pass]);
    }

    /// G2: a reset waits for the oracle job queue up to `reset_jobs_settle`, not the dbdiff limit `jobs_settle`. A
    /// queue that only becomes idle after the dbdiff limit still gives a valid reset; a queue that never becomes idle
    /// still fails.
    #[tokio::test]
    async fn isolation_reset_waits_reset_jobs_settle() {
        let n = Arc::new(AtomicU64::new(5));
        let log = Arc::new(Mutex::new(Vec::new()));
        // The first four readings still show a job (±800 ms with a pause of 200 ms), after that idle.
        let calls = Arc::new(AtomicU64::new(0));
        let c = calls.clone();
        let jobs: FakeJobs = Arc::new(move || Ok(u64::from(c.fetch_add(1, SeqCst) < 4)));
        let mut opts = test_opts(None, Some(jobs));
        opts.reset = Some(reset_setup(&n, &log, Ok(())));
        opts.reset_jobs_settle = Duration::from_secs(10);
        let (_, r) = run_with(
            counter_server("A", n.clone(), log.clone()),
            counter_server("B", n.clone(), log.clone()),
            "write/naming/x",
            RESET_YAML,
            false,
            opts,
        )
        .await;
        assert!(r.setup_error.is_none(), "{:?}", r.setup_error);
        assert_eq!(log.lock().unwrap()[0], "reset-db 0");
        // The reset limit equals the dbdiff limit of the test (200 ms): the same queue fails before the reset.
        let log2 = Arc::new(Mutex::new(Vec::new()));
        let calls = Arc::new(AtomicU64::new(0));
        let c = calls.clone();
        let jobs: FakeJobs = Arc::new(move || Ok(u64::from(c.fetch_add(1, SeqCst) < 4)));
        let mut opts = test_opts(None, Some(jobs));
        opts.reset = Some(reset_setup(&n, &log2, Ok(())));
        let (_, r) = run_with(
            counter_server("A", n.clone(), log2.clone()),
            counter_server("B", n.clone(), log2.clone()),
            "write/naming/x",
            RESET_YAML,
            false,
            opts,
        )
        .await;
        let e = r.setup_error.unwrap_or_default();
        assert!(
            e.contains("not idle when the timeout expired (1 jobs)"),
            "{e}"
        );
        assert!(log2.lock().unwrap().is_empty());
    }

    const SEED_YAML: &str = r#"
name: write/naming/x
milestone: M6
isolation: reset
oracle: oe
seed:
  - { table: tabServer Script, values: { name: s1 } }
steps:
  - name: a
    request: { method: POST, path: /api/resource/KT%20Series }
    expect_same: [status]
"#;

    /// K-M6-13 item 3: reset the DB, plant, flush the cache, then the first request; on both sides, also in the
    /// concurrent path (O4) and in both phases of a self-check.
    #[tokio::test]
    async fn seed_planted_after_reset_and_before_cache() {
        for (self_check, serial) in [(false, true), (false, false), (true, true)] {
            let n = Arc::new(AtomicU64::new(5));
            let log = Arc::new(Mutex::new(Vec::new()));
            let mut opts = test_opts(None, None);
            opts.reset = Some(reset_setup(&n, &log, Ok(())));
            opts.serial_sides = serial;
            let (mut runner, r) = run_with(
                counter_server("A", n.clone(), log.clone()),
                counter_server("B", n.clone(), log.clone()),
                "write/naming/x",
                SEED_YAML,
                self_check,
                opts,
            )
            .await;
            assert!(r.setup_error.is_none(), "{:?}", r.setup_error);
            let got = log.lock().unwrap().clone();
            let side = |i: usize| {
                [
                    format!("reset-db {i}"),
                    format!("plant {i} [\"s1\"]"),
                    format!("reset-cache {i}"),
                ]
            };
            if self_check {
                assert_eq!(got[..3], side(0));
                assert!(got[3].starts_with("A POST"), "{got:?}");
                assert_eq!(got[4..7], side(0));
                assert!(got[7].starts_with("B POST"), "{got:?}");
            } else {
                for i in 0..2 {
                    let mine: Vec<_> = got[..6]
                        .iter()
                        .filter(|l| l.contains(&format!(" {i}")))
                        .cloned()
                        .collect();
                    assert_eq!(mine, side(i), "{got:?}");
                }
                assert!(got[6].contains(" POST "), "{got:?}");
            }

            // Item 4: before a restore, a `shared` scenario is rejected without a request; after it, the scenario runs.
            let shared = Loaded {
                path: PathBuf::from("scenarios/read/x.yaml"),
                rel: "read/x".into(),
                scenario: serde_yaml_ng::from_str(
                    "name: read/x\nsteps:\n  - name: a\n    request: { method: GET, path: /x }\n    expect_same: [status]\n",
                )
                .unwrap(),
                generated: false,
            };
            let before = log.lock().unwrap().len();
            let r = runner.run(&shared).await;
            assert_eq!(
                r.setup_error.as_deref(),
                Some(
                    "NOT-RUN: `seed:` rows of scenario write/naming/x are not restored yet (K-M6-13)"
                )
            );
            assert_eq!(log.lock().unwrap().len(), before);
            runner.isolate_reset().await.unwrap();
            assert!(
                log.lock().unwrap()[before..]
                    .iter()
                    .all(|l| l.starts_with("reset-")),
                "restore does not plant: {:?}",
                log.lock().unwrap()
            );
            let r = runner.run(&shared).await;
            assert!(r.setup_error.is_none(), "{:?}", r.setup_error);
        }
    }

    /// The previous run was killed: leftover rows in `SEED_TABLES` trigger a restore before the first scenario, or the
    /// run is rejected when no reset is available. A live oracle is not read; a DB that cannot be read is reported.
    #[tokio::test]
    async fn previous_run_seed_leftovers_restored_or_rejected() {
        // Per case: the side that contains leftovers, side A is the live oracle, self-check, reset available.
        let run = async |dirty: Vec<usize>, live: bool, self_check: bool, reset: bool| {
            let n = Arc::new(AtomicU64::new(0));
            let log = Arc::new(Mutex::new(Vec::new()));
            let read = Arc::new(Mutex::new(Vec::new()));
            let mut opts = test_opts(None, None);
            if reset {
                opts.reset = Some(reset_setup(&n, &log, Ok(())));
            }
            opts.serial_sides = true;
            let seen = read.clone();
            opts.db = DbSource::Fake(Arc::new(move |i, table, _| {
                seen.lock().unwrap().push(format!("{i} {table}"));
                Ok(if dirty.contains(&i) {
                    vec![drow(&[("name", Some("s1"))])]
                } else {
                    Vec::new()
                })
            }));
            let cfg = Config {
                a: Target::new("oracle", "http://127.0.0.1:1", "a").unwrap(),
                b: Target::new("karat", "http://127.0.0.1:1", "b").unwrap(),
                a_db: Some(MySqlConnectOptions::new()),
                b_db: Some(MySqlConnectOptions::new()),
                dump_dir: None,
                run_id: "1".into(),
                timeout: Duration::from_secs(1),
                self_check,
            };
            let r = Runner::with_options(cfg, opts)
                .restore_seed_leftovers(live)
                .await;
            let (log, read) = (log.lock().unwrap().clone(), read.lock().unwrap().clone());
            (r, log, read)
        };
        let both = ["reset-db 0", "reset-cache 0", "reset-db 1", "reset-cache 1"];

        let (r, log, read) = run(vec![], false, false, true).await;
        assert_eq!((r, log.len()), (Ok(Vec::new()), 0));
        assert_eq!(read, ["0 tabServer Script", "1 tabServer Script"]);

        for dirty in [vec![0], vec![1], vec![0, 1]] {
            let (r, log, _) = run(dirty.clone(), false, false, true).await;
            let notes = r.unwrap();
            assert!(
                notes.len() == 1 && notes[0].contains("tabServer Script: s1"),
                "{notes:?}"
            );
            assert_eq!(log, both, "{dirty:?}");
            let (r, log, _) = run(dirty, false, false, false).await;
            let e = r.unwrap_err();
            assert!(
                e.starts_with("NOT-RUN") && e.contains("DIFFTEST_RESET=all"),
                "{e}"
            );
            assert!(log.is_empty());
        }
        let (r, log, read) = run(vec![0], false, true, true).await;
        assert_eq!((r.unwrap().len(), read.len()), (1, 1));
        assert_eq!(log, both[..2]);
        // A live oracle is not read, let alone restored.
        let (r, log, read) = run(vec![0], true, false, true).await;
        assert_eq!((r, log.len()), (Ok(Vec::new()), 0));
        assert_eq!(read, ["1 tabServer Script"]);
    }

    /// K-M6-13 item 1: the runner rejects again before writing: a live oracle side (also inside an oracle window), and
    /// a scenario that got through without `--check`. A failed planting fails the scenario before the first request.
    #[tokio::test]
    async fn seed_rejected_by_runner_before_writing() {
        let run_seed = async |yaml: &str, self_check: bool, edit: &dyn Fn(&mut ResetSetup)| {
            let n = Arc::new(AtomicU64::new(5));
            let log = Arc::new(Mutex::new(Vec::new()));
            let mut opts = test_opts(None, None);
            let mut setup = reset_setup(&n, &log, Ok(()));
            edit(&mut setup);
            opts.reset = Some(setup);
            opts.inside_window = || true;
            let (_, r) = run_with(
                counter_server("A", n.clone(), log.clone()),
                counter_server("B", n.clone(), log.clone()),
                "write/naming/x",
                yaml,
                self_check,
                opts,
            )
            .await;
            let log = log.lock().unwrap().clone();
            (r, log)
        };
        type Edit = fn(&mut ResetSide);
        let live: [Edit; 3] = [
            |s| s.live_oracle = true,
            // A project that does not exist: without the guard, this test must not touch the Redis of a live oracle.
            |s| s.flush = CacheFlush::OracleCompose("karat-m6s03-tidak-ada".into()),
            |s| s.db = "bukan_karat_s03".into(),
        ];
        for (k, f) in live.into_iter().enumerate() {
            for self_check in [false, true] {
                let (r, log) = run_seed(SEED_YAML, self_check, &|s| {
                    f(s.sides[0].as_mut().unwrap());
                })
                .await;
                let e = r.setup_error.clone().unwrap_or_default();
                assert!(
                    e.starts_with("NOT-RUN: seed: DB") && e.contains("belongs to the live oracle"),
                    "{k} {self_check}: {e}"
                );
                assert!(r.failed() && log.is_empty(), "{k} {self_check}: {log:?}");
            }
        }
        for (from, to, want) in [
            ("oracle: oe\n", "", "requires `oracle: oe`"),
            ("isolation: reset\n", "", "requires `isolation: reset`"),
            ("tabServer Script", "tabUser", "table outside SEED_TABLES"),
        ] {
            let (r, log) = run_seed(&SEED_YAML.replace(from, to), false, &|_| {}).await;
            let e = r.setup_error.clone().unwrap_or_default();
            assert!(e.starts_with("NOT-RUN: seed: ") && e.contains(want), "{e}");
            assert!(log.is_empty(), "{log:?}");
        }
        let (r, log) = run_seed(SEED_YAML, false, &|s| {
            let ResetDb::Fake(_, plant) = &mut s.admin else {
                panic!("fake admin");
            };
            *plant = Arc::new(|_, _| Err("unknown columns: x".to_owned()));
        })
        .await;
        let e = r.setup_error.clone().unwrap_or_default();
        assert!(e.contains("unknown columns: x"), "{e}");
        assert!(
            r.failed() && !log.iter().any(|l| l.contains("POST")),
            "{log:?}"
        );
    }

    #[tokio::test]
    async fn isolation_reset_self_check_runs_sides_sequentially() {
        // Self-check: reset, all steps of side A, reset, all steps of side B, then compare the recordings.
        // The counter is reset between the phases, so both sides see KT-0001, KT-0002 (passes).
        let n = Arc::new(AtomicU64::new(5));
        let log = Arc::new(Mutex::new(Vec::new()));
        let mut opts = test_opts(None, None);
        opts.reset = Some(reset_setup(&n, &log, Err("not used by self-check")));
        let l = log.clone();
        opts.web = WebProbe::Fake(Arc::new(move || {
            l.lock().unwrap().push("web done".to_owned());
            Ok(Vec::new())
        }));
        let (runner, r) = run_with(
            counter_server("A", n.clone(), log.clone()),
            counter_server("B", n.clone(), log.clone()),
            "write/naming/x",
            RESET_YAML,
            true,
            opts,
        )
        .await;
        assert!(r.setup_error.is_none(), "{:?}", r.setup_error);
        assert_eq!(
            statuses(&r),
            [StepStatus::Pass, StepStatus::Pass],
            "{:?}",
            r.steps
        );
        // K-M6-139: the recording of each side also waits for the oracle's work before each step that can write.
        assert_eq!(runner.harness_stats().step_settle_count, 4);
        let mut log = std::mem::take(&mut *log.lock().unwrap());
        for (k, l) in log.iter().enumerate().filter(|(_, l)| l.contains("POST")) {
            assert!(k > 0 && log[k - 1] == "web done", "{l}: {log:?}");
        }
        log.retain(|l| l != "web done");
        assert_eq!(
            log,
            [
                "reset-db 0",
                "reset-cache 0",
                "A POST 1",
                "A POST 2",
                "reset-db 0",
                "reset-cache 0",
                "B POST 1",
                "B POST 2",
            ]
        );
    }

    /// Fake email `(recipient, message)`; `HOST` and `DATE` in the message are replaced with those of its sender.
    type Mail = (String, String);

    fn mail(to: &str, headers: &str, text: &str) -> Mail {
        let date = "Date: DATE\r\nMessage-Id: <1@HOST>\r\n";
        let site = "X-Frappe-Site: http://HOST:8020\r\n";
        let data = format!("Subject: Uji\r\n{headers}{date}{site}\r\n{text}\r\n");
        (to.to_owned(), data)
    }

    /// `email.utils.formatdate()` around now, different for every host.
    fn mail_date(host: &str) -> String {
        let shift = time::Duration::seconds(host.len() as i64);
        let t = time::OffsetDateTime::now_utc() - shift;
        let (day, month) = (t.weekday().to_string(), t.month().to_string());
        let clock = format!("{:02}:{:02}:{:02}", t.hour(), t.minute(), t.second());
        let date = format!("{:02} {} {}", t.day(), &month[..3], t.year());
        format!("{}, {date} {clock} -0000", &day[..3])
    }

    fn append_mails(log: &std::path::Path, host: &str, mails: &[Mail]) {
        use std::io::Write as _;
        let mut file = std::fs::OpenOptions::new();
        let mut file = file.create(true).append(true).open(log).unwrap();
        for (to, data) in mails {
            let record = crate::smtp_sink::Record::Mail {
                peer: "p".into(),
                user: None,
                from: "a@contoh.id".into(),
                params: vec![format!("SIZE={}", data.len() + host.len())],
                rcpt: vec![to.clone()],
                data: data.replace("HOST", host).replace("DATE", &mail_date(host)),
            };
            let line = serde_json::to_string(&record).unwrap();
            file.write_all(format!("{line}\n").as_bytes()).unwrap();
        }
    }

    /// Runs `yaml` against two fake servers that send the `mails` of their side on every `/send`. `late` = the side
    /// whose job queue sends one email after `/queue` is answered.
    async fn run_mail(
        name: &str,
        mails: [Vec<Mail>; 2],
        late: Option<usize>,
        self_check: bool,
        yaml: &str,
    ) -> ScenarioReport {
        let log = std::env::temp_dir().join(format!("karat-mail-{}-{name}", std::process::id()));
        let hosts = if self_check {
            ["oracle.localhost"; 2]
        } else {
            ["oracle.localhost", "karat.localhost"]
        };
        // 0 = no job yet; goes up by one per queue reading after `/queue`.
        let queue = Arc::new(AtomicU64::new(0));
        let mut servers = Vec::new();
        for (host, mails) in hosts.into_iter().zip(mails) {
            let (log, queue) = (log.clone(), queue.clone());
            let respond: Respond = Arc::new(move |_: &str, target: &str| {
                match target {
                    "/send" => append_mails(&log, host, &mails),
                    "/queue" => queue.store(1, SeqCst),
                    _ => {}
                }
                (200, vec![], "{}".into())
            });
            servers.push(fake_server(respond).await);
        }
        let mut opts = test_opts(None, None);
        opts.smtp_log = Some(log.clone());
        opts.jobs_settle = Duration::from_secs(5);
        opts.reset_jobs_settle = Duration::from_secs(5);
        let resets = Arc::new(Mutex::new(Vec::new()));
        opts.reset = Some(reset_setup(&Arc::new(AtomicU64::new(0)), &resets, Ok(())));
        if let Some(side) = late {
            let (log, host) = (log.clone(), hosts[side]);
            let jobs: FakeJobs = Arc::new(move || {
                let reads = queue.load(SeqCst);
                if reads == 0 || reads > 3 {
                    return Ok(0);
                }
                queue.store(reads + 1, SeqCst);
                if reads == 3 {
                    append_mails(&log, host, &[mail("telat@contoh.id", "", "isi")]);
                }
                Ok(1)
            });
            if side == 0 {
                opts.jobs = JobsProbe::Fake(jobs);
            } else {
                opts.karat_jobs = Arc::new(FakeKaratJobs(jobs));
            }
        }
        let cfg = Config {
            a: Target::new("oracle", &servers[0], hosts[0]).unwrap(),
            b: Target::new("karat", &servers[1], hosts[1]).unwrap(),
            a_db: None,
            b_db: None,
            dump_dir: None,
            run_id: "1765180000".into(),
            timeout: Duration::from_secs(10),
            self_check,
        };
        let l = Loaded {
            path: PathBuf::from("scenarios/write/email/x.yaml"),
            rel: "write/email/x".into(),
            scenario: serde_yaml_ng::from_str(yaml).unwrap(),
            generated: false,
        };
        let report = Runner::with_options(cfg, opts).run(&l).await;
        let _ = std::fs::remove_file(&log);
        assert!(report.setup_error.is_none(), "{:?}", report.setup_error);
        report
    }

    const MAIL_YAML: &str = r#"
name: write/email/x
milestone: M6
as: Guest
isolation: reset
steps:
  - name: send
    request: { method: POST, path: /send }
    expect_mail: { count: 2, settle_ms: 300 }
    expect_same: [status, mail]
    capture: { url: { path: "mail[0].text", regex: 'http://\S+' } }
  - name: afterwards
    request: { method: POST, path: /queue, json: { url: "${url}" } }
    expect_same: [status]
"#;

    /// Email pair for [`MAIL_YAML`]; `token` differs on every send.
    fn mail_pair(token: &str) -> Vec<Mail> {
        let text = format!("Halo http://HOST/x?_signature={token}");
        vec![
            mail("b@contoh.id", "To: b\r\n", &text),
            mail("c@contoh.id", "To: c\r\n", "isi"),
        ]
    }

    /// `expect_mail`: a different arrival order, host, or token does not fail the step; every real difference
    /// fails it with a message that names the cause and the side, without the content of links with a token.
    #[tokio::test]
    async fn expect_mail_compares_emails_of_both_sides() {
        let swapped: Vec<Mail> = mail_pair("ffee2").into_iter().rev().collect();
        for self_check in [false, true] {
            let mails = [mail_pair("aa11b"), swapped.clone()];
            let r = run_mail("sama", mails, None, self_check, MAIL_YAML).await;
            assert_eq!(statuses(&r), [StepStatus::Pass; 2], "{:?}", r.steps);
        }
        let with = |i: usize, mail: Mail| {
            let mut mails = mail_pair("ffee2");
            mails[i] = mail;
            mails
        };
        // A self-check records the sides in order; the emails of the second side still belong to the second side.
        let mails = [
            mail_pair("aa11b"),
            with(1, mail("c@contoh.id", "To: c\r\n", "lain")),
        ];
        let r = run_mail("body-self", mails, None, true, MAIL_YAML).await;
        let lines = r.steps[0].lines.join("\n");
        assert!(lines.contains("mail[1].text"), "{lines}");
        let no_site = ("b@contoh.id".into(), "Subject: Uji\r\n\r\nHalo\r\n".into());
        let foreign = "X-Frappe-Site: http://lain.example.com\r\n";
        let mut other_zone = mail("c@contoh.id", "To: c\r\n", "isi");
        other_zone.1 = other_zone.1.replace("DATE", "DATE (WIB)");
        let mut extra = mail_pair("ffee2");
        extra.push(mail("d@contoh.id", "", "isi"));
        for (name, mails, expected) in [
            (
                "isi",
                with(1, mail("c@contoh.id", "To: c\r\n", "lain")),
                ["mail[1].text", "karat"],
            ),
            (
                "recipient",
                with(1, mail("d@contoh.id", "To: c\r\n", "isi")),
                ["mail[1].envelope", "karat"],
            ),
            (
                "header",
                with(1, mail("c@contoh.id", "", "isi")),
                ["mail[1].headers.To", "only in oracle"],
            ),
            (
                "tanggal",
                with(1, other_zone),
                ["mail[1].headers.Date", "(WIB)"],
            ),
            (
                "token",
                mail_pair("ffee"),
                ["<TOKEN 4 base64>", "<TOKEN 5 base64>"],
            ),
            (
                "fewer",
                mail_pair("ffee2")[..1].to_vec(),
                ["karat sent 1 emails", "expected 2"],
            ),
            ("lebih", extra, ["karat sent 3 emails", "d@contoh.id"]),
            (
                "no-site",
                with(0, no_site),
                [
                    "without an X-Frappe-Site header",
                    "oracle 2 of 2, karat 1 of 2",
                ],
            ),
            (
                "other-site",
                with(0, mail("b@contoh.id", foreign, "Halo")),
                ["`http://lain.example.com`", "oracle 2 of 2, karat 1 of 2"],
            ),
        ] {
            let r = run_mail(name, [mail_pair("aa11b"), mails], None, false, MAIL_YAML).await;
            let lines = r.steps[0].lines.join("\n");
            assert_eq!(r.steps[0].status, StepStatus::Fail, "{name}: {lines}");
            for text in expected {
                assert!(lines.contains(text), "{name}: {lines}");
            }
            assert!(
                !lines.contains("ffee") && !lines.contains("aa11b"),
                "{name}: {lines}"
            );
        }
    }

    /// A `mail` path that is empty on both sides compares nothing, so it fails the step, except for
    /// `bare_newlines`.
    #[tokio::test]
    async fn empty_mail_path_fails_the_step() {
        for (path, empty) in [
            ("mail[0].headers.Subject", false),
            ("mail[0].bare_newlines", false),
            ("mail[0].headers.subject", true),
            ("mail[0].headers.subject.$len", true),
            ("mail[0].envelope.login", true),
            ("mail[0].html", true),
        ] {
            let yaml = MAIL_YAML.replace("[status, mail]", &format!("[status, \"{path}\"]"));
            for self_check in [false, true] {
                let mails = [mail_pair("aa11b"), mail_pair("ffee2")];
                let r = run_mail("kosong", mails, None, self_check, &yaml).await;
                let lines = r.steps[0].lines.join("\n");
                let expected = format!("`{path}`: empty on both sides");
                assert_eq!(lines.contains(&expected), empty, "{path}: {lines}");
                let failed = r.steps[0].status == StepStatus::Fail;
                assert_eq!(failed, empty, "{path}: {lines}");
            }
        }
    }

    /// `count: 0` waits until the queues of both sides are empty, so an email sent by a late job fails that step;
    /// a job made by a step without `expect_mail` fails the scenario. Both name the side.
    #[tokio::test]
    async fn late_email_fails_the_scenario() {
        let quiet = "name: write/email/x\nmilestone: M6\nas: Guest\nisolation: reset\nsteps:\n  - name: quiet\n    \
                     request: { method: POST, path: /queue }\n    expect_mail: { count: 0 }\n    \
                     expect_same: [status]\n";
        for (side, label) in ["oracle", "karat"].into_iter().enumerate() {
            let r = run_mail("sunyi", [vec![], vec![]], Some(side), false, quiet).await;
            let lines = r.steps[0].lines.join("\n");
            assert_eq!(r.steps[0].status, StepStatus::Fail, "{label}: {lines}");
            assert!(
                lines.contains(&format!("{label} sent 1 emails, expected 0")),
                "{lines}"
            );

            let mails = [mail_pair("aa11b"), mail_pair("ffee2")];
            let r = run_mail("late", mails, Some(side), false, MAIL_YAML).await;
            assert_eq!(
                statuses(&r),
                [StepStatus::Pass, StepStatus::Fail],
                "{:?}",
                r.steps
            );
            let lines = r.steps[1].lines.join("\n");
            assert!(lines.contains("not expected by any step"), "{lines}");
            assert!(
                lines.contains(&format!("{label} sent [[\"telat@contoh.id\"]")),
                "{lines}"
            );
        }
        let r = run_mail("quiet-same", [vec![], vec![]], None, false, quiet).await;
        assert_eq!(statuses(&r), [StepStatus::Pass], "{:?}", r.steps);
    }

    /// Without a sink, the scenario is not run and the run fails.
    #[tokio::test]
    async fn expect_mail_needs_sink_records() {
        let server = || Arc::new(|_: &str, _: &str| json_resp(200, "{}", &[])) as Respond;
        let opts = test_opts(None, None);
        let (_, r) = run_with(server(), server(), "write/email/x", MAIL_YAML, false, opts).await;
        let mut sum = crate::report::Summary::default();
        sum.add(&r, true);
        assert!(!sum.ok());
        assert!(r.setup_error.unwrap().contains("DIFFTEST_SMTP_LOG"));
        assert!(r.steps.is_empty());
    }

    /// Fake dbdiff changes: one `tabKT Series` row per side with a given name and `title`.
    fn delta_of(rows: [(&'static str, &'static str); 2]) -> FakeDelta {
        Arc::new(move |i| {
            let (name, title) = rows[i];
            let mut d = Delta::default();
            d.tables.insert(
                "tabKT Series".into(),
                dbdiff::TableDelta {
                    removed: Vec::new(),
                    added: vec![drow(&[
                        ("name", Some(name)),
                        ("title", Some(title)),
                        ("creation", Some("2026-12-08 10:00:00.000000")),
                    ])],
                },
            );
            Ok(d)
        })
    }

    #[tokio::test]
    async fn dbdiff_compares_scenario_deltas() {
        let yaml = r#"
name: write/insert/x
milestone: M3
steps:
  - name: a
    request: { method: GET, path: /x }
    expect_same: [status]
"#;
        let run = |delta: FakeDelta, policy: DbDiffPolicy, rel: &'static str| {
            let mut opts = test_opts(None, None);
            opts.db_diff = policy;
            opts.fake_delta = Some(delta);
            async move { run_with(echo(), echo(), rel, yaml, false, opts).await.1 }
        };
        // The same changes on both sides: passes.
        let r = run(
            delta_of([("KT-0003", "e2e-a"), ("KT-0003", "e2e-a")]),
            DbDiffPolicy::Auto,
            "write/insert/x",
        )
        .await;
        assert_eq!(statuses(&r), [StepStatus::Pass, StepStatus::Pass]);
        assert_eq!(r.steps[1].name, DBDIFF_STEP);
        // Different: the dbdiff step fails and names the table.
        let r = run(
            delta_of([("KT-0003", "e2e-a"), ("KT-0003", "e2e-b")]),
            DbDiffPolicy::Auto,
            "write/insert/x",
        )
        .await;
        assert_eq!(statuses(&r), [StepStatus::Pass, StepStatus::Fail]);
        let text = r.steps[1].lines.join("\n");
        assert!(text.contains("tabKT Series"), "{text}");
        // Not write/** and the auto policy: no dbdiff step; `all` turns it on.
        let r = run(
            delta_of([("KT-0003", "e2e-a"), ("KT-0003", "e2e-b")]),
            DbDiffPolicy::Auto,
            "read/x",
        )
        .await;
        assert_eq!(r.steps.len(), 1);
        let r = run(
            delta_of([("KT-0003", "e2e-a"), ("KT-0003", "e2e-b")]),
            DbDiffPolicy::All,
            "read/x",
        )
        .await;
        assert_eq!(statuses(&r), [StepStatus::Pass, StepStatus::Fail]);
        // A shared self-check does not run dbdiff.
        let mut opts = test_opts(None, None);
        opts.db_diff = DbDiffPolicy::All;
        opts.fake_delta = Some(delta_of([("a", "x"), ("b", "y")]));
        let (_, r) = run_with(echo(), echo(), "write/insert/x", yaml, true, opts).await;
        assert_eq!(r.steps.len(), 1);
    }

    #[tokio::test]
    async fn dbdiff_error_on_one_side_fails() {
        let yaml = r#"
name: write/insert/x
milestone: M3
steps:
  - name: a
    request: { method: GET, path: /x }
    expect_same: [status]
"#;
        let mut opts = test_opts(None, None);
        opts.db_diff = DbDiffPolicy::Auto;
        opts.fake_delta = Some(Arc::new(|i| {
            if i == 1 {
                Err("connection refused".into())
            } else {
                Ok(Delta::default())
            }
        }));
        let (_, r) = run_with(echo(), echo(), "write/insert/x", yaml, false, opts).await;
        assert_eq!(statuses(&r), [StepStatus::Pass, StepStatus::Fail]);
        assert_eq!(r.steps[1].lines, ["dbdiff in karat: connection refused"]);
    }

    #[tokio::test]
    async fn child_rows_order_does_not_depend_on_hash_names() {
        let yaml = r#"
name: write/child/x
milestone: M3
steps:
  - name: a
    request: { method: GET, path: /x }
    expect_same: [status]
    db_check: [{ table: tabKT Child, where: "parent = 'KTP-1'" }]
"#;
        let c = "2026-12-08 10:00:00.000001";
        let db: FakeDb = Arc::new(move |side, _, _| {
            let names = if side == 0 {
                ["a0000aaaa1", "b0000bbbb2"]
            } else {
                ["d0000dddd4", "c0000cccc3"]
            };
            // Different SQL order of `name` per side; duplicate idx.
            Ok(vec![
                drow(&[
                    ("name", Some(names[0])),
                    ("creation", Some(c)),
                    ("idx", Some("1")),
                    ("qty", Some("2")),
                ]),
                drow(&[
                    ("name", Some(names[1])),
                    ("creation", Some(c)),
                    ("idx", Some("1")),
                    ("qty", Some("1")),
                ]),
            ])
        });
        let (_, r) = run_with(
            echo(),
            echo(),
            "write/child/x",
            yaml,
            false,
            test_opts(Some(db), None),
        )
        .await;
        assert_eq!(statuses(&r), [StepStatus::Pass], "{:?}", r.steps[0].lines);
    }

    /// v1 Tier B (K6b ADR 0002): the MariaDB 1064 message contains the client's SQL text.
    const ORACLE_1064: &str = r#"{"exception":"MySQLdb.ProgrammingError: (1064, \"You have an error in your SQL syntax; near 'REGEX x' at line 1\")","exc_type":"ProgrammingError","exc":"[\"Traceback\"]"}"#;
    const KARAT_1064: &str = r#"{"exception":"MySQLdb.ProgrammingError: (1064, \"You have an error in your SQL syntax; near 'REGEXP ?' at line 1\")","exc_type":"ProgrammingError","exc":"[\"x\"]"}"#;
    const KARAT_1054: &str = r#"{"exception":"MySQLdb.OperationalError: (1054, \"Unknown column 'x' in 'WHERE'\")","exc_type":"ProgrammingError","exc":"[\"x\"]"}"#;

    const TIER_B: &str = r#"
name: read/x
steps:
  - name: regex
    request: { method: GET, path: /api/method/frappe.client.get_list }
    expect_same: [error_shape, body, raw]
    deviation: DEV-23
"#;

    fn fixed(
        status: u16,
        body: &'static str,
        extra: &'static [(&'static str, &'static str)],
    ) -> Respond {
        std::sync::Arc::new(move |_: &str, _: &str| json_resp(status, body, extra))
    }

    #[tokio::test]
    async fn deviation_excuses_text_but_not_error_shape() {
        // Different Tier B text, same shape: DEV.
        let r = run_pair(
            fixed(500, ORACLE_1064, &[]),
            fixed(500, KARAT_1064, &[]),
            TIER_B,
            false,
        )
        .await;
        let st = &r.steps[0];
        assert_eq!(st.status, StepStatus::Deviation, "{:?}", st.lines);
        assert!(st.lines.iter().any(|l| l.starts_with("body.exception")));
        assert!(!r.failed());
        // Different class in the exception: different error_shape, the deviation does not forgive it.
        let r = run_pair(
            fixed(500, ORACLE_1064, &[]),
            fixed(500, KARAT_1054, &[]),
            TIER_B,
            false,
        )
        .await;
        let st = &r.steps[0];
        assert_eq!(st.status, StepStatus::Fail, "{:?}", st.lines);
        assert!(
            st.lines
                .iter()
                .any(|l| l.contains("error_shape.exception: oracle=\"MySQLdb.ProgrammingError\"")),
            "{:?}",
            st.lines
        );
        // A different status is also visible in error_shape.
        let r = run_pair(
            fixed(500, ORACLE_1064, &[]),
            fixed(417, ORACLE_1064, &[]),
            TIER_B,
            false,
        )
        .await;
        assert_eq!(r.steps[0].status, StepStatus::Fail);
    }

    #[tokio::test]
    async fn self_check_does_not_excuse_deviation() {
        let r = run_pair(
            fixed(500, ORACLE_1064, &[]),
            fixed(500, KARAT_1064, &[]),
            TIER_B,
            true,
        )
        .await;
        assert_eq!(r.steps[0].status, StepStatus::Fail);
        assert!(r.failed());
        let same = run_pair(
            fixed(500, ORACLE_1064, &[]),
            fixed(500, ORACLE_1064, &[]),
            TIER_B,
            true,
        )
        .await;
        assert_eq!(
            same.steps[0].status,
            StepStatus::Pass,
            "{:?}",
            same.steps[0].lines
        );
    }

    /// RULE2-0/RULE2-2 (review M2): `added` in the v2 meta only comes from an oracle worker that has just built the
    /// FormMeta. With `deviation` the self-check fails and other differences are forgiven too; `ignore` drops only that
    /// key in all modes.
    #[tokio::test]
    async fn ignore_strips_key_in_all_modes_and_keeps_rest_strict() {
        const WITH_ADDED: &str = r#"{"data":{"name":"User","links":[{"link_doctype":"Contact","added":false,"group":"P"}]}}"#;
        const WITHOUT: &str =
            r#"{"data":{"name":"User","links":[{"link_doctype":"Contact","group":"P"}]}}"#;
        const OTHER: &str =
            r#"{"data":{"name":"User","links":[{"link_doctype":"Kontak","group":"P"}]}}"#;
        const SPACED: &str =
            r#"{"data": {"name":"User","links":[{"link_doctype":"Contact","group":"P"}]}}"#;
        let ignore = r#"
name: read/x
steps:
  - name: v2 meta
    request: { method: GET, path: /api/v2/doctype/User/meta }
    expect_same: [status, body, raw]
    ignore: [{ path: "body.data.links[*].added", deviation: DEV-22 }]
"#;
        let deviation = r#"
name: read/x
steps:
  - name: v2 meta
    request: { method: GET, path: /api/v2/doctype/User/meta }
    expect_same: [status, body, raw]
    deviation: DEV-22
"#;
        // Self-check (oracle#1 with `added`, oracle#2 without): deviation fails, ignore passes.
        let r = run_pair(
            fixed(200, WITH_ADDED, &[]),
            fixed(200, WITHOUT, &[]),
            deviation,
            true,
        )
        .await;
        assert_eq!(r.steps[0].status, StepStatus::Fail);
        for self_check in [true, false] {
            let r = run_pair(
                fixed(200, WITH_ADDED, &[]),
                fixed(200, WITHOUT, &[]),
                ignore,
                self_check,
            )
            .await;
            assert_eq!(
                r.steps[0].status,
                StepStatus::Pass,
                "{:?}",
                r.steps[0].lines
            );
        }
        // Another difference: deviation forgives it (DEV), ignore does not (FAIL), both in the body and only in raw.
        let r = run_pair(
            fixed(200, WITH_ADDED, &[]),
            fixed(200, OTHER, &[]),
            deviation,
            false,
        )
        .await;
        assert_eq!(r.steps[0].status, StepStatus::Deviation);
        for other in [OTHER, SPACED] {
            let r = run_pair(
                fixed(200, WITH_ADDED, &[]),
                fixed(200, other, &[]),
                ignore,
                false,
            )
            .await;
            assert_eq!(r.steps[0].status, StepStatus::Fail, "{other}");
            assert!(r.failed());
        }
    }

    #[tokio::test]
    async fn unordered_keys_allow_and_head_end_to_end() {
        let yaml = r#"
name: read/x
steps:
  - name: v2 star
    request: { method: GET, path: /api/v2/document/KT Simple }
    expect_same: [status, body, "body.data[0].$keys"]
    unordered_keys: ["body.data[*]"]
  - name: without unordered_keys
    request: { method: GET, path: /api/v2/document/KT Simple }
    expect_same: [body]
  - name: forgotten [*]
    request: { method: GET, path: /api/v2/document/KT Simple }
    expect_same: [status]
    unordered_keys: [body.data]
    deviation: DEV-14
  - name: 405
    request: { method: POST, path: /api/v2/doctype/KT Simple/meta }
    expect_same: [status, headers.allow]
  - name: head
    request: { method: HEAD, path: /api/v2/document/KT Simple }
    expect_same: [status, headers.content-length, headers.content-type]
"#;
        let a: Respond = std::sync::Arc::new(|m: &str, _: &str| match m {
            "POST" => json_resp(405, "", &[("Allow", "GET, HEAD")]),
            _ => json_resp(
                200,
                r#"{"data":[{"name":"kt-simple-seed-1","title":"Alpha","qty":1}]}"#,
                &[],
            ),
        });
        let b: Respond = std::sync::Arc::new(|m: &str, _: &str| match m {
            "POST" => json_resp(405, "", &[("Allow", "HEAD, GET")]),
            _ => json_resp(
                200,
                r#"{"data":[{"qty":1,"name":"kt-simple-seed-1","title":"Alpha"}]}"#,
                &[],
            ),
        });
        let r = run_pair(a, b, yaml, false).await;
        let st: Vec<_> = r.steps.iter().map(|s| s.status).collect();
        assert_eq!(
            st,
            [
                StepStatus::Pass,
                StepStatus::Fail,
                StepStatus::Fail,
                StepStatus::Pass,
                StepStatus::Pass
            ],
            "{:#?}",
            r.steps
        );
        assert!(r.steps[1].lines[0].contains("key order differs"));
        // A deviation does not forgive a misspelled path.
        assert!(
            r.steps[2].lines[0].contains("did you mean `body.data[*]`"),
            "{:?}",
            r.steps[2].lines
        );
    }

    #[tokio::test]
    async fn listdir_order_end_to_end() {
        let yaml = r#"
name: read/x
steps:
  - name: __templates in a different order
    request: { method: GET, path: /t }
    expect_same: [status, body, raw]
    listdir_order: [{ path: "body.docs[0].__templates", form: keys, source: "desk/form/meta.py:FormMeta.add_html_templates" }]
  - name: without listdir_order
    request: { method: GET, path: /t }
    expect_same: [body, raw]
  - name: one template missing
    request: { method: GET, path: /hilang }
    expect_same: [body, raw]
    listdir_order: [{ path: "body.docs[0].__templates", form: keys, source: "desk/form/meta.py:FormMeta.add_html_templates" }]
  - name: script page
    request: { method: GET, path: /s }
    expect_same: [body, raw]
    listdir_order: [{ path: "body.docs[0].script", form: js_templates, source: "core/doctype/page/page.py:Page.load_assets" }]
  - name: a wrong shape is not excused by a deviation
    request: { method: GET, path: /t }
    expect_same: [status]
    listdir_order: [{ path: "body.docs[0].name", form: keys, source: "desk/form/meta.py:FormMeta.add_html_templates" }]
    deviation: DEV-14
"#;
        let t = |order: &[&str]| {
            let m: Vec<String> = order
                .iter()
                .map(|k| format!("\"{k}\":\"<p>{k}</p>\""))
                .collect();
            format!(
                "{{\"docs\":[{{\"name\":\"Audit Trail\",\"__templates\":{{{}}}}}]}}",
                m.join(",")
            )
        };
        let s = |order: &[&str]| {
            let mut script = String::new();
            for k in order {
                script.push_str(&format!("frappe.templates[\"{k}\"] = '<p>{k}</p>';\n"));
            }
            script.push_str("frappe.pages[\"p\"].on_page_load = 1;");
            serde_json::json!({ "docs": [{ "name": "p", "script": script }] }).to_string()
        };
        let (ta, tb) = (t(&["audit_trail", "rows"]), t(&["rows", "audit_trail"]));
        let (ha, hb) = (t(&["audit_trail", "rows"]), t(&["rows"]));
        let (sa, sb) = (s(&["c", "a", "b"]), s(&["b", "c", "a"]));
        let a: Respond = std::sync::Arc::new(move |_: &str, p: &str| match p {
            "/hilang" => json_resp(200, &ha, &[]),
            "/s" => json_resp(200, &sa, &[]),
            _ => json_resp(200, &ta, &[]),
        });
        let b: Respond = std::sync::Arc::new(move |_: &str, p: &str| match p {
            "/hilang" => json_resp(200, &hb, &[]),
            "/s" => json_resp(200, &sb, &[]),
            _ => json_resp(200, &tb, &[]),
        });
        let r = run_pair(a, b, yaml, false).await;
        let st: Vec<_> = r.steps.iter().map(|s| s.status).collect();
        assert_eq!(
            st,
            [
                StepStatus::Pass,
                StepStatus::Fail,
                StepStatus::Fail,
                StepStatus::Pass,
                StepStatus::Fail
            ],
            "{:#?}",
            r.steps
        );
        assert!(r.steps[1].lines[0].contains("key order differs"));
        assert!(
            r.steps[2].lines.iter().any(|l| l.contains("audit_trail")),
            "{:?}",
            r.steps[2].lines
        );
        assert!(
            r.steps[4].lines[0].contains("not object"),
            "{:?}",
            r.steps[4].lines
        );
    }

    #[test]
    fn failed_report_flags() {
        let mut r = ScenarioReport {
            name: "x".into(),
            path: PathBuf::new(),
            user: "Guest".into(),
            milestone: "M1".into(),
            generated: false,
            setup_error: None,
            steps: vec![StepReport {
                name: "a".into(),
                status: StepStatus::Deviation,
                http: None,
                deviation: Some("DEV-1".into()),
                lines: vec!["x".into()],
            }],
        };
        assert!(!r.failed());
        r.steps[0].status = StepStatus::Fail;
        assert!(r.failed());
    }

    /// The current Unix decisecond (`int(time.time() * 10)`).
    fn now_ds() -> i64 {
        let t = std::time::SystemTime::now();
        crate::normalize::ReqWindow::from_times(t, t).start_ds
    }

    /// `frappe/model/naming.py: _get_timestamp_prefix` (without `request_part`) for the decisecond `ds`.
    fn ts_prefix(ds: i64) -> String {
        const B32HEX: &[u8; 32] = b"0123456789abcdefghijklmnopqrstuv";
        [10, 5, 0]
            .iter()
            .map(|sh| char::from(B32HEX[usize::try_from((ds >> sh) & 31).unwrap()]))
            .collect()
    }

    /// A failed insert (`frappe.client.insert`) that prints the hash name only in the exception text, with a random
    /// part made of letters only. Prefix: `None` = the time at which the request is handled (a name made by that
    /// request), `Some(p)` = a fixed prefix.
    ///
    /// Every request uses the next random part from `suffixes` (in rotation), like
    /// `frappe/model/naming.py:make_autoname` ("hash"), which draws again per document. The same random part in two
    /// requests in a row makes the name of step 2 identical to the name of step 1 when both fall in the same decisecond
    /// on one side only, so that side uses the mapping of step 1 and the other side a new name (flake G4-fix
    /// open issue 1, not oracle behaviour).
    fn mandatory_named(prefix: Option<String>, suffixes: &'static [&'static str]) -> Respond {
        let calls = Arc::new(AtomicU64::new(0));
        std::sync::Arc::new(move |_: &str, _: &str| {
            let p = prefix.clone().unwrap_or_else(|| ts_prefix(now_ds()));
            let i = usize::try_from(calls.fetch_add(1, SeqCst)).unwrap() % suffixes.len();
            let name = format!("{p}{}", suffixes[i]);
            let body = json!({"exception": format!("frappe.exceptions.MandatoryError: [KT Validate, {name}]: item"),
                              "exc_type": "MandatoryError"})
            .to_string();
            json_resp(417, &body, &[])
        })
    }

    const MANDATORY_TEXT: &str = r#"
name: write/harness/hash_text
milestone: M3
steps:
  - name: insert fails, name only in the text
    request: { method: POST, path: /api/method/frappe.client.insert, json: { doc: { doctype: KT Validate } } }
    expect_same: [status, body.exception]
  - name: insert fails again
    request: { method: POST, path: /api/method/frappe.client.insert, json: { doc: { doctype: KT Validate } } }
    expect_same: [status, body.exception]
"#;

    #[tokio::test]
    async fn request_window_is_evidence_for_hash_name_time_prefix() {
        // K29 (G5-INT-2): a name made during the request (prefix = the time at that moment) is recognized even when its
        // random part has only letters on both sides; `8e7d349` `write/validate/mandatory` step 8.
        let r = run_pair(
            mandatory_named(None, &["vcetbic", "qhnkdpa"]),
            mandatory_named(None, &["cksvobd", "tgmuelr"]),
            MANDATORY_TEXT,
            false,
        )
        .await;
        assert_eq!(
            statuses(&r),
            [StepStatus::Pass, StepStatus::Pass],
            "{:?}",
            r.steps
        );
        // Negative control: a fixed prefix of letters only, 200-3000 seconds from now (not a name made by that
        // request), is still compared literally.
        let now = now_ds();
        let far = (2_000..30_000)
            .map(|d| ts_prefix(now + d))
            .find(|p| p.bytes().all(|c| c.is_ascii_lowercase()))
            .unwrap();
        let r = run_pair(
            mandatory_named(Some(far.clone()), &["vcetbic", "qhnkdpa"]),
            mandatory_named(Some(far), &["cksvobd", "tgmuelr"]),
            MANDATORY_TEXT,
            false,
        )
        .await;
        assert_eq!(statuses(&r), [StepStatus::Fail, StepStatus::Fail]);
    }

    #[tokio::test]
    async fn send_records_request_window() {
        let handled = Arc::new(Mutex::new(Vec::new()));
        let h = handled.clone();
        let url = fake_server(std::sync::Arc::new(move |_: &str, _: &str| {
            if let Ok(mut v) = h.lock() {
                v.push(now_ds());
            }
            json_resp(200, "{}", &[])
        }))
        .await;
        let target = Target::new("x", &url, "x.localhost").unwrap();
        let req = HttpRequest {
            method: "GET".into(),
            target: "/".into(),
            headers: vec![],
            body: vec![],
        };
        let resp = send(&target, &req, Duration::from_secs(10)).await.unwrap();
        let w = resp.window.unwrap();
        let at = handled.lock().unwrap()[0];
        assert!(w.start_ds <= at && at <= w.end_ds, "{w:?} {at}");
    }

    /// H5: a fake Karat log (tracing JSON lines) written by the server of side B; scenarios below and above the gate.
    #[tokio::test]
    async fn d4_log_attribution_per_step_and_gate() {
        const D4: &str = r#"{"level":"ERROR","fields":{"message":"exception","error":"NotImplementedError: Karat M1: fake","path":"/api/method/d4"},"span":{"method":"GET","path":"/api/method/d4"}}"#;
        let dir = std::env::temp_dir().join(format!(
            "karat-runner-log-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let log = dir.join("karat-serve.log");
        std::fs::write(&log, format!("{D4}\n")).unwrap();
        let karat: Respond = {
            let log = log.clone();
            Arc::new(move |_: &str, target: &str| {
                let append = |line: String| {
                    use std::io::Write;
                    let mut f = std::fs::OpenOptions::new().append(true).open(&log).unwrap();
                    writeln!(f, "{line}").unwrap();
                };
                if target.starts_with("/api/method/d4") {
                    append(D4.to_owned());
                    append(r#"{"level":"INFO","fields":{"message":"selesai"}}"#.to_owned());
                }
                if target.starts_with("/api/method/later") {
                    // Asynchronous effect (after-commit job): appears after the response, caught by the pause at the
                    // end.
                    let log = log.clone();
                    std::thread::spawn(move || {
                        std::thread::sleep(Duration::from_millis(50));
                        use std::io::Write;
                        let mut f = std::fs::OpenOptions::new().append(true).open(&log).unwrap();
                        writeln!(f, "{}", D4.replace("fake", "slow")).unwrap();
                    });
                }
                json_resp(200, r#"{"message":"ok"}"#, &[])
            })
        };
        let yaml = |ms: &str| {
            format!(
                "name: read/harness/log\nmilestone: {ms}\nsteps:\n  - name: clean\n    request: {{ method: GET, path: /api/method/ok }}\n    expect_same: [status, body]\n  - name: stub\n    request: {{ method: GET, path: /api/method/d4 }}\n    expect_same: [status, body]\n  - name: slow\n    request: {{ method: GET, path: /api/method/later }}\n    expect_same: [status, body]\n"
            )
        };
        let run = |ms: &'static str, gate: Option<u32>| {
            let karat = karat.clone();
            let log = log.clone();
            let yaml = yaml(ms);
            async move {
                let mut opts = test_opts(None, None);
                opts.karat_log = Some(KaratLog {
                    path: log,
                    gate,
                    barrier: false,
                });
                run_with(
                    fixed(200, r#"{"message":"ok"}"#, &[]),
                    karat,
                    "read/harness/log",
                    &yaml,
                    false,
                    opts,
                )
                .await
                .1
            }
        };
        // Gated, gate M4: strict.
        let r = run("M3", Some(4)).await;
        assert_eq!(
            statuses(&r),
            [StepStatus::Pass, StepStatus::Fail, StepStatus::Fail],
            "{:#?}",
            r.steps
        );
        assert!(
            r.steps[0].lines.is_empty(),
            "lines from before the scenario are not included"
        );
        assert_eq!(r.steps[1].lines.len(), 1, "{:?}", r.steps[1].lines);
        assert_eq!(
            r.steps[1].lines[0],
            "FAILED D4-LOG: GET /api/method/d4: NotImplementedError: Karat M1: fake"
        );
        assert!(
            r.steps[2].lines[0].starts_with("FAILED D4-LOG [after steps]: ")
                && r.steps[2].lines[0].ends_with("Karat M1: slow"),
            "{:?}",
            r.steps[2].lines
        );
        // Above the gate M4: report only.
        let r = run("M5", Some(4)).await;
        assert_eq!(statuses(&r), [StepStatus::Pass; 3], "{:#?}", r.steps);
        assert!(r.steps[1].lines[0].starts_with("D4-LOG (report): GET /api/method/d4"));
        // Gate M3: a report even though it is gated.
        let r = run("M3", Some(3)).await;
        assert_eq!(statuses(&r), [StepStatus::Pass; 3]);
        assert_eq!(crate::logattr::count_lines(&r.steps), 2);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// O4 (S3b, negative test of the H5 attribution): a D-4 line that the Karat side writes while the oracle side is
    /// still answering (the oracle is held for 300 ms in the same step) still belongs to that step, not to the step
    /// after it, because the step boundary stays serial; the report is identical to in-order mode. A multi-thread
    /// runtime so that the hold in one fake server does not hold up the other side.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn o4_d4_log_attribution_when_other_side_is_slow() {
        const D4: &str = r#"{"level":"ERROR","fields":{"message":"exception","error":"NotImplementedError: Karat M1: o4","path":"/api/method/stub"},"span":{"method":"GET","path":"/api/method/stub"}}"#;
        let dir = std::env::temp_dir().join(format!(
            "karat-runner-o4log-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let log = dir.join("karat-serve.log");
        std::fs::write(&log, "").unwrap();
        let karat: Respond = {
            let log = log.clone();
            Arc::new(move |_: &str, target: &str| {
                if target.starts_with("/api/method/stub") {
                    use std::io::Write;
                    let mut f = std::fs::OpenOptions::new().append(true).open(&log).unwrap();
                    writeln!(f, "{D4}").unwrap();
                }
                json_resp(200, r#"{"message":"ok"}"#, &[])
            })
        };
        let oracle: Respond = Arc::new(|_: &str, target: &str| {
            if target.starts_with("/api/method/stub") {
                std::thread::sleep(Duration::from_millis(300));
            }
            json_resp(200, r#"{"message":"ok"}"#, &[])
        });
        let yaml = "name: read/harness/o4log\nmilestone: M3\nsteps:\n  - name: clean\n    request: { method: GET, path: /api/method/ok }\n    expect_same: [status, body]\n  - name: stub\n    request: { method: GET, path: /api/method/stub }\n    expect_same: [status, body]\n  - name: after\n    request: { method: GET, path: /api/method/ok }\n    expect_same: [status, body]\n";
        let mut keys = Vec::new();
        for serial in [false, true] {
            let mut opts = test_opts(None, None);
            opts.serial_sides = serial;
            opts.karat_log = Some(KaratLog {
                path: log.clone(),
                gate: Some(4),
                barrier: false,
            });
            let (runner, r) = run_with(
                oracle.clone(),
                karat.clone(),
                "read/harness/o4log",
                yaml,
                false,
                opts,
            )
            .await;
            assert_eq!(runner.concurrent_sides(), !serial);
            assert_eq!(
                statuses(&r),
                [StepStatus::Pass, StepStatus::Fail, StepStatus::Pass],
                "serial={serial}: {:#?}",
                r.steps
            );
            assert_eq!(
                r.steps[1].lines,
                ["FAILED D4-LOG: GET /api/method/stub: NotImplementedError: Karat M1: o4"]
            );
            assert!(r.steps[2].lines.is_empty(), "{:?}", r.steps[2].lines);
            keys.push(report_key(&r));
        }
        assert_eq!(keys[0], keys[1]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Fake Karat for O5 (K-M5-58) that writes a JSON log like `karat serve`: `later` writes a D-4 line 500 ms after
    /// the response from a registered task (after-response pattern, counted in `tasks`), `enqueue` writes a D-4 line
    /// 400 ms after the response from a "worker" (not counted in `tasks`, visible in the queue `jobs`), `slow` answers
    /// after 600 ms, and `ping` with the marker header waits until `tasks` is zero and then writes the marker line
    /// (mode `barrier`: `None` = a server without markers, `Some(idle)` = the `idle` value that is written).
    struct O5Karat {
        log: PathBuf,
        tasks: Arc<AtomicU64>,
        jobs: Arc<AtomicU64>,
        barrier: Option<bool>,
        /// Number of first marker lines with a true `bus` (K-M6-111); after that it is false.
        bus: AtomicU64,
    }

    const O5_D4: &str = r#"{"level":"ERROR","fields":{"message":"exception","error":"NotImplementedError: Karat M1: NAME","path":"/api/method/x"},"span":{"method":"GET","path":"/api/method/x"}}"#;

    fn o5_append(log: &std::path::Path, line: &str) {
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new().append(true).open(log).unwrap();
        writeln!(f, "{line}").unwrap();
    }

    impl O5Karat {
        fn respond(self) -> RespondHead {
            let me = Arc::new(self);
            Arc::new(move |_: &str, target: &str, head: &str| {
                let late = |name: &'static str, ms: u64, counter: &Arc<AtomicU64>| {
                    counter.fetch_add(1, SeqCst);
                    let (log, counter) = (me.log.clone(), counter.clone());
                    std::thread::spawn(move || {
                        std::thread::sleep(Duration::from_millis(ms));
                        o5_append(&log, &O5_D4.replace("NAME", name));
                        counter.fetch_sub(1, SeqCst);
                    });
                };
                if target.starts_with("/api/method/later") {
                    late("slow", 500, &me.tasks);
                } else if target.starts_with("/api/method/enqueue") {
                    late("job", 400, &me.jobs);
                } else if target.starts_with("/api/method/slow") {
                    std::thread::sleep(Duration::from_millis(600));
                } else if target.starts_with(crate::logattr::BARRIER_PATH)
                    && let Some(want_idle) = me.barrier
                    && let Some(id) = head.lines().find_map(|l| {
                        let (k, v) = l.split_once(':')?;
                        k.eq_ignore_ascii_case(crate::logattr::BARRIER_HEADER)
                            .then(|| v.trim().to_owned())
                    })
                {
                    let until = Instant::now() + Duration::from_secs(5);
                    while me.tasks.load(SeqCst) > 0 && Instant::now() < until {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    o5_append(
                        &me.log,
                        &format!(
                            r#"{{"level":"INFO","fields":{{"message":"log barrier","log_barrier":"{id}","idle":{want_idle},"bus":{},"pending":{}}},"target":"karat_http::log_barrier","span":{{"method":"GET","path":"/api/method/ping","name":"request"}}}}"#,
                            me.bus
                                .try_update(SeqCst, SeqCst, |n| n.checked_sub(1))
                                .is_ok(),
                            u64::from(!want_idle)
                        ),
                    );
                }
                json_resp(200, r#"{"message":"ok"}"#, &[])
            })
        }
    }

    /// Two scenarios in a row with one `Runner` (the fake oracle always answers 200) against the fake Karat `karat`.
    async fn o5_run(
        karat: RespondHead,
        opts: Options,
        scenarios: &[(&str, &str)],
    ) -> (Runner, Vec<ScenarioReport>) {
        let ua = fake_server(fixed(200, r#"{"message":"ok"}"#, &[])).await;
        let ub = fake_server_head(karat).await;
        let cfg = Config {
            a: Target::new("oracle", &ua, "oracle.localhost").unwrap(),
            b: Target::new("karat", &ub, "karat.localhost").unwrap(),
            a_db: None,
            b_db: None,
            dump_dir: None,
            run_id: "1765180000".into(),
            timeout: Duration::from_secs(10),
            self_check: false,
        };
        let mut r = Runner::with_options(cfg, opts);
        let mut reps = Vec::new();
        for (rel, yaml) in scenarios {
            let l = Loaded {
                path: PathBuf::from(format!("scenarios/{rel}.yaml")),
                rel: (*rel).into(),
                scenario: serde_yaml_ng::from_str(yaml).unwrap(),
                generated: false,
            };
            reps.push(r.run(&l).await);
        }
        (r, reps)
    }

    fn o5_log_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "karat-runner-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("karat-serve.log"), "").unwrap();
        dir
    }

    const O5_SC1: &str = "name: read/harness/o5a\nmilestone: M3\nsteps:\n  - name: clean\n    request: { method: GET, path: /api/method/ok }\n    expect_same: [status, body]\n  - name: trigger\n    request: { method: GET, path: /api/method/TRIGGER }\n    expect_same: [status, body]\n";
    const O5_SC2: &str = "name: read/harness/o5b\nmilestone: M3\nsteps:\n  - name: long\n    request: { method: GET, path: /api/method/slow }\n    expect_same: [status, body]\n  - name: clean\n    request: { method: GET, path: /api/method/ok }\n    expect_same: [status, body]\n";

    fn o5_opts(log: &std::path::Path, barrier: bool, jobs: Arc<AtomicU64>) -> Options {
        let mut opts = test_opts(None, None);
        opts.karat_log = Some(KaratLog {
            path: log.to_path_buf(),
            gate: Some(4),
            barrier,
        });
        opts.karat_jobs = Arc::new(FakeKaratJobs(Arc::new(move || Ok(jobs.load(SeqCst)))));
        opts.jobs_settle = Duration::from_secs(5);
        opts
    }

    /// O5 mandatory negative test (K-M5-58): a D-4 line that is written late, after the last response of the scenario,
    /// by a task after the response (500 ms) or by a worker (400 ms, visible in the Karat job queue), is still
    /// attributed to the scenario that triggered it with the log barrier; the next scenario is clean. Without the
    /// barrier (the `END_PAUSE` pause of 200 ms) the same line is wrongly attributed to the next scenario: evidence
    /// that this test catches the class of errors that O5 prevents.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn o5_late_d4_line_belongs_to_triggering_scenario() {
        for (trigger, name) in [("later", "slow"), ("enqueue", "job")] {
            let sc1 = O5_SC1.replace("TRIGGER", trigger);
            let scenarios = [
                ("read/harness/o5a", sc1.as_str()),
                ("read/harness/o5b", O5_SC2),
            ];
            let want = format!(
                "FAILED D4-LOG [after steps]: GET /api/method/x: NotImplementedError: Karat M1: {name}"
            );
            // With the barrier: belongs to the last step of the triggering scenario.
            let dir = o5_log_dir("o5");
            let log = dir.join("karat-serve.log");
            let jobs = Arc::new(AtomicU64::new(0));
            let karat = O5Karat {
                log: log.clone(),
                tasks: Arc::new(AtomicU64::new(0)),
                jobs: jobs.clone(),
                barrier: Some(true),
                bus: AtomicU64::new(u64::MAX),
            };
            let (runner, reps) =
                o5_run(karat.respond(), o5_opts(&log, true, jobs), &scenarios).await;
            assert_eq!(
                statuses(&reps[0]),
                [StepStatus::Pass, StepStatus::Fail],
                "{trigger}: {:#?}",
                reps[0].steps
            );
            assert_eq!(reps[0].steps[1].lines, [want.as_str()], "{trigger}");
            assert_eq!(
                statuses(&reps[1]),
                [StepStatus::Pass; 2],
                "{trigger}: {:#?}",
                reps[1].steps
            );
            assert_eq!(crate::logattr::count_lines(&reps[1].steps), 0, "{trigger}");
            let st = runner.harness_stats();
            assert_eq!(
                (st.log_barrier_count, st.log_barrier_failures),
                (2, 0),
                "{trigger}: {st:?}"
            );
            assert_eq!(st.end_pause_seconds, 0.0, "{trigger}: {st:?}");
            std::fs::remove_dir_all(&dir).unwrap();

            // Without the barrier (the way back, END_PAUSE): the triggering scenario is falsely green, the line moves
            // to scenario 2.
            let dir = o5_log_dir("o5pause");
            let log = dir.join("karat-serve.log");
            let jobs = Arc::new(AtomicU64::new(0));
            let karat = O5Karat {
                log: log.clone(),
                tasks: Arc::new(AtomicU64::new(0)),
                jobs: jobs.clone(),
                barrier: Some(true),
                bus: AtomicU64::new(u64::MAX),
            };
            let (runner, reps) =
                o5_run(karat.respond(), o5_opts(&log, false, jobs), &scenarios).await;
            assert_eq!(
                statuses(&reps[0]),
                [StepStatus::Pass; 2],
                "{trigger}: {:#?}",
                reps[0].steps
            );
            assert_eq!(
                crate::logattr::count_lines(&reps[1].steps),
                1,
                "{trigger}: {:#?}",
                reps[1].steps
            );
            assert!(
                reps[1].steps[0].lines[0].ends_with(&format!("Karat M1: {name}")),
                "{trigger}: {:?}",
                reps[1].steps[0].lines
            );
            let st = runner.harness_stats();
            assert_eq!(st.log_barrier_count, 0);
            assert!((st.end_pause_seconds - 0.4).abs() < 1e-9, "{st:?}");
            std::fs::remove_dir_all(&dir).unwrap();
        }
    }

    /// K-M6-134: Karat's task after the response (500 ms) finishes before the final changes are read, not after.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn dbdiff_waits_for_karat_tasks_after_response() {
        let sc = "name: write/insert/x\nmilestone: M3\nsteps:\n  - name: a\n    \
                  request: { method: GET, path: /api/method/later }\n    expect_same: [status, body]\n";
        for (barrier, want) in [(true, 0), (false, 1)] {
            let dir = o5_log_dir("web");
            let log = dir.join("karat-serve.log");
            let (tasks, jobs) = (Arc::new(AtomicU64::new(0)), Arc::new(AtomicU64::new(0)));
            let karat = O5Karat {
                log: log.clone(),
                tasks: tasks.clone(),
                jobs: jobs.clone(),
                barrier: Some(true),
                bus: AtomicU64::new(u64::MAX),
            };
            let mut opts = o5_opts(&log, barrier, jobs);
            opts.db_diff = DbDiffPolicy::Auto;
            let delta = delta_of([("KT-0003", "e2e-a"), ("KT-0003", "e2e-a")]);
            // Tasks still running when the changes of the Karat side are read.
            let seen = Arc::new(AtomicU64::new(u64::MAX));
            let at = seen.clone();
            opts.fake_delta = Some(Arc::new(move |i| {
                if i == 1 {
                    at.store(tasks.load(SeqCst), SeqCst);
                }
                delta(i)
            }));
            o5_run(karat.respond(), opts, &[("write/insert/x", sc)]).await;
            assert_eq!(seen.load(SeqCst), want, "marker {barrier}");
            std::fs::remove_dir_all(&dir).unwrap();
        }
    }

    /// Fake Karat Redis for [`dbdiff::flush_karat_redis`]: `:1` for `EVAL` and `PUBLISH`.
    async fn fake_karat_redis() -> String {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap().to_string();
        tokio::spawn(async move {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            while let Ok((mut s, _)) = l.accept().await {
                tokio::spawn(async move {
                    let mut got = Vec::new();
                    let mut buf = [0u8; 1024];
                    while let Ok(n @ 1..) = s.read(&mut buf).await {
                        got.extend_from_slice(&buf[..n]);
                        if got.ends_with(b"|*\r\n") || got.ends_with(b"}\r\n") {
                            got.clear();
                            s.write_all(b":1\r\n").await.unwrap();
                        }
                    }
                });
            }
        });
        addr
    }

    /// After a reset, the login is only sent after the marker proves that Karat has processed its invalidation message
    /// (K-M6-111): `bus=false` in that marker means that the scenario is not run. Three markers per scenario: before
    /// the reset (work after responses, K-M6-134), after the reset, and at the end of the scenario.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn reset_waits_for_karat_invalidation_bus() {
        let redis = fake_karat_redis().await;
        for (bus_ok, want) in [(u64::MAX, (3, 0)), (1, (3, 2))] {
            let dir = o5_log_dir("o5reset");
            let log = dir.join("karat-serve.log");
            let jobs = Arc::new(AtomicU64::new(0));
            let karat = O5Karat {
                log: log.clone(),
                tasks: Arc::new(AtomicU64::new(0)),
                jobs: jobs.clone(),
                barrier: Some(true),
                bus: AtomicU64::new(bus_ok),
            };
            let mut opts = o5_opts(&log, true, jobs);
            let mut setup = reset_setup(
                &Arc::new(AtomicU64::new(0)),
                &Arc::new(Mutex::new(Vec::new())),
                Ok(()),
            );
            setup.sides[1].as_mut().unwrap().flush = CacheFlush::KaratRedis {
                addr: redis.clone(),
                db: "karat_m3s04".into(),
            };
            opts.reset = Some(setup);
            let sc = O5_SC1
                .replace("TRIGGER", "ok")
                .replace("milestone: M3", "milestone: M3\nisolation: reset");
            let (runner, reps) =
                o5_run(karat.respond(), opts, &[("read/harness/o5a", sc.as_str())]).await;
            let st = runner.harness_stats();
            let counts = (st.log_barrier_count, st.log_barrier_failures);
            assert_eq!(counts, want);
            if bus_ok > 1 {
                assert!(!reps[0].failed(), "{:#?}", reps[0].steps);
            } else {
                let e = reps[0].setup_error.clone().unwrap_or_default();
                assert!(e.starts_with("reset karat: log barrier"), "{e}");
                assert!(e.contains("(bus=false)"), "{e}");
                assert!(reps[0].steps.is_empty(), "the scenario is not run");
            }
            std::fs::remove_dir_all(&dir).unwrap();
        }
    }

    /// O5 mandatory negative test (K-M5-58): a marker that cannot be proven fails a gated scenario strictly (last step
    /// `FAILED D4-LOG`, also a DEV step), and then the harness falls back to the `END_PAUSE` pause: a server without
    /// markers (`karat serve` without `KARAT_LOG_BARRIER=1`), a marker with `idle=false` (Karat tasks are still running
    /// after its wait limit), and a failed marker request (server down). Above the gate or with a gate < M4: report
    /// only.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn o5_without_marker_fails_strictly() {
        let sc = O5_SC1.replace("TRIGGER", "ok");
        for (barrier, why) in [
            (
                None,
                "marker line is not in the Karat log after HTTP response 200",
            ),
            (
                Some(false),
                "1 Karat tasks still running after the marker wait limit (idle=false)",
            ),
        ] {
            for (milestone, gate, strict) in [("M3", 4, true), ("M5", 4, false), ("M3", 3, false)] {
                let dir = o5_log_dir("o5miss");
                let log = dir.join("karat-serve.log");
                let jobs = Arc::new(AtomicU64::new(0));
                let karat = O5Karat {
                    log: log.clone(),
                    tasks: Arc::new(AtomicU64::new(0)),
                    jobs: jobs.clone(),
                    barrier,
                    bus: AtomicU64::new(u64::MAX),
                };
                let mut opts = o5_opts(&log, true, jobs);
                if let Some(k) = opts.karat_log.as_mut() {
                    k.gate = Some(gate);
                }
                let sc = sc.replace("milestone: M3", &format!("milestone: {milestone}"));
                let (runner, reps) =
                    o5_run(karat.respond(), opts, &[("read/harness/o5a", sc.as_str())]).await;
                let last = &reps[0].steps[1];
                let ctx = format!("{barrier:?} {milestone} gate {gate}: {:#?}", reps[0].steps);
                assert_eq!(reps[0].steps[0].status, StepStatus::Pass, "{ctx}");
                assert_eq!(
                    last.status,
                    if strict {
                        StepStatus::Fail
                    } else {
                        StepStatus::Pass
                    },
                    "{ctx}"
                );
                assert_eq!(last.lines.len(), 1, "{ctx}");
                let prefix = if strict {
                    "FAILED D4-LOG"
                } else {
                    "D4-LOG (report)"
                };
                assert!(
                    last.lines[0].starts_with(&format!("{prefix} [after steps]: log barrier o5-"))
                        && last.lines[0].contains(why)
                        && last.lines[0].ends_with("(O5, K-M5-58)"),
                    "{ctx}"
                );
                let st = runner.harness_stats();
                assert_eq!(
                    (st.log_barrier_count, st.log_barrier_failures),
                    (1, 1),
                    "{ctx}"
                );
                assert!((st.end_pause_seconds - 0.2).abs() < 1e-9, "{ctx}");
                std::fs::remove_dir_all(&dir).unwrap();
            }
        }
        let dev = "name: read/harness/o5dev\nmilestone: M3\nsteps:\n  - name: dev\n    request: { method: GET, path: /api/method/ok }\n    expect_same: [status, body]\n    deviation: DEV-1\n";
        let loaded = Loaded {
            path: PathBuf::from("scenarios/read/harness/o5dev.yaml"),
            rel: "read/harness/o5dev".into(),
            scenario: serde_yaml_ng::from_str(dev).unwrap(),
            generated: false,
        };
        // A DEV step (different response, forgiven) also fails strictly when the marker is not proven.
        let dir = o5_log_dir("o5dev");
        let log = dir.join("karat-serve.log");
        let karat = O5Karat {
            log: log.clone(),
            tasks: Arc::new(AtomicU64::new(0)),
            jobs: Arc::new(AtomicU64::new(0)),
            barrier: None,
            bus: AtomicU64::new(u64::MAX),
        };
        let ua = fake_server(fixed(200, r#"{"message":"beda"}"#, &[])).await;
        let ub = fake_server_head(karat.respond()).await;
        let cfg = |b: &str| Config {
            a: Target::new("oracle", &ua, "oracle.localhost").unwrap(),
            b: Target::new("karat", b, "karat.localhost").unwrap(),
            a_db: None,
            b_db: None,
            dump_dir: None,
            run_id: "1765180000".into(),
            timeout: Duration::from_secs(10),
            self_check: false,
        };
        let mut r =
            Runner::with_options(cfg(&ub), o5_opts(&log, true, Arc::new(AtomicU64::new(0))));
        let rep = r.run(&loaded).await;
        assert_eq!(rep.steps[0].status, StepStatus::Fail, "{:#?}", rep.steps);
        assert_eq!(rep.steps[0].deviation.as_deref(), Some("DEV-1"));
        assert!(
            rep.steps[0]
                .lines
                .iter()
                .any(|x| x.starts_with("FAILED D4-LOG [after steps]: log barrier o5-")),
            "{:#?}",
            rep.steps
        );
        // Failed marker request (Karat down): the message mentions the marker request.
        let mut r = Runner::with_options(
            cfg("http://127.0.0.1:9"),
            o5_opts(&log, true, Arc::new(AtomicU64::new(0))),
        );
        let rep = r.run(&loaded).await;
        assert_eq!(rep.steps[0].status, StepStatus::Fail, "{:#?}", rep.steps);
        assert!(
            rep.steps[0].lines.iter().any(|x| x
                .starts_with("FAILED D4-LOG [after steps]: log barrier o5-")
                && x.contains("marker request to karat failed")),
            "{:#?}",
            rep.steps
        );
        assert_eq!(r.harness_stats().log_barrier_failures, 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// H6 (acceptance 5.7): bodies 300 and 1,100 levels deep are captured and compared (in a thread with a large
    /// stack like `main.rs`); a different leaf still fails.
    #[test]
    fn deep_body_captured_and_compared() {
        crate::normalize::on_big_stack("test-runner-h6", || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            rt.block_on(async {
                for n in [300usize, 1_100] {
                    let deep = |leaf: &str| {
                        format!(
                            r#"{{"message":{{"name":"dalam-{n}","deep":{}"{leaf}"{}}}}}"#,
                            "[".repeat(n),
                            "]".repeat(n)
                        )
                    };
                    let respond = |leaf: &'static str| -> Respond {
                        let body = deep(leaf);
                        Arc::new(move |_: &str, target: &str| {
                            if target.starts_with("/api/method/deep") {
                                json_resp(200, &body, &[])
                            } else if target.contains(&format!("dalam-{n}")) {
                                json_resp(200, r#"{"message":"tertangkap"}"#, &[])
                            } else {
                                json_resp(404, r#"{"message":"capture hilang"}"#, &[])
                            }
                        })
                    };
                    let yaml = "name: read/harness/deep\nmilestone: M3\nsteps:\n  - name: deep\n    request: { method: GET, path: /api/method/deep }\n    expect_same: [status, body]\n    capture: { d: body.message.name }\n  - name: use capture\n    request: { method: GET, path: '/api/method/echo/${d}' }\n    expect_same: [status, body]\n";
                    let r = run_pair(respond("x"), respond("x"), yaml, false).await;
                    assert_eq!(
                        statuses(&r),
                        [StepStatus::Pass, StepStatus::Pass],
                        "{n}: {:#?}",
                        r.steps
                    );
                    assert!(
                        r.steps.iter().all(|s| s.lines.is_empty()),
                        "{n}: {:#?}",
                        r.steps
                    );
                    let r = run_pair(respond("x"), respond("y"), yaml, false).await;
                    assert_eq!(statuses(&r)[0], StepStatus::Fail, "{n}: {:#?}", r.steps);
                }
                // Deeper than the limit: compared as a string, with a WARNING.
                let too = format!(
                    "{}1{}",
                    "[".repeat(crate::normalize::MAX_JSON_DEPTH + 5),
                    "]".repeat(crate::normalize::MAX_JSON_DEPTH + 5)
                );
                let body: &'static str = Box::leak(too.into_boxed_str());
                let yaml = "name: read/harness/deep2\nmilestone: M3\nsteps:\n  - name: too deep\n    request: { method: GET, path: /api/method/deep }\n    expect_same: [status, body]\n";
                let r = run_pair(fixed(200, body, &[]), fixed(200, body, &[]), yaml, false).await;
                assert_eq!(statuses(&r), [StepStatus::Pass], "{:#?}", r.steps);
                assert!(
                    r.steps[0]
                        .lines
                        .iter()
                        .any(|l| l.starts_with("WARNING oracle: JSON body failed to parse")),
                    "{:#?}",
                    r.steps[0].lines
                );
            });
        })
        .unwrap();
    }

    /// H7: an HTTP-date header (`Last-Modified` of an nginx file) becomes `<HTTPDATE>`; its drift is limited by
    /// `ts_tolerance`.
    #[tokio::test]
    async fn httpdate_header_with_tolerance() {
        let file = |lm: &'static str, etag: &'static str| -> Respond {
            Arc::new(move |_: &str, _: &str| {
                (
                    200,
                    vec![
                        ("Content-Type".to_owned(), "text/plain".to_owned()),
                        ("Last-Modified".to_owned(), lm.to_owned()),
                        ("ETag".to_owned(), etag.to_owned()),
                    ],
                    "isi".to_owned(),
                )
            })
        };
        let yaml = |tol: u64| {
            format!(
                "name: read/harness/httpdate\nmilestone: M3\nts_tolerance: {tol}\nsteps:\n  - name: file\n    request: {{ method: GET, path: /files/a.txt }}\n    expect_same: [status, headers.last-modified, headers.etag, body]\n"
            )
        };
        let a = file("Fri, 11 Dec 2026 02:36:15 GMT", "\"6b1b6187-3\"");
        let b = file("Fri, 11 Dec 2026 02:36:39 GMT", "\"6b1b619f-3\"");
        let r = run_pair(a.clone(), b.clone(), &yaml(300), false).await;
        assert_eq!(statuses(&r), [StepStatus::Pass], "{:#?}", r.steps);
        let r = run_pair(a.clone(), b, &yaml(10), false).await;
        assert_eq!(statuses(&r), [StepStatus::Fail], "{:#?}", r.steps);
        assert!(
            r.steps[0]
                .lines
                .iter()
                .any(|l| l.contains("timestamp shifted by 24 seconds (limit 10)")),
            "{:#?}",
            r.steps[0].lines
        );
        // A different size in the ETag: fails even though the mtime is masked.
        let c = file("Fri, 11 Dec 2026 02:36:15 GMT", "\"6b1b6187-4\"");
        let r = run_pair(a, c, &yaml(300), false).await;
        assert_eq!(statuses(&r), [StepStatus::Fail], "{:#?}", r.steps);
    }

    /// M5-D18 h: `tolerance: { headers.retry-after: 5 }` makes 3600 vs 3599 (and the limit 3600 vs 3595) equal, but
    /// 3600 vs 60, 3600 vs 3594, and values that are not numbers are still different; without `tolerance` 3600 vs 3599
    /// fails. Also applies in a self-check; the header name is case-insensitive.
    #[tokio::test]
    async fn retry_after_with_tolerance() {
        let limited = |ttl: &'static str| -> Respond {
            Arc::new(move |_: &str, _: &str| {
                (
                    429,
                    vec![
                        ("Content-Type".to_owned(), "application/json".to_owned()),
                        ("Retry-After".to_owned(), ttl.to_owned()),
                    ],
                    r#"{"exc_type":"RateLimitExceededError"}"#.to_owned(),
                )
            })
        };
        let yaml = |expect: &str, tolerance: &str| {
            format!(
                "name: write/auth/rate\nmilestone: M5\nsteps:\n  - name: quota exhausted\n    request: {{ method: POST, path: /api/method/frappe.www.login.send_login_link }}\n    expect_same: [status, body, {expect}]\n{tolerance}"
            )
        };
        let tol5 = "    tolerance: { headers.retry-after: 5 }\n";
        let pass = |r: &ScenarioReport| statuses(r) == [StepStatus::Pass];
        let base = limited("3600");
        for (other, expect_pass) in [
            ("3600", true),
            ("3599", true),
            ("3595", true),
            ("3594", false),
            ("60", false),
            ("3599s", false),
            ("3.6e3", false),
        ] {
            let r = run_pair(
                base.clone(),
                limited(other),
                &yaml("headers.retry-after", tol5),
                false,
            )
            .await;
            assert_eq!(pass(&r), expect_pass, "{other}: {:#?}", r.steps);
        }
        // Without tolerance: 3599 is different (old behaviour, still strict).
        let r = run_pair(
            base.clone(),
            limited("3599"),
            &yaml("headers.retry-after", ""),
            false,
        )
        .await;
        assert_eq!(statuses(&r), [StepStatus::Fail], "{:#?}", r.steps);
        assert!(
            r.steps[0]
                .lines
                .iter()
                .any(|l| l.contains("retry-after") && l.contains("3599")),
            "{:#?}",
            r.steps[0].lines
        );
        // The header name in the tolerance is case-insensitive (`headers.Retry-After`).
        let r = run_pair(
            base.clone(),
            limited("3598"),
            &yaml(
                "headers.retry-after",
                "    tolerance: { headers.Retry-After: 5 }\n",
            ),
            false,
        )
        .await;
        assert!(pass(&r), "{:#?}", r.steps);
        // A self-check (both sides, server A and then B in order) uses the same rule.
        let r = run_pair(
            base.clone(),
            limited("3599"),
            &yaml("headers.retry-after", tol5),
            true,
        )
        .await;
        assert!(pass(&r), "{:#?}", r.steps);
        // Header on one side only: still different.
        let none: Respond = Arc::new(|_: &str, _: &str| {
            (
                429,
                vec![("Content-Type".to_owned(), "application/json".to_owned())],
                r#"{"exc_type":"RateLimitExceededError"}"#.to_owned(),
            )
        });
        let r = run_pair(base, none, &yaml("headers.retry-after", tol5), false).await;
        assert_eq!(statuses(&r), [StepStatus::Fail], "{:#?}", r.steps);
    }

    #[test]
    fn number_tolerance_per_leaf() {
        let path = ExpectPath::parse("body.n").unwrap();
        let doc = |v: Value| json!({ "body": { "n": v } });
        let aligned = |a: Value, b: Value, tol: u64| {
            let (da, mut db) = (doc(a), doc(b));
            align_within_tolerance(&da, &mut db, &path, tol);
            da == db
        };
        assert!(aligned(json!(10), json!(12), 2));
        assert!(!aligned(json!(10), json!(13), 2));
        assert!(aligned(json!(1.5), json!(1.0), 1));
        // Different kinds (number vs string) are not made equal.
        assert!(!aligned(json!(10), json!("10"), 2));
        assert!(aligned(json!("-3"), json!("-1"), 2));
        assert!(!aligned(json!(" 3"), json!("3"), 2));
        assert!(!aligned(json!("inf"), json!("inf "), 2));
        // Arrays per element; a different length is left as it is.
        assert!(aligned(json!(["1", "2"]), json!(["2", "3"]), 1));
        assert!(!aligned(json!(["1", "2"]), json!(["1"]), 1));
        assert!(!aligned(json!({"x": 1}), json!({"x": 2}), 5));
        // The path does not exist on one of the sides: nothing changes.
        let (da, mut db) = (json!({ "body": {} }), doc(json!(1)));
        align_within_tolerance(&da, &mut db, &path, 5);
        assert_eq!(db, doc(json!(1)));
        for (s, want) in [
            ("3600", Some(3600.0)),
            ("-1.25", Some(-1.25)),
            ("1.", None),
            (".5", None),
            ("1e3", None),
            ("", None),
            ("-", None),
            ("+1", None),
        ] {
            assert_eq!(plain_decimal(s), want, "{s}");
        }
    }

    /// G2-fix-c: `redis_check` with fake sources in oracle vs Karat (concurrent O4) and in a self-check (recording per
    /// side).
    #[tokio::test]
    async fn redis_check_difference_per_side() {
        use std::sync::atomic::{AtomicI64, Ordering};
        // G2-fix-c (request from handoff-s09 section 3): the number of elements of the key `<db>|<key>` is read before
        // and after the step per side; the differences are compared, not the absolute content (side B starts at 40).
        const YAML: &str = r#"
name: write/harness/rc
milestone: M5
vars:
  q: "insert_queue_for_Error Log"
steps:
  - name: 5xx
    request: { method: GET, path: /api/method/x }
    expect_same: [status]
    redis_check:
      - { key: "${q}" }
      - { key: "insert_queue_for_Error Log", delta: 1 }
      - { key: "rl:z", kind: zset }
"#;
        // `inc[side]` = list elements added per request on that side; `asked` = (side, command, key).
        let run = |inc: [i64; 2], self_check: bool, configured: bool| async move {
            let counts = Arc::new([AtomicI64::new(0), AtomicI64::new(40)]);
            let asked = Arc::new(std::sync::Mutex::new(Vec::<(usize, String, String)>::new()));
            let responder = |side: usize| -> Respond {
                let counts = counts.clone();
                Arc::new(move |_: &str, _: &str| {
                    counts[side].fetch_add(inc[side], Ordering::SeqCst);
                    (500, vec![], "x".to_owned())
                })
            };
            let (c2, log) = (counts.clone(), asked.clone());
            let fake: FakeRedis = Arc::new(move |side: usize, cmd: &str, key: &str| {
                log.lock()
                    .unwrap()
                    .push((side, cmd.to_owned(), key.to_owned()));
                Ok(if cmd == "ZCARD" {
                    7
                } else {
                    c2[side].load(Ordering::SeqCst)
                })
            });
            let mut opts = test_opts(None, None);
            if configured {
                opts.redis = [
                    Some(RedisSource::Fake(fake.clone())),
                    Some(RedisSource::Fake(fake)),
                ];
            }
            let (_, rep) = run_with(
                responder(0),
                responder(1),
                "write/harness/rc",
                YAML,
                self_check,
                opts,
            )
            .await;
            let asked = asked.lock().unwrap().clone();
            (rep, asked)
        };
        for self_check in [false, true] {
            let (r, asked) = run([1, 1], self_check, true).await;
            assert_eq!(
                statuses(&r),
                [StepStatus::Pass],
                "{self_check}: {:#?}",
                r.steps
            );
            // Twice (before, after) per entry per side, only LLEN/ZCARD.
            assert_eq!(asked.len(), 12, "{asked:?}");
            assert!(asked.iter().all(|(_, c, _)| c == "LLEN" || c == "ZCARD"));
            assert!(
                asked.contains(&(1, "ZCARD".to_owned(), "rl:z".to_owned())),
                "{asked:?}"
            );
            assert!(asked.contains(&(
                0,
                "LLEN".to_owned(),
                "insert_queue_for_Error Log".to_owned()
            )));
            // Side B does not write the queue: `same` and `delta: 1` both fail, the zset entry is still equal.
            let (r, _) = run([1, 0], self_check, true).await;
            assert_eq!(
                statuses(&r),
                [StepStatus::Fail],
                "{self_check}: {:#?}",
                r.steps
            );
            let lines = r.steps[0].lines.join("\n");
            let b = if self_check { "oracle#2" } else { "karat" };
            assert!(
                lines.contains(&format!(
                    "redis_check `${{q}}` (LLEN): difference oracle=1 {b}=0"
                )) || lines.contains("redis_check `${q}` (LLEN): difference oracle=1"),
                "{lines}"
            );
            assert!(lines.contains(", expected 1"), "{lines}");
            assert!(!lines.contains("rl:z"), "{lines}");
            // Both sides write two: `same` passes, `delta: 1` fails.
            let (r, _) = run([2, 2], self_check, true).await;
            assert_eq!(
                statuses(&r),
                [StepStatus::Fail],
                "{self_check}: {:#?}",
                r.steps
            );
            let lines = r.steps[0].lines.join("\n");
            assert!(
                lines.contains("difference oracle=2") && lines.contains("=2, expected 1"),
                "{lines}"
            );
            assert_eq!(lines.matches("redis_check").count(), 1, "{lines}");
            // Without a Redis source: fails with a message instead of passing silently.
            let (r, _) = run([1, 1], self_check, false).await;
            assert_eq!(
                statuses(&r),
                [StepStatus::Fail],
                "{self_check}: {:#?}",
                r.steps
            );
            assert!(
                r.steps[0]
                    .lines
                    .iter()
                    .any(|l| l.contains("not configured")),
                "{:#?}",
                r.steps
            );
        }
    }

    #[test]
    fn compare_redis_read_error_is_reported() {
        use crate::scenario::{RedisCheck, RedisDelta, RedisKind};
        let c = RedisCheck {
            key: "k".into(),
            kind: RedisKind::List,
            delta: RedisDelta::Same,
        };
        let l = Labels {
            a: "oracle",
            b: "karat",
        };
        assert!(compare_redis(&c, [Ok(3), Ok(3)], l).is_empty());
        assert_eq!(
            compare_redis(&c, [Err("putus".into()), Ok(0)], l),
            ["redis_check `k` (LLEN) in oracle: putus"]
        );
        assert_eq!(
            redis_deltas(vec![Ok(5), Err("x".into())], vec![Ok(7), Ok(1)]),
            [Ok(2), Err("before step: x".to_owned())]
        );
    }

    /// H2 (acceptance.md 7.4): `fs_check` with a fake source per side, path from `capture`,
    /// equal/different/missing/error, and a self-check (the state is recorded per side right after the step of that
    /// side).
    #[tokio::test]
    async fn fs_check_with_fake_source() {
        use crate::fsdiff::{FakeFs, FsSource};
        use std::sync::Mutex;
        const HA: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
        const HB: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        const YAML: &str = r#"
name: write/harness/x
milestone: M3
steps:
  - name: upload
    request: { method: POST, path: /api/method/upload_file }
    expect_same: [status, body]
    capture:
      disk: { path: body.message.file_url, regex: '^/private/files/(.+)$' }
    fs_check:
      - { path: "private/files/${disk}" }
      - { path: "public/files/${disk}", absent: true }
"#;
        let upload: Respond = Arc::new(|_: &str, _: &str| {
            (
                200,
                vec![("Content-Type".to_owned(), "application/json".to_owned())],
                r#"{"message":{"file_url":"/private/files/e2e-x.txt"}}"#.to_owned(),
            )
        });
        // `karat` = state of private/files/e2e-x.txt on side 1; side 0 always contains HA. The requested paths are
        // recorded.
        let run = |karat: Result<Option<&'static str>, &'static str>, self_check: bool| {
            let asked = Arc::new(Mutex::new(Vec::<(usize, String)>::new()));
            let log = asked.clone();
            let fake: FakeFs = Arc::new(move |side: usize, rel: &str| {
                log.lock().unwrap().push((side, rel.to_owned()));
                if rel != "private/files/e2e-x.txt" {
                    return Ok(None);
                }
                match (side, karat) {
                    (0, _) => Ok(Some(HA.to_owned())),
                    (_, Ok(h)) => Ok(h.map(str::to_owned)),
                    (_, Err(e)) => Err(e.to_owned()),
                }
            });
            let mut opts = test_opts(None, None);
            opts.fs = [
                Some(FsSource::Fake(fake.clone())),
                Some(FsSource::Fake(fake)),
            ];
            let upload = upload.clone();
            async move {
                let (_, rep) = run_with(
                    upload.clone(),
                    upload,
                    "write/harness/x",
                    YAML,
                    self_check,
                    opts,
                )
                .await;
                let asked = asked.lock().unwrap().clone();
                (rep, asked)
            }
        };

        let (r, asked) = run(Ok(Some(HA)), false).await;
        assert_eq!(statuses(&r), [StepStatus::Pass], "{:#?}", r.steps);
        for side in 0..2 {
            assert!(
                asked.contains(&(side, "private/files/e2e-x.txt".to_owned())),
                "{asked:?}"
            );
            assert!(
                asked.contains(&(side, "public/files/e2e-x.txt".to_owned())),
                "{asked:?}"
            );
        }

        let (r, _) = run(Ok(Some(HB)), false).await;
        assert_eq!(statuses(&r), [StepStatus::Fail], "{:#?}", r.steps);
        assert!(
            r.steps[0]
                .lines
                .iter()
                .any(|l| l.starts_with("fs[private/files/${disk}]: oracle=")),
            "{:#?}",
            r.steps[0].lines
        );

        let (r, _) = run(Ok(None), false).await;
        assert_eq!(statuses(&r), [StepStatus::Fail], "{:#?}", r.steps);
        assert!(
            r.steps[0]
                .lines
                .iter()
                .any(|l| l == "fs[private/files/${disk}] in karat: expected present, got absent"),
            "{:#?}",
            r.steps[0].lines
        );

        let (r, _) = run(Err("docker compose exec failed"), false).await;
        assert_eq!(statuses(&r), [StepStatus::Fail], "{:#?}", r.steps);
        assert!(
            r.steps[0]
                .lines
                .iter()
                .any(|l| l
                    == "fs_check `private/files/${disk}` in karat: docker compose exec failed"),
            "{:#?}",
            r.steps[0].lines
        );

        // Self-check: both sides oracle, the state is recorded per side; equal = passes, different = fails.
        let (r, asked) = run(Ok(Some(HA)), true).await;
        assert_eq!(statuses(&r), [StepStatus::Pass], "{:#?}", r.steps);
        assert_eq!(
            asked.iter().filter(|(s, _)| *s == 1).count(),
            2,
            "{asked:?}"
        );
        let (r, _) = run(Ok(Some(HB)), true).await;
        assert_eq!(statuses(&r), [StepStatus::Fail], "{:#?}", r.steps);
    }

    /// Repeat of the G4 dress rehearsal (R2 `20261220T004710Z`): an `activate_scheduler` scenario is delayed when the
    /// tick of the oracle's scheduler (a multiple of 240 Unix seconds) is less than 30 s away or less than 8 s ago;
    /// otherwise no delay.
    #[test]
    fn scheduler_tick_wait_stays_away_from_tick() {
        let base = 1_797_729_120.0; // 2026-12-20 01:12:00 UTC, a multiple of 240.
        assert_eq!(base % 240.0, 0.0);
        let secs = |d: Option<Duration>| d.map(|d| (d.as_secs_f64() * 10.0).round() / 10.0);
        // Exactly at the tick boundary and just after it: wait until 8 s after the tick.
        assert_eq!(secs(scheduler_tick_wait(base)), Some(8.0));
        assert_eq!(secs(scheduler_tick_wait(base + 3.0)), Some(5.0));
        // Safe window: from 8 s after a tick until 30 s before the next tick.
        assert_eq!(scheduler_tick_wait(base + 8.0), None);
        assert_eq!(scheduler_tick_wait(base + 100.0), None);
        assert_eq!(scheduler_tick_wait(base + 210.0), None);
        // Next tick < 30 s away: wait until 8 s after the next tick.
        assert_eq!(secs(scheduler_tick_wait(base + 215.0)), Some(33.0));
        assert_eq!(secs(scheduler_tick_wait(base + 239.5)), Some(8.5));
        // R2: the tick 01:08:00 UTC falls in the scenario's window; a start 2 s before the tick is now delayed.
        assert_eq!(secs(scheduler_tick_wait(base - 242.0)), Some(10.0));
        // Longest delay 38 s.
        assert!((0..2400).all(|i| {
            scheduler_tick_wait(base + f64::from(i) / 10.0)
                .is_none_or(|d| d <= SCHEDULER_TICK_BEFORE + SCHEDULER_TICK_AFTER)
        }));
    }
}
