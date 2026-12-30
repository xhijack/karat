//! The `@rate_limit` decorator (FR-AUTH-7, M5-D14): `frappe/rate_limiter.py:rate_limit` (104-191).
//!
//! Upstream wraps a whitelisted function in two layers: `whitelist` puts `validate_argument_types` on the outside
//! (`frappe/__init__.py:whitelist.innerfn` 463-482), so pydantic type validation (`FrappeTypeError` 417) runs
//! **before** the counter, while CPython's binding (`TypeError` for missing or duplicate arguments, 500) happens inside
//! `rate_limit.wrapper` at `fn(*args, **kwargs)`, **after** the counter is raised. Karat splits
//! [`MethodSpec::call_bind`] in the same order ([`bind_checked`]): [`MethodSpec::prepare_call`] (phase 1),
//! [`check`], then [`MethodSpec::finish_call`] (phase 2).
//!
//! Counter: `SET <db>|rl:<counter>:<identity>:<seconds> 0 EX seconds NX`, then `INCRBY 1`; a value > limit writes
//! `Retry-After = max(TTL, 1)` to `frappe.local.response_headers` and throws `RateLimitExceededError` 429. The counter
//! is still raised by rejected requests. Redis errors are not swallowed (raw redis-py commands, not `RedisWrapper`).
//!
//! An in-process `frappe.call` (`api::Dispatcher`, e.g. `search_widget` with a `query` method that has `@rate_limit`)
//! uses [`call_checked`]: the `rate_limit` wrapper is part of the function itself, so the counter is raised there too
//! as long as there is a `frappe.request` (jobs and the CLI without a request are skipped). For a spec with
//! `@rate_limit`, the types of positional arguments are not validated and surplus ones only become a `TypeError` after
//! the counter (see [`MethodSpec::prepare_call`]).

use crate::registry::{Args, Limit, MethodSpec, RateLimit};
use karat_core::{Ctx, ExcType, FrappeError, FrappeResult, GUEST};
use serde_json::{Map, Value as Json};

/// The `frappe.throw` message when the quota is used up (`rate_limiter.py` 186-189).
pub const RATE_LIMIT_MESSAGE: &str =
    "You hit the rate limit because of too many requests. Please try after sometime.";

/// `frappe.call` with `@rate_limit` from HTTP: phase 1 of the binding (`get_newargs`, `transform_parameter_types`), the
/// [`check`] if the spec uses `@rate_limit`, then phase 2 (CPython binding). Without `@rate_limit` the same as
/// [`MethodSpec::bind`].
pub async fn bind_checked(ctx: &mut Ctx, spec: &MethodSpec) -> FrappeResult<Args> {
    let prepared = spec.prepare_call(Vec::new(), &ctx.form_dict)?;
    if let Some(rl) = spec.rate_limit {
        check(ctx, spec, &rl).await?;
    }
    spec.finish_call(prepared)
}

/// In-process `frappe.call(fn, *args, **kwargs)` (`frappe/__init__.py:call`, used by `api::Dispatcher`):
/// `get_newargs` and `validate_argument_types` ([`MethodSpec::prepare_call`]), `rate_limit.wrapper` ([`check`]) if
/// the spec uses `@rate_limit`, then CPython binding ([`MethodSpec::finish_call`]). Without `@rate_limit` the same as
/// [`MethodSpec::call_bind`].
pub async fn call_checked(
    ctx: &mut Ctx,
    spec: &MethodSpec,
    args: Vec<Json>,
    kwargs: &Map<String, Json>,
) -> FrappeResult<Args> {
    let prepared = spec.prepare_call(args, kwargs)?;
    if let Some(rl) = spec.rate_limit {
        check(ctx, spec, &rl).await?;
    }
    spec.finish_call(prepared)
}

