//! Server Socket.IO di proses yang sama dengan HTTP (D12 SPEC), padanan `realtime/index.js` oracle:
//! engine.io v4 (polling + upgrade websocket), namespace dinamis per site (`io.of(/^\/.*$/)`), middleware
//! `authenticate_with_frappe`, lalu `realtime/handlers.js:frappe_handlers` (room awal dan handler event,
//! [`crate::handlers`]). Event dari Redis diteruskan bridge per proses ([`crate::events`], [`Realtime::start_bridge`]).
//!
//! Lookup identitas tidak lewat loopback HTTP `frappe.realtime.get_user_info` + `socketio_auth_secret` seperti
//! Node: request sintetis `GET /api/method/frappe.realtime.get_user_info` dengan `Cookie: sid=...` (atau
//! `Authorization`) dijalankan langsung melewati lapisan sesi yang dipasang di `AppState` (`karat-auth`), sehingga
//! aturan resume sesi (kedaluwarsa = Guest) sama dengan HTTP.
//!
//! Route `/socket.io` berada di luar siklus Frappe (tanpa transaksi request, CSRF, refresh cookie, atau 404 site).

use crate::auth::{self, ConnectReject, Credential};
use crate::events::EventBridge;
use crate::handlers::{self, SocketEnv};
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
use std::sync::Mutex;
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

/// Teks `Unauthorized: ...` saat lookup identitas gagal (kredensial ditolak, user nonaktif, atau galat server).
/// `realtime/middlewares/authenticate.js:authenticate_with_frappe` (server Node oracle) menerima respons
/// `get_user_info` JSON tanpa key `message` (401/500), lalu `message.installed_apps` melempar TypeError dan
/// `catch` mengirim `Unauthorized: ${e}`. Galat asli hanya masuk log `socketio_connect` (span
/// [`traced_lookup`]); teks `DbError` tidak sampai ke klien (review G2 D-1).
const LOOKUP_REJECTED: &str =
    "TypeError: Cannot read properties of undefined (reading 'installed_apps')";

#[derive(Debug, thiserror::Error)]
enum LookupError {
    #[error(transparent)]
    Db(#[from] karat_db::DbError),
    #[error("{}", .0.exception_line())]
    Frappe(#[from] FrappeError),
}

/// Server Socket.IO: route axum `/socket.io`, pegangan [`SocketIo`], dan bridge event Redis proses ini.
pub struct Realtime {
    io: SocketIo,
    router: Router<AppState>,
    bridge: Mutex<Option<EventBridge>>,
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
        Ok(Self {
            io,
            router,
            bridge: Mutex::new(None),
        })
    }

    /// Mulai bridge pelanggan `*|events` (satu per proses, M4-D10); dipanggil `karat-cli` sebelum melayani. Wajib di
    /// dalam runtime tokio. Pemanggilan ulang mengganti bridge lama.
    pub fn start_bridge(&self, state: &AppState) {
        let bridge = crate::events::start(self.io.clone(), state.clone());
        *self.lock_bridge() = Some(bridge);
    }

    /// Berapa kali langganan bridge tersambung (0 bila belum dimulai).
    pub fn bridge_connects(&self) -> u64 {
        self.lock_bridge().as_ref().map_or(0, EventBridge::connects)
    }

    fn lock_bridge(&self) -> std::sync::MutexGuard<'_, Option<EventBridge>> {
        match self.bridge.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        }
    }

    /// Route `/socket.io` (di luar siklus Frappe) untuk `karat_http::app`.
    pub fn routes(&self) -> Router<AppState> {
        self.router.clone()
    }

    /// Pegangan Socket.IO (`io.of("/<site>").to(room).emit(...)`).
    pub fn io(&self) -> &SocketIo {
        &self.io
    }

    /// NFR-3: hentikan bridge, lalu tutup semua koneksi (long-poll dijawab, websocket ditutup) sebelum server HTTP
    /// berhenti.
    pub async fn close(&self) {
        let bridge = self.lock_bridge().take();
        drop(bridge);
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

/// Namespace anak yang namanya bukan site di registri (R10, `cleanupEmptyChildNamespaces` Node): dihapus saat
/// CONNECT-nya ditolak, supaya `io.nsps()` tidak tumbuh oleh namespace acak. Namespace site yang sah dibiarkan (walau
/// ditolak karena Host lain), karena `delete_ns` memutus semua socket di dalamnya; `/` tidak pernah dihapus.
fn cleanup_namespace(io: &SocketIo, state: &AppState, ns: &str) {
    let name = ns.strip_prefix('/').unwrap_or(ns);
    if name.is_empty() {
        return;
    }
    if is_valid_site_name(name) && state.sites.exists(name) {
        return;
    }
    io.delete_ns(ns);
}

/// `authenticate_with_frappe`: namespace, Origin, kredensial, lalu identitas. Berhenti di penolakan pertama
/// (Node tidak `return` setelah `Invalid namespace`, sehingga oracle mengirim `44` lalu `40`; tidak ditiru,
/// DEV-13).
async fn authenticate(
    s: SocketRef,
    io: SocketIo,
    MaybeHttpExtension(env): MaybeHttpExtension<HandshakeEnv>,
) -> Result<(), ConnectReject> {
    let Some(env) = env else {
        return Err(ConnectReject::InvalidNamespace);
    };
    if let Err(e) = auth::validate_namespace(s.ns(), env.site.as_deref()) {
        cleanup_namespace(&io, &env.state, s.ns());
        return Err(e);
    }
    let Some(site) = env.site.clone() else {
        return Err(ConnectReject::InvalidNamespace);
    };
    let headers = &s.req_parts().headers;
    auth::validate_origin(headers)?;
    let cred = auth::read_credentials(headers)?;
    let ident = traced_lookup(&env.state, &site, &cred)
        .await
        .map_err(|_| ConnectReject::Unauthorized(LOOKUP_REJECTED.into()))?;
    s.extensions.insert(SocketEnv::new(
        env.state.clone(),
        site,
        ident.user.clone(),
        cred,
    ));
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
    // `get_user_info` upstream lewat HTTP melewati `init_request`: mode maintenance baca-saja (sesi tidak diperbarui)
    // atau `SessionStopped` 503 yang di Node menjadi `Unauthorized` (S21, S-HTTP-05).
    karat_http::pipeline::setup_maintenance(&mut ctx)?;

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
/// (`realtime/__init__.py:get_user_room`, `get_website_room`, `get_site_room`), lalu handler event
/// ([`handlers::install`]).
async fn on_connect(s: SocketRef, MaybeExtension(ident): MaybeExtension<Identity>) {
    let Some(ident) = ident else {
        return;
    };
    tracing::debug!(site = %ident.site, user = %ident.user, sid = %s.id, "socket.io connect");
    s.join(crate::publish::user_room(&ident.user));
    s.join(crate::publish::WEBSITE_ROOM);
    if ident.user_type.as_deref() == Some("System User") {
        s.join(crate::publish::SITE_ROOM);
    }
    handlers::install(&s);
}
