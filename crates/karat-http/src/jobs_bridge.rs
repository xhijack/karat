//! Jembatan worker antrean Redis (M5-D9 c, tahap S10): `Ctx` job dari `AppState` (port bagian awal
//! `utils/background_jobs.py:execute_job`: `frappe.init(site, force=True, is_job=True)`, `frappe.connect()`,
//! `frappe.set_user(user)`, `frappe.local.job`), runner after-commit `Ctx` job dengan jembatan pipeline, dan kait
//! penulis Error Log ([`JobErrorLog`]) yang diimplementasikan komposisi (`karat-cli` lewat `karat-doc`), supaya
//! `karat-jobs` tidak bergantung pada `karat-doc` (tanpa siklus crate: `karat-doc` boleh memakai `karat-jobs`).

use crate::AppState;
use karat_core::ctx::GUEST;
use karat_core::jobs::JobEnvelope;
use karat_core::{BoxFuture, Ctx, FrappeError, FrappeResult, RequestHead, Site};
use std::sync::Arc;

/// Penulis Error Log job gagal (`frappe.log_error(title=method_name)` di `execute_job`; metadata `background_job`
/// diisi penulisnya dari [`Ctx::job`], DEV-37). Dipanggil sesudah rollback job, di transaksi `Ctx` job.
pub trait JobErrorLog: Send + Sync + 'static {
    fn log_error<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        title: &'a str,
        err: &'a FrappeError,
    ) -> BoxFuture<'a, FrappeResult<()>>;
}

/// Penulis cadangan tanpa DB (uji dan komposisi tanpa `karat-doc`): galat job hanya dicatat ke log proses.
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
        tracing::error!(%title, %job_id, error = %err, "job gagal (tanpa penulis Error Log)");
        Box::pin(async { Ok(()) })
    }
}

/// `User.user_type` peng-enqueue (`frappe.set_user(user)`; `is_system_user` membaca `get_cached_value("User", user,
/// "user_type")`). `None` bila user tidak ada.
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

/// Galat sqlx sebagai exception Frappe (deadlock/lock wait/baca-saja dipetakan seperti `execute_job`).
pub fn db_err(e: sqlx::Error) -> FrappeError {
    FrappeError::from_db_error(&e).unwrap_or_else(|| FrappeError::internal(e))
}

/// `Ctx` job `env` di site `site` (proses worker): request `None` ([`RequestHead::none`]), jam dan System Settings
/// site, user peng-enqueue dengan `user_type` dari DB, jembatan pipeline
/// ([`crate::after_commit_jobs::install_background`]: antrean job, realtime, Dispatcher), lalu `frappe.local.job`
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
        // Bacaan user_type tidak boleh membuka transaksi job (handler mulai di transaksi bersih).
        ctx.db.rollback_and_chain().await.map_err(db_err)?;
        t
    };
    ctx.set_user(env.user.clone(), user_type);
    crate::after_commit_jobs::install_background(state, &mut ctx);
    crate::after_commit_jobs::as_job_ctx(&mut ctx, env);
    Ok(ctx)
}

/// Jalankan antrean after-commit `Ctx` job yang sudah siap (realtime, invalidasi cache, `enqueue_after_commit`
/// bertingkat, callback `frappe.db.after_commit` seperti `File._delete_file_on_disk`) dengan `Ctx` berjembatan
/// pipeline, sama dengan runner request (`after_commit::run_ready_in`).
pub async fn run_after_commit(state: &AppState, ctx: &mut Ctx) {
    crate::after_commit::run_ready_in(state, ctx).await;
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use karat_core::jobs::{JobId, QueueName};
    use serde_json::Map;

    /// Penulis cadangan tidak pernah gagal dan tidak menyentuh DB.
    #[tokio::test]
    async fn penulis_cadangan_hanya_log() {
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
