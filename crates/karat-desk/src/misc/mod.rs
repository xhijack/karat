//! Endpoint pendukung Desk yang dipanggil di setiap halaman (docs/m1/misc-realtime.md, FR-DESK-1):
//!
//! - [`session_defaults`]: `get_session_default_values` (string JSON, bukan array);
//! - [`desk_page`]: `frappe.desk.desk_page.getpage` (body `docs`, tanpa `message`);
//! - [`notification_log`]: `get_notification_logs` (`user_info` selalu objek);
//! - [`route_history`]: `route_history.deferred_insert` (riwayat route, debounce 10 detik di Desk).

pub mod desk_page;
pub mod notification_log;
pub mod route_history;
pub mod session_defaults;

pub fn register(reg: &mut karat_http::Registry) {
    session_defaults::register(reg);
    desk_page::register(reg);
    notification_log::register(reg);
    route_history::register(reg);
}
