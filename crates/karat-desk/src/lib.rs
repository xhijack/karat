//! Method frappe.desk.* dan frappe.client.*, boot payload, halaman web.
//!
//! Titik komposisi (docs/m1/decisions.md, "Kontrak antar-tahap"): `karat-cli` memanggil [`register`] dan [`routes`].
//! Halaman web (`/login`, `/desk`, `/desk/*`, `/website_script.js`, redirect `website_redirects`) ada di [`www`]
//! dan dipasang sebagai `WebMatch::Any`. Aset `/assets/**` dilayani lapisan nginx `karat-http`.
//!
//! Method meta (tahap S4): `frappe.desk.form.load.getdoctype` ([`form_load`]),
//! `frappe.desk.listview.get_list_settings` ([`listview`]), `frappe.model.utils.user_settings.get/save`
//! ([`user_settings`]); loader dan cache meta ada di `karat-meta`.
//!
//! REST API baca dan `frappe.client` baca (tahap S11 M2): [`client`] (`frappe.client.get_list`, `get_count`, `get`,
//! `get_value`, `get_single_value`, `has_permission`, `get_doc_permissions`, `get_time_zone`, `is_document_amended`)
//! dan [`rest`] (handler endpoint `/api/resource` dan `/api/v2`, didaftarkan lewat `Registry::api_endpoint`).

pub mod backups;
pub mod boot;
pub mod bulk;
pub mod client;
pub mod client_write;
pub mod customize;
pub mod deferred_insert;
pub mod delete_items;
pub mod export;
pub mod file_api;
pub mod file_read;
pub mod form;
pub mod form_load;
pub mod handler;
pub mod listview;
pub mod misc;
pub mod nav;
pub mod reportview;
pub mod rest;
pub mod search;
pub mod timeline;
pub mod user_admin;
pub mod user_settings;
pub mod www;

/// Daftarkan method, lapisan sesi, dan halaman web crate ini.
pub fn register(reg: &mut karat_http::Registry) {
    www::register(reg);
    form::register(reg);
    form_load::register(reg);
    listview::register(reg);
    misc::register(reg);
    nav::register(reg);
    reportview::register(reg);
    export::register(reg);
    client::register(reg);
    client_write::register(reg);
    delete_items::register(reg);
    bulk::register(reg);
    file_api::register(reg);
    file_read::register(reg);
    rest::register(reg);
    search::register(reg);
    timeline::register(reg);
    user_settings::register(reg);
    user_admin::register(reg);
    customize::register(reg);
    deferred_insert::register(reg);
    // M5 S22: `/backups*`, method page backups, job `delete_downloadable_backups`.
    backups::register(reg);
}

/// Route di luar siklus request Frappe.
pub fn routes() -> axum::Router<karat_http::AppState> {
    axum::Router::new()
}
