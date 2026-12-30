//! Router test equipment: temporary sites/apps directories, the test registry, and the test session layer.

#![allow(dead_code, clippy::unwrap_used, clippy::expect_used)]

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, Response};
use karat_core::clock::FixedClock;
use karat_core::{BoxFuture, Ctx, ExcType, FrappeResult, MsgPrint, SingleDoc};
use karat_http::{
    AppConfig, AppState, Args, MethodResult, MethodSpec, Param, ParamType, Registry, SessionLayer,
    WebMatch,
};
use serde_json::{Value as Json, json};
use std::path::PathBuf;
use std::sync::Arc;
use tower::ServiceExt;

pub const SITE: &str = "test.localhost";

/// Test session: the header `x-test-user: Administrator` makes the request a System User; every request with a session
/// writes a `sid` cookie so that the cookie flush can be observed.
pub struct TestSession;

impl SessionLayer for TestSession {
    fn resume<'a>(&'a self, ctx: &'a mut Ctx) -> BoxFuture<'a, FrappeResult<()>> {
        Box::pin(async move {
            if let Some(user) = ctx.request.header("x-test-user").map(str::to_owned) {
                ctx.set_user(user, Some("System User".to_owned()));
            }
            if ctx.request.header("x-test-expired").is_some() {
                ctx.set_response("session_expired", json!(1));
            }
            let head = ctx.request.clone();
            ctx.cookies.set_cookie(
                &head,
                "sid",
                "Guest",
                karat_core::cookies::SetCookie {
                    max_age: Some(612000),
                    httponly: true,
                    ..Default::default()
                },
            );
            Ok(())
        })
    }
}

fn echo<'a>(_ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move { Ok(Some(Json::Object(args.into_map()))) })
}

fn nothing<'a>(_ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async { Ok(None) })
}

fn docs<'a>(ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        ctx.set_response("docinfo", json!({"a": 1}));
        ctx.set_response("docs", json!([{"name": "x"}]));
        ctx.set_response("_link_titles", json!({}));
        Ok(None)
    })
}

fn saved<'a>(ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        ctx.msgprint(MsgPrint::new("Saved").indicator("green").alert())?;
        ctx.set_response("docs", json!([]));
        Ok(None)
    })
}

fn throw<'a>(ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move { Err(ctx.throw(ExcType::MandatoryError, "Value missing")) })
}

fn not_found<'a>(ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        Err(ctx.throw(
            ExcType::DoesNotExistError,
            "KT Simple does-not-exist not found",
        ))
    })
}

fn http_cache<'a>(ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        ctx.response_headers.insert(
            "cache-control",
            axum::http::HeaderValue::from_static(
                "private,max-age=600,stale-while-revalidate=10800",
            ),
        );
        Ok(Some(json!(3)))
    })
}

fn now<'a>(ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let now = ctx.now()?;
        Ok(Some(karat_core::Value::Datetime(now).to_json()))
    })
}

/// Tags of `frappe.test.slow` requests that have run to the end of the handler.
pub static SLOW_DONE: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// `frappe.test.slow?ms=..&tag=..`: sleep `ms` milliseconds, then record `tag` in [`SLOW_DONE`].
fn slow<'a>(_ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let ms = args
            .str("ms")
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0);
        let tag = args.str("tag").unwrap_or("").to_owned();
        tokio::time::sleep(std::time::Duration::from_millis(ms)).await;
        SLOW_DONE.lock().unwrap().push(tag.clone());
        Ok(Some(json!(tag)))
    })
}

