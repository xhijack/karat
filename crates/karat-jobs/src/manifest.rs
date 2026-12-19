//! Manifest method `scheduler_events` app frappe (M5-D9 d, jobs.md 2.7, pola manifest controller ADR 0004).
//!
//! Satu entri per method di `frappe/hooks.py:scheduler_events` (v16; 42 method, sama dengan 42 baris
//! `tabScheduled Job Type` oracle). Status:
//!
//! - [`Status::Ported`]: handler Rust nyata, didaftarkan crate pemiliknya (`karat-desk`, `karat-meta`, `karat-auth`).
//! - [`Status::NoOpGuarded`]: handler di modul ini yang meniru hasil upstream pada site Karat (tidak ada data yang
//!   diproses) dan menjawab D-4 bila pagarnya menemukan data (STUB S-JOB-02). `check_for_update` NoOp tanpa pagar
//!   (P6/C19: GitHub tidak dihubungi, set `changelog-update-user-set` tidak pernah ditulis, jadi
//!   `has_app_updates` sama dengan oracle yang scheduler-nya mati).
//! - [`Status::Unported`] dan [`Status::Permanent`]: scheduler Karat tidak meng-enqueue method ini (WARN sekali per
//!   proses per method), baris SJT tidak disentuh. Handler D-4 didaftarkan [`register_unported`] supaya
//!   `execute_event` dijawab `NotImplementedError` (D-4), bukan `ImportError` (STUB S-JOB-01).
//!
//! Method yang tidak ada di manifest (app lain, SJT buatan user) di-enqueue seperti upstream; tanpa handler,
//! pelaksana job menjawab `ImportError` (`queue::unknown_job`). Uji kecocokan manifest dengan hooks `karat-sdk` dan
//! registri komposisi ada di `karat-cli` (`schedule.rs`).

use crate::queue::{JobsRedis, RedisClients};
use karat_core::{BoxFuture, Ctx, FrappeError, Site};
use karat_http::registry::{JobSpec, Registry};
use serde_json::{Map, Value as Json};
use std::collections::HashSet;
use std::sync::{Arc, Mutex, OnceLock};

/// Status port satu method `scheduler_events`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// Handler Rust nyata.
    Ported,
    /// Handler NoOp terjaga di modul ini (S-JOB-02).
    NoOpGuarded,
    /// Belum di-port; `milestone` dan `anchor` = kolom "Dihapus di" S-JOB-01.
    Unported {
        milestone: &'static str,
        anchor: &'static str,
    },
    /// Non-goal permanen (`anchor` = baris SPEC).
    Permanent { anchor: &'static str },
}

impl Status {
    /// Scheduler tidak meng-enqueue method ini (S-JOB-01).
    pub fn is_skipped(self) -> bool {
        matches!(self, Status::Unported { .. } | Status::Permanent { .. })
    }
}

/// Satu entri manifest.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry {
    pub method: &'static str,
    pub status: Status,
}

const fn ported(method: &'static str) -> Entry {
    Entry {
        method,
        status: Status::Ported,
    }
}

const fn noop(method: &'static str) -> Entry {
    Entry {
        method,
        status: Status::NoOpGuarded,
    }
}

const fn m6(method: &'static str, anchor: &'static str) -> Entry {
    Entry {
        method,
        status: Status::Unported {
            milestone: "M6",
            anchor,
        },
    }
}

const fn m7(method: &'static str, anchor: &'static str) -> Entry {
    Entry {
        method,
        status: Status::Unported {
            milestone: "M7",
            anchor,
        },
    }
}

const fn permanent(method: &'static str, anchor: &'static str) -> Entry {
    Entry {
        method,
        status: Status::Permanent { anchor },
    }
}

/// `frappe.deferred_insert.save_to_db` (S-MISC-04, handler `karat-desk`).
pub const SAVE_TO_DB: &str = "frappe.deferred_insert.save_to_db";
/// `frappe.model.utils.user_settings.sync_user_settings` (S-META-02, handler `karat-meta`).
pub const SYNC_USER_SETTINGS: &str = "frappe.model.utils.user_settings.sync_user_settings";
/// `frappe.sessions.clear_expired_sessions` (S-AUTH-10, handler `karat-auth`).
pub const CLEAR_EXPIRED_SESSIONS: &str = "frappe.sessions.clear_expired_sessions";
/// `frappe.desk.notifications.clear_notifications` (handler `karat-auth`).
pub const CLEAR_NOTIFICATIONS: &str = "frappe.desk.notifications.clear_notifications";
/// `frappe.utils.global_search.sync_global_search` (handler S9 `karat-desk`).
pub const SYNC_GLOBAL_SEARCH: &str = "frappe.utils.global_search.sync_global_search";
/// `frappe.monitor.flush`.
pub const MONITOR_FLUSH: &str = "frappe.monitor.flush";
/// `frappe.utils.telemetry.pulse.client.send_queued_events`.
pub const SEND_QUEUED_EVENTS: &str = "frappe.utils.telemetry.pulse.client.send_queued_events";
/// `frappe.model.utils.link_count.update_link_count`.
pub const UPDATE_LINK_COUNT: &str = "frappe.model.utils.link_count.update_link_count";
/// `frappe.utils.change_log.check_for_update`.
pub const CHECK_FOR_UPDATE: &str = "frappe.utils.change_log.check_for_update";

