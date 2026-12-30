//! Login attempt limiter (FR-AUTH-7, M5-D14, U5 K10): `frappe/auth.py:get_login_attempt_tracker` (516-539) and
//! `LoginAttemptTracker` (542-638), and `frappe/utils/password.py:delete_login_failed_cache` (133-134).
//!
//! Two Redis hashes per site, `<db>|login_failed_count` and `<db>|login_failed_time`, field = the tracker key (request
//! IP or user name), without a TTL. Upstream pickles the values (`int` and naive `datetime`); Karat stores JSON: the
//! count as an integer and the time of the **first** failure in the window as microseconds since the UTC epoch (Karat's
//! internal format, not visible from outside because Karat does not share Redis with Frappe; `docs/m5/auth.md` 7.2).
//! The `hget`/ `hset`/`hdel` commands are fail-open like `RedisWrapper` (`SiteCache`).
//!
//! Replicated behaviour (`docs/m5/auth.md` 2.6, 3.3):
//!
//! - locked = `count > max` (greater than, not equal) while `time + lock_interval > now`, with `time` the time of the
//!   first failure in the window; the 12th attempt within 60 seconds is rejected for System Settings (10, 60);
//! - `allow_consecutive_login_attempts` = 0: the tracker uses the class defaults (3, 300 seconds) and **still writes**,
//!   only the lock check is skipped;
//! - a rejected attempt does not increase the count (the caller stops at [`get_login_attempt_tracker`]);
//! - read-modify-write is not atomic, as upstream (two processes can count one failure).
//!
//! The per-request local cache of `RedisWrapper.hget` (`frappe.local.cache`) is not replicated: within one login
//! request a value read twice is the same unless another process writes in between, so it only differs in a race
//! window.

use karat_core::{Ctx, ExcType, FrappeResult};

/// Name of the count hash (`LoginAttemptTracker.login_failed_count`).
pub const COUNT_HASH: &str = "login_failed_count";
/// Name of the hash with the time of the first failure (`LoginAttemptTracker.login_failed_time`).
pub const TIME_HASH: &str = "login_failed_time";
/// Default of `LoginAttemptTracker.__init__(max_consecutive_login_attempts=3, ...)`.
pub const DEFAULT_MAX_FAILED: i64 = 3;
/// Default of `LoginAttemptTracker.__init__(lock_interval=5 * 60)` (seconds).
pub const DEFAULT_LOCK_INTERVAL: i64 = 5 * 60;

/// `auth.py:LoginAttemptTracker`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoginAttemptTracker {
    /// `self.key`: the request IP or the user name. `None` (e.g. an empty `frappe.local.request_ip` outside HTTP):
    /// reads are always empty and writes are no-ops, like `RedisWrapper.hget`/`hset` with the key `None`.
    key: Option<String>,
    /// `self.max_failed_logins`.
    max_failed: i64,
    /// `self.lock_interval` in seconds.
    lock_interval: i64,
}

/// State of one key in both hashes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AttemptState {
    /// Consecutive failures (`login_failed_count`).
    pub count: Option<i64>,
    /// Time of the first failure in the window, microseconds since the UTC epoch (`login_failed_time`).
    pub first_failed_us: Option<i64>,
}

impl LoginAttemptTracker {
    /// `LoginAttemptTracker(key, max_consecutive_login_attempts, lock_interval)`.
    pub fn new(key: Option<&str>, max_failed: i64, lock_interval_secs: i64) -> Self {
        Self {
            key: key.map(str::to_owned),
            max_failed,
            lock_interval: lock_interval_secs,
        }
    }

    pub fn key(&self) -> Option<&str> {
        self.key.as_deref()
    }

    pub fn max_failed(&self) -> i64 {
        self.max_failed
    }

    pub fn lock_interval_secs(&self) -> i64 {
        self.lock_interval
    }

