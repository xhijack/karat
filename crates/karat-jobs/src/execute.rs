//! Eksekusi satu job di worker (FR-JOB-2, M5-D9 c; tahap S10): port `utils/background_jobs.py:execute_job`
//! 285-384.
//!
//! 1. `frappe.init(site, is_job=True)` + `frappe.connect()` + `frappe.set_user(user)` + `frappe.local.job`:
//!    `karat_http::jobs_bridge::job_ctx` (request `None`, user peng-enqueue, jembatan pipeline, [`karat_core::Ctx::job`]).
//! 2. `frappe.get_attr(method)`: handler `Registry::get_job`; tidak terdaftar = `ImportError` (Error Log + `failed`).
//! 3. `retval = method(**kwargs)` dibatasi `timeout` job (`tokio::time::timeout`; RQ mengirim `JobTimeoutException`
//!    yang ditangkap cabang `except Exception`).
//! 4. `QueryDeadlockError`/`QueryTimeoutError`/`RetryBackgroundJobError` (errno 1213/1020/1205 sudah dipetakan
//!    `FrappeError::from_db_error`): rollback beserta antrean siapnya (item `after_rollback` dan sisa commit tengah,
//!    G2A-2), `time.sleep(retry + 1)`, `Ctx` baru (`frappe.destroy` + init ulang), ulang dengan user yang sama sampai
//!    `retry` 5; sesudah itu `frappe.log_error(title=method_name)` lalu `raise` tanpa commit (`tabError Log` MyISAM
//!    tetap tersimpan, sama dengan upstream).
//! 5. Exception lain: rollback, `frappe.log_error(title=method_name)`, commit, `raise` (job `failed`).
//! 6. Sukses: commit, job `finished`.
//!
//! `before_job`/`after_job` hook app (recorder, monitor, `release_document_locks`) dan `frappe.local.job.after_job`
//! (`CallbackManager`, hanya dipakai `email/smtp.py`) tidak di-port di M5 (jobs.md 5.2). Hasil job (`retval`) tidak
//! disimpan (`result` RQ hanya dibaca DocType RQ Job, M7 S-QUERY-04). Antrean after-commit commit terakhir `Ctx` job
//! (realtime, invalidasi, `enqueue_after_commit` bertingkat, callback `frappe.db.after_commit`) dijalankan worker
//! sebelum ack, masih di bawah heartbeat ([`Executed::after_commit`], G2A-1): upstream menjalankannya di dalam
//! `frappe.db.commit()` `execute_job`, sebelum RQ menandai job selesai; commit tengah menjalankannya saat itu juga
//! (`karat_http::after_commit::CommitFlush` di `Ctx` job).

use crate::queue::{Outcome, unknown_job};
use karat_core::jobs::JobEnvelope;
use karat_core::{Ctx, ExcType, FrappeError, Site};
use karat_http::AppState;
use karat_http::jobs_bridge::{self, JobErrorLog, db_err};
use std::sync::Arc;
use std::time::Duration;

/// Batas ulang `execute_job` (`retry < 5`).
pub const MAX_RETRY: u32 = 5;

/// Opsi eksekusi.
#[derive(Debug, Clone, Copy)]
pub struct ExecOptions {
    /// Satuan jeda ulang: percobaan ke-`retry` menunggu `(retry + 1) * retry_unit` (`time.sleep(retry + 1)`, satuan
    /// 1 detik; uji memperkecilnya).
    pub retry_unit: Duration,
}

impl Default for ExecOptions {
    fn default() -> Self {
        Self {
            retry_unit: Duration::from_secs(1),
        }
    }
}

/// Hasil satu job: status untuk ack, dan `Ctx` job yang antrean after-commit-nya dijalankan sebelum ack (G2A-1).
pub struct Executed {
    pub outcome: Outcome,
    /// Jumlah ulang karena deadlock/lock wait/`RetryBackgroundJobError`.
    pub retries: u32,
    pub after_commit: Option<Ctx>,
}

impl std::fmt::Debug for Executed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Executed")
            .field("outcome", &self.outcome)
            .field("retries", &self.retries)
            .finish_non_exhaustive()
    }
}

/// `except (InternalError, QueryDeadlockError, QueryTimeoutError, RetryBackgroundJobError)` yang diulang.
pub fn is_retryable(err: &FrappeError) -> bool {
    matches!(
        err.exc,
        ExcType::QueryDeadlockError | ExcType::QueryTimeoutError | ExcType::RetryBackgroundJobError
    )
}

/// `rq.timeouts.JobTimeoutException` (`UnixSignalDeathPenalty`: "Task exceeded maximum timeout value ({timeout}
/// seconds)").
pub fn job_timeout(timeout: u64) -> FrappeError {
    FrappeError::new(
        ExcType::Exception,
        format!("JobTimeoutException: Task exceeded maximum timeout value ({timeout} seconds)"),
    )
}

/// `exc_info` job gagal (teks galat gaya Karat, DEV-37).
fn exc_info(err: &FrappeError) -> String {
    err.to_string()
}

/// Rollback; galat rollback hanya dicatat (koneksi dibuang sqlx).
async fn rollback(ctx: &mut Ctx, method: &str) {
    if let Err(e) = ctx.db.rollback_and_chain().await {
        tracing::error!(%method, error = %e, "rollback job gagal");
    }
}

/// `frappe.log_error(title=method_name)`; galat penulisan hanya dicatat (upstream: exception di dalam `except`
/// menggantikan exception job, job tetap `failed`).
async fn log_error(log: &dyn JobErrorLog, ctx: &mut Ctx, method: &str, err: &FrappeError) {
    if let Err(e) = log.log_error(ctx, method, err).await {
        tracing::error!(%method, error = %e, "Error Log job gagal ditulis");
    }
}

