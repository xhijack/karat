//! Cache permission per request di `ctx.ext` (M2-D4, docs/m2/perm.md 7.6).
//!
//! Padanan `frappe.local.role_permissions` (per request) dan cache Redis upstream `roles`, `user_permissions`,
//! `masked_fields::`, `get_doctype_ptype_map` (`site_cache`), `server_script_map` (`client_cache`). Di M2 semuanya
//! hidup satu request saja: Karat belum punya jalur tulis yang menginvalidasi cache lintas request (M3), jadi
//! cache lintas request hanya menambah risiko basi tanpa beda yang terlihat. [`clear`] dipakai pemanggil yang
//! mengubah data permission di tengah request.
//!
//! Log `has_permission` (`frappe.flags.has_permission_check_logs`) juga per request ([`PermLogs`]).

use crate::role::RolePerms;
use crate::user_perm::UserPerms;
use indexmap::IndexMap;
use karat_core::{Ctx, MetaRow};
use std::collections::HashMap;
use std::sync::Arc;

/// Isi cache satu request.
#[derive(Debug, Default)]
pub struct PermCache {
    pub(crate) roles: HashMap<String, Arc<Vec<String>>>,
    pub(crate) user_type: HashMap<String, Option<String>>,
    pub(crate) role_perms: HashMap<(String, String, bool), Arc<RolePerms>>,
    pub(crate) user_perms: HashMap<String, Arc<UserPerms>>,
    pub(crate) ptype_map: Option<Arc<IndexMap<String, Vec<String>>>>,
    /// Kunci `(doctype, parenttype, session user)`.
    pub(crate) masked: HashMap<(String, Option<String>, String), Arc<Vec<MetaRow>>>,
    /// `get_server_script_map()["permission_query"]`: `reference_doctype -> nama Server Script`.
    pub(crate) pq_scripts: Option<Arc<HashMap<String, String>>>,
}

/// Baca cache (None bila belum ada atau kunci belum terisi).
pub(crate) fn read<T>(ctx: &Ctx, f: impl FnOnce(&PermCache) -> Option<T>) -> Option<T> {
    ctx.ext.get::<PermCache>().and_then(f)
}

/// Tulis cache (dibuat bila belum ada).
pub(crate) fn write(ctx: &mut Ctx, f: impl FnOnce(&mut PermCache)) {
    match ctx.ext.get_mut::<PermCache>() {
        Some(c) => f(c),
        None => {
            let mut c = PermCache::default();
            f(&mut c);
            ctx.ext.insert(c);
        }
    }
}

/// Buang seluruh cache permission request ini (`frappe.clear_cache(user=...)`, `frappe.local.role_permissions =
/// {}`).
pub fn clear(ctx: &mut Ctx) {
    ctx.ext.remove::<PermCache>();
}

/// `frappe.flags.has_permission_check_logs`: `None` di luar `has_permission(print_logs=True)`.
#[derive(Debug, Default)]
pub(crate) struct PermLogs(pub(crate) Option<Vec<String>>);

/// `frappe.flags["has_permission_check_logs"] = value` (None = `pop`).
pub(crate) fn set_logs(ctx: &mut Ctx, value: Option<Vec<String>>) {
    match ctx.ext.get_mut::<PermLogs>() {
        Some(l) => l.0 = value,
        None => {
            ctx.ext.insert(PermLogs(value));
        }
    }
}

/// `frappe.flags.get("has_permission_check_logs")` lalu `pop`.
pub(crate) fn take_logs(ctx: &mut Ctx) -> Option<Vec<String>> {
    ctx.ext.get_mut::<PermLogs>().and_then(|l| l.0.take())
}

/// `not frappe.flags.get("has_permission_check_logs")`: None atau kosong.
pub(crate) fn logs_empty(ctx: &Ctx) -> bool {
    ctx.ext
        .get::<PermLogs>()
        .and_then(|l| l.0.as_ref())
        .is_none_or(Vec::is_empty)
}

/// `permissions.py:push_perm_check_log`: hanya bila log aktif.
pub(crate) fn push_log(ctx: &mut Ctx, log: impl Into<String>) {
    if let Some(list) = ctx.ext.get_mut::<PermLogs>().and_then(|l| l.0.as_mut()) {
        list.push(log.into());
    }
}
