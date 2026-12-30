//! One request, in the exact order of `frappe/app.py:application`:
//!
//! 1. `init_request`: site resolution (Werkzeug 404 HTML if unknown), config, `is_ajax`, maintenance
//!    mode, body limit, `make_form_dict`, then (except OPTIONS) `HTTPRequest` through [`SessionLayer::resume`].
//! 2. `validate_auth`.
//! 3. Dispatch: OPTIONS -> empty; `form_dict.cmd` -> old RPC; `/api/` -> `api.handle`; `/backups`,
//!    `/.well-known/` -> D-4; `/private/files/` -> `download_private_file` ([`crate::files`]); GET/HEAD/POST ->
//!    web page; otherwise `NotFound`.
//! 4. Exception: `handle_exception` (JSON or HTML), then rollback. A Werkzeug `HTTPException` (NotFound) is answered
//!    with the Werkzeug page.
//! 5. Success: `sync_database` (commit for POST/PUT/DELETE/PATCH or `flags.commit`, otherwise rollback),
//!    then `SessionLayer::finish` is scheduled after the response.
//! 6. `process_response`: default Cache-Control, `WWW-Authenticate`, custom headers, cookies, then the CORS headers
//!    ([`crate::cors::set_cors_headers`]).
//!
//! [`SessionLayer::resume`]: crate::session::SessionLayer::resume

use crate::api::route::{self, Matched};
use crate::bridge::{ApiArgs, Endpoint, GateState};
use crate::form::{
    self, FormError, FormNoneKey, ParsedForm, RequestFiles, make_form_dict_with_files,
};
use crate::gunicorn;
use crate::intake::{BodyBudget, BodyError, INTAKE, Received};
use crate::pymodule::{self, Lookup};
use crate::quota::Quota;
use crate::registry::{MethodSpec, RegistryError, WebHandler};
use crate::response::{
    self, PageRequest, ResponseType, build_json, process_response, report_error, respond_as_json,
};
use crate::site::{is_valid_site_name, resolve_site_name};
use crate::state::AppState;
use crate::werkzeug;
use axum::body::{Body, Bytes};
use axum::extract::{ConnectInfo, Request, State};
use axum::http::StatusCode;
use axum::response::Response;
use karat_core::busy::in_place;
use karat_core::limits::{
    JSON_VALUES_IN_FLIGHT, MULTIPART_BODY_COPIES, PLAIN_JSON_VALUES, TEXT_BODY_COPIES,
};
use karat_core::{Ctx, ExcType, FrappeError, FrappeResult, MsgPrint, RequestHead, Site};
use serde_json::Value as Json;
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::sync::SemaphorePermit;
use tokio::time::Instant;
use tracing::Instrument;

/// `auth.py:UNSAFE_HTTP_METHODS`.
pub const UNSAFE_HTTP_METHODS: [&str; 4] = ["POST", "PUT", "DELETE", "PATCH"];

/// The default body limit (`request.max_content_length = cint(conf.max_file_size) or 25 * 1024 * 1024`, G15).
pub const DEFAULT_MAX_CONTENT_LENGTH: usize = 25 * 1024 * 1024;

/// The result of a successful dispatch.
enum Outcome {
    /// `build_response("json")`.
    Json,
    /// A finished response (OPTIONS, web page).
    Raw(Response),
}

/// A dispatch failure.
enum Failure {
    /// Exception Frappe: `handle_exception`.
    Frappe(FrappeError),
    /// `werkzeug.exceptions.HTTPException`: `e.get_response(environ)`.
    Http(Response),
}

impl From<FormError> for Failure {
    fn from(e: FormError) -> Self {
        match e {
            FormError::Frappe(e) => e.into(),
            FormError::TooLarge => Failure::Http(werkzeug::too_large()),
        }
    }
}

impl From<FrappeError> for Failure {
    fn from(e: FrappeError) -> Self {
        Failure::Frappe(e)
    }
}

/// Axum handler for all requests that no other route catches.
///
/// The request cycle runs in its own task (RF2-2): upstream is a WSGI application (`app.py:application` under gunicorn)
/// that always completes a request, including `sync_database` (commit), even if the client has closed the connection.
/// If hyper drops the future of this handler because the client left, the task keeps running until it is done. After
/// the body has been received, a response that is not ready within `proxy_read_timeout` is answered with the nginx 504
/// page (`frappe.conf`), while the task still completes the request like a gunicorn `gthread` worker (SEC-5).
pub async fn handle(State(state): State<AppState>, req: Request) -> Response {
    // O5 (K-M5-58): the marker request of the difftest harness waits for the other registered tasks and the
    // invalidation bus, then writes the marker line, before its own cycle is registered (only with the env
    // `KARAT_LOG_BARRIER=1`).
    if let Some(id) = crate::log_barrier::requested(req.headers()) {
        crate::log_barrier::mark(&id, &state.sites).await;
    }
    let span = tracing::Span::current();
    // A new task does not inherit task-locals: the query counter of the request span (NFR-4) is installed again.
    let counter = karat_db::QueryCounter::current().unwrap_or_default();
    let proxy_read = state.timeouts.proxy_read;
    let (body_read_tx, body_read_rx) = tokio::sync::oneshot::channel();
    // Registered in `tasks`: shutdown waits until this cycle is done even if the client has gone (NFR-3, RF2-4).
    let mut task = crate::tasks::spawn(
        counter
            .scope(karat_core::html::per_request(cycle(
                state,
                req,
                body_read_tx,
            )))
            .instrument(span),
    );
    let finished = |joined: Result<Response, tokio::task::JoinError>| match joined {
        Ok(res) => res,
        Err(e) => {
            // Counterpart of an exception that escapes from the WSGI app: the gunicorn 500 page.
            tracing::error!(error = %e, "request task failed");
            gunicorn::internal_error()
        }
    };
    // `proxy_read_timeout` counts from when nginx has received the whole body (it is sent complete to gunicorn).
    tokio::select! {
        joined = &mut task => return finished(joined),
        _ = body_read_rx => {}
    }
    match tokio::time::timeout(proxy_read, &mut task).await {
        Ok(joined) => finished(joined),
        Err(_) => {
            tracing::warn!(
                timeout_s = proxy_read.as_secs(),
                "response exceeded proxy_read_timeout, answered 504; the request keeps running"
            );
            crate::nginx::error_page(StatusCode::GATEWAY_TIMEOUT)
        }
    }
}

/// One `application` cycle: site, `run`, `sync_database`, response. `body_read` is sent once the request body
/// has been read, or is dropped unsent if the request stops earlier.
async fn cycle(
    state: AppState,
    req: Request,
    body_read: tokio::sync::oneshot::Sender<()>,
) -> Response {
    let remote = req
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|c| c.0.ip());
    let (parts, body) = req.into_parts();
    let authority = parts.uri.authority().map(|a| a.as_str().to_owned());
    let mut head = RequestHead::new(
        parts.method.as_str(),
        parts.uri.path(),
        parts.uri.query(),
        parts.headers,
        remote,
    );
    head.path = wsgi_path(&head.path);
    let span = tracing::Span::current();

    // init_request: site.
    let site_name = resolve_site_name(&head, authority.as_deref(), &state.server_name);
    span.record("site", site_name.as_str());
    if !is_valid_site_name(&site_name) || !state.sites.exists(&site_name) {
        // `IncorrectSitePath` (a subclass of NotFound). An illegal name ends in a gunicorn 500 upstream (a bug);
        // Karat answers the same 404 (DEV-6).
        return site_not_found(&state, &site_name);
    }
    let site = match state.sites.get(&site_name).await {
        Ok(site) => site,
        Err(e) => {
            tracing::error!(error = %e, site = %site_name, "failed to load the site");
            return finish_plain(werkzeug::internal_error());
        }
    };
    // There is no request transaction yet: a cold cache is read through its own connection, which is released right
    // away (RF2-1).
    let system_settings = match karat_db::singles::get_detached(&site, "System Settings").await {
        Ok(s) => s,
        Err(e) => {
            tracing::error!(error = %e, site = %site_name, "failed to read System Settings");
            return finish_plain(werkzeug::internal_error());
        }
    };
    let mut ctx = Ctx::new(site.clone(), head, state.clock.clone(), system_settings);
    ctx.ext.insert(state.paths.clone());
    crate::bridge::install(&state.registry, &mut ctx);
    crate::api::Dispatcher::install(&state, &mut ctx);

    // Review finding G1 A-5: a panic anywhere in the cycle (handler, `handle_exception`, `sync_database`) is answered
    // like an exception that escapes from `application` (gunicorn 500), but after a full rollback including the
    // `after_rollback` items (`AfterRollback::Fs`, M4-D9; DEV-40: Karat always rolls back before the response). Without
    // this, unwinding drops the `Ctx` with its queue: sqlx rolls the transaction back, but uploaded files stay on disk.
    // Upstream: any exception ends in `frappe.db.rollback()`, which runs `after_rollback` (`frappe/app.py:application`,
    // `frappe/database/database.py:Database.rollback`).
    let caught = CatchUnwind::new(respond(
        &state, &mut ctx, &site, &site_name, body, body_read,
    ))
    .await;
    match caught {
        Ok(res) => {
            // Freeing hundreds of thousands of rows is long work too.
            in_place(response::has_many_rows(&ctx.response), || drop(ctx));
            res
        }
        Err(panic) => {
            tracing::error!(
                panic = %panic_message(panic.as_ref()),
                path = %ctx.request.path,
                "panic in the request cycle; rollback, then 500"
            );
            rollback(&state, &mut ctx).await;
            gunicorn::internal_error()
        }
    }
}

/// `werkzeug/sansio/request.py:Request.__init__`: `self.path = "/" + path.lstrip("/")` on the `PATH_INFO` that is
/// already percent-decoded. Only the start of the path: `/api//method/x` is still 404.
fn wsgi_path(decoded: &str) -> String {
    format!("/{}", decoded.trim_start_matches('/'))
}

/// `futures::FutureExt::catch_unwind` without the dependency: a panic during `poll` of the inner future is returned as
/// `Err`.
struct CatchUnwind<F>(std::pin::Pin<Box<F>>);

impl<F: std::future::Future> CatchUnwind<F> {
    fn new(inner: F) -> Self {
        Self(Box::pin(inner))
    }
}

impl<F: std::future::Future> std::future::Future for CatchUnwind<F> {
    type Output = Result<F::Output, Box<dyn std::any::Any + Send>>;

    fn poll(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Self::Output> {
        let inner = self.0.as_mut();
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| inner.poll(cx))) {
            Ok(std::task::Poll::Pending) => std::task::Poll::Pending,
            Ok(std::task::Poll::Ready(v)) => std::task::Poll::Ready(Ok(v)),
            Err(panic) => std::task::Poll::Ready(Err(panic)),
        }
    }
}

/// The text of a panic payload (`&str` or `String`), for the log.
fn panic_message(panic: &(dyn std::any::Any + Send)) -> &str {
    panic
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| panic.downcast_ref::<String>().map(String::as_str))
        .unwrap_or("<non-text panic payload>")
}

