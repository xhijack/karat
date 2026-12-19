//! Dekorator `@rate_limit` (FR-AUTH-7, M5-D14): `frappe/rate_limiter.py:rate_limit` (104-191).
//!
//! Upstream membungkus fungsi whitelisted dua lapis: `whitelist` memasang `validate_argument_types` di luar
//! (`frappe/__init__.py:whitelist.innerfn` 463-482), sehingga validasi tipe pydantic (`FrappeTypeError` 417) berjalan
//! **sebelum** counter, sedangkan binding CPython (`TypeError` argumen hilang atau ganda, 500) terjadi di dalam
//! `rate_limit.wrapper` saat `fn(*args, **kwargs)`, **sesudah** counter naik. Karat memecah
//! [`MethodSpec::call_bind`] dengan urutan yang sama ([`bind_checked`]): [`MethodSpec::prepare_call`] (fase 1),
//! [`check`], lalu [`MethodSpec::finish_call`] (fase 2).
//!
//! Counter: `SET <db>|rl:<counter>:<identity>:<seconds> 0 EX seconds NX` lalu `INCRBY 1`; nilai > limit menulis
//! `Retry-After = max(TTL, 1)` ke `frappe.local.response_headers` dan melempar `RateLimitExceededError` 429. Counter
//! tetap naik pada request yang ditolak. Galat Redis tidak ditelan (perintah redis-py mentah, bukan `RedisWrapper`).
//!
//! `frappe.call` di dalam proses (`api::Dispatcher`, mis. `search_widget` dengan `query` method ber-`@rate_limit`)
//! memakai [`call_checked`]: wrapper `rate_limit` adalah bagian fungsi itu sendiri, jadi counter juga naik di sana
//! selama `frappe.request` ada (job dan CLI tanpa request dilewati). Untuk spec ber-`@rate_limit`, argumen posisional
//! tidak divalidasi tipenya dan kelebihannya baru menjadi `TypeError` sesudah counter (lihat
//! [`MethodSpec::prepare_call`]).

use crate::registry::{Args, Limit, MethodSpec, RateLimit};
use karat_core::{Ctx, ExcType, FrappeError, FrappeResult, GUEST};
use serde_json::{Map, Value as Json};

/// Pesan `frappe.throw` saat kuota habis (`rate_limiter.py` 186-189).
pub const RATE_LIMIT_MESSAGE: &str =
    "You hit the rate limit because of too many requests. Please try after sometime.";

/// `frappe.call` ber-`@rate_limit` dari HTTP: fase 1 binding (`get_newargs`, `transform_parameter_types`), cek
/// [`check`] bila spec memakai `@rate_limit`, lalu fase 2 (binding CPython). Tanpa `@rate_limit` sama dengan
/// [`MethodSpec::bind`].
pub async fn bind_checked(ctx: &mut Ctx, spec: &MethodSpec) -> FrappeResult<Args> {
    let prepared = spec.prepare_call(Vec::new(), &ctx.form_dict)?;
    if let Some(rl) = spec.rate_limit {
        check(ctx, spec, &rl).await?;
    }
    spec.finish_call(prepared)
}

/// `frappe.call(fn, *args, **kwargs)` di dalam proses (`frappe/__init__.py:call`, dipakai `api::Dispatcher`):
/// `get_newargs` dan `validate_argument_types` ([`MethodSpec::prepare_call`]), `rate_limit.wrapper` ([`check`]) bila
/// spec memakai `@rate_limit`, lalu binding CPython ([`MethodSpec::finish_call`]). Tanpa `@rate_limit` sama dengan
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

/// Badan `rate_limit.wrapper` sebelum `fn(*args, **kwargs)` (`rate_limiter.py` 150-189).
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
    // `_limit = limit() if callable(limit) else limit` dievaluasi sebelum identitas.
    let limit = match rl.limit {
        Limit::Fixed(n) => n,
        Limit::Dynamic(f) => f(ctx).await?,
    };
    let identity = identity(ctx, rl)?;
    let counter = match rl.endpoint {
        Some(e) => e.to_owned(),
        None => format!("{}.{}", spec.py_module, spec.py_name),
    };
    // `make_key(f"rl:{counter}:{identity}") + f":{seconds}"` (seconds bukan callable di semua pemakai Karat).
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

/// `value > _limit` (counter Redis bertanda; limit `u64`).
fn exceeds(value: i64, limit: u64) -> bool {
    u64::try_from(value).is_ok_and(|v| v > limit)
}

/// Identitas counter (`rate_limiter.py` 158-180).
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
            // `":".join([ip, user_key])`: anggota bukan str -> TypeError.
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

