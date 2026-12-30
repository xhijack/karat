//! The commit/rollback rules at the end of a request (D-13, `frappe/app.py:sync_database`) against a real DB.
//!
//! Needs a private DB, not `karat_dev`:
//!
//! ```text
//! KARAT_DB=karat_s1 KARAT_SITES_DIR=var/sites-s1 scripts/karat-env.sh
//! KARAT_TEST_SITES=$PWD/var/sites-s1 cargo test -p karat-http --test db_pipeline
//! ```
//!
//! Without `KARAT_TEST_SITES` this test is skipped. The table `karat_probe` is created at the start of the tests that
//! use it and dropped at their end, also if the test fails ([`with_probe`], K-M5-17).

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use axum::body::Body;
use axum::http::Request;
use karat_core::{BoxFuture, Ctx, ExcType, FrappeResult, Value};
use karat_http::{
    AppConfig, AppState, Args, MethodResult, MethodSpec, Registry, SessionLayer, WebMatch,
};
use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;
use tower::ServiceExt;

const SITE: &str = "karat.localhost";

/// Test session layer: all requests are Guest, without cookies (the transaction rules do not depend on the session).
struct GuestOnly;

impl SessionLayer for GuestOnly {
    fn resume<'a>(&'a self, _ctx: &'a mut Ctx) -> BoxFuture<'a, FrappeResult<()>> {
        Box::pin(async { Ok(()) })
    }
}

fn insert<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let id = args.str("id").unwrap_or("").to_owned();
        karat_db::execute(
            &mut ctx.db,
            "insert into karat_probe (id) values (?)",
            &[Value::from(id.as_str())],
        )
        .await?;
        if args.truthy("commit_flag") {
            ctx.flags.commit = true;
        }
        if args.truthy("chain") {
            ctx.db.commit_and_chain().await?;
            karat_db::execute(
                &mut ctx.db,
                "insert into karat_probe (id) values (?)",
                &[Value::from(format!("{id}-2"))],
            )
            .await?;
        }
        if args.truthy("fail") {
            return Err(ctx.throw(ExcType::ValidationError, "failed"));
        }
        Ok(Some(serde_json::json!(ctx.db.query_count())))
    })
}

/// One query in the request transaction and one slow statement through a detached connection (like a cold cache and
/// `Session.update`): both go into the NFR-4 span.
fn detached<'a>(ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        karat_db::sql(&mut ctx.db, "select 1 as x", &[]).await?;
        let mut conn = ctx.site.pool.acquire().await.unwrap();
        karat_db::execute_conn(&mut conn, "do sleep(0.21)", &[]).await?;
        Ok(Some(serde_json::json!(ctx.db.query_count())))
    })
}

/// Test session layer with work after the response (`request.after_response`, like `Session.update`): one
/// slow statement through a detached connection.
struct SlowAfterResponse;

impl SessionLayer for SlowAfterResponse {
    fn resume<'a>(&'a self, _ctx: &'a mut Ctx) -> BoxFuture<'a, FrappeResult<()>> {
        Box::pin(async { Ok(()) })
    }

    fn finish(&self, ctx: &mut Ctx) -> Option<BoxFuture<'static, ()>> {
        let site = ctx.site.clone();
        Some(Box::pin(async move {
            let mut conn = site.pool.acquire().await.unwrap();
            karat_db::sql_conn(&mut conn, "select sleep(0.21) as s", &[])
                .await
                .unwrap();
        }))
    }
}

/// Test website renderer (`WebMatch::Any` is required, `RegistryError::MissingWebRenderer`): D-4 web pages.
fn web_any<'a>(
    ctx: &'a mut Ctx,
) -> BoxFuture<'a, Result<axum::response::Response, karat_core::FrappeError>> {
    Box::pin(async move { Err(ctx.not_implemented("test web page")) })
}

async fn setup() -> Option<(AppState, axum::Router)> {
    setup_with(Arc::new(GuestOnly)).await
}