const EMAIL: &str = "SPEC.md:370";
const DOCTYPE_M6: &str = "SPEC.md:412";
const TWO_FA: &str = "SPEC.md:81";
const M7_LATER: &str = "SPEC.md:577";
const FLOW: &str = "SPEC.md:73";
const WEBSITE: &str = "SPEC.md:74";

/// Manifest 42 method `scheduler_events` frappe v16 (urutan `hooks.py`; status jobs.md 2.7).
pub const MANIFEST: &[Entry] = &[
    // cron "0/5 * * * *"
    m6(
        "frappe.email.doctype.notification.notification.trigger_offset_alerts",
        EMAIL,
    ),
    permanent("frappe.automation_engine.scheduler.process_cron", FLOW),
    permanent("frappe.automation_engine.drainer.drain_due", FLOW),
    permanent("frappe.flow.triggers.dispatch_scheduled", FLOW),
    // cron "0/15 * * * *"
    m6(
        "frappe.email.doctype.email_account.email_account.notify_unreplied",
        EMAIL,
    ),
    ported(SYNC_GLOBAL_SEARCH),
    ported(SAVE_TO_DB),
    m6(
        "frappe.automation.doctype.reminder.reminder.send_reminders",
        EMAIL,
    ),
    noop(UPDATE_LINK_COUNT),
    noop(SEND_QUEUED_EVENTS),
    // cron "0/10 * * * *"
    m6(
        "frappe.email.doctype.email_account.email_account.pull",
        EMAIL,
    ),
    // cron "0 */3 * * *", "0 6 * * *"
    m6(
        "frappe.search.sqlite_search.build_index_if_not_exists",
        DOCTYPE_M6,
    ),
    m6(
        "frappe.core.doctype.security_settings.security_settings_alert.check_security_txt_expiry",
        DOCTYPE_M6,
    ),
    // all
    m6("frappe.email.queue.flush", EMAIL),
    m6("frappe.email.queue.retry_sending_emails", EMAIL),
    noop(MONITOR_FLUSH),
    m7(
        "frappe.integrations.doctype.google_calendar.google_calendar.sync",
        M7_LATER,
    ),
    // hourly
    permanent(
        "frappe.automation_engine.scheduler.process_date_based",
        FLOW,
    ),
    // hourly_maintenance
    ported(SYNC_USER_SETTINGS),
    // M5 S22: `karat_desk::backups` (`desk/page/backups/backups.py:delete_downloadable_backups`).
    ported("frappe.desk.page.backups.backups.delete_downloadable_backups"),
    m6(
        "frappe.desk.form.document_follow.send_hourly_updates",
        EMAIL,
    ),
    permanent(
        "frappe.website.doctype.personal_data_deletion_request.personal_data_deletion_request.process_data_deletion_request",
        WEBSITE,
    ),
    m6(
        "frappe.core.doctype.prepared_report.prepared_report.expire_stalled_report",
        DOCTYPE_M6,
    ),
    m7("frappe.twofactor.delete_all_barcodes_for_users", TWO_FA),
    m7("frappe.oauth.delete_oauth2_data", TWO_FA),
    permanent(
        "frappe.website.doctype.web_page.web_page.check_publish_status",
        WEBSITE,
    ),
    m6(
        "frappe.desk.utils.delete_old_exported_report_files",
        DOCTYPE_M6,
    ),
    // daily
    m6("frappe.desk.doctype.event.event.send_event_digest", EMAIL),
    m6(
        "frappe.email.doctype.notification.notification.trigger_daily_alerts",
        EMAIL,
    ),
    m6("frappe.desk.form.document_follow.send_daily_updates", EMAIL),
    permanent("frappe.flow.knowledge.ingest.sync_due_sources", FLOW),
    // daily_maintenance
    m6(
        "frappe.email.doctype.auto_email_report.auto_email_report.send_daily",
        EMAIL,
    ),
    ported(CLEAR_NOTIFICATIONS),
    ported(CLEAR_EXPIRED_SESSIONS),
    permanent(
        "frappe.website.doctype.personal_data_deletion_request.personal_data_deletion_request.remove_unverified_record",
        WEBSITE,
    ),
    m6(
        "frappe.automation.doctype.auto_repeat.auto_repeat.make_auto_repeat_entry",
        DOCTYPE_M6,
    ),
    m6(
        "frappe.core.doctype.log_settings.log_settings.run_log_clean_up",
        DOCTYPE_M6,
    ),
    permanent("frappe.automation_engine.drainer.purge_queue", FLOW),
    m6(
        "frappe.core.doctype.user_invitation.user_invitation.mark_expired_invitations",
        DOCTYPE_M6,
    ),
    // weekly_long
    m6(
        "frappe.desk.form.document_follow.send_weekly_updates",
        EMAIL,
    ),
    noop(CHECK_FOR_UPDATE),
    // monthly
    m6(
        "frappe.email.doctype.auto_email_report.auto_email_report.send_monthly",
        EMAIL,
    ),
];

