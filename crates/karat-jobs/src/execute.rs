//! Execution of one job in the worker (FR-JOB-2, M5-D9 c; stage S10): port of `utils/background_jobs.py:execute_job`
//! 285-384.
//!
//! 1. `frappe.init(site, is_job=True)` + `frappe.connect()` + `frappe.set_user(user)` + `frappe.local.job`:
//!    `karat_http::jobs_bridge::job_ctx` (request `None`, the enqueuer's user, the pipeline bridges,
//!    [`karat_core::Ctx::job`]).
//! 2. `frappe.get_attr(method)`: an app that is not installed on this site = `AppNotInstalledError`, `failed` without
//!    an Error Log (upstream calls `get_attr` outside the `try`, 302-303); then the handler `Registry::get_job`; not
//!    registered = `ImportError` (Error Log + `failed`).
//! 3. `retval = method(**kwargs)` limited by the job's `timeout` (`tokio::time::timeout`; RQ sends
//!    `JobTimeoutException`, which the branch `except Exception` catches).
//! 4. `QueryDeadlockError`/`QueryTimeoutError`/`RetryBackgroundJobError` (errno 1213/1020/1205 are already mapped by
//!    `FrappeError::from_db_error`): rollback together with its ready queue (`after_rollback` items and leftovers of a
//!    mid-job commit, G2A-2), `time.sleep(retry + 1)`, a new `Ctx` (`frappe.destroy` + init again), repeat as the same
//!    user until `retry` 5; after that `frappe.log_error(title=method_name)` and then `raise` without a commit
//!    (`tabError Log` is MyISAM, so it is still saved, same as upstream).
//! 5. Any other exception: rollback, `frappe.log_error(title=method_name)`, commit, `raise` (job `failed`).
//! 6. Success: commit, job `finished`.
//!
//! A 503 error (limited work is busy, or the render process was stopped together with the server) is treated as item 4:
//! a job has no client that can retry (K-M6-101).
//!
//! The app hooks `before_job`/`after_job` (recorder, monitor, `release_document_locks`) and
//! `frappe.local.job.after_job` (`CallbackManager`, only used by `email/smtp.py`) are not ported in M5 (jobs.md 5.2).
//! The job result (`retval`) is not stored (RQ's `result`; the DocType RQ Job does not show it either). The
//! after-commit queue of the last commit of the job `Ctx` (realtime, invalidation, nested `enqueue_after_commit`,
//! `frappe.db.after_commit` callbacks) is run by the worker before the ack, still under the heartbeat
//! ([`Executed::after_commit`], G2A-1): upstream runs it inside the `frappe.db.commit()` of `execute_job`, before RQ
//! marks the job as finished; a mid-job commit runs it right then (`karat_http::after_commit::CommitFlush` in the job
//! `Ctx`).

use crate::queue::{Outcome, unknown_job};
use karat_core::jobs::{JobEnvelope, JobStop};
use karat_core::tx::HeldConnection;
use karat_core::{Ctx, ExcType, FrappeError, Site};
use karat_http::AppState;
use karat_http::jobs_bridge::{self, JobErrorLog, db_err};
use karat_http::pipeline::check_hook_app_installed;
use std::sync::Arc;
use std::time::Duration;

/// The retry limit of `execute_job` (`retry < 5`).
pub const MAX_RETRY: u32 = 5;

/// Execution options.
#[derive(Debug, Clone)]
pub struct ExecOptions {
    /// The unit of the retry pause: attempt number `retry` waits `(retry + 1) * retry_unit` (`time.sleep(retry + 1)`,
    /// unit 1 second; tests make it smaller).
    pub retry_unit: Duration,
    /// Installed in every job `Ctx`; the worker sets it when it is asked to stop.
    pub stop: JobStop,
    /// The connection of the job's transaction.
    pub connection: HeldConnection,
}

impl Default for ExecOptions {
    fn default() -> Self {
        Self {
            retry_unit: Duration::from_secs(1),
            stop: JobStop::default(),
            connection: HeldConnection::default(),
        }
    }
}

