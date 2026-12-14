//! Lengan [`Invalidate::UserCache`](karat_core::after_commit::Invalidate::UserCache) dan
//! [`Invalidate::DoctypeCache`](karat_core::after_commit::Invalidate::DoctypeCache) runner after-commit (M5-D11 a):
//! pembuangan cache upstream (`cache_manager.py:clear_user_cache` 92-106, `clear_doctype_cache` 132-144) diulang
//! sesudah commit dan sesudah rollback, supaya proses lain yang mengisi ulang cache di sela itu tidak menyimpan nilai
//! basi.
//!
//! Badan S7: `karat-http` tidak bergantung pada `karat-auth` maupun `karat-meta`, jadi penyedia badan mendaftarkan
//! fungsinya ke jembatan proses ini ([`register_user_cache`], [`register_doctype_cache`]) sebelum mengantre varian itu
//! (`karat_auth::session::clear_user_cache`, `karat_meta::cache::clear_doctype_cache`): item hanya ada bila
//! penyedianya sudah berjalan di proses yang sama. Fungsi terdaftar hanya membuang cache sekarang, tanpa mengantre
//! ulang. Kegagalan dicatat, tidak dilempar (`database.py:run_after_transaction_callbacks`).

use karat_core::{BoxFuture, Ctx, FrappeResult};
use std::sync::OnceLock;

/// Pembuang cache yang diulang sesudah transaksi: `f(ctx, None)` = semua (user atau DocType).
pub type CacheClearFn =
    for<'a> fn(&'a mut Ctx, Option<&'a str>) -> BoxFuture<'a, FrappeResult<()>>;

/// `cache_manager.py:clear_global_cache()` (badan `karat_meta::cache::clear_global_cache`).
pub type GlobalClearFn = for<'a> fn(&'a mut Ctx) -> BoxFuture<'a, FrappeResult<()>>;

static USER_CACHE: OnceLock<CacheClearFn> = OnceLock::new();
static DOCTYPE_CACHE: OnceLock<CacheClearFn> = OnceLock::new();
static GLOBAL_CACHE: OnceLock<GlobalClearFn> = OnceLock::new();

/// Daftarkan `clear_global_cache` milik `karat-meta` untuk pemanggil yang tidak bergantung padanya
/// (`karat_auth::session::clear_user_cache_all`); didaftarkan `karat_meta::register` dan saat cache meta site
/// pertama dibuat.
pub fn register_global_cache(f: GlobalClearFn) {
    let _ = GLOBAL_CACHE.set(f);
}

/// `clear_global_cache()` lewat jembatan ([`register_global_cache`]). Tanpa penyedia: galat komposisi bertipe (tidak
/// pernah diam-diam melewati pembuangan).
pub async fn clear_global_cache(ctx: &mut Ctx) -> FrappeResult<()> {
    match GLOBAL_CACHE.get().copied() {
        Some(f) => f(ctx).await,
        None => Err(karat_core::FrappeError::internal(
            "clear_global_cache: karat-meta belum terpasang (karat_meta::register)",
        )),
    }
}

/// Daftarkan badan `clear_user_cache(user)` tanpa antre ulang (sekali per proses; panggilan berikutnya diabaikan).
pub fn register_user_cache(f: CacheClearFn) {
    let _ = USER_CACHE.set(f);
}

/// Daftarkan badan `_clear_doctype_cache_from_redis(doctype)` tanpa antre ulang (sekali per proses).
pub fn register_doctype_cache(f: CacheClearFn) {
    let _ = DOCTYPE_CACHE.set(f);
}

async fn run(ctx: &mut Ctx, slot: &OnceLock<CacheClearFn>, what: &'static str, arg: Option<&str>) {
    let Some(f) = slot.get().copied() else {
        // Tidak terjangkau lewat API publik: varian hanya diantre penyedia yang sudah mendaftar.
        tracing::error!(site = %ctx.site.name, ?arg, what, "invalidasi after-commit tanpa penyedia; dilewati");
        return;
    };
    if let Err(e) = f(ctx, arg).await {
        tracing::error!(site = %ctx.site.name, ?arg, what, error = %e, "invalidasi after-commit gagal");
    }
}

/// `clear_user_cache(user)` sesudah commit/rollback; `None` = semua user.
pub async fn clear_user_cache(ctx: &mut Ctx, user: Option<&str>) {
    run(ctx, &USER_CACHE, "clear_user_cache", user).await;
}

/// `clear_doctype_cache(doctype)` sesudah commit/rollback; `None` = semua DocType.
pub async fn clear_doctype_cache(ctx: &mut Ctx, doctype: Option<&str>) {
    run(ctx, &DOCTYPE_CACHE, "clear_doctype_cache", doctype).await;
}
