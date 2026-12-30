//! Scheduler (FR-JOB-3, M5-D9 d): port of `frappe/utils/scheduler.py` (`start_scheduler`, `sleep_duration`,
//! `enqueue_events_for_all_sites`, `enqueue_events_for_site`, `enqueue_events`, `is_scheduler_inactive`) and
//! `core/doctype/scheduled_job_type/scheduled_job_type.py:ScheduledJobType.enqueue` for `karat schedule` and
//! `karat dev`.
//!
//! One tick per site (the site order is shuffled as upstream):
//!
//! 1. **Leader lease** per site in the `redis_queue` Redis (key `<db>|karat:sched:leader`, M5-D9 d and e):
//!    `L = max(3 × tick, 10 seconds)`; taken if empty or expired, extended if the token is our own. A process that is
//!    not the leader skips the site (standby; DEV-53: a second `bench schedule` exits at once because of the
//!    non-blocking FileLock, `utils/scheduler.py:35-53`). The logical expiry uses the caller's clock (`Clock`, the same
//!    clock that fills the slots), so that `FixedClock` tests are deterministic; `PEXPIRE` only cleans up. Assumption:
//!    the clocks of the scheduler processes of one deployment are in sync (NTP), as for cron scheduling itself.
//! 2. **Inactive** (`is_scheduler_inactive`): the site config is read again from its file at every tick
//!    (`maintenance_mode`, `pause_scheduler`, `disable_scheduler`) and `enable_scheduler` is read directly from
//!    `tabSingles` (not from the System Settings cache), so `karat scheduler disable` takes effect at the next tick. A
//!    site whose gate is closed ([`site_gate`], FR-CLI-12) is skipped too.
//! 3. SJTs with `stopped = 0` (`frappe.get_all(..., fields="*")`) are shuffled; per SJT
//!    `get_next_execution(last_execution or creation)` is compared with `now_datetime()` in the system zone.
//!    Unported/Permanent methods of the manifest are skipped with one WARN per process (STUB S-JOB-01,
//!    [`crate::manifest`]). `CroniterBadCronError` is logged as "Invalid Job on {site} - {name}" and the tick continues
//!    (upstream); `CroniterBadDateError` is logged and the tick continues (DEV-52; upstream stops the remaining SJTs of
//!    the site in that tick); any other error (e.g. `croniter(None)`, `QueueOverloaded`, DB) ends the site in that tick
//!    with the log "Exception in Enqueue Events for Site {site}" as upstream.
//! 4. **Atomic slot** (the script `enqueue_scheduled`): one Lua script checks the lease token again (an old leader that
//!    wakes up after the lease was taken does not enqueue), then the dedup `is_job_in_queue` (`scheduled_job||<name>`
//!    with status queued/started: upstream's log "Skipped queueing ..."), then the slot guard
//!    `<db>|karat:sched:slot:<sjt>` (slot = `next_execution`), then pushes like `enqueue.lua` (the content of that
//!    script is used as is). The slot guard only rejects a slot whose job ended after the DB state of the tick was read
//!    (a stale view of `last_execution`; the counter `<db>|karat:sched:ended`, G3D-1/K-M5-53). Otherwise the semantics
//!    are upstream's: a job that failed or was abandoned before Start, was deleted from the queue, or a
//!    `last_execution` that moved back after a restore is enqueued again at the next tick. Late slots are merged as
//!    upstream (`last_execution` is filled when the job starts). The envelope is the same as
//!    `frappe.enqueue(run_scheduled_job, queue=get_queue_name(), job_type=method, job_id=rq_job_id,
//!    scheduled_job_type=name)` as Administrator.
//!
//! The log lines (target `scheduler`, JSON in `karat schedule`) are used by the black-box test of acceptance 3
//! (`crates/karat-cli/tests/scheduler_two_procs.rs`): "leader lease taken", "leader lease lost",
//! "slot enqueued", "slot rejected by the lease", "Skipped queueing ...", "slot already enqueued".

use crate::cron::CronError;
use crate::manifest;
use crate::queue::{JobsError, JobsRedis, RedisClients, Script, now_ms, redis_queue_url};
use crate::sjt::{self, RUN_SCHEDULED_JOB, SjtError};
use karat_core::clock::{Clock, DEFAULT_TIME_ZONE, utc_to_zone};
use karat_core::config::SiteConfig;
use karat_core::jobs::{
    JobEnvelope, QueueName, RQ_JOB_FAILURE_TTL, RQ_RESULTS_TTL, create_job_id, max_queued_jobs,
};
use karat_core::{BoxFuture, Site};
use karat_http::{AppState, GateState, site_gate};
use serde_json::{Map, Value as Json};
use std::collections::HashMap;
use std::future::Future;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use time::{OffsetDateTime, PrimitiveDateTime};

/// `DEFAULT_SCHEDULER_TICK = 4 * 60`.
pub const DEFAULT_SCHEDULER_TICK: u64 = 4 * 60;
/// The lower limit of L (M5-D9 d).
pub const MIN_LEASE_MS: u64 = 10_000;
/// The lifetime of a slot key (seconds). The slot guard only guards against a stale view of `last_execution` (the job
/// of that slot ended after the DB state was read, [`ENQUEUE_SCHEDULED`]); the lifetime of the key only cleans up, it
/// is not part of the semantics.
pub const SLOT_TTL_SECS: u64 = 86_400;
/// The user of the scheduler process's `frappe.connect()`.
const SCHEDULER_USER: &str = "Administrator";

/// The leader lease script (M5-D9 d).
///
/// ARGV: 1 lease key, 2 token, 3 now (ms), 4 L (ms), 5 cleanup lifetime (ms).
/// Result: `{code, previous holder}`; code 1 extended (own token), 2 taken (empty or expired),
/// 0 held by another process.
pub const LEASE: Script = Script {
    name: "sched_lease",
    src: r"
local k, tok = ARGV[1], ARGV[2]
local now, lease, gc = tonumber(ARGV[3]), tonumber(ARGV[4]), tonumber(ARGV[5])
local cur = redis.call('HGET', k, 'token')
local exp = tonumber(redis.call('HGET', k, 'exp') or '0')
if cur == tok then
  redis.call('HSET', k, 'exp', tostring(now + lease))
  redis.call('PEXPIRE', k, gc)
  return {1, cur}
end
if (not cur) or exp < now then
  redis.call('HSET', k, 'token', tok, 'exp', tostring(now + lease), 'since', tostring(now))
  redis.call('PEXPIRE', k, gc)
  return {2, cur or ''}
end
return {0, cur}
",
};

/// Release the lease if it still belongs to the token (warm shutdown). ARGV: 1 lease key, 2 token. Result 1/0.
pub const RELEASE: Script = Script {
    name: "sched_release",
    src: r"
if redis.call('HGET', ARGV[1], 'token') == ARGV[2] then
  redis.call('DEL', ARGV[1])
  return 1
end
return 0
",
};

/// The atomic slot script: `enqueue.lua` wrapped in a function (its ARGV are parameters), preceded by the lease check,
/// the dedup, and the slot guard.
///
/// The slot guard (G3D-1, K-M5-53) only applies to the window of a stale view of `last_execution`: the slot key holds
/// `<slot>` as long as the job of that slot has not ended, then `<slot>:<n>` once that job ends (`finish.lua`, or
/// `reap.lua` when it is abandoned), with `n` = `INCR <db>|karat:sched:ended`. The scheduler reads that counter before
/// the DB state ([`SiteSnapshot::ended_seq`]). If `n` is greater than the value that was read, the job of that slot
/// ended after the DB state was read. The `last_execution` that the job wrote at Start (committed before the job ended)
/// may not be visible yet, so the same slot is not enqueued again. Otherwise the script follows upstream
/// (`ScheduledJobType.enqueue`: only `is_event_due()` and `is_job_in_queue()`). A job that failed or was abandoned
/// before Start, was deleted from the queue, or a slot computed from a restored `last_execution` (restore) is enqueued
/// again at the next tick. An `n` above the current counter (the counter was lost) does not guard.
///
/// ARGV: 1 lease key, 2 token, 3 now (ms), 4 slot key, 5 slot (ms), 6 slot TTL (seconds), 7 key of the end counter, 8
/// the counter value read before the DB state, 9.. the ARGV of `enqueue.lua` (9 queue prefix, 10 job id, ...). After
/// the push, the job hash gets `sched_slot_key`, `sched_slot`, `sched_ended_key` (read by `finish.lua` and `reap.lua`;
/// a normal `enqueue.lua` drops them). Result: -1 the lease does not belong to the token, -2 the job is still
/// queued/started, -3 the slot was already enqueued and the view is stale, otherwise the queue length after the push.
pub const ENQUEUE_SCHEDULED: Script = Script {
    name: "enqueue_scheduled",
    src: concat!(
        "local function enqueue_job(ARGV)\n",
        include_str!("lua/enqueue.lua"),
        r"
end
local cur = redis.call('HGET', ARGV[1], 'token')
local exp = tonumber(redis.call('HGET', ARGV[1], 'exp') or '0')
if cur ~= ARGV[2] or exp < tonumber(ARGV[3]) then
  return -1
end
local jk = ARGV[9] .. 'job:' .. ARGV[10]
local st = redis.call('HGET', jk, 'status')
if st == 'queued' or st == 'started' then
  return -2
end
local stored = redis.call('GET', ARGV[4])
if stored then
  local s, n = string.match(stored, '^(%-?%d+):(%d+)$')
  if s and tonumber(s) >= tonumber(ARGV[5]) then
    n = tonumber(n)
    local now_n = tonumber(redis.call('GET', ARGV[7]) or '0') or 0
    if n > tonumber(ARGV[8]) and n <= now_n then
      return -3
    end
  end
end
redis.call('SET', ARGV[4], ARGV[5], 'EX', ARGV[6])
local args = {}
for i = 9, #ARGV do
  args[#args + 1] = ARGV[i]
end
local len = enqueue_job(args)
redis.call('HSET', jk, 'sched_slot_key', ARGV[4], 'sched_slot', ARGV[5], 'sched_ended_key', ARGV[7])
return len
"
    ),
};

/// A scheduler error.
#[derive(Debug, thiserror::Error)]
pub enum SchedError {
    #[error("invalid scheduler_tick_interval {0} (must be > 0)")]
    BadTick(i64),
    #[error("karat schedule: no site to serve")]
    NoSites,
    #[error(transparent)]
    Jobs(#[from] JobsError),
    #[error("{0}")]
    Other(String),
}

/// `get_scheduler_tick()`: `cint(conf.scheduler_tick_interval) or DEFAULT_SCHEDULER_TICK` from `common_site_config`
/// (`frappe.get_conf()` without a site). A negative value is rejected (upstream: `time.sleep` of a negative value is a
/// `ValueError` at the first tick).
pub fn get_scheduler_tick(common: &SiteConfig) -> Result<u64, SchedError> {
    let n = common
        .get("scheduler_tick_interval")
        .map_or(0, karat_core::pystr::cint);
    match n {
        0 => Ok(DEFAULT_SCHEDULER_TICK),
        n if n < 0 => Err(SchedError::BadTick(n)),
        n => Ok(u64::try_from(n).unwrap_or(DEFAULT_SCHEDULER_TICK)),
    }
}

/// `sleep_duration(tick)`: the default tick of 240 is aligned to multiples of 4 minutes of the UTC clock
/// (`now.replace(second=0) + timedelta(minutes=left_minutes)`, including the microseconds as upstream); any other tick
/// is used as is.
pub fn sleep_duration(tick: u64, now_utc: OffsetDateTime) -> Duration {
    if tick != DEFAULT_SCHEDULER_TICK {
        return Duration::from_secs(tick);
    }
    let minutes = tick / 60;
    let left = minutes - u64::from(now_utc.minute()) % minutes;
    let base = now_utc.replace_second(0).unwrap_or(now_utc);
    let next = base + time::Duration::minutes(i64::try_from(left).unwrap_or(4));
    let d = next - now_utc;
    Duration::try_from(d).unwrap_or(Duration::ZERO)
}

/// L = max(3 × tick, 10 seconds) (ms).
pub fn lease_ms(tick: u64) -> u64 {
    tick.saturating_mul(3_000).max(MIN_LEASE_MS)
}

/// The prefix of the scheduler keys of the DB `db` (`<db>|karat:sched:`).
pub fn sched_prefix(db: &str) -> String {
    format!("{db}|karat:sched:")
}

/// The leader lease key of the DB `db`.
pub fn leader_key(db: &str) -> String {
    format!("{}leader", sched_prefix(db))
}

/// The slot key of the SJT `name` of the DB `db`.
pub fn slot_key(db: &str, name: &str) -> String {
    format!("{}slot:{name}", sched_prefix(db))
}

/// The pattern of all slot keys of the DB `db` (dropped by `karat restore`/`partial-restore`, G3D-1).
pub fn slot_pattern(db: &str) -> String {
    format!("{}slot:*", sched_prefix(db))
}

/// The end counter of scheduled jobs of the DB `db` (`INCR` in `finish.lua`/`reap.lua`, read before the DB state;
/// G3D-1).
pub fn ended_key(db: &str) -> String {
    format!("{}ended", sched_prefix(db))
}

/// The slot value for the guard: ms epoch of the naive wall clock (monotonic within one zone).
pub fn slot_ms(slot: PrimitiveDateTime) -> i64 {
    let ns = slot.assume_utc().unix_timestamp_nanos() / 1_000_000;
    i64::try_from(ns).unwrap_or(i64::MAX)
}

/// The lease result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lease {
    /// The own token was extended.
    Renewed,
    /// Taken; `previous` = the token of the previous holder (empty if there was none).
    Acquired { previous: String },
    /// Held by another process.
    Held { holder: String },
}

impl Lease {
    pub fn is_leader(&self) -> bool {
        !matches!(self, Lease::Held { .. })
    }
}

/// The result of the slot script.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlotOutcome {
    /// Pushed; the queue length afterwards.
    Enqueued(u64),
    /// The lease token no longer belongs to the caller.
    LeaseLost,
    /// `is_job_in_queue`: the job of the SJT is still queued/started.
    InQueue,
    /// This slot (or a newer one) was already enqueued and its job ended after the DB state was read (a stale view of
    /// `last_execution`).
    SlotTaken,
}

