//! Method frappe.desk.* dan frappe.client.*, boot payload, halaman web.
//!
//! Titik komposisi (docs/m1/decisions.md, "Kontrak antar-tahap"): `karat-cli` memanggil [`register`] dan [`routes`].
//! Halaman web (`/login`, `/desk`, `/desk/*`, `/website_script.js`, redirect `website_redirects`) ada di [`www`]
//! dan dipasang sebagai `WebMatch::Any`. Aset `/assets/**` dilayani lapisan nginx `karat-http`.

pub mod www;

/// Daftarkan method, lapisan sesi, dan halaman web crate ini.
pub fn register(reg: &mut karat_http::Registry) {
    www::register(reg);
}

/// Route di luar siklus request Frappe.
pub fn routes() -> axum::Router<karat_http::AppState> {
    axum::Router::new()
}
