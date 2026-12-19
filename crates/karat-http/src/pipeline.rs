//! Satu request, urutan persis `frappe/app.py:application`:
//!
//! 1. `init_request`: resolusi site (404 HTML Werkzeug bila tidak dikenal), config, `is_ajax`, maintenance
//!    mode, batas body, `make_form_dict`, lalu (selain OPTIONS) `HTTPRequest` lewat [`SessionLayer::resume`].
//! 2. `validate_auth`.
//! 3. Dispatch: OPTIONS -> kosong; `form_dict.cmd` -> RPC lama; `/api/` -> `api.handle`; `/backups`,
//!    `/.well-known/` -> D-4; `/private/files/` -> `download_private_file` ([`crate::files`]); GET/HEAD/POST ->
//!    halaman web; selain itu `NotFound`.
//! 4. Exception: `handle_exception` (JSON atau HTML) lalu rollback. `HTTPException` Werkzeug (NotFound) dijawab
//!    halaman Werkzeug.
//! 5. Sukses: `sync_database` (commit untuk POST/PUT/DELETE/PATCH atau `flags.commit`, selain itu rollback),
//!    lalu `SessionLayer::finish` dijadwalkan setelah respons.
//! 6. `process_response`: Cache-Control default, `WWW-Authenticate`, header kustom, cookie, lalu header CORS
//!    ([`crate::cors::set_cors_headers`]).
//!
//! [`SessionLayer::resume`]: crate::session::SessionLayer::resume

use crate::api::route::{self, Matched};
use crate::bridge::{ApiArgs, Endpoint};
use crate::form::{FormError, FormNoneKey, RequestFiles, make_form_dict_with_files};
use crate::gunicorn;
use crate::pymodule::{self, Lookup};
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
use http_body_util::BodyExt;
use karat_core::{Ctx, ExcType, FrappeError, FrappeResult, MsgPrint, RequestHead, Site};
use serde_json::Value as Json;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;
use tracing::Instrument;

/// `auth.py:UNSAFE_HTTP_METHODS`.
pub const UNSAFE_HTTP_METHODS: [&str; 4] = ["POST", "PUT", "DELETE", "PATCH"];

/// Batas body default (`request.max_content_length = cint(conf.max_file_size) or 25 * 1024 * 1024`, G15).
pub const DEFAULT_MAX_CONTENT_LENGTH: usize = 25 * 1024 * 1024;

/// Hasil dispatch yang sukses.
enum Outcome {
    /// `build_response("json")`.
    Json,
    /// Respons jadi (OPTIONS, halaman web).
    Raw(Response),
}

/// Kegagalan dispatch.
enum Failure {
    /// Exception Frappe: `handle_exception`.
    Frappe(FrappeError),
    /// `werkzeug.exceptions.HTTPException`: `e.get_response(environ)`.
    Http(Response),
}

impl From<FrappeError> for Failure {
    fn from(e: FrappeError) -> Self {
        Failure::Frappe(e)
    }
}

/// Handler axum untuk semua request yang tidak ditangkap route lain.
///
/// Siklus request berjalan di task sendiri (RF2-2): upstream adalah aplikasi WSGI (`app.py:application` di bawah
/// gunicorn) yang selalu menyelesaikan request, termasuk `sync_database` (commit), walau klien sudah memutus
/// koneksi. Bila hyper men-drop future handler ini karena klien pergi, task tetap berjalan sampai selesai.
/// Setelah body diterima, respons yang belum siap dalam `proxy_read_timeout` dijawab 504 halaman nginx
/// (`frappe.conf`), sementara task tetap menyelesaikan request seperti worker gunicorn `gthread` (SEC-5).
pub async fn handle(State(state): State<AppState>, req: Request) -> Response {
    // O5 (K-M5-58): request penanda harness difftest menunggu task terdaftar lain selesai lalu menulis baris
    // penanda, sebelum siklusnya sendiri didaftarkan (hanya dengan env `KARAT_LOG_BARRIER=1`).
    if let Some(id) = crate::log_barrier::requested(req.headers()) {
        crate::log_barrier::mark(&id).await;
    }
    let span = tracing::Span::current();
    // Task baru tidak mewarisi task-local: penghitung query span request (NFR-4) dipasang ulang.
    let counter = karat_db::QueryCounter::current().unwrap_or_default();
    let proxy_read = state.timeouts.proxy_read;
    let (body_read_tx, body_read_rx) = tokio::sync::oneshot::channel();
    // Terdaftar di `tasks`: shutdown menunggu siklus ini selesai walau klien sudah pergi (NFR-3, RF2-4).
    let mut task = crate::tasks::spawn(
        counter
            .scope(cycle(state, req, body_read_tx))
            .instrument(span),
    );
    let finished = |joined: Result<Response, tokio::task::JoinError>| match joined {
        Ok(res) => res,
        Err(e) => {
            // Padanan exception yang lolos dari WSGI app: halaman 500 gunicorn.
            tracing::error!(error = %e, "task request gagal");
            gunicorn::internal_error()
        }
    };
    // `proxy_read_timeout` dihitung setelah nginx selesai menerima body (dikirim utuh ke gunicorn).
    tokio::select! {
        joined = &mut task => return finished(joined),
        _ = body_read_rx => {}
    }
    match tokio::time::timeout(proxy_read, &mut task).await {
        Ok(joined) => finished(joined),
        Err(_) => {
            tracing::warn!(
                timeout_s = proxy_read.as_secs(),
                "respons melewati proxy_read_timeout, dijawab 504; request tetap berjalan"
            );
            crate::nginx::error_page(StatusCode::GATEWAY_TIMEOUT)
        }
    }
}