/// The scheduler Redis of one DB (the queue Redis `redis_queue`).
#[derive(Clone)]
pub struct SchedRedis {
    pub redis: Arc<JobsRedis>,
    pub db: String,
}

fn int_of(v: &redis::Value) -> Option<i64> {
    match v {
        redis::Value::Int(n) => Some(*n),
        redis::Value::BulkString(b) => std::str::from_utf8(b).ok()?.parse().ok(),
        redis::Value::SimpleString(s) => s.parse().ok(),
        _ => None,
    }
}

fn str_of(v: &redis::Value) -> Option<String> {
    match v {
        redis::Value::BulkString(b) => String::from_utf8(b.clone()).ok(),
        redis::Value::SimpleString(s) => Some(s.clone()),
        redis::Value::Int(n) => Some(n.to_string()),
        _ => None,
    }
}

fn bad(script: &str, v: &redis::Value) -> JobsError {
    JobsError::Response(format!("unknown {script} reply: {v:?}"))
}

/// `cint(conf.<key>) or default` (the registry TTLs of `enqueue`).
fn conf_ttl(conf: &SiteConfig, key: &str, default: u64) -> i64 {
    match conf.int(key) {
        Some(n) if n != 0 => n,
        _ => i64::try_from(default).unwrap_or(i64::MAX),
    }
}

impl SchedRedis {
    pub fn new(redis: Arc<JobsRedis>, db: impl Into<String>) -> Self {
        Self {
            redis,
            db: db.into(),
        }
    }

    /// Take or extend the lease.
    pub async fn lease(&self, token: &str, now_ms: u64, lease_ms: u64) -> Result<Lease, JobsError> {
        let gc = lease_ms.saturating_mul(2).saturating_add(60_000);
        let args = [
            leader_key(&self.db),
            token.to_owned(),
            now_ms.to_string(),
            lease_ms.to_string(),
            gc.to_string(),
        ];
        let v = self.redis.eval(&LEASE, &args).await?;
        let redis::Value::Array(items) = &v else {
            return Err(bad("sched_lease", &v));
        };
        let code = items.first().and_then(int_of);
        let other = items.get(1).and_then(str_of).unwrap_or_default();
        match code {
            Some(1) => Ok(Lease::Renewed),
            Some(2) => Ok(Lease::Acquired { previous: other }),
            Some(0) => Ok(Lease::Held { holder: other }),
            _ => Err(bad("sched_lease", &v)),
        }
    }

    /// Release the lease if it still belongs to `token`.
    pub async fn release(&self, token: &str) -> Result<bool, JobsError> {
        let v = self
            .redis
            .eval(&RELEASE, &[leader_key(&self.db), token.to_owned()])
            .await?;
        Ok(int_of(&v) == Some(1))
    }

    /// The current lease holder (tests and `karat scheduler status -v`).
    pub async fn holder(&self) -> Result<Option<String>, JobsError> {
        let mut c = redis::cmd("HGET");
        c.arg(leader_key(&self.db)).arg("token");
        self.redis.query(&c).await
    }

    /// A scheduler process holds a lease that has not expired (counterpart of the file lock in
    /// `is_schduler_process_running`).
    pub async fn running(&self, now_ms: u64) -> Result<bool, JobsError> {
        let mut c = redis::cmd("HGET");
        c.arg(leader_key(&self.db)).arg("exp");
        let exp: Option<u64> = self.redis.query(&c).await?;
        Ok(exp.is_some_and(|exp| exp >= now_ms))
    }

    /// The value of the end counter of scheduled jobs ([`ended_key`]); read before the DB state of the tick (0 if it
    /// does not exist).
    pub async fn ended_seq(&self) -> Result<u64, JobsError> {
        let mut c = redis::cmd("GET");
        c.arg(ended_key(&self.db));
        let v: Option<u64> = self.redis.query(&c).await?;
        Ok(v.unwrap_or(0))
    }

    /// Drop all slot keys of this DB (`karat restore`/`partial-restore`: a restored `last_execution` makes the stored
    /// slots stale; G3D-1, K-M5-53). Result: the number of keys dropped.
    pub async fn purge_slots(&self) -> Result<u64, JobsError> {
        let mut cursor = 0u64;
        let mut n = 0u64;
        loop {
            let mut c = redis::cmd("SCAN");
            c.arg(cursor)
                .arg("MATCH")
                .arg(slot_pattern(&self.db))
                .arg("COUNT")
                .arg(1000);
            let (next, keys): (u64, Vec<String>) = self.redis.query(&c).await?;
            if !keys.is_empty() {
                let mut d = redis::cmd("DEL");
                for k in &keys {
                    d.arg(k);
                }
                n += self.redis.query::<u64>(&d).await?;
            }
            if next == 0 {
                return Ok(n);
            }
            cursor = next;
        }
    }

    /// The length of the queue `queue` (`_check_queue_size`).
    pub async fn queue_len(&self, queue: QueueName) -> Result<u64, JobsError> {
        let mut c = redis::cmd("LLEN");
        c.arg(format!(
            "{}q:{}",
            crate::queue::prefix(&self.db),
            queue.as_str()
        ));
        self.redis.query(&c).await
    }

    /// The atomic slot script for `env` (see [`ENQUEUE_SCHEDULED`]); `seen` = [`SiteSnapshot::ended_seq`].
    #[allow(clippy::too_many_arguments)]
    pub async fn enqueue_slot(
        &self,
        token: &str,
        now_ms: u64,
        sjt: &str,
        slot: i64,
        seen: u64,
        env: &JobEnvelope,
        result_ttl: i64,
        failure_ttl: i64,
    ) -> Result<SlotOutcome, JobsError> {
        let raw = serde_json::to_string(env)
            .map_err(|e| JobsError::Response(format!("job envelope cannot be serialized: {e}")))?;
        let mut args = vec![
            leader_key(&self.db),
            token.to_owned(),
            now_ms.to_string(),
            slot_key(&self.db, sjt),
            slot.to_string(),
            SLOT_TTL_SECS.to_string(),
            ended_key(&self.db),
            seen.to_string(),
            crate::queue::prefix(&self.db),
            env.id.0.clone(),
            env.queue.as_str().to_owned(),
            if env.at_front { "1" } else { "0" }.to_owned(),
            raw,
            now_ms.to_string(),
            result_ttl.to_string(),
            failure_ttl.to_string(),
        ];
        args.extend(QueueName::ALL.iter().map(|q| q.as_str().to_owned()));
        let v = self.redis.eval(&ENQUEUE_SCHEDULED, &args).await?;
        match int_of(&v) {
            Some(-1) => Ok(SlotOutcome::LeaseLost),
            Some(-2) => Ok(SlotOutcome::InQueue),
            Some(-3) => Ok(SlotOutcome::SlotTaken),
            Some(n) if n >= 0 => Ok(SlotOutcome::Enqueued(u64::try_from(n).unwrap_or(0))),
            _ => Err(bad("enqueue_scheduled", &v)),
        }
    }
}

