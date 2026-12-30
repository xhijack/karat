//! The frappe.desk.* and frappe.client.* methods, boot payload, web pages.
//!
//! Composition point (docs/m1/decisions.md, "Kontrak antar-tahap"): `karat-cli` calls [`register`] and [`routes`].
//! The web pages (`/login`, `/desk`, `/desk/*`, `/website_script.js`, `website_redirects` redirects) are in [`www`]
//! and are installed as `WebMatch::Any`. The assets `/assets/**` are served by the nginx layer of `karat-http`.
//!
//! Meta methods (stage S4): `frappe.desk.form.load.getdoctype` ([`form_load`]),
//! `frappe.desk.listview.get_list_settings` ([`listview`]), `frappe.model.utils.user_settings.get/save`
//! ([`user_settings`]); the meta loader and cache are in `karat-meta`.
//!
//! REST API reads and `frappe.client` reads (stage S11 M2): [`client`] (`frappe.client.get_list`, `get_count`, `get`,
//! `get_value`, `get_single_value`, `has_permission`, `get_doc_permissions`, `get_time_zone`, `is_document_amended`)
//! and [`rest`] (handlers of the `/api/resource` and `/api/v2` endpoints, registered through `Registry::api_endpoint`).

pub mod backups;
pub mod boot;
pub mod bulk;
pub mod calendar;
pub mod client;
pub mod client_write;
pub mod customize;
pub mod deferred_insert;
pub mod delete_items;
pub mod deleted_document;
pub mod event;
pub mod export;
pub mod file_api;
pub mod file_read;
pub mod form;
pub mod form_load;
pub mod handler;
pub mod kanban;
pub mod list_layout;
pub mod listview;
pub mod masters;
pub mod misc;
pub mod nav;
pub mod preview;
pub mod print;
pub mod query_report;
pub mod reportview;
pub mod rest;
pub mod search;
pub mod setup_wizard;
pub mod timeline;
pub mod treeview;
pub mod user_admin;
pub mod user_settings;
pub mod workflow;
pub mod www;
mod xlsx;

/// Register the methods, session layer, and web pages of this crate.
pub fn register(reg: &mut karat_http::Registry) {
    www::register(reg);
    boot::versions::register(reg);
    form::register(reg);
    form_load::register(reg);
    listview::register(reg);
    misc::register(reg);
    nav::register(reg);
    reportview::register(reg);
    // M6 S13: Query Report and Rust reports.
    query_report::register(reg);
    // M6 S14: HTML printing.
    print::register(reg);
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
    // M6 S17: setup wizard.
    setup_wizard::register(reg);
    // M6 S15.
    workflow::register(reg);
    // M6 S32.
    treeview::register(reg);
    calendar::register(reg);
    event::register(reg);
    // M6 S36.
    masters::register(reg);
    // M6 s33 (K-M6-115): Kanban, list settings, preview, and restore of deleted documents.
    kanban::register(reg);
    list_layout::register(reg);
    preview::register(reg);
    deleted_document::register(reg);
}

/// DocType controllers that need Jinja or Desk data (M6 S14, S36).
pub fn register_controllers(reg: &mut karat_doc::controller::ControllerRegistry) {
    print::print_format::register_controller(reg);
    masters::register_controllers(reg);
}

/// Routes outside the Frappe request cycle.
pub fn routes() -> axum::Router<karat_http::AppState> {
    axum::Router::new()
}