    /// Contract of `docs/m5/interfaces.md` section 6: the request IP tracker and then the `user` tracker, both through
    /// [`get_login_attempt_tracker`] (raises `SecurityException` if either is locked, the IP first, in the
    /// order of `LoginManager.authenticate`). For flows where the name is already certain (e.g. `twofactor.py:
    /// authenticate_for_2factor` uses only the user tracker); `login.rs:authenticate` calls
    /// [`get_login_attempt_tracker`] directly because the user tracker is only created after the user is found.
    pub async fn for_user_and_ip(
        ctx: &mut Ctx,
        user: &str,
    ) -> FrappeResult<Vec<LoginAttemptTracker>> {
        let ip = ctx.request_ip.clone();
        let ip_tracker = get_login_attempt_tracker(ctx, ip.as_deref(), true).await?;
        let user_tracker = get_login_attempt_tracker(ctx, Some(user), true).await?;
        Ok(vec![ip_tracker, user_tracker])
    }

    /// Reads both hashes (`login_failed_time`, `login_failed_count`). A `None` or empty key: `RedisWrapper.hget`
    /// returns `None` for a falsy key.
    pub async fn state(&self, ctx: &Ctx) -> FrappeResult<AttemptState> {
        let Some(key) = self.key.as_deref().filter(|k| !k.is_empty()) else {
            return Ok(AttemptState::default());
        };
        let cache = &ctx.site.cache;
        let first_failed_us = cache.hget::<i64>(TIME_HASH, key).await?;
        let count = cache.hget::<i64>(COUNT_HASH, key).await?;
        Ok(AttemptState {
            count,
            first_failed_us,
        })
    }

    /// `LoginAttemptTracker.is_user_allowed()` (623-638).
    pub async fn is_user_allowed(&self, ctx: &mut Ctx) -> FrappeResult<bool> {
        let state = self.state(ctx).await?;
        Ok(is_allowed(
            state,
            now_us(ctx),
            self.max_failed,
            self.lock_interval,
        ))
    }

    /// `LoginAttemptTracker.add_failure_attempt()` (598-616): the count goes up if still in the window since the first
    /// failure, otherwise it starts again at 1 with the current time. Both fields are written.
    pub async fn add_failure_attempt(&self, ctx: &mut Ctx) -> FrappeResult<()> {
        let state = self.state(ctx).await?;
        let (first, count) = next_failure(state, now_us(ctx), self.lock_interval);
        // `RedisWrapper.hset` with the key `None`: a no-op (an empty key is still written, as upstream).
        let Some(key) = self.key.as_deref() else {
            return Ok(());
        };
        let cache = &ctx.site.cache;
        cache.hset(TIME_HASH, key, &first).await?;
        cache.hset(COUNT_HASH, key, &count).await?;
        Ok(())
    }

    /// `LoginAttemptTracker.add_success_attempt()` (618-621): deletes the count, then the time.
    pub async fn add_success_attempt(&self, ctx: &mut Ctx) -> FrappeResult<()> {
        let Some(key) = self.key.as_deref() else {
            return Ok(());
        };
        let cache = &ctx.site.cache;
        cache.hdel(COUNT_HASH, &[key]).await?;
        cache.hdel(TIME_HASH, &[key]).await?;
        Ok(())
    }
}

/// The current time in microseconds since the UTC epoch from the request clock (D-2; `FixedClock` in tests).
fn now_us(ctx: &Ctx) -> i64 {
    let nanos = ctx.clock.now_utc().unix_timestamp_nanos();
    i64::try_from(nanos.div_euclid(1000)).unwrap_or(i64::MAX)
}

/// The pure part of `is_user_allowed`: rejected if there is a time, `time + lock_interval > now`, and `count > max`.
pub fn is_allowed(
    state: AttemptState,
    now_us: i64,
    max_failed: i64,
    lock_interval_secs: i64,
) -> bool {
    let count = state.count.unwrap_or(0);
    let locked = state
        .first_failed_us
        .is_some_and(|t| t.saturating_add(lock_interval_secs.saturating_mul(1_000_000)) > now_us)
        && count > max_failed;
    !locked
}

/// The pure part of `add_failure_attempt`: the (time of the first failure, count) to write. `not (time and count)` (a
/// count of 0 is falsy too) starts from `(now, 0)`.
pub fn next_failure(state: AttemptState, now_us: i64, lock_interval_secs: i64) -> (i64, i64) {
    let (first, count) = match (state.first_failed_us, state.count) {
        (Some(t), Some(c)) if c != 0 => (t, c),
        _ => (now_us, 0),
    };
    if first.saturating_add(lock_interval_secs.saturating_mul(1_000_000)) > now_us {
        (first, count.saturating_add(1))
    } else {
        (now_us, 1)
    }
}

