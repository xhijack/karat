//! Scheduler (FR-JOB-3, M5-D9 d): port `frappe/utils/scheduler.py` (`start_scheduler`, `sleep_duration`,
//! `enqueue_events_for_all_sites`, `enqueue_events_for_site`, `enqueue_events`, `is_scheduler_inactive`) dan
//! `core/doctype/scheduled_job_type/scheduled_job_type.py:ScheduledJobType.enqueue` untuk `karat schedule` dan
//! `karat dev`.
//!
//! Satu tick per site (urutan site diacak seperti upstream):
//!
//! 1. **Lease pemimpin** per site di Redis `redis_queue` (kunci `<db>|karat:sched:leader`, M5-D9 d dan e):
//!    `L = max(3 × tick, 10 detik)`; diambil bila kosong atau kedaluwarsa, diperpanjang bila token sendiri. Proses
//!    yang bukan pemimpin melewati site itu (cadangan; DEV-53: `bench schedule` kedua keluar segera karena FileLock
//!    non-blocking, `utils/scheduler.py:35-53`). Kedaluwarsa logis memakai jam pemanggil (`Clock`, sama dengan
//!    jam yang mengisi slot), sehingga uji `FixedClock` deterministik; `PEXPIRE` hanya pembersih. Asumsi: jam
//!    proses scheduler satu deployment sinkron (NTP), seperti penjadwalan cron itu sendiri.
//! 2. **Inactive** (`is_scheduler_inactive`): config site dibaca ulang dari berkas setiap tick (`maintenance_mode`,
//!    `pause_scheduler`, `disable_scheduler`) dan `enable_scheduler` dibaca langsung dari `tabSingles` (bukan cache
//!    System Settings), jadi `karat scheduler disable` berlaku pada tick berikutnya.
//! 3. SJT `stopped = 0` (`frappe.get_all(..., fields="*")`) diacak; per SJT `get_next_execution(last_execution or
//!    creation)` dibanding `now_datetime()` zona sistem. Method manifest Unported/Permanen dilewati dengan WARN sekali
//!    per proses (STUB S-JOB-01, [`crate::manifest`]). `CroniterBadCronError` dicatat "Invalid Job on {site} -
//!    {name}" lalu lanjut (upstream); `CroniterBadDateError` dicatat lalu lanjut (DEV-52; upstream menghentikan sisa
//!    SJT site pada tick itu); galat lain (mis. `croniter(None)`, `QueueOverloaded`, DB) mengakhiri site pada tick
//!    itu dengan log "Exception in Enqueue Events for Site {site}" seperti upstream.
//! 4. **Slot atomik** (skrip `enqueue_scheduled`): dalam satu skrip Lua token lease diperiksa ulang (pemimpin lama
//!    yang bangun sesudah lease diambil tidak meng-enqueue), lalu dedup `is_job_in_queue` (`scheduled_job||<name>`
//!    berstatus queued/started: log upstream "Skipped queueing ..."), lalu pagar slot `<db>|karat:sched:slot:<sjt>`
//!    (slot = `next_execution`), lalu push seperti `enqueue.lua` (isi skrip itu dipakai apa adanya). Pagar slot hanya
//!    menolak slot yang job-nya berakhir sesudah keadaan DB tick dibaca (pandangan `last_execution` basi; penghitung
//!    `<db>|karat:sched:ended`, G3D-1/K-M5-53). Selain itu semantik upstream: job yang gagal atau ditinggalkan
//!    sebelum Start, dihapus dari antrean, atau `last_execution` yang mundur sesudah restore di-enqueue ulang pada
//!    tick berikutnya. Slot yang terlambat digabung seperti upstream (`last_execution` diisi saat job mulai).
//!    Envelope sama dengan `frappe.enqueue(run_scheduled_job, queue=get_queue_name(), job_type=method,
//!    job_id=rq_job_id, scheduled_job_type=name)` sebagai Administrator.
//!
//! Baris log (target `scheduler`, JSON di `karat schedule`) dipakai uji hitam acceptance 3
//! (`crates/karat-cli/tests/scheduler_two_procs.rs`): "lease pemimpin diambil", "lease pemimpin hilang",
//! "slot di-enqueue", "slot ditolak lease", "Skipped queueing ...", "slot sudah di-enqueue".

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
use karat_http::AppState;
use serde_json::{Map, Value as Json};
use std::collections::HashMap;
use std::future::Future;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use time::{OffsetDateTime, PrimitiveDateTime};

/// `DEFAULT_SCHEDULER_TICK = 4 * 60`.
pub const DEFAULT_SCHEDULER_TICK: u64 = 4 * 60;
/// Batas bawah L (M5-D9 d).
pub const MIN_LEASE_MS: u64 = 10_000;
/// Umur kunci slot (detik). Pagar slot hanya memagari pandangan `last_execution` basi (job slot itu berakhir sesudah
/// keadaan DB dibaca, [`ENQUEUE_SCHEDULED`]); umur kunci hanya pembersih, bukan bagian semantik.
pub const SLOT_TTL_SECS: u64 = 86_400;
/// User `frappe.connect()` proses scheduler.
const SCHEDULER_USER: &str = "Administrator";

/// Skrip lease pemimpin (M5-D9 d).
///
/// ARGV: 1 kunci lease, 2 token, 3 sekarang (ms), 4 L (ms), 5 umur pembersih (ms).
/// Hasil: `{kode, pemegang sebelumnya}`; kode 1 diperpanjang (token sendiri), 2 diambil (kosong atau kedaluwarsa),
/// 0 dipegang proses lain.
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

