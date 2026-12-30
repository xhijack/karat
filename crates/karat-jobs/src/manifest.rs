//! The manifest of the `scheduler_events` methods of the frappe app (M5-D9 d, jobs.md 2.7, pattern of the controller
//! manifest ADR 0004).
//!
//! One entry per method in `frappe/hooks.py:scheduler_events` (v16; 42 methods, the same as the 42 rows of the oracle's
//! `tabScheduled Job Type`). Status:
//!
//! - [`Status::Ported`]: a real Rust handler, registered by the crate that owns it (`karat-desk`, `karat-meta`,
//!   `karat-auth`, `karat-email`).
//! - [`Status::NoOpGuarded`]: a handler in this module that replicates the upstream result on a Karat site (there is no
//!   data to process) and answers D-4 if its guard finds data (STUB S-JOB-02). `check_for_update` is a NoOp without a
//!   guard (P6/C19: GitHub is not contacted, the set `changelog-update-user-set` is never written, so `has_app_updates`
//!   equals an oracle whose scheduler is off).
//! - [`Status::Unported`] and [`Status::Permanent`]: the Karat scheduler does not enqueue these methods (one WARN per
//!   process per method), the SJT rows are not touched. [`register_unported`] registers a D-4 handler so that
//!   `execute_event` is answered with `NotImplementedError` (D-4), not `ImportError` (STUB S-JOB-01).
//!
//! Methods that are not in the manifest (other apps, SJTs made by users) are enqueued as upstream; without a handler,
//! the job executor answers `ImportError` (`queue::unknown_job`). The tests that the manifest matches the hooks of
//! `karat-sdk` and the composition registry are in `karat-cli` (`schedule.rs`).

use crate::queue::{JobsRedis, RedisClients};
use karat_core::{BoxFuture, Ctx, FrappeError, Site};
use karat_http::registry::{JobSpec, Registry};
use serde_json::{Map, Value as Json};
use std::collections::HashSet;
use std::sync::{Arc, Mutex, OnceLock};

/// The port status of one `scheduler_events` method.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// A real Rust handler.
    Ported,
    /// A guarded NoOp handler in this module (S-JOB-02).
    NoOpGuarded,
    /// Not ported yet; `milestone` and `anchor` = the column "Dihapus di" of S-JOB-01.
    Unported {
        milestone: &'static str,
        anchor: &'static str,
    },
    /// A permanent non-goal (`anchor` = the SPEC line).
    Permanent { anchor: &'static str },
}

impl Status {
    /// The scheduler does not enqueue this method (S-JOB-01).
    pub fn is_skipped(self) -> bool {
        matches!(self, Status::Unported { .. } | Status::Permanent { .. })
    }
}

/// One manifest entry.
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

/// Controllers or modules that are ported when there is a site that needs them (E-24, `SPEC.md:406`).
const fn on_demand(method: &'static str) -> Entry {
    Entry {
        method,
        status: Status::Unported {
            milestone: "Saat dibutuhkan",
            anchor: "SPEC.md:406",
        },
    }
}