/// The part of `cycle` after the `Ctx` is built: `run`, `sync_database` or `handle_exception` + rollback, then
/// `process_response`.
async fn respond(
    state: &AppState,
    ctx: &mut Ctx,
    site: &Site,
    site_name: &str,
    body: Body,
    body_read: tokio::sync::oneshot::Sender<()>,
) -> Response {
    let span = tracing::Span::current();
    let mut result = run(state, ctx, body, body_read).await;
    if let Err(Failure::Frappe(err)) = &mut result {
        // Messages can hold the client's whole input, and are copied to the response, the Error Log, and the process
        // log.
        karat_core::messages::clip(&mut err.message);
    }
    // NFR-4: the user after authentication (also for the exit path when the commit below fails).
    span.record("user", ctx.user.as_str());
    let (mut res, after) = match result {
        Ok(outcome) => match sync_database(state, ctx).await {
            Ok(after) => {
                let res = match outcome {
                    Outcome::Json => build_json(ctx),
                    Outcome::Raw(r) => r,
                };
                (res, after)
            }
            Err(e) => {
                // Upstream: an exception in the `else` block escapes to gunicorn as a plain 500.
                tracing::error!(error = %e, "commit/rollback at the end of the request failed");
                return gunicorn::internal_error();
            }
        },
        Err(Failure::Http(res)) => {
            rollback(state, ctx).await;
            (res, None)
        }
        // `form_dict` with the key `None` (a multipart part without `name`): `handle_exception` → `log_error_snapshot`
        // (status >= 500) → `SiteContextFilter.filter` → `sanitized_dict` raises `TypeError` again from the
        // `except` block, so the exception escapes to gunicorn like the `uncaught` branch.
        Err(Failure::Frappe(err))
            if err.uncaught
                || (ctx.ext.get::<FormNoneKey>().is_some() && err.http_status_code() >= 500) =>
        {
            // `handle_exception` itself fails (`report_error`): the exception escapes from `application` before
            // `db.rollback`, `log_request`, and `process_response`; gunicorn answers without a Frappe response.
            tracing::error!(exc_type = err.exc.name(), error = %err, path = %ctx.request.path, "exception escaped to the server");
            rollback(state, ctx).await;
            return gunicorn::internal_error();
        }
        Err(Failure::Frappe(err)) => match handle_exception(state, ctx, err).await {
            Ok(res) => {
                rollback(state, ctx).await;
                (res, None)
            }
            Err(e) => {
                // An exception inside `handle_exception` (e.g. rendering `ErrorPage` fails, 429 without a rate
                // limiter): escapes from `application` as above.
                tracing::error!(exc_type = e.exc.name(), error = %e, path = %ctx.request.path, "exception escaped to the server");
                rollback(state, ctx).await;
                return gunicorn::internal_error();
            }
        },
    };

    let oauth = oauth_resource_metadata(site, res.status()).await;
    let now = state.clock.now_utc();
    process_response(Some(ctx), &mut res, oauth, now);
    // `DEFAULT_AFTER_RESPONSE_CALLBACKS`: `frappe.rate_limiter.update` (`conf.rate_limit`, M5 S8). Upstream runs it
    // after the response is sent and only logs its errors; Karat runs it before the response is returned (one
    // `INCRBY`, only if a limiter is installed) with the same duration as the header (`record_request_end` once).
    if let Some(limiter) = ctx.ext.get::<crate::rate_limiter::RateLimiter>()
        && let Err(e) = limiter.update(&ctx.site.cache, now).await
    {
        tracing::error!(error = %e, "rate_limiter.update failed");
    }
    // `process_response` -> `set_cors_headers` (S-HTTP-13, CORS is ported, S14).
    crate::cors::set_cors_headers(ctx, &mut res);
    // The `X-Accel-Redirect` of `send_private_file` is served by the nginx layer after the Frappe response is complete
    // (M4 S11). Only responses with the marker touch the site path (other hot paths do not allocate).
    let res = if res
        .extensions()
        .get::<crate::files::AccelRedirect>()
        .is_some()
    {
        crate::files::accel_redirect(
            &state.sites.sites_path().join(site_name),
            &ctx.request.method,
            &ctx.request.headers,
            res,
        )
        .await
    } else {
        res
    };
    if let Some(task) = after {
        crate::spawn_after_response(site_name, &ctx.user, task);
    }
    res
}

fn finish_plain(mut res: Response) -> Response {
    process_response(None, &mut res, false, time::OffsetDateTime::UNIX_EPOCH);
    res
}

/// Werkzeug 404 for an unknown site. If `developer_mode` is set in the common config, the list of sites is added
/// (`config.py:get_site_config`).
fn site_not_found(state: &AppState, site: &str) -> Response {
    let mut desc = format!("{site} does not exist.");
    if state
        .sites
        .common_config()
        .is_ok_and(|c| c.truthy("developer_mode"))
    {
        let sites = list_sites(state.sites.sites_path());
        desc.push_str("\n\nSites on this bench:\n");
        desc.push_str(
            &sites
                .iter()
                .map(|s| format!("* {s}"))
                .collect::<Vec<_>>()
                .join("\n"),
        );
    }
    finish_plain(werkzeug::not_found(&desc))
}

/// `frappe.utils.get_sites()`: directories (not symlinks) that have a `site_config.json`, sorted.
fn list_sites(sites_path: &std::path::Path) -> Vec<String> {
    let Ok(rd) = std::fs::read_dir(sites_path) else {
        return Vec::new();
    };
    let mut out: Vec<String> = rd
        .filter_map(Result::ok)
        .filter(|e| {
            let p = e.path();
            p.is_dir() && !p.is_symlink() && p.join("site_config.json").is_file()
        })
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    out.sort();
    out
}

/// `is_oauth_metadata_enabled("resource")`, only read for 401/403 responses. Called after the request transaction
/// is closed (commit/rollback), so a cold cache may be read through its own connection.
async fn oauth_resource_metadata(site: &Site, status: StatusCode) -> bool {
    if status != StatusCode::UNAUTHORIZED && status != StatusCode::FORBIDDEN {
        return false;
    }
    match karat_db::singles::get_detached(site, "OAuth Settings").await {
        Ok(doc) => doc.truthy("show_protected_resource_metadata"),
        Err(e) => {
            tracing::warn!(error = %e, "failed to read OAuth Settings");
            false
        }
    }
}

/// The `try` part of `application`: `init_request` after the site, `validate_auth`, dispatch.
async fn run(
    state: &AppState,
    ctx: &mut Ctx,
    body: Body,
    body_read: tokio::sync::oneshot::Sender<()>,
) -> Result<Outcome, Failure> {
    // conf.maintenance_mode (`app.py:init_request` 203-207) and the site gate.
    setup_maintenance(ctx).await?;

    // request.max_content_length, then make_form_dict.
    let limit = max_content_length(ctx);
    let declared = ctx
        .request
        .header("content-length")
        .and_then(|v| v.trim().parse::<usize>().ok());
    if declared.is_some_and(|n| n > limit) {
        return Err(Failure::Http(werkzeug::too_large()));
    }
    // `client_max_body_size 50m` of the oracle's nginx comes first: a chunked body that exceeds it is answered with the
    // nginx 413, even if `max_content_length` (System Settings `max_file_size` > 50) is larger (K-G3-8).
    // `Content-Length` > 50 MiB was already rejected by `nginx::front`.
    let nginx_first = limit > crate::nginx::CLIENT_MAX_BODY_SIZE;
    let read_limit = limit.min(crate::nginx::CLIENT_MAX_BODY_SIZE);
    let spool_dir = state.sites.sites_path();
    let received = INTAKE.receive(body, read_limit, state.timeouts.client_body, spool_dir);
    let received = match received.await {
        Ok(received) => received,
        Err(BodyError::Timeout) => {
            // nginx `client_body_timeout`: the request is ended (the oracle closes the connection without a response,
            // DEV-17).
            let mut res = crate::nginx::error_page(StatusCode::REQUEST_TIMEOUT);
            res.headers_mut().insert(
                axum::http::header::CONNECTION,
                axum::http::HeaderValue::from_static("close"),
            );
            return Err(Failure::Http(res));
        }
        Err(BodyError::TooLarge) if nginx_first => {
            return Err(Failure::Http(crate::nginx::too_large()));
        }
        Err(BodyError::TooLarge | BodyError::Read) => {
            return Err(Failure::Http(werkzeug::too_large()));
        }
        Err(BodyError::Full) => {
            tracing::error!("request body temporary files exceed the process limit, answered 503");
            let status = StatusCode::SERVICE_UNAVAILABLE;
            return Err(Failure::Http(crate::nginx::error_page(status)));
        }
        Err(BodyError::Io(e)) => return Err(spool_failed(e)),
    };
    let _ = body_read.send(());
    // Waiting for a turn counts towards `proxy_read_timeout`, like the gunicorn worker queue. After that the client has
    // already been answered with 504, so the cycle stops and its body is released.
    let deadline = Instant::now() + state.timeouts.proxy_read;
    // `request.form`/`request.files` (multipart FR-API-7, M4 S10): `RequestEntityTooLarge` (`max_form_parts`) escapes
    // from `init_request` as the Werkzeug 413 page.
    let parsed = read_form(ctx, received, deadline).await?;
    ctx.form_dict = parsed.form_dict;
    ctx.ext.insert(RequestFiles(parsed.files));
    if parsed.none_key {
        ctx.ext.insert(FormNoneKey);
    }

    let method = ctx.request.method.clone();
    if method != "OPTIONS" {
        state.session.resume(ctx).await?;
    }
    // frappe's `before_request` hooks (`hooks.py`, order: `recorder.record`, `monitor.start`, `rate_limiter.apply`,
    // `oauth2.set_cors_for_privileged_requests`).
    before_request(ctx).await?;
    state.session.validate_auth(ctx).await?;

    if method == "OPTIONS" {
        return Ok(Outcome::Raw(response::options_response()));
    }
    if let Some(cmd) = form_cmd(ctx) {
        handler_handle(state, ctx, &cmd).await?;
        return build_response(state, ctx).await;
    }
    let path = ctx.request.path.clone();
    if path.starts_with("/api/") {
        return api_handle(state, ctx, &path).await;
    }
    if path.starts_with("/backups") || path.starts_with(crate::files::PRIVATE_FILES_PREFIX) {
        // `utils/response.py:download_backup` (FR-CLI-9, M5 S22; `app.py:application` 136-137, `/backups` and
        // `/backupsx`) and `download_private_file` (FR-API-6, M4 S11) for all methods: the handlers
        // `WebMatch::Prefix("/backups")` from `karat_desk::backups` and `WebMatch::Prefix("/private/files/")` from
        // `karat_desk::file_read`. `Forbidden` (the marker `files::HttpException`) is answered like `HTTPException`
        // (`e.get_response`, then rollback).
        let Some(handler) = state.registry.web_handler(&path) else {
            return Err(FrappeError::internal(RegistryError::MissingWebRenderer).into());
        };
        let res = handler(ctx).await?;
        if res
            .extensions()
            .get::<crate::files::HttpException>()
            .is_some()
        {
            return Err(Failure::Http(res));
        }
        return Ok(Outcome::Raw(res));
    }
    if path == "/.well-known/security.txt" && method == "GET" {
        // Only served over https; Karat is always http.
        return Err(Failure::Http(werkzeug::not_found(
            werkzeug::NOT_FOUND_DESCRIPTION,
        )));
    }
    if path.starts_with("/.well-known/") && method == "GET" {
        // STUB S-HTTP-06.
        return Err(ctx.not_implemented(format!("route {path}")).into());
    }
    if matches!(method.as_str(), "GET" | "HEAD" | "POST") {
        // `website.serve.get_response()`: `AppState::new` rejects a registry without a `WebMatch::Any` renderer, so
        // there is always a handler.
        return match state.registry.web_handler(&path) {
            Some(handler) => web(handler, ctx).await,
            None => Err(FrappeError::internal(RegistryError::MissingWebRenderer).into()),
        };
    }
    Err(Failure::Http(werkzeug::not_found(
        werkzeug::NOT_FOUND_DESCRIPTION,
    )))
}

/// The config key `allow_reads_during_maintenance` (`app.py:init_request`).
pub const ALLOW_READS_DURING_MAINTENANCE: &str = "allow_reads_during_maintenance";

/// Marker in `ctx.ext`: the request was rejected because of [`GateState::Refused`] or [`GateState::InvalidApps`]. The
/// Error Log and the `message` page read the hooks of all installed apps, so neither can be used for this site.
struct SiteRefused;