/// Lepas lease bila masih milik token (shutdown hangat). ARGV: 1 kunci lease, 2 token. Hasil 1/0.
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

/// Skrip slot atomik: `enqueue.lua` dibungkus fungsi (ARGV-nya parameter), didahului pemeriksaan lease, dedup, dan
/// pagar slot.
///
/// Pagar slot (G3D-1, K-M5-53) hanya berlaku untuk jendela pandangan `last_execution` basi: kunci slot berisi
/// `<slot>` selama job slot itu belum berakhir, lalu `<slot>:<n>` begitu job itu berakhir (`finish.lua`, atau `reap.lua`
/// saat ditinggalkan), dengan `n` = `INCR <db>|karat:sched:ended`. Scheduler membaca penghitung itu sebelum keadaan DB
/// ([`SiteSnapshot::ended_seq`]). Bila `n` lebih besar dari nilai yang dibaca, job slot itu berakhir sesudah keadaan
/// DB dibaca. `last_execution` yang ditulis job saat Start (commit sebelum job berakhir) mungkin belum terlihat, jadi
/// slot yang sama tidak di-enqueue lagi. Selain itu skrip mengikuti upstream
/// (`ScheduledJobType.enqueue`: hanya `is_event_due()` dan `is_job_in_queue()`). Job yang gagal atau ditinggalkan
/// sebelum Start, dihapus dari antrean, atau slot yang dihitung dari `last_execution` pulihan (restore) di-enqueue
/// ulang pada tick berikutnya. `n` di atas penghitung sekarang (penghitung hilang) tidak memagari.
///
/// ARGV: 1 kunci lease, 2 token, 3 sekarang (ms), 4 kunci slot, 5 slot (ms), 6 TTL slot (detik), 7 kunci penghitung
/// akhir, 8 nilai penghitung yang dibaca sebelum keadaan DB, 9.. ARGV `enqueue.lua` (9 prefix antrean, 10 id job,
/// ...). Sesudah push, hash job diberi `sched_slot_key`, `sched_slot`, `sched_ended_key` (dibaca `finish.lua` dan
/// `reap.lua`; `enqueue.lua` biasa membuangnya).
/// Hasil: -1 lease bukan milik token, -2 job masih queued/started, -3 slot sudah di-enqueue dan pandangan basi,
/// selain itu panjang antrean sesudah push.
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

/// Galat scheduler.
#[derive(Debug, thiserror::Error)]
pub enum SchedError {
    #[error("scheduler_tick_interval {0} tidak sah (harus > 0)")]
    BadTick(i64),
    #[error("karat schedule: tidak ada site untuk dilayani")]
    NoSites,
    #[error(transparent)]
    Jobs(#[from] JobsError),
    #[error("{0}")]
    Other(String),
}

/// `get_scheduler_tick()`: `cint(conf.scheduler_tick_interval) or DEFAULT_SCHEDULER_TICK` dari
/// `common_site_config` (`frappe.get_conf()` tanpa site). Nilai negatif ditolak (upstream: `time.sleep` negatif
/// `ValueError` saat tick pertama).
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

/// `sleep_duration(tick)`: tick bawaan 240 dirata ke kelipatan 4 menit jam UTC (`now.replace(second=0) +
/// timedelta(minutes=left_minutes)`, mikrodetik ikut seperti upstream); tick lain apa adanya.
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

/// L = max(3 × tick, 10 detik) (ms).
pub fn lease_ms(tick: u64) -> u64 {
    tick.saturating_mul(3_000).max(MIN_LEASE_MS)
}

/// Prefix kunci scheduler DB `db` (`<db>|karat:sched:`).
pub fn sched_prefix(db: &str) -> String {
    format!("{db}|karat:sched:")
}

/// Kunci lease pemimpin DB `db`.
pub fn leader_key(db: &str) -> String {
    format!("{}leader", sched_prefix(db))
}

/// Kunci slot SJT `name` DB `db`.
pub fn slot_key(db: &str, name: &str) -> String {
    format!("{}slot:{name}", sched_prefix(db))
}

/// Pola semua kunci slot DB `db` (dibuang `karat restore`/`partial-restore`, G3D-1).
pub fn slot_pattern(db: &str) -> String {
    format!("{}slot:*", sched_prefix(db))
}

/// Penghitung akhir job terjadwal DB `db` (`INCR` di `finish.lua`/`reap.lua`, dibaca sebelum keadaan DB; G3D-1).
pub fn ended_key(db: &str) -> String {
    format!("{}ended", sched_prefix(db))
}

/// Nilai slot untuk pagar: ms epoch jam dinding naive (monoton dalam satu zona).
pub fn slot_ms(slot: PrimitiveDateTime) -> i64 {
    let ns = slot.assume_utc().unix_timestamp_nanos() / 1_000_000;
    i64::try_from(ns).unwrap_or(i64::MAX)
}

/// Hasil lease.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lease {
    /// Token sendiri diperpanjang.
    Renewed,
    /// Diambil; `previous` = token pemegang sebelumnya (kosong bila tidak ada).
    Acquired { previous: String },
    /// Dipegang proses lain.
    Held { holder: String },
}

impl Lease {
    pub fn is_leader(&self) -> bool {
        !matches!(self, Lease::Held { .. })
    }
}

/// Hasil skrip slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlotOutcome {
    /// Didorong; panjang antrean sesudahnya.
    Enqueued(u64),
    /// Token lease bukan milik pemanggil lagi.
    LeaseLost,
    /// `is_job_in_queue`: job SJT masih queued/started.
    InQueue,
    /// Slot ini (atau yang lebih baru) sudah di-enqueue dan job-nya berakhir sesudah keadaan DB dibaca (pandangan
    /// `last_execution` basi).
    SlotTaken,
}