/// One `tabScheduled Job Type` row (`stopped = 0`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SjtRow {
    pub name: String,
    pub method: String,
    pub frequency: Option<String>,
    pub cron_format: Option<String>,
    pub last_execution: Option<PrimitiveDateTime>,
    pub creation: Option<PrimitiveDateTime>,
}

/// The site state that is read at every tick.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SiteSnapshot {
    /// `System Settings.enable_scheduler` from `tabSingles`.
    pub enable_scheduler: bool,
    /// `System Settings.time_zone` (`get_system_timezone`: empty = Asia/Kolkata).
    pub time_zone: Option<String>,
    pub jobs: Vec<SjtRow>,
    /// The input of `schedule_jobs_based_on_activity` (only read if `dormant_days` > 0).
    pub activity: Activity,
    /// The value of [`SchedRedis::ended_seq`] read BEFORE the DB rows above (the guard against a stale view, G3D-1).
    /// The state provider does not fill it; [`Scheduler`] fills it itself.
    pub ended_seq: u64,
}

/// Domain Frappe Cloud (`utils/frappecloud.py:FRAPPE_CLOUD_DOMAINS`).
pub const FRAPPE_CLOUD_DOMAINS: [&str; 4] =
    ["frappe.cloud", "erpnext.com", "frappehr.com", "frappe.dev"];

/// The input of `utils/scheduler.py:schedule_jobs_based_on_activity` from the DB.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Activity {
    /// `cint(System Settings.dormant_days)`.
    pub dormant_days: i64,
    /// The latest `User.last_active` (`get_value("User", {}, "last_active", order_by="last_active desc")`).
    pub last_active: Option<PrimitiveDateTime>,
    /// The latest `Scheduled Job Log.creation` (`_get_last_creation_timestamp`).
    pub last_job_log: Option<PrimitiveDateTime>,
}

/// `utils/scheduler.py:schedule_jobs_based_on_activity` + `is_dormant`: `false` = a dormant site that has already run a
/// job in the last 24 hours, so this tick enqueues nothing. `is_dormant` only applies to sites with a Frappe Cloud
/// domain (`on_frappecloud`) without `developer_mode`. `now_local` = `now_datetime()` in the system zone. The cache
/// `@redis_cache(ttl=3600)` of `is_dormant` is not replicated (read at every tick; the threshold is in days).
pub fn schedule_based_on_activity(
    site: &str,
    conf: &SiteConfig,
    act: &Activity,
    now_local: PrimitiveDateTime,
) -> bool {
    let on_frappecloud = FRAPPE_CLOUD_DOMAINS.iter().any(|d| site.ends_with(d));
    if conf.truthy("developer_mode") || !on_frappecloud {
        return true;
    }
    let threshold = act.dormant_days.saturating_mul(86400);
    if threshold == 0 {
        return true;
    }
    let dormant = match act.last_active {
        None => true,
        Some(t) => (now_local - t).whole_seconds() >= threshold,
    };
    if !dormant {
        return true;
    }
    match act.last_job_log {
        None => true,
        Some(t) => (now_local - t).whole_seconds() >= 86400,
    }
}

/// The reason why the site is inactive (`is_scheduler_inactive`), `None` = active. `conf` = the site config that was
/// read again.
pub fn inactive_reason(conf: &SiteConfig, snap: &SiteSnapshot) -> Option<&'static str> {
    if conf.truthy("maintenance_mode") {
        return Some("maintenance_mode");
    }
    if conf.truthy("pause_scheduler") {
        return Some("pause_scheduler");
    }
    if conf.truthy("disable_scheduler") {
        return Some("disable_scheduler");
    }
    if !snap.enable_scheduler {
        return Some("enable_scheduler");
    }
    None
}

/// The decision per SJT in one tick.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    /// Due; `slot` = `next_execution` (naive, system zone).
    Due {
        slot: PrimitiveDateTime,
    },
    NotDue,
    /// Due, but the method is Unported/Permanent (S-JOB-01).
    Skipped(manifest::Status),
    /// `CroniterBadCronError` (upstream: log, then continue).
    BadCron(String),
    /// `CroniterBadDateError` (DEV-52: log, then continue).
    BadDate(String),
    /// Any other error: the remaining SJTs of the site are skipped in this tick (upstream `log_exc`).
    Abort(String),
}

/// `ScheduledJobType.is_event_due()` + the manifest for one row.
pub fn decide(
    site: &str,
    row: &SjtRow,
    now_local: PrimitiveDateTime,
    interval: Option<&Json>,
) -> Decision {
    let base = row.last_execution.or(row.creation).unwrap_or(now_local);
    let next = match sjt::get_next_execution(
        site,
        row.frequency.as_deref(),
        row.cron_format.as_deref().filter(|c| !c.is_empty()),
        base,
        interval,
    ) {
        Ok(n) => n.next,
        Err(SjtError::Cron(e)) if e.is_bad_cron() => return Decision::BadCron(e.to_string()),
        Err(SjtError::Cron(e @ CronError::BadDate(_))) => {
            return Decision::BadDate(e.to_string());
        }
        Err(e) => return Decision::Abort(format!("{}: {e}", e.qualified_name())),
    };
    if !sjt::is_event_due(next, now_local) {
        return Decision::NotDue;
    }
    match manifest::status_of(&row.method) {
        // STUB S-JOB-01: Unported/Permanent methods are not enqueued (upstream enqueues every SJT that is due).
        Some(st) if st.is_skipped() => Decision::Skipped(st),
        _ => Decision::Due { slot: next },
    }
}

/// An xorshift64* shuffler (order of sites and SJTs, `random.shuffle`); the seed comes from std's `RandomState`.
#[derive(Debug, Clone)]
pub struct Shuffler(u64);

impl Shuffler {
    pub fn new(seed: u64) -> Self {
        Self(seed | 1)
    }

    /// A random seed per process.
    pub fn from_entropy() -> Self {
        use std::hash::{BuildHasher, Hasher};
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u32(std::process::id());
        Self::new(h.finish())
    }

    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// Fisher-Yates.
    pub fn shuffle<T>(&mut self, v: &mut [T]) {
        for i in (1..v.len()).rev() {
            let bound = u64::try_from(i + 1).unwrap_or(u64::MAX);
            let j = usize::try_from(self.next_u64() % bound).unwrap_or(0);
            v.swap(i, j);
        }
    }
}

/// The summary of one tick of one site (tests and debug log).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SiteTick {
    pub leader: bool,
    pub inactive: Option<&'static str>,
    /// `(sjt, slot)` that were enqueued.
    pub enqueued: Vec<(String, PrimitiveDateTime)>,
    /// `(sjt, result)` of slot scripts that did not enqueue.
    pub refused: Vec<(String, SlotOutcome)>,
    pub skipped: Vec<String>,
    pub errors: Vec<String>,
    pub aborted: Option<String>,
}

/// The tick engine (without `AppState`): lease + decisions + slot script, with a replaceable clock (`FixedClock`).
pub struct Engine {
    pub token: String,
    pub tick: u64,
    pub clock: Arc<dyn Clock>,
    pub shuffler: Shuffler,
    /// The sites that this process led last (log of lease transitions).
    leading: HashMap<String, bool>,
}

impl std::fmt::Debug for Engine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Engine")
            .field("token", &self.token)
            .field("tick", &self.tick)
            .finish_non_exhaustive()
    }
}

/// The lease token of this process: `<pid>:<random>`.
pub fn new_token() -> Result<String, SchedError> {
    let tag = karat_core::jobs::uuid4().map_err(|e| SchedError::Other(e.message))?;
    Ok(format!(
        "{}:{}",
        std::process::id(),
        &tag[..12.min(tag.len())]
    ))
}

impl Engine {
    pub fn new(token: String, tick: u64, clock: Arc<dyn Clock>, shuffler: Shuffler) -> Self {
        Self {
            token,
            tick,
            clock,
            shuffler,
            leading: HashMap::new(),
        }
    }

    fn now_ms(&self) -> u64 {
        now_ms(self.clock.as_ref())
    }

    /// Step 1: the lease of the site `site` (logs the transition).
    pub async fn lease(&mut self, sr: &SchedRedis, site: &str) -> Result<bool, JobsError> {
        let lease = sr
            .lease(&self.token, self.now_ms(), lease_ms(self.tick))
            .await?;
        let was = self.leading.get(site).copied().unwrap_or(false);
        match &lease {
            Lease::Acquired { previous } => tracing::info!(
                target: "scheduler",
                site = %site,
                token = %self.token,
                previous = %previous,
                lease_ms = lease_ms(self.tick),
                "leader lease taken"
            ),
            Lease::Held { holder } if was => tracing::warn!(
                target: "scheduler",
                site = %site,
                token = %self.token,
                holder = %holder,
                "leader lease lost"
            ),
            _ => {}
        }
        let leader = lease.is_leader();
        self.leading.insert(site.to_owned(), leader);
        Ok(leader)
    }

