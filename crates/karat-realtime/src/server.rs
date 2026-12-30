//! Socket.IO server in the same process as HTTP (D12 SPEC), the counterpart of the oracle's `realtime/index.js`:
//! engine.io v4 (polling + websocket upgrade), dynamic namespaces per site (`io.of(/^\/.*$/)`), the middleware
//! `authenticate_with_frappe`, then `realtime/handlers.js:frappe_handlers` (initial rooms and event handlers,
//! [`crate::handlers`]). Events from Redis are passed on by a bridge per process ([`crate::events`],
//! [`Realtime::start_bridge`]).
//!
//! The identity lookup does not use an HTTP loopback to `frappe.realtime.get_user_info` + `socketio_auth_secret` as
//! Node does: a synthetic request `GET /api/method/frappe.realtime.get_user_info` with `Cookie: sid=...` (or
//! `Authorization`) runs directly through the session layer installed in `AppState` (`karat-auth`), so the
//! session resume rules (expired = Guest) are the same as for HTTP.
//!
//! The route `/socket.io` is outside the Frappe cycle (no request transaction, CSRF, cookie refresh, or site 404).

use crate::auth::{self, ConnectReject, Credential};
use crate::events::EventBridge;
use crate::handlers::{self, SocketEnv};
use crate::upgrade::Upgrades;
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

/// engine.io path (default `path` of the socket.io client and the Node server).
pub const REQ_PATH: &str = "/socket.io";

/// Path of the synthetic identity lookup request (`authenticate.js`: `frappe_request(".../get_user_info")`).
const GET_USER_INFO: &str = "/api/method/frappe.realtime.get_user_info";

/// engine.io settings visible in the handshake packet (`0{"sid",...,"pingInterval","pingTimeout","maxPayload"}`).
/// Default values = the oracle's Node server (socket.io 4.8.4: `pingInterval` 25000, `pingTimeout` 20000,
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
    #[error("invalid Socket.IO namespace pattern: {0}")]
    Namespace(#[from] socketioxide::NsInsertError),
}

/// Socket identity after the middleware passes (`socket.user`, `socket.user_type` in Node).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Identity {
    pub site: String,
    pub user: String,
    pub user_type: Option<String>,
}

/// Process state and the resolved site, attached to the `http::Extensions` of the handshake request so that the CONNECT
/// middleware (which runs later, on the packet `40/<ns>,`) can read it through `socket.req_parts()`.
#[derive(Clone)]
struct HandshakeEnv {
    state: AppState,
    /// Site of the handshake request when Karat knows it (same resolution as HTTP, FR-SITE-2).
    site: Option<String>,
}

/// Text `Unauthorized: ...` when the identity lookup fails (credentials rejected, user disabled, or server error).
/// `realtime/middlewares/authenticate.js:authenticate_with_frappe` (the oracle's Node server) gets a JSON
/// `get_user_info` response without the key `message` (401/500), then `message.installed_apps` throws a TypeError and
/// `catch` sends `Unauthorized: ${e}`. The original error only goes to the log `socketio_connect` (span
/// [`traced_lookup`]); the `DbError` text does not reach the client (review G2 D-1).
const LOOKUP_REJECTED: &str =
    "TypeError: Cannot read properties of undefined (reading 'installed_apps')";

