//! Cache permission per request di `ctx.ext` (M2-D4, docs/m2/perm.md 7.6).
//!
//! Padanan `frappe.local.role_permissions` (per request) dan cache Redis upstream `roles`, `user_permissions`,
//! `masked_fields::`, `get_doctype_ptype_map` (`site_cache`), `server_script_map` (`client_cache`). [`clear`] dipakai
//! pemanggil yang mengubah data permission di tengah request.
//!
//! Sejak M3 (M3-D5, M3-D14) role, User Permission, dan `masked_fields` juga disimpan lintas request di Redis Karat
//! dengan kunci upstream (hash `roles` dan `user_permissions` per user, kunci `masked_fields::{dt}::{parenttype}::
//! {user}`), jadi invalidasi yang sudah ada (`karat_auth::session::clear_user_cache`, `flush_karat_redis` saat
//! restore) ikut berlaku. Miss dibaca lewat koneksi lepas (`karat_db::detached`) supaya transaksi request tidak
//! melakukan consistent read sebelum `getseries`. Tanpa L1 in-process: setiap request membaca Redis sekali per kunci
//! lalu menyimpannya di cache request ini. Request yang mengubah data sumbernya memanggil [`bypass`]: sisa request
//! membaca di transaksinya sendiri (melihat tulisannya) dan tidak mengisi Redis dengan nilai yang belum di-commit.
//!
//! Log `has_permission` (`frappe.flags.has_permission_check_logs`) juga per request ([`PermLogs`]).

use crate::role::RolePerms;
use crate::user_perm::UserPerms;
use indexmap::IndexMap;
use karat_core::{Ctx, MetaRow};
use serde_json::Value as Json;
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

/// Penanda [`bypass`]: request ini mengubah data sumber cache permission di transaksinya.
#[derive(Debug, Clone, Copy, Default)]
struct Bypass;

/// Request ini menulis data sumber cache (Has Role, User Permission, DefaultValue) di transaksinya: buang cache request
/// dan, sampai request selesai, baca di transaksi request tanpa membaca atau mengisi Redis.
pub fn bypass(ctx: &mut Ctx) {
    clear(ctx);
    ctx.ext.insert(Bypass);
}

/// True bila [`bypass`] sudah dipanggil di request ini.
pub fn bypassed(ctx: &Ctx) -> bool {
    ctx.ext.get::<Bypass>().is_some()
}

/// `frappe.cache.hget(name, field)` lintas request (None bila [`bypassed`], miss, Redis tak terjangkau, atau isi
/// rusak; isi rusak diperlakukan sebagai miss dan ditimpa).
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

/// `frappe.cache.hset(name, field, value)` (dilewati bila [`bypassed`]; gagal tulis diabaikan seperti cache
/// fail-open).
pub(crate) async fn shared_hset(ctx: &Ctx, name: &str, field: &str, value: &Json) {
    if bypassed(ctx) {
        return;
    }
    let _ = ctx.site.cache.hset(name, field, value).await;
}

/// Buang field hash Redis yang baru diisi request ini karena pemeriksaan ulang menemukan data sumber berubah
/// ([`refill_checked`]; gagal diabaikan seperti [`shared_hset`]).
pub(crate) async fn shared_hdel(ctx: &Ctx, name: &str, field: &str) {
    let _ = ctx.site.cache.hdel(name, &[field]).await;
}

/// Pemeriksaan ulang isi hash Redis bersama (K-M5-31, K-M5-35; pola G2D-1 `crates/karat-meta/src/cache.rs` "Pemuatan
/// segar untuk L1" untuk cache tanpa L1 per proses). Hash `roles` dan `user_permissions` dibagi semua proses dan
/// dibuang penulis sebelum commit lalu diulang sesudah commit (`karat_auth::session::clear_user_cache`, M5-D11 a).
/// Miss dibaca lewat koneksi lepas autocommit ([`crate::sql::config_rows`]), jadi read view transaksi request yang
/// lama (mekanisme G2D-1) tidak berlaku. Sisa jendelanya klasik: pengisi yang membaca sebelum commit proses lain lalu
/// tertahan (CPU, swap, Redis lambat) sampai sesudah pembuangan sesudah-commit itu menulis nilai lama tanpa TTL, dan
/// izin yang dicabut bertahan sampai invalidasi berikutnya (upstream punya race yang sama dengan jendela lebih lebar:
/// generator `frappe.cache.hget` membaca lewat transaksi request). Penanda di sini adalah data sumbernya sendiri:
/// sesudah HSET data dibaca ulang (statement baru, read view sesudah HSET); bila berbeda, field dibuang dan hasil baca
/// ulang dipakai request ini. Bila commit proses lain jatuh sesudah baca ulang, pembuangan sesudah-commit-nya pasti
/// sesudah HSET ini, jadi nilai lama ikut terbuang. Tanpa efek bila [`bypassed`] (tidak ada HSET).
pub(crate) fn needs_recheck(ctx: &Ctx) -> bool {
    !bypassed(ctx)
}

/// Hasil pemeriksaan ulang: `first` dipakai bila sama dengan `again`, selain itu field `name`/`field` dibuang dan
/// `again` dipakai (lihat [`needs_recheck`]).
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

/// `frappe.cache.get_value(key)` lintas request (aturan sama dengan [`shared_hget`]).
pub(crate) async fn shared_get(ctx: &Ctx, key: &str) -> Option<Json> {
    if bypassed(ctx) {
        return None;
    }
    ctx.site.cache.get::<Json>(key).await.ok().flatten()
}

/// `frappe.cache.set_value(key, value)` tanpa kedaluwarsa (aturan sama dengan [`shared_hset`]).
pub(crate) async fn shared_set(ctx: &Ctx, key: &str, value: &Json) {
    if bypassed(ctx) {
        return;
    }
    let _ = ctx.site.cache.set(key, value, None).await;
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