/// Status `method` menurut manifest; `None` = di luar manifest (di-enqueue seperti upstream).
pub fn status_of(method: &str) -> Option<Status> {
    MANIFEST
        .iter()
        .find(|e| e.method == method)
        .map(|e| e.status)
}

/// Method Unported/Permanen yang sudah di-WARN proses ini.
fn warned() -> &'static Mutex<HashSet<String>> {
    static WARNED: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    WARNED.get_or_init(Mutex::default)
}

/// Catat WARN sekali per proses per method yang dilewati scheduler (STUB S-JOB-01). `true` bila baris dicetak.
pub fn warn_skipped_once(site: &str, method: &str, status: Status) -> bool {
    let first = warned()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .insert(method.to_owned());
    if first {
        tracing::warn!(
            target: "scheduler",
            site = %site,
            method = %method,
            status = ?status,
            "STUB S-JOB-01: method scheduler_events belum di-port, tidak di-enqueue Karat (WARN sekali per proses)"
        );
    }
    first
}

/// Method yang sedang dijalankan `ctx` job: `job_type` kwargs `run_scheduled_job` (jalur SJT dan `execute_event`),
/// selain itu method job sendiri.
fn running_method(ctx: &Ctx) -> String {
    let Some(job) = ctx.job() else {
        return "job".to_owned();
    };
    if job.method == crate::sjt::RUN_SCHEDULED_JOB
        && let Some(m) = job.kwargs.get("job_type").and_then(Json::as_str)
    {
        return m.to_owned();
    }
    job.method.clone()
}

/// Handler D-4 method Unported/Permanen (STUB S-JOB-01): `execute_event` dan `enqueue` langsung method ini
/// menjawab `NotImplementedError` (Error Log, job `failed`, SJL `Failed`).
fn unported_job<'a>(
    ctx: &'a mut Ctx,
    _kwargs: Map<String, Json>,
) -> BoxFuture<'a, Result<Option<Json>, FrappeError>> {
    Box::pin(async move {
        let method = running_method(ctx);
        // STUB S-JOB-01: method scheduler_events Unported/Permanen dijawab D-4.
        Err(ctx.not_implemented(format!("job {method} belum di-port (S-JOB-01)")))
    })
}

/// `monitor.py:flush`: `lrange(MONITOR_REDIS_KEY, 0, -1)`; kosong = return. Karat tidak menulis
/// `monitor-transactions` (monitor mati, S-HTTP-13), jadi data di sana berasal dari luar Karat: D-4.
fn monitor_flush<'a>(
    ctx: &'a mut Ctx,
    _kwargs: Map<String, Json>,
) -> BoxFuture<'a, Result<Option<Json>, FrappeError>> {
    Box::pin(async move {
        let logs = ctx
            .site
            .cache
            .lrange_raw("monitor-transactions", 0, -1)
            .await
            .map_err(|e| FrappeError::internal(format!("monitor.flush: {e}")))?;
        if logs.is_empty() {
            return Ok(None);
        }
        // STUB S-JOB-02: menulis log monitor ke berkas belum di-port.
        Err(ctx.not_implemented(format!(
            "job {MONITOR_FLUSH}: {} entri monitor-transactions (S-JOB-02)",
            logs.len()
        )))
    })
}

