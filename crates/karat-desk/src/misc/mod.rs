//! Endpoint pendukung Desk yang dipanggil di setiap halaman (docs/m1/misc-realtime.md, FR-DESK-1):
//!
//! - [`session_defaults`]: `get_session_default_values` (string JSON, bukan array);
//! - [`desk_page`]: `frappe.desk.desk_page.getpage` (body `docs`, tanpa `message`);
//! - [`notification_log`]: `get_notification_logs` (`user_info` selalu objek);
//! - [`route_history`]: `route_history.deferred_insert` (riwayat route, debounce 10 detik di Desk);
//! - [`user_permission`]: `get_current_user_permissions` (User Permission session user);
//! - [`notifications`]: `frappe.desk.notifications.get_open_count` (dashboard form, M5 S7);
//! - [`error_log`]: endpoint Error Log, snapshot 5xx, dan job global search (M5 S9).

pub mod desk_page;
pub mod error_log;
pub mod notification_log;
pub mod notifications;
pub mod route_history;
pub mod session_defaults;
pub mod user_permission;

pub fn register(reg: &mut karat_http::Registry) {
    session_defaults::register(reg);
    desk_page::register(reg);
    error_log::register(reg);
    notification_log::register(reg);
    notifications::register(reg);
    route_history::register(reg);
    user_permission::register(reg);
}
