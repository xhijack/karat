//! DEV-58 (G4-fix-u, K-M5-71, U5 K12; review G4 G4B-4): `Document.add_comment` (`model/document.py` 2066-2087)
//! through every whitelisted entry point for callers other than Administrator: `run_doc_method` v1
//! (`handler.py:run_doc_method`), v2 (`api/v2.py:run_doc_method`), REST v1 `execute_doc_method`
//! (`/api/resource/<dt>/<dn>` `run_method`), and REST v2 document methods
//! (`/api/v2/document/<dt>/<dn>/method/<m>`). A `comment_type` other than "Comment" is rejected with
//! PermissionError before any write; `comment_email`/`comment_by` are forced to the session user and
//! `get_fullname()` (`desk/form/utils.py:add_comment` 27-50). Administrator keeps parity.
//!
//! The requests go through the full router with the API token of `user_limited` (fixture v2) and are committed as
//! in production; the test Comments (content starting with `g4fixu-dev58`) and `_comments` of the fixture documents
//! are restored at the end. `user_limited` can only read KT Series (Custom DocPerm, enough for `run_doc_method`)
//! and can write KT Timeline (REST POST requires `write`). Without `KARAT_TEST_SITES` the tests are skipped.
//!
//! ```text
//! KARAT_TEST_SITES=$PWD/var/sites-karat_x cargo test -p karat-desk --test g4fixu_add_comment_db
//! ```

#![allow(clippy::unwrap_used, clippy::expect_used)]

use axum::body::{Body, to_bytes};
use axum::http::Request;
use karat_core::{Ctx, RequestHead, SystemClock, Value};
use karat_http::{AppConfig, AppState, Registry};
use serde_json::{Value as Json, json};
use std::path::PathBuf;
use std::sync::Arc;
use tower::ServiceExt;

const SITE: &str = "karat.localhost";
const TOKEN: &str = "token ktlimitedkey001:ktlimitedsec001";
const SERIES: &str = "KT-SER-2026-00001";
const TIMELINE: &str = "kt5-timeline-2";
const PREFIX: &str = "g4fixu-dev58";

static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Router as in `karat serve` (without realtime), the pattern of `pool_db.rs`.
fn router() -> Option<axum::Router> {
    let sites = std::env::var("KARAT_TEST_SITES").ok()?;
    let mut reg = Registry::new();
    karat_sdk::register(&mut reg);
    karat_auth::register(&mut reg);
    karat_meta::register(&mut reg);
    karat_desk::register(&mut reg);
    reg.perm_bridge(Arc::new(karat_perm::Bridge));
    reg.auth_events(Arc::new(karat_doc::activity_log::ActivityLogEvents));
    karat_jobs::install(&mut reg, karat_jobs::JobsBackend::Inline, 1).unwrap();
    let config = AppConfig {
        sites: PathBuf::from(sites),
        assets: repo_root().join("var/assets").into(),
        apps: repo_root().join("var/apps"),
        db_max_connections: 2,
        ..AppConfig::default()
    };
    let state = AppState::new(config, reg).unwrap();
    Some(karat_http::app(state, vec![karat_desk::routes()]))
}