/// `auth.py:get_login_attempt_tracker(key, raise_locked_exception=True)` (516-539). System Settings
/// `allow_consecutive_login_attempts` > 0 turns on the lock check with `allow_login_after_fail` seconds; otherwise the
/// class defaults (3, 300) without a lock check. Locked: `frappe.throw(..., frappe.SecurityException)`, i.e. HTTP 500
/// (`SecurityException` without `http_status_code`) with `_server_messages`, without an Error Log (`skip_error_log`).
pub async fn get_login_attempt_tracker(
    ctx: &mut Ctx,
    key: Option<&str>,
    raise_locked_exception: bool,
) -> FrappeResult<LoginAttemptTracker> {
    let max = ctx
        .system_settings
        .get_int("allow_consecutive_login_attempts");
    let after_fail = ctx.system_settings.get_int("allow_login_after_fail");
    let track = max > 0;
    let tracker = if track {
        LoginAttemptTracker::new(key, max, after_fail)
    } else {
        LoginAttemptTracker::new(key, DEFAULT_MAX_FAILED, DEFAULT_LOCK_INTERVAL)
    };
    if raise_locked_exception && track && !tracker.is_user_allowed(ctx).await? {
        return Err(ctx.throw(
            ExcType::SecurityException,
            format!("Your account has been locked and will resume after {after_fail} seconds"),
        ));
    }
    Ok(tracker)
}

