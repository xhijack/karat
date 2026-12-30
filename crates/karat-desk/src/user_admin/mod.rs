//! User and permission administration (M5 S15, FR-DESK-9, docs/m5/users.md):
//!
//! - [`user_read`]: read methods of the module `core/doctype/user/user.py` (`get_timezones`, `get_all_roles`,
//!   `get_current_user_roles`, `get_perm_info`, `has_email_account`, `get_email_awaiting`, `get_module_profile`)
//!   and `frappe.apps.get_apps`;
//! - [`permission_manager`]: Role Permission Manager (`core/page/permission_manager/permission_manager.py`);
//! - [`login_link`]: login through an email link (`www/login.py`);
//! - [`impersonate`]: the `user.py` methods and jobs of S17 (`bulk_*_roles`, `create_contact`, `impersonate`).

pub mod account;
pub mod impersonate;
pub mod login_link;
pub mod permission_manager;
pub mod user_read;

pub fn register(reg: &mut karat_http::Registry) {
    user_read::register(reg);
    permission_manager::register(reg);
    // M5 S17: bulk_add_roles/bulk_remove_roles, job create_contact/_assign_roles/_unassign_roles.
    impersonate::register(reg);
    // M5 S18: account and password endpoints.
    account::register(reg);
    login_link::register(reg);
}