fn refuse_site(ctx: &mut Ctx) -> FrappeError {
    ctx.ext.insert(SiteRefused);
    FrappeError::new(ExcType::SessionStopped, "Session Stopped")
}

/// Maintenance mode of `app.py:init_request` 203-207 (M5 S21, the M5 part of S-HTTP-05, FR-CLI-10):
///
/// ```python
/// if frappe.local.conf.maintenance_mode:
///     if frappe.local.conf.get("allow_reads_during_maintenance", True):
///         setup_read_only_mode()
///     else:
///         raise frappe.SessionStopped("Session Stopped")
/// ```
///
/// The v16 default (key absent) is read-only mode ([`setup_read_only_mode`]); a key that is present with a value falsy
/// in Python (`0`, `false`, `null`, `""`) answers `SessionStopped` 503. Called before the first query of `ctx.db`
/// (upstream: after `frappe.connect`, before `make_form_dict`). Also used by paths that build a request `Ctx` outside
/// this cycle (the Socket.IO identity lookup, counterpart of `frappe.realtime.get_user_info` over HTTP upstream).
/// `conf.read_from_replica` is still D-4 in [`before_request`] (S-HTTP-13), so `connect_replica()` is never reached.
///
/// The site gate ([`crate::bridge::MigrationGate`]) is checked first: a site that has an app installed that is not in
/// this binary is not served at all, whatever its config says (DEV-72), and a site that is not migrated yet is treated
/// like `maintenance_mode` 1 (FR-CLI-12). A gate that cannot be computed fails the request.
pub async fn setup_maintenance(ctx: &mut Ctx) -> FrappeResult<()> {
    let held = match crate::bridge::gate_state(ctx).await? {
        GateState::Open => false,
        GateState::Held => true,
        GateState::Refused { app } => {
            let site = &ctx.site.name;
            tracing::error!(
                site = %site,
                app = %app,
                "site not served: this installed app is not in the binary. Run a binary that contains it, or remove \
                 the app with `karat --site {site} remove-from-installed-apps {app}`"
            );
            return Err(refuse_site(ctx));
        }
        GateState::InvalidApps { reason } => {
            tracing::error!(
                site = %ctx.site.name,
                reason,
                "site not served: the `installed_apps` row in `tabDefaultValue` is unusable. Fix its value (a JSON \
                 list of app names that contains `frappe`), or restore a backup"
            );
            return Err(refuse_site(ctx));
        }
    };
    let conf = &ctx.site.config;
    if !held && !conf.truthy("maintenance_mode") {
        return Ok(());
    }
    // `conf.get(key, True)`: key absent = True; present = the Python truthiness of its value (`null` -> None, falsy).
    let allow_reads = !conf.0.contains_key(ALLOW_READS_DURING_MAINTENANCE)
        || conf.truthy(ALLOW_READS_DURING_MAINTENANCE);
    if !allow_reads {
        return Err(FrappeError::new(ExcType::SessionStopped, "Session Stopped"));
    }
    setup_read_only_mode(ctx);
    Ok(())
}

/// `app.py:setup_read_only_mode` 224-239 without a replica: `frappe.flags.read_only = True`, then
/// `frappe.db.begin(read_only=True)`. In Karat the `Tx` is put into read-only mode
/// ([`karat_core::tx::Tx::set_read_only`]): every next request transaction, including after a commit in the middle of
/// the request, is opened with `START TRANSACTION READ ONLY`, and writes are answered with `InReadOnlyMode` 503
/// (MariaDB 1792, `database.py:sql`). Other effects of `flags.read_only` are already in the crates that own them (the
/// session is not updated/deleted, `bootinfo.read_only`, `log_error` is deferred, `track_seen`, Notification
/// Log/Settings, `ErrorLog.onload`, the dashboard cache, `read_only_mode` in the web context). A job/after-commit `Ctx`
/// derived from `ctx` inherits this mode ([`inherit_read_only`]).
pub fn setup_read_only_mode(ctx: &mut Ctx) {
    ctx.flags.read_only = true;
    ctx.db.set_read_only(true);
}

/// Pass the read-only mode of `from` (maintenance, [`setup_read_only_mode`]) on to the derived `Ctx` `to`
/// (after-commit, in-process job). Upstream runs after-commit callbacks in the same process and connection as the
/// request, with `frappe.flags.read_only` still set and the next transaction read-only (`database.py:commit` ->
/// `begin()`), so DB writes in such a callback fail with `InReadOnlyMode` (logged by
/// `run_after_transaction_callbacks`). Karat's derived `Ctx` uses its own pool connection, so this mode must be copied
/// to keep that path from writing.
pub fn inherit_read_only(from: &Ctx, to: &mut Ctx) {
    if from.flags.read_only || from.db.is_read_only() {
        setup_read_only_mode(to);
    }
}

/// frappe's `before_request` hooks (`hooks.py:before_request`), run by `init_request` for all methods:
///
/// - `frappe.monitor.start` (`conf.monitor`: the transaction log `monitor.json.log` and the header
///   `X-Frappe-Request-Id`), `conf.enable_frappe_logger` (`app.py:log_request`, logger `frappe.web`), and
///   `conf.read_from_replica` (`setup_read_only_mode`, `frappe.read_only`: replica connection) are not ported yet; a
///   truthy value is answered with D-4 (S-HTTP-13, named cost exception U4b), because ignoring it means that headers,
///   logs, and read separation differ silently.
/// - `frappe.rate_limiter.apply` (`conf.rate_limit`: a request time quota per window in Redis,
///   `TooManyRequestsError` 429, headers `X-RateLimit-*`): [`crate::rate_limiter`] (M5 S8, FR-AUTH-7). A limiter that
///   was created is put in `ctx.ext` before `apply` rejects, like `frappe.local.rate_limiter`.
/// - `oauth2.set_cors_for_privileged_requests`: [`crate::cors`].
async fn before_request(ctx: &mut Ctx) -> FrappeResult<()> {
    if ctx.site.config.truthy("monitor") {
        // STUB S-HTTP-13: monitor, request logger, and replica are not ported yet.
        return Err(
            ctx.not_implemented("monitor (frappe.monitor: monitor.json.log, X-Frappe-Request-Id)")
        );
    }
    if let Some(conf) = ctx.site.config.get("rate_limit") {
        let now = ctx.clock.now_utc();
        if let Some(mut limiter) = crate::rate_limiter::RateLimiter::from_conf(conf, now)? {
            limiter.load(&ctx.site.cache).await?;
            let applied = limiter.apply();
            ctx.ext.insert(limiter);
            applied?;
        }
    }
    for (key, feature) in [
        (
            "enable_frappe_logger",
            "enable_frappe_logger (app.log_request, logger frappe.web)",
        ),
        (
            "read_from_replica",
            "read_from_replica (replica connection, frappe.read_only)",
        ),
    ] {
        if ctx.site.config.truthy(key) {
            // STUB S-HTTP-13: monitor, request logger, and replica are not ported yet.
            return Err(ctx.not_implemented(feature));
        }
    }
    crate::cors::set_cors_for_privileged_requests(ctx).await
}

/// `request.max_content_length` (`frappe/app.py:init_request` 209-214). Paths that start with `/api/method/upload_file`
/// use `frappe.core.api.file.get_max_file_size()`:
/// `cint(System Settings max_file_size) * 1 MiB or cint(conf.max_file_size) or 25 MiB` (review finding G2 C-5); other
/// paths (including `/api/v2/method/upload_file` and `/api/method/frappe.handler.upload_file`) use
/// `cint(conf.max_file_size) or 25 MiB`. System Settings are read from the request's copy (`ctx.system_settings`,
/// `frappe.get_system_settings`). A negative value (truthy in Python) becomes the limit 0: every body with content is
/// rejected with 413.
fn max_content_length(ctx: &Ctx) -> usize {
    let conf = ctx
        .site
        .config
        .get("max_file_size")
        .map_or(0, karat_core::pystr::cint);
    let limit = if ctx.request.path.starts_with("/api/method/upload_file") {
        match ctx
            .system_settings
            .get_int("max_file_size")
            .saturating_mul(1024 * 1024)
        {
            0 => conf,
            ss => ss,
        }
    } else {
        conf
    };
    if limit == 0 {
        return DEFAULT_MAX_CONTENT_LENGTH;
    }
    usize::try_from(limit).unwrap_or(if limit < 0 { 0 } else { usize::MAX })
}

/// The temporary body file failed (e.g. disk full): 500, not a fallback to holding it in memory.
fn spool_failed(e: std::io::Error) -> Failure {
    tracing::error!(error = %e, "request body temporary file failed");
    FrappeError::internal(e).into()
}

/// The nginx 504 page: no turn was obtained within `proxy_read_timeout`.
fn gateway_timeout() -> Failure {
    Failure::Http(crate::nginx::error_page(StatusCode::GATEWAY_TIMEOUT))
}

/// A body whose weight is certainly below [`PLAIN_JSON_VALUES`]: the densest value (`{},`) is 7 units per 3 bytes.
const PLAIN_BODY_BYTES: usize = 16 * 1024;

/// Bodies above this are parsed on a blocking thread, so that the runtime threads keep serving other requests.
const BLOCKING_BODY_BYTES: usize = 256 * 1024;

/// What is left of [`JSON_VALUES_IN_FLIGHT`].
static JSON_BUDGET: Quota = Quota::new(JSON_VALUES_IN_FLIGHT);

