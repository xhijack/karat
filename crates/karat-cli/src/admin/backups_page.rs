//! Method page "Download Backups" yang butuh pembangkit kunci dan `BackupGenerator` karat-cli (S-HTTP-06 bagian M5,
//! FR-CLI-9; cli.md 2.5; pasangan `karat_desk::backups`):
//!
//! - `frappe.utils.backups.get_backup_encryption_key` (`utils/backups.py:get_backup_encryption_key`,
//!   `get_or_generate_backup_encryption_key`): `only_for("System Manager")`, lalu `frappe.conf.backup_encryption_key`
//!   atau `Fernet.generate_key()` yang ditulis `update_site_config` (U5 K7: kunci dikembalikan apa adanya ke System
//!   Manager seperti upstream). Karat membaca config segar dari disk sebelum membangkitkan, supaya cache config 60
//!   detik tidak membuat kunci kedua yang menimpa kunci pertama.
//! - `frappe.desk.page.backups.backups.schedule_files_backup(user_email)`: `only_for("System Manager")`,
//!   `get_jobs(site, queue="long")` (job antre dan berjalan di `long`, kunci `method`), lalu `enqueue(...,
//!   queue="long", user_email=...)` dan msgprint "Queued for backup..." atau "Backup job is already queued...".
//! - job `backup_files_and_notify_user(user_email)`: `backup(with_files=True)` (`scheduled_backup(ignore_files=False,
//!   force=True)`), `get_downloadable_links`, lalu `frappe.sendmail(template="file_backup_notification")`: tanpa
//!   Email Account keluar `OutgoingEmailError` seperti upstream (berkas backup tetap ada); dengan Email Account keluar
//!   D-4 (STUB S-JOB-03, Email Queue M6).
//!
//! Handler ditulis sebagai closure supaya tipe `serde_json` disimpulkan dari `MethodHandler`/`JobHandler` (karat-cli
//! tanpa dependensi langsung `serde_json`; `Cargo.toml` milik ORCH, M5-D22 e).

use super::scheduled;
use crate::backup::{BackupArgs, fernet_key};
use karat_core::jobs::{EnqueueRequest, JobId, JobStatus, QueueName};
use karat_core::messages::MsgPrint;
use karat_core::{Ctx, ExcType, FrappeError, FrappeResult};
use karat_http::Registry;
use karat_http::registry::{JobSpec, MethodResult, MethodSpec, Param, ParamType};
use std::sync::OnceLock;
use std::time::Duration;

pub const GET_BACKUP_ENCRYPTION_KEY: &str = "frappe.utils.backups.get_backup_encryption_key";
pub const SCHEDULE_FILES_BACKUP: &str = "frappe.desk.page.backups.backups.schedule_files_backup";
pub const BACKUP_FILES_AND_NOTIFY_USER: &str =
    "frappe.desk.page.backups.backups.backup_files_and_notify_user";
/// `BACKUP_ENCRYPTION_CONFIG_KEY`.
pub const BACKUP_ENCRYPTION_CONFIG_KEY: &str = "backup_encryption_key";
/// Kunci cache site (`<db>|...`) berisi id job `backup_files_and_notify_user` yang sedang berjalan: padanan
/// `get_running_jobs_in_queue` (registri started RQ) untuk `get_jobs`, karena `karat_jobs::queue::SiteQueue` belum
/// punya daftar id `started:<antrean>` publik (permintaan ke pemilik karat-jobs di handoff S22). Status job di Redis
/// antrean diperiksa ulang, jadi penanda basi (worker mati) tidak memblokir.
const RUNNING_KEY: &str = "karat:backups:files_job";

/// Daftarkan dua method dan job-nya (registri komposisi karat-cli, sama untuk `serve` dan `worker`).
pub fn register(reg: &mut Registry) {
    reg.method(MethodSpec::new(GET_BACKUP_ENCRYPTION_KEY, |ctx, _args| {
        Box::pin(async move {
            karat_perm::roles::only_for(ctx, &["System Manager"], false).await?;
            get_or_generate_backup_encryption_key(ctx).await
        })
    }));
    reg.method(
        MethodSpec::new(SCHEDULE_FILES_BACKUP, |ctx, args| {
            Box::pin(async move {
                let user_email = args.get("user_email").cloned().unwrap_or_default();
                karat_perm::roles::only_for(ctx, &["System Manager"], false).await?;
                if files_backup_pending(ctx).await? {
                    ctx.msgprint(MsgPrint::new(
                        "Backup job is already queued. You will receive an email with the download link",
                    ))?;
                } else {
                    let mut req = EnqueueRequest::new(BACKUP_FILES_AND_NOTIFY_USER);
                    req.queue = QueueName::Long;
                    req.kwargs.insert("user_email".to_owned(), user_email);
                    ctx.enqueue(req).await?;
                    ctx.msgprint(MsgPrint::new(
                        "Queued for backup. You will receive an email with the download link",
                    ))?;
                }
                Ok(None)
            })
        })
        .params(&[Param::required("user_email", ParamType::Str)]),
    );
    reg.job(JobSpec::new(
        BACKUP_FILES_AND_NOTIFY_USER,
        |ctx, _kwargs| {
            Box::pin(async move {
                let marker = ctx.job().map(|j| j.id.0.clone());
                if let Some(id) = &marker {
                    let ttl = Duration::from_secs(QueueName::Long.default_timeout());
                    let _ = ctx.site.cache.set(RUNNING_KEY, id, Some(ttl)).await;
                }
                let result = backup_files_and_notify_user(ctx).await;
                if marker.is_some() {
                    let _ = ctx.site.cache.delete(&[RUNNING_KEY]).await;
                }
                result.map(|()| None)
            })
        },
    ));
}

