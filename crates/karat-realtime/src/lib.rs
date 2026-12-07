//! Server Socket.IO dan publish event (D12 SPEC, docs/m1/misc-realtime.md).
//!
//! M1: transport dan CONNECT nyata, event stub (docs/stubs.md S-RT-01). [`Realtime`] memasang route
//! `/socket.io` (engine.io v4 polling + upgrade websocket, `pingInterval` 25000, `pingTimeout` 20000,
//! `maxPayload` 1000000) dengan namespace dinamis `/<sitename>`. CONNECT diperiksa seperti
//! `realtime/middlewares/authenticate.js` ([`auth`]) lalu identitas diambil lewat lapisan sesi `karat-auth`
//! yang sama dengan HTTP. Socket bergabung ke room `user:<user>`, `website`, dan `all` (System User).
//!
//! Komposisi (docs/m1/decisions.md, "Kontrak antar-tahap"): `karat-cli` membuat [`Realtime::new`], memasang
//! [`Realtime::routes`] sebagai route tambahan, dan memanggil [`Realtime::close`] saat shutdown (NFR-3).

pub mod auth;
pub mod server;

pub use auth::{ConnectReject, Credential};
pub use server::{Identity, REQ_PATH, Realtime, RealtimeConfig, RealtimeError};

/// Daftarkan method crate ini. M1 tidak punya method: `frappe.realtime.get_user_info` dan
/// `frappe.realtime.has_permission` hanya dipanggil server realtime eksternal (STUB S-RT-02).
pub fn register(_reg: &mut karat_http::Registry) {}
