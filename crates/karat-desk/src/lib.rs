//! Method frappe.desk.* dan frappe.client.*, boot payload, halaman web.
//!
//! Titik komposisi (docs/m1/decisions.md, "Kontrak antar-tahap"): `karat-cli` memanggil [`register`] dan [`routes`].
//! Halaman web (`/login`, `/desk`, `/desk/*`, `/website_script.js`, redirect `website_redirects`) ada di [`www`]
//! dan dipasang sebagai `WebMatch::Any`. Aset `/assets/**` dilayani lapisan nginx `karat-http`.
//!
//! Method meta (tahap S4): `frappe.desk.form.load.getdoctype` ([`form_load`]),
//! `frappe.desk.listview.get_list_settings` ([`listview`]), `frappe.model.utils.user_settings.get/save`
//! ([`user_settings`]); loader dan cache meta ada di `karat-meta`.

pub mod boot;
pub mod deferred_insert;
pub mod form;
pub mod form_load;
pub mod listview;
pub mod misc;
pub mod reportview;
pub mod user_settings;
pub mod www;

/// Daftarkan method, lapisan sesi, dan halaman web crate ini.
pub fn register(reg: &mut karat_http::Registry) {
    www::register(reg);
    form::register(reg);
    form_load::register(reg);
    listview::register(reg);
    misc::register(reg);
    reportview::register(reg);
    user_settings::register(reg);
}

/// Route di luar siklus request Frappe.
pub fn routes() -> axum::Router<karat_http::AppState> {
    axum::Router::new()
}
