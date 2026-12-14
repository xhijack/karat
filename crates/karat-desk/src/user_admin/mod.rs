//! Administrasi user dan izin (M5 S15, FR-DESK-9, docs/m5/users.md):
//!
//! - [`user_read`]: method baca modul `core/doctype/user/user.py` (`get_timezones`, `get_all_roles`,
//!   `get_current_user_roles`, `get_perm_info`, `has_email_account`, `get_email_awaiting`, `get_module_profile`) dan
//!   `frappe.apps.get_apps`;
//! - [`permission_manager`]: Role Permission Manager (`core/page/permission_manager/permission_manager.py`).

pub mod permission_manager;
pub mod user_read;

pub fn register(reg: &mut karat_http::Registry) {
    user_read::register(reg);
    permission_manager::register(reg);
}
