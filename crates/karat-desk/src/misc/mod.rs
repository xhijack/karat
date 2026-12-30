//! Supporting Desk endpoints that are called on every page (docs/m1/misc-realtime.md, FR-DESK-1):
//!
//! - [`session_defaults`]: `get_session_default_values` (a JSON string, not an array);
//! - [`desk_page`]: `frappe.desk.desk_page.getpage` (body `docs`, without `message`);
//! - [`notification_log`]: `get_notification_logs` (`user_info` is always an object);
//! - [`route_history`]: `route_history.deferred_insert` (route history, 10 second debounce in Desk);
//! - [`user_permission`]: `get_current_user_permissions` (User Permissions of the session user);
//! - [`notifications`]: `frappe.desk.notifications.get_open_count` (form dashboard, M5 S7);
//! - [`error_log`]: the Error Log endpoints, 5xx snapshots, and global search jobs (M5 S9).
//! - [`flow_tool`]: `unavailable_tools` of the Flow Tool and Flow Agent pages (M7 K-M7-4).
//! - [`module_def`]: `get_installed_apps`, the app options in the Module Def form (M6 S9).
//! - [`country_info`]: `frappe.geo.country_info.get_country_timezone_info` (Phone control, M5 K-M5-19).
//! - [`rq_job`]: `stop_job` and `remove_failed_jobs` of the RQ Job pages (M7 K-M7-5).
//! - [`scheduler`]: scheduler status/activation, `get_custom_queues`, `execute_event`/`skip_next_execution`, the
//!   `run_scheduled_job` job (M5 S11).
//! - [`system_health_report`]: `get_job_status` of the System Health Report form (M6 K-M6-128).

pub mod country_info;
pub mod desk_page;
pub mod error_log;
pub mod flow_tool;
pub mod module_def;
pub mod notification_log;
pub mod notifications;
pub mod route_history;
pub mod rq_job;
pub mod scheduler;
pub mod session_defaults;
pub mod system_health_report;
pub mod user_permission;

pub fn register(reg: &mut karat_http::Registry) {
    session_defaults::register(reg);
    country_info::register(reg);
    desk_page::register(reg);
    error_log::register(reg);
    flow_tool::register(reg);
    module_def::register(reg);
    notification_log::register(reg);
    notifications::register(reg);
    route_history::register(reg);
    rq_job::register(reg);
    scheduler::register(reg);
    system_health_report::register(reg);
    user_permission::register(reg);
}
