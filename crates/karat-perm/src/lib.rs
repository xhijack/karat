//! Permission evaluation for the read paths (FR-PERM-1..7, M2-D16, docs/m2/perm.md).
//!
//! Port of `frappe/permissions.py`, `share.py`, `core/doctype/user_permission/user_permission.py`, the permission parts
//! of `model/meta.py`, `model/__init__.py:get_permitted_fields`, `model/document.py` (`check_permission`,
//! `apply_fieldlevel_read_permissions`, `mask_fields`), `model/utils/mask.py`, `defaults.py` (User Permission
//! defaults), `utils/user.py:UserPermissions.build_permissions`, and the permission questions of
//! `database/query.py:Engine` (answered as data for the query engine, M2-D6).
//!
//! Crate graph (M2-D7): `core <- db <- http <- sdk <- meta <- perm <- doc <- desk`. Crates below use
//! [`bridge::Bridge`] through `karat_http::PermBridge`.
//!
//! | Module | Contents | Upstream |
//! | --- | --- | --- |
//! | [`roles`] | `get_roles`, automatic roles, `is_system_user`, `get_doctype_roles`, `only_for`, `check_app_permission` | `permissions.py:548`, `920`, `968`; `__init__.py:only_for` |
//! | [`rights`] | `std_rights`, `get_doctype_ptype_map`, `get_rights` | `permissions.py:784`, `permission_type.py` |
//! | [`role`] | [`role::RolePerms`], `get_role_permissions`, `only_has_select_perm` | `permissions.py:284`, `__init__.py:601` |
//! | [`user_perm`] | `get_user_permissions`, `filter_allowed_docs_for_doctype`, `has_user_permission`, `get_user_default`, `not_in_user_permission` | `user_permission.py:95`, `permissions.py:353`, `defaults.py` |
//! | [`share`] | `get_shared`, `get_shared_doctypes`, `_get_users` | `share.py:170` |
//! | [`check`] | `has_permission`, `has_child_permission`, `get_doc_permissions`, `has_controller_permissions` | `permissions.py:81–281, 483, 823` |
//! | [`errors`] | `check_doctype_permission`, `frappe.has_permission(throw)`, `Document.check_permission` | `permissions.py:924`, `__init__.py:613`, `document.py:636` |
//! | [`fields`] | permlevel, permitted/filterable fields, mask, `apply_fieldlevel_read_permissions` | `meta.py`, `model/__init__.py:219`, `document.py:1206`, `mask.py` |
//! | [`query`] | `PermPlan`/`DocPlan`/`CondPlan` for the query engine, [`query::PermEnv`] | `database/query.py:1499–1886` |
//! | [`hooks`] | ports of the frappe hooks of User, Notification Log, Kanban Board, ToDo, Note; D-4 for other paths | `hooks.py` |
//! | [`boot`] | `build_permissions` (17 boot lists `user.can_*`) | `utils/user.py:95–202` |
//! | [`perm_list`] | `get_all_perms`, `get_linked_doctypes`, `get_doctypes_with_custom_docperms`, `get_users_with_role` (M5 S15) | `permissions.py:536`, `601`, `765`; `utils/user.py:463` |
//! | [`bridge`] | implementation of `karat_http::PermBridge` | |
//!
//! Cache: per request in `ctx.ext` ([`cache`], M2-D4; Redis `roles`/`user_permissions`/`masked_fields` follow in
//! M3 together with the write paths that invalidate them).

pub mod boot;
pub mod bridge;
pub mod cache;
pub mod check;
pub mod errors;
pub mod fields;
pub mod hooks;
pub mod perm_list;
pub mod query;
pub mod rights;
pub mod role;
pub mod roles;
pub mod share;
pub mod user_perm;

mod sql;

pub use bridge::Bridge;
pub use check::{HasPerm, Target, get_doc_permissions, has_permission};
pub use errors::{
    check_doctype_permission, check_permission, has_permission_or_throw, permission_failure,
};
pub use query::PermEnv;
pub use role::{RolePerms, get_role_permissions};
pub use roles::get_roles;
pub use user_perm::{UserPerms, get_user_permissions};

/// User Administrator (`frappe.session.user == "Administrator"`).
pub const ADMINISTRATOR: &str = "Administrator";

/// `frappe.bold(text)`.
pub(crate) fn bold(text: &str) -> String {
    format!("<strong>{text}</strong>")
}
