//! Permission cache per request in `ctx.ext` (M2-D4, docs/m2/perm.md 7.6).
//!
//! Counterpart of `frappe.local.role_permissions` (per request) and of the upstream Redis caches `roles`,
//! `user_permissions`, `masked_fields::`, `get_doctype_ptype_map` (`site_cache`), `server_script_map` (`client_cache`).
//! [`clear`] is for callers that change permission data in the middle of a request.
//!
//! Since M3 (M3-D5, M3-D14) roles, User Permissions, and `masked_fields` are also stored across requests in the Karat
//! Redis under the upstream keys (hashes `roles` and `user_permissions` per user, keys
//! `masked_fields::{dt}::{parenttype}:: {user}`), so the existing invalidations
//! (`karat_auth::session::clear_user_cache`, `flush_karat_redis` on restore) apply to them too. A miss is read through
//! a detached connection (`karat_db::detached`) so that the request transaction does no consistent read before
//! `getseries`. No in-process L1: every request reads Redis once per key and then keeps the value in this request
//! cache. A request that changes the source data calls [`bypass`]: the rest of the request reads in its own transaction
//! (it sees its writes) and does not fill Redis with uncommitted values.
//!
//! The `has_permission` log (`frappe.flags.has_permission_check_logs`) is also per request ([`PermLogs`]).

use crate::hooks::ServerScriptMap;
use crate::role::RolePerms;
use crate::user_perm::UserPerms;
use indexmap::IndexMap;
use karat_core::{Ctx, MetaRow};
use serde_json::Value as Json;
use std::collections::HashMap;
use std::sync::Arc;

/// Cache contents of one request.
#[derive(Debug, Default)]
pub struct PermCache {
    pub(crate) roles: HashMap<String, Arc<Vec<String>>>,
    pub(crate) user_type: HashMap<String, Option<String>>,
    pub(crate) role_perms: HashMap<(String, String, bool), Arc<RolePerms>>,
    pub(crate) user_perms: HashMap<String, Arc<UserPerms>>,
    pub(crate) ptype_map: Option<Arc<IndexMap<String, Vec<String>>>>,
    /// Key `(doctype, parenttype, session user)`.
    pub(crate) masked: HashMap<(String, Option<String>, String), Arc<Vec<MetaRow>>>,
    /// `get_server_script_map()`: the three-part map of enabled Server Scripts ([`crate::hooks::server_script_map`]).
    pub(crate) server_scripts: Option<Arc<ServerScriptMap>>,
}

/// Read the cache (None when it does not exist yet or the key is not filled).
pub(crate) fn read<T>(ctx: &Ctx, f: impl FnOnce(&PermCache) -> Option<T>) -> Option<T> {
    ctx.ext.get::<PermCache>().and_then(f)
}

/// Write the cache (created when it does not exist yet).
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

/// Drop the whole permission cache of this request (`frappe.clear_cache(user=...)`, `frappe.local.role_permissions =
/// {}`).
pub fn clear(ctx: &mut Ctx) {
    ctx.ext.remove::<PermCache>();
}

/// Marker of [`bypass`]: this request changes the source data of the permission cache in its transaction.
#[derive(Debug, Clone, Copy, Default)]
struct Bypass;

/// This request writes source data of the cache (Has Role, User Permission, DefaultValue) in its transaction: drop the
/// request cache and, until the request ends, read in the request transaction without reading or filling Redis.
pub fn bypass(ctx: &mut Ctx) {
    clear(ctx);
    ctx.ext.insert(Bypass);
}

/// True when [`bypass`] has been called in this request.
pub fn bypassed(ctx: &Ctx) -> bool {
    ctx.ext.get::<Bypass>().is_some()
}

/// `frappe.cache.hget(name, field)` across requests (None when [`bypassed`], on a miss, when Redis is unreachable, or
/// when the contents are broken; broken contents count as a miss and are overwritten).
pub(crate) async fn shared_hget(ctx: &Ctx, name: &str, field: &str) -> Option<Json> {
    if bypassed(ctx) {
        return None;
    }
    ctx.site
        .cache
        .hget::<Json>(name, field)
        .await
        .ok()
        .flatten()
}