/// The share of [`JSON_BUDGET`] owned by one request. Kept in `ctx.ext`, so it is released with `form_dict` at the end
/// of the cycle whatever the way out (success, error, panic, the client left, or 504 already answered).
struct JsonBudget(#[allow(dead_code)] SemaphorePermit<'static>);

/// The JSON weight `weight` fits in [`JSON_BUDGET`] without waiting, or is too light to count.
fn try_json_budget(ctx: &mut Ctx, weight: usize) -> bool {
    if weight <= PLAIN_JSON_VALUES {
        return true;
    }
    let permit = JSON_BUDGET.try_take(weight);
    let held = permit.is_some();
    if let Some(permit) = permit {
        ctx.ext.insert(JsonBudget(permit));
    }
    held
}

/// Wait, at most until `deadline`, until the JSON weight `weight` fits in [`JSON_BUDGET`]. Taken once per request
/// and before a DB connection is used, so its holder never waits for a request that is queued. Normal requests do not
/// touch it.
async fn hold_json_budget(ctx: &mut Ctx, weight: usize, deadline: Instant) -> Result<(), Failure> {
    let Ok(permit) = tokio::time::timeout_at(deadline, JSON_BUDGET.take(weight)).await else {
        return Err(gateway_timeout());
    };
    ctx.ext
        .insert(JsonBudget(permit.map_err(FrappeError::internal)?));
    Ok(())
}

/// The body in memory with its byte share ([`Received::load`]), recorded in `ctx.ext`.
async fn load_body(
    ctx: &mut Ctx,
    received: &Received,
    copies: usize,
    large: bool,
    deadline: Instant,
) -> Result<axum::body::Bytes, Failure> {
    let loaded = received.load(copies, large, deadline).await;
    let loaded = loaded.map_err(spool_failed)?;
    let (body, budget) = loaded.ok_or_else(gateway_timeout)?;
    if let Some(budget) = budget {
        ctx.ext.insert(budget);
    }
    // M3-D11: the raw body for v1 `get_request_form_data` and uploads (no copy, `Bytes` shares the buffer).
    ctx.ext.insert(RequestBody(body.clone()));
    Ok(body)
}

/// The body is read into memory, then [`make_form_dict_with_files`]. A large body waits for its turn at each step: its
/// bytes, then its weight ([`form::body_weight`]) before its values are built (DEV-82).
async fn read_form(
    ctx: &mut Ctx,
    received: Received,
    deadline: Instant,
) -> Result<ParsedForm, Failure> {
    let mimetype = form::mimetype(ctx.request.header("content-type"));
    let multipart = mimetype == "multipart/form-data";
    let copies = if multipart {
        MULTIPART_BODY_COPIES
    } else {
        TEXT_BODY_COPIES
    };
    let mut body = load_body(ctx, &received, copies, false, deadline).await?;
    let content_type = ctx.request.header("content-type");
    if body.len() <= PLAIN_BODY_BYTES {
        return Ok(make_form_dict_with_files(
            content_type,
            &ctx.request.query,
            &body,
        )?);
    }
    async fn run<T: Send + 'static>(
        blocking: bool,
        f: impl FnOnce() -> T + Send + 'static,
    ) -> FrappeResult<T> {
        if blocking {
            crate::tasks::blocking(f).await
        } else {
            Ok(f())
        }
    }
    let blocking = body.len() > BLOCKING_BODY_BYTES;
    let content_type = content_type.map(str::to_owned);
    let query = ctx.request.query.clone();
    // Multipart files are not copied and do not become JSON values: only the text fields are weighed, after they are
    // separated. One that does not start with its boundary is weighed whole like other bodies, because REST v1 reads a
    // body without the field `data` as JSON.
    let parts = multipart && body.trim_ascii_start().starts_with(b"--");
    let parse = move |body: axum::body::Bytes| {
        make_form_dict_with_files(content_type.as_deref(), &query, &body)
    };
    let mut parsed = None;
    let text = body.clone();
    let weight = if parts {
        let parse = parse.clone();
        let (form, weight) = run(blocking, move || {
            let form = parse(text)?;
            let values = form.form_dict.values().filter_map(Json::as_str);
            let weight: usize = values.map(|v| form::json_weight(v.as_bytes())).sum();
            Ok::<_, FormError>((form, weight))
        })
        .await??;
        parsed = Some(form);
        weight
    } else {
        let json = form::is_json_mimetype(&mimetype);
        run(blocking, move || form::body_weight(&text, json)).await??
    };
    if !try_json_budget(ctx, weight) {
        let small = ctx.ext.get::<BodyBudget>().is_some_and(|b| b.small);
        if small && !JSON_BUDGET.is_small(weight) {
            // One that waits for the large weight share does not hold the small byte share: its content is released
            // first, then read again from its file with the large share.
            parsed = None;
            ctx.ext.remove::<RequestBody>();
            drop(std::mem::take(&mut body));
            ctx.ext.remove::<BodyBudget>();
            body = load_body(ctx, &received, copies, true, deadline).await?;
        }
        hold_json_budget(ctx, weight, deadline).await?;
    }
    drop(received);
    match parsed {
        Some(form) => Ok(form),
        None => Ok(run(blocking, move || parse(body)).await??),
    }
}

async fn web(handler: WebHandler, ctx: &mut Ctx) -> Result<Outcome, Failure> {
    Ok(Outcome::Raw(handler(ctx).await?))
}

/// `utils/response.py:build_response("json")` at the end of `handler.handle`/`api.handle`, inside the `try` block of
/// `application` (before `sync_database`): the `frappe.response.type` set by the handler
/// ([`response::set_response_type`]) wins over `json`. The type `page` (`as_page`) is rendered by the website renderer
/// with [`PageRequest::Route`]; other types are built by [`response::build_typed`].
async fn build_response(state: &AppState, ctx: &mut Ctx) -> Result<Outcome, Failure> {
    match response::take_response_type(ctx) {
        None => Ok(Outcome::Json),
        Some(ResponseType::Page(page)) => {
            ctx.ext.insert(PageRequest::Route {
                route: page.route,
                http_status_code: page.http_status_code,
            });
            render_page(state, ctx).await
        }
        Some(rt) => Ok(Outcome::Raw(response::build_typed(ctx, rt)?)),
    }
}

/// Call the general website renderer for the [`PageRequest`] that is already in `ctx.ext`.
async fn render_page(state: &AppState, ctx: &mut Ctx) -> Result<Outcome, Failure> {
    // Only `WebMatch::Any` reads `PageRequest`; an empty path never matches a non-empty `Exact`/`Prefix`
    // route.
    match state.registry.web_handler("") {
        Some(handler) => web(handler, ctx).await,
        None => Err(FrappeError::internal(RegistryError::MissingWebRenderer).into()),
    }
}

/// `frappe.form_dict.cmd` if truthy, as text.
fn form_cmd(ctx: &Ctx) -> Option<String> {
    let v = ctx.form_dict.get("cmd")?;
    if !karat_core::pystr::truthy(v) {
        return None;
    }
    Some(match v {
        Json::String(s) => s.clone(),
        other => other.to_string(),
    })
}

/// `frappe.api.handle(request)` for the prefixes `/api`, `/api/v1`, `/api/v2` (`API_URL_MAP`, `strict_slashes`
/// False, `merge_slashes` False): `bind_to_environ().match()`, `NotFound` -> `DoesNotExistError` without a message,
/// `MethodNotAllowed` escapes as the werkzeug 405 page, then `data = endpoint(**arguments)` ->
/// `frappe.response["data"]` if not `None`.
async fn api_handle(state: &AppState, ctx: &mut Ctx, path: &str) -> Result<Outcome, Failure> {
    log_api_request(ctx).await?;
    let method = ctx.request.method.clone();
    let (endpoint, args) = match route::match_api(path, &method) {
        Matched::Hit { endpoint, args } => (endpoint, ApiArgs(args)),
        Matched::MethodNotAllowed(allow) => {
            return Err(Failure::Http(werkzeug::method_not_allowed(&allow)));
        }
        // `except NotFound: raise frappe.DoesNotExistError`.
        Matched::NotFound => return Err(FrappeError::new(ExcType::DoesNotExistError, "").into()),
    };
    let data = match endpoint {
        Endpoint::V1Rpc => {
            // `api/v1.py:handle_rpc_call`: `method.split("/")[0]`, `form_dict.cmd = method`, `handler.handle()`.
            let full = args.get("method").unwrap_or_default();
            let cmd = full.split('/').next().unwrap_or(full).to_owned();
            ctx.form_dict
                .insert("cmd".into(), Json::String(cmd.clone()));
            handler_handle(state, ctx, &cmd).await?;
            return build_response(state, ctx).await;
        }
        Endpoint::V2Rpc => {
            let m = args.get("method").unwrap_or_default().to_owned();
            rpc_v2(state, ctx, &m).await?
        }
        // `frappe.ping` is called directly (without the whitelist and HTTP method checks).
        Endpoint::V2Ping => Some(Json::String("pong".into())),
        // `api/v2.py:login`: login happens implicitly (`auth.py` only for `/api/method/login`), this does nothing.
        Endpoint::V2Login => None,
        // Endpoints that splat `form_dict` before any check: `api/v1.py:document_list`
        // (`frappe.call(frappe.client.get_list, doctype, **frappe.form_dict)`), `api/v1.py:create_doc`
        // (`get_request_form_data` falls back to `form_dict`, then `frappe.get_doc(data)`), `api/v2.py:create_doc`
        // (`frappe.new_doc(doctype, **data)`), `api/v2.py:count` (`reportview.py:get_count` -> `execute(**args)`), and
        // the rule `run_doc_method` (`frappe.call(run_doc_method, **frappe.form_dict)`). With the key `None` all of
        // them fail with `TypeError` before they write (verified against the oracle). `execute_doc_method` v1/v2 checks
        // the document, whitelist, and permission first (the splat check is in `karat-desk` `rest/v1.rs`/`rest/v2.rs`),
        // `handle_rpc_call` with a doctype goes through [`call_whitelisted`]. Limitation: for `count`, a
        // `validate_args` error (417) that precedes the splat upstream is answered with 500 here.
        Endpoint::V1List
        | Endpoint::V1Create
        | Endpoint::V2Create
        | Endpoint::V2Count
        | Endpoint::V2RunDocMethod
            if ctx.ext.get::<FormNoneKey>().is_some() =>
        {
            return Err(crate::form::keywords_must_be_strings().into());
        }
        ep => match state.registry.api_handler(ep) {
            Some(handler) => handler(ctx, args).await?,
            None => return Err(unported_endpoint(ctx, ep).into()),
        },
    };
    // `if data is not None: frappe.response["data"] = data`: a Python None = JSON `null` (QRY2-1).
    if let Some(data) = data.filter(|d| !d.is_null()) {
        ctx.response.insert("data".into(), data);
    }
    build_response(state, ctx).await
}

/// A REST endpoint without a registered handler (a narrow D-4, the routing is still real).
/// The `deferred_insert` queue key of API Request Log (`frappe/deferred_insert.py:queue_prefix` + doctype).
const API_REQUEST_LOG_QUEUE: &str = "insert_queue_for_API Request Log";

/// `frappe/api/__init__.py:handle` 47-56: if `frappe.get_system_settings("log_api_requests")`, a new `API Request Log`
/// document (`path`, session `user`, `method`) is sent through `Document.deferred_insert`: after
/// `set_user_and_timestamp`, `json.dumps(doc.get_valid_dict(convert_dates_to_str=True, ignore_virtual=True))` is
/// `RPUSH`ed to `insert_queue_for_API Request Log` (key order of the oracle meta: standard columns, then `path`,
/// `method`, `user`; `modified`/`creation` = `frappe.utils.now()` in the System Settings time zone, six microsecond
/// digits). The job `save_to_db` that moves it to the DB does not exist yet (S-MISC-04, M5); the oracle's scheduler is
/// off too, so there is no DB or HTTP difference. Redis unreachable: upstream `deferred_insert` iterates over the dict
/// keys (str), `insert_record` fails at `record.update` and only writes a log, the request continues.
async fn log_api_request(ctx: &mut Ctx) -> FrappeResult<()> {
    if !ctx.system_settings.truthy("log_api_requests") {
        return Ok(());
    }
    let now = ctx.now()?;
    let ts = format!(
        "{} {:02}:{:02}:{:02}.{:06}",
        karat_core::value::py_str_date(&now.date()),
        now.hour(),
        now.minute(),
        now.second(),
        now.microsecond()
    );
    let user = Json::String(ctx.user.clone());
    let doc = serde_json::json!({
        "name": null,
        "owner": user,
        "creation": ts,
        "modified": ts,
        "modified_by": user,
        "docstatus": 0,
        "idx": 0,
        "path": ctx.request.path,
        "method": ctx.request.method,
        "user": user,
    });
    let text = karat_core::json::py_json_dumps(&doc);
    match ctx.site.cache.rpush_raw(API_REQUEST_LOG_QUEUE, &text).await {
        Ok(_) => Ok(()),
        Err(karat_core::cache::CacheError::Connection(e)) => {
            tracing::warn!(error = %e, "Karat Redis unreachable during deferred_insert API Request Log");
            if let Json::Object(m) = &doc {
                for _ in m.keys() {
                    tracing::error!(
                        "Error while inserting deferred API Request Log record: 'str' object has no attribute 'update'"
                    );
                }
            }
            Ok(())
        }
        Err(e) => Err(FrappeError::from(e)),
    }
}

fn unported_endpoint(ctx: &mut Ctx, ep: Endpoint) -> FrappeError {
    match ep {
        Endpoint::V2Mcp => {
            // STUB S-HTTP-19: MCP server (`frappe/mcp`), decision U4 (M7 assessed).
            ctx.not_implemented("/api/v2/mcp")
        }
        // Read endpoints are registered by `karat-desk` (`karat serve` always installs it); a registry without that
        // crate is a composition error, like a missing website renderer.
        other => FrappeError::internal(RegistryError::MissingApiEndpoint(other)),
    }
}

