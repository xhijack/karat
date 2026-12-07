//! Server Socket.IO di proses yang sama dengan HTTP (D12 SPEC), padanan `realtime/index.js` oracle:
//! engine.io v4 (polling + upgrade websocket), namespace dinamis per site (`io.of(/^\/.*$/)`), middleware
//! `authenticate_with_frappe`, lalu `realtime/handlers.js:frappe_handlers` (room awal).
//!
//! Lookup identitas tidak lewat loopback HTTP `frappe.realtime.get_user_info` + `socketio_auth_secret` seperti
//! Node: request sintetis `GET /api/method/frappe.realtime.get_user_info` dengan `Cookie: sid=...` (atau
//! `Authorization`) dijalankan langsung melewati lapisan sesi yang dipasang di `AppState` (`karat-auth`), sehingga
//! aturan resume sesi (kedaluwarsa = Guest) sama dengan HTTP.
//!
//! Route `/socket.io` berada di luar siklus Frappe (tanpa transaksi request, CSRF, refresh cookie, atau 404 site).

use crate::auth::{self, ConnectReject, Credential};
use axum::Router;
use axum::body::Body;
use axum::extract::{Request, State};
use axum::routing::any;
use http::header::{AUTHORIZATION, COOKIE, HeaderValue};
use karat_core::{Ctx, FrappeError, RequestHead};
use karat_http::AppState;
use karat_http::site::{is_valid_site_name, site_name_from_headers};
use socketioxide::SocketIo;
use socketioxide::extract::{MaybeExtension, MaybeHttpExtension, SocketRef};
use socketioxide::handler::ConnectHandler;
use std::time::{Duration, Instant};
use tower::ServiceExt;
use tracing::Instrument;
use tracing::field::Empty;

/// Path engine.io (`path` default client socket.io dan server Node).
pub const REQ_PATH: &str = "/socket.io";

/// Path request sintetis lookup identitas (`authenticate.js`: `frappe_request(".../get_user_info")`).
const GET_USER_INFO: &str = "/api/method/frappe.realtime.get_user_info";

/// Setelan engine.io yang terlihat di paket handshake (`0{"sid",...,"pingInterval","pingTimeout","maxPayload"}`).
/// Nilai default = server Node oracle (socket.io 4.8.4: `pingInterval` 25000, `pingTimeout` 20000,
/// `maxHttpBufferSize` 1e6; `connectTimeout` 45000).
#[derive(Debug, Clone, Copy)]
pub struct RealtimeConfig {
    pub ping_interval: Duration,
    pub ping_timeout: Duration,
    pub max_payload: u64,
    pub connect_timeout: Duration,
}

