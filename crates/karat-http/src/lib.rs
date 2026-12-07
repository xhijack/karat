//! Router, API v1 dan v2, method registry, static, upload.
//!
//! M1 (tahap S1): siklus request lengkap `frappe/app.py:application` ([`pipeline`]), resolusi site, `form_dict`,
//! method registry dengan pengikatan argumen, amplop respons dan body error v1/v2, transaksi per request, titik
//! pasang sesi ([`SessionLayer`]) dan halaman web ([`Registry::web`]).
//!
//! Komposisi (kontrak antar-tahap): crate fitur mengekspor `pub fn register(reg: &mut Registry)` dan, bila
//! punya route di luar siklus Frappe (aset statis, socket.io), `pub fn routes() -> Router<AppState>`.
//! `karat-cli` memanggil semuanya lalu [`app`].

pub mod builtin;
pub mod form;
pub mod nginx;
pub mod pipeline;
pub mod pymodule;
pub mod registry;
pub mod response;
pub mod session;
pub mod site;
pub mod state;
pub mod static_files;
pub mod werkzeug;

pub use registry::{
    Args, MethodHandler, MethodResult, MethodSet, MethodSpec, Param, ParamType, Registry,
    RegistryError, WebHandler, WebMatch,
};
pub use session::{GuestSession, SessionLayer};
pub use state::{AppConfig, AppState, ServerPaths};

use axum::{
    Router,
    extract::{DefaultBodyLimit, Request},
    middleware::{self, Next},
    response::Response,
};
use std::net::SocketAddr;
use std::time::Instant;
use tracing::{Instrument, field::Empty};

/// Router lengkap: lapisan nginx ([`nginx::front`]: `/assets`, rewrite, file publik site, header keamanan),
/// route tambahan crate fitur, lalu semua request lain ke [`pipeline::handle`].
pub fn app(state: AppState, extra: Vec<Router<AppState>>) -> Router {
    let mut router: Router<AppState> = Router::new();
    for r in extra {
        router = router.merge(r);
    }
    router
        .fallback(pipeline::handle)
        // G15: batas eksplisit untuk extractor axum; pipeline menegakkan `max_file_size` per site sendiri.
        .layer(DefaultBodyLimit::max(pipeline::DEFAULT_MAX_CONTENT_LENGTH))
        .layer(middleware::from_fn_with_state(state.clone(), nginx::front))
        .layer(middleware::from_fn(nginx::security_headers))
        .layer(middleware::from_fn(trace_request))
        .with_state(state)
}

/// NFR-4: satu span per request. `site`, `user`, dan `queries` diisi pipeline.
async fn trace_request(req: Request, next: Next) -> Response {
    let span = tracing::info_span!(
        "request",
        method = %req.method(),
        path = %req.uri().path(),
        site = Empty,
        user = Empty,
        queries = 0u64,
        status = Empty,
        duration_ms = Empty,
    );
    let started = Instant::now();
    let res = next.run(req).instrument(span.clone()).await;
    let elapsed = started.elapsed();
    span.record("status", res.status().as_u16());
    span.record("duration_ms", elapsed.as_secs_f64() * 1000.0);
    tracing::info!(parent: &span, "request");
    res
}

/// Layani `router` di semua `listeners` sampai `shutdown` selesai, lalu tunggu request yang sedang berjalan
/// (NFR-3).
pub async fn serve<F>(
    listeners: Vec<tokio::net::TcpListener>,
    router: Router,
    shutdown: F,
) -> std::io::Result<()>
where
    F: std::future::Future<Output = ()> + Send + 'static,
{
    let (tx, rx) = tokio::sync::watch::channel(false);
    let mut tasks = Vec::new();
    for listener in listeners {
        let mut rx = rx.clone();
        let svc = router
            .clone()
            .into_make_service_with_connect_info::<SocketAddr>();
        tasks.push(tokio::spawn(async move {
            axum::serve(listener, svc)
                .with_graceful_shutdown(async move {
                    let _ = rx.wait_for(|stop| *stop).await;
                })
                .await
        }));
    }
    shutdown.await;
    let _ = tx.send(true);
    for t in tasks {
        match t.await {
            Ok(res) => res?,
            Err(e) => return Err(std::io::Error::other(e)),
        }
    }
    Ok(())
}