/// `type(value).__name__` untuk nilai JSON.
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

/// `str(value)` untuk bagian kunci counter (kunci internal Karat; hanya perlu deterministik dan membedakan nilai).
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

    /// Aturan A9 (K-M5-9) di jalur gagal (usulan G3-fix-b, review G3 bagian 4.5): saat di-drop, juga ketika uji panik
    /// sebelum pembersihan biasanya, penjaga menghapus semua kunci `<prefix>|*` di Redis `url` (pola penjaga `Work`
    /// di `karat-cli/tests/backup_restore.rs`). Klien Redis baru di thread dan runtime sendiri: klien uji terikat ke
    /// runtime uji, dan runtime `current_thread` itu tertahan sampai drop ini selesai.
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
                eprintln!("A9: kunci Redis {}|* tidak terhapus: {done:?}", self.prefix);
            }
        }
    }

    /// Uji negatif A9 (usulan G3-fix-b): uji yang panik sesudah menulis kunci berprefiks acak tidak meninggalkan
    /// kuncinya di Redis Karat bersama bila memegang [`A9Keys`]; tanpa penjaga kuncinya tertinggal (bukti uji ini
    /// menangkap jalur gagal). Panik terjadi di dalam runtime `current_thread`, sama dengan `#[tokio::test]`.
    #[test]
    fn a9_penjaga_membuang_kunci_saat_uji_panik() {
        let Some(url) = std::env::var("KARAT_TEST_REDIS")
            .ok()
            .filter(|u| !u.is_empty())
        else {
            eprintln!("KARAT_TEST_REDIS tidak diset, uji A9 dilewati");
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
                        panic!("panik sengaja sebelum pembersihan biasa (uji A9)");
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
            assert!(died.is_err(), "uji tiruan harus panik");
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

    /// Bukti oracle `docs/m5/auth.md` 3.4: kuota 3, request ke-4 dan ke-5 ditolak 429 dengan `Retry-After`, counter
    /// tetap naik pada request yang ditolak (nilai 5).
    #[tokio::test]
    async fn kuota_dan_retry_after() {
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
        // IP lain: counter sendiri.
        let mut c = ctx(&s, "POST", Some("203.0.113.81"));
        assert!(check(&mut c, &sp, &rl).await.is_ok());
    }

    /// Validasi tipe sebelum counter (tidak menaikkan), argumen wajib yang hilang sesudah counter (naik, lalu 429).
    #[tokio::test]
    async fn urutan_tipe_counter_argumen() {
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
        // Spec tanpa `@rate_limit`: bind biasa tanpa counter.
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

    /// `frappe.call` di dalam proses ([`call_checked`], `api::Dispatcher`): bentuk panggilan `search_widget` (enam
    /// argumen posisional) ke fungsi ber-`@rate_limit` menaikkan counter lalu `TypeError` binding, sampai 429;
    /// argumen posisional tidak divalidasi tipenya (`rate_limit.wrapper` `co_argcount` 0), kwargs divalidasi sebelum
    /// counter; tanpa request (job) tidak menghitung.
    #[tokio::test]
    async fn frappe_call_di_dalam_proses() {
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

        // Posisional bukan str diteruskan apa adanya; kwarg salah tipe ditolak sebelum counter.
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

        // Job/CLI (`frappe.request` None): tanpa counter.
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

    /// `methods` (POST saja), tanpa request (job/CLI), limit callable, `endpoint`.
    #[tokio::test]
    async fn methods_tanpa_request_callable_endpoint() {
        let s = site();
        let post_only = RateLimit {
            methods: Some(&["POST"]),
            ..rl(0)
        };
        let sp = spec(post_only);
        let mut c = ctx(&s, "GET", Some("10.0.0.2"));
        assert!(check(&mut c, &sp, &post_only).await.is_ok(), "GET dilewati");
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
            "tanpa request"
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
        // Kunci IP sama: Administrator masih lolos sesudah kuota Guest habis (auth.md jebakan 8).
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

    /// Matriks identitas (`key`, `ip_based`, `user_based`).
    #[tokio::test]
    async fn matriks_identitas() {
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
        // Tanpa IP dan tanpa key: ValidationError.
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

    /// Redis Karat nyata (`KARAT_TEST_REDIS`): perintah mentah dan dua `Ctx` (dua proses) berbagi counter.
    #[tokio::test]
    async fn redis_nyata_dua_ctx_berbagi_counter() {
        let Some(url) = std::env::var("KARAT_TEST_REDIS")
            .ok()
            .filter(|u| !u.is_empty())
        else {
            eprintln!("KARAT_TEST_REDIS tidak diset, uji Redis dilewati");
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