/// `frappe/handler.py:handle`.
async fn handler_handle(state: &AppState, ctx: &mut Ctx, cmd: &str) -> FrappeResult<()> {
    if cmd == "login" {
        // Login is handled by the session layer (`LoginManager` in `HTTPRequest`).
        return Ok(());
    }
    // `if data is not None: frappe.response["message"] = data`: a Python None = JSON `null` (QRY2-1, e.g.
    // `frappe.client.get_value` of a NULL column, `get_single_value` of an empty field).
    if let Some(data) = execute_cmd(state, ctx, cmd).await?.filter(|d| !d.is_null()) {
        ctx.response.insert("message".into(), data);
    }
    Ok(())
}

/// The start of `handler.py:execute_cmd` and `api/v2.py:handle_rpc_call`: `frappe.override_whitelisted_method(cmd)`,
/// then the Server Script API map ([`crate::registry::ApiGate`], DEV-4/DEV-62) before `get_attr`. The result is the
/// path that is called.
async fn rpc_target(state: &AppState, ctx: &mut Ctx, cmd: &str) -> FrappeResult<String> {
    let cmd = if state.registry.has_override(cmd) {
        let installed = karat_db::globals::installed_apps(&ctx.site, &mut ctx.db).await?;
        state.registry.site_override(cmd, &installed).to_owned()
    } else {
        cmd.to_owned()
    };
    if let Some(gate) = state.registry.get_api_gate() {
        gate(ctx, &cmd).await?;
    }
    Ok(cmd)
}

/// `frappe/handler.py:execute_cmd`.
async fn execute_cmd(state: &AppState, ctx: &mut Ctx, cmd: &str) -> FrappeResult<Option<Json>> {
    let cmd = rpc_target(state, ctx, cmd).await?;
    let spec = get_attr(state, ctx, &cmd, Rpc::V1).await?;
    if spec.unchecked {
        // `if method != run_doc_method: is_whitelisted(method); is_valid_http_method(method)`.
        crate::form::splat_form_dict(ctx)?;
        let args = spec.bind(&ctx.form_dict)?;
        return (spec.handler)(ctx, args).await;
    }
    call_whitelisted(ctx, &spec).await
}

/// `is_whitelisted(method)`, `is_valid_http_method(method)`, then `frappe.call(method, **frappe.form_dict)`.
async fn call_whitelisted(ctx: &mut Ctx, spec: &MethodSpec) -> FrappeResult<Option<Json>> {
    is_whitelisted(ctx, spec)?;
    // The tail of `is_whitelisted` (Guest sanitization) is separate because it can run on a blocking thread (K7).
    sanitize_guest_form_dict(ctx, spec).await?;
    if !spec.methods.allows(&ctx.request.method) {
        return Err(ctx.permission_error());
    }
    crate::form::splat_form_dict(ctx)?;
    // `frappe.call(method, **form_dict)`: type validation, `@rate_limit` (M5 S8, FR-AUTH-7), then argument binding.
    let args = crate::rate_limit::bind_checked(ctx, spec).await?;
    (spec.handler)(ctx, args).await
}

/// `api/v2.py:handle_rpc_call(method)` after the path is complete (see [`crate::api::rpc_v2`]).
pub(crate) async fn rpc_v2(
    state: &AppState,
    ctx: &mut Ctx,
    method: &str,
) -> FrappeResult<Option<Json>> {
    let method = rpc_target(state, ctx, method).await?;
    let spec = get_attr(state, ctx, &method, Rpc::V2).await?;
    call_whitelisted(ctx, &spec).await
}

/// Version of the RPC path: decides how the function is loaded and the text `Failed to get method ...`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Rpc {
    /// `handler.py:get_attr`: no dot = the `globals()` of `frappe/handler.py`; message `Failed to get method for
    /// command {cmd} with {e}`.
    V1,
    /// `frappe.get_attr` directly (app = the first segment, also without a dot); message `Failed to get method {method}
    /// with {e}`.
    V2,
}

/// The first condition of `frappe/__init__.py:get_attr` (1143-1147): the app in the first segment of `path` is
/// installed on this site, except during `flags.in_install`/`in_uninstall`. One binary can carry Rust apps that are not
/// installed on every site.
pub async fn check_app_installed(ctx: &mut Ctx, path: &str) -> FrappeResult<()> {
    if ctx.flags.in_install.is_some() || ctx.flags.in_uninstall {
        return Ok(());
    }
    let app = path.split('.').next().unwrap_or_default();
    let installed = karat_db::globals::installed_apps(&ctx.site, &mut ctx.db).await?;
    if installed.iter().any(|a| a == app) {
        return Ok(());
    }
    Err(ctx.throw(
        ExcType::AppNotInstalledError,
        format!("App {app} is not installed"),
    ))
}

/// [`check_app_installed`] for paths written by the apps themselves (hooks and jobs), which are checked many times per
/// request. `frappe.*` does not read `installed_apps`: `frappe` is always in the `installed_apps` of a site that is
/// served.
pub async fn check_hook_app_installed(ctx: &mut Ctx, path: &str) -> FrappeResult<()> {
    if path.starts_with("frappe.") {
        return Ok(());
    }
    check_app_installed(ctx, path).await
}

/// The function behind a dotted path ([`find_attr`]).
pub enum Attr {
    /// Registered in the Karat registry, including all functions of Rust apps.
    Method(Arc<MethodSpec>),
    /// Not registered: what can be read from the source of a Python app.
    Source(Lookup),
}

/// `getattr(frappe.get_module(module), attr)` after [`check_app_installed`].
pub fn find_attr(state: &AppState, module: &str, attr: &str) -> Attr {
    if let Some(spec) = state.registry.get(&format!("{module}.{attr}")) {
        return Attr::Method(spec.clone());
    }
    Attr::Source(match pymodule::lookup(&state.apps, module, attr) {
        // Modules of a Rust app have no `.py` files; only registered functions are known.
        Lookup::NoModule { .. } if state.registry.has_module(module) => Lookup::NoAttribute {
            module: module.to_owned(),
            attr: attr.to_owned(),
        },
        found => found,
    })
}

/// `handler.py:get_attr` (v1) or `frappe.get_attr` (v2), wrapped as `Failed to get method ...`.
async fn get_attr(
    state: &AppState,
    ctx: &mut Ctx,
    cmd: &str,
    rpc: Rpc,
) -> FrappeResult<Arc<MethodSpec>> {
    if (cmd.contains('.') || rpc == Rpc::V2)
        && let Err(e) = check_app_installed(ctx, cmd).await
    {
        return Err(match e.exc {
            ExcType::AppNotInstalledError => failed_to_get_method(ctx, cmd, &e.message, rpc),
            _ => e,
        });
    }
    // Aliases without a dot (the `globals()` of `frappe/handler.py`).
    if rpc == Rpc::V1
        && let Some(spec) = state.registry.get(cmd)
    {
        return Ok(spec.clone());
    }
    let (module, attr) = match cmd.rsplit_once('.') {
        Some((m, a)) => (m, a),
        None if rpc == Rpc::V2 => ("", cmd),
        None => ("frappe.handler", cmd),
    };
    let found = match find_attr(state, module, attr) {
        Attr::Method(spec) => return Ok(spec),
        Attr::Source(found) => found,
    };
    let exists = matches!(found, Lookup::Function { .. } | Lookup::Other);
    if !exists {
        let reason = if cmd.contains('.') || rpc == Rpc::V2 {
            found.error_text().unwrap_or_default()
        } else {
            // `globals()[cmd]` of `frappe/handler.py` -> KeyError, `str(e) == "'cmd'"`.
            format!("'{cmd}'")
        };
        return Err(failed_to_get_method(ctx, cmd, &reason, rpc));
    }
    Err(unported(ctx, cmd, module, attr, found))
}

/// The function exists in the upstream source but is not registered in the Karat registry. The `is_whitelisted` and
/// `is_valid_http_method` checks still run with the arguments of its decorator, so that the 403 equals the oracle;
/// one that passes is answered with D-4.
// STUB S-HTTP-02.
fn unported(ctx: &mut Ctx, cmd: &str, module: &str, attr: &str, found: Lookup) -> FrappeError {
    match found {
        Lookup::Function { whitelist: None } => not_whitelisted(ctx, module, attr),
        Lookup::Function { whitelist: Some(w) } => {
            if ctx.is_guest() && !w.allow_guest {
                if session_expired(ctx) {
                    return FrappeError::new(ExcType::SessionExpired, "");
                }
                return not_whitelisted(ctx, module, attr);
            }
            if !w.methods.allows(&ctx.request.method) {
                return ctx.permission_error();
            }
            ctx.not_implemented(format!("method {cmd}"))
        }
        _ => ctx.not_implemented(format!("method {cmd}")),
    }
}

fn session_expired(ctx: &Ctx) -> bool {
    ctx.response
        .get("session_expired")
        .is_some_and(karat_core::pystr::truthy)
}

fn failed_to_get_method(ctx: &mut Ctx, cmd: &str, reason: &str, rpc: Rpc) -> FrappeError {
    let msg = match rpc {
        Rpc::V1 => format!("Failed to get method for command {cmd} with {reason}"),
        Rpc::V2 => format!("Failed to get method {cmd} with {reason}"),
    };
    ctx.throw(ExcType::ValidationError, msg)
}

/// The `is_whitelisted` message for a function that may not be called.
fn not_whitelisted(ctx: &mut Ctx, module: &str, name: &str) -> FrappeError {
    let msg = format!(
        "<p>You are not permitted to access this resource. Login to access</p><div>Function <strong>{module}.{name}</strong> is not whitelisted.</div>"
    );
    ctx.throw_with(
        MsgPrint::new(msg)
            .raise(ExcType::PermissionError)
            .indicator("red")
            .title("Method Not Allowed"),
    )
}

/// `frappe/__init__.py:is_whitelisted` up to the whitelist check (480-496); the Guest sanitization after it is in
/// [`sanitize_guest_form_dict`].
fn is_whitelisted(ctx: &mut Ctx, spec: &MethodSpec) -> FrappeResult<()> {
    if spec.unchecked {
        // A function without a decorator: `method not in whitelisted` for all users (and not `in whitelisted`, so
        // no `SessionExpired`).
        return Err(not_whitelisted(ctx, &spec.py_module, &spec.py_name));
    }
    let is_guest = ctx.is_guest();
    if is_guest && !spec.allow_guest {
        if session_expired(ctx) {
            return Err(FrappeError::new(ExcType::SessionExpired, ""));
        }
        return Err(not_whitelisted(ctx, &spec.py_module, &spec.py_name));
    }
    Ok(())
}

/// The total length of string values with HTML tags (`has_html_tags`) in `form_dict` above which the Guest sanitization
/// runs on a blocking thread (K7, ADR 0005). ammonia on hundreds of KB of tagged text takes hundreds of milliseconds of
/// CPU; below this threshold the cost is small compared to the thread switch.
const GUEST_SANITIZE_BLOCKING_BYTES: usize = 64 * 1024;

/// Limit of Guest sanitizations that run at the same time on blocking threads: `std::thread::available_parallelism()`
/// (1 if unknown), so that large Guest bodies that arrive together do not exhaust tokio's blocking pool (also used for
/// password hashes) and do not use more than the number of cores.
static GUEST_SANITIZE_PERMITS: std::sync::LazyLock<Arc<tokio::sync::Semaphore>> =
    std::sync::LazyLock::new(|| {
        let permits = std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get);
        Arc::new(tokio::sync::Semaphore::new(permits))
    });