/// Jalankan job `env` di `site` (lihat dokumen modul).
pub async fn execute(
    state: &AppState,
    site: Arc<Site>,
    env: &JobEnvelope,
    log: &dyn JobErrorLog,
    opts: ExecOptions,
) -> Executed {
    let method = env.method.as_str();
    let spec = state.registry.get_job(method).cloned();
    let mut retry = 0u32;
    loop {
        let mut ctx = match jobs_bridge::job_ctx(state, site.clone(), env).await {
            Ok(ctx) => ctx,
            Err(e) => {
                tracing::error!(%method, job_id = %env.id, error = %e, "Ctx job tidak bisa dibangun");
                return Executed {
                    outcome: Outcome::Failed(exc_info(&e)),
                    retries: retry,
                    after_commit: None,
                };
            }
        };
        let result = match &spec {
            None => Err(unknown_job(method)),
            Some(spec) => {
                let run = (spec.handler)(&mut ctx, env.kwargs.clone());
                match tokio::time::timeout(Duration::from_secs(env.timeout.max(1)), run).await {
                    Ok(r) => r.map(|_| ()),
                    Err(_) => Err(job_timeout(env.timeout)),
                }
            }
        };
        match result {
            Ok(()) => {
                if let Err(e) = ctx.db.commit_and_chain().await {
                    // Commit gagal di luar `try` upstream: exception naik, job `failed` tanpa Error Log.
                    let err = db_err(e);
                    tracing::error!(%method, job_id = %env.id, error = %err, "commit job gagal");
                    rollback(&mut ctx, method).await;
                    return Executed {
                        outcome: Outcome::Failed(exc_info(&err)),
                        retries: retry,
                        after_commit: Some(ctx),
                    };
                }
                return Executed {
                    outcome: Outcome::Finished,
                    retries: retry,
                    after_commit: Some(ctx),
                };
            }
            Err(err) if is_retryable(&err) => {
                rollback(&mut ctx, method).await;
                if retry < MAX_RETRY {
                    tracing::warn!(%method, job_id = %env.id, retry, error = %err, "job diulang (deadlock/lock wait)");
                    // G2A-2 (K-M5-34): `frappe.db.rollback(chain=True)` menjalankan `after_rollback` seketika
                    // (`database.py:Database.rollback` 1260-1279) sebelum `frappe.destroy()`; item siap commit tengah
                    // yang belum di-flush ikut dijalankan, tidak dibuang bersama `Ctx`.
                    jobs_bridge::run_after_commit(state, &mut ctx).await;
                    drop(ctx);
                    tokio::time::sleep(opts.retry_unit * (retry + 1)).await;
                    retry += 1;
                    continue;
                }
                log_error(log, &mut ctx, method, &err).await;
                rollback(&mut ctx, method).await;
                tracing::error!(%method, job_id = %env.id, exc_type = err.exc.name(), error = %err, "job gagal");
                return Executed {
                    outcome: Outcome::Failed(exc_info(&err)),
                    retries: retry,
                    after_commit: Some(ctx),
                };
            }
            Err(err) => {
                rollback(&mut ctx, method).await;
                log_error(log, &mut ctx, method, &err).await;
                if let Err(e) = ctx.db.commit_and_chain().await {
                    tracing::error!(%method, error = %e, "commit Error Log job gagal");
                }
                tracing::error!(%method, job_id = %env.id, exc_type = err.exc.name(), error = %err, "job gagal");
                return Executed {
                    outcome: Outcome::Failed(exc_info(&err)),
                    retries: retry,
                    after_commit: Some(ctx),
                };
            }
        }
    }
}

/// Galat Error Log job yang ditinggalkan worker (DEV-47).
pub fn abandoned_error() -> FrappeError {
    FrappeError::new(ExcType::Exception, crate::queue::ABANDONED_EXC_INFO)
}

/// Error Log job yang lease-nya habis melewati batas percobaan (DEV-47: Karat menulis Error Log ber-`method` =
/// path method seperti job gagal biasa; upstream memindahkannya ke FailedJobRegistry tanpa Error Log).
pub async fn log_abandoned(
    state: &AppState,
    site: Arc<Site>,
    env: &JobEnvelope,
    log: &dyn JobErrorLog,
) {
    let method = env.method.as_str();
    let mut ctx = match jobs_bridge::job_ctx(state, site, env).await {
        Ok(ctx) => ctx,
        Err(e) => {
            tracing::error!(%method, job_id = %env.id, error = %e, "Error Log job ditinggalkan tidak ditulis");
            return;
        }
    };
    log_error(log, &mut ctx, method, &abandoned_error()).await;
    if let Err(e) = ctx.db.commit_and_chain().await {
        tracing::error!(%method, error = %e, "commit Error Log job ditinggalkan gagal");
    }
    jobs_bridge::run_after_commit(state, &mut ctx).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn klasifikasi_ulang_dan_timeout() {
        for exc in [
            ExcType::QueryDeadlockError,
            ExcType::QueryTimeoutError,
            ExcType::RetryBackgroundJobError,
        ] {
            assert!(is_retryable(&FrappeError::new(exc, "x")));
        }
        assert!(!is_retryable(&FrappeError::new(
            ExcType::ValidationError,
            "x"
        )));
        assert!(!is_retryable(&job_timeout(5)));
        assert!(
            job_timeout(300)
                .message
                .contains("Task exceeded maximum timeout value (300 seconds)")
        );
    }
}