/// Only does work for apps with certain hooks, so it is ported together with that app (D-12).
const fn with_app(method: &'static str) -> Entry {
    Entry {
        method,
        status: Status::Unported {
            milestone: "Saat app",
            anchor: "docs/m1/decisions.md:23",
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

/// Incoming email, OAuth, and 2FA.
const M7_AUTH_MAIL: &str = "SPEC.md:81";
const M7_LATER: &str = "SPEC.md:577";
const FLOW: &str = "SPEC.md:73";
const WEBSITE: &str = "SPEC.md:74";

/// The manifest of the 42 `scheduler_events` methods of frappe v16 (`hooks.py` order; status from jobs.md 2.7).
pub const MANIFEST: &[Entry] = &[
    // cron "0/5 * * * *"
    on_demand("frappe.email.doctype.notification.notification.trigger_offset_alerts"),
    permanent("frappe.automation_engine.scheduler.process_cron", FLOW),
    permanent("frappe.automation_engine.drainer.drain_due", FLOW),
    permanent("frappe.flow.triggers.dispatch_scheduled", FLOW),
    // cron "0/15 * * * *"
    m7(
        "frappe.email.doctype.email_account.email_account.notify_unreplied",
        M7_AUTH_MAIL,
    ),
    ported(SYNC_GLOBAL_SEARCH),
    ported(SAVE_TO_DB),
    // M6 S32: `karat_desk::event`.
    ported("frappe.automation.doctype.reminder.reminder.send_reminders"),
    noop(UPDATE_LINK_COUNT),
    noop(SEND_QUEUED_EVENTS),
    // cron "0/10 * * * *"
    m7(
        "frappe.email.doctype.email_account.email_account.pull",
        M7_AUTH_MAIL,
    ),
    // cron "0 */3 * * *", "0 6 * * *"
    with_app("frappe.search.sqlite_search.build_index_if_not_exists"),
    on_demand(
        "frappe.core.doctype.security_settings.security_settings_alert.check_security_txt_expiry",
    ),
    // all
    ported("frappe.email.queue.flush"),
    ported("frappe.email.queue.retry_sending_emails"),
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
    m7(
        "frappe.desk.form.document_follow.send_hourly_updates",
        M7_LATER,
    ),
    permanent(
        "frappe.website.doctype.personal_data_deletion_request.personal_data_deletion_request.process_data_deletion_request",
        WEBSITE,
    ),
    m7(
        "frappe.core.doctype.prepared_report.prepared_report.expire_stalled_report",
        M7_LATER,
    ),
    m7(
        "frappe.twofactor.delete_all_barcodes_for_users",
        M7_AUTH_MAIL,
    ),
    m7("frappe.oauth.delete_oauth2_data", M7_AUTH_MAIL),
    permanent(
        "frappe.website.doctype.web_page.web_page.check_publish_status",
        WEBSITE,
    ),
    m7(
        "frappe.desk.utils.delete_old_exported_report_files",
        M7_LATER,
    ),
    // daily
    m7(
        "frappe.desk.doctype.event.event.send_event_digest",
        M7_LATER,
    ),
    on_demand("frappe.email.doctype.notification.notification.trigger_daily_alerts"),
    m7(
        "frappe.desk.form.document_follow.send_daily_updates",
        M7_LATER,
    ),
    permanent("frappe.flow.knowledge.ingest.sync_due_sources", FLOW),
    // daily_maintenance
    on_demand("frappe.email.doctype.auto_email_report.auto_email_report.send_daily"),
    ported(CLEAR_NOTIFICATIONS),
    ported(CLEAR_EXPIRED_SESSIONS),
    permanent(
        "frappe.website.doctype.personal_data_deletion_request.personal_data_deletion_request.remove_unverified_record",
        WEBSITE,
    ),
    on_demand("frappe.automation.doctype.auto_repeat.auto_repeat.make_auto_repeat_entry"),
    on_demand("frappe.core.doctype.log_settings.log_settings.run_log_clean_up"),
    permanent("frappe.automation_engine.drainer.purge_queue", FLOW),
    on_demand("frappe.core.doctype.user_invitation.user_invitation.mark_expired_invitations"),
    // weekly_long
    m7(
        "frappe.desk.form.document_follow.send_weekly_updates",
        M7_LATER,
    ),
    noop(CHECK_FOR_UPDATE),
    // monthly
    on_demand("frappe.email.doctype.auto_email_report.auto_email_report.send_monthly"),
];

/// The status of `method` according to the manifest; `None` = not in the manifest (enqueued as upstream).
pub fn status_of(method: &str) -> Option<Status> {
    MANIFEST
        .iter()
        .find(|e| e.method == method)
        .map(|e| e.status)
}

/// The Unported/Permanent methods that this process has already WARNed about.
fn warned() -> &'static Mutex<HashSet<String>> {
    static WARNED: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    WARNED.get_or_init(Mutex::default)
}

/// Log one WARN per process per method that the scheduler skips (STUB S-JOB-01). `true` if the line was printed.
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
            "STUB S-JOB-01: scheduler_events method not ported yet, not enqueued by Karat (WARN once per process)"
        );
    }
    first
}

/// The method that the job of `ctx` runs: `job_type` from the kwargs of `run_scheduled_job` (the SJT path and
/// `execute_event`), otherwise the job's own method.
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

