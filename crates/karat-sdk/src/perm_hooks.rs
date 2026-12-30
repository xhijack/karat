//! Registry of Rust permission hooks (FR-PERM-6, M2-D16, docs/m2/perm.md 2.8 and 7.2).
//!
//! Upstream keeps dotted paths in `hooks.py` (`has_permission`, `permission_query_conditions`) and calls them through
//! `frappe.call` (`permissions.py:has_controller_permissions`,
//! `database/query.py:Engine.get_permission_query_conditions`). Karat does not run Python: a path from the hook
//! manifest ([`crate::hooks`]) is looked up in this registry, which maps paths to Rust functions. The ports of frappe's
//! own hooks (User, Notification Log, Kanban Board, ToDo, Note) are in `karat-perm` (`karat_perm::hooks`) and are
//! always looked up first; Rust apps register their implementations as [`crate::app::Callable`] (read through
//! [`crate::app::site_callable`]), and `register_*` stays available for tests and for Karat's own crates.
//!
//! Semantics that implementations must follow:
//!
//! - [`HasPermissionHook`] can only **reject**: `Ok(false)` is the counterpart of every falsy Python value (`None`,
//!   `0`, `""`, including a function that forgets to `return`). Hooks are called in reverse and stop at the first
//!   rejection.
//! - [`QueryConditionHook`] returns `Ok(None)` for `None`/`""` (no condition). Any other condition is a
//!   [`PermCond`] with bound values (D-6); the counterpart of the raw upstream SQL string wrapped in `(...)`.
//! - A path in the manifest without an implementation never silently permits: the caller answers D-4 (stub
//!   S-PERM-01).

use karat_core::{BoxFuture, Ctx, Document, FrappeResult};
use karat_db::query::plan::PermCond;
use std::collections::HashMap;
use std::sync::{LazyLock, RwLock};

/// `has_permission(doc, ptype, user)` (`frappe.call` drops upstream arguments that are not in the hook signature).
/// `ptype` is empty when upstream passes `None` (`get_doc_permissions` from `get_docinfo`).
pub type HasPermissionHook =
    for<'a> fn(&'a mut Ctx, &'a Document, &'a str, &'a str) -> BoxFuture<'a, FrappeResult<bool>>;

/// `get_permission_query_conditions(user, doctype=doctype)`.
pub type QueryConditionHook =
    for<'a> fn(&'a mut Ctx, &'a str, &'a str) -> BoxFuture<'a, FrappeResult<Option<PermCond>>>;

/// Dotted path -> Rust implementation.
#[derive(Debug, Clone, Default)]
pub struct PermHookRegistry {
    has_permission: HashMap<String, HasPermissionHook>,
    query: HashMap<String, QueryConditionHook>,
}

impl PermHookRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Register a `has_permission` implementation for a manifest path. When the same path is registered again, the
    /// last one wins (counterpart of a reloaded Python module).
    pub fn register_has_permission(&mut self, path: &str, hook: HasPermissionHook) -> &mut Self {
        self.has_permission.insert(path.to_owned(), hook);
        self
    }

    /// Register a `permission_query_conditions` implementation for a manifest path.
    pub fn register_query_conditions(&mut self, path: &str, hook: QueryConditionHook) -> &mut Self {
        self.query.insert(path.to_owned(), hook);
        self
    }

    pub fn has_permission(&self, path: &str) -> Option<HasPermissionHook> {
        self.has_permission.get(path).copied()
    }

    pub fn query_conditions(&self, path: &str) -> Option<QueryConditionHook> {
        self.query.get(path).copied()
    }
}

/// Process registry. Its contents are static data (functions), filled at composition before the first request.
static REGISTRY: LazyLock<RwLock<PermHookRegistry>> =
    LazyLock::new(|| RwLock::new(PermHookRegistry::new()));

/// Register a `has_permission` hook of a Rust app in the process registry.
pub fn register_has_permission(path: &str, hook: HasPermissionHook) {
    let mut reg = match REGISTRY.write() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    };
    reg.register_has_permission(path, hook);
}

/// Register a `permission_query_conditions` hook of a Rust app in the process registry.
pub fn register_query_conditions(path: &str, hook: QueryConditionHook) {
    let mut reg = match REGISTRY.write() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    };
    reg.register_query_conditions(path, hook);
}

/// The `has_permission` implementation for `path` in the process registry.
pub fn has_permission_hook(path: &str) -> Option<HasPermissionHook> {
    match REGISTRY.read() {
        Ok(g) => g.has_permission(path),
        Err(p) => p.into_inner().has_permission(path),
    }
}

/// The `permission_query_conditions` implementation for `path` in the process registry.
pub fn query_conditions_hook(path: &str) -> Option<QueryConditionHook> {
    match REGISTRY.read() {
        Ok(g) => g.query_conditions(path),
        Err(p) => p.into_inner().query_conditions(path),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn deny<'a>(
        _ctx: &'a mut Ctx,
        _doc: &'a Document,
        _ptype: &'a str,
        _user: &'a str,
    ) -> BoxFuture<'a, FrappeResult<bool>> {
        Box::pin(async { Ok(false) })
    }

    fn none<'a>(
        _ctx: &'a mut Ctx,
        _user: &'a str,
        _doctype: &'a str,
    ) -> BoxFuture<'a, FrappeResult<Option<PermCond>>> {
        Box::pin(async { Ok(None) })
    }

    #[test]
    fn local_and_process_registry() {
        let mut reg = PermHookRegistry::new();
        reg.register_has_permission("app.x.has_permission", deny)
            .register_query_conditions("app.x.get_permission_query_conditions", none);
        assert!(reg.has_permission("app.x.has_permission").is_some());
        assert!(reg.has_permission("app.y.has_permission").is_none());
        assert!(
            reg.query_conditions("app.x.get_permission_query_conditions")
                .is_some()
        );

        assert!(has_permission_hook("karat_sdk.test.has_permission").is_none());
        register_has_permission("karat_sdk.test.has_permission", deny);
        register_query_conditions("karat_sdk.test.get_permission_query_conditions", none);
        assert!(has_permission_hook("karat_sdk.test.has_permission").is_some());
        assert!(query_conditions_hook("karat_sdk.test.get_permission_query_conditions").is_some());
    }
}
