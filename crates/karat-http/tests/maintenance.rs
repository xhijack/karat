//! Maintenance mode (the M5 part of S-HTTP-05, FR-CLI-10; M5 S21): `frappe/app.py:init_request` 203-207 and
//! `setup_read_only_mode` 224-239. Golden [C] `docs/m5/cli.md` section 3.8 (in-process WSGI in a container of the
//! oracle image, a site restored from the oracle backup, `set-config maintenance_mode 1`):
//!
//! - `GET /api/method/ping` 200 `{"message":"pong"}`, `GET /api/resource/KT Simple` (token `user_limited`) 200;
//! - `POST /api/resource/KT Simple` 503 `InReadOnlyMode` (`exception`, `exc_type`, `_server_messages` with the title
//!   `In Read Only Mode`, red indicator, `raise_exception` 1), `POST /api/method/login` 503 `InReadOnlyMode`;
//! - `allow_reads_during_maintenance` 0: 503 `{"exc_type": "SessionStopped"}`.
//!
//! The test without a DB (`setup_maintenance` on a config) always runs. The DB test needs a private DB (not
//! `karat_dev`):
//!
//! ```text
//! KARAT_DB=karat_m5s21 KARAT_SITES_DIR=var/sites-karat_m5s21 scripts/karat-env.sh
//! KARAT_TEST_SITES=$PWD/var/sites-karat_m5s21 cargo test -p karat-http --test maintenance
//! ```
//!
//! The DB test copies the sites directory to a temporary directory with `maintenance_mode` in `site_config.json` (the
//! original site config is untouched), uses the production registry `karat_cli::registry()`, and checks that no row is
//! written. In read-only mode the Error Log of a 5xx is deferred to the Redis queue `insert_queue_for_Error Log`
//! (`utils/error.py:log_error` 87-90); the entries of this test (exc `InReadOnlyMode`/`SessionStopped` with the test
//! marker) are removed at the end (rule A9, K-M5-9).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use axum::body::Body;
use axum::http::Request;
use karat_core::{Ctx, ExcType, RequestHead, Site, SiteConfig, SystemClock, Value};
use karat_http::pipeline::{
    ALLOW_READS_DURING_MAINTENANCE, inherit_read_only, setup_maintenance, setup_read_only_mode,
};
use karat_http::{AppConfig, AppState};
use serde_json::{Value as Json, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tower::ServiceExt;

const SITE: &str = "karat.localhost";
const LIMITED_TOKEN: &str = "ktlimitedkey001:ktlimitedsec001";
const READ_ONLY_MESSAGE: &str = "Site is running in read only mode for maintenance or site update, this action can not be performed right now. Please try again later.";

/// A `Ctx` without a DB: a lazy pool that never connects; site config `conf`.
fn ctx_with(conf: Json) -> Ctx {
    let opts = sqlx::mysql::MySqlConnectOptions::new()
        .host("127.0.0.1")
        .port(1);
    let pool = sqlx::mysql::MySqlPoolOptions::new()
        .idle_timeout(None)
        .max_lifetime(None)
        .connect_lazy_with(opts);
    let config = match conf {
        Json::Object(m) => SiteConfig(m),
        _ => SiteConfig::default(),
    };
    let site = Arc::new(Site::with_memory_cache("maint.localhost", config, pool));
    Ctx::new(
        site,
        RequestHead::for_test("GET", "/api/method/ping", &[]),
        Arc::new(SystemClock),
        Arc::new(karat_core::SingleDoc::new("System Settings")),
    )
}

/// `if conf.maintenance_mode: if conf.get("allow_reads_during_maintenance", True): setup_read_only_mode() else:
/// raise SessionStopped`: Python truthiness for both keys; an absent key for allowing reads = True.
#[tokio::test]
async fn setup_maintenance_follows_init_request() {
    // (config, result): None = no maintenance, Some(true) = read-only, Some(false) = SessionStopped.
    let cases: Vec<(Json, Option<bool>)> = vec![
        (json!({}), None),
        (json!({"maintenance_mode": 0}), None),
        (json!({"maintenance_mode": false}), None),
        (json!({"maintenance_mode": null}), None),
        (json!({"maintenance_mode": ""}), None),
        (
            json!({"maintenance_mode": 0, ALLOW_READS_DURING_MAINTENANCE: 0}),
            None,
        ),
        (json!({"maintenance_mode": 1}), Some(true)),
        (json!({"maintenance_mode": true}), Some(true)),
        (json!({"maintenance_mode": "0"}), Some(true)),
        (
            json!({"maintenance_mode": 1, ALLOW_READS_DURING_MAINTENANCE: 1}),
            Some(true),
        ),
        (
            json!({"maintenance_mode": 1, ALLOW_READS_DURING_MAINTENANCE: "0"}),
            Some(true),
        ),
        (
            json!({"maintenance_mode": 1, ALLOW_READS_DURING_MAINTENANCE: [0]}),
            Some(true),
        ),
        (
            json!({"maintenance_mode": 1, ALLOW_READS_DURING_MAINTENANCE: 0}),
            Some(false),
        ),
        (
            json!({"maintenance_mode": 1, ALLOW_READS_DURING_MAINTENANCE: false}),
            Some(false),
        ),
        (
            json!({"maintenance_mode": 1, ALLOW_READS_DURING_MAINTENANCE: null}),
            Some(false),
        ),
        (
            json!({"maintenance_mode": 1, ALLOW_READS_DURING_MAINTENANCE: ""}),
            Some(false),
        ),
        (
            json!({"maintenance_mode": 1, ALLOW_READS_DURING_MAINTENANCE: []}),
            Some(false),
        ),
        (
            json!({"maintenance_mode": 1, ALLOW_READS_DURING_MAINTENANCE: {}}),
            Some(false),
        ),
    ];
    for (conf, want) in cases {
        let mut ctx = ctx_with(conf.clone());
        let res = setup_maintenance(&mut ctx).await;
        match want {
            None => {
                assert!(res.is_ok(), "{conf}");
                assert!(!ctx.flags.read_only && !ctx.db.is_read_only(), "{conf}");
            }
            Some(true) => {
                assert!(res.is_ok(), "{conf}");
                assert!(ctx.flags.read_only && ctx.db.is_read_only(), "{conf}");
            }
            Some(false) => {
                let err = res.unwrap_err();
                assert_eq!(err.exc, ExcType::SessionStopped, "{conf}");
                assert_eq!(err.http_status_code(), 503, "{conf}");
                assert_eq!(err.message, "Session Stopped", "{conf}");
                assert!(!ctx.flags.read_only && !ctx.db.is_read_only(), "{conf}");
            }
        }
    }
}

/// A `Ctx` derived from a request in read-only mode (after-commit `job_ctx`, Inline job `job_ctx_for`) is read-only
/// too; one derived from a normal `Ctx` is not.
#[test]
fn derived_ctx_inherits_read_only() {
    let mut parent = ctx_with(json!({}));
    parent.set_user("Administrator", Some("System User".into()));
    let job = karat_http::after_commit::job_ctx(&parent, "Administrator");
    assert!(!job.flags.read_only && !job.db.is_read_only());
    let env = karat_core::jobs::JobEnvelope {
        id: karat_core::jobs::JobId("maint.localhost||s21".into()),
        site: "maint.localhost".into(),
        method: "frappe.karat_test.job".into(),
        queue: karat_core::jobs::QueueName::Default,
        timeout: 300,
        event: None,
        job_name: None,
        is_async: false,
        at_front: false,
        user: "Administrator".into(),
        max_attempts: None,
        kwargs: serde_json::Map::new(),
    };
    let inline = karat_http::after_commit_jobs::job_ctx_for(&parent, &env);
    assert!(!inline.flags.read_only && !inline.db.is_read_only());

    setup_read_only_mode(&mut parent);
    let job = karat_http::after_commit::job_ctx(&parent, "user_limited@example.com");
    assert!(job.flags.read_only && job.db.is_read_only());
    let bridged = karat_http::after_commit::bridged_job_ctx(&parent, "Administrator");
    assert!(bridged.flags.read_only && bridged.db.is_read_only());
    let inline = karat_http::after_commit_jobs::job_ctx_for(&parent, &env);
    assert!(inline.flags.read_only && inline.db.is_read_only());

    // Only the `Tx` being read-only (e.g. set directly) is inherited too.
    let mut only_tx = ctx_with(json!({}));
    only_tx.db.set_read_only(true);
    let mut to = ctx_with(json!({}));
    inherit_read_only(&only_tx, &mut to);
    assert!(to.flags.read_only && to.db.is_read_only());
}

/// A copy of the test sites directory with `extra` merged into the site's `site_config.json`; deleted on drop.
struct MaintSites {
    dir: PathBuf,
    apps: PathBuf,
    assets: PathBuf,
}

impl MaintSites {
    fn new(src: &Path, tag: &str, extra: &Json) -> Self {
        let dir =
            std::env::temp_dir().join(format!("karat-s21-maint-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(SITE)).unwrap();
        std::fs::copy(
            src.join("common_site_config.json"),
            dir.join("common_site_config.json"),
        )
        .unwrap();
        let text = std::fs::read_to_string(src.join(SITE).join("site_config.json")).unwrap();
        let mut conf: serde_json::Map<String, Json> = serde_json::from_str(&text).unwrap();
        for (k, v) in extra.as_object().unwrap() {
            conf.insert(k.clone(), v.clone());
        }
        std::fs::write(
            dir.join(SITE).join("site_config.json"),
            serde_json::to_string_pretty(&conf).unwrap(),
        )
        .unwrap();
        let parent = src
            .parent()
            .map_or_else(|| PathBuf::from("var"), Path::to_owned);
        Self {
            dir,
            apps: parent.join("apps"),
            assets: parent.join("assets"),
        }
    }

    fn state(&self) -> AppState {
        AppState::new(
            AppConfig {
                sites: self.dir.clone(),
                apps: self.apps.clone(),
                assets: self.assets.clone().into(),
                db_max_connections: 4,
                ..AppConfig::default()
            },
            karat_cli::registry(),
        )
        .unwrap()
    }
}

impl Drop for MaintSites {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// A request to the router: (status, JSON body).
async fn call(
    router: &axum::Router,
    method: &str,
    path: &str,
    token: Option<&str>,
    body: Option<Json>,
) -> (u16, Json) {
    let mut b = Request::builder()
        .method(method)
        .uri(path)
        .header("host", SITE)
        .header("accept", "application/json")
        .header("x-karat-test", "s21-maintenance");
    if let Some(t) = token {
        b = b.header("authorization", format!("token {t}"));
    }
    let req = match body {
        Some(j) => b
            .header("content-type", "application/json")
            .body(Body::from(j.to_string()))
            .unwrap(),
        None => b.body(Body::empty()).unwrap(),
    };
    let res = router.clone().oneshot(req).await.unwrap();
    let status = res.status().as_u16();
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    (status, serde_json::from_slice(&bytes).unwrap_or(Json::Null))
}

async fn count(site: &Arc<Site>, sql: &str, params: &[Value]) -> i64 {
    let mut conn = site.pool.acquire().await.unwrap();
    let rows = karat_db::sql_conn(&mut conn, sql, params).await.unwrap();
    rows.first()
        .map_or(0, |r| karat_core::meta::value_cint(r.get("n")))
}

/// The `deferred_insert` queue of Error Log (`deferred_insert.py:queue_prefix` + doctype).
const ERROR_LOG_QUEUE: &str = "insert_queue_for_Error Log";

async fn deferred_len(site: &Arc<Site>) -> u64 {
    site.cache.llen(ERROR_LOG_QUEUE).await.unwrap_or(0)
}

/// Remove the entries this test added to the deferred Error Log queue since the length `before` (`rpush` at the right
/// end, one test binary runs serially): `rpop` while the entry has the exc `InReadOnlyMode`/`SessionStopped`; another
/// entry is put back and the removal stops. Returns the number of test entries removed.
async fn drop_own_deferred(site: &Arc<Site>, before: u64) -> u64 {
    let mut dropped = 0;
    let added = deferred_len(site).await.saturating_sub(before);
    for _ in 0..added {
        match site.cache.rpop_raw(ERROR_LOG_QUEUE).await {
            Ok(Some(item))
                if item.contains("InReadOnlyMode") || item.contains("SessionStopped") =>
            {
                dropped += 1;
            }
            Ok(Some(item)) => {
                let _ = site.cache.rpush_raw(ERROR_LOG_QUEUE, &item).await;
                break;
            }
            _ => break,
        }
    }
    dropped
}

const MARK: &str = "s21-maint-probe";

/// The DB tests run in order in one `#[tokio::test]` (cleaning up the deferred Error Log queue relies on there being
/// no other writer during the test, rule A9).
#[tokio::test]
async fn maintenance_db() {
    let Ok(src) = std::env::var("KARAT_TEST_SITES") else {
        return;
    };
    let src = PathBuf::from(src);
    read_only_golden(&src).await;
    without_read_session_stopped(&src).await;
    read_only_tx_persists_across_commit(&src).await;
}

/// Golden [C] 3.8: reads work, writes and login give 503 `InReadOnlyMode`, no row is written; the Error Log of a 5xx is
/// deferred.
async fn read_only_golden(src: &Path) {
    let sites = MaintSites::new(src, "ro", &json!({"maintenance_mode": 1}));
    let state = sites.state();
    let router = karat_http::app(state.clone(), Vec::new());
    let site = state.sites.get(SITE).await.unwrap();
    let sessions_before = count(&site, "select count(*) as n from `tabSessions`", &[]).await;
    let errors_before = count(&site, "select count(*) as n from `tabError Log`", &[]).await;
    let deferred_before = deferred_len(&site).await;

    let (status, body) = call(&router, "GET", "/api/method/ping", None, None).await;
    assert_eq!((status, body), (200, json!({"message": "pong"})));

    let (status, body) = call(
        &router,
        "GET",
        "/api/resource/KT%20Simple",
        Some(LIMITED_TOKEN),
        None,
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert!(
        body["data"].as_array().is_some_and(|d| !d.is_empty()),
        "{body}"
    );

    let (status, body) = call(
        &router,
        "POST",
        "/api/resource/KT%20Simple",
        Some(LIMITED_TOKEN),
        Some(json!({"title": MARK})),
    )
    .await;
    let (login_status, login_body) = call(
        &router,
        "POST",
        "/api/method/login",
        None,
        Some(json!({"usr": "Administrator", "pwd": "admin"})),
    )
    .await;
    let written = count(
        &site,
        "select count(*) as n from `tabKT Simple` where title = ?",
        &[Value::from(MARK)],
    )
    .await;
    let sessions_after = count(&site, "select count(*) as n from `tabSessions`", &[]).await;
    let errors_after = count(&site, "select count(*) as n from `tabError Log`", &[]).await;
    let dropped = drop_own_deferred(&site, deferred_before).await;

    assert_eq!(status, 503, "{body}");
    assert_eq!(body["exc_type"], "InReadOnlyMode", "{body}");
    assert_eq!(
        body["exception"],
        format!("frappe.exceptions.InReadOnlyMode: {READ_ONLY_MESSAGE}"),
        "{body}"
    );
    assert!(
        body["exc"].as_str().is_some_and(|e| e.starts_with('[')),
        "{body}"
    );
    let msgs: Vec<Json> = serde_json::from_str(body["_server_messages"].as_str().unwrap()).unwrap();
    assert_eq!(msgs.len(), 1, "{body}");
    let msg: Json = serde_json::from_str(msgs[0].as_str().unwrap()).unwrap();
    assert_eq!(msg["message"], READ_ONLY_MESSAGE, "{msg}");
    assert_eq!(msg["title"], "In Read Only Mode", "{msg}");
    assert_eq!(msg["indicator"], "red", "{msg}");
    assert_eq!(msg["raise_exception"], 1, "{msg}");
    assert!(msg.get("__frappe_exc_id").is_some(), "{msg}");

    assert_eq!(login_status, 503, "{login_body}");
    assert_eq!(login_body["exc_type"], "InReadOnlyMode", "{login_body}");

    // Nothing is written: documents, sessions, Error Log. `InReadOnlyMode.skip_error_log = True`
    // (`exceptions.py` 264-266), so `log_error_snapshot` queues nothing.
    assert_eq!(written, 0);
    assert_eq!(sessions_after, sessions_before);
    assert_eq!(errors_after, errors_before);
    assert_eq!(dropped, 0, "InReadOnlyMode is not snapshotted");
}

/// `allow_reads_during_maintenance` falsy: all requests give 503 `SessionStopped` (even reads).
async fn without_read_session_stopped(src: &Path) {
    for (tag, allow) in [("s0", json!(0)), ("sf", json!(false)), ("sn", json!(null))] {
        let sites = MaintSites::new(
            src,
            tag,
            &json!({"maintenance_mode": 1, ALLOW_READS_DURING_MAINTENANCE: allow}),
        );
        let state = sites.state();
        let router = karat_http::app(state.clone(), Vec::new());
        let site = state.sites.get(SITE).await.unwrap();
        let deferred_before = deferred_len(&site).await;
        let mut got = Vec::new();
        for (method, path, body) in [
            ("GET", "/api/method/ping", None),
            (
                "POST",
                "/api/resource/KT%20Simple",
                Some(json!({"title": MARK})),
            ),
        ] {
            let (status, res) = call(&router, method, path, Some(LIMITED_TOKEN), body).await;
            got.push((method, status, res));
        }
        // `SessionStopped` without `skip_error_log`: a 5xx snapshot `log_error(defer_insert=True)` per request.
        let dropped = drop_own_deferred(&site, deferred_before).await;
        assert_eq!(dropped, 2, "{tag}");
        for (method, status, res) in got {
            assert_eq!(status, 503, "{tag} {method} {res}");
            assert_eq!(res["exc_type"], "SessionStopped", "{tag} {method} {res}");
            assert!(
                res.get("_server_messages").is_none(),
                "{tag} {method} {res}"
            );
        }
    }
}

/// Read-only `Tx`: writes are rejected by MariaDB with 1792 (`InReadOnlyMode`) in the first transaction and also after
/// `commit_and_chain`/`rollback_and_chain` (`database.py:Database.begin` reads `flags.read_only` every time);
/// reads still work. Control: a normal `Tx` writes. The test creates and drops its own table.
async fn read_only_tx_persists_across_commit(src: &Path) {
    let sites = MaintSites::new(src, "tx", &json!({}));
    let state = sites.state();
    let site = state.sites.get(SITE).await.unwrap();
    let table = format!("karat_s21_ro_probe_{}", std::process::id());
    {
        let mut conn = site.pool.acquire().await.unwrap();
        karat_db::execute_conn(
            &mut conn,
            &format!("create table if not exists `{table}` (id varchar(40) primary key)"),
            &[],
        )
        .await
        .unwrap();
    }
    let insert = format!("insert into `{table}` (id) values (?)");
    let new_ctx = || {
        Ctx::new(
            site.clone(),
            RequestHead::for_test("POST", "/api/method/x", &[]),
            Arc::new(SystemClock),
            Arc::new(karat_core::SingleDoc::new("System Settings")),
        )
    };
    let mut ctx = new_ctx();
    setup_read_only_mode(&mut ctx);
    let mut outcomes = Vec::new();
    for step in ["awal", "sesudah-commit", "sesudah-rollback"] {
        let read = karat_db::sql(&mut ctx.db, "select 1 as x", &[])
            .await
            .is_ok();
        let res = karat_db::execute(&mut ctx.db, &insert, &[Value::from(step)])
            .await
            .map_err(karat_core::FrappeError::from);
        outcomes.push((step, read, res.map_err(|e| (e.exc, e.message.clone()))));
        let next = if step == "awal" {
            ctx.db.commit_and_chain().await
        } else {
            ctx.db.rollback_and_chain().await
        };
        assert!(next.is_ok(), "{step}");
    }
    ctx.db.rollback_and_chain().await.unwrap();
    let ro_rows = count(&site, &format!("select count(*) as n from `{table}`"), &[]).await;
    let mut plain = new_ctx();
    let control = karat_db::execute(&mut plain.db, &insert, &[Value::from("kontrol")]).await;
    plain.db.commit_and_chain().await.unwrap();
    let rows = count(&site, &format!("select count(*) as n from `{table}`"), &[]).await;
    {
        let mut conn = site.pool.acquire().await.unwrap();
        karat_db::execute_conn(&mut conn, &format!("drop table if exists `{table}`"), &[])
            .await
            .unwrap();
    }
    for (step, read, res) in outcomes {
        assert!(read, "{step}");
        assert_eq!(
            res,
            Err((ExcType::InReadOnlyMode, READ_ONLY_MESSAGE.to_owned())),
            "{step}"
        );
    }
    assert_eq!(ro_rows, 0);
    assert_eq!(control.unwrap(), 1);
    assert_eq!(rows, 1);
}