/// The D-4 handler of Unported/Permanent methods (STUB S-JOB-01): `execute_event` and a direct `enqueue` of such a
/// method answer `NotImplementedError` (Error Log, job `failed`, SJL `Failed`).
fn unported_job<'a>(
    ctx: &'a mut Ctx,
    _kwargs: Map<String, Json>,
) -> BoxFuture<'a, Result<Option<Json>, FrappeError>> {
    Box::pin(async move {
        let method = running_method(ctx);
        // STUB S-JOB-01: Unported/Permanent scheduler_events methods are answered with D-4.
        Err(ctx.not_implemented(format!("job {method} not ported yet (S-JOB-01)")))
    })
}

/// `monitor.py:flush`: `lrange(MONITOR_REDIS_KEY, 0, -1)`; empty = return. Karat does not write
/// `monitor-transactions` (the monitor is off, S-HTTP-13), so data there comes from outside Karat: D-4.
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
        // STUB S-JOB-02: writing the monitor log to a file is not ported yet.
        Err(ctx.not_implemented(format!(
            "job {MONITOR_FLUSH}: {} monitor-transactions entries (S-JOB-02)",
            logs.len()
        )))
    })
}

/// `utils/telemetry/pulse/client.py:send_queued_events`: without `pulse_api_key` = return.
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
        // STUB S-JOB-02: sending the pulse telemetry queue is not ported yet.
        Err(ctx.not_implemented(format!(
            "job {SEND_QUEUED_EVENTS}: pulse_api_key is set (S-JOB-02)"
        )))
    })
}

/// `model/utils/link_count.py:update_link_count`: an empty `get_value("_link_count")` = only `delete_value`. Karat
/// does not write `_link_count` (`flush_local_link_count` is not ported yet), so content there: D-4.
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
        // STUB S-JOB-02: raising `idx` from `_link_count` is not ported yet.
        Err(ctx.not_implemented(format!(
            "job {UPDATE_LINK_COUNT}: key _link_count is not empty (S-JOB-02)"
        )))
    })
}

/// `utils/change_log.py:check_for_update`: NoOp (P6/C19). Upstream returns early if
/// `disable_system_update_notification` is set or setup is not complete; otherwise it contacts GitHub and calls
/// `add_message_to_redis` (which writes `changelog-update-info` and adds the System Managers to
/// `changelog-update-user-set`). Karat does not contact GitHub and does not write anything (STUB S-JOB-02), so
/// `has_app_updates` equals an oracle whose scheduler is off.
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
                "STUB S-JOB-02: check_for_update does not contact GitHub (NoOp, P6/C19)"
            );
        }
        Ok(None)
    })
}

/// Register the guarded NoOp handlers (S-JOB-02). Called by `karat_cli::registry`.
pub fn register(reg: &mut Registry) {
    reg.job(JobSpec::new(MONITOR_FLUSH, monitor_flush));
    reg.job(JobSpec::new(SEND_QUEUED_EVENTS, send_queued_events));
    reg.job(JobSpec::new(UPDATE_LINK_COUNT, update_link_count));
    reg.job(JobSpec::new(CHECK_FOR_UPDATE, check_for_update));
}

/// Register the D-4 handler for Unported/Permanent methods that have no handler yet (S-JOB-01). Called last
/// in the composition so that real handlers added by other stages win.
pub fn register_unported(reg: &mut Registry) {
    for e in MANIFEST.iter().filter(|e| e.status.is_skipped()) {
        if reg.get_job(e.method).is_none() {
            reg.job(JobSpec::new(e.method, unported_job));
        }
    }
}

/// Upstream's default `redis_cache` (`config.py:_apply_common_env_overrides`; same as `karat_db::sites`).
const DEFAULT_REDIS_CACHE: &str = "redis://127.0.0.1:13311";

/// The Redis client of the site's `redis_cache` for raw commands of scheduled jobs that are not in `SiteCache`
/// (`SISMEMBER`, `LPOP`). One client per URL per process.
fn cache_redis(site: &Site) -> Arc<JobsRedis> {
    static CLIENTS: OnceLock<RedisClients> = OnceLock::new();
    let url = site
        .config
        .str("redis_cache")
        .filter(|u| !u.is_empty())
        .unwrap_or(DEFAULT_REDIS_CACHE);
    CLIENTS.get_or_init(Default::default).get(url)
}

