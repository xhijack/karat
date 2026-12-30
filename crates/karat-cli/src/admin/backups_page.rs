//! Methods of the "Download Backups" page that need the key generator and the `BackupGenerator` of karat-cli
//! (S-HTTP-06, M5 part, FR-CLI-9; cli.md 2.5; counterpart of `karat_desk::backups`):
//!
//! - `frappe.utils.backups.get_backup_encryption_key` (`utils/backups.py:get_backup_encryption_key`,
//!   `get_or_generate_backup_encryption_key`): `only_for("System Manager")`, then `frappe.conf.backup_encryption_key`
//!   or a `Fernet.generate_key()` that `update_site_config` writes (U5 K7: the key is returned as is to the System
//!   Manager, as upstream). Karat reads a fresh config from disk before it generates one, so that the 60-second config
//!   cache does not create a second key that overwrites the first.
//! - `frappe.desk.page.backups.backups.schedule_files_backup(user_email)`: `only_for("System Manager")`,
//!   `get_jobs(site, queue="long")` (queued and running jobs in `long`, key `method`), then `enqueue(...,
//!   queue="long", user_email=...)` and the msgprint "Queued for backup..." or "Backup job is already queued...".
//! - the job `backup_files_and_notify_user(user_email)`: `backup(with_files=True)`
//!   (`scheduled_backup(ignore_files=False, force=True)`), `get_downloadable_links`, then
//!   `frappe.sendmail(template="file_backup_notification")`: without an outgoing Email Account an `OutgoingEmailError`
//!   as upstream (the backup files are still there).
//!
//! The handlers are written as closures so that the `serde_json` types are inferred from `MethodHandler`/`JobHandler`
//! (karat-cli has no direct dependency on `serde_json`; `Cargo.toml` belongs to ORCH, M5-D22 e).

use super::scheduled;
use crate::backup::{BackupArgs, fernet_key};
use karat_core::email::SendMail;
use karat_core::jobs::{EnqueueRequest, JobId, JobStatus, QueueName};
use karat_core::messages::MsgPrint;
use karat_core::urls::get_url;
use karat_core::{Ctx, FrappeError, FrappeResult};
use karat_http::Registry;
use karat_http::registry::{JobSpec, MethodResult, MethodSpec, Param, ParamType};
use std::sync::OnceLock;

pub const GET_BACKUP_ENCRYPTION_KEY: &str = "frappe.utils.backups.get_backup_encryption_key";
pub const SCHEDULE_FILES_BACKUP: &str = "frappe.desk.page.backups.backups.schedule_files_backup";
pub const BACKUP_FILES_AND_NOTIFY_USER: &str =
    "frappe.desk.page.backups.backups.backup_files_and_notify_user";
/// `BACKUP_ENCRYPTION_CONFIG_KEY`.
pub const BACKUP_ENCRYPTION_CONFIG_KEY: &str = "backup_encryption_key";
/// Registers the two methods and the job (the composition registry of karat-cli, the same for `serve` and `worker`).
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
    reg.job(JobSpec::new(BACKUP_FILES_AND_NOTIFY_USER, |ctx, kwargs| {
        Box::pin(async move {
            let user_email = kwargs.get("user_email").and_then(|v| v.as_str());
            backup_files_and_notify_user(ctx, user_email).await?;
            Ok(None)
        })
    }));
}

/// The sites directory and the apps of this process (`frappe.local.sites_path`).
fn paths(ctx: &Ctx) -> FrappeResult<std::sync::Arc<karat_http::ServerPaths>> {
    karat_http::ServerPaths::of(ctx)
        .ok_or_else(|| FrappeError::internal("ServerPaths is not installed in Ctx"))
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

/// The per-process queue Redis client for `get_jobs`.
fn redis_clients() -> &'static karat_jobs::queue::RedisClients {
    static CLIENTS: OnceLock<karat_jobs::queue::RedisClients> = OnceLock::new();
    CLIENTS.get_or_init(karat_jobs::queue::RedisClients::default)
}

/// `method in get_jobs(site=frappe.local.site, queue="long")[site]`: a `backup_files_and_notify_user` job of this site
/// is queued in `q:long` (`q.job_ids`) or running (registry `started:long` with the hash status `started`, the
/// equivalent of `get_running_jobs_in_queue`). Both are persistent queue keys `<db>|karat:jobs:*`, so the answer stays
/// correct after `karat clear-cache` or any other `clear_site_cache` (G4C-1, K-M5-76 b; before that it was the site
/// cache marker `karat:backups:files_job`, which was deleted along with the cache). The `inline` queue (DEV-29) does
/// not store queued jobs.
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
    let queued = q
        .ids(QueueName::Long)
        .await
        .map_err(FrappeError::internal)?;
    let started = q
        .started_ids(QueueName::Long)
        .await
        .map_err(FrappeError::internal)?;
    let started_from = queued.len();
    for (i, id) in queued.into_iter().chain(started).enumerate() {
        let rec = q.record(&JobId(id)).await.map_err(FrappeError::internal)?;
        if i >= started_from && rec.status != Some(JobStatus::Started) {
            continue;
        }
        if rec.envelope.is_some_and(|env| {
            env.site == ctx.site.name && env.method == BACKUP_FILES_AND_NOTIFY_USER
        }) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Body of the job `backup_files_and_notify_user(user_email=None)`.
async fn backup_files_and_notify_user(ctx: &mut Ctx, user_email: Option<&str>) -> FrappeResult<()> {
    let paths = paths(ctx)?;
    let site = ctx.site.name.clone();
    let conf = karat_core::config::site_config(&paths.sites, Some(&site))
        .map_err(FrappeError::internal)?;
    let version = crate::backup::frappe_version(&paths.apps)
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
    let done = scheduled::run_blocking(job)
        .await
        .map_err(|e| FrappeError::internal(e.to_string()))?;
    let subject = "File backup is ready";
    let mut mail = SendMail {
        recipients: user_email.map(str::to_owned).into_iter().collect(),
        subject: subject.into(),
        template: Some("file_backup_notification".into()),
        header: Some(vec![subject, "green"].into()),
        ..SendMail::default()
    };
    // `get_downloadable_links`: links `backups/<file>`.
    let [_, _, public, private] = &done.shown;
    for (key, path) in [
        ("backup_path_files", public),
        ("backup_path_private_files", private),
    ] {
        let mut parts: Vec<&str> = path.rsplitn(3, '/').take(2).collect();
        parts.reverse();
        let url = get_url(ctx, Some(&parts.join("/")));
        mail.args.insert(key.into(), url.into());
    }
    karat_core::email::sendmail(ctx, mail).await?;
    Ok(())
}