/// Satu siklus `application`: site, `run`, `sync_database`, respons. `body_read` dikirim setelah body request
/// selesai dibaca (atau dibuang bila request berhenti lebih dulu).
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
    let head = RequestHead::new(
        parts.method.as_str(),
        parts.uri.path(),
        parts.uri.query(),
        parts.headers,
        remote,
    );
    let span = tracing::Span::current();

    // init_request: site.
    let site_name = resolve_site_name(&head, authority.as_deref(), &state.server_name);
    span.record("site", site_name.as_str());
    if !is_valid_site_name(&site_name) || !state.sites.exists(&site_name) {
        // `IncorrectSitePath` (subkelas NotFound). Nama ilegal di upstream berakhir 500 gunicorn (bug);
        // Karat menjawab 404 yang sama (DEV-6).
        return site_not_found(&state, &site_name);
    }
    let site = match state.sites.get(&site_name).await {
        Ok(site) => site,
        Err(e) => {
            tracing::error!(error = %e, site = %site_name, "gagal memuat site");
            return finish_plain(werkzeug::internal_error());
        }
    };
    // Belum ada transaksi request: cache dingin dibaca lewat koneksi sendiri yang langsung dilepas (RF2-1).
    let system_settings = match karat_db::singles::get_detached(&site, "System Settings").await {
        Ok(s) => s,
        Err(e) => {
            tracing::error!(error = %e, site = %site_name, "gagal membaca System Settings");
            return finish_plain(werkzeug::internal_error());
        }
    };
    let mut ctx = Ctx::new(site.clone(), head, state.clock.clone(), system_settings);
    ctx.ext.insert(state.paths.clone());
    crate::bridge::install(&state.registry, &mut ctx);
    crate::api::Dispatcher::install(&state, &mut ctx);

    // Temuan review G1 A-5: panic di mana pun dalam siklus (handler, `handle_exception`, `sync_database`) dijawab
    // seperti exception yang lolos dari `application` (500 gunicorn), tetapi sesudah rollback penuh termasuk item
    // `after_rollback` (`AfterRollback::Fs`, M4-D9; DEV-40: Karat selalu rollback sebelum respons). Tanpa ini unwind
    // men-drop `Ctx` beserta antreannya: sqlx me-rollback transaksi, tetapi berkas unggahan tertinggal di disk.
    // Upstream: exception apa pun berujung `frappe.db.rollback()` yang menjalankan `after_rollback`
    // (`frappe/app.py:application`, `frappe/database/database.py:Database.rollback`).
    let caught = CatchUnwind::new(respond(
        &state, &mut ctx, &site, &site_name, body, body_read,
    ))
    .await;
    match caught {
        Ok(res) => res,
        Err(panic) => {
            tracing::error!(
                panic = %panic_message(panic.as_ref()),
                path = %ctx.request.path,
                "panic di siklus request; rollback lalu 500"
            );
            rollback(&state, &mut ctx).await;
            gunicorn::internal_error()
        }
    }
}

/// `futures::FutureExt::catch_unwind` tanpa dependency: panic saat `poll` future dalam dikembalikan sebagai `Err`.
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

/// Teks payload panic (`&str` atau `String`), untuk log.
fn panic_message(panic: &(dyn std::any::Any + Send)) -> &str {
    panic
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| panic.downcast_ref::<String>().map(String::as_str))
        .unwrap_or("<payload panic bukan teks>")
}

/// Bagian `cycle` setelah `Ctx` dibangun: `run`, `sync_database` atau `handle_exception` + rollback, lalu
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
    let result = run(state, ctx, body, body_read).await;
    // NFR-4: user setelah autentikasi (juga untuk jalur keluar karena commit gagal di bawah).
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
                // Upstream: exception di blok `else` lolos ke gunicorn sebagai 500 polos.
                tracing::error!(error = %e, "commit/rollback akhir request gagal");
                return gunicorn::internal_error();
            }
        },
        Err(Failure::Http(res)) => {
            rollback(state, ctx).await;
            (res, None)
        }
        // `form_dict` ber-key `None` (bagian multipart tanpa `name`): `handle_exception` → `log_error_snapshot`
        // (status >= 500) → `SiteContextFilter.filter` → `sanitized_dict` melempar `TypeError` lagi dari blok
        // `except`, jadi exception lolos ke gunicorn seperti cabang `uncaught`.
        Err(Failure::Frappe(err))
            if err.uncaught
                || (ctx.ext.get::<FormNoneKey>().is_some() && err.http_status_code() >= 500) =>
        {
            // `handle_exception` sendiri gagal (`report_error`): exception lolos dari `application` sebelum
            // `db.rollback`, `log_request`, dan `process_response`; gunicorn menjawab tanpa respons Frappe.
            tracing::error!(exc_type = err.exc.name(), error = %err, path = %ctx.request.path, "exception lolos ke server");
            rollback(state, ctx).await;
            return gunicorn::internal_error();
        }
        Err(Failure::Frappe(err)) => match handle_exception(state, ctx, err).await {
            Ok(res) => {
                rollback(state, ctx).await;
                (res, None)
            }
            Err(e) => {
                // Exception di dalam `handle_exception` (mis. render `ErrorPage` gagal, 429 tanpa rate limiter):
                // lolos dari `application` seperti di atas.
                tracing::error!(exc_type = e.exc.name(), error = %e, path = %ctx.request.path, "exception lolos ke server");
                rollback(state, ctx).await;
                return gunicorn::internal_error();
            }
        },
    };

    let oauth = oauth_resource_metadata(site, res.status()).await;
    let now = state.clock.now_utc();
    process_response(Some(ctx), &mut res, oauth, now);
    // `DEFAULT_AFTER_RESPONSE_CALLBACKS`: `frappe.rate_limiter.update` (`conf.rate_limit`, M5 S8). Upstream berjalan
    // sesudah respons terkirim dan galatnya hanya dicatat; Karat menjalankannya sebelum respons dikembalikan (satu
    // `INCRBY`, hanya bila limiter terpasang) dengan durasi yang sama dengan header (`record_request_end` sekali).
    if let Some(limiter) = ctx.ext.get::<crate::rate_limiter::RateLimiter>()
        && let Err(e) = limiter.update(&ctx.site.cache, now).await
    {
        tracing::error!(error = %e, "rate_limiter.update gagal");
    }
    // `process_response` -> `set_cors_headers` (S-HTTP-13 CORS di-port, S14).
    crate::cors::set_cors_headers(ctx, &mut res);
    // `X-Accel-Redirect` `send_private_file` dilayani lapisan nginx sesudah respons Frappe lengkap (M4 S11). Hanya
    // respons ber-penanda yang menyentuh path site (jalur panas lain tanpa alokasi).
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

/// 404 Werkzeug untuk site tidak dikenal. Bila `developer_mode` di common config, daftar site ditambahkan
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

/// `frappe.utils.get_sites()`: direktori (bukan symlink) yang punya `site_config.json`, terurut.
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

