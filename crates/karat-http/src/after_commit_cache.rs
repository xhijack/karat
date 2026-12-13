//! Lengan [`Invalidate::UserCache`](karat_core::after_commit::Invalidate::UserCache) dan
//! [`Invalidate::DoctypeCache`](karat_core::after_commit::Invalidate::DoctypeCache) runner after-commit (M5-D11 a):
//! pembuangan cache upstream (`cache_manager.py:clear_user_cache` 92-106, `clear_doctype_cache` 132-144) diulang
//! sesudah commit dan sesudah rollback, supaya proses lain yang mengisi ulang cache di sela itu tidak menyimpan nilai
//! basi.
//!
//! Kerangka S1; badan milik S7 (`karat_auth::session::clear_user_cache`/`clear_user_cache_all`,
//! `karat_meta::cache::clear_doctype_cache` lewat jembatan, karena `karat-http` tidak bergantung pada `karat-auth`
//! maupun `karat-meta`). Bawaan kerangka no-op: belum ada pemakai yang mengantre varian ini sebelum S7.

use karat_core::Ctx;

/// `clear_user_cache(user)` sesudah commit/rollback; `None` = semua user.
pub async fn clear_user_cache(ctx: &mut Ctx, user: Option<&str>) {
    tracing::debug!(site = %ctx.site.name, ?user, "Invalidate::UserCache (kerangka S1, no-op)");
}

/// `clear_doctype_cache(doctype)` sesudah commit/rollback; `None` = semua DocType.
pub async fn clear_doctype_cache(ctx: &mut Ctx, doctype: Option<&str>) {
    tracing::debug!(site = %ctx.site.name, ?doctype, "Invalidate::DoctypeCache (kerangka S1, no-op)");
}