/// `frappe.cache.sismember(key, member)` (`RedisWrapper.sismember`: key `<db_name>|key`; errors are passed on as
/// upstream, not wrapped). Used by `has_app_update_notifications` (boot of `karat-desk`, through the composition
/// bridge).
pub async fn cache_sismember(site: &Site, key: &str, member: &str) -> Result<bool, FrappeError> {
    let full = site.cache.make_key(key);
    let mut cmd = redis::cmd("SISMEMBER");
    cmd.arg(&full).arg(member);
    cache_redis(site)
        .query::<bool>(&cmd)
        .await
        .map_err(|e| FrappeError::internal(format!("sismember {full}: {e}")))
}

/// `frappe.cache.lpop(key)` (`RedisWrapper.lpop`: key `<db_name>|key`, text or `None`; errors are passed on).
/// Used by `deferred_insert.save_to_db` (`karat-desk`, through the composition bridge).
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
    fn manifest_unique_and_42_methods() {
        let mut seen = HashSet::new();
        for e in MANIFEST {
            assert!(seen.insert(e.method), "duplicate {}", e.method);
            assert!(e.method.starts_with("frappe."), "{}", e.method);
        }
        assert_eq!(MANIFEST.len(), 42);
    }

    #[test]
    fn status_and_skip_class() {
        assert_eq!(status_of(SAVE_TO_DB), Some(Status::Ported));
        assert_eq!(status_of(MONITOR_FLUSH), Some(Status::NoOpGuarded));
        assert!(!Status::Ported.is_skipped());
        assert!(!Status::NoOpGuarded.is_skipped());
        assert!(!status_of("frappe.email.queue.flush").unwrap().is_skipped());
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
        // Ported 9 since M6 S32 (`frappe.automation.doctype.reminder.reminder.send_reminders`).
        assert_eq!((ported, noop, perm), (9, 4, 9));
        for e in MANIFEST {
            match e.status {
                // Nothing promises M6 any more; the text follows the column "Dihapus di" of S-JOB-01.
                Status::Unported { milestone, anchor } => match milestone {
                    "M7" | "Saat dibutuhkan" => {
                        assert!(anchor.starts_with("SPEC.md:"), "{}", e.method);
                    }
                    "Saat app" => assert!(anchor.starts_with("docs/m1/decisions.md:")),
                    another => panic!("{}: milestone {another}", e.method),
                },
                Status::Permanent { anchor } => assert!(anchor.starts_with("SPEC.md:")),
                _ => {}
            }
        }
    }

    #[test]
    fn warn_once_per_method() {
        let s = Status::Permanent { anchor: FLOW };
        let m = "frappe.uji.manifest.warn_sekali";
        assert!(warn_skipped_once("a.localhost", m, s));
        assert!(!warn_skipped_once("b.localhost", m, s));
    }

    #[test]
    fn register_unported_does_not_override_real_handler() {
        fn real_handler<'a>(
            _ctx: &'a mut Ctx,
            _kwargs: Map<String, Json>,
        ) -> BoxFuture<'a, Result<Option<Json>, FrappeError>> {
            Box::pin(async { Ok(None) })
        }
        let mut reg = Registry::default();
        // An Unported method that got a real handler from another crate before `register_unported` (formerly
        // `delete_downloadable_backups`, Ported since S22).
        let not_yet_ported = "frappe.desk.form.document_follow.send_hourly_updates";
        assert!(status_of(not_yet_ported).is_some_and(Status::is_skipped));
        reg.job(JobSpec::new(not_yet_ported, real_handler));
        register(&mut reg);
        register_unported(&mut reg);
        let errors = reg.take_errors();
        assert!(errors.is_empty(), "{errors:?}");
        let skipped = MANIFEST.iter().filter(|e| e.status.is_skipped()).count();
        assert_eq!(reg.jobs().count(), skipped + 4);
        assert!(reg.get_job(SAVE_TO_DB).is_none());
    }
}