#[derive(Debug, thiserror::Error)]
enum LookupError {
    #[error(transparent)]
    Db(#[from] karat_db::DbError),
    #[error("{}", .0.exception_line())]
    Frappe(#[from] FrappeError),
}

/// Socket.IO server: the axum route `/socket.io`, the handle [`SocketIo`], and the Redis event bridge of this process.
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
        // Node's `maxHttpBufferSize` applies to polling and websocket; socketioxide separates the two (websocket
        // default 64 MiB per message).
        let max_message = usize::try_from(cfg.max_payload).unwrap_or(usize::MAX);
        let (svc, io) = SocketIo::builder()
            .req_path(REQ_PATH)
            .ping_interval(cfg.ping_interval)
            .ping_timeout(cfg.ping_timeout)
            .max_payload(cfg.max_payload)
            .ws_max_message_size(max_message)
            .ws_max_frame_size(max_message)
            .connect_timeout(cfg.connect_timeout)
            .build_svc();
        // `io.of(/^\/.*$/)` + `realtime.use(authenticate)`: one segment is enough for `/<sitename>`.
        io.dyn_ns("/{site}", on_connect.with(authenticate))?;
        // Node's root namespace has no middleware and accepts CONNECT (`40{"sid":...}`); Desk does not use it.
        io.ns("/", async || {});

        let upgrades = Upgrades::default();
        let handler = move |State(state): State<AppState>, mut req: Request| {
            let (svc, upgrades) = (svc.clone(), upgrades.clone());
            async move {
                let site = handshake_site(&state, &req);
                req.extensions_mut().insert(HandshakeEnv { state, site });
                let serve = |req: Request| async move {
                    match svc.oneshot(req).await {
                        Ok(res) => res.map(Body::new),
                        Err(never) => match never {},
                    }
                };
                upgrades.run(req, serve).await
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

    /// Start the `*|events` subscriber bridge (one per process, M4-D10); `karat-cli` calls it before serving. Must be
    /// inside the tokio runtime. Calling it again replaces the old bridge.
    pub fn start_bridge(&self, state: &AppState) {
        let bridge = crate::events::start(self.io.clone(), state.clone());
        *self.lock_bridge() = Some(bridge);
    }

    /// How many times the bridge subscription has connected (0 when not started).
    pub fn bridge_connects(&self) -> u64 {
        self.lock_bridge().as_ref().map_or(0, EventBridge::connects)
    }

    fn lock_bridge(&self) -> std::sync::MutexGuard<'_, Option<EventBridge>> {
        match self.bridge.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        }
    }

    /// Route `/socket.io` (outside the Frappe cycle) for `karat_http::app`.
    pub fn routes(&self) -> Router<AppState> {
        self.router.clone()
    }

    /// Socket.IO handle (`io.of("/<site>").to(room).emit(...)`).
    pub fn io(&self) -> &SocketIo {
        &self.io
    }

    /// NFR-3: stop the bridge, then close all connections (long-polls are answered, websockets are closed) before the
    /// HTTP server stops.
    pub async fn close(&self) {
        let bridge = self.lock_bridge().take();
        drop(bridge);
        self.io.close().await;
    }
}

/// Site of the handshake request: `X-Frappe-Site-Name` or Host without the port (the same as `pipeline::handle`). None
/// when the name is invalid or the site does not exist, so that CONNECT is rejected with `Invalid namespace` inside the
/// protocol.
fn handshake_site(state: &AppState, req: &Request) -> Option<String> {
    let authority = req.uri().authority().map(|a| a.as_str());
    let site = site_name_from_headers(req.headers(), authority, &state.server_name);
    (is_valid_site_name(&site) && state.sites.exists(&site)).then_some(site)
}

/// Child namespaces whose name is not a site in the registry (R10, Node's `cleanupEmptyChildNamespaces`): removed when
/// their CONNECT is rejected, so that `io.nsps()` does not grow from random namespaces. The namespace of a valid site
/// is left alone (even when rejected because of another Host), because `delete_ns` disconnects all sockets in it; `/`
/// is never removed.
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

/// `authenticate_with_frappe`: namespace, Origin, credentials, then identity. Stops at the first rejection
/// (Node does not `return` after `Invalid namespace`, so the oracle sends `44` and then `40`; not replicated,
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

/// NFR-4: a Socket.IO CONNECT is processed in a socketioxide task, outside the span of the HTTP request that carries it
/// (and over websocket there is no HTTP request at all), so the identity lookup gets its own span (`socketio_connect`:
/// site, user, number of queries, duration).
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

/// `frappe.realtime.get_user_info` without a loopback: a synthetic request goes through the session layer. An unknown
/// or expired sid becomes Guest (oracle behaviour), not an error.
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
    if let Some(gate) = state.registry.get_migration_gate() {
        ctx.ext.insert(gate.clone());
    }
    // Upstream `get_user_info` over HTTP goes through `init_request`: read-only maintenance mode (the session is not
    // updated) or a `SessionStopped` 503, which becomes `Unauthorized` in Node (S21, S-HTTP-05). The site gate is the
    // same.
    karat_http::pipeline::setup_maintenance(&mut ctx).await?;

    let session = state.session.clone();
    let resumed = match session.resume(&mut ctx).await {
        Ok(()) => session.validate_auth(&mut ctx).await,
        Err(e) => Err(e),
    };
    // `sync_database` for GET: rollback (upstream has already committed the writes of an expired session itself).
    let rolled_back = ctx.db.rollback_and_chain().await;
    resumed?;
    rolled_back.map_err(|e| LookupError::Db(e.into()))?;
    // `request.after_response.add(session.update)`: the session is extended as by an ordinary HTTP request.
    if let Some(task) = session.finish(&mut ctx) {
        karat_http::spawn_after_response(site_name, &ctx.user, task);
    }
    Ok(Identity {
        site: site_name.to_owned(),
        user: ctx.user.clone(),
        user_type: ctx.user_type.clone(),
    })
}

/// `realtime/handlers.js:frappe_handlers`: the rooms `user:<user>`, `website`, and `all` for a System User
/// (`realtime/__init__.py:get_user_room`, `get_website_room`, `get_site_room`), then the event handlers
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