/// `is_oauth_metadata_enabled("resource")`, hanya dibaca untuk respons 401/403. Dipanggil setelah transaksi
/// request ditutup (commit/rollback), jadi cache dingin boleh dibaca lewat koneksi sendiri.
async fn oauth_resource_metadata(site: &Site, status: StatusCode) -> bool {
    if status != StatusCode::UNAUTHORIZED && status != StatusCode::FORBIDDEN {
        return false;
    }
    match karat_db::singles::get_detached(site, "OAuth Settings").await {
        Ok(doc) => doc.truthy("show_protected_resource_metadata"),
        Err(e) => {
            tracing::warn!(error = %e, "gagal membaca OAuth Settings");
            false
        }
    }
}

/// Bagian `try` dari `application`: `init_request` setelah site, `validate_auth`, dispatch.
async fn run(
    state: &AppState,
    ctx: &mut Ctx,
    body: Body,
    body_read: tokio::sync::oneshot::Sender<()>,
) -> Result<Outcome, Failure> {
    // conf.maintenance_mode (`app.py:init_request` 203-207).
    setup_maintenance(ctx)?;

    // request.max_content_length lalu make_form_dict.
    let limit = max_content_length(ctx);
    let declared = ctx
        .request
        .header("content-length")
        .and_then(|v| v.trim().parse::<usize>().ok());
    if declared.is_some_and(|n| n > limit) {
        return Err(Failure::Http(werkzeug::too_large()));
    }
    // nginx oracle `client_max_body_size 50m` lebih dulu: body chunked yang melewatinya dijawab 413 nginx, walau
    // `max_content_length` (System Settings `max_file_size` > 50) lebih besar (K-G3-8). `Content-Length` > 50 MiB
    // sudah ditolak `nginx::front`.
    let nginx_first = limit > crate::nginx::CLIENT_MAX_BODY_SIZE;
    let read_limit = limit.min(crate::nginx::CLIENT_MAX_BODY_SIZE);
    let bytes = match read_body(body, read_limit, state.timeouts.client_body).await {
        Ok(b) => b,
        Err(BodyError::Timeout) => {
            // nginx `client_body_timeout`: request diakhiri (oracle menutup koneksi tanpa respons, DEV-17).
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
    };
    let _ = body_read.send(());
    // M3-D11: body mentah untuk `get_request_form_data` v1 dan upload (tanpa salinan, `Bytes` berbagi buffer).
    ctx.ext.insert(RequestBody(bytes.clone()));
    // `request.form`/`request.files` (multipart FR-API-7, M4 S10): `RequestEntityTooLarge` (`max_form_parts`) lolos
    // sebagai halaman 413 Werkzeug dari `init_request`.
    let parsed = match make_form_dict_with_files(
        ctx.request.header("content-type"),
        &ctx.request.query,
        &bytes,
    ) {
        Ok(parsed) => parsed,
        Err(FormError::Frappe(e)) => return Err(e.into()),
        Err(FormError::TooLarge) => return Err(Failure::Http(werkzeug::too_large())),
    };
    ctx.form_dict = parsed.form_dict;
    ctx.ext.insert(RequestFiles(parsed.files));
    if parsed.none_key {
        ctx.ext.insert(FormNoneKey);
    }

    let method = ctx.request.method.clone();
    if method != "OPTIONS" {
        state.session.resume(ctx).await?;
    }
    // Hook `before_request` frappe (`hooks.py`, urutan: `recorder.record`, `monitor.start`, `rate_limiter.apply`,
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
        // `utils/response.py:download_backup` (FR-CLI-9, M5 S22; `app.py:application` 136-137, `/backups` dan
        // `/backupsx`) dan `download_private_file` (FR-API-6, M4 S11) untuk semua method: handler
        // `WebMatch::Prefix("/backups")` dari `karat_desk::backups` dan `WebMatch::Prefix("/private/files/")` dari
        // `karat_desk::file_read`. `Forbidden` (penanda `files::HttpException`) dijawab seperti `HTTPException`
        // (`e.get_response`, lalu rollback).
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
        // Hanya dilayani lewat https; Karat selalu http.
        return Err(Failure::Http(werkzeug::not_found(
            werkzeug::NOT_FOUND_DESCRIPTION,
        )));
    }
    if path.starts_with("/.well-known/") && method == "GET" {
        // STUB S-HTTP-06.
        return Err(ctx.not_implemented(format!("route {path}")).into());
    }
    if matches!(method.as_str(), "GET" | "HEAD" | "POST") {
        // `website.serve.get_response()`: `AppState::new` menolak registry tanpa renderer `WebMatch::Any`, jadi
        // selalu ada handler.
        return match state.registry.web_handler(&path) {
            Some(handler) => web(handler, ctx).await,
            None => Err(FrappeError::internal(RegistryError::MissingWebRenderer).into()),
        };
    }
    Err(Failure::Http(werkzeug::not_found(
        werkzeug::NOT_FOUND_DESCRIPTION,
    )))
}

/// Kunci config `allow_reads_during_maintenance` (`app.py:init_request`).
pub const ALLOW_READS_DURING_MAINTENANCE: &str = "allow_reads_during_maintenance";

/// Mode maintenance `app.py:init_request` 203-207 (M5 S21, S-HTTP-05 bagian M5, FR-CLI-10):
///
/// ```python
/// if frappe.local.conf.maintenance_mode:
///     if frappe.local.conf.get("allow_reads_during_maintenance", True):
///         setup_read_only_mode()
///     else:
///         raise frappe.SessionStopped("Session Stopped")
/// ```
///
/// Bawaan v16 (kunci tidak ada) adalah mode baca-saja ([`setup_read_only_mode`]); kunci yang ada dengan nilai falsy
/// Python (`0`, `false`, `null`, `""`) menjawab `SessionStopped` 503. Dipanggil sebelum query pertama `ctx.db`
/// (upstream: sesudah `frappe.connect`, sebelum `make_form_dict`). Juga dipakai jalur yang membangun `Ctx` request
/// di luar siklus ini (lookup identitas Socket.IO, padanan `frappe.realtime.get_user_info` lewat HTTP di upstream).
/// `conf.read_from_replica` tetap D-4 di [`before_request`] (S-HTTP-13), jadi `connect_replica()` tidak pernah
/// tercapai.
pub fn setup_maintenance(ctx: &mut Ctx) -> FrappeResult<()> {
    let conf = &ctx.site.config;
    // STUB S-HTTP-05: mode maintenance hanya dari `maintenance_mode` di config (`karat set-config`,
    // `karat set-maintenance-mode`); deteksi versi app tertinggal saat serve (FR-CLI-12) belum ada.
    if !conf.truthy("maintenance_mode") {
        return Ok(());
    }
    // `conf.get(key, True)`: kunci tidak ada = True; ada = truthiness Python nilainya (`null` -> None, falsy).
    let allow_reads = !conf.0.contains_key(ALLOW_READS_DURING_MAINTENANCE)
        || conf.truthy(ALLOW_READS_DURING_MAINTENANCE);
    if !allow_reads {
        return Err(FrappeError::new(ExcType::SessionStopped, "Session Stopped"));
    }
    setup_read_only_mode(ctx);
    Ok(())
}