/// The tail of `frappe/__init__.py:is_whitelisted` (498-503): a Guest session and a method without `xss_safe` replace
/// every `str` value of `form_dict` with `sanitize_html(value)` before `is_valid_http_method`
/// ([`karat_core::html::sanitize_guest_form_dict`], the first `RecursionError` stops the sanitization, DEV-28). Tagged
/// values above [`GUEST_SANITIZE_BLOCKING_BYTES`] are sanitized through `spawn_blocking` with
/// [`GUEST_SANITIZE_PERMITS`]; `form_dict` is moved there and then returned.
async fn sanitize_guest_form_dict(ctx: &mut Ctx, spec: &MethodSpec) -> FrappeResult<()> {
    if !ctx.is_guest() || spec.xss_safe {
        return Ok(());
    }
    let form_dict = std::mem::take(&mut ctx.form_dict);
    let blocking = html_bytes(&form_dict) > GUEST_SANITIZE_BLOCKING_BYTES;
    let (form_dict, res) = sanitize_form_dict(form_dict, blocking).await;
    ctx.form_dict = form_dict;
    res
}

/// The total length of string values with HTML tags.
fn html_bytes(form_dict: &serde_json::Map<String, Json>) -> usize {
    form_dict
        .values()
        .filter_map(Json::as_str)
        .filter(|s| karat_core::html::has_html_tags(s))
        .map(str::len)
        .sum()
}

/// Sanitize `form_dict` directly or on a blocking thread; both give the same result (tested) and use the same request
/// cost allowance ([`karat_core::html::same_request`]).
async fn sanitize_form_dict(
    mut form_dict: serde_json::Map<String, Json>,
    blocking: bool,
) -> (serde_json::Map<String, Json>, FrappeResult<()>) {
    if !blocking {
        let res =
            karat_core::html::sanitize_guest_form_dict(&mut form_dict).map_err(FrappeError::from);
        return (form_dict, res);
    }
    let permit = match GUEST_SANITIZE_PERMITS.clone().acquire_owned().await {
        Ok(permit) => permit,
        Err(e) => return (form_dict, Err(FrappeError::internal(e))),
    };
    let task = tokio::task::spawn_blocking(karat_core::html::same_request(move || {
        let _permit = permit;
        let res = karat_core::html::sanitize_guest_form_dict(&mut form_dict);
        (form_dict, res)
    }));
    match task.await {
        Ok((form_dict, res)) => (form_dict, res.map_err(FrappeError::from)),
        // A panic on the blocking thread: the request fails with 500, `form_dict` is not used any more.
        Err(e) => (serde_json::Map::new(), Err(FrappeError::internal(e))),
    }
}

/// The `except` branch of `app.py:application`: a werkzeug `HTTPException` from inside an endpoint (e.g.
/// `NotFound("Method x not found")` from `Document.is_whitelisted`) is answered with `e.get_response()` (HTML, even if
/// the client asks for JSON); otherwise `handle_exception(e)` wrapped by `permissions.py:handle_does_not_exist_error`.
/// `Err` if `handle_exception` itself fails (the exception escapes to gunicorn).
async fn handle_exception(
    state: &AppState,
    ctx: &mut Ctx,
    err: FrappeError,
) -> Result<Response, FrappeError> {
    if err.is_http_exception() {
        return Ok(werkzeug::not_found(&err.message));
    }
    let mut err = crate::bridge::handle_does_not_exist_error(ctx, err).await;
    ctx.absorb_pending_message(&mut err);
    let status = err.http_status_code();
    state.session.on_error(ctx, &err);
    if status >= 500 {
        tracing::error!(exc_type = err.exc.name(), error = %err, path = %ctx.request.path, "exception");
    }
    let response = if respond_as_json(ctx) {
        Some(report_error(ctx, &err, status))
    } else {
        None
    };
    // `if http_status_code >= 500 or frappe.conf.developer_mode: log_error_snapshot(e)` (M5 S9, S-HTTP-12 removed):
    // after the JSON response is built, before the HTML page. A Karat D-4 (`NotImplementedError` 501) is not an
    // upstream exception, so it gets no snapshot (only the process log and `Karat M1:`).
    let developer_mode = ctx
        .site
        .config
        .get("developer_mode")
        .is_some_and(karat_core::pystr::truthy);
    let refused = ctx.ext.get::<SiteRefused>().is_some();
    if (status >= 500 || developer_mode) && err.exc != ExcType::NotImplementedError && !refused {
        error_snapshot(ctx, &err).await;
    }
    if let Some(response) = response {
        return Ok(response);
    }
    if refused {
        return Ok(werkzeug::response(
            StatusCode::SERVICE_UNAVAILABLE,
            "Updating",
            UPDATING_MESSAGE,
        ));
    }
    if err.exc == ExcType::NotImplementedError {
        // A Karat D-4 (not an upstream exception): a minimal 501 page with the `Karat M1:` message, not the `ErrorPage`
        // "Uncaught Exception", which hides its message from Guest (traceback not allowed).
        return Ok(response::not_implemented_page(&err));
    }
    html_error_page(state, ctx, &err, status).await
}

/// `utils/error.py:log_error_snapshot(e)` owned by `karat-doc` (the single Error Log writer, M5-D16 a), registered
/// through [`register_error_snapshot`] by the composition (`karat_desk::misc::error_log::register`): `karat-doc`
/// depends on this crate, so it cannot be called directly.
pub type ErrorSnapshotFn =
    for<'a> fn(&'a mut Ctx, &'a FrappeError) -> karat_core::BoxFuture<'a, ()>;

static ERROR_SNAPSHOT: std::sync::OnceLock<ErrorSnapshotFn> = std::sync::OnceLock::new();

/// Register the writer of Error Log snapshots for 5xx (once per process; later calls are ignored).
pub fn register_error_snapshot(f: ErrorSnapshotFn) {
    let _ = ERROR_SNAPSHOT.set(f);
}

/// Run the registered snapshot. Without a provider (tests of this crate without the composition) it is only logged; a
/// snapshot never fails the response (upstream swallows snapshot errors with `logger.error`).
async fn error_snapshot(ctx: &mut Ctx, err: &FrappeError) {
    match ERROR_SNAPSHOT.get().copied() {
        Some(f) => f(ctx, err).await,
        None => tracing::warn!(
            exc_type = err.exc.name(),
            "Error Log snapshot without a provider (karat-doc is not installed)"
        ),
    }
}

/// `utils/response.py:handle_session_stopped`.
const UPDATING_MESSAGE: &str =
    "The system is being updated. Please refresh again after a few moments.";

/// The non-JSON branch of `app.py:handle_exception`: `utils/response.py:handle_session_stopped` (the `message` page 503
/// through `respond_as_web_page`) or `ErrorPage(http_status_code, title, message).render()` with a title and message
/// per status (401, 403, 404, otherwise "Server Error"/"Uncaught Exception"). 429: `rate_limiter.respond()`
/// (`Response("Too Many Requests", status=429)` if the `conf.rate_limit` limiter rejected this request; M5 S8),
/// otherwise None, so the exception escapes to the server (e.g. `@rate_limit` without `conf.rate_limit`). A render that
/// fails with D-4 is answered with a minimal 501 page with the `Karat M1:` message so that it stays visible.
async fn html_error_page(
    state: &AppState,
    ctx: &mut Ctx,
    err: &FrappeError,
    status: u16,
) -> Result<Response, FrappeError> {
    let request = if err.exc == ExcType::SessionStopped {
        response::respond_as_web_page(
            ctx,
            "Updating",
            UPDATING_MESSAGE,
            response::WebPageOpts {
                http_status_code: Some(503),
                indicator_color: Some("orange".into()),
                fullpage: true,
                primary_action: None,
                ..response::WebPageOpts::default()
            },
        );
        let _ = response::take_response_type(ctx);
        PageRequest::Route {
            route: "message".into(),
            http_status_code: Some(503),
        }
    } else {
        let (title, message) = match status {
            401 => (
                "Session Expired",
                "Your session has expired, please login again to continue.",
            ),
            403 => (
                "Not Permitted",
                "You do not have enough permissions to complete the action",
            ),
            404 => (
                "Not Found",
                "The resource you are looking for is not available",
            ),
            429 => {
                if let Some(res) = ctx
                    .ext
                    .get::<crate::rate_limiter::RateLimiter>()
                    .and_then(crate::rate_limiter::RateLimiter::respond)
                {
                    return Ok(res);
                }
                return Err(FrappeError::uncaught(
                    ExcType::TypeError,
                    "rate_limiter.respond() None: 'NoneType' object is not callable",
                ));
            }
            _ => ("Server Error", "Uncaught Exception"),
        };
        PageRequest::Error {
            http_status_code: status,
            title: title.into(),
            message: message.into(),
            traceback: err.to_string(),
        }
    };
    ctx.ext.insert(request);
    match render_page(state, ctx).await {
        Ok(Outcome::Raw(res)) => Ok(res),
        Ok(Outcome::Json) => Ok(build_json(ctx)),
        Err(Failure::Http(res)) => Ok(res),
        Err(Failure::Frappe(e)) if e.exc == ExcType::NotImplementedError => {
            tracing::warn!(error = %e, status, "error page cannot be rendered (D-4)");
            Ok(response::not_implemented_page(&e))
        }
        Err(Failure::Frappe(e)) => Err(e),
    }
}

/// `app.py:sync_database` for the success path, then the after-commit queue that is ready (M3-D4): also when the final
/// commit fails, because items from a commit in the middle of the handler still have to run.
async fn sync_database(
    state: &AppState,
    ctx: &mut Ctx,
) -> Result<Option<karat_core::BoxFuture<'static, ()>>, sqlx::Error> {
    let res = if UNSAFE_HTTP_METHODS.contains(&ctx.request.method.as_str()) || ctx.flags.commit {
        ctx.db.commit_and_chain().await
    } else {
        ctx.db.rollback_and_chain().await
    };
    crate::after_commit::run_ready_in(state, ctx).await;
    res?;
    Ok(state.session.finish(ctx))
}

/// `frappe.db.rollback()` of the error path, then the after-commit queue that was ready before the error (a commit in
/// the middle of the handler) and the `after_rollback` items (M3-D4).
async fn rollback(state: &AppState, ctx: &mut Ctx) {
    if let Err(e) = ctx.db.rollback_and_chain().await {
        tracing::error!(error = %e, "rollback failed");
    }
    crate::after_commit::run_ready_in(state, ctx).await;
}

/// The raw request body (M3-D11), stored by [`run`] in `ctx.ext` before `make_form_dict`.
#[derive(Debug, Clone)]
pub struct RequestBody(pub Bytes);

