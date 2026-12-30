//! Socket.IO server and event publishing (D12 SPEC, docs/m1/misc-realtime.md, docs/m4/realtime.md; FR-RT-1..4).
//!
//! - [`server`]: route `/socket.io` (engine.io v4 polling + websocket upgrade, `pingInterval` 25000, `pingTimeout`
//!   20000, `maxPayload` 1000000) with dynamic namespaces `/<sitename>`. CONNECT is checked as in
//!   `realtime/middlewares/authenticate.js` ([`auth`]) and then the identity comes from the same `karat-auth` session
//!   layer as HTTP. The socket joins the rooms `user:<user>`, `website`, and `all` (System User).
//! - [`handlers`]: client events of `realtime/handlers.js` (subscribe with a permission check per subscribe,
//!   `doc_viewers`).
//! - [`publish`]: `publish_realtime` (room resolution, canonical payload) as a Redis `RealtimeSink`.
//! - [`events`]: `<db_name>|events` subscriber bridge per process to the sockets.
//! - [`methods`]: `frappe.realtime.has_permission` and `frappe.realtime.get_user_info`.
//!
//! Composition (docs/m1/decisions.md, the contract between stages; M4-D10): `karat-cli` calls [`register`] (methods and
//! publisher), creates [`Realtime::new`], installs [`Realtime::routes`] as extra routes, starts
//! [`Realtime::start_bridge`], and calls [`Realtime::close`] on shutdown (NFR-3).

pub mod auth;
pub mod events;
pub mod handlers;
pub mod methods;
pub mod publish;
pub mod server;
mod upgrade;

pub use auth::{ConnectReject, Credential};
pub use publish::{RedisSink, redis_sink};
pub use server::{Identity, REQ_PATH, Realtime, RealtimeConfig, RealtimeError};

/// Register the `frappe.realtime.*` methods and the Redis publisher (`Registry::realtime_sink`, M4-D1).
pub fn register(reg: &mut karat_http::Registry) {
    methods::register(reg);
    reg.realtime_sink(redis_sink());
}