/// `app.py:setup_read_only_mode` 224-239 tanpa replika: `frappe.flags.read_only = True` lalu
/// `frappe.db.begin(read_only=True)`. Di Karat `Tx` dipasang mode baca-saja ([`karat_core::tx::Tx::set_read_only`]):
/// setiap transaksi request berikutnya, termasuk sesudah commit tengah request, dibuka `START TRANSACTION READ ONLY`,
/// dan tulisan dijawab `InReadOnlyMode` 503 (MariaDB 1792, `database.py:sql`). Efek `flags.read_only` lain sudah ada
/// di crate pemiliknya (sesi tidak diperbarui/dihapus, `bootinfo.read_only`, `log_error` ditunda, `track_seen`,
/// Notification Log/Settings, `ErrorLog.onload`, cache dasbor, `read_only_mode` konteks web). `Ctx` job/after-commit
/// yang diturunkan dari `ctx` mewarisi mode ini ([`inherit_read_only`]).
pub fn setup_read_only_mode(ctx: &mut Ctx) {
    ctx.flags.read_only = true;
    ctx.db.set_read_only(true);
}

/// Wariskan mode baca-saja `from` (maintenance, [`setup_read_only_mode`]) ke `Ctx` turunan `to` (after-commit, job
/// in-process). Upstream menjalankan callback after-commit di proses dan koneksi yang sama dengan request, dengan
/// `frappe.flags.read_only` masih terpasang dan transaksi berikutnya baca-saja (`database.py:commit` -> `begin()`),
/// jadi tulisan DB di callback itu gagal `InReadOnlyMode` (dicatat `run_after_transaction_callbacks`). `Ctx` turunan
/// Karat memakai koneksi pool sendiri, sehingga mode ini wajib disalin agar jalur itu tidak menulis.
pub fn inherit_read_only(from: &Ctx, to: &mut Ctx) {
    if from.flags.read_only || from.db.is_read_only() {
        setup_read_only_mode(to);
    }
}

