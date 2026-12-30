//! The after-commit queue (M3-D4, gaps G7) through the real pipeline against a DB: a job runs after the final commit in
//! a new transaction before the response, is dropped on rollback (including GET), items already committed in the middle
//! of the handler still run although the request fails in the end, a failed job does not change the response, an
//! invalidation raises the epoch.
//!
//! Needs a private DB, not `karat_dev`:
//!
//! ```text
//! FORCE=1 KARAT_DB=karat_m3s01 KARAT_SITES_DIR=var/sites-karat_m3s01 scripts/karat-env.sh
//! KARAT_TEST_SITES=$PWD/var/sites-karat_m3s01 cargo test -p karat-http --test after_commit
//! ```
//!
//! Also the raw body `RequestBody` (M3-D11) that the pipeline stores in `ctx.ext`.
//!
//! Without `KARAT_TEST_SITES` the tests are skipped. The table `karat_probe` is created at the start of the tests that
//! use it and dropped at their end, also if the test fails ([`with_probe`], K-M5-17).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use axum::body::Body;
use axum::http::Request;
use karat_core::after_commit::{AfterCommit, AfterRollback, Invalidate, Job, Realtime};
use karat_core::cache::Invalidation;
use karat_core::{BoxFuture, CacheKind, Ctx, ExcType, FrappeResult, Value};
use karat_http::{
    AppConfig, AppState, Args, MethodResult, MethodSpec, Registry, SessionLayer, WebMatch,
};
use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;
use tower::ServiceExt;

const SITE: &str = "karat.localhost";

struct GuestOnly;

impl SessionLayer for GuestOnly {
    fn resume<'a>(&'a self, _ctx: &'a mut Ctx) -> BoxFuture<'a, FrappeResult<()>> {
        Box::pin(async { Ok(()) })
    }
}

async fn insert_probe(ctx: &mut Ctx, id: &str) -> FrappeResult<()> {
    karat_db::execute(
        &mut ctx.db,
        "insert into karat_probe (id) values (?)",
        &[Value::from(id)],
    )
    .await?;
    Ok(())
}

/// Job: write `<id>` in its own transaction; if `need` is given, only when the row `need` is already visible (the
/// request's commit); `fail` = write and then fail (must be rolled back).
fn probe_job(id: String, need: Option<String>, fail: bool) -> AfterCommit {
    AfterCommit::Job(Job::new(
        "frappe.karat_test.probe_job",
        "Guest",
        move |ctx: &mut Ctx| {
            Box::pin(async move {
                if ctx.user != "Guest" {
                    return Err(ctx.throw(ExcType::ValidationError, "wrong job user"));
                }
                if let Some(need) = need {
                    let rows = karat_db::sql(
                        &mut ctx.db,
                        "select count(*) as n from karat_probe where id = ?",
                        &[Value::from(need.as_str())],
                    )
                    .await?;
                    if rows[0]["n"] != Value::Int(1) {
                        return Ok(());
                    }
                }
                insert_probe(ctx, &id).await?;
                if fail {
                    return Err(ctx.throw(ExcType::ValidationError, "job failed"));
                }
                Ok(())
            }) as BoxFuture<'_, FrappeResult<()>>
        },
    ))
}

fn enqueue<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let id = args.str("id").unwrap_or("").to_owned();
        insert_probe(ctx, &id).await?;
        ctx.db.after_commit(probe_job(
            format!("{id}-job"),
            Some(id.clone()),
            args.truthy("job_fail"),
        ));
        ctx.db.after_commit(AfterCommit::Realtime(Realtime {
            event: "doc_update".into(),
            message: serde_json::json!({"name": id}),
            room: None,
            user: None,
            doctype: Some("KT Simple".into()),
            docname: None,
        }));
        if args.truthy("invalidate") {
            ctx.db
                .after_commit(AfterCommit::Invalidate(Invalidate::Bus(Invalidation::new(
                    CacheKind::Www,
                ))));
        }
        if args.truthy("chain") {
            ctx.db.commit_and_chain().await?;
            ctx.db
                .after_commit(probe_job(format!("{id}-job2"), None, false));
            ctx.db
                .after_rollback(AfterRollback::Invalidate(Invalidate::Bus(
                    Invalidation::new(CacheKind::Www),
                )));
        }
        if args.truthy("fail") {
            return Err(ctx.throw(ExcType::ValidationError, "failed"));
        }
        Ok(Some(serde_json::json!("ok")))
    })
}