/// The body of `rate_limit.wrapper` before `fn(*args, **kwargs)` (`rate_limiter.py` 150-189).
pub async fn check(ctx: &mut Ctx, spec: &MethodSpec, rl: &RateLimit) -> FrappeResult<()> {
    // `if not frappe.request or (methods != "ALL" and frappe.request.method and method.upper() not in methods)`.
    if ctx.request.is_none() {
        return Ok(());
    }
    if let Some(methods) = rl.methods {
        let method = ctx.request.method.to_ascii_uppercase();
        if !method.is_empty() && !methods.contains(&method.as_str()) {
            return Ok(());
        }
    }
    // `_limit = limit() if callable(limit) else limit` is evaluated before the identity.
    let limit = match rl.limit {
        Limit::Fixed(n) => n,
        Limit::Dynamic(f) => f(ctx).await?,
    };
    let identity = identity(ctx, rl)?;
    let counter = match rl.endpoint {
        Some(e) => e.to_owned(),
        None => format!("{}.{}", spec.py_module, spec.py_name),
    };
    // `make_key(f"rl:{counter}:{identity}") + f":{seconds}"` (seconds is not callable for any user in Karat).
    let key = format!("rl:{counter}:{identity}:{}", rl.seconds);
    let cache = ctx.site.cache.clone();
    cache.raw_set_nx_ex(&key, "0", rl.seconds).await?;
    let value = cache.raw_incrby(&key, 1).await?;
    if exceeds(value, limit) {
        let ttl = cache.raw_ttl(&key).await?;
        let retry_after = ttl.max(1).to_string();
        if let Ok(v) = axum::http::HeaderValue::from_str(&retry_after) {
            ctx.response_headers
                .insert(axum::http::header::RETRY_AFTER, v);
        }
        return Err(ctx.throw(ExcType::RateLimitExceededError, RATE_LIMIT_MESSAGE));
    }
    Ok(())
}

/// `value > _limit` (the Redis counter is signed; the limit is `u64`).
fn exceeds(value: i64, limit: u64) -> bool {
    u64::try_from(value).is_ok_and(|v| v > limit)
}

/// The counter identity (`rate_limiter.py` 158-180).
fn identity(ctx: &mut Ctx, rl: &RateLimit) -> FrappeResult<String> {
    let ip = if rl.ip_based {
        ctx.request_ip.clone()
    } else {
        None
    };
    // `frappe.form_dict.get(key, "") if key else None`.
    let user_key: Option<Json> = rl.key.map(|k| {
        ctx.form_dict
            .get(k)
            .cloned()
            .unwrap_or_else(|| Json::String(String::new()))
    });
    let identity: Option<String> = if rl.user_based {
        let user = ctx.user.clone();
        let mut identity = if !user.is_empty() && user != GUEST {
            user
        } else if let Some(ip) = ip.clone() {
            ip
        } else {
            ctx.request_ip.clone().unwrap_or_else(|| GUEST.to_owned())
        };
        if let Some(uk) = user_key.as_ref().filter(|v| karat_core::pystr::truthy(v)) {
            identity = format!("{identity}:{}", py_str(uk));
        }
        Some(identity)
    } else {
        let mut identity: Option<String> = None;
        if let Some(uk) = user_key.as_ref()
            && rl.ip_based
        {
            // `":".join([ip, user_key])`: a member that is not a str -> TypeError.
            let ip = ip.clone().ok_or_else(|| join_error(0, "NoneType"))?;
            let Json::String(uk) = uk else {
                return Err(join_error(1, type_name(uk)));
            };
            identity = Some(format!("{ip}:{uk}"));
        }
        // `identity or ip or user_key`.
        identity
            .filter(|s| !s.is_empty())
            .or_else(|| ip.filter(|s| !s.is_empty()))
            .or_else(|| {
                user_key
                    .filter(karat_core::pystr::truthy)
                    .map(|v| py_str(&v))
            })
    };
    match identity.filter(|s| !s.is_empty()) {
        Some(id) => Ok(id),
        None => Err(ctx.throw(
            ExcType::ValidationError,
            "Either key, IP flag, or User flag is required.",
        )),
    }
}

/// `TypeError: sequence item N: expected str instance, X found` (`str.join`).
fn join_error(index: usize, ty: &str) -> FrappeError {
    FrappeError::new(
        ExcType::TypeError,
        format!("sequence item {index}: expected str instance, {ty} found"),
    )
}