async fn send(router: &axum::Router, uri: &str, body: Json) -> (u16, Json) {
    let req = Request::builder()
        .method("POST")
        .uri(uri)
        .header("host", SITE)
        .header("authorization", TOKEN)
        .header("content-type", "application/json")
        .header("accept", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let res = router.clone().oneshot(req).await.unwrap();
    let status = res.status().as_u16();
    let bytes = to_bytes(res.into_body(), 16 << 20).await.unwrap();
    (
        status,
        serde_json::from_slice(&bytes)
            .unwrap_or_else(|_| Json::String(String::from_utf8_lossy(&bytes).into_owned())),
    )
}

async fn new_ctx(user: &str, user_type: &str) -> Ctx {
    let sites = std::env::var("KARAT_TEST_SITES").unwrap();
    let sites = karat_db::Sites::new(PathBuf::from(sites));
    let site = sites.get(SITE).await.unwrap();
    let ss = karat_db::singles::get_detached(&site, "System Settings")
        .await
        .unwrap();
    let mut ctx = Ctx::new(
        site,
        RequestHead::for_test("POST", "/api/method/run_doc_method", &[]),
        Arc::new(SystemClock),
        ss,
    );
    ctx.set_user(user, Some(user_type.into()));
    karat_jobs::testing::install(&mut ctx, &Registry::default());
    ctx
}

/// `(comment_type, comment_email, comment_by, owner)` of the test Comments whose content is `content`.
async fn stored(ctx: &mut Ctx, content: &str) -> Vec<Vec<Option<String>>> {
    // New snapshot: the router request commits on another connection.
    ctx.db.rollback_and_chain().await.unwrap();
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `comment_type`, `comment_email`, `comment_by`, `owner` FROM `tabComment` WHERE `content` = ?",
        &[Value::from(content)],
    )
    .await
    .unwrap();
    rows.iter()
        .map(|r| {
            ["comment_type", "comment_email", "comment_by", "owner"]
                .iter()
                .map(|k| match r.get(*k) {
                    Some(Value::Str(s)) => Some(s.clone()),
                    _ => None,
                })
                .collect()
        })
        .collect()
}

async fn comments_col(ctx: &mut Ctx, table: &str, name: &str) -> Value {
    let rows = karat_db::sql(
        &mut ctx.db,
        &format!("SELECT `_comments` FROM `{table}` WHERE `name` = ?"),
        &[Value::from(name)],
    )
    .await
    .unwrap();
    rows.first()
        .and_then(|r| r.get("_comments").cloned())
        .unwrap_or(Value::Null)
}

