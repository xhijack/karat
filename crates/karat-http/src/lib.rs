//! Router, API v1 dan v2, method registry, static, upload.
//!
//! M1 (tahap S1): siklus request lengkap `frappe/app.py:application` ([`pipeline`]), resolusi site, `form_dict`,
//! method registry dengan pengikatan argumen, amplop respons dan body error v1/v2, transaksi per request, titik
//! pasang sesi ([`SessionLayer`]) dan halaman web ([`Registry::web`]).
//!
//! M2 (tahap S1): jembatan antar crate [`bridge`] ([`PermBridge`], [`AuthEvents`], [`MethodCaller`]) dan slot
//! endpoint REST ([`Registry::api_endpoint`], [`Endpoint`]).
//!
//! M2 (tahap S11): router werkzeug `/api` ([`api::route`]), v2 RPC ([`api::rpc_v2`]), `frappe.call` atas registry
//! ([`api::Dispatcher`] sebagai [`MethodCaller`]), union pydantic ([`ParamType::Union`], [`Atom`]).
//!
//! Komposisi (kontrak antar-tahap): crate fitur mengekspor `pub fn register(reg: &mut Registry)` dan, bila
//! punya route di luar siklus Frappe (aset statis, socket.io), `pub fn routes() -> Router<AppState>`.
//! `karat-cli` memanggil semuanya lalu [`app`].

pub mod after_commit;
pub mod after_commit_cache;
pub mod after_commit_jobs;
pub mod api;
pub mod bridge;
pub mod builtin;
pub mod cors;
pub mod files;
pub mod form;
pub mod gunicorn;
pub mod jobs_bridge;
pub mod log_barrier;
pub mod multipart;
pub mod nginx;
pub mod pipeline;
pub mod pymodule;
pub mod rate_limit;
pub mod rate_limiter;
pub mod registry;
pub mod response;
pub mod session;
pub mod site;
pub mod state;
pub mod static_files;
pub mod tasks;
pub mod werkzeug;

pub use bridge::{
    ApiArgs, ApiHandler, AuthEvents, AuthLog, Endpoint, MethodCaller, PermBridge, call_method,
};
pub use pipeline::{RequestBody, request_body};
pub use registry::{
    Args, Atom, MethodHandler, MethodResult, MethodSet, MethodSpec, Param, ParamType, Registry,
    RegistryError, WebHandler, WebMatch,
};
pub use session::SessionLayer;
pub use state::{AppConfig, AppState, ServerPaths, Timeouts};

use axum::{
    Router,
    body::Body,
    extract::{ConnectInfo, DefaultBodyLimit, Request},
    middleware::{self, Next},
    response::Response,
};
use hyper_util::rt::{TokioIo, TokioTimer};
use std::net::SocketAddr;
use std::time::{Duration, Instant};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;
use tokio::task::JoinSet;
use tower::ServiceExt;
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

/// NFR-4: satu span per request. `site` diisi lapisan yang menyelesaikan site (lapisan nginx, route
/// `/socket.io`, pipeline), `user` oleh pipeline setelah autentikasi, `queries` dari [`karat_db::QueryCounter`]
/// yang dipasang di sini (semua query request, termasuk yang di luar transaksi request).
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
    let counter = karat_db::QueryCounter::new();
    let started = Instant::now();
    let res = counter
        .clone()
        .scope(next.run(req))
        .instrument(span.clone())
        .await;
    let elapsed = started.elapsed();
    span.record("queries", counter.get());
    span.record("status", res.status().as_u16());
    span.record("duration_ms", elapsed.as_secs_f64() * 1000.0);
    tracing::info!(parent: &span, "request");
    res
}

/// Pekerjaan setelah respons (`request.after_response` upstream, mis. `Session.update`) di task sendiri dengan
/// span NFR-4 sendiri (`after_response`: site, user, jumlah query, durasi). Respons sudah terkirim, jadi query
/// ini tidak bisa masuk span request.
pub fn spawn_after_response(site: &str, user: &str, task: karat_core::BoxFuture<'static, ()>) {
    let span = tracing::info_span!(
        "after_response",
        site = %site,
        user = %user,
        queries = 0u64,
        duration_ms = Empty,
    );
    let counter = karat_db::QueryCounter::new();
    // Ditunggu `serve` sebelum proses berhenti (NFR-3, RF2-4).
    tasks::spawn(
        async move {
            let started = Instant::now();
            counter.clone().scope(task).await;
            let span = tracing::Span::current();
            span.record("queries", counter.get());
            span.record("duration_ms", started.elapsed().as_secs_f64() * 1000.0);
            tracing::info!("after_response");
        }
        .instrument(span),
    );
}

/// Layani `router` di semua `listeners` sampai `shutdown` selesai, lalu tunggu request yang sedang berjalan
/// (NFR-3). Batas waktu baca header bawaan [`Timeouts`] (nginx oracle `client_header_timeout`).
pub async fn serve<F>(
    listeners: Vec<TcpListener>,
    router: Router,
    shutdown: F,
) -> std::io::Result<()>
where
    F: std::future::Future<Output = ()> + Send + 'static,
{
    serve_with(listeners, router, Timeouts::default().header_read, shutdown).await
}

