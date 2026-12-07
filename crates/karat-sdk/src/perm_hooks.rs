//! Registri hook permission Rust (FR-PERM-6, M2-D16, docs/m2/perm.md 2.8 dan 7.2).
//!
//! Upstream menyimpan path bertitik di `hooks.py` (`has_permission`, `permission_query_conditions`) lalu
//! memanggilnya lewat `frappe.call` (`permissions.py:has_controller_permissions`,
//! `database/query.py:Engine.get_permission_query_conditions`). Karat tidak menjalankan Python: path dari manifest
//! hook ([`crate::hooks`]) dicari di registri ini, yang memetakan path ke fungsi Rust. Port hook frappe sendiri
//! (User, Notification Log, Kanban Board, ToDo, Note) ada di `karat-perm` (`karat_perm::hooks`) dan selalu dicari
//! lebih dulu; app Rust lain mendaftarkan implementasinya di sini saat komposisi (`register_*`).
//!
//! Semantik yang harus diikuti implementasi:
//!
//! - [`HasPermissionHook`] hanya bisa **menolak**: `Ok(false)` padanan semua nilai falsy Python (`None`, `0`, `""`,
//!   termasuk fungsi yang lupa `return`). Hook dipanggil terbalik dan berhenti di penolakan pertama.
//! - [`QueryConditionHook`] mengembalikan `Ok(None)` untuk `None`/`""` (tanpa kondisi). Kondisi lain berupa
//!   [`PermCond`] dengan nilai di-bind (D-6); padanan string SQL mentah upstream yang dibungkus `(...)`.
//! - Path di manifest tanpa implementasi tidak pernah diam-diam mengizinkan: pemanggil menjawab D-4 (stub
//!   S-PERM-01).

use karat_core::{BoxFuture, Ctx, Document, FrappeResult};
use karat_db::query::plan::PermCond;
use std::collections::HashMap;
use std::sync::{LazyLock, RwLock};

/// `has_permission(doc, ptype, user)` (argumen upstream yang tidak ada di signature hook dibuang `frappe.call`).
/// `ptype` kosong bila upstream memberi `None` (`get_doc_permissions` dari `get_docinfo`).
pub type HasPermissionHook =
    for<'a> fn(&'a mut Ctx, &'a Document, &'a str, &'a str) -> BoxFuture<'a, FrappeResult<bool>>;

/// `get_permission_query_conditions(user, doctype=doctype)`.
pub type QueryConditionHook =
    for<'a> fn(&'a mut Ctx, &'a str, &'a str) -> BoxFuture<'a, FrappeResult<Option<PermCond>>>;

/// Path bertitik -> implementasi Rust.
#[derive(Debug, Clone, Default)]
pub struct PermHookRegistry {
    has_permission: HashMap<String, HasPermissionHook>,
    query: HashMap<String, QueryConditionHook>,
}

impl PermHookRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Daftarkan implementasi `has_permission` untuk path manifest. Path yang sama didaftarkan ulang: yang
    /// terakhir menang (padanan modul Python yang dimuat ulang).
    pub fn register_has_permission(&mut self, path: &str, hook: HasPermissionHook) -> &mut Self {
        self.has_permission.insert(path.to_owned(), hook);
        self
    }

    /// Daftarkan implementasi `permission_query_conditions` untuk path manifest.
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

/// Registri proses. Isinya data statis (fungsi), diisi saat komposisi sebelum request pertama.
static REGISTRY: LazyLock<RwLock<PermHookRegistry>> =
    LazyLock::new(|| RwLock::new(PermHookRegistry::new()));

/// Daftarkan hook `has_permission` app Rust ke registri proses.
pub fn register_has_permission(path: &str, hook: HasPermissionHook) {
    let mut reg = match REGISTRY.write() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    };
    reg.register_has_permission(path, hook);
}

/// Daftarkan hook `permission_query_conditions` app Rust ke registri proses.
pub fn register_query_conditions(path: &str, hook: QueryConditionHook) {
    let mut reg = match REGISTRY.write() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    };
    reg.register_query_conditions(path, hook);
}

/// Implementasi `has_permission` terdaftar untuk `path`.
pub fn has_permission_hook(path: &str) -> Option<HasPermissionHook> {
    match REGISTRY.read() {
        Ok(g) => g.has_permission(path),
        Err(p) => p.into_inner().has_permission(path),
    }
}

/// Implementasi `permission_query_conditions` terdaftar untuk `path`.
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
    fn registri_lokal_dan_proses() {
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