/// The raw request body as is, plus the `form_dict` that `make_form_dict` makes from the same body.
fn body<'a>(ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let raw = String::from_utf8_lossy(karat_http::request_body(ctx)).into_owned();
        Ok(Some(serde_json::json!({
            "raw": raw,
            "form": serde_json::Value::Object(ctx.form_dict.clone()),
        })))
    })
}

fn web_any<'a>(
    ctx: &'a mut Ctx,
) -> BoxFuture<'a, Result<axum::response::Response, karat_core::FrappeError>> {
    Box::pin(async move { Err(ctx.not_implemented("test web page")) })
}

async fn setup() -> Option<(AppState, axum::Router)> {
    let sites = std::env::var("KARAT_TEST_SITES").ok()?;
    let mut reg = Registry::new();
    reg.session_layer(Arc::new(GuestOnly));
    reg.web(WebMatch::Any, web_any);
    reg.method(
        MethodSpec::new("frappe.karat_test.enqueue", enqueue)
            .kwargs()
            .allow_guest(),
    );
    reg.method(
        MethodSpec::new("frappe.karat_test.body", body)
            .kwargs()
            .allow_guest(),
    );
    let config = AppConfig {
        sites: PathBuf::from(sites),
        ..AppConfig::default()
    };
    let state = AppState::new(config, reg).unwrap();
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
/// makes the `DROP` fail instead of hang. The after-commit jobs of this test finish before the response, so no probe
/// writer is left after `body`.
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
        .uri(format!("/api/method/frappe.karat_test.enqueue?{query}"))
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

/// The `Www` epoch is raised by invalidations of other tests (bus): tests that check that it rises run one at a time.
static EPOCH_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn www_epoch(state: &AppState) -> u64 {
    let site = state.sites.get(SITE).await.unwrap();
    site.epochs.current(CacheKind::Www)
}

/// POST: the job runs after the final commit (it sees the request's row), before the response returns.
#[tokio::test]
async fn job_after_commit_before_response() {
    let Some((state, router)) = setup().await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    with_probe(&state.clone(), async move {
        let id = unique("ac-post");
        assert_eq!(call(&router, "POST", &format!("id={id}")).await, 200);
        assert!(exists(&state, &id).await);
        assert!(
            exists(&state, &format!("{id}-job")).await,
            "the job must have run by the time the response arrives, and must see the request's commit"
        );
    })
    .await;
}

/// GET is rolled back: the pending queue is dropped, the job does not run. (The epoch is not compared for equality: the
/// Redis bus of this process also receives invalidations of other tests asynchronously; the drop/ready semantics are
/// unit tested in `karat_core::after_commit`.)
#[tokio::test]
async fn get_rolled_back_job_discarded() {
    let Some((state, router)) = setup().await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    with_probe(&state.clone(), async move {
        let id = unique("ac-get");
        assert_eq!(
            call(&router, "GET", &format!("id={id}&invalidate=1")).await,
            200
        );
        assert!(!exists(&state, &id).await);
        assert!(!exists(&state, &format!("{id}-job")).await);
    })
    .await;
}

/// A commit in the middle of the handler, then an error: the job before the commit runs, the job after it is dropped,
/// `after_rollback` runs.
#[tokio::test]
async fn commit_midway_then_failure() {
    let Some((state, router)) = setup().await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    with_probe(&state.clone(), async move {
        let _guard = EPOCH_LOCK.lock().await;
        let id = unique("ac-chain");
        let before = www_epoch(&state).await;
        assert_eq!(
            call(&router, "POST", &format!("id={id}&chain=1&fail=1")).await,
            417
        );
        assert!(
            exists(&state, &id).await,
            "the commit in the middle of the handler stays"
        );
        assert!(
            exists(&state, &format!("{id}-job")).await,
            "the job before the commit runs"
        );
        assert!(
            !exists(&state, &format!("{id}-job2")).await,
            "the job after the commit is dropped"
        );
        assert!(www_epoch(&state).await > before, "after_rollback was run");
    })
    .await;
}

/// A commit in the middle of the handler, then success: both jobs run.
#[tokio::test]
async fn commit_midway_then_success() {
    let Some((state, router)) = setup().await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    with_probe(&state.clone(), async move {
        let id = unique("ac-chain-ok");
        assert_eq!(
            call(&router, "POST", &format!("id={id}&chain=1")).await,
            200
        );
        assert!(exists(&state, &format!("{id}-job")).await);
        assert!(exists(&state, &format!("{id}-job2")).await);
    })
    .await;
}

/// A failed job: its write is rolled back, the response is still 200, the request still commits.
#[tokio::test]
async fn failed_job_does_not_change_response() {
    let Some((state, router)) = setup().await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    with_probe(&state.clone(), async move {
        let id = unique("ac-jobfail");
        assert_eq!(
            call(&router, "POST", &format!("id={id}&job_fail=1")).await,
            200
        );
        assert!(exists(&state, &id).await);
        assert!(
            !exists(&state, &format!("{id}-job")).await,
            "the failed job's write is rolled back"
        );
    })
    .await;
}

/// An invalidation after the commit raises the L1 epoch.
#[tokio::test]
async fn invalidation_after_commit() {
    let Some((state, router)) = setup().await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    with_probe(&state.clone(), async move {
        let _guard = EPOCH_LOCK.lock().await;
        let id = unique("ac-inv");
        let before = www_epoch(&state).await;
        assert_eq!(
            call(&router, "POST", &format!("id={id}&invalidate=1")).await,
            200
        );
        assert!(www_epoch(&state).await > before);
    })
    .await;
}

/// `run_ready` directly: a job that enqueues another job is processed FIFO in its own new `Ctx`.
#[tokio::test]
async fn chained_jobs_fifo() {
    let Some((state, _router)) = setup().await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    with_probe(&state.clone(), async move {
        let site = state.sites.get(SITE).await.unwrap();
        let settings = karat_db::singles::get_detached(&site, "System Settings")
            .await
            .unwrap();
        let head = karat_core::RequestHead::new(
            "POST",
            "/api/method/x",
            None,
            axum::http::HeaderMap::new(),
            None,
        );
        let mut ctx = Ctx::new(
            site.clone(),
            head,
            Arc::new(karat_core::SystemClock),
            settings,
        );
        let id = unique("ac-nested");
        let inner = id.clone();
        ctx.db.after_commit(AfterCommit::Job(Job::new(
            "frappe.karat_test.outer",
            "Guest",
            move |ctx: &mut Ctx| {
                Box::pin(async move {
                    insert_probe(ctx, &inner).await?;
                    ctx.db.after_commit(probe_job(
                        format!("{inner}-inner"),
                        Some(inner.clone()),
                        false,
                    ));
                    Ok(())
                }) as BoxFuture<'_, FrappeResult<()>>
            },
        )));
        ctx.db.commit_and_chain().await.unwrap();
        karat_http::after_commit::run_ready(&mut ctx, &karat_http::after_commit::job_ctx).await;
        assert!(exists(&state, &id).await);
        assert!(exists(&state, &format!("{id}-inner")).await);
        assert_eq!(ctx.db.after_commit_queue().ready_len(), 0);
    })
    .await;
}

/// `RequestBody`: the raw body is available in the handler without changing `form_dict`.
#[tokio::test]
async fn raw_body_in_ctx() {
    let Some((_state, router)) = setup().await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let raw = r#"{"doc": {"doctype": "KT Simple", "title": "x"}, "n": 1}"#;
    let req = Request::builder()
        .method("POST")
        .uri("/api/method/frappe.karat_test.body")
        .header("host", SITE)
        .header("content-type", "application/json")
        .body(Body::from(raw))
        .unwrap();
    let res = router.oneshot(req).await.unwrap();
    assert_eq!(res.status().as_u16(), 200);
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(json["message"]["raw"], raw);
    assert_eq!(json["message"]["form"]["n"], 1);
    assert_eq!(json["message"]["form"]["doc"]["title"], "x");
}
