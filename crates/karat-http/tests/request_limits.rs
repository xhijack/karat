//! Limits for large requests in the pipeline (K-M6-36, DEV-82). The JSON weight of all bodies being served is limited
//! by `JSON_VALUES_IN_FLIGHT`: the rest wait for their turn, and normal requests do not wait along. Error messages that
//! contain client input are limited by `MESSAGE_BYTES`. The router is called in-process; no query reaches MariaDB.

#![allow(clippy::unwrap_used)]

use axum::body::Body;
use axum::http::{Request, StatusCode};
use karat_core::limits::{JSON_VALUES, JSON_VALUES_IN_FLIGHT};
use karat_core::{BoxFuture, Ctx, FrappeResult};
use karat_http::{
    AppConfig, AppState, Args, MethodResult, MethodSpec, Registry, Timeouts, WebMatch,
};
use serde_json::json;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use tokio::sync::Semaphore;
use tower::ServiceExt;

/// A method that is called with a Guest session and whose arguments the pipeline sanitizes.
const GUEST: &str = "frappe.test.guest";

struct NoSession;

impl karat_http::SessionLayer for NoSession {
    fn resume<'a>(&'a self, ctx: &'a mut Ctx) -> BoxFuture<'a, FrappeResult<()>> {
        // System User: the traceback is sent too, so the error message appears in all response fields.
        if !ctx.request.path.ends_with(GUEST) {
            ctx.set_user("uji@example.com", Some("System User".into()));
        }
        Box::pin(async { Ok(()) })
    }
}

/// Almost half of the share for large bodies: two bodies of this weight are served at the same time, three are not.
const HALF: usize = JSON_VALUES_IN_FLIGHT / 4 * 3 / 2 - 100;

static ACTIVE: AtomicUsize = AtomicUsize::new(0);
static MOST: AtomicUsize = AtomicUsize::new(0);
/// Requests that may finish.
static GATE: Semaphore = Semaphore::const_new(0);

/// Hold the request until the test releases it; `fail` makes it fail or panic.
fn hold<'a>(_ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let n = ACTIVE.fetch_add(1, Ordering::SeqCst) + 1;
        MOST.fetch_max(n, Ordering::SeqCst);
        GATE.acquire().await.unwrap().forget();
        ACTIVE.fetch_sub(1, Ordering::SeqCst);
        match args.str("fail") {
            Some("panic") => panic!("panic in a test"),
            Some(_) => Err(karat_core::FrappeError::throw(
                karat_core::ExcType::ValidationError,
                "failed in the test",
            )),
            None => Ok(Some(json!("ok"))),
        }
    })
}

/// An error whose message contains the whole argument.
fn echo_error<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let text = args.str("x").unwrap_or_default();
        Err(ctx.throw(karat_core::ExcType::ValidationError, text))
    })
}

/// Sanitize `x` inside the handler, like saving a document; `times` = the number of fields that contain it.
fn clean<'a>(_ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let html = args.str("x").unwrap_or_default();
        ACTIVE.fetch_add(1, Ordering::SeqCst);
        let mut clean = karat_core::html::sanitize_html(html);
        for _ in 1..args.str("times").map_or(1, |n| n.parse().unwrap()) {
            clean = clean.and_then(|_| karat_core::html::sanitize_html(html));
        }
        ACTIVE.fetch_sub(1, Ordering::SeqCst);
        Ok(Some(json!(clean?.len())))
    })
}

fn ping<'a>(_ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async { Ok(Some(json!("pong"))) })
}

/// The budget applies per process, so tests that use it must not run at the same time.
static ALONE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

struct Dir(PathBuf);