/// `utils/password.py:delete_login_failed_cache(user)`: only `hdel login_failed_count` (the time of the first failure
/// stays). Called by `check_password(..., delete_tracker_cache=True)` (`verify_password`, `update_password` with
/// `old_password`; S18). The effect equals a reset because [`next_failure`] starts from `(now, 0)` when the count is
/// empty.
pub async fn delete_login_failed_cache(ctx: &Ctx, user: &str) -> FrappeResult<()> {
    ctx.site.cache.hdel(COUNT_HASH, &[user]).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;
    use karat_core::clock::FixedClock;
    use karat_core::{RequestHead, SingleDoc};
    use serde_json::Value as Json;
    use std::sync::Arc;
    use time::macros::datetime;

    /// Rule A9 (K-M5-9) on the failure path (proposed by G3-fix-b, review G3 section 4.5): on drop, also when a test
    /// panics before its normal cleanup, the guard deletes all `<prefix>|*` keys in the Redis at `url` (the pattern of
    /// the `Work` guard in `karat-cli/tests/backup_restore.rs`). A new Redis client on its own thread and runtime: the
    /// test's client is bound to the test runtime, and that `current_thread` runtime is blocked until this drop is
    /// done.
    pub(crate) struct A9Keys {
        url: String,
        prefix: String,
    }

    impl A9Keys {
        pub(crate) fn new(url: &str, prefix: &str) -> Self {
            Self {
                url: url.to_owned(),
                prefix: prefix.to_owned(),
            }
        }
    }

    impl Drop for A9Keys {
        fn drop(&mut self) {
            let (url, prefix) = (self.url.clone(), self.prefix.clone());
            let done = std::thread::spawn(move || -> Result<u64, String> {
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|e| e.to_string())?;
                rt.block_on(async {
                    let backend: std::sync::Arc<dyn karat_core::cache::CacheBackend> =
                        std::sync::Arc::new(karat_db::cache::RedisBackend::new(&url));
                    karat_core::cache::SiteCache::new(backend, &prefix)
                        .delete_pattern("*")
                        .await
                        .map_err(|e| e.to_string())
                })
            })
            .join();
            if !matches!(done, Ok(Ok(_))) {
                eprintln!(
                    "A9: Redis keys {}|* were not deleted: {done:?}",
                    self.prefix
                );
            }
        }
    }

    /// Negative test of A9 (proposed by G3-fix-b): a test that panics after writing keys with a random prefix does not
    /// leave its keys in Karat's shared Redis if it holds [`A9Keys`]; without the guard the keys stay (proof that this
    /// test catches the failure path). The panic happens inside a `current_thread` runtime, the same as
    /// `#[tokio::test]`.
    #[test]
    fn a9_guard_drops_keys_when_test_panics() {
        let Some(url) = std::env::var("KARAT_TEST_REDIS")
            .ok()
            .filter(|u| !u.is_empty())
        else {
            eprintln!("KARAT_TEST_REDIS is not set, A9 test skipped");
            return;
        };
        let on_runtime = |url: String, prefix: String, guarded: bool, panic: bool| {
            std::thread::spawn(move || {
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .unwrap();
                rt.block_on(async {
                    let _a9 = guarded.then(|| A9Keys::new(&url, &prefix));
                    let backend: std::sync::Arc<dyn karat_core::cache::CacheBackend> =
                        std::sync::Arc::new(karat_db::cache::RedisBackend::new(&url));
                    let cache = karat_core::cache::SiteCache::new(backend, &prefix);
                    if panic {
                        assert!(cache.raw_set_nx_ex("a9", "1", 300).await.unwrap());
                        panic!("deliberate panic before the normal cleanup (A9 test)");
                    }
                    cache
                        .backend()
                        .keys(&format!("{prefix}|*"))
                        .await
                        .unwrap()
                        .len()
                })
            })
            .join()
        };
        for guarded in [true, false] {
            let prefix = format!(
                "karat_test_a9_auth_{}_{}",
                std::process::id(),
                u8::from(guarded)
            );
            let died = on_runtime(url.clone(), prefix.clone(), guarded, true);
            assert!(died.is_err(), "the mock test must panic");
            let left = on_runtime(url.clone(), prefix.clone(), false, false).unwrap();
            assert_eq!(left, usize::from(!guarded), "guarded={guarded}");
            drop(A9Keys::new(&url, &prefix));
            assert_eq!(on_runtime(url.clone(), prefix, false, false).unwrap(), 0);
        }
    }

    const S: i64 = 1_000_000;

    fn ctx_with(
        settings: &[(&str, i64)],
        clock: Arc<FixedClock>,
        cache_site: Option<Arc<karat_core::Site>>,
    ) -> Ctx {
        let site = cache_site.unwrap_or_else(|| {
            let opts = sqlx::mysql::MySqlConnectOptions::new()
                .host("127.0.0.1")
                .port(1);
            let pool = sqlx::mysql::MySqlPoolOptions::new().connect_lazy_with(opts);
            Arc::new(karat_core::Site::with_memory_cache(
                "test.localhost",
                karat_core::SiteConfig::default(),
                pool,
            ))
        });
        let mut ss = SingleDoc::new("System Settings");
        for (k, v) in settings {
            ss.values.insert((*k).to_owned(), Some(v.to_string()));
        }
        let mut ctx = Ctx::new(
            site,
            RequestHead::for_test("POST", "/api/method/login", &[]),
            clock,
            Arc::new(ss),
        );
        ctx.request_ip = Some("203.0.113.77".into());
        ctx
    }

    fn st(count: Option<i64>, first: Option<i64>) -> AttemptState {
        AttemptState {
            count,
            first_failed_us: first,
        }
    }

    /// Oracle evidence `docs/m5/auth.md` 3.3: (10, 60) count 10 is allowed, 11 is locked at 0 and 59 seconds, released
    /// at 61.
    #[test]
    fn threshold_10_11_and_window_59_61() {
        let t0 = 1_000 * S;
        assert!(is_allowed(st(Some(10), Some(t0)), t0, 10, 60));
        assert!(!is_allowed(st(Some(11), Some(t0)), t0, 10, 60));
        assert!(!is_allowed(st(Some(11), Some(t0)), t0 + 59 * S, 10, 60));
        assert!(is_allowed(st(Some(11), Some(t0)), t0 + 61 * S, 10, 60));
        // Exactly at the limit: `time + interval > now` is false, so allowed.
        assert!(is_allowed(st(Some(11), Some(t0)), t0 + 60 * S, 10, 60));
        // Without a time or without a count: allowed.
        assert!(is_allowed(st(Some(99), None), t0, 10, 60));
        assert!(is_allowed(st(None, Some(t0)), t0, 10, 60));
    }

    /// `add_failure_attempt`: the count goes up in the window since the first failure (the time does not move), reset
    /// after it.
    #[test]
    fn next_failure_and_window_reset() {
        let t0 = 5_000 * S;
        assert_eq!(next_failure(st(None, None), t0, 60), (t0, 1));
        assert_eq!(
            next_failure(st(Some(1), Some(t0)), t0 + 30 * S, 60),
            (t0, 2)
        );
        assert_eq!(
            next_failure(st(Some(5), Some(t0)), t0 + 59 * S, 60),
            (t0, 6)
        );
        assert_eq!(
            next_failure(st(Some(5), Some(t0)), t0 + 61 * S, 60),
            (t0 + 61 * S, 1)
        );
        // An empty or 0 (falsy) count starts from now even if an old time is still there.
        assert_eq!(
            next_failure(st(None, Some(t0)), t0 + 10 * S, 60),
            (t0 + 10 * S, 1)
        );
        assert_eq!(
            next_failure(st(Some(0), Some(t0)), t0 + 10 * S, 60),
            (t0 + 10 * S, 1)
        );
        // lock_interval 0: every failure starts a new window.
        assert_eq!(next_failure(st(Some(3), Some(t0)), t0, 0), (t0, 1));
    }

    /// The full flow with `FixedClock` and an in-memory cache: 11 failures within 60 seconds lock, a rejected attempt
    /// does not increase the count, the end of the window unlocks, success deletes both fields.
    #[tokio::test]
    async fn lockout_flow_fixed_clock() {
        let clock = Arc::new(FixedClock::new(datetime!(2026-12-14 00:00 UTC)));
        let settings = [
            ("allow_consecutive_login_attempts", 10),
            ("allow_login_after_fail", 60),
        ];
        let mut ctx = ctx_with(&settings, clock.clone(), None);
        for _ in 0..11 {
            let t = get_login_attempt_tracker(&mut ctx, Some("u@example.com"), true)
                .await
                .unwrap();
            t.add_failure_attempt(&mut ctx).await.unwrap();
            clock.advance(time::Duration::seconds(1));
        }
        // The 12th attempt (11 seconds after the first failure): SecurityException 500 with the Frappe message.
        let err = get_login_attempt_tracker(&mut ctx, Some("u@example.com"), true)
            .await
            .err()
            .unwrap();
        assert_eq!(err.exc, ExcType::SecurityException);
        assert_eq!(err.http_status_code(), 500);
        assert_eq!(
            ctx.message_log.last().map(|m| m.message.clone()),
            Some(Json::String(
                "Your account has been locked and will resume after 60 seconds".into()
            ))
        );
        let tracker = LoginAttemptTracker::new(Some("u@example.com"), 10, 60);
        let state = tracker.state(&ctx).await.unwrap();
        assert_eq!(
            state.count,
            Some(11),
            "a rejected attempt does not increase count"
        );
        // raise_locked_exception=False does not raise.
        assert!(
            get_login_attempt_tracker(&mut ctx, Some("u@example.com"), false)
                .await
                .is_ok()
        );
        // 59 seconds since the first failure: still locked; 61: released.
        clock.set(datetime!(2026-12-14 00:00:59 UTC));
        assert!(!tracker.is_user_allowed(&mut ctx).await.unwrap());
        clock.set(datetime!(2026-12-14 00:01:01 UTC));
        assert!(tracker.is_user_allowed(&mut ctx).await.unwrap());
        // A failure after the window: the count is 1 again, the time = now.
        tracker.add_failure_attempt(&mut ctx).await.unwrap();
        let state = tracker.state(&ctx).await.unwrap();
        assert_eq!(state.count, Some(1));
        assert_eq!(
            state.first_failed_us,
            Some(datetime!(2026-12-14 00:01:01 UTC).unix_timestamp() * S)
        );
        // Success deletes both fields; other keys are not touched.
        let other = LoginAttemptTracker::new(Some("203.0.113.77"), 10, 60);
        other.add_failure_attempt(&mut ctx).await.unwrap();
        tracker.add_success_attempt(&mut ctx).await.unwrap();
        assert_eq!(tracker.state(&ctx).await.unwrap(), AttemptState::default());
        assert_eq!(other.state(&ctx).await.unwrap().count, Some(1));
    }

    /// `allow_consecutive_login_attempts` = 0: no lock check, but the tracker still writes with the defaults (3, 300).
    #[tokio::test]
    async fn disabled_tracking_still_writes() {
        let clock = Arc::new(FixedClock::new(datetime!(2026-12-14 00:00 UTC)));
        let mut ctx = ctx_with(&[("allow_login_after_fail", 60)], clock.clone(), None);
        for _ in 0..20 {
            let t = get_login_attempt_tracker(&mut ctx, Some("x@example.com"), true)
                .await
                .unwrap();
            assert_eq!((t.max_failed(), t.lock_interval_secs()), (3, 300));
            t.add_failure_attempt(&mut ctx).await.unwrap();
            clock.advance(time::Duration::seconds(10));
        }
        let t = LoginAttemptTracker::new(Some("x@example.com"), 3, 300);
        // 20 failures within 200 seconds (< 300): count 20, never rejected.
        assert_eq!(t.state(&ctx).await.unwrap().count, Some(20));
        // The default window of 300 seconds: a failure at second 310 since the first one starts over.
        clock.set(datetime!(2026-12-14 00:05:10 UTC));
        t.add_failure_attempt(&mut ctx).await.unwrap();
        assert_eq!(t.state(&ctx).await.unwrap().count, Some(1));
    }

    /// Key `None`: reads are empty, writes are no-ops; `delete_login_failed_cache` only deletes the count.
    #[tokio::test]
    async fn none_key_and_delete_count_only() {
        let clock = Arc::new(FixedClock::new(datetime!(2026-12-14 00:00 UTC)));
        let mut ctx = ctx_with(&[], clock, None);
        let none = LoginAttemptTracker::new(None, 3, 300);
        none.add_failure_attempt(&mut ctx).await.unwrap();
        none.add_success_attempt(&mut ctx).await.unwrap();
        assert_eq!(none.state(&ctx).await.unwrap(), AttemptState::default());
        assert!(none.is_user_allowed(&mut ctx).await.unwrap());
        // Empty key: hget returns None (falsy key) although hset writes.
        let empty = LoginAttemptTracker::new(Some(""), 3, 300);
        empty.add_failure_attempt(&mut ctx).await.unwrap();
        empty.add_failure_attempt(&mut ctx).await.unwrap();
        assert_eq!(empty.state(&ctx).await.unwrap(), AttemptState::default());
        let u = LoginAttemptTracker::new(Some("u@example.com"), 3, 300);
        u.add_failure_attempt(&mut ctx).await.unwrap();
        delete_login_failed_cache(&ctx, "u@example.com")
            .await
            .unwrap();
        let state = u.state(&ctx).await.unwrap();
        assert_eq!(state.count, None);
        assert!(state.first_failed_us.is_some(), "the time is not deleted");
    }

    /// The `for_user_and_ip` contract: the IP is checked first; a locked IP raises even if the user is clean.
    #[tokio::test]
    async fn for_user_and_ip_checks_ip_first() {
        let clock = Arc::new(FixedClock::new(datetime!(2026-12-14 00:00 UTC)));
        let settings = [
            ("allow_consecutive_login_attempts", 2),
            ("allow_login_after_fail", 60),
        ];
        let mut ctx = ctx_with(&settings, clock, None);
        let v = LoginAttemptTracker::for_user_and_ip(&mut ctx, "u@example.com")
            .await
            .unwrap();
        assert_eq!(
            v.iter().map(LoginAttemptTracker::key).collect::<Vec<_>>(),
            vec![Some("203.0.113.77"), Some("u@example.com")]
        );
        for _ in 0..3 {
            v[0].add_failure_attempt(&mut ctx).await.unwrap();
        }
        let err = LoginAttemptTracker::for_user_and_ip(&mut ctx, "u@example.com")
            .await
            .err()
            .unwrap();
        assert_eq!(err.exc, ExcType::SecurityException);
    }

    /// Karat's real Redis (`KARAT_TEST_REDIS`): two `Site`s with separate Redis connections (the equivalent of two
    /// Karat processes) share the `login_failed_*` hashes per DB prefix; alternating failures lock in both, a success
    /// in one process unlocks the other. A random prefix per test, deleted afterwards.
    #[tokio::test]
    async fn real_redis_two_sites_share_tracker() {
        let Some(url) = std::env::var("KARAT_TEST_REDIS")
            .ok()
            .filter(|u| !u.is_empty())
        else {
            eprintln!("KARAT_TEST_REDIS is not set, Redis test skipped");
            return;
        };
        let db = format!("karat_test_tracker_{}", std::process::id());
        let _a9 = A9Keys::new(&url, &db);
        let mk = || {
            let backend: Arc<dyn karat_core::cache::CacheBackend> =
                Arc::new(karat_db::cache::RedisBackend::new(&url));
            let opts = sqlx::mysql::MySqlConnectOptions::new()
                .host("127.0.0.1")
                .port(1);
            let pool = sqlx::mysql::MySqlPoolOptions::new().connect_lazy_with(opts);
            Arc::new(karat_core::Site::new(
                "test.localhost",
                karat_core::SiteConfig::default(),
                pool,
                karat_core::cache::SiteCache::new(backend, &db),
                Arc::default(),
            ))
        };
        let (sa, sb) = (mk(), mk());
        sa.cache.delete_pattern("*").await.unwrap();
        let clock = Arc::new(FixedClock::new(datetime!(2026-12-14 00:00 UTC)));
        let settings = [
            ("allow_consecutive_login_attempts", 10),
            ("allow_login_after_fail", 60),
        ];
        let mut a = ctx_with(&settings, clock.clone(), Some(sa.clone()));
        let mut b = ctx_with(&settings, clock.clone(), Some(sb));
        for i in 0..11 {
            let c = if i % 2 == 0 { &mut a } else { &mut b };
            let t = get_login_attempt_tracker(c, Some("u@example.com"), true)
                .await
                .unwrap();
            t.add_failure_attempt(c).await.unwrap();
        }
        for c in [&mut a, &mut b] {
            let err = get_login_attempt_tracker(c, Some("u@example.com"), true)
                .await
                .err()
                .map(|e| e.exc);
            assert_eq!(err, Some(ExcType::SecurityException));
        }
        let t = LoginAttemptTracker::new(Some("u@example.com"), 10, 60);
        assert_eq!(t.state(&b).await.unwrap().count, Some(11));
        t.add_success_attempt(&mut a).await.unwrap();
        assert!(
            get_login_attempt_tracker(&mut b, Some("u@example.com"), true)
                .await
                .is_ok()
        );
        sa.cache.delete_pattern("*").await.unwrap();
    }

    /// Two `Ctx`s (two "processes") that share a cache backend: failures from both are counted together, and a lock
    /// reached in one `Ctx` rejects the login in the other `Ctx` (the test with two real processes:
    /// `tests/auth_db.rs`).
    #[tokio::test]
    async fn two_ctx_share_cache() {
        let clock = Arc::new(FixedClock::new(datetime!(2026-12-14 00:00 UTC)));
        let settings = [
            ("allow_consecutive_login_attempts", 10),
            ("allow_login_after_fail", 60),
        ];
        let a = ctx_with(&settings, clock.clone(), None);
        let site = a.site.clone();
        let mut a = a;
        let mut b = ctx_with(&settings, clock.clone(), Some(site));
        for i in 0..11 {
            let c = if i % 2 == 0 { &mut a } else { &mut b };
            let t = get_login_attempt_tracker(c, Some("u@example.com"), true)
                .await
                .unwrap();
            t.add_failure_attempt(c).await.unwrap();
        }
        for c in [&mut a, &mut b] {
            let err = get_login_attempt_tracker(c, Some("u@example.com"), true)
                .await
                .err()
                .map(|e| e.exc);
            assert_eq!(err, Some(ExcType::SecurityException));
        }
    }
}