    /// Steps 2-4 for a site that we lead: `conf` is the site config that was read again, `snap` the DB state.
    pub async fn run_site(
        &mut self,
        sr: &SchedRedis,
        site: &str,
        conf: &SiteConfig,
        mut snap: SiteSnapshot,
        site_count: usize,
    ) -> SiteTick {
        let mut out = SiteTick {
            leader: true,
            ..SiteTick::default()
        };
        if let Some(reason) = inactive_reason(conf, &snap) {
            tracing::debug!(target: "scheduler", site = %site, reason, "scheduler is not active for the site");
            out.inactive = Some(reason);
            return out;
        }
        let tz = snap
            .time_zone
            .clone()
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| DEFAULT_TIME_ZONE.to_owned());
        let now_utc = self.clock.now_utc();
        let now_local = match utc_to_zone(now_utc, &tz) {
            Ok(t) => t,
            Err(e) => {
                abort(&mut out, site, format!("time zone {tz}: {e}"));
                return out;
            }
        };
        // `utc_to_zone` truncates to microseconds: rounded so that the zone offset is a whole number (25200, not
        // 25199).
        let tz_offset_s = (now_local.assume_utc() - now_utc.replace_offset(time::UtcOffset::UTC))
            .as_seconds_f64()
            .round() as i64;
        if !schedule_based_on_activity(site, conf, &snap.activity, now_local) {
            tracing::debug!(target: "scheduler", site = %site, "dormant site already ran a job within 24 hours");
            out.inactive = Some("dormant");
            return out;
        }
        let interval = conf.get("scheduler_interval").cloned();
        self.shuffler.shuffle(&mut snap.jobs);
        for row in &snap.jobs {
            match decide(site, row, now_local, interval.as_ref()) {
                Decision::NotDue => {}
                Decision::Skipped(st) => {
                    manifest::warn_skipped_once(site, &row.method, st);
                    out.skipped.push(row.name.clone());
                }
                Decision::BadCron(e) => {
                    tracing::error!(target: "scheduler", site = %site, sjt = %row.name, error = %e,
                        "Invalid Job on {site} - {}", row.name);
                    out.errors.push(format!("{}: {e}", row.name));
                }
                Decision::BadDate(e) => {
                    // DEV-52: upstream stops the remaining SJTs of the site in this tick.
                    tracing::error!(target: "scheduler", site = %site, sjt = %row.name, error = %e,
                        "CroniterBadDateError on {site} - {}, skipped (DEV-52)", row.name);
                    out.errors.push(format!("{}: {e}", row.name));
                }
                Decision::Abort(e) => {
                    abort(&mut out, site, format!("{}: {e}", row.name));
                    return out;
                }
                Decision::Due { slot } => {
                    let seen = snap.ended_seq;
                    match self
                        .enqueue_due(sr, site, conf, row, (slot, seen), site_count, tz_offset_s)
                        .await
                    {
                        Ok(SlotOutcome::Enqueued(_)) => out.enqueued.push((row.name.clone(), slot)),
                        Ok(o) => out.refused.push((row.name.clone(), o)),
                        Err(e) => {
                            abort(&mut out, site, e);
                            return out;
                        }
                    }
                }
            }
        }
        out
    }

    /// `ScheduledJobType.enqueue()` of one due SJT through the slot script.
    #[allow(clippy::too_many_arguments)]
    async fn enqueue_due(
        &self,
        sr: &SchedRedis,
        site: &str,
        conf: &SiteConfig,
        row: &SjtRow,
        (slot, seen): (PrimitiveDateTime, u64),
        site_count: usize,
        tz_offset_s: i64,
    ) -> Result<SlotOutcome, String> {
        let queue = QueueName::parse(sjt::get_queue_name(row.frequency.as_deref().unwrap_or("")))
            .unwrap_or(QueueName::Default);
        // `_check_queue_size` (enqueue steps 6-7): QueueOverloaded ends the site in this tick.
        let count = sr.queue_len(queue).await.map_err(|e| e.to_string())?;
        let max_jobs = max_queued_jobs(conf, site_count);
        if i64::try_from(count).unwrap_or(i64::MAX) >= max_jobs {
            return Err(format!(
                "QueueOverloaded: Too many queued background jobs ({max_jobs}). Please retry after some time."
            ));
        }
        let id = create_job_id(site, Some(&sjt::rq_job_id(&row.name))).map_err(|e| e.message)?;
        let mut kwargs = Map::new();
        kwargs.insert("job_type".into(), Json::from(row.method.clone()));
        kwargs.insert("scheduled_job_type".into(), Json::from(row.name.clone()));
        let env = JobEnvelope {
            id,
            site: site.to_owned(),
            method: RUN_SCHEDULED_JOB.to_owned(),
            queue,
            timeout: queue.default_timeout(),
            event: None,
            job_name: Some(RUN_SCHEDULED_JOB.to_owned()),
            is_async: true,
            at_front: false,
            user: SCHEDULER_USER.to_owned(),
            max_attempts: None,
            kwargs,
        };
        let slot_value = slot_ms(slot);
        let outcome = sr
            .enqueue_slot(
                &self.token,
                self.now_ms(),
                &row.name,
                slot_value,
                seen,
                &env,
                conf_ttl(conf, "rq_results_ttl", RQ_RESULTS_TTL),
                conf_ttl(conf, "rq_job_failure_ttl", RQ_JOB_FAILURE_TTL),
            )
            .await
            .map_err(|e| e.to_string())?;
        let slot_text = karat_core::value::py_str_datetime(&slot);
        match outcome {
            SlotOutcome::Enqueued(len) => tracing::info!(
                target: "scheduler",
                site = %site,
                sjt = %row.name,
                method = %row.method,
                slot = %slot_text,
                slot_ms = slot_value,
                tz_offset_s,
                job_id = %env.id,
                queue = %queue.as_str(),
                queue_len = len,
                token = %self.token,
                "slot enqueued"
            ),
            SlotOutcome::LeaseLost => tracing::warn!(
                target: "scheduler",
                site = %site,
                sjt = %row.name,
                slot = %slot_text,
                slot_ms = slot_value,
                token = %self.token,
                "slot rejected by the lease: the leader lease no longer belongs to this process"
            ),
            SlotOutcome::InQueue => tracing::error!(
                target: "scheduler",
                site = %site,
                sjt = %row.name,
                slot = %slot_text,
                slot_ms = slot_value,
                kind = "dedup",
                token = %self.token,
                "Skipped queueing {} because it was found in queue for {site}",
                row.method
            ),
            SlotOutcome::SlotTaken => tracing::info!(
                target: "scheduler",
                site = %site,
                sjt = %row.name,
                slot = %slot_text,
                slot_ms = slot_value,
                kind = "slot",
                token = %self.token,
                "slot already enqueued"
            ),
        }
        Ok(outcome)
    }
}

fn abort(out: &mut SiteTick, site: &str, err: String) {
    tracing::error!(target: "scheduler", site = %site, error = %err, "Exception in Enqueue Events for Site {site}");
    out.aborted = Some(err);
}

/// Read the site state directly from the DB: `tabSingles` of System Settings (`enable_scheduler`, `time_zone`,
/// `dormant_days`) and the SJTs with `stopped = 0`; the input of `is_dormant` (User `last_active` and the latest SJL)
/// only if `activity_needed` (a site with a Frappe Cloud domain) and `dormant_days` > 0.
pub async fn load_snapshot(
    pool: &sqlx::MySqlPool,
    activity_needed: bool,
) -> Result<SiteSnapshot, sqlx::Error> {
    let singles: Vec<(String, Option<String>)> = sqlx::query_as(
        "SELECT `field`, `value` FROM `tabSingles` WHERE `doctype` = 'System Settings' \
         AND `field` IN ('enable_scheduler', 'time_zone', 'dormant_days')",
    )
    .fetch_all(pool)
    .await?;
    let mut enable = false;
    let mut tz = None;
    let mut dormant_days = 0;
    for (field, value) in singles {
        match field.as_str() {
            "enable_scheduler" => {
                enable = value.as_deref().map_or(0, karat_core::pystr::cint_str) != 0;
            }
            "dormant_days" => {
                dormant_days = value.as_deref().map_or(0, karat_core::pystr::cint_str)
            }
            "time_zone" => tz = value,
            _ => {}
        }
    }
    type Row = (
        String,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<PrimitiveDateTime>,
        Option<PrimitiveDateTime>,
    );
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT `name`, `method`, `frequency`, `cron_format`, `last_execution`, `creation` \
         FROM `tabScheduled Job Type` WHERE `stopped` = 0",
    )
    .fetch_all(pool)
    .await?;
    let jobs = rows
        .into_iter()
        .map(
            |(name, method, frequency, cron_format, last_execution, creation)| SjtRow {
                name,
                method: method.unwrap_or_default(),
                frequency,
                cron_format,
                last_execution,
                creation,
            },
        )
        .collect();
    let mut activity = Activity {
        dormant_days,
        ..Activity::default()
    };
    if activity_needed && dormant_days != 0 {
        // `is_dormant`/`_get_last_creation_timestamp`: only relevant on Frappe Cloud sites, read if there is a
        // threshold.
        let last: Option<(Option<PrimitiveDateTime>,)> = sqlx::query_as(
            "SELECT `last_active` FROM `tabUser` ORDER BY `last_active` DESC LIMIT 1",
        )
        .fetch_optional(pool)
        .await?;
        activity.last_active = last.and_then(|(t,)| t);
        let log: Option<(Option<PrimitiveDateTime>,)> = sqlx::query_as(
            "SELECT `creation` FROM `tabScheduled Job Log` ORDER BY `creation` DESC LIMIT 1",
        )
        .fetch_optional(pool)
        .await?;
        activity.last_job_log = log.and_then(|(t,)| t);
    }
    Ok(SiteSnapshot {
        enable_scheduler: enable,
        time_zone: tz,
        jobs,
        activity,
        ended_seq: 0,
    })
}

/// The provider of the site state for [`Scheduler`] (a real DB; tests may install another provider).
pub trait SnapshotSource: Send + Sync {
    fn load<'a>(&'a self, site: &'a Site) -> BoxFuture<'a, Result<SiteSnapshot, String>>;
}

/// [`load_snapshot`] on the site's pool.
#[derive(Debug, Clone, Copy, Default)]
pub struct DbSource;

impl SnapshotSource for DbSource {
    fn load<'a>(&'a self, site: &'a Site) -> BoxFuture<'a, Result<SiteSnapshot, String>> {
        Box::pin(async move {
            // `is_dormant` only applies to Frappe Cloud domains: the activity queries are not run for other sites.
            let fc = FRAPPE_CLOUD_DOMAINS.iter().any(|d| site.name.ends_with(d));
            load_snapshot(&site.pool, fc)
                .await
                .map_err(|e| e.to_string())
        })
    }
}

/// The site config is read again from its file (upstream's `frappe.init(site)` at every tick).
async fn fresh_conf(sites_path: &Path, site: &str) -> Result<SiteConfig, String> {
    let path = sites_path.to_path_buf();
    let name = site.to_owned();
    karat_http::tasks::blocking(move || karat_core::config::site_config(&path, Some(&name)))
        .await
        .map_err(|e| e.message)?
        .map_err(|e| e.to_string())
}

/// The scheduler of the process (`karat schedule`, `karat dev`).
pub struct Scheduler {
    pub state: AppState,
    pub sites: Vec<String>,
    pub engine: Engine,
    source: Arc<dyn SnapshotSource>,
    clients: RedisClients,
    refused_dbs: &'static [&'static str],
}

impl std::fmt::Debug for Scheduler {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Scheduler")
            .field("sites", &self.sites)
            .field("engine", &self.engine)
            .finish_non_exhaustive()
    }
}

impl Scheduler {
    pub fn new(state: AppState, sites: Vec<String>, engine: Engine) -> Self {
        Self {
            state,
            sites,
            engine,
            source: Arc::new(DbSource),
            clients: RedisClients::default(),
            refused_dbs: &[],
        }
    }

