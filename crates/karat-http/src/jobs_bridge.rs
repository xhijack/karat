//! Bridge for the worker of the Redis queue (M5-D9 c, stage S10): a job `Ctx` from the `AppState` (port of the first
//! part of `utils/background_jobs.py:execute_job`: `frappe.init(site, force=True, is_job=True)`, `frappe.connect()`,
//! `frappe.set_user(user)`, `frappe.local.job`), the after-commit runner of the job `Ctx` with the pipeline bridges,
//! and the hook for the Error Log writer ([`JobErrorLog`]) that the composition implements (`karat-cli` through
//! `karat-doc`), so that `karat-jobs` does not depend on `karat-doc` (no crate cycle: `karat-doc` may use
//! `karat-jobs`).

use crate::AppState;
use karat_core::ctx::GUEST;
use karat_core::jobs::JobEnvelope;
use karat_core::{BoxFuture, Ctx, FrappeError, FrappeResult, RequestHead, Site};
use std::sync::Arc;

/// Error Log writer for failed jobs (`frappe.log_error(title=method_name)` in `execute_job`; the writer fills in the
/// `background_job` metadata from [`Ctx::job`], DEV-37). Called after the job rollback, in the transaction of the job
/// `Ctx`.
pub trait JobErrorLog: Send + Sync + 'static {
    fn log_error<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        title: &'a str,
        err: &'a FrappeError,
    ) -> BoxFuture<'a, FrappeResult<()>>;
}

/// Fallback writer without a DB (tests and compositions without `karat-doc`): the job error is only written to the
/// process log.
#[derive(Debug, Default, Clone, Copy)]
pub struct TracingErrorLog;

impl JobErrorLog for TracingErrorLog {
    fn log_error<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        title: &'a str,
        err: &'a FrappeError,
    ) -> BoxFuture<'a, FrappeResult<()>> {
        let job_id = ctx.job().map(|j| j.id.to_string()).unwrap_or_default();
        tracing::error!(%title, %job_id, error = %err, "job failed (no Error Log writer)");
        Box::pin(async { Ok(()) })
    }
}

/// The `User.user_type` of the enqueuer (`frappe.set_user(user)`; `is_system_user` reads
/// `get_cached_value("User", user, "user_type")`). `None` if the user does not exist.
async fn user_type(ctx: &mut Ctx, user: &str) -> FrappeResult<Option<String>> {
    let conn = ctx.db.conn().await.map_err(db_err)?;
    let t =
        sqlx::query_scalar::<_, Option<String>>("select user_type from `tabUser` where name = ?")
            .bind(user)
            .fetch_optional(conn)
            .await
            .map_err(db_err)?;
    Ok(t.flatten())
}

/// An sqlx error as a Frappe exception (deadlock/lock wait/read-only are mapped as in `execute_job`).
pub fn db_err(e: sqlx::Error) -> FrappeError {
    FrappeError::from_db_error(&e).unwrap_or_else(|| FrappeError::internal(e))
}

/// The `Ctx` of job `env` on site `site` (worker process): request `None` ([`RequestHead::none`]), the site's clock and
/// System Settings, the enqueuing user with `user_type` from the DB, the pipeline bridges
/// ([`crate::after_commit_jobs::install_background`]: job queue, realtime, Dispatcher), then `frappe.local.job`
/// ([`crate::after_commit_jobs::as_job_ctx`]).
pub async fn job_ctx(state: &AppState, site: Arc<Site>, env: &JobEnvelope) -> FrappeResult<Ctx> {
    let system_settings = karat_db::singles::get_detached(&site, "System Settings").await?;
    let mut ctx = Ctx::new(
        site,
        RequestHead::none(),
        state.clock.clone(),
        system_settings,
    );
    let user_type = if env.user == GUEST {
        None
    } else {
        let t = user_type(&mut ctx, &env.user).await?;
        // Reading user_type must not open the job transaction (the handler starts in a clean transaction).
        ctx.db.rollback_and_chain().await.map_err(db_err)?;
        t
    };
    ctx.set_user(env.user.clone(), user_type);
    crate::after_commit_jobs::install_background(state, &mut ctx);
    crate::after_commit_jobs::as_job_ctx(&mut ctx, env);
    Ok(ctx)
}

/// End `connection` of a job that a user stopped, together with its running query.
pub async fn kill_connection(site: &Site, connection: u64) -> FrappeResult<()> {
    karat_db::detached::kill(site, connection)
        .await
        .map_err(FrappeError::from)
}

/// Run the after-commit queue of the job `Ctx` that is ready (realtime, cache invalidation, nested
/// `enqueue_after_commit`, `frappe.db.after_commit` callbacks such as `File._delete_file_on_disk`) with a `Ctx` that
/// has the pipeline bridges, same as the request runner (`after_commit::run_ready_in`).
pub async fn run_after_commit(state: &AppState, ctx: &mut Ctx) {
    crate::after_commit::run_ready_in(state, ctx).await;
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use karat_core::jobs::{JobId, QueueName};
    use serde_json::Map;

    /// The fallback writer never fails and does not touch the DB.
    #[tokio::test]
    async fn fallback_writer_only_logs() {
        let opts = sqlx::mysql::MySqlConnectOptions::new()
            .host("127.0.0.1")
            .port(1);
        let pool = sqlx::mysql::MySqlPoolOptions::new().connect_lazy_with(opts);
        let site = Arc::new(Site::with_memory_cache(
            "test.localhost",
            karat_core::SiteConfig::default(),
            pool,
        ));
        let mut ctx = Ctx::new(
            site,
            RequestHead::none(),
            Arc::new(karat_core::SystemClock),
            Arc::new(karat_core::SingleDoc::new("System Settings")),
        );
        let env = JobEnvelope {
            id: JobId("test.localhost||x".into()),
            site: "test.localhost".into(),
            method: "frappe.x.job".into(),
            queue: QueueName::Short,
            timeout: 300,
            event: None,
            job_name: None,
            is_async: true,
            at_front: false,
            user: "Administrator".into(),
            max_attempts: None,
            kwargs: Map::new(),
        };
        crate::after_commit_jobs::as_job_ctx(&mut ctx, &env);
        let err = FrappeError::internal("x");
        TracingErrorLog
            .log_error(&mut ctx, "frappe.x.job", &err)
            .await
            .unwrap();
    }
}