/// `utils/telemetry/pulse/client.py:send_queued_events`: tanpa `pulse_api_key` = return.
fn send_queued_events<'a>(
    ctx: &'a mut Ctx,
    _kwargs: Map<String, Json>,
) -> BoxFuture<'a, Result<Option<Json>, FrappeError>> {
    Box::pin(async move {
        let key = ctx
            .site
            .config
            .get("pulse_api_key")
            .is_some_and(karat_core::pystr::truthy);
        if !key {
            return Ok(None);
        }
        // STUB S-JOB-02: pengiriman antrean telemetri pulse belum di-port.
        Err(ctx.not_implemented(format!(
            "job {SEND_QUEUED_EVENTS}: pulse_api_key terpasang (S-JOB-02)"
        )))
    })
}

/// `model/utils/link_count.py:update_link_count`: `get_value("_link_count")` kosong = `delete_value` saja. Karat
/// tidak menulis `_link_count` (`flush_local_link_count` belum di-port), jadi isi di sana: D-4.
fn update_link_count<'a>(
    ctx: &'a mut Ctx,
    _kwargs: Map<String, Json>,
) -> BoxFuture<'a, Result<Option<Json>, FrappeError>> {
    Box::pin(async move {
        let cache = &ctx.site.cache;
        let present = cache
            .exists("_link_count")
            .await
            .map_err(|e| FrappeError::internal(format!("update_link_count: {e}")))?;
        if !present {
            cache
                .delete(&["_link_count"])
                .await
                .map_err(|e| FrappeError::internal(format!("update_link_count: {e}")))?;
            return Ok(None);
        }
        // STUB S-JOB-02: menaikkan `idx` dari `_link_count` belum di-port.
        Err(ctx.not_implemented(format!(
            "job {UPDATE_LINK_COUNT}: kunci _link_count berisi (S-JOB-02)"
        )))
    })
}

/// `utils/change_log.py:check_for_update`: NoOp (P6/C19). Upstream keluar bila
/// `disable_system_update_notification` atau setup belum selesai; selain itu menghubungi GitHub dan
/// `add_message_to_redis` (menulis `changelog-update-info` dan menambah System Manager ke
/// `changelog-update-user-set`). Karat tidak menghubungi GitHub dan tidak menulis apa pun (STUB S-JOB-02), jadi
/// `has_app_updates` sama dengan oracle yang scheduler-nya mati.
fn check_for_update<'a>(
    ctx: &'a mut Ctx,
    _kwargs: Map<String, Json>,
) -> BoxFuture<'a, Result<Option<Json>, FrappeError>> {
    Box::pin(async move {
        if !ctx
            .system_settings
            .truthy("disable_system_update_notification")
        {
            tracing::debug!(
                target: "scheduler",
                site = %ctx.site.name,
                "STUB S-JOB-02: check_for_update tidak menghubungi GitHub (NoOp, P6/C19)"
            );
        }
        Ok(None)
    })
}

/// Daftarkan handler NoOp terjaga (S-JOB-02). Dipanggil `karat_cli::registry`.
pub fn register(reg: &mut Registry) {
    reg.job(JobSpec::new(MONITOR_FLUSH, monitor_flush));
    reg.job(JobSpec::new(SEND_QUEUED_EVENTS, send_queued_events));
    reg.job(JobSpec::new(UPDATE_LINK_COUNT, update_link_count));
    reg.job(JobSpec::new(CHECK_FOR_UPDATE, check_for_update));
}

/// Daftarkan handler D-4 untuk method Unported/Permanen yang belum punya handler (S-JOB-01). Dipanggil paling akhir
/// di komposisi supaya handler nyata yang ditambah tahap lain menang.
pub fn register_unported(reg: &mut Registry) {
    for e in MANIFEST.iter().filter(|e| e.status.is_skipped()) {
        if reg.get_job(e.method).is_none() {
            reg.job(JobSpec::new(e.method, unported_job));
        }
    }
}

/// Default `redis_cache` upstream (`config.py:_apply_common_env_overrides`; sama dengan `karat_db::sites`).
const DEFAULT_REDIS_CACHE: &str = "redis://127.0.0.1:13311";

/// Klien Redis `redis_cache` site untuk perintah mentah job terjadwal yang tidak ada di `SiteCache` (`SISMEMBER`,
/// `LPOP`). Satu klien per URL per proses.
fn cache_redis(site: &Site) -> Arc<JobsRedis> {
    static CLIENTS: OnceLock<RedisClients> = OnceLock::new();
    let url = site
        .config
        .str("redis_cache")
        .filter(|u| !u.is_empty())
        .unwrap_or(DEFAULT_REDIS_CACHE);
    CLIENTS.get_or_init(Default::default).get(url)
}

