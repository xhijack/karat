//! `frappe.log_error(title)` inside an `except` for crates below `karat-doc`, where the Error Log writer lives.
//! `karat_doc::controller::ControllerRegistry::builtin` registers the writer.

use karat_core::{BoxFuture, Ctx, FrappeError, FrappeResult};
use std::sync::OnceLock;

/// `log_error(ctx, title, caught error)`.
pub type LogErrorFn =
    for<'a> fn(&'a mut Ctx, &'a str, &'a FrappeError) -> BoxFuture<'a, FrappeResult<()>>;

/// `precheck(ctx)`.
pub type PrecheckFn = for<'a> fn(&'a mut Ctx) -> BoxFuture<'a, FrappeResult<()>>;

static LOG_ERROR: OnceLock<(LogErrorFn, PrecheckFn)> = OnceLock::new();

/// Once per process; later calls are ignored.
pub fn register(log_error: LogErrorFn, precheck: PrecheckFn) {
    let _ = LOG_ERROR.set((log_error, precheck));
}

/// `frappe.log_error(title)`. Without a registered writer the error only goes to the process log.
pub async fn log_error(ctx: &mut Ctx, title: &str, err: &FrappeError) -> FrappeResult<()> {
    match LOG_ERROR.get() {
        Some((f, _)) => f(ctx, title, err).await,
        None => {
            tracing::error!(error = %err, "{title}");
            Ok(())
        }
    }
}

/// The D-4 that [`log_error`] would answer, without writing. For paths that call it after an intermediate commit (ADR
/// 0003, the K-M5-70 extension).
pub async fn precheck(ctx: &mut Ctx) -> FrappeResult<()> {
    match LOG_ERROR.get() {
        Some((_, f)) => f(ctx).await,
        None => Ok(()),
    }
}