/// The raw request body; empty if there is none (OPTIONS is rejected before it is read, tests without the pipeline).
pub fn request_body(ctx: &Ctx) -> &[u8] {
    ctx.ext.get::<RequestBody>().map_or(&[], |b| b.0.as_ref())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use karat_core::html::has_html_tags;
    use karat_core::{BoxFuture, RequestHead};
    use serde_json::{Map, json};
    use std::time::{Duration, Instant};

    #[test]
    fn leading_slashes_in_path() {
        for (decoded, path) in [
            ("/api/method/ping", "/api/method/ping"),
            ("//api/method/ping", "/api/method/ping"),
            ("///", "/"),
            ("/", "/"),
            ("", "/"),
            ("*", "/*"),
            ("//api//method/ping/", "/api//method/ping/"),
        ] {
            assert_eq!(wsgi_path(decoded), path);
        }
    }

    #[test]
    fn html_tag_pattern() {
        assert!(has_html_tags("a <b>x</b>"));
        assert!(!has_html_tags("a < b > c"));
        assert!(!has_html_tags("<1>"));
        assert!(!has_html_tags("<a"));
        assert!(has_html_tags("<a>"));
        assert!(!has_html_tags("<>"));
        assert!(!has_html_tags(">"));
        assert!(has_html_tags("x<ab>"));
        assert!(!has_html_tags("<a"));
        assert!(has_html_tags("<a<<<>"));
    }

    #[test]
    fn html_tag_pattern_linear() {
        // SEC-2: a repeated `<a` without `>` used to scan the rest of the text for every `<`.
        let s = "<a".repeat(1 << 20);
        let started = std::time::Instant::now();
        assert!(!has_html_tags(&s));
        assert!(has_html_tags(&format!("{s}>")));
        assert!(started.elapsed() < std::time::Duration::from_secs(2));
    }

    fn form(v: Json) -> Map<String, Json> {
        v.as_object().cloned().unwrap_or_default()
    }

    /// A tagged value of ±`n` bytes (ammonia drops event attributes and `<script>`).
    fn big_html(n: usize) -> String {
        let unit = "<p onclick=\"x()\">a <b>b</b> &amp; <script>z</script><i>c</i></p>";
        unit.repeat(n / unit.len() + 1)
    }

    /// K7: the `spawn_blocking` path and the direct path give the same `form_dict` and result, including the first
    /// `RecursionError`, which stops the sanitization (values after it are untouched, DEV-28).
    #[tokio::test]
    async fn blocking_sanitize_matches_direct() {
        let recursion = json!({
            "a": "<b onclick=\"q\">x</b>",
            "deep": format!("{}<b>x</b>", "[".repeat(60_000)),
            "c": "<i onclick=\"q\">z</i>",
        });
        let cases = [
            json!({"x": "<b onclick=\"y\">a</b><script>z</script>", "y": "1 < 2", "n": 5, "j": "[\"<b>x</b>\"]"}),
            json!({"big": big_html(100 * 1024), "small": "<img src=x onerror=alert(1)>", "other": [1, "<b>"]}),
            recursion.clone(),
            json!({"deep": format!("{}{}", "[".repeat(60_000), big_html(70 * 1024))}),
        ];
        for case in cases {
            let direct = sanitize_form_dict(form(case.clone()), false).await;
            let blocking = sanitize_form_dict(form(case.clone()), true).await;
            assert_eq!(direct, blocking);
        }
        let (fd, res) = sanitize_form_dict(form(recursion), true).await;
        assert_eq!(res.map_err(|e| e.exc), Err(ExcType::RecursionError));
        assert_eq!(fd["a"], json!("<b>x</b>"));
        assert_eq!(fd["c"], json!("<i onclick=\"q\">z</i>"));
    }

    fn guest_ctx(path: &str, form_dict: Map<String, Json>) -> Ctx {
        // The lazy pool never connects in this test.
        let opts = sqlx::mysql::MySqlConnectOptions::new()
            .host("127.0.0.1")
            .port(1);
        let pool = sqlx::mysql::MySqlPoolOptions::new().connect_lazy_with(opts);
        let site = Arc::new(karat_core::Site::with_memory_cache(
            "test.localhost",
            karat_core::SiteConfig::default(),
            pool,
        ));
        let mut ctx = Ctx::new(
            site,
            RequestHead::for_test("POST", path, &[]),
            Arc::new(karat_core::SystemClock),
            Arc::new(karat_core::SingleDoc::new("System Settings")),
        );
        ctx.form_dict = form_dict;
        ctx
    }

    /// Test Ctx for `path` with site config `conf` and System Settings `max_file_size` = `ss` (None: absent).
    fn limit_ctx(path: &str, conf: Json, ss: Option<&str>) -> Ctx {
        let mut ctx = guest_ctx(path, Map::new());
        let site = karat_core::Site::with_memory_cache(
            "test.localhost",
            karat_core::SiteConfig(form(conf)),
            ctx.site.pool.clone(),
        );
        ctx.site = Arc::new(site);
        let mut doc = karat_core::SingleDoc::new("System Settings");
        if let Some(v) = ss {
            doc.values.insert("max_file_size".into(), Some(v.into()));
        }
        ctx.system_settings = Arc::new(doc);
        ctx
    }

    /// Review finding G2 C-5 (`frappe/app.py:init_request` 209-214, `core/api/file.py:get_max_file_size`): only
    /// paths that start with `/api/method/upload_file` use System Settings (MiB), then conf, then 25 MiB.
    #[tokio::test]
    async fn upload_file_body_limit_from_system_settings() {
        const MIB: usize = 1024 * 1024;
        let up = "/api/method/upload_file";
        let cases: [(&str, Json, Option<&str>, usize); 13] = [
            (up, json!({}), None, 25 * MIB),
            (up, json!({}), Some("30"), 30 * MIB),
            (up, json!({}), Some("1"), MIB),
            (up, json!({"max_file_size": 1000}), Some("30"), 30 * MIB),
            (up, json!({"max_file_size": 1000}), Some("0"), 1000),
            (up, json!({"max_file_size": 1000}), Some(""), 1000),
            (up, json!({"max_file_size": "2000"}), None, 2000),
            // `startswith`: another path with the same prefix uses System Settings too.
            ("/api/method/upload_file_x", json!({}), Some("30"), 30 * MIB),
            (
                "/api/v2/method/upload_file",
                json!({}),
                Some("30"),
                25 * MIB,
            ),
            (
                "/api/method/frappe.handler.upload_file",
                json!({}),
                Some("30"),
                25 * MIB,
            ),
            (
                "/api/method/ping",
                json!({"max_file_size": 1000}),
                Some("30"),
                1000,
            ),
            // cint(-1) is truthy: a negative limit means every body with content is rejected.
            (up, json!({}), Some("-1"), 0),
            ("/api/method/ping", json!({"max_file_size": -5}), None, 0),
        ];
        for (path, conf, ss, want) in cases {
            let ctx = limit_ctx(path, conf.clone(), ss);
            assert_eq!(max_content_length(&ctx), want, "{path} {conf} {ss:?}");
        }
    }

    /// S-HTTP-13 (S14): truthy `monitor`, `enable_frappe_logger`, and `read_from_replica` are answered with D-4 in
    /// `before_request`; falsy values (`0`, `""`, `[]`) and a config without these keys pass. `rate_limit` was ported
    /// in M5 S8 ([`before_request_conf_rate_limit`]).
    #[tokio::test]
    async fn before_request_d4_per_key() {
        for key in ["monitor", "enable_frappe_logger", "read_from_replica"] {
            let mut ctx = limit_ctx("/api/method/ping", json!({ key: 1 }), None);
            let err = before_request(&mut ctx).await.unwrap_err();
            assert_eq!(err.exc, ExcType::NotImplementedError, "{key}");
            assert!(err.to_string().contains(key), "{key}: {err}");
            for falsy in [json!(0), json!(""), json!([]), json!(null)] {
                let mut ctx = limit_ctx("/api/method/ping", json!({ key: falsy }), None);
                assert!(before_request(&mut ctx).await.is_ok(), "{key} {falsy}");
            }
        }
        let mut ctx = limit_ctx("/api/method/ping", json!({}), None);
        assert!(before_request(&mut ctx).await.is_ok());
    }

    /// M5 S8 (`frappe/rate_limiter.py:apply`): a truthy `conf.rate_limit` puts a `RateLimiter` in `ctx.ext`; a wrong
    /// shape becomes a Python exception (`KeyError`/`TypeError`) without a limiter; a rejected request still leaves the
    /// limiter (the `Retry-After` header in `process_response`) and answers `TooManyRequestsError` 429.
    #[tokio::test]
    async fn before_request_conf_rate_limit() {
        use crate::rate_limiter::RateLimiter;
        let conf = json!({"rate_limit": {"limit": 1, "window": 3600}});
        let mut ctx = limit_ctx("/api/method/ping", conf.clone(), None);
        assert!(before_request(&mut ctx).await.is_ok());
        let key = ctx
            .ext
            .get::<RateLimiter>()
            .map(|l| l.key().to_owned())
            .unwrap();
        // The total duration in this window exceeds 1 second: the next request (same cache) is rejected.
        ctx.site.cache.raw_incrby(&key, 1_000_001).await.unwrap();
        let site = ctx.site.clone();
        let mut next = limit_ctx("/api/method/ping", conf, None);
        next.site = site;
        let err = before_request(&mut next).await.unwrap_err();
        assert_eq!(err.exc, ExcType::TooManyRequestsError);
        assert!(
            next.ext
                .get::<RateLimiter>()
                .is_some_and(RateLimiter::rejected)
        );
        let mut res = Response::new(Body::empty());
        process_response(Some(&next), &mut res, false, next.clock.now_utc());
        assert!(res.headers().contains_key("retry-after"));
        assert!(res.headers().contains_key("x-ratelimit-limit"));
        for (bad, exc) in [
            (json!({"rate_limit": {"window": 60}}), ExcType::KeyError),
            (json!({"rate_limit": 1}), ExcType::TypeError),
        ] {
            let mut ctx = limit_ctx("/api/method/ping", bad, None);
            assert_eq!(before_request(&mut ctx).await.unwrap_err().exc, exc);
            assert!(ctx.ext.get::<RateLimiter>().is_none());
        }
        for falsy in [json!({}), json!(0), json!(null)] {
            let mut ctx = limit_ctx("/api/method/ping", json!({ "rate_limit": falsy }), None);
            assert!(before_request(&mut ctx).await.is_ok());
            assert!(ctx.ext.get::<RateLimiter>().is_none());
        }
    }

    /// S-HTTP-08 (S14, `api/__init__.py:handle` 47-56): `log_api_requests` in System Settings queues one API Request
    /// Log per `/api` request to `insert_queue_for_API Request Log` (the `json.dumps` text in oracle order); without
    /// the setting there is no queue.
    #[tokio::test]
    async fn log_api_requests_queues_deferred_insert() {
        let queued = |ctx: &Ctx| {
            let cache = ctx.site.cache.clone();
            async move {
                cache
                    .lrange_raw(API_REQUEST_LOG_QUEUE, 0, -1)
                    .await
                    .unwrap()
            }
        };
        let mut ctx = limit_ctx("/api/method/ping", json!({}), None);
        log_api_request(&mut ctx).await.unwrap();
        assert!(queued(&ctx).await.is_empty());

        let mut ctx = limit_ctx("/api/resource/KT Simple", json!({}), None);
        let mut ss = karat_core::SingleDoc::new("System Settings");
        ss.values
            .insert("log_api_requests".into(), Some("1".into()));
        ss.values.insert("time_zone".into(), Some("UTC".into()));
        ctx.system_settings = Arc::new(ss);
        ctx.set_user("user_limited@example.com", Some("System User".into()));
        log_api_request(&mut ctx).await.unwrap();
        log_api_request(&mut ctx).await.unwrap();
        let q = queued(&ctx).await;
        assert_eq!(q.len(), 2);
        let v: Json = serde_json::from_str(&q[0]).unwrap();
        let keys: Vec<&str> = v.as_object().unwrap().keys().map(String::as_str).collect();
        assert_eq!(
            keys,
            [
                "name",
                "owner",
                "creation",
                "modified",
                "modified_by",
                "docstatus",
                "idx",
                "path",
                "method",
                "user"
            ]
        );
        assert_eq!(v["name"], Json::Null);
        assert_eq!(v["owner"], "user_limited@example.com");
        assert_eq!(v["user"], "user_limited@example.com");
        assert_eq!(v["path"], "/api/resource/KT Simple");
        assert_eq!(v["method"], "POST");
        assert_eq!(v["creation"], v["modified"]);
        let ts = v["modified"].as_str().unwrap();
        assert_eq!(ts.len(), 26, "{ts}");
        assert!(q[0].starts_with("{\"name\": null, \"owner\": "), "{}", q[0]);
    }

    fn echo<'a>(_ctx: &'a mut Ctx, args: crate::Args) -> BoxFuture<'a, crate::MethodResult> {
        Box::pin(async move { Ok(Some(Json::Object(args.into_map()))) })
    }

    fn pong<'a>(_ctx: &'a mut Ctx, _args: crate::Args) -> BoxFuture<'a, crate::MethodResult> {
        Box::pin(async { Ok(Some(json!("pong"))) })
    }

    /// K7: in a `current_thread` runtime, a Guest request with an HTML value of ±720 KB is sanitized on a blocking
    /// thread, so a `ping` that arrives at the same time is still answered before that sanitization is done.
    #[tokio::test(flavor = "current_thread")]
    async fn ping_still_answered_during_large_guest_sanitize() {
        let html = big_html(720 * 1024);
        let echo_spec = Arc::new(
            MethodSpec::new("frappe.test.echo", echo)
                .kwargs()
                .allow_guest(),
        );
        let started = Instant::now();
        let heavy = tokio::spawn(async move {
            let mut ctx = guest_ctx("/api/method/frappe.test.echo", form(json!({"x": html})));
            let out = call_whitelisted(&mut ctx, &echo_spec).await;
            (out, started.elapsed())
        });
        // Give the heavy request a chance to enter `spawn_blocking`.
        tokio::task::yield_now().await;
        tokio::task::yield_now().await;
        let ping_spec = MethodSpec::new("frappe.ping", pong).allow_guest();
        let mut ctx = guest_ctx("/api/method/ping", Map::new());
        let pong = call_whitelisted(&mut ctx, &ping_spec).await.unwrap();
        let ping_done = started.elapsed();
        assert_eq!(pong, Some(json!("pong")));
        assert!(
            !heavy.is_finished(),
            "heavy sanitizing had already finished before the ping was answered"
        );
        let (out, heavy_done) = heavy.await.unwrap();
        let out = out.unwrap().unwrap();
        let x = out["x"].as_str().unwrap();
        assert!(!x.contains("onclick") && !x.contains("<script>"));
        assert!(ping_done < heavy_done);
    }

    /// Tests that hold or check a process-wide allowance ([`INTAKE`], [`JSON_BUDGET`]) run one at a time.
    static BUDGETS: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

    /// Wait for `done`, at most 20 seconds. Other tasks in the test runtime run between the checks.
    async fn until(what: &str, done: impl Fn() -> bool) {
        let limit = tokio::time::Instant::now() + Duration::from_secs(20);
        while !done() {
            assert!(tokio::time::Instant::now() < limit, "{what}");
            tokio::task::yield_now().await;
        }
    }

    /// A body that waits for the large weight share releases its byte share for small bodies before it queues for the
    /// large byte share; when its turn comes the body can still be read in full and its allowance comes from the large
    /// share.
    #[tokio::test]
    async fn waiting_for_weight_without_small_byte_share() {
        let _alone = BUDGETS.lock().await;
        let list = format!("[0{}]", ",0".repeat(150_000));
        let file =
            format!("--b\r\nContent-Disposition: form-data; name=a\r\n\r\n{list}\r\n--b--\r\n");
        let idle = Duration::from_secs(60);
        for (content_type, body) in [
            ("application/json", format!("{{\"a\":{list}}}")),
            ("multipart/form-data; boundary=b", file),
        ] {
            let body = Bytes::from(body);
            let direct = make_form_dict_with_files(Some(content_type), "", &body).unwrap();
            let mut ctx = guest_ctx("/api/method/ping", Map::new());
            let value = axum::http::HeaderValue::from_static(content_type);
            ctx.request
                .headers
                .insert(axum::http::header::CONTENT_TYPE, value);
            let dir = std::env::temp_dir();
            let received = INTAKE.receive(Body::from(body.clone()), usize::MAX, idle, &dir);
            let received = received.await.unwrap();
            let bytes = INTAKE.bytes();
            let whole = bytes.available();
            let busy_bytes = bytes.take_large(usize::MAX).await.unwrap();
            let busy = JSON_BUDGET.take(JSON_VALUES_IN_FLIGHT).await.unwrap();
            let waiting = tokio::spawn(async move {
                let deadline = tokio::time::Instant::now() + idle;
                let Ok(parsed) = read_form(&mut ctx, received, deadline).await else {
                    panic!("valid body rejected");
                };
                (ctx, parsed.form_dict)
            });
            until("body not read", || bytes.available()[0] < whole[0]).await;
            until("small part still held", || bytes.available()[0] == whole[0]).await;
            drop(busy_bytes);
            until("not queued for the large part", || {
                bytes.available()[1] < whole[1]
            })
            .await;
            assert_eq!(bytes.available()[0], whole[0]);
            assert!(!waiting.is_finished());
            drop(busy);
            let (ctx, form_dict) = waiting.await.unwrap();
            assert_eq!(form_dict, direct.form_dict);
            assert_eq!(ctx.ext.get::<RequestBody>().unwrap().0, body);
            assert!(!ctx.ext.get::<BodyBudget>().unwrap().small);
            assert!(ctx.ext.get::<JsonBudget>().is_some());
            drop(ctx);
            assert_eq!(bytes.available(), whole);
        }
    }

    /// The memory allowance of a body follows the number of its copies while it is served.
    #[tokio::test]
    async fn body_quota_by_type() {
        let _alone = BUDGETS.lock().await;
        let text = "x".repeat(100_000);
        let file = format!(
            "--b\r\nContent-Disposition: form-data; name=f; filename=f\r\n\r\n{text}\r\n--b--\r\n"
        );
        let form = "application/x-www-form-urlencoded";
        for (content_type, body, copies) in [
            (form, format!("x={text}"), TEXT_BODY_COPIES),
            (
                "multipart/form-data; boundary=b",
                file,
                MULTIPART_BODY_COPIES,
            ),
        ] {
            let mut ctx = guest_ctx("/api/method/ping", Map::new());
            let value = axum::http::HeaderValue::from_static(content_type);
            ctx.request
                .headers
                .insert(axum::http::header::CONTENT_TYPE, value);
            let (len, idle) = (body.len(), Duration::from_secs(60));
            let dir = std::env::temp_dir();
            let received = INTAKE.receive(Body::from(body), len, idle, &dir);
            let received = received.await.unwrap();
            let deadline = tokio::time::Instant::now() + idle;
            assert!(read_form(&mut ctx, received, deadline).await.is_ok());
            let budget = ctx.ext.get::<BodyBudget>();
            assert_eq!(budget.map(|b| b.bytes()), Some(copies * len));
        }
    }

    /// A large JSON body is weighed and parsed outside the runtime threads, so other requests are still answered; the
    /// result equals parsing it directly, and its budget is released with the `Ctx`.
    #[tokio::test(flavor = "current_thread")]
    async fn large_json_body_on_blocking_thread() {
        let _alone = BUDGETS.lock().await;
        let body = Bytes::from(format!("{{\"a\":[0{}],\"_\":1}}", ",0".repeat(400_000)));
        let direct = make_form_dict_with_files(Some("application/json"), "", &body).unwrap();
        let idle = Duration::from_secs(60);
        let sites = std::env::temp_dir();
        let spooled = INTAKE.receive(Body::from(body.clone()), usize::MAX, idle, &sites);
        let spooled = spooled.await.unwrap();
        for received in [Received::Memory(body), spooled] {
            let is_spooled = matches!(received, Received::File(_));
            let mut ctx = guest_ctx("/api/method/ping", Map::new());
            let json = axum::http::HeaderValue::from_static("application/json");
            ctx.request
                .headers
                .insert(axum::http::header::CONTENT_TYPE, json);
            let heavy = tokio::spawn(async move {
                let deadline = tokio::time::Instant::now() + idle;
                let Ok(parsed) = read_form(&mut ctx, received, deadline).await else {
                    panic!("valid body rejected");
                };
                (ctx, parsed.form_dict)
            });
            for _ in 0..3 {
                tokio::task::yield_now().await;
            }
            assert!(
                !heavy.is_finished(),
                "a large body blocks the runtime thread"
            );
            let (ctx, form_dict) = heavy.await.unwrap();
            assert_eq!(form_dict, direct.form_dict);
            assert!(ctx.ext.get::<JsonBudget>().is_some());
            let budget = ctx.ext.get::<BodyBudget>();
            assert_eq!(budget.is_some(), is_spooled);
            drop(ctx);
            let whole = [1, 3].map(|n| JSON_VALUES_IN_FLIGHT / 4 * n);
            assert_eq!(JSON_BUDGET.available(), whole);
        }
    }

    struct NoSession;

    impl crate::SessionLayer for NoSession {
        fn resume<'a>(&'a self, _ctx: &'a mut Ctx) -> BoxFuture<'a, FrappeResult<()>> {
            Box::pin(async { Ok(()) })
        }
    }

    fn panic_fs<'a>(ctx: &'a mut Ctx, args: crate::Args) -> BoxFuture<'a, crate::MethodResult> {
        Box::pin(async move {
            let path = std::path::PathBuf::from(args.str("path").unwrap_or_default());
            std::fs::write(&path, b"isi unggahan").unwrap();
            ctx.db
                .after_rollback(karat_core::after_commit::AfterRollback::Fs(
                    karat_core::after_commit::FsUndo::Remove(path),
                ));
            panic!("test handler panic");
        })
    }

    /// Review finding G1 A-5: a handler that registers `AfterRollback::Fs(FsUndo::Remove)`, writes a file, and then
    /// panics is answered with the gunicorn 500, and the rollback runs the file action (the file is gone from disk),
    /// like `frappe.db.rollback()` in the `except` branch of `app.py:application`.
    #[tokio::test]
    async fn panic_handler_rollback_and_file_actions() {
        use tower::ServiceExt;
        let dir = std::env::temp_dir().join(format!("karat-pipeline-panic-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let write = |p: std::path::PathBuf, text: &str| {
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        };
        write(
            dir.join("sites/common_site_config.json"),
            // `redis_cache` is not a URL: without an invalidation bus, which would drop the L1 the test filled each
            // time it fails to connect.
            r#"{"db_host":"127.0.0.1","db_port":1,"default_site":"test.localhost","redis_cache":"tanpa-bus"}"#,
        );
        write(
            dir.join("sites/test.localhost/site_config.json"),
            r#"{"db_name":"karat_nodb","db_password":"x"}"#,
        );
        write(dir.join("apps/frappe/frappe/__init__.py"), "");
        let mut reg = crate::Registry::new();
        reg.method(
            MethodSpec::new("frappe.test.panic_fs", panic_fs)
                .kwargs()
                .allow_guest(),
        );
        reg.session_layer(Arc::new(NoSession));
        reg.web(crate::WebMatch::Any, |ctx| {
            Box::pin(async move { Err(ctx.not_implemented("test web page")) })
        });
        let config = crate::AppConfig {
            sites: dir.join("sites"),
            assets: dir.join("assets").into(),
            apps: dir.join("apps"),
            ..crate::AppConfig::default()
        };
        let state = AppState::new(config, reg).unwrap();
        let site = state.sites.get("test.localhost").await.unwrap();
        karat_db::singles::prime(&site, karat_core::SingleDoc::new("System Settings"));
        karat_db::singles::prime(&site, karat_core::SingleDoc::new("OAuth Settings"));
        karat_db::globals::prime_installed_apps(&site, vec!["frappe".into()]);
        let router = crate::app(state, Vec::new());
        let target = dir.join("upload.txt");
        let uri = format!("/api/method/frappe.test.panic_fs?path={}", target.display());
        let req = axum::http::Request::builder()
            .method("GET")
            .uri(uri)
            .header("host", "test.localhost")
            .body(Body::empty())
            .unwrap();
        let res = router.oneshot(req).await.unwrap();
        assert_eq!(res.status(), StatusCode::INTERNAL_SERVER_ERROR);
        let body = axum::body::to_bytes(res.into_body(), 1 << 20)
            .await
            .unwrap();
        assert!(
            String::from_utf8_lossy(&body).contains("Internal Server Error"),
            "gunicorn page"
        );
        assert!(
            !target.exists(),
            "the uploaded file is deleted by the after_rollback action"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