/// Redis scheduler satu DB (antrean `redis_queue`).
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
    JobsError::Response(format!("balasan {script} tidak dikenal: {v:?}"))
}

/// `cint(conf.<key>) or bawaan` (TTL registri `enqueue`).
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

    /// Ambil atau perpanjang lease.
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

    /// Lepas lease bila masih milik `token`.
    pub async fn release(&self, token: &str) -> Result<bool, JobsError> {
        let v = self
            .redis
            .eval(&RELEASE, &[leader_key(&self.db), token.to_owned()])
            .await?;
        Ok(int_of(&v) == Some(1))
    }

    /// Pemegang lease sekarang (uji dan `karat scheduler status -v`).
    pub async fn holder(&self) -> Result<Option<String>, JobsError> {
        let mut c = redis::cmd("HGET");
        c.arg(leader_key(&self.db)).arg("token");
        self.redis.query(&c).await
    }

    /// Nilai penghitung akhir job terjadwal ([`ended_key`]); dibaca sebelum keadaan DB tick (0 bila belum ada).
    pub async fn ended_seq(&self) -> Result<u64, JobsError> {
        let mut c = redis::cmd("GET");
        c.arg(ended_key(&self.db));
        let v: Option<u64> = self.redis.query(&c).await?;
        Ok(v.unwrap_or(0))
    }

    /// Buang semua kunci slot DB ini (`karat restore`/`partial-restore`: `last_execution` pulihan membuat slot
    /// tersimpan basi; G3D-1, K-M5-53). Hasil: jumlah kunci yang dibuang.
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

    /// Panjang antrean `queue` (`_check_queue_size`).
    pub async fn queue_len(&self, queue: QueueName) -> Result<u64, JobsError> {
        let mut c = redis::cmd("LLEN");
        c.arg(format!(
            "{}q:{}",
            crate::queue::prefix(&self.db),
            queue.as_str()
        ));
        self.redis.query(&c).await
    }

    /// Skrip slot atomik untuk `env` (lihat [`ENQUEUE_SCHEDULED`]); `seen` = [`SiteSnapshot::ended_seq`].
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
            .map_err(|e| JobsError::Response(format!("envelope job tidak terserialisasi: {e}")))?;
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

/// Satu baris `tabScheduled Job Type` (`stopped = 0`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SjtRow {
    pub name: String,
    pub method: String,
    pub frequency: Option<String>,
    pub cron_format: Option<String>,
    pub last_execution: Option<PrimitiveDateTime>,
    pub creation: Option<PrimitiveDateTime>,
}

/// Keadaan site yang dibaca setiap tick.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SiteSnapshot {
    /// `System Settings.enable_scheduler` dari `tabSingles`.
    pub enable_scheduler: bool,
    /// `System Settings.time_zone` (`get_system_timezone`: kosong = Asia/Kolkata).
    pub time_zone: Option<String>,
    pub jobs: Vec<SjtRow>,
    /// Masukan `schedule_jobs_based_on_activity` (hanya dibaca bila `dormant_days` > 0).
    pub activity: Activity,
    /// Nilai [`SchedRedis::ended_seq`] yang dibaca SEBELUM baris DB di atas (pagar pandangan basi, G3D-1). Penyedia
    /// keadaan tidak mengisinya; [`Scheduler`] mengisinya sendiri.
    pub ended_seq: u64,
}

/// Domain Frappe Cloud (`utils/frappecloud.py:FRAPPE_CLOUD_DOMAINS`).
pub const FRAPPE_CLOUD_DOMAINS: [&str; 4] =
    ["frappe.cloud", "erpnext.com", "frappehr.com", "frappe.dev"];

/// Masukan `utils/scheduler.py:schedule_jobs_based_on_activity` dari DB.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Activity {
    /// `cint(System Settings.dormant_days)`.
    pub dormant_days: i64,
    /// `User.last_active` terbaru (`get_value("User", {}, "last_active", order_by="last_active desc")`).
    pub last_active: Option<PrimitiveDateTime>,
    /// `Scheduled Job Log.creation` terbaru (`_get_last_creation_timestamp`).
    pub last_job_log: Option<PrimitiveDateTime>,
}

/// `utils/scheduler.py:schedule_jobs_based_on_activity` + `is_dormant`: `false` = site dorman yang sudah menjalankan
/// job dalam 24 jam terakhir, jadi tick ini tidak meng-enqueue apa pun. `is_dormant` hanya berlaku di site berdomain
/// Frappe Cloud (`on_frappecloud`) tanpa `developer_mode`. `now_local` = `now_datetime()` zona sistem. Cache
/// `@redis_cache(ttl=3600)` `is_dormant` tidak ditiru (dibaca setiap tick; ambangnya dalam hari).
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

/// Alasan site tidak aktif (`is_scheduler_inactive`), `None` = aktif. `conf` = config site yang dibaca ulang.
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

/// Keputusan per SJT pada satu tick.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    /// Jatuh tempo; `slot` = `next_execution` (naive zona sistem).
    Due {
        slot: PrimitiveDateTime,
    },
    NotDue,
    /// Jatuh tempo tetapi method Unported/Permanen (S-JOB-01).
    Skipped(manifest::Status),
    /// `CroniterBadCronError` (upstream: log lalu lanjut).
    BadCron(String),
    /// `CroniterBadDateError` (DEV-52: log lalu lanjut).
    BadDate(String),
    /// Galat lain: sisa SJT site dilewati pada tick ini (upstream `log_exc`).
    Abort(String),
}