/// [`serve`] dengan batas waktu baca header sendiri (uji).
///
/// Pengganti `axum::serve` (SEC-5): axum membuat `hyper_util` `Builder` tanpa `Timer`, sehingga
/// `header_read_timeout` bawaan hyper tidak pernah aktif dan klien yang mengirim header sepotong-sepotong menahan
/// koneksi tanpa batas. Di oracle nginx menutup koneksi itu setelah 60 detik tanpa respons. Di sini setiap
/// koneksi HTTP/1.1 (fitur HTTP axum yang dipakai: http1 dan upgrade websocket) dilayani `hyper` dengan
/// `TokioTimer` dan `header_read_timeout`; hyper memulai timer itu juga saat menunggu request berikutnya di
/// koneksi keep-alive (DEV-17). Batas body dan respons ada di [`pipeline`].
pub async fn serve_with<F>(
    listeners: Vec<TcpListener>,
    router: Router,
    header_read_timeout: Duration,
    shutdown: F,
) -> std::io::Result<()>
where
    F: std::future::Future<Output = ()> + Send + 'static,
{
    let (tx, rx) = watch::channel(false);
    let mut tasks = Vec::new();
    for listener in listeners {
        tasks.push(tokio::spawn(accept_loop(
            listener,
            router.clone(),
            header_read_timeout,
            rx.clone(),
        )));
    }
    shutdown.await;
    let _ = tx.send(true);
    for t in tasks {
        if let Err(e) = t.await {
            return Err(std::io::Error::other(e));
        }
    }
    // Siklus request yang klien-nya sudah pergi dan pekerjaan after-response (`Session.update`) tetap diselesaikan,
    // seperti graceful shutdown gunicorn (RF2-4).
    if !tasks::drain(tasks::DRAIN_TIMEOUT).await {
        tracing::warn!(
            pending = tasks::pending(),
            "task request/after-response belum selesai setelah batas waktu shutdown"
        );
    }
    Ok(())
}

/// Terima koneksi sampai sinyal berhenti, lalu tunggu semua koneksi selesai (graceful shutdown seperti
/// `axum::serve`).
async fn accept_loop(
    listener: TcpListener,
    router: Router,
    header_read_timeout: Duration,
    stop: watch::Receiver<bool>,
) {
    let mut conns = JoinSet::new();
    let mut stop_wait = stop.clone();
    loop {
        tokio::select! {
            () = stopped(&mut stop_wait) => break,
            Some(_) = conns.join_next(), if !conns.is_empty() => {}
            accepted = listener.accept() => match accepted {
                Ok((stream, remote)) => {
                    conns.spawn(serve_connection(
                        stream,
                        remote,
                        router.clone(),
                        header_read_timeout,
                        stop.clone(),
                    ));
                }
                Err(e) if is_connection_error(&e) => {}
                Err(e) => {
                    // Seperti `axum::serve`: mis. EMFILE; beri jeda supaya tidak berputar penuh.
                    tracing::error!(error = %e, "accept gagal");
                    tokio::time::sleep(Duration::from_secs(1)).await;
                }
            },
        }
    }
    drop(listener);
    while conns.join_next().await.is_some() {}
}

/// Selesai saat sinyal berhenti dikirim (atau pengirimnya hilang). Guard `watch::Ref` dilepas di dalam, supaya
/// future pemanggil tetap `Send`.
async fn stopped(rx: &mut watch::Receiver<bool>) {
    let _ = rx.wait_for(|s| *s).await.map(|_| ());
}

fn is_connection_error(e: &std::io::Error) -> bool {
    matches!(
        e.kind(),
        std::io::ErrorKind::ConnectionRefused
            | std::io::ErrorKind::ConnectionAborted
            | std::io::ErrorKind::ConnectionReset
    )
}

/// Satu koneksi HTTP/1.1 dengan `ConnectInfo<SocketAddr>` (dibaca pipeline untuk `request_ip`) dan upgrade
/// websocket (`/socket.io`).
async fn serve_connection(
    stream: TcpStream,
    remote: SocketAddr,
    router: Router,
    header_read_timeout: Duration,
    mut stop: watch::Receiver<bool>,
) {
    let svc = hyper::service::service_fn(move |mut req: hyper::Request<hyper::body::Incoming>| {
        req.extensions_mut().insert(ConnectInfo(remote));
        router.clone().oneshot(req.map(Body::new))
    });
    let mut builder = hyper::server::conn::http1::Builder::new();
    builder
        .timer(TokioTimer::new())
        .header_read_timeout(header_read_timeout);
    let conn = builder
        .serve_connection(TokioIo::new(stream), svc)
        .with_upgrades();
    tokio::pin!(conn);
    let mut stopping = false;
    loop {
        tokio::select! {
            res = conn.as_mut() => {
                if let Err(e) = res {
                    tracing::debug!(error = %e, %remote, "koneksi berakhir dengan error");
                }
                break;
            }
            () = stopped(&mut stop), if !stopping => {
                stopping = true;
                conn.as_mut().graceful_shutdown();
            }
        }
    }
}