/// The result of one job: the status for the ack, and the job `Ctx` whose after-commit queue is run before the ack
/// (G2A-1).
pub struct Executed {
    pub outcome: Outcome,
    /// The number of retries because of a deadlock/lock wait/`RetryBackgroundJobError`.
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

/// `except (InternalError, QueryDeadlockError, QueryTimeoutError, RetryBackgroundJobError)` that are retried.
pub fn is_retryable(err: &FrappeError) -> bool {
    matches!(
        err.exc,
        ExcType::QueryDeadlockError | ExcType::QueryTimeoutError | ExcType::RetryBackgroundJobError
    )
}

/// A `ServiceUnavailableError` inside a job becomes `RetryBackgroundJobError`.
fn retry_if_busy(mut err: FrappeError) -> FrappeError {
    if err.exc == ExcType::ServiceUnavailableError {
        err.exc = ExcType::RetryBackgroundJobError;
    }
    err
}

/// `rq.timeouts.JobTimeoutException` (`UnixSignalDeathPenalty`: "Task exceeded maximum timeout value ({timeout}
/// seconds)").
pub fn job_timeout(timeout: u64) -> FrappeError {
    FrappeError::new(
        ExcType::Exception,
        format!("JobTimeoutException: Task exceeded maximum timeout value ({timeout} seconds)"),
    )
}

/// The `exc_info` of a failed job (Karat-style error text, DEV-37).
fn exc_info(err: &FrappeError) -> String {
    err.to_string()
}

/// Rollback; a rollback error is only logged (sqlx discards the connection).
async fn rollback(ctx: &mut Ctx, method: &str) {
    if let Err(e) = ctx.db.rollback_and_chain().await {
        tracing::error!(%method, error = %e, "job rollback failed");
    }
}

/// `frappe.log_error(title=method_name)`; an error while writing is only logged (upstream: an exception inside `except`
/// replaces the job's exception, the job is still `failed`).
async fn log_error(log: &dyn JobErrorLog, ctx: &mut Ctx, method: &str, err: &FrappeError) {
    if let Err(e) = log.log_error(ctx, method, err).await {
        tracing::error!(%method, error = %e, "failed to write the job Error Log");
    }
}

/// Run the job `env` on `site` (see the module docs).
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
                tracing::error!(%method, job_id = %env.id, error = %e, "cannot build the job Ctx");
                return Executed {
                    outcome: Outcome::Failed(exc_info(&e)),
                    retries: retry,
                    after_commit: None,
                };
            }
        };
        ctx.ext.insert(opts.stop.clone());
        ctx.db.watch_connection(opts.connection.clone());
        if let Err(err) = check_hook_app_installed(&mut ctx, method).await {
            tracing::error!(%method, job_id = %env.id, exc_type = err.exc.name(), error = %err, "job failed");
            rollback(&mut ctx, method).await;
            return Executed {
                outcome: Outcome::Failed(exc_info(&err)),
                retries: retry,
                after_commit: None,
            };
        }
        let result = match &spec {
            None => Err(unknown_job(method)),
            Some(spec) => {
                let run = (spec.handler)(&mut ctx, env.kwargs.clone());
                match tokio::time::timeout(Duration::from_secs(env.timeout.max(1)), run).await {
                    Ok(r) => r.map(|_| ()).map_err(retry_if_busy),
                    Err(_) => Err(job_timeout(env.timeout)),
                }
            }
        };
        match result {
            Ok(()) => {
                if let Err(e) = ctx.db.commit_and_chain().await {
                    // A commit that fails is outside upstream's `try`: the exception propagates, the job is `failed`
                    // without an Error Log.
                    let err = db_err(e);
                    tracing::error!(%method, job_id = %env.id, error = %err, "job commit failed");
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
                    tracing::warn!(%method, job_id = %env.id, retry, error = %err, "job retried");
                    // G2A-2 (K-M5-34): `frappe.db.rollback(chain=True)` runs `after_rollback` immediately
                    // (`database.py:Database.rollback` 1260-1279) before `frappe.destroy()`; ready items of a mid-job
                    // commit that have not been flushed are run too, not dropped with the `Ctx`.
                    jobs_bridge::run_after_commit(state, &mut ctx).await;
                    drop(ctx);
                    tokio::time::sleep(opts.retry_unit * (retry + 1)).await;
                    retry += 1;
                    continue;
                }
                log_error(log, &mut ctx, method, &err).await;
                rollback(&mut ctx, method).await;
                tracing::error!(%method, job_id = %env.id, exc_type = err.exc.name(), error = %err, "job failed");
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
                    tracing::error!(%method, error = %e, "job Error Log commit failed");
                }
                tracing::error!(%method, job_id = %env.id, exc_type = err.exc.name(), error = %err, "job failed");
                return Executed {
                    outcome: Outcome::Failed(exc_info(&err)),
                    retries: retry,
                    after_commit: Some(ctx),
                };
            }
        }
    }
}

/// The error in the Error Log of a job that a worker abandoned (DEV-47).
pub fn abandoned_error() -> FrappeError {
    FrappeError::new(ExcType::Exception, crate::queue::ABANDONED_EXC_INFO)
}

/// The Error Log of a job whose lease expired beyond the attempt limit (DEV-47: Karat writes an Error Log with `method`
/// = the method path, like a normal failed job; upstream moves it to the FailedJobRegistry without an Error Log).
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
            tracing::error!(%method, job_id = %env.id, error = %e, "Error Log of the abandoned job not written");
            return;
        }
    };
    log_error(log, &mut ctx, method, &abandoned_error()).await;
    if let Err(e) = ctx.db.commit_and_chain().await {
        tracing::error!(%method, error = %e, "Error Log commit of the abandoned job failed");
    }
    jobs_bridge::run_after_commit(state, &mut ctx).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retry_and_timeout_classification() {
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
        let busy = FrappeError::new(ExcType::ServiceUnavailableError, "x");
        assert!(is_retryable(&retry_if_busy(busy)));
        assert!(
            job_timeout(300)
                .message
                .contains("Task exceeded maximum timeout value (300 seconds)")
        );
    }
}