impl Dir {
    /// The content of the sites directory: the common config and one site, without temporary body files.
    fn assert_clean(&self) {
        let entries = std::fs::read_dir(self.0.join("sites")).unwrap();
        let mut names: Vec<_> = entries.map(|e| e.unwrap().file_name()).collect();
        names.sort();
        assert_eq!(names, ["common_site_config.json", "test.localhost"]);
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

async fn app(dir: &Dir, proxy_read: Duration) -> axum::Router {
    let write = |p: &str, text: &str| {
        let p = dir.0.join(p);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    };
    write(
        "sites/common_site_config.json",
        // `redis_cache` is not a URL: without an invalidation bus, which would drop the L1 the test filled each time it
        // fails to connect.
        r#"{"db_host":"127.0.0.1","db_port":1,"default_site":"test.localhost","redis_cache":"tanpa-bus"}"#,
    );
    write(
        "sites/test.localhost/site_config.json",
        r#"{"db_name":"karat_nodb","db_password":"x"}"#,
    );
    write("apps/frappe/frappe/__init__.py", "");
    let mut reg = Registry::new();
    let spec = |spec: MethodSpec| spec.kwargs().allow_guest().xss_safe();
    reg.method(spec(MethodSpec::new("frappe.test.hold", hold)));
    reg.method(spec(MethodSpec::new("frappe.test.clean", clean)));
    reg.method(spec(MethodSpec::new("frappe.test.ping", ping)));
    reg.method(spec(MethodSpec::new("frappe.test.error", echo_error)));
    reg.method(MethodSpec::new(GUEST, ping).kwargs().allow_guest());
    reg.session_layer(Arc::new(NoSession));
    reg.web(WebMatch::Any, |ctx| {
        Box::pin(async move { Err(ctx.not_implemented("test web page")) })
    });
    let config = AppConfig {
        sites: dir.0.join("sites"),
        assets: dir.0.join("assets").into(),
        apps: dir.0.join("apps"),
        timeouts: Timeouts {
            proxy_read,
            ..Timeouts::default()
        },
        ..AppConfig::default()
    };
    let state = AppState::new(config, reg).unwrap();
    let site = state.sites.get("test.localhost").await.unwrap();
    let mut settings = karat_core::SingleDoc::new("System Settings");
    settings
        .values
        .insert("allow_error_traceback".into(), Some("1".into()));
    karat_db::singles::prime(&site, settings);
    karat_db::singles::prime(&site, karat_core::SingleDoc::new("OAuth Settings"));
    karat_db::globals::prime_installed_apps(&site, vec!["frappe".into()]);
    karat_http::app(state, Vec::new())
}

async fn post(
    app: axum::Router,
    method: &'static str,
    content_type: &'static str,
    body: String,
) -> axum::response::Response {
    let req = Request::builder()
        .method("POST")
        .uri(format!("/api/method/{method}"))
        .header("host", "test.localhost")
        .header("content-type", content_type)
        .body(Body::from(body))
        .unwrap();
    app.oneshot(req).await.unwrap()
}

async fn until(what: &str, cond: impl Fn() -> bool) {
    for _ in 0..2000 {
        if cond() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("not reached: {what}");
}

/// Three bodies that are each almost half of their share: two are served, the third only after one of them is done,
/// also if it ended through an error, a panic, or a client that left. Small requests are still answered in the
/// meantime.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn large_bodies_take_turns() {
    let _alone = ALONE.lock().await;
    let dir = Dir(std::env::temp_dir().join(format!("karat-beban-{}", std::process::id())));
    let app = app(&dir, Duration::from_secs(120)).await;
    // Commas inside a string are weighed like JSON values without burdening the test.
    let commas = ",".repeat(HALF);
    let json = |fail: &str| format!(r#"{{"x":"{commas}"{fail}}}"#);
    let form = "application/x-www-form-urlencoded";
    let multipart = format!(
        "--b\r\nContent-Disposition: form-data; name=x\r\n\r\n{commas}\r\n--b\r\n\
         Content-Disposition: form-data; name=f; filename=f\r\n\r\n{commas}{commas}{commas}\r\n--b--\r\n"
    );
    let bodies = [
        ("application/json", json("")),
        ("application/json", json(r#","fail":"1""#)),
        ("application/json", json(r#","fail":"panic""#)),
        (form, format!("x={}", ",".repeat(commas.len()))),
        ("multipart/form-data; boundary=b", multipart),
        ("application/json", json("")),
        ("application/json", json("")),
    ];
    let mut tasks = Vec::new();
    for (ct, body) in bodies {
        let app = app.clone();
        tasks.push(tokio::spawn(async move {
            post(app, "frappe.test.hold", ct, body).await.status()
        }));
    }
    let total = tasks.len();
    // The client of the first request leaves; its cycle still completes and releases its budget.
    until("two active requests", || ACTIVE.load(Ordering::SeqCst) == 2).await;
    tasks.remove(0).abort();
    assert_eq!(
        post(app.clone(), "frappe.test.ping", form, "a=1".into())
            .await
            .status(),
        StatusCode::OK
    );
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(ACTIVE.load(Ordering::SeqCst), 2);
    dir.assert_clean();
    GATE.add_permits(total);
    let mut ok = 0;
    for task in tasks {
        ok += usize::from(task.await.unwrap() == StatusCode::OK);
    }
    assert_eq!(MOST.load(Ordering::SeqCst), 2);
    // Except the one that failed, the one that panicked, and the one whose client left (or its replacement, if the one
    // that left is one of those).
    assert!((total - 3..=total - 2).contains(&ok), "{ok}");
    until("all cycles finished", || karat_http::tasks::pending() == 0).await;
}

/// A turn that does not come within `proxy_read_timeout` is answered with 504, its cycle stops, and its allowance is
/// returned.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn turn_wait_has_a_timeout() {
    let _alone = ALONE.lock().await;
    let dir = Dir(std::env::temp_dir().join(format!("karat-giliran-{}", std::process::id())));
    let app = app(&dir, Duration::from_millis(500)).await;
    let body = format!(r#"{{"x":"{}"}}"#, ",".repeat(HALF));
    let send = |body: &str| {
        let (app, body) = (app.clone(), body.to_owned());
        async move {
            post(app, "frappe.test.hold", "application/json", body)
                .await
                .status()
        }
    };
    let held = [tokio::spawn(send(&body)), tokio::spawn(send(&body))];
    until("two active requests", || ACTIVE.load(Ordering::SeqCst) == 2).await;
    assert_eq!(send(&body).await, StatusCode::GATEWAY_TIMEOUT);
    // A multipart body without a single part can be read by the handler as JSON, so it waits too.
    let ping = |ct: &'static str, body: String| {
        let app = app.clone();
        async move { post(app, "frappe.test.ping", ct, body).await.status() }
    };
    let multipart = "multipart/form-data; boundary=b";
    assert_eq!(
        ping(multipart, body.clone()).await,
        StatusCode::GATEWAY_TIMEOUT
    );
    // Those that do not wait: multipart files, bodies with a small weight, and JSON that will certainly be rejected.
    let commas = ",".repeat(HALF);
    let file = format!(
        "\r\n--b\r\nContent-Disposition: form-data; name=f; filename=f\r\n\r\n{commas}\r\n--b--\r\n"
    );
    let small = format!(
        r#"{{"x":"{}"}}"#,
        ",".repeat(JSON_VALUES_IN_FLIGHT / 32 - 6)
    );
    let over = format!("[0{}]", ",0".repeat(JSON_VALUES));
    let json = "application/json";
    assert_eq!(ping(multipart, file).await, StatusCode::OK);
    assert_eq!(ping(json, small).await, StatusCode::OK);
    assert_eq!(ping(json, over).await, StatusCode::PAYLOAD_TOO_LARGE);
    // Only the two cycles that are actually being served are left, although their clients have been answered with 504
    // too.
    until("waiting cycles stopped", || {
        karat_http::tasks::pending() == 2
    })
    .await;
    dir.assert_clean();
    for task in held {
        assert_eq!(task.await.unwrap(), StatusCode::GATEWAY_TIMEOUT);
    }
    GATE.add_permits(2);
    until("all cycles finished", || karat_http::tasks::pending() == 0).await;
    GATE.add_permits(1);
    assert_eq!(send(&body).await, StatusCode::OK);
}

/// As many large sanitizations as there are workers + 1 do not hold up other requests.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn large_sanitize_does_not_block_other_requests() {
    let _alone = ALONE.lock().await;
    let dir = Dir(std::env::temp_dir().join(format!("karat-sanitasi-{}", std::process::id())));
    let app = app(&dir, Duration::from_secs(120)).await;
    let form = "application/x-www-form-urlencoded";
    let html = format!("x={}", "<p>x".repeat(karat_core::limits::HTML_NODES - 1));
    let heavy: Vec<_> = (0..3)
        .map(|_| tokio::spawn(post(app.clone(), "frappe.test.clean", form, html.clone())))
        .collect();
    until("all sanitizing started", || {
        ACTIVE.load(Ordering::SeqCst) == 3
    })
    .await;
    let res = tokio::spawn(post(app.clone(), "frappe.test.ping", form, "a=1".into()));
    assert_eq!(res.await.unwrap().status(), StatusCode::OK);
    assert!(
        ACTIVE.load(Ordering::SeqCst) > 0,
        "ping answered after all sanitizing finished"
    );
    for task in heavy {
        assert_eq!(task.await.unwrap().status(), StatusCode::OK);
    }
}

/// One tag whose parsing cost is about three quarters of `HTML_WORK`, for a urlencoded body.
fn costly_tag() -> String {
    let attrs: String = (0..(7 * karat_core::limits::HTML_WORK / 5).isqrt())
        .map(|i| format!("+a{i}"))
        .collect();
    format!("<div{attrs}>")
}

/// The HTML cost is added up over all texts of one request, and the next request starts from zero.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn html_cost_per_request() {
    let _alone = ALONE.lock().await;
    let dir = Dir(std::env::temp_dir().join(format!("karat-biaya-{}", std::process::id())));
    let app = app(&dir, Duration::from_secs(120)).await;
    let form = "application/x-www-form-urlencoded";
    let html = costly_tag();
    for (times, status) in [
        (1, StatusCode::OK),
        (1, StatusCode::OK),
        (1, StatusCode::OK),
        (4, StatusCode::EXPECTATION_FAILED),
        (1, StatusCode::OK),
    ] {
        let body = format!("times={times}&x={html}");
        let res = post(app.clone(), "frappe.test.clean", form, body).await;
        assert_eq!(res.status(), status, "{times}");
    }
}

/// The same goes for all Guest arguments that the pipeline sanitizes, both directly and on a blocking thread (total of
/// tagged values above 64 KiB).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn html_cost_of_guest_arguments() {
    let _alone = ALONE.lock().await;
    let dir = Dir(std::env::temp_dir().join(format!("karat-guest-{}", std::process::id())));
    let app = app(&dir, Duration::from_secs(120)).await;
    let form = "application/x-www-form-urlencoded";
    let html = costly_tag();
    for len in [0, 80 * 1024] {
        for (values, status) in [
            (1, StatusCode::OK),
            (2, StatusCode::EXPECTATION_FAILED),
            (1, StatusCode::OK),
        ] {
            let values: String = (0..values).map(|i| format!("&v{i}={html}")).collect();
            let body = format!("text=<p>{}{values}", "x".repeat(len));
            let res = post(app.clone(), GUEST, form, body).await;
            assert_eq!(res.status(), status, "{len} {}", values.len());
        }
    }
}

/// A sites directory that cannot be written: a large body is answered with 500 and is not held in memory, small bodies
/// are served as usual, and large bodies are served again once the directory can be written.
#[tokio::test]
async fn temporary_file_failure() {
    use std::os::unix::fs::PermissionsExt;
    let _alone = ALONE.lock().await;
    let dir = Dir(std::env::temp_dir().join(format!("karat-spool-{}", std::process::id())));
    let app = app(&dir, Duration::from_secs(120)).await;
    let sites = dir.0.join("sites");
    let mode = |mode| std::fs::set_permissions(&sites, PermissionsExt::from_mode(mode)).unwrap();
    let send = async |n: usize| {
        let body = format!("x={}", "x".repeat(n));
        let form = "application/x-www-form-urlencoded";
        let res = post(app.clone(), "frappe.test.ping", form, body).await;
        res.status()
    };
    mode(0o555);
    let probe = std::fs::write(sites.join("coba"), "");
    let (large, small) = (send(100_000).await, send(1000).await);
    mode(0o755);
    assert!(probe.is_err(), "this test cannot run as root");
    assert_eq!(large, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(small, StatusCode::OK);
    assert_eq!(send(100_000).await, StatusCode::OK);
    dir.assert_clean();
}

/// An error message as long as the client's body is cut with a marker in every response field; a message up to the
/// limit stays whole.
#[tokio::test]
async fn error_message_is_limited() {
    let _alone = ALONE.lock().await;
    use karat_core::limits::MESSAGE_BYTES;
    let dir = Dir(std::env::temp_dir().join(format!("karat-pesan-{}", std::process::id())));
    let app = app(&dir, Duration::from_secs(120)).await;
    let send = async |n: usize| {
        let body = format!("x={}", "x".repeat(n));
        let form = "application/x-www-form-urlencoded";
        let res = post(app.clone(), "frappe.test.error", form, body).await;
        assert_eq!(res.status(), StatusCode::EXPECTATION_FAILED);
        let body = axum::body::to_bytes(res.into_body(), usize::MAX).await;
        let body: serde_json::Value = serde_json::from_slice(&body.unwrap()).unwrap();
        ["exception", "exc", "_server_messages"].map(|k| body[k].as_str().unwrap().to_owned())
    };
    for field in send(MESSAGE_BYTES).await {
        assert!(field.len() >= MESSAGE_BYTES && !field.contains("omitted"));
    }
    for field in send(3 * MESSAGE_BYTES).await {
        assert!(field.len() < MESSAGE_BYTES + 1000, "{}", field.len());
        let note = format!("... [{} more bytes omitted]", 2 * MESSAGE_BYTES + 1024);
        assert!(field.contains(&note));
    }
}