async fn setup_with(layer: Arc<dyn SessionLayer>) -> Option<(AppState, axum::Router)> {
    let sites = std::env::var("KARAT_TEST_SITES").ok()?;
    let mut reg = Registry::new();
    reg.session_layer(layer);
    reg.method(
        MethodSpec::new("frappe.karat_test.detached", detached)
            .kwargs()
            .allow_guest(),
    );
    reg.web(WebMatch::Any, web_any);
    reg.method(
        MethodSpec::new("frappe.karat_test.insert", insert)
            .kwargs()
            .allow_guest(),
    );
    let config = AppConfig {
        sites: PathBuf::from(sites),
        ..AppConfig::default()
    };
    let state = AppState::new(config, reg).unwrap();
    // The site and one pool connection are warmed up before the first request, as before K-M5-17 (then through `create
    // table`): `query_outside_transaction_counted_and_logged_as_slow` counts queries per request and assumes that
    // the pool has a connection ready before the second request.
    let site = state.sites.get(SITE).await.unwrap();
    let mut conn = site.pool.acquire().await.unwrap();
    karat_db::execute_conn(&mut conn, "do 0", &[])
        .await
        .unwrap();
    drop(conn);
    let router = karat_http::app(state.clone(), Vec::new());
    Some((state, router))
}

/// Tests in this binary that use the probe table run one at a time, so that the `DROP` of one test does not cut into
/// another.
static PROBE_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// K-M5-17 (`docs/m5/decisions.md`): `karat_probe` only exists while `body` runs. The table is created through a
/// detached connection before `body` and dropped after it, also if `body` panics (`body` runs as its own task; its
/// panic is passed on after the `DROP`). This way the test DB (`karat_citest` in the `rust` stage of `scripts/ci.sh`)
/// is not left with a table outside the pristine state, which would make `plan_reset` fall back to a full import
/// (`restore:fallback`). The `lock_wait_timeout` of the DDL session is 30 seconds: a transaction left behind by a panic
/// makes the `DROP` fail instead of hang.
async fn with_probe<F>(state: &AppState, body: F)
where
    F: Future<Output = ()> + Send + 'static,
{
    let _turn = PROBE_LOCK.lock().await;
    let site = state.sites.get(SITE).await.unwrap();
    let mut ddl = karat_db::detached::pool(&site)
        .acquire()
        .await
        .unwrap()
        .detach();
    for sql in [
        "set session lock_wait_timeout = 30",
        "create table if not exists karat_probe (id varchar(140) primary key)",
    ] {
        karat_db::execute_conn(&mut ddl, sql, &[]).await.unwrap();
    }
    let outcome = tokio::spawn(body).await;
    let dropped = karat_db::execute_conn(&mut ddl, "drop table if exists karat_probe", &[]).await;
    if let Err(e) = outcome {
        if let Err(d) = &dropped {
            eprintln!("karat_probe not dropped after the test failed: {d}");
        }
        match e.try_into_panic() {
            Ok(panic) => std::panic::resume_unwind(panic),
            Err(e) => panic!("{e}"),
        }
    }
    dropped.unwrap();
}

async fn exists(state: &AppState, id: &str) -> bool {
    let site = state.sites.get(SITE).await.unwrap();
    let mut conn = site.pool.acquire().await.unwrap();
    let rows = karat_db::sql_conn(
        &mut conn,
        "select count(*) as n from karat_probe where id = ?",
        &[Value::from(id)],
    )
    .await
    .unwrap();
    rows[0]["n"] == Value::Int(1)
}

async fn call(router: &axum::Router, method: &str, query: &str) -> u16 {
    let req = Request::builder()
        .method(method)
        .uri(format!("/api/method/frappe.karat_test.insert?{query}"))
        .header("host", SITE)
        .body(Body::empty())
        .unwrap();
    router.clone().oneshot(req).await.unwrap().status().as_u16()
}

fn unique(tag: &str) -> String {
    format!(
        "{tag}-{}-{}",
        std::process::id(),
        karat_core::random::generate_hash(8).unwrap()
    )
}