/// Hook `before_request` frappe (`hooks.py:before_request`) yang dijalankan `init_request` untuk semua method:
///
/// - `frappe.monitor.start` (`conf.monitor`: log transaksi `monitor.json.log` dan header `X-Frappe-Request-Id`),
///   `conf.enable_frappe_logger` (`app.py:log_request`, logger `frappe.web`), dan `conf.read_from_replica`
///   (`setup_read_only_mode`, `frappe.read_only`: koneksi replika) belum di-port; truthy dijawab D-4 (S-HTTP-13,
///   pengecualian biaya bernama U4b) karena diabaikan berarti header, log, dan pemisahan baca berbeda diam-diam.
/// - `frappe.rate_limiter.apply` (`conf.rate_limit`: kuota waktu request per window di Redis,
///   `TooManyRequestsError` 429, header `X-RateLimit-*`): [`crate::rate_limiter`] (M5 S8, FR-AUTH-7). Limiter yang
///   berhasil dibuat dipasang di `ctx.ext` sebelum `apply` menolak, seperti `frappe.local.rate_limiter`.
/// - `oauth2.set_cors_for_privileged_requests`: [`crate::cors`].
async fn before_request(ctx: &mut Ctx) -> FrappeResult<()> {
    if ctx.site.config.truthy("monitor") {
        // STUB S-HTTP-13: monitor, logger request, dan replika belum di-port.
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
    for (key, fitur) in [
        (
            "enable_frappe_logger",
            "enable_frappe_logger (app.log_request, logger frappe.web)",
        ),
        (
            "read_from_replica",
            "read_from_replica (koneksi replika, frappe.read_only)",
        ),
    ] {
        if ctx.site.config.truthy(key) {
            // STUB S-HTTP-13: monitor, logger request, dan replika belum di-port.
            return Err(ctx.not_implemented(fitur));
        }
    }
    crate::cors::set_cors_for_privileged_requests(ctx).await
}

/// `request.max_content_length` (`frappe/app.py:init_request` 209-214). Path yang diawali
/// `/api/method/upload_file` memakai `frappe.core.api.file.get_max_file_size()`: `cint(System Settings
/// max_file_size) * 1 MiB or cint(conf.max_file_size) or 25 MiB` (temuan review G2 C-5); path lain (termasuk
/// `/api/v2/method/upload_file` dan `/api/method/frappe.handler.upload_file`) `cint(conf.max_file_size) or 25 MiB`.
/// System Settings dibaca dari salinan request (`ctx.system_settings`, `frappe.get_system_settings`). Nilai negatif
/// (truthy di Python) menjadi batas 0: setiap body berisi ditolak 413.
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

/// Kegagalan membaca body request.
enum BodyError {
    /// Melewati `max_content_length`.
    TooLarge,
    /// Tidak ada data selama `client_body_timeout`.
    Timeout,
    /// Koneksi terputus atau encoding body rusak.
    Read,
}

/// `request.get_data()` dengan batas ukuran (`to_bytes` + `Limited`) dan batas jeda antar potongan seperti nginx
/// `client_body_timeout` ("between two successive read operations"), bukan batas total.
async fn read_body(mut body: Body, limit: usize, idle: Duration) -> Result<Bytes, BodyError> {
    let mut buf: Vec<u8> = Vec::new();
    loop {
        let frame = match tokio::time::timeout(idle, body.frame()).await {
            Err(_) => return Err(BodyError::Timeout),
            Ok(None) => break,
            Ok(Some(Err(_))) => return Err(BodyError::Read),
            Ok(Some(Ok(frame))) => frame,
        };
        if let Ok(data) = frame.into_data() {
            if buf.len().saturating_add(data.len()) > limit {
                return Err(BodyError::TooLarge);
            }
            buf.extend_from_slice(&data);
        }
    }
    Ok(Bytes::from(buf))
}

async fn web(handler: WebHandler, ctx: &mut Ctx) -> Result<Outcome, Failure> {
    Ok(Outcome::Raw(handler(ctx).await?))
}

/// `utils/response.py:build_response("json")` di akhir `handler.handle`/`api.handle`, di dalam blok `try`
/// `application` (sebelum `sync_database`): `frappe.response.type` yang dipasang handler
/// ([`response::set_response_type`]) menang atas `json`. Tipe `page` (`as_page`) dirender renderer website
/// dengan [`PageRequest::Route`]; tipe lain dibangun [`response::build_typed`].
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

/// Panggil renderer website umum untuk [`PageRequest`] yang sudah dipasang di `ctx.ext`.
async fn render_page(state: &AppState, ctx: &mut Ctx) -> Result<Outcome, Failure> {
    // Hanya `WebMatch::Any` yang membaca `PageRequest`; path kosong tidak pernah cocok dengan route `Exact`/`Prefix`
    // yang tidak kosong.
    match state.registry.web_handler("") {
        Some(handler) => web(handler, ctx).await,
        None => Err(FrappeError::internal(RegistryError::MissingWebRenderer).into()),
    }
}

/// `frappe.form_dict.cmd` bila truthy, sebagai teks.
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

/// `frappe.api.handle(request)` untuk prefix `/api`, `/api/v1`, `/api/v2` (`API_URL_MAP`, `strict_slashes`
/// False, `merge_slashes` False): `bind_to_environ().match()`, `NotFound` -> `DoesNotExistError` tanpa pesan,
/// `MethodNotAllowed` lolos sebagai halaman werkzeug 405, lalu `data = endpoint(**arguments)` ->
/// `frappe.response["data"]` bila bukan `None`.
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
        // `frappe.ping` dipanggil langsung (tanpa cek whitelist dan metode HTTP).
        Endpoint::V2Ping => Some(Json::String("pong".into())),
        // `api/v2.py:login`: login terjadi implisit (`auth.py` hanya untuk `/api/method/login`), tidak berbuat apa pun.
        Endpoint::V2Login => None,
        // Endpoint yang men-splat `form_dict` sebelum pemeriksaan apa pun: `api/v1.py:document_list`
        // (`frappe.call(frappe.client.get_list, doctype, **frappe.form_dict)`), `api/v1.py:create_doc`
        // (`get_request_form_data` jatuh ke `form_dict`, lalu `frappe.get_doc(data)`), `api/v2.py:create_doc`
        // (`frappe.new_doc(doctype, **data)`), `api/v2.py:count` (`reportview.py:get_count` -> `execute(**args)`), dan
        // rule `run_doc_method` (`frappe.call(run_doc_method, **frappe.form_dict)`). Dengan key `None` semuanya gagal
        // `TypeError` sebelum menulis (diverifikasi ke oracle). `execute_doc_method` v1/v2 memeriksa dokumen,
        // whitelist, dan izin lebih dulu (cek splat di `karat-desk` `rest/v1.rs`/`rest/v2.rs`), `handle_rpc_call`
        // ber-doctype lewat [`call_whitelisted`]. Batas: untuk `count`, galat `validate_args` (417) yang mendahului
        // splat di upstream dijawab 500 di sini.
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
    // `if data is not None: frappe.response["data"] = data`: None Python = `null` JSON (QRY2-1).
    if let Some(data) = data.filter(|d| !d.is_null()) {
        ctx.response.insert("data".into(), data);
    }
    build_response(state, ctx).await
}

/// Endpoint REST tanpa handler terdaftar (D-4 sempit, routing tetap nyata).
/// Kunci antrean `deferred_insert` API Request Log (`frappe/deferred_insert.py:queue_prefix` + doctype).
const API_REQUEST_LOG_QUEUE: &str = "insert_queue_for_API Request Log";

/// `frappe/api/__init__.py:handle` 47-56: bila `frappe.get_system_settings("log_api_requests")`, dokumen
/// `API Request Log` baru (`path`, `user` sesi, `method`) dikirim lewat `Document.deferred_insert`: sesudah
/// `set_user_and_timestamp`, `json.dumps(doc.get_valid_dict(convert_dates_to_str=True, ignore_virtual=True))` di-`RPUSH`
/// ke `insert_queue_for_API Request Log` (urutan kunci meta oracle: kolom bawaan lalu `path`, `method`, `user`;
/// `modified`/`creation` = `frappe.utils.now()` zona System Settings, enam digit mikrodetik). Job `save_to_db` yang
/// memindahkannya ke DB belum ada (S-MISC-04, M5); oracle juga scheduler mati, jadi tidak ada beda DB maupun HTTP.
/// Redis tidak terjangkau: upstream `deferred_insert` mengiterasi key dict (str), `insert_record` gagal
/// `record.update` dan hanya mencatat log, request berlanjut.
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
            tracing::warn!(error = %e, "Redis Karat tidak terjangkau saat deferred_insert API Request Log");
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
            // STUB S-HTTP-19: server MCP (`frappe/mcp`), keputusan U4 (M7 dinilai).
            ctx.not_implemented("/api/v2/mcp")
        }
        // Endpoint baca didaftarkan `karat-desk` (`karat serve` selalu memasangnya); registry tanpa crate itu adalah
        // kesalahan komposisi, seperti renderer website yang hilang.
        other => FrappeError::internal(RegistryError::MissingApiEndpoint(other)),
    }
}

/// `frappe/handler.py:handle`.
async fn handler_handle(state: &AppState, ctx: &mut Ctx, cmd: &str) -> FrappeResult<()> {
    if cmd == "login" {
        // Login dikerjakan lapisan sesi (`LoginManager` di `HTTPRequest`).
        return Ok(());
    }
    // `if data is not None: frappe.response["message"] = data`: None Python = `null` JSON (QRY2-1, mis.
    // `frappe.client.get_value` kolom NULL, `get_single_value` field kosong).
    if let Some(data) = execute_cmd(state, ctx, cmd).await?.filter(|d| !d.is_null()) {
        ctx.response.insert("message".into(), data);
    }
    Ok(())
}