/// `ScheduledJobType.is_event_due()` + manifest untuk satu baris.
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
        // STUB S-JOB-01: method Unported/Permanen tidak di-enqueue (upstream meng-enqueue semua SJT jatuh tempo).
        Some(st) if st.is_skipped() => Decision::Skipped(st),
        _ => Decision::Due { slot: next },
    }
}

/// Pengacak xorshift64* (urutan site dan SJT, `random.shuffle`); benih dari `RandomState` std.
#[derive(Debug, Clone)]
pub struct Shuffler(u64);

impl Shuffler {
    pub fn new(seed: u64) -> Self {
        Self(seed | 1)
    }

    /// Benih acak per proses.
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

/// Ringkasan satu tick satu site (uji dan log debug).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SiteTick {
    pub leader: bool,
    pub inactive: Option<&'static str>,
    /// `(sjt, slot)` yang di-enqueue.
    pub enqueued: Vec<(String, PrimitiveDateTime)>,
    /// `(sjt, hasil)` skrip slot yang tidak meng-enqueue.
    pub refused: Vec<(String, SlotOutcome)>,
    pub skipped: Vec<String>,
    pub errors: Vec<String>,
    pub aborted: Option<String>,
}

/// Mesin tick (tanpa `AppState`): lease + keputusan + skrip slot, dengan jam yang bisa diganti (`FixedClock`).
pub struct Engine {
    pub token: String,
    pub tick: u64,
    pub clock: Arc<dyn Clock>,
    pub shuffler: Shuffler,
    /// Site yang terakhir dipimpin proses ini (log transisi lease).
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

/// Token lease proses ini: `<pid>:<acak>`.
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

    /// Langkah 1: lease site `site` (log transisi).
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
                "lease pemimpin diambil"
            ),
            Lease::Held { holder } if was => tracing::warn!(
                target: "scheduler",
                site = %site,
                token = %self.token,
                holder = %holder,
                "lease pemimpin hilang"
            ),
            _ => {}
        }
        let leader = lease.is_leader();
        self.leading.insert(site.to_owned(), leader);
        Ok(leader)
    }

    /// Langkah 2-4 untuk site yang dipimpin: `conf` config site yang dibaca ulang, `snap` keadaan DB.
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
            tracing::debug!(target: "scheduler", site = %site, reason, "scheduler tidak aktif untuk site");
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
                abort(&mut out, site, format!("zona waktu {tz}: {e}"));
                return out;
            }
        };
        // `utc_to_zone` memotong ke mikrodetik: dibulatkan supaya offset zona bulat (25200, bukan 25199).
        let tz_offset_s = (now_local.assume_utc() - now_utc.replace_offset(time::UtcOffset::UTC))
            .as_seconds_f64()
            .round() as i64;
        if !schedule_based_on_activity(site, conf, &snap.activity, now_local) {
            tracing::debug!(target: "scheduler", site = %site, "site dorman sudah menjalankan job dalam 24 jam");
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
                    // DEV-52: upstream menghentikan sisa SJT site pada tick ini.
                    tracing::error!(target: "scheduler", site = %site, sjt = %row.name, error = %e,
                        "CroniterBadDateError pada {site} - {}, dilewati (DEV-52)", row.name);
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

    /// `ScheduledJobType.enqueue()` satu SJT jatuh tempo lewat skrip slot.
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
        // `_check_queue_size` (enqueue langkah 6-7): QueueOverloaded mengakhiri site pada tick ini.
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
                "slot di-enqueue"
            ),
            SlotOutcome::LeaseLost => tracing::warn!(
                target: "scheduler",
                site = %site,
                sjt = %row.name,
                slot = %slot_text,
                slot_ms = slot_value,
                token = %self.token,
                "slot ditolak lease: lease pemimpin bukan milik proses ini lagi"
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
                "slot sudah di-enqueue"
            ),
        }
        Ok(outcome)
    }
}

fn abort(out: &mut SiteTick, site: &str, err: String) {
    tracing::error!(target: "scheduler", site = %site, error = %err, "Exception in Enqueue Events for Site {site}");
    out.aborted = Some(err);
}

/// Baca keadaan site langsung dari DB: `tabSingles` System Settings (`enable_scheduler`, `time_zone`,
/// `dormant_days`) dan SJT `stopped = 0`; masukan `is_dormant` (User `last_active` dan SJL terbaru) hanya bila
/// `activity_needed` (site berdomain Frappe Cloud) dan `dormant_days` > 0.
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
        // `is_dormant`/`_get_last_creation_timestamp`: hanya relevan di site Frappe Cloud, dibaca bila ambang ada.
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

/// Penyedia keadaan site untuk [`Scheduler`] (DB nyata; uji boleh memasang penyedia lain).
pub trait SnapshotSource: Send + Sync {
    fn load<'a>(&'a self, site: &'a Site) -> BoxFuture<'a, Result<SiteSnapshot, String>>;
}

/// [`load_snapshot`] atas pool site.
#[derive(Debug, Clone, Copy, Default)]
pub struct DbSource;

impl SnapshotSource for DbSource {
    fn load<'a>(&'a self, site: &'a Site) -> BoxFuture<'a, Result<SiteSnapshot, String>> {
        Box::pin(async move {
            // `is_dormant` hanya berlaku di domain Frappe Cloud: query aktivitas tidak dijalankan untuk site lain.
            let fc = FRAPPE_CLOUD_DOMAINS.iter().any(|d| site.name.ends_with(d));
            load_snapshot(&site.pool, fc)
                .await
                .map_err(|e| e.to_string())
        })
    }
}

