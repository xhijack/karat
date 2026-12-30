//! Router, API v1 and v2, method registry, static, upload.
//!
//! M1 (stage S1): the full request cycle of `frappe/app.py:application` ([`pipeline`]), site resolution, `form_dict`,
//! the method registry with argument binding, the response envelope and v1/v2 error bodies, a transaction per request,
//! the mounting points for the session ([`SessionLayer`]) and web pages ([`Registry::web`]).
//!
//! M2 (stage S1): the bridges between crates [`bridge`] ([`PermBridge`], [`AuthEvents`], [`MethodCaller`]) and the REST
//! endpoint slots ([`Registry::api_endpoint`], [`Endpoint`]).
//!
//! M2 (stage S11): the werkzeug router for `/api` ([`api::route`]), v2 RPC ([`api::rpc_v2`]), `frappe.call` on the
//! registry ([`api::Dispatcher`] as [`MethodCaller`]), pydantic unions ([`ParamType::Union`], [`Atom`]).
//!
//! Composition (contract between stages): a feature crate exports `pub fn register(reg: &mut Registry)` and, if it
//! has routes outside the Frappe cycle (static assets, socket.io), `pub fn routes() -> Router<AppState>`.
//! `karat-cli` calls all of them and then [`app`].

pub mod after_commit;
pub mod after_commit_cache;
pub mod after_commit_jobs;
pub mod api;
pub mod assets;
pub mod brand;
pub mod bridge;
pub mod builtin;
pub mod cors;
pub mod files;
pub mod form;
pub mod gunicorn;
mod intake;
pub mod jobs_bridge;
pub mod log_barrier;
pub mod multipart;
pub mod nginx;
pub mod pipeline;
pub mod pymodule;
mod quota;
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

pub use assets::{AssetBody, AssetSource, AssetStat};
pub use bridge::{
    ApiArgs, ApiHandler, AuthEvents, AuthLog, Endpoint, GateState, MethodCaller, MigrationGate,
    PermBridge, call_method, gate_state, site_gate,
};
pub use pipeline::{RequestBody, request_body};
pub use registry::{
    ApiGate, Args, Atom, MethodHandler, MethodResult, MethodSet, MethodSpec, Param, ParamType,
    Registry, RegistryError, WebHandler, WebMatch,
};
pub use session::SessionLayer;
pub use state::{AppConfig, AppState, ServerPaths, Timeouts, layered_apps};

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

/// The complete router: the nginx layer ([`nginx::front`]: `/assets`, rewrites, public site files, security headers),
/// additional routes of feature crates, then all other requests to [`pipeline::handle`].
pub fn app(state: AppState, extra: Vec<Router<AppState>>) -> Router {
    let mut router: Router<AppState> = Router::new();
    for r in extra {
        router = router.merge(r);
    }
    router
        .fallback(pipeline::handle)
        // G15: an explicit limit for the axum extractors; the pipeline enforces `max_file_size` per site itself.
        .layer(DefaultBodyLimit::max(pipeline::DEFAULT_MAX_CONTENT_LENGTH))
        .layer(middleware::from_fn_with_state(state.clone(), nginx::front))
        .layer(middleware::from_fn(nginx::security_headers))
        .layer(middleware::from_fn(trace_request))
        .with_state(state)
}

/// NFR-4: one span per request. `site` is filled in by the layer that resolves the site (the nginx layer, the route
/// `/socket.io`, the pipeline), `user` by the pipeline after authentication, `queries` from the
/// [`karat_db::QueryCounter`] installed here (all queries of the request, including those outside the request
/// transaction).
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

/// Work after the response (upstream's `request.after_response`, e.g. `Session.update`) in its own task with its own
/// NFR-4 span (`after_response`: site, user, number of queries, duration). The response has already been sent, so these
/// queries cannot go into the request span.
pub fn spawn_after_response(site: &str, user: &str, task: karat_core::BoxFuture<'static, ()>) {
    let span = tracing::info_span!(
        "after_response",
        site = %site,
        user = %user,
        queries = 0u64,
        duration_ms = Empty,
    );
    let counter = karat_db::QueryCounter::new();
    // Awaited by `serve` before the process stops (NFR-3, RF2-4).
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

/// Serve `router` on all `listeners` until `shutdown` completes, then wait for the running requests
/// (NFR-3). The default header read timeout is [`Timeouts`] (`client_header_timeout` of the oracle's nginx).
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

/// [`serve`] with its own header read timeout (tests).
///
/// Replacement of `axum::serve` (SEC-5): axum creates the `hyper_util` `Builder` without a `Timer`, so hyper's default
/// `header_read_timeout` is never active and a client that sends headers piece by piece holds the connection without a
/// limit. In the oracle nginx closes such a connection after 60 seconds without a response. Here every HTTP/1.1
/// connection (the axum HTTP features in use: http1 and websocket upgrade) is served by `hyper` with `TokioTimer` and
/// `header_read_timeout`; hyper also starts that timer while waiting for the next request on a keep-alive connection
/// (DEV-17). The body and response limits are in [`pipeline`].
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
    // Request cycles whose client has already gone and after-response work (`Session.update`) are still completed,
    // like gunicorn's graceful shutdown (RF2-4).
    if !tasks::drain(tasks::DRAIN_TIMEOUT).await {
        tracing::warn!(
            pending = tasks::pending(),
            "request/after-response tasks not finished after the shutdown deadline"
        );
    }
    Ok(())
}

/// Accept connections until the stop signal, then wait for all connections to finish (graceful shutdown like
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
                    // Like `axum::serve`: e.g. EMFILE; pause so that it does not spin at full speed.
                    tracing::error!(error = %e, "accept failed");
                    tokio::time::sleep(Duration::from_secs(1)).await;
                }
            },
        }
    }
    drop(listener);
    while conns.join_next().await.is_some() {}
}

/// Completes when the stop signal is sent (or its sender is gone). The `watch::Ref` guard is released inside, so that
/// the caller's future stays `Send`.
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

/// One HTTP/1.1 connection with `ConnectInfo<SocketAddr>` (read by the pipeline for `request_ip`) and websocket
/// upgrade (`/socket.io`).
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
                    tracing::debug!(error = %e, %remote, "connection ended with an error");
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