/// `frappe/handler.py:execute_cmd`.
async fn execute_cmd(state: &AppState, ctx: &mut Ctx, cmd: &str) -> FrappeResult<Option<Json>> {
    let cmd = state.registry.resolve_override(cmd).to_owned();
    // DEV-4: Server Script tipe API tidak dicari.
    let spec = get_attr(state, ctx, &cmd, Rpc::V1).await?;
    if spec.unchecked {
        // `if method != run_doc_method: is_whitelisted(method); is_valid_http_method(method)`.
        crate::form::splat_form_dict(ctx)?;
        let args = spec.bind(&ctx.form_dict)?;
        return (spec.handler)(ctx, args).await;
    }
    call_whitelisted(ctx, &spec).await
}

/// `is_whitelisted(method)`, `is_valid_http_method(method)`, lalu `frappe.call(method, **frappe.form_dict)`.
async fn call_whitelisted(ctx: &mut Ctx, spec: &MethodSpec) -> FrappeResult<Option<Json>> {
    is_whitelisted(ctx, spec)?;
    // Ekor `is_whitelisted` (sanitasi Guest) dipisah karena bisa berjalan di thread blocking (K7).
    sanitize_guest_form_dict(ctx, spec).await?;
    if !spec.methods.allows(&ctx.request.method) {
        return Err(ctx.permission_error());
    }
    crate::form::splat_form_dict(ctx)?;
    // `frappe.call(method, **form_dict)`: validasi tipe, `@rate_limit` (M5 S8, FR-AUTH-7), lalu binding argumen.
    let args = crate::rate_limit::bind_checked(ctx, spec).await?;
    (spec.handler)(ctx, args).await
}

/// `api/v2.py:handle_rpc_call(method)` setelah path lengkap (lihat [`crate::api::rpc_v2`]).
pub(crate) async fn rpc_v2(
    state: &AppState,
    ctx: &mut Ctx,
    method: &str,
) -> FrappeResult<Option<Json>> {
    let method = state.registry.resolve_override(method).to_owned();
    // DEV-4: Server Script tipe API (`_api`) tidak dicari.
    let spec = get_attr(state, ctx, &method, Rpc::V2).await?;
    call_whitelisted(ctx, &spec).await
}

/// Versi jalur RPC: menentukan pemuatan fungsi dan teks `Failed to get method ...`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Rpc {
    /// `handler.py:get_attr`: tanpa titik = `globals()` milik `frappe/handler.py`; pesan `Failed to get method for
    /// command {cmd} with {e}`.
    V1,
    /// `frappe.get_attr` langsung (app = segmen pertama, juga tanpa titik); pesan `Failed to get method {method}
    /// with {e}`.
    V2,
}

/// `handler.py:get_attr` (v1) atau `frappe.get_attr` (v2), dibungkus `Failed to get method ...`.
async fn get_attr(
    state: &AppState,
    ctx: &mut Ctx,
    cmd: &str,
    rpc: Rpc,
) -> FrappeResult<Arc<MethodSpec>> {
    if cmd.contains('.') || rpc == Rpc::V2 {
        let app = cmd.split('.').next().unwrap_or("");
        let installed = karat_db::globals::installed_apps(&ctx.site, &mut ctx.db).await?;
        if !installed.iter().any(|a| a == app) {
            let inner = ctx.throw(
                ExcType::AppNotInstalledError,
                format!("App {app} is not installed"),
            );
            return Err(failed_to_get_method(ctx, cmd, &inner.message, rpc));
        }
    }
    if let Some(spec) = state.registry.get(cmd)
        && (rpc == Rpc::V1 || cmd.contains('.'))
    {
        return Ok(spec.clone());
    }
    let (module, attr) = match cmd.rsplit_once('.') {
        Some((m, a)) => (m, a),
        None if rpc == Rpc::V2 => ("", cmd),
        None => ("frappe.handler", cmd),
    };
    let found = pymodule::lookup(&state.apps, module, attr);
    let exists = matches!(found, Lookup::Function { .. } | Lookup::Other);
    if !exists {
        let reason = if cmd.contains('.') || rpc == Rpc::V2 {
            found.error_text().unwrap_or_default()
        } else {
            // `globals()[cmd]` milik `frappe/handler.py` -> KeyError, `str(e) == "'cmd'"`.
            format!("'{cmd}'")
        };
        return Err(failed_to_get_method(ctx, cmd, &reason, rpc));
    }
    Err(unported(ctx, cmd, module, attr, found))
}

/// Fungsi ada di source upstream tetapi tidak terdaftar di registry Karat. Pemeriksaan `is_whitelisted` dan
/// `is_valid_http_method` tetap dijalankan dengan argumen dekoratornya, sehingga 403 sama dengan oracle;
/// yang lolos dijawab D-4.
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

/// Pesan `is_whitelisted` untuk fungsi yang tidak boleh dipanggil.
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