/// `type(value).__name__` for a JSON value.
fn type_name(v: &Json) -> &'static str {
    match v {
        Json::Null => "NoneType",
        Json::Bool(_) => "bool",
        Json::Number(n) if n.is_f64() => "float",
        Json::Number(_) => "int",
        Json::String(_) => "str",
        Json::Array(_) => "list",
        Json::Object(_) => "dict",
    }
}

/// `str(value)` for the counter key (a key internal to Karat; it only has to be deterministic and tell values apart).
fn py_str(v: &Json) -> String {
    match v {
        Json::String(s) => s.clone(),
        Json::Bool(true) => "True".to_owned(),
        Json::Bool(false) => "False".to_owned(),
        Json::Null => "None".to_owned(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;
    use crate::registry::{Param, ParamType};
    use karat_core::{BoxFuture, RequestHead, SingleDoc};
    use serde_json::{Map, json};
    use std::sync::Arc;

    /// Rule A9 (K-M5-9) on the failure path (proposal G3-fix-b, review G3 section 4.5): on drop, also when the test
    /// panics before its normal cleanup, the guard deletes all keys `<prefix>|*` in the Redis `url` (the pattern of the
    /// guard `Work` in `karat-cli/tests/backup_restore.rs`). A new Redis client on its own thread and runtime: the
    /// test's client is bound to the test runtime, and that `current_thread` runtime is held up until this drop is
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

    /// Negative test for A9 (proposal G3-fix-b): a test that panics after it wrote keys with a random prefix leaves no
    /// keys in the shared Karat Redis if it holds [`A9Keys`]; without the guard the keys stay behind (proof that this
    /// test catches the failure path). The panic happens inside a `current_thread` runtime, same as `#[tokio::test]`.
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
                "karat_test_a9_http_{}_{}",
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

    fn noop<'a>(_ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, crate::MethodResult> {
        Box::pin(async { Ok(None) })
    }

    fn site() -> Arc<karat_core::Site> {
        let opts = sqlx::mysql::MySqlConnectOptions::new()
            .host("127.0.0.1")
            .port(1);
        let pool = sqlx::mysql::MySqlPoolOptions::new().connect_lazy_with(opts);
        Arc::new(karat_core::Site::with_memory_cache(
            "test.localhost",
            karat_core::SiteConfig::default(),
            pool,
        ))
    }

    fn ctx(site: &Arc<karat_core::Site>, method: &str, ip: Option<&str>) -> Ctx {
        let mut c = Ctx::new(
            site.clone(),
            RequestHead::for_test(method, "/api/method/x.y.f", &[]),
            Arc::new(karat_core::SystemClock),
            Arc::new(SingleDoc::new("System Settings")),
        );
        c.request_ip = ip.map(str::to_owned);
        c
    }

    fn spec(rl: RateLimit) -> MethodSpec {
        MethodSpec::new("x.y.f", noop)
            .params(&[Param::required("email", ParamType::Str)])
            .rate_limit(rl)
    }

    fn form(v: Json) -> Map<String, Json> {
        match v {
            Json::Object(m) => m,
            _ => Map::new(),
        }
    }

    fn rl(limit: u64) -> RateLimit {
        RateLimit {
            limit: Limit::Fixed(limit),
            seconds: 3600,
            ..RateLimit::default()
        }
    }

    /// Oracle evidence `docs/m5/auth.md` 3.4: quota 3, the 4th and 5th request are rejected with 429 and `Retry-After`,
    /// the counter is still raised by rejected requests (value 5).
    #[tokio::test]
    async fn quota_and_retry_after() {
        let s = site();
        let sp = spec(rl(3));
        let rl = sp.rate_limit.unwrap();
        for i in 1..=5 {
            let mut c = ctx(&s, "POST", Some("203.0.113.80"));
            let res = check(&mut c, &sp, &rl).await;
            if i <= 3 {
                assert!(res.is_ok(), "{i}");
                assert!(c.response_headers.get("retry-after").is_none());
            } else {
                let e = res.err().unwrap();
                assert_eq!(e.exc, ExcType::RateLimitExceededError);
                assert_eq!(e.http_status_code(), 429);
                assert_eq!(
                    c.response_headers
                        .get("retry-after")
                        .and_then(|v| v.to_str().ok()),
                    Some("3600")
                );
                assert_eq!(
                    c.message_log.last().map(|m| m.message.clone()),
                    Some(Json::String(RATE_LIMIT_MESSAGE.into()))
                );
            }
        }
        let key = "rl:x.y.f:203.0.113.80:3600";
        assert_eq!(s.cache.raw_get(key).await.unwrap().as_deref(), Some("5"));
        assert_eq!(s.cache.raw_ttl(key).await.unwrap(), 3600);
        // Another IP: its own counter.
        let mut c = ctx(&s, "POST", Some("203.0.113.81"));
        assert!(check(&mut c, &sp, &rl).await.is_ok());
    }

    /// Type validation comes before the counter (not raised), a missing required argument after the counter (raised,
    /// then 429).
    #[tokio::test]
    async fn type_counter_argument_order() {
        let s = site();
        let sp = spec(rl(2));
        let mut c = ctx(&s, "POST", Some("10.0.0.1"));
        c.form_dict = form(json!({"email": 5}));
        let e = bind_checked(&mut c, &sp).await.err().unwrap();
        assert_eq!(e.exc, ExcType::FrappeTypeError);
        assert_eq!(
            s.cache.raw_get("rl:x.y.f:10.0.0.1:3600").await.unwrap(),
            None
        );
        for _ in 0..2 {
            let mut c = ctx(&s, "POST", Some("10.0.0.1"));
            let e = bind_checked(&mut c, &sp).await.err().unwrap();
            assert_eq!(e.exc, ExcType::TypeError);
            assert_eq!(
                e.message,
                "f() missing 1 required positional argument: 'email'"
            );
        }
        let mut c = ctx(&s, "POST", Some("10.0.0.1"));
        c.form_dict = form(json!({"email": "a@b.c"}));
        let e = bind_checked(&mut c, &sp).await.err().unwrap();
        assert_eq!(e.exc, ExcType::RateLimitExceededError);
        // A spec without `@rate_limit`: a normal bind without a counter.
        let plain =
            MethodSpec::new("x.y.g", noop).params(&[Param::required("email", ParamType::Str)]);
        let mut c = ctx(&s, "POST", Some("10.0.0.1"));
        c.form_dict = form(json!({"email": "a@b.c"}));
        assert!(bind_checked(&mut c, &plain).await.is_ok());
        assert_eq!(
            s.cache.raw_get("rl:x.y.g:10.0.0.1:3600").await.unwrap(),
            None
        );
    }

    /// In-process `frappe.call` ([`call_checked`], `api::Dispatcher`): the call shape of `search_widget` (six
    /// positional arguments) to a function with `@rate_limit` raises the counter and then gives a binding `TypeError`,
    /// until 429; the types of positional arguments are not validated (`rate_limit.wrapper` has `co_argcount` 0),
    /// kwargs are validated before the counter; without a request (job) nothing is counted.
    #[tokio::test]
    async fn frappe_call_in_process() {
        let s = site();
        let sp = MethodSpec::new("frappe.www.login.send_login_link", noop)
            .params(&[
                Param::required("email", ParamType::Str),
                Param::optional("redirect_to", ParamType::Str),
            ])
            .rate_limit(rl(2));
        let six = || {
            vec![
                json!("User"),
                json!("txt"),
                json!("name"),
                json!(0),
                json!(10),
                Json::Null,
            ]
        };
        let key = "rl:frappe.www.login.send_login_link:10.2.2.2:3600";
        for i in 1..=2 {
            let mut c = ctx(&s, "GET", Some("10.2.2.2"));
            let e = call_checked(&mut c, &sp, six(), &form(json!({"as_dict": false})))
                .await
                .err()
                .unwrap();
            assert_eq!(e.exc, ExcType::TypeError);
            assert_eq!(
                e.message,
                "send_login_link() takes from 1 to 2 positional arguments but 6 were given"
            );
            assert_eq!(
                s.cache.raw_get(key).await.unwrap().as_deref(),
                Some(i.to_string().as_str())
            );
        }
        let mut c = ctx(&s, "GET", Some("10.2.2.2"));
        let e = call_checked(&mut c, &sp, six(), &Map::new())
            .await
            .err()
            .unwrap();
        assert_eq!(e.exc, ExcType::RateLimitExceededError);
        assert_eq!(s.cache.raw_get(key).await.unwrap().as_deref(), Some("3"));

        // A positional argument that is not a str is passed on as is; a kwarg with a wrong type is rejected before the
        // counter.
        let mut c = ctx(&s, "POST", Some("10.2.2.3"));
        let a = call_checked(&mut c, &sp, vec![json!(5)], &Map::new())
            .await
            .unwrap();
        assert_eq!(a.get("email"), Some(&json!(5)));
        let mut c = ctx(&s, "POST", Some("10.2.2.4"));
        let e = call_checked(&mut c, &sp, Vec::new(), &form(json!({"email": 5})))
            .await
            .err()
            .unwrap();
        assert_eq!(e.exc, ExcType::FrappeTypeError);
        assert_eq!(
            s.cache
                .raw_get("rl:frappe.www.login.send_login_link:10.2.2.4:3600")
                .await
                .unwrap(),
            None
        );

        // Job/CLI (`frappe.request` None): no counter.
        for _ in 0..4 {
            let mut job = Ctx::new(
                s.clone(),
                RequestHead::none(),
                Arc::new(karat_core::SystemClock),
                Arc::new(SingleDoc::new("System Settings")),
            );
            job.request_ip = Some("10.2.2.5".into());
            assert!(
                call_checked(&mut job, &sp, Vec::new(), &form(json!({"email": "a@b.c"})))
                    .await
                    .is_ok()
            );
        }
        assert_eq!(
            s.cache
                .raw_get("rl:frappe.www.login.send_login_link:10.2.2.5:3600")
                .await
                .unwrap(),
            None
        );
    }

    /// `methods` (POST only), no request (job/CLI), callable limit, `endpoint`.
    #[tokio::test]
    async fn methods_without_request_callable_endpoint() {
        let s = site();
        let post_only = RateLimit {
            methods: Some(&["POST"]),
            ..rl(0)
        };
        let sp = spec(post_only);
        let mut c = ctx(&s, "GET", Some("10.0.0.2"));
        assert!(
            check(&mut c, &sp, &post_only).await.is_ok(),
            "GET is skipped"
        );
        let mut c = ctx(&s, "POST", Some("10.0.0.2"));
        assert!(
            check(&mut c, &sp, &post_only).await.is_err(),
            "POST limit 0"
        );
        let mut job = Ctx::new(
            s.clone(),
            RequestHead::none(),
            Arc::new(karat_core::SystemClock),
            Arc::new(SingleDoc::new("System Settings")),
        );
        assert!(
            check(&mut job, &sp, &post_only).await.is_ok(),
            "without a request"
        );

        fn dyn_limit<'a>(ctx: &'a mut Ctx) -> BoxFuture<'a, Result<u64, FrappeError>> {
            Box::pin(async move { Ok(if ctx.user == "Administrator" { 1000 } else { 1 }) })
        }
        let dynamic = RateLimit {
            limit: Limit::Dynamic(dyn_limit),
            endpoint: Some("ep.custom"),
            ..rl(0)
        };
        let sp = spec(dynamic);
        let mut c = ctx(&s, "POST", Some("10.0.0.3"));
        assert!(check(&mut c, &sp, &dynamic).await.is_ok());
        let mut c = ctx(&s, "POST", Some("10.0.0.3"));
        assert!(check(&mut c, &sp, &dynamic).await.is_err(), "Guest limit 1");
        // The same IP key: Administrator still passes after the Guest quota is used up (auth.md pitfall 8).
        let mut c = ctx(&s, "POST", Some("10.0.0.3"));
        c.user = "Administrator".into();
        assert!(check(&mut c, &sp, &dynamic).await.is_ok());
        assert_eq!(
            s.cache
                .raw_get("rl:ep.custom:10.0.0.3:3600")
                .await
                .unwrap()
                .as_deref(),
            Some("3")
        );
    }

    /// The identity matrix (`key`, `ip_based`, `user_based`).
    #[tokio::test]
    async fn identity_matrix() {
        let s = site();
        let mut c = ctx(&s, "POST", Some("10.1.1.1"));
        c.form_dict = form(json!({"usr": "u@x", "n": 5}));
        let id = |c: &mut Ctx, rl: RateLimit| identity(c, &rl);
        assert_eq!(id(&mut c, rl(1)).unwrap(), "10.1.1.1");
        let with_key = RateLimit {
            key: Some("usr"),
            ..rl(1)
        };
        assert_eq!(id(&mut c, with_key).unwrap(), "10.1.1.1:u@x");
        let key_only = RateLimit {
            key: Some("usr"),
            ip_based: false,
            ..rl(1)
        };
        assert_eq!(id(&mut c, key_only).unwrap(), "u@x");
        let key_int = RateLimit {
            key: Some("n"),
            ..rl(1)
        };
        assert_eq!(
            id(&mut c, key_int).err().map(|e| e.exc),
            Some(ExcType::TypeError)
        );
        let missing_key = RateLimit {
            key: Some("nope"),
            ..rl(1)
        };
        assert_eq!(id(&mut c, missing_key).unwrap(), "10.1.1.1:");
        let user_based = RateLimit {
            user_based: true,
            ..rl(1)
        };
        assert_eq!(id(&mut c, user_based).unwrap(), "10.1.1.1", "Guest: IP");
        c.user = "u@example.com".into();
        assert_eq!(id(&mut c, user_based).unwrap(), "u@example.com");
        let user_key = RateLimit {
            user_based: true,
            key: Some("usr"),
            ..rl(1)
        };
        assert_eq!(id(&mut c, user_key).unwrap(), "u@example.com:u@x");
        // Without an IP and without a key: ValidationError.
        let mut c = ctx(&s, "POST", None);
        let e = id(&mut c, rl(1)).err().unwrap();
        assert_eq!(e.exc, ExcType::ValidationError);
        let ub = RateLimit {
            user_based: true,
            ip_based: false,
            ..rl(1)
        };
        assert_eq!(id(&mut c, ub).unwrap(), "Guest");
    }

    /// The real Karat Redis (`KARAT_TEST_REDIS`): raw commands, and two `Ctx` (two processes) share the counter.
    #[tokio::test]
    async fn real_redis_two_ctx_share_counter() {
        let Some(url) = std::env::var("KARAT_TEST_REDIS")
            .ok()
            .filter(|u| !u.is_empty())
        else {
            eprintln!("KARAT_TEST_REDIS is not set, Redis test skipped");
            return;
        };
        let db = format!("karat_test_rl_{}", std::process::id());
        let _a9 = A9Keys::new(&url, &db);
        let backend: Arc<dyn karat_core::cache::CacheBackend> =
            Arc::new(karat_db::cache::RedisBackend::new(&url));
        let mk = || {
            let opts = sqlx::mysql::MySqlConnectOptions::new()
                .host("127.0.0.1")
                .port(1);
            let pool = sqlx::mysql::MySqlPoolOptions::new().connect_lazy_with(opts);
            Arc::new(karat_core::Site::new(
                "test.localhost",
                karat_core::SiteConfig::default(),
                pool,
                karat_core::cache::SiteCache::new(backend.clone(), &db),
                Arc::default(),
            ))
        };
        let (a, b) = (mk(), mk());
        a.cache.delete_pattern("*").await.unwrap();
        let sp = spec(rl(3));
        let rl = sp.rate_limit.unwrap();
        let mut results = Vec::new();
        for i in 0..5 {
            let site = if i % 2 == 0 { &a } else { &b };
            let mut c = ctx(site, "POST", Some("10.9.9.9"));
            results.push(check(&mut c, &sp, &rl).await.is_ok());
        }
        assert_eq!(results, vec![true, true, true, false, false]);
        let key = "rl:x.y.f:10.9.9.9:3600";
        assert_eq!(b.cache.raw_get(key).await.unwrap().as_deref(), Some("5"));
        let ttl = a.cache.raw_ttl(key).await.unwrap();
        assert!((3599..=3600).contains(&ttl), "{ttl}");
        assert!(a.cache.raw_expire(key, 10).await.unwrap());
        assert!(a.cache.raw_ttl(key).await.unwrap() <= 10);
        assert!(!a.cache.raw_set_nx_ex(key, "0", 60).await.unwrap());
        a.cache.delete_pattern("*").await.unwrap();
    }
}
