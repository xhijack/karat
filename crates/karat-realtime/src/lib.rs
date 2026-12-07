//! Server Socket.IO dan publish event
//!
//! Titik komposisi (docs/m1/decisions.md, "Kontrak antar-tahap"): `karat-cli` memanggil [`register`] dan [`routes`].
//! Route `/socket.io` (di luar siklus Frappe) dikembalikan `routes()`.

/// Daftarkan method, lapisan sesi, dan halaman web crate ini.
pub fn register(_reg: &mut karat_http::Registry) {}

/// Route di luar siklus request Frappe.
pub fn routes() -> axum::Router<karat_http::AppState> {
    axum::Router::new()
}