    /// A `db_name` that is never served.
    pub fn refusing(mut self, dbs: &'static [&'static str]) -> Self {
        self.refused_dbs = dbs;
        self
    }

    /// Replace the provider of the site state (tests).
    pub fn with_source(mut self, source: Arc<dyn SnapshotSource>) -> Self {
        self.source = source;
        self
    }

    async fn sched_redis(&self, name: &str) -> Result<(Arc<Site>, SchedRedis), String> {
        let site = self
            .state
            .sites
            .get(name)
            .await
            .map_err(|e| e.to_string())
            .and_then(|site| crate::worker::check_db(site, self.refused_dbs))?;
        let sr = SchedRedis::new(
            self.clients.get(redis_queue_url(&site)),
            site.cache.db_name(),
        );
        Ok((site, sr))
    }

    /// `enqueue_events_for_site(site)`.
    pub async fn tick_site(&mut self, name: &str) -> SiteTick {
        let started = std::time::Instant::now();
        let out = self.tick_site_inner(name).await;
        // One line per tick per site (debug): the acceptance 3 checker uses it to recognise a tick that stalled
        // (busy host) and to separate the events per tick.
        tracing::debug!(
            target: "scheduler",
            site = %name,
            token = %self.engine.token,
            leader = out.leader,
            enqueued = out.enqueued.len(),
            refused = out.refused.len(),
            dur_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
            "tick scheduler"
        );
        out
    }

    async fn tick_site_inner(&mut self, name: &str) -> SiteTick {
        let mut out = SiteTick::default();
        let (site, sr) = match self.sched_redis(name).await {
            Ok(v) => v,
            Err(e) => {
                abort(&mut out, name, e);
                return out;
            }
        };
        match self.engine.lease(&sr, name).await {
            Ok(true) => {}
            Ok(false) => return out,
            Err(e) => {
                abort(&mut out, name, format!("lease: {e}"));
                return out;
            }
        }
        // A site whose gate is closed (FR-CLI-12, DEV-72) is treated like `maintenance_mode`.
        match site_gate(&self.state, &site).await {
            Ok(GateState::Open) => {}
            Ok(closed) => {
                tracing::debug!(target: "scheduler", site = %name, gate = ?closed, "scheduler is not active for the site");
                out.leader = true;
                out.inactive = Some("site_gate");
                return out;
            }
            Err(e) => {
                abort(&mut out, name, format!("site gate: {e}"));
                return out;
            }
        }
        let conf = match fresh_conf(&self.state.paths.sites, name).await {
            Ok(c) => c,
            Err(e) => {
                abort(&mut out, name, e);
                return out;
            }
        };
        // The end counter of scheduled jobs is read BEFORE the DB state (the guard against a stale view, G3D-1).
        let seen = match sr.ended_seq().await {
            Ok(n) => n,
            Err(e) => {
                abort(&mut out, name, format!("end counter: {e}"));
                return out;
            }
        };
        let mut snap = match self.source.load(&site).await {
            Ok(s) => s,
            Err(e) => {
                abort(&mut out, name, e);
                return out;
            }
        };
        snap.ended_seq = seen;
        let count = self.sites.len();
        self.engine.run_site(&sr, name, &conf, snap, count).await
    }

    /// Take the leases of all sites before the first tick, like `lock.acquire` in `start_scheduler`: without this
    /// System Health Report shows "Process Not Found" until the first tick. The tick tries again after an error here.
    pub async fn lease_all(&mut self) {
        for name in self.sites.clone() {
            let taken = match self.sched_redis(&name).await {
                Ok((_, sr)) => self
                    .engine
                    .lease(&sr, &name)
                    .await
                    .map_err(|e| e.to_string()),
                Err(e) => Err(e),
            };
            if let Err(e) = taken {
                tracing::warn!(target: "scheduler", site = %name, error = %e, "initial lease failed");
            }
        }
    }

    /// `enqueue_events_for_all_sites()`: all sites, in shuffled order.
    pub async fn tick_all(&mut self) {
        let mut names = self.sites.clone();
        self.engine.shuffler.shuffle(&mut names);
        for name in &names {
            self.tick_site(name).await;
        }
    }

    /// Release the leases that are held (warm shutdown).
    pub async fn release_all(&mut self) {
        for name in self.sites.clone() {
            if let Ok((_, sr)) = self.sched_redis(&name).await {
                match sr.release(&self.engine.token).await {
                    Ok(true) => {
                        tracing::info!(target: "scheduler", site = %name, token = %self.engine.token,
                        "leader lease released")
                    }
                    Ok(false) => {}
                    Err(e) => tracing::warn!(target: "scheduler", site = %name, error = %e,
                        "failed to release the leader lease"),
                }
            }
        }
    }

    /// `start_scheduler()`: take the leases, then `sleep(sleep_duration(tick))` and tick all sites until `shutdown`
    /// completes.
    pub async fn run(mut self, shutdown: impl Future<Output = ()>) -> Result<(), SchedError> {
        if self.sites.is_empty() {
            return Err(SchedError::NoSites);
        }
        tokio::pin!(shutdown);
        self.lease_all().await;
        loop {
            let wait = sleep_duration(self.engine.tick, self.engine.clock.now_utc());
            tokio::select! {
                () = &mut shutdown => break,
                () = tokio::time::sleep(wait) => {}
            }
            self.tick_all().await;
        }
        self.release_all().await;
        tracing::info!(target: "scheduler", token = %self.engine.token, "karat schedule stopped");
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;
    use time::macros::datetime;

    #[test]
    fn tick_from_common_site_config() {
        let conf = |v: Json| SiteConfig(serde_json::from_value(v).unwrap());
        assert_eq!(
            get_scheduler_tick(&conf(serde_json::json!({}))).unwrap(),
            240
        );
        assert_eq!(
            get_scheduler_tick(&conf(serde_json::json!({"scheduler_tick_interval": 1}))).unwrap(),
            1
        );
        assert_eq!(
            get_scheduler_tick(&conf(serde_json::json!({"scheduler_tick_interval": "60"})))
                .unwrap(),
            60
        );
        assert_eq!(
            get_scheduler_tick(&conf(serde_json::json!({"scheduler_tick_interval": 0}))).unwrap(),
            240
        );
        assert!(matches!(
            get_scheduler_tick(&conf(serde_json::json!({"scheduler_tick_interval": -3}))),
            Err(SchedError::BadTick(-3))
        ));
    }

    #[test]
    fn sleep_duration_aligned_to_four_minutes_utc() {
        // 12:01:30 -> 12:04:00.
        let d = sleep_duration(240, datetime!(2026-12-15 12:01:30 UTC));
        assert_eq!(d, Duration::from_secs(150));
        // Exactly on a multiple: upstream still waits one full tick (left_minutes = 4).
        let d = sleep_duration(240, datetime!(2026-12-15 12:04:00 UTC));
        assert_eq!(d, Duration::from_secs(240));
        // Microseconds are included (replace(second=0) does not drop them): 12:03:59.5 -> 12:04:00.5.
        let d = sleep_duration(240, datetime!(2026-12-15 12:03:59.5 UTC));
        assert_eq!(d, Duration::from_secs(1));
        // Any other tick is used as is.
        assert_eq!(
            sleep_duration(1, datetime!(2026-12-15 12:01:30 UTC)),
            Duration::from_secs(1)
        );
        assert_eq!(
            sleep_duration(60, datetime!(2026-12-15 12:01:30 UTC)),
            Duration::from_secs(60)
        );
    }

    #[test]
    fn lease_at_least_ten_seconds() {
        assert_eq!(lease_ms(1), 10_000);
        assert_eq!(lease_ms(3), 10_000);
        assert_eq!(lease_ms(4), 12_000);
        assert_eq!(lease_ms(240), 720_000);
    }

    #[test]
    fn scheduler_keys_in_karat_sched_namespace() {
        assert_eq!(leader_key("db1"), "db1|karat:sched:leader");
        assert_eq!(slot_key("db1", "x.y"), "db1|karat:sched:slot:x.y");
        assert!(
            ENQUEUE_SCHEDULED
                .src
                .contains("local function enqueue_job(ARGV)")
        );
        assert!(ENQUEUE_SCHEDULED.src.contains("RPUSH"));
    }

    fn row(name: &str, method: &str, freq: &str, cron: Option<&str>) -> SjtRow {
        SjtRow {
            name: name.into(),
            method: method.into(),
            frequency: Some(freq.into()),
            cron_format: cron.map(Into::into),
            last_execution: None,
            creation: Some(datetime!(2026-12-15 10:00:00)),
        }
    }

    #[test]
    fn decision_per_sjt() {
        let now = datetime!(2026-12-15 10:00:05);
        let mut r = row("a", "app.tugas", "Cron", Some("* * * * * */2"));
        assert_eq!(
            decide("s", &r, now, None),
            Decision::Due {
                slot: datetime!(2026-12-15 10:00:02)
            }
        );
        r.last_execution = Some(datetime!(2026-12-15 10:00:04.5));
        assert_eq!(decide("s", &r, now, None), Decision::NotDue);
        // Unported and due: skipped.
        let r = row(
            "b",
            "frappe.integrations.doctype.google_calendar.google_calendar.sync",
            "All",
            None,
        );
        assert!(matches!(
            decide("s", &r, datetime!(2026-12-15 11:00:00), None),
            Decision::Skipped(manifest::Status::Unported { .. })
        ));
        // Not due yet: no WARN for Unported.
        assert_eq!(decide("s", &r, now, None), Decision::NotDue);
        // Broken cron: BadCron.
        let r = row("c", "app.tugas", "Cron", Some("99 * * * *"));
        assert!(matches!(decide("s", &r, now, None), Decision::BadCron(_)));
        // Impossible date: BadDate (DEV-52).
        let r = row("d", "app.tugas", "Cron", Some("0 0 30 2 *"));
        assert!(matches!(decide("s", &r, now, None), Decision::BadDate(_)));
        // Cron without cron_format: croniter(None) -> another error, ends the site.
        let r = row("e", "app.tugas", "Cron", None);
        assert!(matches!(decide("s", &r, now, None), Decision::Abort(_)));
        // Empty base: now_datetime().
        let mut r = row("f", "app.tugas", "Cron", Some("* * * * * */2"));
        r.creation = None;
        assert_eq!(decide("s", &r, now, None), Decision::NotDue);
    }

    #[test]
    fn dormant_site_only_on_frappe_cloud_domain() {
        let conf = |v: Json| SiteConfig(serde_json::from_value(v).unwrap());
        let t = |s: &str| {
            PrimitiveDateTime::parse(
                s,
                time::macros::format_description!("[year]-[month]-[day] [hour]:[minute]:[second]"),
            )
            .unwrap()
        };
        let now = t("2026-12-15 12:00:00");
        let dormant = Activity {
            dormant_days: 4,
            last_active: Some(t("2026-12-01 00:00:00")),
            last_job_log: Some(t("2026-12-15 01:00:00")),
        };
        let none = conf(serde_json::json!({}));
        // Not a Frappe Cloud domain, or developer_mode: always scheduled.
        assert!(schedule_based_on_activity(
            "karat.localhost",
            &none,
            &dormant,
            now
        ));
        assert!(schedule_based_on_activity(
            "a.frappe.cloud",
            &conf(serde_json::json!({"developer_mode": 1})),
            &dormant,
            now
        ));
        // Dormant and the last job < 24 hours ago: not scheduled.
        assert!(!schedule_based_on_activity(
            "a.frappe.cloud",
            &none,
            &dormant,
            now
        ));
        // The last job >= 24 hours ago, or none yet: scheduled.
        let old = Activity {
            last_job_log: Some(t("2026-12-14 12:00:00")),
            ..dormant.clone()
        };
        assert!(schedule_based_on_activity(
            "a.erpnext.com",
            &none,
            &old,
            now
        ));
        let empty = Activity {
            last_job_log: None,
            ..dormant.clone()
        };
        assert!(schedule_based_on_activity(
            "a.frappe.dev",
            &none,
            &empty,
            now
        ));
        // Active (last_active within the threshold) or threshold 0: scheduled.
        let now_active = Activity {
            last_active: Some(t("2026-12-14 00:00:00")),
            ..dormant.clone()
        };
        assert!(schedule_based_on_activity(
            "a.frappehr.com",
            &none,
            &now_active,
            now
        ));
        let zero = Activity {
            dormant_days: 0,
            ..dormant.clone()
        };
        assert!(schedule_based_on_activity(
            "a.frappe.cloud",
            &none,
            &zero,
            now
        ));
        // Empty last_active = dormant.
        let without_user = Activity {
            last_active: None,
            ..dormant
        };
        assert!(!schedule_based_on_activity(
            "a.frappe.cloud",
            &none,
            &without_user,
            now
        ));
    }

    #[test]
    fn inactive_follows_upstream_order() {
        let snap = SiteSnapshot {
            enable_scheduler: true,
            ..SiteSnapshot::default()
        };
        let conf = |v: Json| SiteConfig(serde_json::from_value(v).unwrap());
        assert_eq!(inactive_reason(&conf(serde_json::json!({})), &snap), None);
        assert_eq!(
            inactive_reason(
                &conf(serde_json::json!({"maintenance_mode": 1, "pause_scheduler": 1})),
                &snap
            ),
            Some("maintenance_mode")
        );
        assert_eq!(
            inactive_reason(&conf(serde_json::json!({"pause_scheduler": true})), &snap),
            Some("pause_scheduler")
        );
        assert_eq!(
            inactive_reason(&conf(serde_json::json!({"disable_scheduler": 1})), &snap),
            Some("disable_scheduler")
        );
        let off = SiteSnapshot {
            enable_scheduler: false,
            ..snap
        };
        assert_eq!(
            inactive_reason(&conf(serde_json::json!({"pause_scheduler": 0})), &off),
            Some("enable_scheduler")
        );
    }

    #[test]
    fn shuffler_deterministic_per_seed() {
        let mut a: Vec<u32> = (0..20).collect();
        let mut b = a.clone();
        Shuffler::new(7).shuffle(&mut a);
        Shuffler::new(7).shuffle(&mut b);
        assert_eq!(a, b);
        let mut sorted = a.clone();
        sorted.sort_unstable();
        assert_eq!(sorted, (0..20).collect::<Vec<_>>());
        assert_ne!(a, (0..20).collect::<Vec<_>>());
    }

    /// Tests with a real Karat Redis (`KARAT_TEST_REDIS`; without it they are skipped with a message): lease, atomic
    /// slot, and an old leader that wakes up after the lease was taken, with `FixedClock` (deterministic). Every test
    /// uses a random DB `karat_test_sched_<pid>_<n>` and deletes its keys (rule A9); without FLUSHALL.
    mod real_redis {
        #![allow(clippy::unwrap_used, clippy::expect_used)]
        use super::super::*;
        use crate::queue::{Outcome, SiteQueue};
        use karat_core::clock::FixedClock;
        use std::collections::{BTreeMap, HashSet};
        use std::sync::atomic::{AtomicU64, Ordering};
        use time::macros::datetime;

        fn redis_url() -> Option<String> {
            let url = std::env::var("KARAT_TEST_REDIS")
                .ok()
                .filter(|u| !u.is_empty());
            if url.is_none() {
                eprintln!("KARAT_TEST_REDIS is not set, Redis scheduler test skipped");
            }
            url
        }

        static SEQ: AtomicU64 = AtomicU64::new(0);

        /// One simulated site: a real Redis, SJTs in memory, a simulated worker.
        struct Sim {
            sr: SchedRedis,
            sq: SiteQueue,
            clock: Arc<FixedClock>,
            conf: SiteConfig,
            rows: Vec<SjtRow>,
            /// `(sjt, slot)` per enqueue (in event order) and the token of the enqueuer.
            enqueues: Vec<(String, PrimitiveDateTime, String)>,
            /// `(sjt, start)` per execution of the simulated worker.
            executions: Vec<(String, PrimitiveDateTime)>,
            /// A9 on the failure path (G3-fix-b): the keys `<db>|*` are deleted when `Sim` is dropped, also if the test
            /// panics.
            _a9: crate::queue::tests::A9Keys,
        }

        const SITE: &str = "sched.localhost";

        impl Sim {
            fn new(url: &str, clock: Arc<FixedClock>, rows: Vec<SjtRow>) -> Self {
                let db = format!(
                    "karat_test_sched_{}_{}",
                    std::process::id(),
                    SEQ.fetch_add(1, Ordering::Relaxed)
                );
                let redis = RedisClients::default().get(url);
                Self {
                    sr: SchedRedis::new(redis.clone(), db.clone()),
                    sq: SiteQueue::new(redis, &db),
                    clock,
                    conf: SiteConfig(serde_json::Map::new()),
                    rows,
                    enqueues: Vec::new(),
                    executions: Vec::new(),
                    _a9: crate::queue::tests::A9Keys::new(url, &db),
                }
            }

            /// The site state like [`Scheduler`]: the end counter is read before the SJT rows.
            async fn snapshot(&self) -> SiteSnapshot {
                let ended_seq = self.sr.ended_seq().await.unwrap();
                SiteSnapshot {
                    enable_scheduler: true,
                    time_zone: Some("UTC".into()),
                    jobs: self.rows.clone(),
                    activity: Activity::default(),
                    ended_seq,
                }
            }

            fn now_local(&self) -> PrimitiveDateTime {
                utc_to_zone(self.clock.now_utc(), "UTC").unwrap()
            }

            fn engine(&self, token: &str, seed: u64) -> Engine {
                Engine::new(token.into(), 1, self.clock.clone(), Shuffler::new(seed))
            }

            /// One full tick of the engine `e` (lease, then run_site if it is the leader).
            async fn tick(&mut self, e: &mut Engine) -> SiteTick {
                if !e.lease(&self.sr, SITE).await.unwrap() {
                    return SiteTick::default();
                }
                let snap = self.snapshot().await;
                self.run_with(e, snap).await
            }

            /// run_site with a given snapshot (may be stale: an old leader that wakes up in the middle of a tick).
            async fn run_with(&mut self, e: &mut Engine, snap: SiteSnapshot) -> SiteTick {
                let t = e.run_site(&self.sr, SITE, &self.conf, snap, 1).await;
                for (name, slot) in &t.enqueued {
                    self.enqueues.push((name.clone(), *slot, e.token.clone()));
                }
                t
            }

            /// Simulated worker: take one job, `log_status(Start)` (`last_execution = now`), then finish.
            async fn work(&mut self) -> bool {
                let now = now_ms(self.clock.as_ref());
                let Some(job) = self
                    .sq
                    .dequeue(&QueueName::ALL, now, 60_000, "tok-w", "w")
                    .await
                    .unwrap()
                else {
                    return false;
                };
                let name = job.env.kwargs["scheduled_job_type"]
                    .as_str()
                    .unwrap()
                    .to_owned();
                let start = self.now_local();
                if let Some(r) = self.rows.iter_mut().find(|r| r.name == name) {
                    r.last_execution = Some(start);
                }
                self.executions.push((name, start));
                assert!(
                    self.sq
                        .finish(&job.env.id, job.queue, "tok-w", &Outcome::Finished, now)
                        .await
                        .unwrap()
                );
                true
            }

            /// Simulated worker: take one job and then fail before Start (`run_scheduled_job` with
            /// `maintenance_mode`: InReadOnlyMode outside the `try`, `last_execution` is not filled).
            async fn fail_before_start(&mut self) -> bool {
                let now = now_ms(self.clock.as_ref());
                let Some(job) = self
                    .sq
                    .dequeue(&QueueName::ALL, now, 60_000, "tok-f", "w")
                    .await
                    .unwrap()
                else {
                    return false;
                };
                let exc = "InReadOnlyMode: Scheduled jobs can't run in maintenance mode.";
                assert!(
                    self.sq
                        .finish(
                            &job.env.id,
                            job.queue,
                            "tok-f",
                            &Outcome::Failed(exc.to_owned()),
                            now
                        )
                        .await
                        .unwrap()
                );
                true
            }

            async fn cleanup(&self) {
                for prefix in [crate::queue::prefix(&self.sr.db), sched_prefix(&self.sr.db)] {
                    let mut cursor = 0u64;
                    loop {
                        let mut c = redis::cmd("SCAN");
                        c.arg(cursor)
                            .arg("MATCH")
                            .arg(format!("{prefix}*"))
                            .arg("COUNT")
                            .arg(1000);
                        let (next, keys): (u64, Vec<String>) =
                            self.sr.redis.query(&c).await.unwrap();
                        if !keys.is_empty() {
                            let mut d = redis::cmd("DEL");
                            for k in &keys {
                                d.arg(k);
                            }
                            self.sr.redis.query::<i64>(&d).await.unwrap();
                        }
                        if next == 0 {
                            break;
                        }
                        cursor = next;
                    }
                }
            }

            /// I1: per (SJT, slot) at most one enqueue and one execution; the slots per SJT are strictly increasing.
            fn check_unique(&self) {
                let mut seen = HashSet::new();
                let mut last: BTreeMap<&str, PrimitiveDateTime> = BTreeMap::new();
                for (name, slot, token) in &self.enqueues {
                    assert!(
                        seen.insert((name.clone(), *slot)),
                        "duplicate slot {name} {slot} by {token}: {:?}",
                        self.enqueues
                    );
                    if let Some(prev) = last.insert(name, *slot) {
                        assert!(
                            prev < *slot,
                            "slot went backwards {name}: {prev} then {slot}"
                        );
                    }
                }
                assert!(self.executions.len() <= self.enqueues.len());
            }
        }

        fn cron_row(name: &str) -> SjtRow {
            SjtRow {
                name: name.into(),
                method: "app.uji.tugas".into(),
                frequency: Some("Cron".into()),
                cron_format: Some("* * * * * */2".into()),
                last_execution: None,
                creation: Some(datetime!(2026-12-15 09:59:59)),
            }
        }

        /// A state provider that counts its calls.
        struct Loads(AtomicU64);

        impl SnapshotSource for Loads {
            fn load<'a>(&'a self, _site: &'a Site) -> BoxFuture<'a, Result<SiteSnapshot, String>> {
                self.0.fetch_add(1, Ordering::Relaxed);
                Box::pin(async {
                    Ok(SiteSnapshot {
                        enable_scheduler: true,
                        jobs: vec![cron_row("kt-sched-gate")],
                        ..SiteSnapshot::default()
                    })
                })
            }
        }

        /// A site whose gate is closed is not scheduled (FR-CLI-12): its SJTs are not even read. A gate that cannot be
        /// computed cancels the tick, and a site that is open again is scheduled at the next tick.
        #[tokio::test]
        async fn closed_site_is_not_scheduled() {
            use crate::worker::tests::{Gate, SERIAL, setup_in};
            let _g = SERIAL.lock().await;
            let gate = Gate::new(GateState::Held);
            let sites = std::env::var("KARAT_TEST_SITES").ok();
            let ready = match sites {
                Some(sites) => setup_in(sites.into(), Some(gate.clone())).await,
                None => None,
            };
            let Some((state, _, sq)) = ready else {
                eprintln!("KARAT_TEST_SITES/KARAT_TEST_REDIS is not set, skipped");
                return;
            };
            const NAME: &str = "karat.localhost";
            let clock = state.clock.clone();
            let engine = Engine::new("uji-gerbang".into(), 1, clock, Shuffler::new(1));
            let loads = Arc::new(Loads(AtomicU64::new(0)));
            let mut scheduler =
                Scheduler::new(state, vec![NAME.into()], engine).with_source(loads.clone());

            let app = "erpnext".to_owned();
            for closed in [GateState::Held, GateState::Refused { app }] {
                gate.set(Some(closed.clone()));
                let tick = scheduler.tick_site(NAME).await;
                assert_eq!(tick.inactive, Some("site_gate"), "{closed:?}");
                assert!(tick.leader && tick.enqueued.is_empty(), "{closed:?}");
            }
            gate.set(None);
            let tick = scheduler.tick_site(NAME).await;
            assert!(tick.aborted.is_some() && tick.enqueued.is_empty());
            assert_eq!(loads.0.load(Ordering::Relaxed), 0);
            assert_eq!(sq.pending().await.unwrap(), 0);

            gate.set(Some(GateState::Open));
            let tick = scheduler.tick_site(NAME).await;
            assert_ne!(tick.inactive, Some("site_gate"));
            assert_eq!((tick.aborted, loads.0.load(Ordering::Relaxed)), (None, 1));

            scheduler.release_all().await;
            crate::worker::tests::clean(&sq).await;
        }

        /// `start_scheduler` holds its lock from the start, not from the first tick (up to four minutes later).
        #[tokio::test]
        async fn run_takes_lease_before_first_tick() {
            use crate::worker::tests::{SERIAL, clean, setup_in};
            let _g = SERIAL.lock().await;
            let ready = match std::env::var("KARAT_TEST_SITES").ok() {
                Some(sites) => setup_in(sites.into(), None).await,
                None => None,
            };
            let Some((state, _, sq)) = ready else {
                eprintln!("KARAT_TEST_SITES/KARAT_TEST_REDIS is not set, skipped");
                return;
            };
            const NAME: &str = "karat.localhost";
            let clock = state.clock.clone();
            let engine = Engine::new("uji-lease-awal".into(), 86_400, clock, Shuffler::new(1));
            let loads = Arc::new(Loads(AtomicU64::new(0)));
            let scheduler =
                Scheduler::new(state, vec![NAME.into()], engine).with_source(loads.clone());
            let (_, sr) = scheduler.sched_redis(NAME).await.unwrap();
            assert_eq!(sr.holder().await.unwrap(), None);
            let mut held = false;
            let watch = async {
                for _ in 0..100 {
                    held = sr.holder().await.unwrap().as_deref() == Some("uji-lease-awal");
                    if held {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
            };
            scheduler.run(watch).await.unwrap();
            assert!(held);
            assert_eq!(loads.0.load(Ordering::Relaxed), 0);
            assert_eq!(sr.holder().await.unwrap(), None, "released on stop");
            clean(&sq).await;
        }

        #[tokio::test]
        async fn lease_acquired_extended_and_released() {
            let Some(url) = redis_url() else { return };
            let clock = Arc::new(FixedClock::new(datetime!(2026-12-15 10:00:00 UTC)));
            let sim = Sim::new(&url, clock.clone(), vec![]);
            let now = || now_ms(clock.as_ref());
            assert_eq!(
                sim.sr.lease("A", now(), 10_000).await.unwrap(),
                Lease::Acquired {
                    previous: String::new()
                }
            );
            assert_eq!(
                sim.sr.lease("B", now(), 10_000).await.unwrap(),
                Lease::Held { holder: "A".into() }
            );
            clock.advance(time::Duration::seconds(9));
            assert_eq!(
                sim.sr.lease("A", now(), 10_000).await.unwrap(),
                Lease::Renewed
            );
            clock.advance(time::Duration::seconds(10));
            // Exactly at the exp limit: still belongs to A (exp < now is expired).
            assert_eq!(
                sim.sr.lease("B", now(), 10_000).await.unwrap(),
                Lease::Held { holder: "A".into() }
            );
            clock.advance(time::Duration::milliseconds(1));
            assert_eq!(
                sim.sr.lease("B", now(), 10_000).await.unwrap(),
                Lease::Acquired {
                    previous: "A".into()
                }
            );
            assert_eq!(sim.sr.holder().await.unwrap().as_deref(), Some("B"));
            assert!(sim.sr.running(now()).await.unwrap());
            assert!(!sim.sr.running(now() + 10_001).await.unwrap());
            assert!(!sim.sr.release("A").await.unwrap());
            assert!(sim.sr.release("B").await.unwrap());
            assert_eq!(sim.sr.holder().await.unwrap(), None);
            assert!(!sim.sr.running(now()).await.unwrap());
            sim.cleanup().await;
        }

        #[tokio::test]
        async fn slot_atomic_dedup_and_guard() {
            let Some(url) = redis_url() else { return };
            let clock = Arc::new(FixedClock::new(datetime!(2026-12-15 10:00:00.300 UTC)));
            let mut sim = Sim::new(&url, clock.clone(), vec![cron_row("kt-sched-a")]);
            let mut a = sim.engine("A", 1);
            let t = sim.tick(&mut a).await;
            assert_eq!(
                t.enqueued,
                [("kt-sched-a".to_owned(), datetime!(2026-12-15 10:00:00))]
            );
            // The next tick before the worker: the job is still queued -> dedup.
            clock.advance(time::Duration::seconds(1));
            let t = sim.tick(&mut a).await;
            assert_eq!(t.refused, [("kt-sched-a".to_owned(), SlotOutcome::InQueue)]);
            // The worker runs it; a tick with a stale view (old last_execution) -> slot guard.
            let stale = sim.snapshot().await;
            assert!(sim.work().await);
            let t = sim.run_with(&mut a, stale).await;
            assert_eq!(
                t.refused,
                [("kt-sched-a".to_owned(), SlotOutcome::SlotTaken)]
            );
            // Fresh view: not due until 10:00:02.
            let t = sim.tick(&mut a).await;
            assert!(t.enqueued.is_empty() && t.refused.is_empty());
            clock.advance(time::Duration::seconds(1));
            let t = sim.tick(&mut a).await;
            assert_eq!(
                t.enqueued,
                [("kt-sched-a".to_owned(), datetime!(2026-12-15 10:00:02))]
            );
            // The envelope is the same as frappe.enqueue(run_scheduled_job, ...).
            let rec = sim
                .sq
                .record(&create_job_id(SITE, Some("scheduled_job||kt-sched-a")).unwrap())
                .await
                .unwrap();
            let env = rec.envelope.unwrap();
            assert_eq!(env.method, RUN_SCHEDULED_JOB);
            assert_eq!(env.queue, QueueName::Default);
            assert_eq!(env.timeout, 300);
            assert_eq!(env.user, "Administrator");
            assert_eq!(
                serde_json::to_value(&env.kwargs).unwrap(),
                serde_json::json!({"job_type": "app.uji.tugas", "scheduled_job_type": "kt-sched-a"})
            );
            sim.check_unique();
            sim.cleanup().await;
        }

        /// G3D-1 (K-M5-53): a slot whose job never reached Start is enqueued again at the next tick, as upstream
        /// (`core/doctype/scheduled_job_type/scheduled_job_type.py:ScheduledJobType.enqueue` only checks
        /// `is_event_due()` and `is_job_in_queue()`; `run_scheduled_job` raises InReadOnlyMode before `execute`, so
        /// `last_execution` is not filled). Three ways: failed before Start (maintenance), abandoned after
        /// `job_max_attempts` (`reap.lua`, DEV-47), and deleted from the queue. A stale view (the DB state was read
        /// before the job of that slot ended) is still rejected by the slot guard.
        #[tokio::test]
        async fn slot_failed_before_start_enqueued_again_next_tick() {
            let Some(url) = redis_url() else { return };
            let clock = Arc::new(FixedClock::new(datetime!(2026-12-15 10:00:00.300 UTC)));
            let mut sim = Sim::new(&url, clock.clone(), vec![cron_row("kt-sched-f")]);
            let mut a = sim.engine("A", 4);
            let name = || "kt-sched-f".to_owned();
            let slot0 = datetime!(2026-12-15 10:00:00);
            assert_eq!(sim.tick(&mut a).await.enqueued, [(name(), slot0)]);
            // The DB state was read before the job of slot0 ended: the slot guard rejects the stale view.
            let stale = sim.snapshot().await;
            assert!(sim.fail_before_start().await);
            // A job that ends marks its slot key as `<slot>:<n>` (finish.lua).
            let key = slot_key(&sim.sr.db, "kt-sched-f");
            let mut get = redis::cmd("GET");
            get.arg(&key);
            let marked: Option<String> = sim.sr.redis.query(&get).await.unwrap();
            assert_eq!(marked, Some(format!("{}:1", slot_ms(slot0))));
            let t = sim.run_with(&mut a, stale).await;
            assert_eq!(t.refused, [(name(), SlotOutcome::SlotTaken)]);
            // The next tick: slot0 is still due (last_execution is empty) and not in the queue -> enqueued again.
            clock.advance(time::Duration::seconds(1));
            let t = sim.tick(&mut a).await;
            assert_eq!(t.enqueued, [(name(), slot0)], "{t:?}");
            // Abandoned before Start: expired lease and attempt limit 1 -> failed AbandonedJobError.
            let now = now_ms(clock.as_ref());
            let job = sim
                .sq
                .dequeue(&QueueName::ALL, now, 1_000, "tok-x", "w")
                .await
                .unwrap()
                .unwrap();
            clock.advance(time::Duration::seconds(2));
            let reaped = sim.sq.reap(now_ms(clock.as_ref()), 1).await.unwrap();
            assert_eq!(reaped.abandoned.len(), 1, "{reaped:?}");
            assert_eq!(reaped.abandoned[0].0, job.env.id);
            let t = sim.tick(&mut a).await;
            assert_eq!(t.enqueued, [(name(), slot0)], "after reap: {t:?}");
            // Deleted from the queue (`job.delete()`): no longer in the queue -> enqueued again.
            sim.sq.delete(&job.env.id).await.unwrap();
            clock.advance(time::Duration::seconds(1));
            let t = sim.tick(&mut a).await;
            assert_eq!(t.enqueued, [(name(), slot0)], "after delete: {t:?}");
            // The job runs normally: the next slot follows last_execution (Start 10:00:04.3 -> 10:00:06).
            assert!(sim.work().await);
            let t = sim.tick(&mut a).await;
            assert!(t.enqueued.is_empty() && t.refused.is_empty(), "{t:?}");
            clock.advance(time::Duration::seconds(2));
            let t = sim.tick(&mut a).await;
            assert_eq!(t.enqueued, [(name(), datetime!(2026-12-15 10:00:06))]);
            sim.cleanup().await;
        }

        /// G3D-1 (K-M5-53): `last_execution` moves back (the DB was restored from an old backup) and the slot keys are
        /// not dropped: the slot computed from the restored value is enqueued at the next tick (upstream has no memory
        /// of slots; `get_next_execution` from `last_execution or creation`). `karat restore` drops the slot keys as
        /// well.
        #[tokio::test]
        async fn last_execution_goes_back_after_restore() {
            let Some(url) = redis_url() else { return };
            let clock = Arc::new(FixedClock::new(datetime!(2026-12-15 10:00:00.300 UTC)));
            let mut sim = Sim::new(&url, clock.clone(), vec![cron_row("kt-sched-r")]);
            let mut a = sim.engine("A", 5);
            for s in [0, 2, 4] {
                let t = sim.tick(&mut a).await;
                let slot = datetime!(2026-12-15 10:00:00) + time::Duration::seconds(s);
                assert_eq!(t.enqueued, [("kt-sched-r".to_owned(), slot)], "{t:?}");
                assert!(sim.work().await);
                clock.advance(time::Duration::seconds(2));
            }
            // Restore: the SJT row goes back to the state of the backup (empty last_execution, base creation 09:59:59).
            sim.rows[0].last_execution = None;
            let t = sim.tick(&mut a).await;
            assert_eq!(
                t.enqueued,
                [("kt-sched-r".to_owned(), datetime!(2026-12-15 10:00:00))],
                "{t:?}"
            );
            assert!(sim.work().await);
            clock.advance(time::Duration::seconds(2));
            let t = sim.tick(&mut a).await;
            assert_eq!(
                t.enqueued,
                [("kt-sched-r".to_owned(), datetime!(2026-12-15 10:00:08))],
                "{t:?}"
            );
            // `karat restore` drops only the slot keys of this DB (`SchedRedis::purge_slots`).
            let other = SchedRedis::new(sim.sr.redis.clone(), format!("{}x", sim.sr.db));
            let mut set = redis::cmd("SET");
            set.arg(slot_key(&other.db, "kt-sched-r")).arg("1");
            sim.sr.redis.query::<()>(&set).await.unwrap();
            assert_eq!(sim.sr.purge_slots().await.unwrap(), 1);
            let mut exists = redis::cmd("EXISTS");
            exists
                .arg(slot_key(&sim.sr.db, "kt-sched-r"))
                .arg(slot_key(&other.db, "kt-sched-r"));
            assert_eq!(sim.sr.redis.query::<u64>(&exists).await.unwrap(), 1);
            assert_eq!(other.purge_slots().await.unwrap(), 1);
            sim.cleanup().await;
        }

        /// The old leader (A) stops in the middle of a tick after the lease, B takes over after L, then A wakes up and
        /// continues its tick with a stale view: the slot script rejects it (the lease is not A's), A logs the lost
        /// lease at the next tick, and there are no duplicate slots.
        #[tokio::test]
        async fn old_leader_wakes_after_lease_is_taken() {
            let Some(url) = redis_url() else { return };
            let clock = Arc::new(FixedClock::new(datetime!(2026-12-15 10:00:00.200 UTC)));
            let mut sim = Sim::new(&url, clock.clone(), vec![cron_row("kt-sched-b")]);
            let mut a = sim.engine("A", 2);
            let mut b = sim.engine("B", 3);
            // Seconds 0..4: A leads, B is the standby.
            for _ in 0..4 {
                let ta = sim.tick(&mut a).await;
                assert!(ta.leader);
                assert!(!sim.tick(&mut b).await.leader);
                sim.work().await;
                clock.advance(time::Duration::seconds(1));
            }
            // A: the lease is extended at 10:00:04.2, then it stops before run_site (SIGSTOP).
            assert!(a.lease(&sim.sr, SITE).await.unwrap());
            let stale = sim.snapshot().await;
            let mut takeover = None;
            for s in 1..=14 {
                clock.advance(time::Duration::seconds(1));
                let tb = sim.tick(&mut b).await;
                if tb.leader && takeover.is_none() {
                    takeover = Some(s);
                }
                sim.work().await;
            }
            // L = 10 s from 10:00:04.2: B takes over at the first tick after 10:00:14.2 (<= L + tick).
            assert_eq!(takeover, Some(11));
            assert!(
                sim.enqueues.iter().any(|(_, _, t)| t == "B"),
                "B enqueued while A was stopped: {:?}",
                sim.enqueues
            );
            // A wakes up (SIGCONT) and continues its old tick: the lease rejects all slots.
            let before = sim.enqueues.len();
            let ta = sim.run_with(&mut a, stale).await;
            assert!(ta.enqueued.is_empty(), "{ta:?}");
            assert!(
                ta.refused.iter().all(|(_, o)| *o == SlotOutcome::LeaseLost),
                "{ta:?}"
            );
            // A's next tick: B holds the lease, A is no longer the leader.
            assert!(!sim.tick(&mut a).await.leader);
            assert_eq!(sim.sr.holder().await.unwrap().as_deref(), Some("B"));
            assert_eq!(sim.enqueues.len(), before);
            sim.check_unique();
            sim.cleanup().await;
        }

        /// Property test of event orders (a light proptest, the seed is printed; repeat with
        /// `KARAT_SCHED_PROP_SEED=<hex>`): ticks of A/B, SIGSTOP/SIGCONT of A (including a stop in the middle of a
        /// tick), the worker, and random clock advances. Invariants: per (SJT, slot) at most one enqueue, the slots per
        /// SJT are strictly increasing, executions <= enqueues, and every enqueue is done by the lease holder of that
        /// moment.
        #[tokio::test]
        async fn event_sequence_property() {
            let Some(url) = redis_url() else { return };
            let seed = std::env::var("KARAT_SCHED_PROP_SEED")
                .ok()
                .and_then(|s| u64::from_str_radix(s.trim_start_matches("0x"), 16).ok())
                .unwrap_or_else(|| Shuffler::from_entropy().next_u64());
            eprintln!("event_sequence_property: seed {seed:x} (KARAT_SCHED_PROP_SEED={seed:x})");
            let mut rng = Shuffler::new(seed);
            for case in 0..12 {
                let clock = Arc::new(FixedClock::new(datetime!(2026-12-15 10:00:00.100 UTC)));
                let mut sim = Sim::new(
                    &url,
                    clock.clone(),
                    vec![cron_row("kt-prop-a"), cron_row("kt-prop-b")],
                );
                let mut a = sim.engine("A", rng.next_u64());
                let mut b = sim.engine("B", rng.next_u64());
                let mut a_stopped = false;
                let mut a_mid_tick: Option<SiteSnapshot> = None;
                for _ in 0..150 {
                    match rng.next_u64() % 7 {
                        0 | 1 => {
                            let ms = 100 + i64::try_from(rng.next_u64() % 2_900).unwrap();
                            clock.advance(time::Duration::milliseconds(ms));
                        }
                        2 if !a_stopped => {
                            let n = sim.enqueues.len();
                            sim.tick(&mut a).await;
                            if sim.enqueues.len() > n {
                                assert_eq!(sim.sr.holder().await.unwrap().as_deref(), Some("A"));
                            }
                        }
                        3 => {
                            let n = sim.enqueues.len();
                            sim.tick(&mut b).await;
                            if sim.enqueues.len() > n {
                                assert_eq!(sim.sr.holder().await.unwrap().as_deref(), Some("B"));
                            }
                        }
                        4 => {
                            sim.work().await;
                        }
                        5 if !a_stopped => {
                            // SIGSTOP; half of the cases in the middle of a tick (after the lease, before run_site).
                            a_stopped = true;
                            if rng.next_u64().is_multiple_of(2)
                                && a.lease(&sim.sr, SITE).await.unwrap()
                            {
                                a_mid_tick = Some(sim.snapshot().await);
                            }
                        }
                        6 if a_stopped => {
                            // SIGCONT: continue the interrupted tick with a stale view.
                            a_stopped = false;
                            if let Some(stale) = a_mid_tick.take() {
                                let holder = sim.sr.holder().await.unwrap();
                                let n = sim.enqueues.len();
                                sim.run_with(&mut a, stale).await;
                                if sim.enqueues.len() > n {
                                    assert_eq!(
                                        holder.as_deref(),
                                        Some("A"),
                                        "seed {seed:x} case {case}: A enqueued without the lease"
                                    );
                                }
                            }
                        }
                        _ => {}
                    }
                }
                sim.check_unique();
                sim.cleanup().await;
            }
        }
    }
}