impl Default for RealtimeConfig {
    fn default() -> Self {
        Self {
            ping_interval: Duration::from_millis(25_000),
            ping_timeout: Duration::from_millis(20_000),
            max_payload: 1_000_000,
            connect_timeout: Duration::from_millis(45_000),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum RealtimeError {
    #[error("pola namespace Socket.IO tidak valid: {0}")]
    Namespace(#[from] socketioxide::NsInsertError),
}

/// Identitas socket setelah middleware lolos (`socket.user`, `socket.user_type` di Node).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Identity {
    pub site: String,
    pub user: String,
    pub user_type: Option<String>,
}

/// State proses dan site hasil resolusi, ditempel di `http::Extensions` request handshake supaya middleware
/// CONNECT (yang berjalan belakangan, pada paket `40/<ns>,`) membacanya lewat `socket.req_parts()`.
#[derive(Clone)]
struct HandshakeEnv {
    state: AppState,
    /// Site request handshake bila dikenal Karat (resolusi sama dengan HTTP, FR-SITE-2).
    site: Option<String>,
}

#[derive(Debug, thiserror::Error)]
enum LookupError {
    #[error(transparent)]
    Db(#[from] karat_db::DbError),
    #[error("{}", .0.exception_line())]
    Frappe(#[from] FrappeError),
}

/// Server Socket.IO: route axum `/socket.io` dan pegangan [`SocketIo`] (shutdown, publish di M4).
pub struct Realtime {
    io: SocketIo,
    router: Router<AppState>,
}

impl std::fmt::Debug for Realtime {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Realtime").finish_non_exhaustive()
    }
}

impl Realtime {
    pub fn new(cfg: RealtimeConfig) -> Result<Self, RealtimeError> {
        let (svc, io) = SocketIo::builder()
            .req_path(REQ_PATH)
            .ping_interval(cfg.ping_interval)
            .ping_timeout(cfg.ping_timeout)
            .max_payload(cfg.max_payload)
            .connect_timeout(cfg.connect_timeout)
            .build_svc();
        // `io.of(/^\/.*$/)` + `realtime.use(authenticate)`: satu segmen sudah cukup untuk `/<sitename>`.
        io.dyn_ns("/{site}", on_connect.with(authenticate))?;
        // Namespace root Node tidak punya middleware dan menerima CONNECT (`40{"sid":...}`); Desk tidak memakainya.
        io.ns("/", async || {});

        let handler = move |State(state): State<AppState>, mut req: Request| {
            let svc = svc.clone();
            async move {
                let site = handshake_site(&state, &req);
                req.extensions_mut().insert(HandshakeEnv { state, site });
                match svc.oneshot(req).await {
                    Ok(res) => res.map(Body::new),
                    Err(never) => match never {},
                }
            }
        };
        let router = Router::new()
            .route(REQ_PATH, any(handler.clone()))
            .route("/socket.io/", any(handler.clone()))
            .route("/socket.io/{*rest}", any(handler));
        Ok(Self { io, router })
    }

    /// Route `/socket.io` (di luar siklus Frappe) untuk `karat_http::app`.
    pub fn routes(&self) -> Router<AppState> {
        self.router.clone()
    }

    /// Pegangan Socket.IO (M4: `io.of("/<site>").to(room).emit(...)`).
    pub fn io(&self) -> &SocketIo {
        &self.io
    }

    /// NFR-3: tutup semua koneksi (long-poll dijawab, websocket ditutup) sebelum server HTTP berhenti.
    pub async fn close(&self) {
        self.io.close().await;
    }
}

/// Site request handshake: `X-Frappe-Site-Name` atau Host tanpa port (sama dengan `pipeline::handle`). None bila
/// nama tidak valid atau site tidak ada, sehingga CONNECT ditolak `Invalid namespace` di dalam protokol.
fn handshake_site(state: &AppState, req: &Request) -> Option<String> {
    let authority = req.uri().authority().map(|a| a.as_str());
    let site = site_name_from_headers(req.headers(), authority, &state.server_name);
    (is_valid_site_name(&site) && state.sites.exists(&site)).then_some(site)
}

/// `authenticate_with_frappe`: namespace, Origin, kredensial, lalu identitas. Berhenti di penolakan pertama
/// (Node tidak `return` setelah `Invalid namespace`, sehingga oracle mengirim `44` lalu `40`; tidak ditiru,
/// DEV-13).
async fn authenticate(
    s: SocketRef,
    MaybeHttpExtension(env): MaybeHttpExtension<HandshakeEnv>,
) -> Result<(), ConnectReject> {
    let Some(env) = env else {
        return Err(ConnectReject::InvalidNamespace);
    };
    auth::validate_namespace(s.ns(), env.site.as_deref())?;
    let Some(site) = env.site.clone() else {
        return Err(ConnectReject::InvalidNamespace);
    };
    let headers = &s.req_parts().headers;
    auth::validate_origin(headers)?;
    let cred = auth::read_credentials(headers)?;
    let ident = traced_lookup(&env.state, &site, &cred)
        .await
        .map_err(|e| ConnectReject::Unauthorized(e.to_string()))?;
    s.extensions.insert(ident);
    Ok(())
}

/// NFR-4: CONNECT Socket.IO diproses di task socketioxide, di luar span request HTTP yang membawanya (dan lewat
/// websocket tidak ada request HTTP sama sekali), jadi lookup identitas mendapat span sendiri
/// (`socketio_connect`: site, user, jumlah query, durasi).
async fn traced_lookup(
    state: &AppState,
    site: &str,
    cred: &Credential,
) -> Result<Identity, LookupError> {
    let span = tracing::info_span!(
        "socketio_connect",
        site = %site,
        user = Empty,
        queries = 0u64,
        duration_ms = Empty,
    );
    let counter = karat_db::QueryCounter::new();
    let started = Instant::now();
    let res = counter
        .clone()
        .scope(lookup_identity(state, site, cred))
        .instrument(span.clone())
        .await;
    if let Ok(ident) = &res {
        span.record("user", ident.user.as_str());
    }
    span.record("queries", counter.get());
    span.record("duration_ms", started.elapsed().as_secs_f64() * 1000.0);
    match &res {
        Ok(_) => tracing::info!(parent: &span, "socketio_connect"),
        Err(e) => tracing::info!(parent: &span, error = %e, "socketio_connect"),
    }
    res
}

/// `frappe.realtime.get_user_info` tanpa loopback: request sintetis melewati lapisan sesi. Sid tidak dikenal atau
/// kedaluwarsa menjadi Guest (perilaku oracle), bukan error.
async fn lookup_identity(
    state: &AppState,
    site_name: &str,
    cred: &Credential,
) -> Result<Identity, LookupError> {
    let site = state.sites.get(site_name).await?;
    let system_settings = karat_db::singles::get_detached(&site, "System Settings").await?;
    let mut headers = http::HeaderMap::new();
    let (name, value) = match cred {
        Credential::Sid(sid) => (COOKIE, format!("sid={sid}")),
        Credential::Authorization(a) => (AUTHORIZATION, a.clone()),
    };
    if let Ok(v) = HeaderValue::from_str(&value) {
        headers.insert(name, v);
    }
    if let Ok(v) = HeaderValue::from_str(site_name) {
        headers.insert("x-frappe-site-name", v);
    }
    let head = RequestHead::new("GET", GET_USER_INFO, None, headers, None);
    let mut ctx = Ctx::new(site, head, state.clock.clone(), system_settings);
    ctx.ext.insert(state.paths.clone());

    let session = state.session.clone();
    let resumed = match session.resume(&mut ctx).await {
        Ok(()) => session.validate_auth(&mut ctx).await,
        Err(e) => Err(e),
    };
    // `sync_database` untuk GET: rollback (tulisan sesi kedaluwarsa sudah di-commit sendiri oleh upstream).
    let rolled_back = ctx.db.rollback_and_chain().await;
    resumed?;
    rolled_back.map_err(|e| LookupError::Db(e.into()))?;
    // `request.after_response.add(session.update)`: sesi diperpanjang seperti request HTTP biasa.
    if let Some(task) = session.finish(&mut ctx) {
        karat_http::spawn_after_response(site_name, &ctx.user, task);
    }
    Ok(Identity {
        site: site_name.to_owned(),
        user: ctx.user.clone(),
        user_type: ctx.user_type.clone(),
    })
}

/// `realtime/handlers.js:frappe_handlers`: room `user:<user>`, `website`, dan `all` untuk System User
/// (`realtime/__init__.py:get_user_room`, `get_website_room`, `get_site_room`).
async fn on_connect(s: SocketRef, MaybeExtension(ident): MaybeExtension<Identity>) {
    let Some(ident) = ident else {
        return;
    };
    tracing::debug!(site = %ident.site, user = %ident.user, sid = %s.id, "socket.io connect");
    s.join(format!("user:{}", ident.user));
    s.join("website");
    if ident.user_type.as_deref() == Some("System User") {
        s.join("all");
    }
    // STUB S-RT-01: event client (`doctype_subscribe`, `doc_subscribe`, `doc_open`, `doc_close`, `task_subscribe`,
    // `progress_subscribe`, `ping`, `flow:*`, `open_in_editor`, pasangan unsubscribe) diterima tanpa handler dan
    // diabaikan; server tidak pernah emit (M4: FR-RT-1..4).
}