/// [`slow`] recorded `tag` within `within`.
pub async fn slow_done(tag: &str, within: std::time::Duration) -> bool {
    let started = std::time::Instant::now();
    while started.elapsed() < within {
        if SLOW_DONE.lock().unwrap().iter().any(|t| t == tag) {
            return true;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    false
}

pub fn registry() -> Registry {
    let mut reg = Registry::new();
    reg.method(
        MethodSpec::new("frappe.test.slow", slow)
            .kwargs()
            .allow_guest(),
    );
    reg.method(
        MethodSpec::new("frappe.test.echo", echo)
            .kwargs()
            .allow_guest(),
    );
    reg.method(MethodSpec::new("frappe.client.get_count", echo).params(&[
        Param::required("doctype", ParamType::Str),
        Param::optional("limit", ParamType::Int),
    ]));
    reg.method(MethodSpec::new("frappe.test.nothing", nothing).allow_guest());
    reg.method(
        MethodSpec::new("frappe.test.post_only", nothing)
            .methods(&["POST"])
            .allow_guest(),
    );
    reg.method(MethodSpec::new("frappe.test.docs", docs).allow_guest());
    reg.method(MethodSpec::new("frappe.test.saved", saved).allow_guest());
    reg.method(MethodSpec::new("frappe.test.throw", throw).allow_guest());
    reg.method(MethodSpec::new("frappe.test.not_found", not_found).allow_guest());
    reg.method(MethodSpec::new("frappe.test.http_cache", http_cache).allow_guest());
    reg.method(MethodSpec::new("frappe.test.now", now).allow_guest());
    reg.method(MethodSpec::new("frappe.test.private", nothing));
    reg.session_layer(Arc::new(TestSession));
    reg.web(WebMatch::Any, web_any);
    reg
}

/// Test website renderer (`WebMatch::Any` is required, `RegistryError::MissingWebRenderer`): D-4 web pages.
fn web_any<'a>(
    ctx: &'a mut Ctx,
) -> BoxFuture<'a, Result<axum::response::Response, karat_core::FrappeError>> {
    Box::pin(async move { Err(ctx.not_implemented("test web page")) })
}

fn write(path: PathBuf, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// Temporary sites + apps. The DB cannot be reached (port 1); the caches of System Settings, OAuth Settings, and
/// `installed_apps` are filled first, so that requests without queries do not touch the DB.
pub async fn setup(name: &str, site_config: &str) -> (AppState, Router) {
    setup_with(name, site_config, karat_http::Timeouts::default()).await
}

/// [`setup`] with its own transport timeouts.
pub async fn setup_with(
    name: &str,
    site_config: &str,
    timeouts: karat_http::Timeouts,
) -> (AppState, Router) {
    let dir = std::env::temp_dir().join(format!("karat-router-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    write(
        dir.join("sites/common_site_config.json"),
        // `redis_cache` is not a URL: without an invalidation bus, which would drop the L1 the test filled each time it
        // fails to connect.
        r#"{"db_host":"127.0.0.1","db_port":1,"default_site":"test.localhost","redis_cache":"tanpa-bus"}"#,
    );
    write(
        dir.join(format!("sites/{SITE}/site_config.json")),
        site_config,
    );
    let pkg = dir.join("apps/frappe/frappe");
    write(
        pkg.join("__init__.py"),
        "import os\n\n@whitelist(allow_guest=True)\ndef ping():\n\treturn 'pong'\n",
    );
    write(
        pkg.join("client.py"),
        "import frappe\n\n\n@frappe.whitelist()\ndef get_list(doctype):\n\tpass\n\n\ndef helper():\n\tpass\n",
    );
    write(
        pkg.join("handler.py"),
        "from frappe import _, is_whitelisted, ping\n\n\n@frappe.whitelist(allow_guest=True)\ndef upload_file():\n\tpass\n\n\n@frappe.whitelist(allow_guest=True, methods=[\"POST\"])\ndef logout():\n\tpass\n",
    );
    let config = AppConfig {
        sites: dir.join("sites"),
        assets: dir.join("assets").into(),
        apps: dir.join("apps"),
        server_name: "127.0.0.1".into(),
        timeouts,
        ..AppConfig::default()
    };
    let clock = Arc::new(FixedClock::new(
        time::macros::datetime!(2026-12-07 05:01:37.123456 UTC),
    ));
    let state = AppState::with_clock(config, registry(), clock).unwrap();
    let site = state.sites.get(SITE).await.unwrap();
    let mut ss = SingleDoc::new("System Settings");
    ss.values
        .insert("time_zone".into(), Some("Asia/Jakarta".into()));
    ss.values
        .insert("allow_error_traceback".into(), Some("1".into()));
    karat_db::singles::prime(&site, ss);
    let mut oauth = SingleDoc::new("OAuth Settings");
    oauth
        .values
        .insert("show_protected_resource_metadata".into(), Some("1".into()));
    karat_db::singles::prime(&site, oauth);
    karat_db::globals::prime_installed_apps(&site, vec!["frappe".into()]);
    let router = karat_http::app(state.clone(), Vec::new());
    (state, router)
}

pub const SITE_CONFIG: &str = r#"{"db_name":"karat_nodb","db_password":"x"}"#;

pub async fn router(name: &str) -> Router {
    setup(name, SITE_CONFIG).await.1
}

pub struct Res {
    pub status: u16,
    pub headers: axum::http::HeaderMap,
    pub body: String,
}

impl Res {
    pub fn json(&self) -> Json {
        serde_json::from_str(&self.body).unwrap()
    }
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).and_then(|v| v.to_str().ok())
    }
    pub fn cookies(&self) -> Vec<String> {
        self.headers
            .get_all("set-cookie")
            .iter()
            .map(|v| v.to_str().unwrap().to_owned())
            .collect()
    }
    /// `_server_messages` decoded into a list of objects.
    pub fn server_messages(&self) -> Vec<Json> {
        let outer: Vec<String> =
            serde_json::from_str(self.json()["_server_messages"].as_str().unwrap()).unwrap();
        outer
            .iter()
            .map(|s| serde_json::from_str(s).unwrap())
            .collect()
    }
}

