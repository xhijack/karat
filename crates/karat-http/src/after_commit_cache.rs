//! The [`Invalidate::UserCache`](karat_core::after_commit::Invalidate::UserCache) and
//! [`Invalidate::DoctypeCache`](karat_core::after_commit::Invalidate::DoctypeCache) arms of the after-commit runner
//! (M5-D11 a): the upstream cache drops (`cache_manager.py:clear_user_cache` 92-106, `clear_doctype_cache` 132-144) are
//! repeated after commit and after rollback, so that another process that refills the cache in between does not keep a
//! stale value.
//!
//! Body S7: `karat-http` depends on neither `karat-auth` nor `karat-meta`, so the body providers register their
//! functions with the bridge of this process ([`register_user_cache`], [`register_doctype_cache`]) before they queue
//! the variant (`karat_auth::session::clear_user_cache`, `karat_meta::cache::clear_doctype_cache`): an item only exists
//! if its provider has already run in the same process. The registered functions only drop the cache now, without
//! queueing again. A failure is logged, not thrown (`database.py:run_after_transaction_callbacks`).

use karat_core::{BoxFuture, Ctx, FrappeResult};
use std::sync::OnceLock;

/// A cache drop that is repeated after the transaction: `f(ctx, None)` = all (users or DocTypes).
pub type CacheClearFn = for<'a> fn(&'a mut Ctx, Option<&'a str>) -> BoxFuture<'a, FrappeResult<()>>;

/// `cache_manager.py:clear_global_cache()` (body `karat_meta::cache::clear_global_cache`).
pub type GlobalClearFn = for<'a> fn(&'a mut Ctx) -> BoxFuture<'a, FrappeResult<()>>;

static USER_CACHE: OnceLock<CacheClearFn> = OnceLock::new();
static DOCTYPE_CACHE: OnceLock<CacheClearFn> = OnceLock::new();
static GLOBAL_CACHE: OnceLock<GlobalClearFn> = OnceLock::new();

/// Register `karat-meta`'s `clear_global_cache` for callers that do not depend on it
/// (`karat_auth::session::clear_user_cache_all`); registered by `karat_meta::register` and when the first site's meta
/// cache is created.
pub fn register_global_cache(f: GlobalClearFn) {
    let _ = GLOBAL_CACHE.set(f);
}

/// `clear_global_cache()` through the bridge ([`register_global_cache`]). Without a provider: a typed composition error
/// (the drop is never skipped silently).
pub async fn clear_global_cache(ctx: &mut Ctx) -> FrappeResult<()> {
    match GLOBAL_CACHE.get().copied() {
        Some(f) => f(ctx).await,
        None => Err(karat_core::FrappeError::internal(
            "clear_global_cache: karat-meta is not installed (karat_meta::register)",
        )),
    }
}

/// Register the body of `clear_user_cache(user)` without queueing again (once per process; later calls are ignored).
pub fn register_user_cache(f: CacheClearFn) {
    let _ = USER_CACHE.set(f);
}

/// Register the body of `_clear_doctype_cache_from_redis(doctype)` without queueing again (once per process).
pub fn register_doctype_cache(f: CacheClearFn) {
    let _ = DOCTYPE_CACHE.set(f);
}

async fn run(ctx: &mut Ctx, slot: &OnceLock<CacheClearFn>, what: &'static str, arg: Option<&str>) {
    let Some(f) = slot.get().copied() else {
        // Not reachable through the public API: the variant is only queued by a provider that has registered.
        tracing::error!(site = %ctx.site.name, ?arg, what, "after-commit invalidation without a provider; skipped");
        return;
    };
    if let Err(e) = f(ctx, arg).await {
        tracing::error!(site = %ctx.site.name, ?arg, what, error = %e, "after-commit invalidation failed");
    }
}

/// `clear_user_cache(user)` after commit/rollback; `None` = all users.
pub async fn clear_user_cache(ctx: &mut Ctx, user: Option<&str>) {
    run(ctx, &USER_CACHE, "clear_user_cache", user).await;
}

/// `clear_doctype_cache(doctype)` after commit/rollback; `None` = all DocTypes.
pub async fn clear_doctype_cache(ctx: &mut Ctx, doctype: Option<&str>) {
    run(ctx, &DOCTYPE_CACHE, "clear_doctype_cache", doctype).await;
}