/// `frappe.cache.sismember(key, member)` (`RedisWrapper.sismember`: kunci `<db_name>|key`; galat diteruskan seperti
/// upstream, tidak dibungkus). Dipakai `has_app_update_notifications` (boot `karat-desk`, lewat jembatan komposisi).
pub async fn cache_sismember(site: &Site, key: &str, member: &str) -> Result<bool, FrappeError> {
    let full = site.cache.make_key(key);
    let mut cmd = redis::cmd("SISMEMBER");
    cmd.arg(&full).arg(member);
    cache_redis(site)
        .query::<bool>(&cmd)
        .await
        .map_err(|e| FrappeError::internal(format!("sismember {full}: {e}")))
}

/// `frappe.cache.lpop(key)` (`RedisWrapper.lpop`: kunci `<db_name>|key`, teks atau `None`; galat diteruskan).
/// Dipakai `deferred_insert.save_to_db` (`karat-desk`, lewat jembatan komposisi).
pub async fn cache_lpop(site: &Site, key: &str) -> Result<Option<String>, FrappeError> {
    let full = site.cache.make_key(key);
    let mut cmd = redis::cmd("LPOP");
    cmd.arg(&full);
    cache_redis(site)
        .query::<Option<String>>(&cmd)
        .await
        .map_err(|e| FrappeError::internal(format!("lpop {full}: {e}")))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    #[test]
    fn manifest_unik_dan_42_method() {
        let mut seen = HashSet::new();
        for e in MANIFEST {
            assert!(seen.insert(e.method), "duplikat {}", e.method);
            assert!(e.method.starts_with("frappe."), "{}", e.method);
        }
        assert_eq!(MANIFEST.len(), 42);
    }

    #[test]
    fn status_dan_kelas_lewati() {
        assert_eq!(status_of(SAVE_TO_DB), Some(Status::Ported));
        assert_eq!(status_of(MONITOR_FLUSH), Some(Status::NoOpGuarded));
        assert!(!Status::Ported.is_skipped());
        assert!(!Status::NoOpGuarded.is_skipped());
        assert!(status_of("frappe.email.queue.flush").unwrap().is_skipped());
        assert!(
            status_of("frappe.automation_engine.drainer.drain_due")
                .unwrap()
                .is_skipped()
        );
        assert_eq!(status_of("app_lain.tugas.jalan"), None);
        let ported = MANIFEST
            .iter()
            .filter(|e| e.status == Status::Ported)
            .count();
        let noop = MANIFEST
            .iter()
            .filter(|e| e.status == Status::NoOpGuarded)
            .count();
        let perm = MANIFEST
            .iter()
            .filter(|e| matches!(e.status, Status::Permanent { .. }))
            .count();
        // Ported 6 sejak S22 (`delete_downloadable_backups`).
        assert_eq!((ported, noop, perm), (6, 4, 9));
        for e in MANIFEST {
            match e.status {
                Status::Unported { milestone, anchor } => {
                    assert!(matches!(milestone, "M6" | "M7"), "{}", e.method);
                    assert!(anchor.starts_with("SPEC.md:"), "{}", e.method);
                }
                Status::Permanent { anchor } => assert!(anchor.starts_with("SPEC.md:")),
                _ => {}
            }
        }
    }

    #[test]
    fn warn_sekali_per_method() {
        let s = Status::Permanent { anchor: FLOW };
        let m = "frappe.uji.manifest.warn_sekali";
        assert!(warn_skipped_once("a.localhost", m, s));
        assert!(!warn_skipped_once("b.localhost", m, s));
    }

    #[test]
    fn register_unported_tidak_menimpa_handler_nyata() {
        fn nyata<'a>(
            _ctx: &'a mut Ctx,
            _kwargs: Map<String, Json>,
        ) -> BoxFuture<'a, Result<Option<Json>, FrappeError>> {
            Box::pin(async { Ok(None) })
        }
        let mut reg = Registry::default();
        // Method Unported yang diberi handler nyata oleh crate lain sebelum `register_unported` (dulu
        // `delete_downloadable_backups`, Ported sejak S22).
        let nyata_m6 = "frappe.desk.form.document_follow.send_hourly_updates";
        assert!(status_of(nyata_m6).is_some_and(Status::is_skipped));
        reg.job(JobSpec::new(nyata_m6, nyata));
        register(&mut reg);
        register_unported(&mut reg);
        let errors = reg.take_errors();
        assert!(errors.is_empty(), "{errors:?}");
        let skipped = MANIFEST.iter().filter(|e| e.status.is_skipped()).count();
        assert_eq!(reg.jobs().count(), skipped + 4);
        assert!(reg.get_job(SAVE_TO_DB).is_none());
    }
}