pub async fn send(router: &Router, req: Request<Body>) -> Res {
    let res: Response<Body> = router.clone().oneshot(req).await.unwrap();
    let status = res.status().as_u16();
    let headers = res.headers().clone();
    let body = to_bytes(res.into_body(), 1 << 20).await.unwrap();
    Res {
        status,
        headers,
        body: String::from_utf8(body.to_vec()).unwrap(),
    }
}

/// A request to the test site.
pub fn req(method: &str, uri: &str) -> axum::http::request::Builder {
    Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "test.localhost:8021")
}

/// The JSON log (`tracing_subscriber::fmt().json()`, the format of `karat serve`) of all tests in this binary.
/// Installed as the global subscriber once per binary: a subscriber per thread (`set_default`) is not reliable if
/// another test in the same binary registers a callsite first without a subscriber (`tracing`'s callsite `Interest`
/// cache). Tests pick out lines by the span's `path` or by the name of their own span.
#[derive(Clone, Default)]
pub struct LogCapture(Arc<std::sync::Mutex<Vec<u8>>>);

impl std::io::Write for LogCapture {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

static LOGS: std::sync::OnceLock<LogCapture> = std::sync::OnceLock::new();

impl LogCapture {
    /// The global capture (a JSON subscriber at level INFO is installed at the first call).
    pub fn global() -> Self {
        LOGS.get_or_init(|| {
            let cap = Self::default();
            let writer = cap.clone();
            let sub = tracing_subscriber::fmt()
                .json()
                .with_max_level(tracing::Level::INFO)
                .with_writer(move || writer.clone())
                .finish();
            tracing::subscriber::set_global_default(sub).unwrap();
            cap
        })
        .clone()
    }

    /// All log lines as JSON.
    pub fn lines(&self) -> Vec<Json> {
        let text = String::from_utf8(self.0.lock().unwrap().clone()).unwrap();
        text.lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect()
    }

    /// The span fields of a log line with that `message` (e.g. `request`) whose span satisfies `pred`.
    pub fn spans(&self, message: &str, pred: impl Fn(&Json) -> bool) -> Vec<Json> {
        self.lines()
            .into_iter()
            .filter(|l| l["fields"]["message"] == message)
            .map(|l| l["span"].clone())
            .filter(|s| pred(s))
            .collect()
    }
}