/// `frappe.cache.hset(name, field, value)` (skipped when [`bypassed`]; a failed write is ignored, as in a fail-open
/// cache).
pub(crate) async fn shared_hset(ctx: &Ctx, name: &str, field: &str, value: &Json) {
    if bypassed(ctx) {
        return;
    }
    let _ = ctx.site.cache.hset(name, field, value).await;
}

/// Drop the Redis hash field that this request just filled, because the recheck found that the source data changed
/// ([`refill_checked`]; failures are ignored as in [`shared_hset`]).
pub(crate) async fn shared_hdel(ctx: &Ctx, name: &str, field: &str) {
    let _ = ctx.site.cache.hdel(name, &[field]).await;
}

/// Recheck of the contents of a shared Redis hash (K-M5-31, K-M5-35; the G2D-1 pattern of
/// `crates/karat-meta/src/cache.rs` "Fresh loading for the L1", for a cache without an L1 per process). The hashes
/// `roles` and `user_permissions` are shared by all processes; the writer drops them before commit and again after
/// commit (`karat_auth::session::clear_user_cache`, M5-D11 a). A miss is read through a detached autocommit connection
/// ([`crate::sql::config_rows`]), so an old read view of the request transaction (the G2D-1 mechanism) does not apply.
/// The remaining window is the classic one: a filler that reads before another process commits and is then held up
/// (CPU, swap, slow Redis) until after that after-commit clearing writes the old value without a TTL, and the revoked
/// permission survives until the next invalidation (upstream has the same race with a wider window: the generator of
/// `frappe.cache.hget` reads through the request transaction). The marker here is the source data itself: after the
/// HSET the data is read again (a new statement, a read view after the HSET); when it differs, the field is dropped and
/// this request uses the second read. When another process commits after the second read, its after-commit clearing
/// certainly comes after this HSET, so the old value is dropped too. No effect when [`bypassed`] (there is no HSET).
pub(crate) fn needs_recheck(ctx: &Ctx) -> bool {
    !bypassed(ctx)
}

/// Result of the recheck: `first` is used when it equals `again`, otherwise the field `name`/`field` is dropped and
/// `again` is used (see [`needs_recheck`]).
pub(crate) async fn refill_checked<T: PartialEq>(
    ctx: &Ctx,
    name: &str,
    field: &str,
    first: T,
    again: T,
) -> T {
    if first == again {
        first
    } else {
        shared_hdel(ctx, name, field).await;
        again
    }
}

/// `frappe.cache.get_value(key)` across requests (same rules as [`shared_hget`]).
pub(crate) async fn shared_get(ctx: &Ctx, key: &str) -> Option<Json> {
    if bypassed(ctx) {
        return None;
    }
    ctx.site.cache.get::<Json>(key).await.ok().flatten()
}

/// `frappe.cache.set_value(key, value)` without expiry (same rules as [`shared_hset`]).
pub(crate) async fn shared_set(ctx: &Ctx, key: &str, value: &Json) {
    if bypassed(ctx) {
        return;
    }
    let _ = ctx.site.cache.set(key, value, None).await;
}

/// `frappe.flags.has_permission_check_logs`: `None` outside `has_permission(print_logs=True)`.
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

/// `frappe.flags.get("has_permission_check_logs")` and then `pop`.
pub(crate) fn take_logs(ctx: &mut Ctx) -> Option<Vec<String>> {
    ctx.ext.get_mut::<PermLogs>().and_then(|l| l.0.take())
}

/// `not frappe.flags.get("has_permission_check_logs")`: None or empty.
pub(crate) fn logs_empty(ctx: &Ctx) -> bool {
    ctx.ext
        .get::<PermLogs>()
        .and_then(|l| l.0.as_ref())
        .is_none_or(Vec::is_empty)
}

/// `permissions.py:push_perm_check_log`: only when the log is active.
pub(crate) fn push_log(ctx: &mut Ctx, log: impl Into<String>) {
    if let Some(list) = ctx.ext.get_mut::<PermLogs>().and_then(|l| l.0.as_mut()) {
        list.push(log.into());
    }
}
