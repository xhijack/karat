//! Server Socket.IO dan publish event (D12 SPEC, docs/m1/misc-realtime.md, docs/m4/realtime.md; FR-RT-1..4).
//!
//! - [`server`]: route `/socket.io` (engine.io v4 polling + upgrade websocket, `pingInterval` 25000, `pingTimeout`
//!   20000, `maxPayload` 1000000) dengan namespace dinamis `/<sitename>`. CONNECT diperiksa seperti
//!   `realtime/middlewares/authenticate.js` ([`auth`]) lalu identitas diambil lewat lapisan sesi `karat-auth` yang
//!   sama dengan HTTP. Socket bergabung ke room `user:<user>`, `website`, dan `all` (System User).
//! - [`handlers`]: event client `realtime/handlers.js` (subscribe dengan cek izin per subscribe, `doc_viewers`).
//! - [`publish`]: `publish_realtime` (resolusi room, payload kanonis) sebagai `RealtimeSink` Redis.
//! - [`events`]: bridge pelanggan `<db_name>|events` per proses ke socket.
//! - [`methods`]: `frappe.realtime.has_permission` dan `frappe.realtime.get_user_info`.
//!
//! Komposisi (docs/m1/decisions.md, "Kontrak antar-tahap"; M4-D10): `karat-cli` memanggil [`register`] (method dan
//! penerbit), membuat [`Realtime::new`], memasang [`Realtime::routes`] sebagai route tambahan, memulai
//! [`Realtime::start_bridge`], dan memanggil [`Realtime::close`] saat shutdown (NFR-3).

pub mod auth;
pub mod events;
pub mod handlers;
pub mod methods;
pub mod publish;
pub mod server;

pub use auth::{ConnectReject, Credential};
pub use publish::{RedisSink, redis_sink};
pub use server::{Identity, REQ_PATH, Realtime, RealtimeConfig, RealtimeError};

/// Daftarkan method `frappe.realtime.*` dan penerbit Redis (`Registry::realtime_sink`, M4-D1).
pub fn register(reg: &mut karat_http::Registry) {
    methods::register(reg);
    reg.realtime_sink(redis_sink());
}