/// `frappe/__init__.py:is_whitelisted` sampai pemeriksaan whitelist (480-496); sanitasi Guest sesudahnya ada di
/// [`sanitize_guest_form_dict`].
fn is_whitelisted(ctx: &mut Ctx, spec: &MethodSpec) -> FrappeResult<()> {
    if spec.unchecked {
        // Fungsi tanpa dekorator: `method not in whitelisted` untuk semua user (dan bukan `in whitelisted`, jadi
        // tanpa `SessionExpired`).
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

/// Total panjang nilai string bertag HTML (`has_html_tags`) di `form_dict` yang di atasnya sanitasi Guest berjalan
/// di thread blocking (K7, ADR 0005). ammonia pada teks bertag ratusan KB memakan CPU ratusan milidetik; di bawah
/// ambang ini biayanya kecil dibanding perpindahan thread.
const GUEST_SANITIZE_BLOCKING_BYTES: usize = 64 * 1024;

/// Batas sanitasi Guest yang berjalan bersamaan di thread blocking: `std::thread::available_parallelism()` (1 bila
/// tidak diketahui), supaya body Guest besar yang datang serentak tidak menghabiskan pool blocking tokio (dipakai
/// juga hash password) dan tidak memakai lebih dari jumlah core.
static GUEST_SANITIZE_PERMITS: std::sync::LazyLock<Arc<tokio::sync::Semaphore>> =
    std::sync::LazyLock::new(|| {
        let permits = std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get);
        Arc::new(tokio::sync::Semaphore::new(permits))
    });

/// Ekor `frappe/__init__.py:is_whitelisted` (498-503): sesi Guest dan method tanpa `xss_safe` mengganti setiap
/// nilai `str` `form_dict` dengan `sanitize_html(value)` sebelum `is_valid_http_method`
/// ([`karat_core::html::sanitize_guest_form_dict`], `RecursionError` pertama menghentikan proses, DEV-28). Nilai
/// bertag di atas [`GUEST_SANITIZE_BLOCKING_BYTES`] disanitasi lewat `spawn_blocking` dengan
/// [`GUEST_SANITIZE_PERMITS`]; `form_dict` dipindah ke sana lalu dikembalikan.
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

/// Panjang total nilai string bertag HTML.
fn html_bytes(form_dict: &serde_json::Map<String, Json>) -> usize {
    form_dict
        .values()
        .filter_map(Json::as_str)
        .filter(|s| karat_core::html::has_html_tags(s))
        .map(str::len)
        .sum()
}

/// Sanitasi `form_dict` langsung atau di thread blocking; keduanya memberi hasil yang sama (diuji).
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
    let task = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        let res = karat_core::html::sanitize_guest_form_dict(&mut form_dict);
        (form_dict, res)
    });
    match task.await {
        Ok((form_dict, res)) => (form_dict, res.map_err(FrappeError::from)),
        // Panic di thread blocking: request gagal 500, `form_dict` tidak dipakai lagi.
        Err(e) => (serde_json::Map::new(), Err(FrappeError::internal(e))),
    }
}

/// `app.py:application` cabang `except`: `HTTPException` werkzeug dari dalam endpoint (mis. `NotFound("Method x
/// not found")` dari `Document.is_whitelisted`) dijawab `e.get_response()` (HTML, walau klien meminta JSON);
/// selain itu `handle_exception(e)` yang dibungkus `permissions.py:handle_does_not_exist_error`. `Err` bila
/// `handle_exception` sendiri gagal (exception lolos ke gunicorn).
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
    // `if http_status_code >= 500 or frappe.conf.developer_mode: log_error_snapshot(e)` (M5 S9, S-HTTP-12 dihapus):
    // sesudah respons JSON dibangun, sebelum halaman HTML. D-4 Karat (`NotImplementedError` 501) bukan exception
    // upstream, jadi tidak di-snapshot (hanya log proses dan `Karat M1:`).
    let developer_mode = ctx
        .site
        .config
        .get("developer_mode")
        .is_some_and(karat_core::pystr::truthy);
    if (status >= 500 || developer_mode) && err.exc != ExcType::NotImplementedError {
        error_snapshot(ctx, &err).await;
    }
    if let Some(response) = response {
        return Ok(response);
    }
    if err.exc == ExcType::NotImplementedError {
        // D-4 Karat (bukan exception upstream): halaman 501 minimal dengan pesan `Karat M1:`, bukan `ErrorPage`
        // "Uncaught Exception" yang menyembunyikan pesannya dari Guest (traceback tidak diizinkan).
        return Ok(response::not_implemented_page(&err));
    }
    html_error_page(state, ctx, &err, status).await
}

/// `utils/error.py:log_error_snapshot(e)` milik `karat-doc` (penulis Error Log tunggal, M5-D16 a), didaftarkan lewat
/// [`register_error_snapshot`] oleh komposisi (`karat_desk::misc::error_log::register`): `karat-doc` bergantung pada
/// crate ini, jadi tidak bisa dipanggil langsung.
pub type ErrorSnapshotFn =
    for<'a> fn(&'a mut Ctx, &'a FrappeError) -> karat_core::BoxFuture<'a, ()>;

static ERROR_SNAPSHOT: std::sync::OnceLock<ErrorSnapshotFn> = std::sync::OnceLock::new();

/// Daftarkan penulis snapshot Error Log 5xx (sekali per proses; panggilan berikutnya diabaikan).
pub fn register_error_snapshot(f: ErrorSnapshotFn) {
    let _ = ERROR_SNAPSHOT.set(f);
}

/// Jalankan snapshot terdaftar. Tanpa penyedia (uji crate ini tanpa komposisi) hanya dicatat; snapshot tidak pernah
/// menggagalkan respons (upstream menelan galat snapshot dengan `logger.error`).
async fn error_snapshot(ctx: &mut Ctx, err: &FrappeError) {
    match ERROR_SNAPSHOT.get().copied() {
        Some(f) => f(ctx, err).await,
        None => tracing::warn!(
            exc_type = err.exc.name(),
            "snapshot Error Log tanpa penyedia (karat-doc belum terpasang)"
        ),
    }
}

/// Cabang non-JSON `app.py:handle_exception`: `utils/response.py:handle_session_stopped` (halaman `message` 503
/// lewat `respond_as_web_page`) atau `ErrorPage(http_status_code, title, message).render()` dengan judul dan pesan
/// per status (401, 403, 404, selain itu "Server Error"/"Uncaught Exception"). 429: `rate_limiter.respond()`
/// (`Response("Too Many Requests", status=429)` bila limiter `conf.rate_limit` menolak request ini; M5 S8), selain
/// itu None, jadi exception lolos ke server (mis. `@rate_limit` tanpa `conf.rate_limit`). Render yang gagal karena
/// D-4 dijawab halaman 501 minimal dengan pesan `Karat M1:` supaya tetap terlihat.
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
            "The system is being updated. Please refresh again after a few moments.",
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
            tracing::warn!(error = %e, status, "halaman error tidak bisa dirender (D-4)");
            Ok(response::not_implemented_page(&e))
        }
        Err(Failure::Frappe(e)) => Err(e),
    }
}

/// `app.py:sync_database` untuk jalur sukses, lalu antrean after-commit yang sudah siap (M3-D4): juga bila commit
/// akhir gagal, karena item dari commit di tengah handler tetap harus jalan.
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

/// `frappe.db.rollback()` jalur error, lalu antrean after-commit yang sudah siap sebelum error (commit di tengah
/// handler) dan item `after_rollback` (M3-D4).
async fn rollback(state: &AppState, ctx: &mut Ctx) {
    if let Err(e) = ctx.db.rollback_and_chain().await {
        tracing::error!(error = %e, "rollback gagal");
    }
    crate::after_commit::run_ready_in(state, ctx).await;
}

