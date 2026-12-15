//! Administrasi user dan izin (M5 S15, FR-DESK-9, docs/m5/users.md):
//!
//! - [`user_read`]: method baca modul `core/doctype/user/user.py` (`get_timezones`, `get_all_roles`,
//!   `get_current_user_roles`, `get_perm_info`, `has_email_account`, `get_email_awaiting`, `get_module_profile`) dan
//!   `frappe.apps.get_apps`;
//! - [`permission_manager`]: Role Permission Manager (`core/page/permission_manager/permission_manager.py`);
//! - [`impersonate`]: method dan job `user.py` milik S17 (`bulk_*_roles`, `create_contact`, `impersonate`).

pub mod account;
pub mod impersonate;
pub mod permission_manager;
pub mod user_read;

pub fn register(reg: &mut karat_http::Registry) {
    user_read::register(reg);
    permission_manager::register(reg);
    // M5 S17: bulk_add_roles/bulk_remove_roles, job create_contact/_assign_roles/_unassign_roles.
    impersonate::register(reg);
    // M5 S18: endpoint akun dan password.
    account::register(reg);
}