#[tokio::test]
async fn commit_only_for_unsafe_method_or_flag() {
    let Some((state, router)) = setup().await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    with_probe(&state.clone(), async move {
        let cases = [
            ("GET", "", false),
            ("QUERY", "", false),
            ("POST", "", true),
            ("PUT", "", true),
            ("DELETE", "", true),
            ("GET", "&commit_flag=1", true),
            ("POST", "&fail=1", false),
        ];
        for (method, extra, committed) in cases {
            let id = unique(method);
            let status = call(&router, method, &format!("id={id}{extra}")).await;
            assert_eq!(
                exists(&state, &id).await,
                committed,
                "{method}{extra} status {status}"
            );
        }
    })
    .await;
}

#[tokio::test]
async fn commit_and_chain_in_middle_of_get() {
    let Some((state, router)) = setup().await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    with_probe(&state.clone(), async move {
        let id = unique("chain");
        assert_eq!(call(&router, "GET", &format!("id={id}&chain=1")).await, 200);
        assert!(
            exists(&state, &id).await,
            "the write before commit_and_chain is saved"
        );
        assert!(
            !exists(&state, &format!("{id}-2")).await,
            "the write after it is rolled back with the GET"
        );
    })
    .await;
}

/// NFR-4 (review finding DOC-8): queries outside the request transaction (detached connections, cold cache) are counted
/// in the request span and logged if slow; work after the response has its own `after_response` span.
#[tokio::test]
async fn query_outside_transaction_counted_and_logged_as_slow() {
    let logs = common::LogCapture::global();
    let Some((_state, router)) = setup_with(Arc::new(SlowAfterResponse)).await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let get = |uri: &str| {
        Request::builder()
            .method("GET")
            .uri(uri)
            .header("host", SITE)
            .body(Body::empty())
            .unwrap()
    };
    // First request: System Settings are read through their own connection before the `Ctx` exists (cold cache).
    let res = router
        .clone()
        .oneshot(get("/api/method/frappe.karat_test.detached?n=1"))
        .await
        .unwrap();
    assert_eq!(res.status(), 200);
    let res = router
        .clone()
        .oneshot(get("/api/method/frappe.karat_test.detached?n=2"))
        .await
        .unwrap();
    assert_eq!(res.status(), 200);
    let body = axum::body::to_bytes(res.into_body(), 1 << 16)
        .await
        .unwrap();
    let in_tx: u64 = serde_json::from_slice::<serde_json::Value>(&body).unwrap()["message"]
        .as_u64()
        .unwrap();

    // Wait for the after-response work of both requests.
    let mut after = Vec::new();
    for _ in 0..100 {
        after = logs.spans("after_response", |_| true);
        if after.len() == 2 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    let requests = logs.spans("request", |s| {
        s["path"] == "/api/method/frappe.karat_test.detached"
    });
    assert_eq!(requests.len(), 2, "{:?}", logs.lines());
    let first = requests[0]["queries"].as_u64().unwrap();
    let second = requests[1]["queries"].as_u64().unwrap();
    assert_eq!(requests[1]["site"], SITE);
    assert_eq!(requests[1]["user"], "Guest");
    // The request transaction + `do sleep` on a detached connection.
    assert_eq!(second, in_tx + 1, "{requests:?}");
    // The cold System Settings cache in the first request is counted too.
    assert!(first > second, "{requests:?}");

    assert_eq!(after.len(), 2, "{:?}", logs.lines());
    for span in &after {
        assert_eq!(span["site"], SITE);
        assert_eq!(span["user"], "Guest");
        assert_eq!(span["queries"], 1);
        assert!(span["duration_ms"].as_f64().unwrap() >= 200.0, "{span}");
    }
    let slow: Vec<serde_json::Value> = logs
        .lines()
        .into_iter()
        .filter(|l| l["fields"]["message"] == "slow query")
        .collect();
    let in_span = |name: &str, sql: &str| {
        slow.iter()
            .filter(|l| l["span"]["name"] == name && l["fields"]["sql"] == sql)
            .count()
    };
    assert_eq!(in_span("request", "do sleep(0.21)"), 2, "{slow:?}");
    assert_eq!(
        in_span("after_response", "select sleep(0.21) as s"),
        2,
        "{slow:?}"
    );
}