/// Config site dibaca ulang dari berkas (`frappe.init(site)` setiap tick upstream).
async fn fresh_conf(sites_path: &Path, site: &str) -> Result<SiteConfig, String> {
    let path = sites_path.to_path_buf();
    let name = site.to_owned();
    karat_http::tasks::blocking(move || karat_core::config::site_config(&path, Some(&name)))
        .await
        .map_err(|e| e.message)?
        .map_err(|e| e.to_string())
}

/// Scheduler proses (`karat schedule`, `karat dev`).
pub struct Scheduler {
    pub state: AppState,
    pub sites: Vec<String>,
    pub engine: Engine,
    source: Arc<dyn SnapshotSource>,
    clients: RedisClients,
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
        }
    }

    /// Ganti penyedia keadaan site (uji).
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
            .map_err(|e| e.to_string())?;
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
        // Satu baris per tick per site (debug): pemeriksa acceptance 3 memakainya untuk mengenali tick yang macet
        // (host sibuk) dan memisahkan kejadian per tick.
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
        let conf = match fresh_conf(&self.state.paths.sites, name).await {
            Ok(c) => c,
            Err(e) => {
                abort(&mut out, name, e);
                return out;
            }
        };
        // Penghitung akhir job terjadwal dibaca SEBELUM keadaan DB (pagar pandangan basi, G3D-1).
        let seen = match sr.ended_seq().await {
            Ok(n) => n,
            Err(e) => {
                abort(&mut out, name, format!("penghitung akhir: {e}"));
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

    /// `enqueue_events_for_all_sites()`: semua site, urutan diacak.
    pub async fn tick_all(&mut self) {
        let mut names = self.sites.clone();
        self.engine.shuffler.shuffle(&mut names);
        for name in &names {
            self.tick_site(name).await;
        }
    }

    /// Lepas lease yang dipegang (shutdown hangat).
    pub async fn release_all(&mut self) {
        for name in self.sites.clone() {
            if let Ok((_, sr)) = self.sched_redis(&name).await {
                match sr.release(&self.engine.token).await {
                    Ok(true) => {
                        tracing::info!(target: "scheduler", site = %name, token = %self.engine.token,
                        "lease pemimpin dilepas")
                    }
                    Ok(false) => {}
                    Err(e) => tracing::warn!(target: "scheduler", site = %name, error = %e,
                        "lease pemimpin gagal dilepas"),
                }
            }
        }
    }

    /// `start_scheduler()`: `sleep(sleep_duration(tick))` lalu tick semua site, sampai `shutdown` selesai.
    pub async fn run(mut self, shutdown: impl Future<Output = ()>) -> Result<(), SchedError> {
        if self.sites.is_empty() {
            return Err(SchedError::NoSites);
        }
        tokio::pin!(shutdown);
        loop {
            let wait = sleep_duration(self.engine.tick, self.engine.clock.now_utc());
            tokio::select! {
                () = &mut shutdown => break,
                () = tokio::time::sleep(wait) => {}
            }
            self.tick_all().await;
        }
        self.release_all().await;
        tracing::info!(target: "scheduler", token = %self.engine.token, "karat schedule berhenti");
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;
    use time::macros::datetime;

    #[test]
    fn tick_dari_common_site_config() {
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
    fn sleep_duration_rata_empat_menit_utc() {
        // 12:01:30 -> 12:04:00.
        let d = sleep_duration(240, datetime!(2026-12-15 12:01:30 UTC));
        assert_eq!(d, Duration::from_secs(150));
        // Tepat di kelipatan: upstream tetap menunggu satu tick penuh (left_minutes = 4).
        let d = sleep_duration(240, datetime!(2026-12-15 12:04:00 UTC));
        assert_eq!(d, Duration::from_secs(240));
        // Mikrodetik ikut (replace(second=0) tidak membuang mikrodetik): 12:03:59.5 -> 12:04:00.5.
        let d = sleep_duration(240, datetime!(2026-12-15 12:03:59.5 UTC));
        assert_eq!(d, Duration::from_secs(1));
        // Tick lain apa adanya.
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
    fn lease_minimal_sepuluh_detik() {
        assert_eq!(lease_ms(1), 10_000);
        assert_eq!(lease_ms(3), 10_000);
        assert_eq!(lease_ms(4), 12_000);
        assert_eq!(lease_ms(240), 720_000);
    }

    #[test]
    fn kunci_scheduler_di_ruang_karat_sched() {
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
    fn keputusan_per_sjt() {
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
        // Unported jatuh tempo: dilewati.
        let r = row("b", "frappe.email.queue.flush", "All", None);
        assert!(matches!(
            decide("s", &r, datetime!(2026-12-15 11:00:00), None),
            Decision::Skipped(manifest::Status::Unported { .. })
        ));
        // Belum jatuh tempo: Unported tidak di-WARN.
        assert_eq!(decide("s", &r, now, None), Decision::NotDue);
        // Cron rusak: BadCron.
        let r = row("c", "app.tugas", "Cron", Some("99 * * * *"));
        assert!(matches!(decide("s", &r, now, None), Decision::BadCron(_)));
        // Tanggal mustahil: BadDate (DEV-52).
        let r = row("d", "app.tugas", "Cron", Some("0 0 30 2 *"));
        assert!(matches!(decide("s", &r, now, None), Decision::BadDate(_)));
        // Cron tanpa cron_format: croniter(None) -> galat lain, akhiri site.
        let r = row("e", "app.tugas", "Cron", None);
        assert!(matches!(decide("s", &r, now, None), Decision::Abort(_)));
        // Dasar kosong: now_datetime().
        let mut r = row("f", "app.tugas", "Cron", Some("* * * * * */2"));
        r.creation = None;
        assert_eq!(decide("s", &r, now, None), Decision::NotDue);
    }

    #[test]
    fn site_dorman_hanya_di_domain_frappe_cloud() {
        let conf = |v: Json| SiteConfig(serde_json::from_value(v).unwrap());
        let t = |s: &str| {
            PrimitiveDateTime::parse(
                s,
                time::macros::format_description!("[year]-[month]-[day] [hour]:[minute]:[second]"),
            )
            .unwrap()
        };
        let now = t("2026-12-15 12:00:00");
        let dorman = Activity {
            dormant_days: 4,
            last_active: Some(t("2026-12-01 00:00:00")),
            last_job_log: Some(t("2026-12-15 01:00:00")),
        };
        let none = conf(serde_json::json!({}));
        // Bukan domain Frappe Cloud atau developer_mode: selalu dijadwalkan.
        assert!(schedule_based_on_activity(
            "karat.localhost",
            &none,
            &dorman,
            now
        ));
        assert!(schedule_based_on_activity(
            "a.frappe.cloud",
            &conf(serde_json::json!({"developer_mode": 1})),
            &dorman,
            now
        ));
        // Dorman dan job terakhir < 24 jam: tidak dijadwalkan.
        assert!(!schedule_based_on_activity(
            "a.frappe.cloud",
            &none,
            &dorman,
            now
        ));
        // Job terakhir >= 24 jam, atau belum ada: dijadwalkan.
        let lama = Activity {
            last_job_log: Some(t("2026-12-14 12:00:00")),
            ..dorman.clone()
        };
        assert!(schedule_based_on_activity(
            "a.erpnext.com",
            &none,
            &lama,
            now
        ));
        let kosong = Activity {
            last_job_log: None,
            ..dorman.clone()
        };
        assert!(schedule_based_on_activity(
            "a.frappe.dev",
            &none,
            &kosong,
            now
        ));
        // Aktif (last_active dalam ambang) atau ambang 0: dijadwalkan.
        let aktif = Activity {
            last_active: Some(t("2026-12-14 00:00:00")),
            ..dorman.clone()
        };
        assert!(schedule_based_on_activity(
            "a.frappehr.com",
            &none,
            &aktif,
            now
        ));
        let nol = Activity {
            dormant_days: 0,
            ..dorman.clone()
        };
        assert!(schedule_based_on_activity(
            "a.frappe.cloud",
            &none,
            &nol,
            now
        ));
        // last_active kosong = dorman.
        let tanpa_user = Activity {
            last_active: None,
            ..dorman
        };
        assert!(!schedule_based_on_activity(
            "a.frappe.cloud",
            &none,
            &tanpa_user,
            now
        ));
    }

    #[test]
    fn inactive_menurut_urutan_upstream() {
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
    fn shuffler_deterministik_per_benih() {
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

    /// Uji dengan Redis Karat nyata (`KARAT_TEST_REDIS`; tanpa itu dilewati dengan pesan): lease, slot atomik, dan
    /// pemimpin lama yang bangun sesudah lease diambil, dengan `FixedClock` (deterministik). Setiap uji memakai DB
    /// acak `karat_test_sched_<pid>_<n>` dan menghapus kuncinya (aturan A9); tanpa FLUSHALL.
    mod redis_nyata {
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
                eprintln!("KARAT_TEST_REDIS tidak diset, uji scheduler Redis dilewati");
            }
            url
        }

        static SEQ: AtomicU64 = AtomicU64::new(0);

        /// Satu site tiruan: Redis nyata, SJT di memori, worker tiruan.
        struct Sim {
            sr: SchedRedis,
            sq: SiteQueue,
            clock: Arc<FixedClock>,
            conf: SiteConfig,
            rows: Vec<SjtRow>,
            /// `(sjt, slot)` per enqueue (urutan kejadian) dan token pengenqueue.
            enqueues: Vec<(String, PrimitiveDateTime, String)>,
            /// `(sjt, mulai)` per eksekusi worker tiruan.
            executions: Vec<(String, PrimitiveDateTime)>,
            /// A9 di jalur gagal (G3-fix-b): kunci `<db>|*` dibuang saat `Sim` di-drop, juga bila uji panik.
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

            /// Keadaan site seperti [`Scheduler`]: penghitung akhir dibaca sebelum baris SJT.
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

            /// Satu tick penuh engine `e` (lease lalu run_site bila pemimpin).
            async fn tick(&mut self, e: &mut Engine) -> SiteTick {
                if !e.lease(&self.sr, SITE).await.unwrap() {
                    return SiteTick::default();
                }
                let snap = self.snapshot().await;
                self.run_with(e, snap).await
            }

            /// run_site dengan snapshot tertentu (boleh basi: pemimpin lama yang bangun di tengah tick).
            async fn run_with(&mut self, e: &mut Engine, snap: SiteSnapshot) -> SiteTick {
                let t = e.run_site(&self.sr, SITE, &self.conf, snap, 1).await;
                for (name, slot) in &t.enqueued {
                    self.enqueues.push((name.clone(), *slot, e.token.clone()));
                }
                t
            }

            /// Worker tiruan: ambil satu job, `log_status(Start)` (`last_execution = now`), lalu selesai.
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

            /// Worker tiruan: ambil satu job lalu gagal sebelum Start (`run_scheduled_job` dengan
            /// `maintenance_mode`: InReadOnlyMode di luar `try`, `last_execution` tidak diisi).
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

            /// I1: per (SJT, slot) paling banyak satu enqueue dan satu eksekusi; slot per SJT naik tegas.
            fn check_unique(&self) {
                let mut seen = HashSet::new();
                let mut last: BTreeMap<&str, PrimitiveDateTime> = BTreeMap::new();
                for (name, slot, token) in &self.enqueues {
                    assert!(
                        seen.insert((name.clone(), *slot)),
                        "slot ganda {name} {slot} oleh {token}: {:?}",
                        self.enqueues
                    );
                    if let Some(prev) = last.insert(name, *slot) {
                        assert!(prev < *slot, "slot mundur {name}: {prev} lalu {slot}");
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

        #[tokio::test]
        async fn lease_diambil_diperpanjang_dan_dilepas() {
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
            // Tepat di batas exp: masih milik A (exp < now kedaluwarsa).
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
            assert!(!sim.sr.release("A").await.unwrap());
            assert!(sim.sr.release("B").await.unwrap());
            assert_eq!(sim.sr.holder().await.unwrap(), None);
            sim.cleanup().await;
        }

        #[tokio::test]
        async fn slot_atomik_dedup_dan_pagar() {
            let Some(url) = redis_url() else { return };
            let clock = Arc::new(FixedClock::new(datetime!(2026-12-15 10:00:00.300 UTC)));
            let mut sim = Sim::new(&url, clock.clone(), vec![cron_row("kt-sched-a")]);
            let mut a = sim.engine("A", 1);
            let t = sim.tick(&mut a).await;
            assert_eq!(
                t.enqueued,
                [("kt-sched-a".to_owned(), datetime!(2026-12-15 10:00:00))]
            );
            // Tick berikutnya sebelum worker: job masih queued -> dedup.
            clock.advance(time::Duration::seconds(1));
            let t = sim.tick(&mut a).await;
            assert_eq!(t.refused, [("kt-sched-a".to_owned(), SlotOutcome::InQueue)]);
            // Worker menjalankan; tick dengan pandangan basi (last_execution lama) -> pagar slot.
            let stale = sim.snapshot().await;
            assert!(sim.work().await);
            let t = sim.run_with(&mut a, stale).await;
            assert_eq!(
                t.refused,
                [("kt-sched-a".to_owned(), SlotOutcome::SlotTaken)]
            );
            // Pandangan segar: belum jatuh tempo sampai 10:00:02.
            let t = sim.tick(&mut a).await;
            assert!(t.enqueued.is_empty() && t.refused.is_empty());
            clock.advance(time::Duration::seconds(1));
            let t = sim.tick(&mut a).await;
            assert_eq!(
                t.enqueued,
                [("kt-sched-a".to_owned(), datetime!(2026-12-15 10:00:02))]
            );
            // Envelope sama dengan frappe.enqueue(run_scheduled_job, ...).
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

        /// G3D-1 (K-M5-53): job slot yang tidak pernah mencapai Start di-enqueue ulang pada tick berikutnya, seperti
        /// upstream (`core/doctype/scheduled_job_type/scheduled_job_type.py:ScheduledJobType.enqueue` hanya memeriksa
        /// `is_event_due()` dan `is_job_in_queue()`; `run_scheduled_job` melempar InReadOnlyMode sebelum `execute`,
        /// jadi `last_execution` tidak diisi). Tiga jalan: gagal sebelum Start (maintenance), ditinggalkan sesudah
        /// `job_max_attempts` (`reap.lua`, DEV-47), dan dihapus dari antrean. Pandangan basi (keadaan DB dibaca sebelum
        /// job slot itu berakhir) tetap ditolak pagar slot.
        #[tokio::test]
        async fn slot_gagal_sebelum_start_dienqueue_ulang_tick_berikutnya() {
            let Some(url) = redis_url() else { return };
            let clock = Arc::new(FixedClock::new(datetime!(2026-12-15 10:00:00.300 UTC)));
            let mut sim = Sim::new(&url, clock.clone(), vec![cron_row("kt-sched-f")]);
            let mut a = sim.engine("A", 4);
            let name = || "kt-sched-f".to_owned();
            let slot0 = datetime!(2026-12-15 10:00:00);
            assert_eq!(sim.tick(&mut a).await.enqueued, [(name(), slot0)]);
            // Keadaan DB dibaca sebelum job slot0 berakhir: pandangan basi ditolak pagar slot.
            let stale = sim.snapshot().await;
            assert!(sim.fail_before_start().await);
            // Job yang berakhir menandai kunci slotnya `<slot>:<n>` (finish.lua).
            let key = slot_key(&sim.sr.db, "kt-sched-f");
            let mut get = redis::cmd("GET");
            get.arg(&key);
            let marked: Option<String> = sim.sr.redis.query(&get).await.unwrap();
            assert_eq!(marked, Some(format!("{}:1", slot_ms(slot0))));
            let t = sim.run_with(&mut a, stale).await;
            assert_eq!(t.refused, [(name(), SlotOutcome::SlotTaken)]);
            // Tick berikutnya: slot0 masih jatuh tempo (last_execution kosong) dan tidak di antrean -> enqueue ulang.
            clock.advance(time::Duration::seconds(1));
            let t = sim.tick(&mut a).await;
            assert_eq!(t.enqueued, [(name(), slot0)], "{t:?}");
            // Ditinggalkan sebelum Start: lease kedaluwarsa dan batas percobaan 1 -> failed AbandonedJobError.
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
            assert_eq!(t.enqueued, [(name(), slot0)], "sesudah reap: {t:?}");
            // Dihapus dari antrean (`job.delete()`): tidak ada lagi di antrean -> enqueue ulang.
            sim.sq.delete(&job.env.id).await.unwrap();
            clock.advance(time::Duration::seconds(1));
            let t = sim.tick(&mut a).await;
            assert_eq!(t.enqueued, [(name(), slot0)], "sesudah delete: {t:?}");
            // Job berjalan normal: slot berikutnya mengikuti last_execution (Start 10:00:04.3 -> 10:00:06).
            assert!(sim.work().await);
            let t = sim.tick(&mut a).await;
            assert!(t.enqueued.is_empty() && t.refused.is_empty(), "{t:?}");
            clock.advance(time::Duration::seconds(2));
            let t = sim.tick(&mut a).await;
            assert_eq!(t.enqueued, [(name(), datetime!(2026-12-15 10:00:06))]);
            sim.cleanup().await;
        }

        /// G3D-1 (K-M5-53): `last_execution` mundur (DB dipulihkan dari backup lama) tanpa kunci slot dibuang: slot
        /// yang dihitung dari nilai pulihan di-enqueue pada tick berikutnya (upstream tidak punya memori slot;
        /// `get_next_execution` dari `last_execution or creation`). `karat restore` juga membuang kunci slot.
        #[tokio::test]
        async fn last_execution_mundur_sesudah_restore() {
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
            // Restore: baris SJT kembali ke keadaan backup (last_execution kosong, dasar creation 09:59:59).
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
            // `karat restore` membuang kunci slot DB ini saja (`SchedRedis::purge_slots`).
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

        /// Pemimpin lama (A) berhenti di tengah tick sesudah lease, B mengambil alih sesudah L, lalu A bangun dan
        /// melanjutkan tick dengan pandangan basi: skrip slot menolak (lease bukan miliknya), A mencatat lease hilang
        /// pada tick berikutnya, dan tidak ada slot ganda.
        #[tokio::test]
        async fn pemimpin_lama_bangun_sesudah_lease_diambil() {
            let Some(url) = redis_url() else { return };
            let clock = Arc::new(FixedClock::new(datetime!(2026-12-15 10:00:00.200 UTC)));
            let mut sim = Sim::new(&url, clock.clone(), vec![cron_row("kt-sched-b")]);
            let mut a = sim.engine("A", 2);
            let mut b = sim.engine("B", 3);
            // 0..4 detik: A memimpin, B cadangan.
            for _ in 0..4 {
                let ta = sim.tick(&mut a).await;
                assert!(ta.leader);
                assert!(!sim.tick(&mut b).await.leader);
                sim.work().await;
                clock.advance(time::Duration::seconds(1));
            }
            // A: lease diperpanjang di 10:00:04.2, lalu berhenti sebelum run_site (SIGSTOP).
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
            // L = 10 s dari 10:00:04.2: B mengambil alih pada tick pertama sesudah 10:00:14.2 (<= L + tick).
            assert_eq!(takeover, Some(11));
            assert!(
                sim.enqueues.iter().any(|(_, _, t)| t == "B"),
                "B meng-enqueue selama A berhenti: {:?}",
                sim.enqueues
            );
            // A bangun (SIGCONT) dan melanjutkan tick lamanya: semua slot ditolak lease.
            let before = sim.enqueues.len();
            let ta = sim.run_with(&mut a, stale).await;
            assert!(ta.enqueued.is_empty(), "{ta:?}");
            assert!(
                ta.refused.iter().all(|(_, o)| *o == SlotOutcome::LeaseLost),
                "{ta:?}"
            );
            // Tick A berikutnya: lease dipegang B, A bukan pemimpin lagi.
            assert!(!sim.tick(&mut a).await.leader);
            assert_eq!(sim.sr.holder().await.unwrap().as_deref(), Some("B"));
            assert_eq!(sim.enqueues.len(), before);
            sim.check_unique();
            sim.cleanup().await;
        }

        /// Uji sifat urutan kejadian (proptest ringan, benih dicetak; ulangi dengan `KARAT_SCHED_PROP_SEED=<hex>`):
        /// tick A/B, SIGSTOP/SIGCONT A (termasuk berhenti di tengah tick), worker, dan maju jam acak. Invarian: per
        /// (SJT, slot) paling banyak satu enqueue, slot per SJT naik tegas, eksekusi <= enqueue, dan setiap enqueue
        /// dilakukan pemegang lease saat itu.
        #[tokio::test]
        async fn sifat_urutan_kejadian() {
            let Some(url) = redis_url() else { return };
            let seed = std::env::var("KARAT_SCHED_PROP_SEED")
                .ok()
                .and_then(|s| u64::from_str_radix(s.trim_start_matches("0x"), 16).ok())
                .unwrap_or_else(|| Shuffler::from_entropy().next_u64());
            eprintln!("sifat_urutan_kejadian: benih {seed:x} (KARAT_SCHED_PROP_SEED={seed:x})");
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
                            // SIGSTOP; separuh kasus di tengah tick (sesudah lease, sebelum run_site).
                            a_stopped = true;
                            if rng.next_u64().is_multiple_of(2)
                                && a.lease(&sim.sr, SITE).await.unwrap()
                            {
                                a_mid_tick = Some(sim.snapshot().await);
                            }
                        }
                        6 if a_stopped => {
                            // SIGCONT: lanjutkan tick yang terpotong dengan pandangan basi.
                            a_stopped = false;
                            if let Some(stale) = a_mid_tick.take() {
                                let holder = sim.sr.holder().await.unwrap();
                                let n = sim.enqueues.len();
                                sim.run_with(&mut a, stale).await;
                                if sim.enqueues.len() > n {
                                    assert_eq!(
                                        holder.as_deref(),
                                        Some("A"),
                                        "benih {seed:x} kasus {case}: A meng-enqueue tanpa lease"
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