/// Direktori sites dan app proses ini (`frappe.local.sites_path`).
fn paths(ctx: &Ctx) -> FrappeResult<std::sync::Arc<karat_http::ServerPaths>> {
    karat_http::ServerPaths::of(ctx)
        .ok_or_else(|| FrappeError::internal("ServerPaths tidak terpasang di Ctx"))
}

/// `get_or_generate_backup_encryption_key()`.
pub async fn get_or_generate_backup_encryption_key(ctx: &mut Ctx) -> MethodResult {
    let paths = paths(ctx)?;
    let conf = karat_core::config::site_config(&paths.sites, Some(&ctx.site.name))
        .map_err(FrappeError::internal)?;
    if let Some(key) = conf
        .get(BACKUP_ENCRYPTION_CONFIG_KEY)
        .filter(|v| karat_core::pystr::truthy(v))
    {
        return Ok(Some(key.clone()));
    }
    let key = fernet_key().map_err(FrappeError::internal)?;
    karat_core::config::update_site_config(
        &paths.sites.join(&ctx.site.name),
        BACKUP_ENCRYPTION_CONFIG_KEY,
        key.clone().into(),
    )
    .map_err(FrappeError::internal)?;
    Ok(Some(key.into()))
}

/// Klien Redis antrean per proses untuk `get_jobs`.
fn redis_clients() -> &'static karat_jobs::queue::RedisClients {
    static CLIENTS: OnceLock<karat_jobs::queue::RedisClients> = OnceLock::new();
    CLIENTS.get_or_init(karat_jobs::queue::RedisClients::default)
}

/// `method in get_jobs(site=frappe.local.site, queue="long")[site]`: job `backup_files_and_notify_user` site ini antre
/// di `q:long` atau sedang berjalan ([`RUNNING_KEY`] dengan status job `started`/`queued`). Antrean `inline` (DEV-29)
/// tidak menyimpan job antre.
pub async fn files_backup_pending(ctx: &Ctx) -> FrappeResult<bool> {
    match karat_jobs::JobsBackend::from_env() {
        Ok(karat_jobs::JobsBackend::Redis) => {}
        Ok(_) => return Ok(false),
        Err(e) => return Err(FrappeError::internal(e)),
    }
    let q = karat_jobs::queue::SiteQueue::new(
        redis_clients().get(karat_jobs::queue::redis_queue_url(&ctx.site)),
        ctx.site.cache.db_name(),
    );
    for id in q
        .ids(QueueName::Long)
        .await
        .map_err(FrappeError::internal)?
    {
        let rec = q.record(&JobId(id)).await.map_err(FrappeError::internal)?;
        if rec.envelope.is_some_and(|env| {
            env.site == ctx.site.name && env.method == BACKUP_FILES_AND_NOTIFY_USER
        }) {
            return Ok(true);
        }
    }
    let running: Option<String> = ctx
        .site
        .cache
        .get(RUNNING_KEY)
        .await
        .map_err(FrappeError::internal)?;
    if let Some(id) = running {
        let status = q.status(&JobId(id)).await.map_err(FrappeError::internal)?;
        return Ok(matches!(
            status,
            Some(JobStatus::Started | JobStatus::Queued)
        ));
    }
    Ok(false)
}

/// Badan job `backup_files_and_notify_user(user_email=None)`.
async fn backup_files_and_notify_user(ctx: &mut Ctx) -> FrappeResult<()> {
    let paths = paths(ctx)?;
    let site = ctx.site.name.clone();
    let conf = karat_core::config::site_config(&paths.sites, Some(&site))
        .map_err(FrappeError::internal)?;
    let version = crate::backup::frappe_version(paths.apps.root())
        .map_err(|e| FrappeError::internal(e.to_string()))?;
    let info = scheduled::site_info(ctx).await?;
    let now_unix = ctx.clock.now_utc().unix_timestamp();
    let job = scheduled::Job {
        args: BackupArgs {
            with_files: true,
            ..BackupArgs::default()
        },
        verbose: false,
        site,
        sites_dir: paths.sites.clone(),
        conf,
        info,
        version,
        now_unix,
    };
    scheduled::run_blocking(job)
        .await
        .map_err(|e| FrappeError::internal(e.to_string()))?;
    // `frappe.sendmail(recipients=[user_email], subject="File backup is ready",
    // template="file_backup_notification", args=backup_files, header=[subject, "green"])`.
    if karat_doc::notification_log::has_outgoing_email_account(ctx).await? {
        // STUB S-JOB-03: email "File backup is ready" (template `file_backup_notification`, tautan unduh
        // `get_downloadable_links`) bila Email Account keluar ada (Email Queue M6).
        return Err(FrappeError::not_implemented(
            "email notifikasi backup berkas (Email Account keluar)",
        ));
    }
    Err(FrappeError::new(
        ExcType::OutgoingEmailError,
        karat_doc::user::update::NO_OUTGOING_MSG,
    ))
}