/// Body mentah request (M3-D11), disimpan [`run`] di `ctx.ext` sebelum `make_form_dict`.
#[derive(Debug, Clone)]
pub struct RequestBody(pub Bytes);

/// Body mentah request; kosong bila tidak ada (OPTIONS ditolak sebelum dibaca, uji tanpa pipeline).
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
    use std::time::Instant;

    #[test]
    fn pola_tag_html() {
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
    fn pola_tag_html_linear() {
        // SEC-2: `<a` berulang tanpa `>` dulu memindai sisa teks untuk setiap `<`.
        let s = "<a".repeat(1 << 20);
        let started = std::time::Instant::now();
        assert!(!has_html_tags(&s));
        assert!(has_html_tags(&format!("{s}>")));
        assert!(started.elapsed() < std::time::Duration::from_secs(2));
    }

    fn form(v: Json) -> Map<String, Json> {
        v.as_object().cloned().unwrap_or_default()
    }

    /// Nilai bertag ±`n` byte (atribut event dan `<script>` dibuang ammonia).
    fn big_html(n: usize) -> String {
        let unit = "<p onclick=\"x()\">a <b>b</b> &amp; <script>z</script><i>c</i></p>";
        unit.repeat(n / unit.len() + 1)
    }

    /// K7: jalur `spawn_blocking` dan jalur langsung memberi `form_dict` dan hasil yang sama, termasuk
    /// `RecursionError` pertama yang menghentikan sanitasi (nilai sesudahnya tidak disentuh, DEV-28).
    #[tokio::test]
    async fn sanitasi_blocking_sama_dengan_langsung() {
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
        // Pool lazy tidak pernah tersambung dalam uji ini.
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

    /// Ctx uji untuk `path` dengan config site `conf` dan System Settings `max_file_size` = `ss` (None: tidak ada).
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

    /// Temuan review G2 C-5 (`frappe/app.py:init_request` 209-214, `core/api/file.py:get_max_file_size`): hanya
    /// path yang diawali `/api/method/upload_file` memakai System Settings (MiB), lalu conf, lalu 25 MiB.
    #[tokio::test]
    async fn batas_body_upload_file_dari_system_settings() {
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
            // `startswith`: path lain yang berawalan sama juga memakai System Settings.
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
            // cint(-1) truthy: batas negatif berarti setiap body berisi ditolak.
            (up, json!({}), Some("-1"), 0),
            ("/api/method/ping", json!({"max_file_size": -5}), None, 0),
        ];
        for (path, conf, ss, want) in cases {
            let ctx = limit_ctx(path, conf.clone(), ss);
            assert_eq!(max_content_length(&ctx), want, "{path} {conf} {ss:?}");
        }
    }

    /// S-HTTP-13 (S14): `monitor`, `enable_frappe_logger`, dan `read_from_replica` truthy dijawab D-4 di
    /// `before_request`; nilai falsy (`0`, `""`, `[]`) dan config tanpa key itu lolos. `rate_limit` di-port M5 S8
    /// ([`before_request_conf_rate_limit`]).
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

    /// M5 S8 (`frappe/rate_limiter.py:apply`): `conf.rate_limit` truthy memasang `RateLimiter` di `ctx.ext`; bentuk salah
    /// menjadi exception Python (`KeyError`/`TypeError`) tanpa limiter; request yang ditolak tetap meninggalkan limiter
    /// (header `Retry-After` di `process_response`) dan menjawab `TooManyRequestsError` 429.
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
        // Jumlah durasi di jendela ini melewati 1 detik: request berikutnya (cache yang sama) ditolak.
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

    /// S-HTTP-08 (S14, `api/__init__.py:handle` 47-56): `log_api_requests` System Settings mengantrekan satu
    /// API Request Log per request `/api` ke `insert_queue_for_API Request Log` (teks `json.dumps` urutan oracle);
    /// tanpa setelan tidak ada antrean.
    #[tokio::test]
    async fn log_api_requests_mengantre_deferred_insert() {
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

    /// K7: di runtime `current_thread`, request Guest dengan nilai HTML ±720 KB disanitasi di thread blocking,
    /// jadi `ping` yang datang bersamaan tetap dijawab sebelum sanitasi itu selesai.
    #[tokio::test(flavor = "current_thread")]
    async fn ping_tetap_dijawab_selama_sanitasi_guest_besar() {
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
        // Beri kesempatan request berat masuk ke `spawn_blocking`.
        tokio::task::yield_now().await;
        tokio::task::yield_now().await;
        let ping_spec = MethodSpec::new("frappe.ping", pong).allow_guest();
        let mut ctx = guest_ctx("/api/method/ping", Map::new());
        let pong = call_whitelisted(&mut ctx, &ping_spec).await.unwrap();
        let ping_done = started.elapsed();
        assert_eq!(pong, Some(json!("pong")));
        assert!(
            !heavy.is_finished(),
            "sanitasi berat sudah selesai sebelum ping dijawab"
        );
        let (out, heavy_done) = heavy.await.unwrap();
        let out = out.unwrap().unwrap();
        let x = out["x"].as_str().unwrap();
        assert!(!x.contains("onclick") && !x.contains("<script>"));
        assert!(ping_done < heavy_done);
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
            panic!("handler uji panic");
        })
    }

    /// Temuan review G1 A-5: handler yang mendaftarkan `AfterRollback::Fs(FsUndo::Remove)`, menulis berkas, lalu
    /// panic dijawab 500 gunicorn, dan rollback menjalankan aksi berkas (berkas hilang dari disk), seperti
    /// `frappe.db.rollback()` di cabang `except` `app.py:application`.
    #[tokio::test]
    async fn panic_handler_rollback_dan_aksi_berkas() {
        use tower::ServiceExt;
        let dir = std::env::temp_dir().join(format!("karat-pipeline-panic-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let write = |p: std::path::PathBuf, text: &str| {
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        };
        write(
            dir.join("sites/common_site_config.json"),
            r#"{"db_host":"127.0.0.1","db_port":1,"default_site":"test.localhost"}"#,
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
            Box::pin(async move { Err(ctx.not_implemented("halaman web uji")) })
        });
        let config = crate::AppConfig {
            sites: dir.join("sites"),
            assets: dir.join("assets"),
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
            "halaman gunicorn"
        );
        assert!(
            !target.exists(),
            "berkas unggahan dihapus aksi after_rollback"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