/// Four entry points x two cases (`comment_type` Assigned is rejected; a Comment with a false
/// `comment_email`/`comment_by` is forced to the session user).
#[tokio::test]
async fn g4fixu_add_comment_all_entry_points_dev58() {
    let Some(router) = router() else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let _serial = SERIAL.lock().await;
    let mut c = new_ctx("Administrator", "System User").await;
    let series_before = comments_col(&mut c, "tabKT Series", SERIES).await;
    let timeline_before = comments_col(&mut c, "tabKT Timeline", TIMELINE).await;
    let spoof = |comment_type: Option<&str>, text: &str| {
        let mut m = json!({
            "text": text,
            "comment_email": "user_sysmgr@example.com",
            "comment_by": "User SysMgr",
        });
        if let Some(t) = comment_type {
            m["comment_type"] = json!(t);
        }
        m
    };
    // v2 `run_doc_method`: POST requires `write` (`api/v2.py` `PERMISSION_MAP`), hence KT Timeline; `check_if_latest`
    // compares `modified` of the client's document.
    let rows = karat_db::sql(
        &mut c.db,
        "SELECT CAST(`modified` AS CHAR) AS `m` FROM `tabKT Timeline` WHERE `name` = ?",
        &[Value::from(TIMELINE)],
    )
    .await
    .unwrap();
    let modified = rows
        .first()
        .and_then(|r| r.get("m"))
        .map(|v| match v {
            Value::Str(s) => s.clone(),
            other => format!("{other:?}"),
        })
        .unwrap();
    type Build = Box<dyn Fn(Json) -> (String, Json)>;
    let doors: Vec<(&str, Build)> = vec![
        (
            "run_doc_method v1",
            Box::new(|kw: Json| {
                (
                    "/api/method/run_doc_method".into(),
                    json!({"dt": "KT Series", "dn": SERIES, "method": "add_comment", "args": kw.to_string()}),
                )
            }),
        ),
        (
            "run_doc_method v2",
            Box::new(move |kw: Json| {
                (
                    "/api/v2/method/run_doc_method".into(),
                    json!({"method": "add_comment", "document": {"doctype": "KT Timeline", "name": TIMELINE,
                        "modified": modified}, "kwargs": kw}),
                )
            }),
        ),
        (
            "REST v1 execute_doc_method",
            Box::new(|mut kw: Json| {
                kw["run_method"] = json!("add_comment");
                (format!("/api/resource/KT%20Timeline/{TIMELINE}"), kw)
            }),
        ),
        (
            "REST v2 document method",
            Box::new(|kw: Json| {
                (
                    format!("/api/v2/document/KT%20Timeline/{TIMELINE}/method/add_comment"),
                    kw,
                )
            }),
        ),
    ];
    let mut failures = Vec::new();
    for (i, (door, build)) in doors.iter().enumerate() {
        let denied_text = format!("{PREFIX} {i} tolak");
        let (uri, body) = build(spoof(Some("Assigned"), &denied_text));
        let (status, body) = send(&router, &uri, body).await;
        let exc = body
            .get("exc_type")
            .or_else(|| body.pointer("/errors/0/type"))
            .cloned();
        if status != 403 || exc != Some(json!("PermissionError")) {
            failures.push(format!("{door}: Assigned -> {status} {body}"));
        }
        let text = body.to_string();
        if !text.contains("Not permitted to add a comment of type Assigned") {
            failures.push(format!("{door}: the DEV-58 message is missing: {text}"));
        }
        let rows = stored(&mut c, &denied_text).await;
        if !rows.is_empty() {
            failures.push(format!("{door}: an Assigned Comment was stored {rows:?}"));
        }

        let forced_text = format!("{PREFIX} {i} paksa");
        let (uri, body) = build(spoof(None, &forced_text));
        let (status, body) = send(&router, &uri, body).await;
        if status != 200 {
            failures.push(format!("{door}: Comment -> {status} {body}"));
        }
        let rows = stored(&mut c, &forced_text).await;
        let expect = vec![vec![
            Some("Comment".to_owned()),
            Some("user_limited@example.com".to_owned()),
            Some("User Terbatas".to_owned()),
            Some("user_limited@example.com".to_owned()),
        ]];
        if rows != expect {
            failures.push(format!("{door}: stored Comment {rows:?}"));
        }
    }
    c.db.rollback_and_chain().await.unwrap();
    karat_db::execute(
        &mut c.db,
        "DELETE FROM `tabComment` WHERE `content` LIKE 'g4fixu-dev58%'",
        &[],
    )
    .await
    .unwrap();
    for (table, name, before) in [
        ("tabKT Series", SERIES, series_before),
        ("tabKT Timeline", TIMELINE, timeline_before),
    ] {
        karat_db::execute(
            &mut c.db,
            &format!("UPDATE `{table}` SET `_comments` = ? WHERE `name` = ?"),
            &[before, Value::from(name)],
        )
        .await
        .unwrap();
    }
    c.db.commit_and_chain().await.unwrap();
    assert!(failures.is_empty(), "{failures:#?}");
}

/// Administrator keeps upstream parity: `comment_type`, `comment_email`, and `comment_by` from the client are used
/// as is (the transaction is rolled back).
#[tokio::test]
async fn g4fixu_add_comment_administrator_parity() {
    if std::env::var("KARAT_TEST_SITES").is_err() {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    }
    let _serial = SERIAL.lock().await;
    let mut ctx = new_ctx("Administrator", "System User").await;
    let mut reg = Registry::new();
    karat_desk::register(&mut reg);
    let spec = reg.get("run_doc_method").unwrap().clone();
    let kw = json!({"comment_type": "Assigned", "text": "g4fixu-dev58 admin",
        "comment_email": "user_sysmgr@example.com", "comment_by": "User SysMgr"});
    let form =
        json!({"dt": "KT Series", "dn": SERIES, "method": "add_comment", "args": kw.to_string()});
    let Json::Object(form) = form else {
        unreachable!()
    };
    let args = spec.bind(&form).unwrap();
    let out = (spec.handler)(&mut ctx, args).await.unwrap().unwrap();
    ctx.db.rollback_and_chain().await.unwrap();
    assert_eq!(out["comment_type"], json!("Assigned"));
    assert_eq!(out["comment_email"], json!("user_sysmgr@example.com"));
    assert_eq!(out["comment_by"], json!("User SysMgr"));
}
