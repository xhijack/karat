//! `frappe.desk.notifications.get_open_count` when an app's `has_permission` hook writes a row that another request
//! has just changed (1020): the transaction is closed in the middle of the count (`Tx::ended_by_server`), so the
//! `max_statement_time` of 1 second cannot be restored on that connection. The connection is closed instead of
//! going back to the pool for another request.
//!
//! Needs a private DB with the snapshot and `var/apps` + `var/assets` like `boot_db.rs`:
//!
//! ```text
//! KARAT_TEST_SITES=$PWD/var/sites-s17 cargo test -p karat-desk --test m6s17_open_count_db
//! ```
//!
//! `idx` of one KT Simple row changes during the test. Without `KARAT_TEST_SITES` the test is skipped.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::{
    AppFiles, BoxFuture, Ctx, Document, ExcType, FrappeResult, RequestHead, SystemClock, Value,
};
use karat_http::{Registry, ServerPaths};
use karat_sdk::app::{AppCallables, AppDef, AppSet, Callable, install_apps};
use karat_sdk::report::ReportRegistry;
use serde_json::json;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

const NAME: &str = "kt-m2-001";
const METHOD: &str = "frappe.desk.notifications.get_open_count";
const SESSION: &str =
    "SELECT CAST(CONNECTION_ID() AS SIGNED) AS id, CAST(@@max_statement_time AS DOUBLE) AS t";

/// `(CONNECTION_ID(), max_statement_time)` of the request transaction while the hook runs.
static SEEN: Mutex<Option<(i64, Value)>> = Mutex::new(None);
/// The hook swallows its 1020, so the count goes on in a new transaction.
static SWALLOW: AtomicBool = AtomicBool::new(false);

async fn set_idx(ctx: &Ctx, idx: i64) {
    let mut other = karat_db::detached::pool(&ctx.site).acquire().await.unwrap();
    let sql = "UPDATE `tabKT Simple` SET `idx` = ? WHERE `name` = ?";
    karat_db::execute_conn(&mut other, sql, &[Value::Int(idx), Value::from(NAME)])
        .await
        .unwrap();
}

/// Records the access in its document, after another request changed the same row.
fn record_access<'a>(
    ctx: &'a mut Ctx,
    doc: &'a Document,
    _: &'a str,
    _: &'a str,
) -> BoxFuture<'a, FrappeResult<bool>> {
    Box::pin(async move {
        assert_eq!(doc.name(), Some(NAME));
        let rows = karat_db::sql(&mut ctx.db, SESSION, &[]).await?;
        let id = rows[0]["id"].as_i64().unwrap();
        *SEEN.lock().unwrap() = Some((id, rows[0]["t"].clone()));
        set_idx(ctx, 71).await;
        let sql = "UPDATE `tabKT Simple` SET `idx` = 72 WHERE `name` = ?";
        let written = karat_db::execute(&mut ctx.db, sql, &[Value::from(NAME)]).await;
        match written {
            Err(_) if SWALLOW.load(Ordering::SeqCst) => Ok(true),
            other => {
                other?;
                Ok(true)
            }
        }
    })
}

fn install() {
    let mut callables = AppCallables::default();
    callables
        .insert(
            "app_uji.record_access",
            Callable::HasPermission(record_access),
        )
        .unwrap();
    let mut set = AppSet::default();
    set.insert(AppDef {
        name: "app_uji",
        title: "Uji",
        version: "0.0.1",
        files: karat_upstream::frappe_app(),
        hooks: json!({ "has_permission": { "KT Simple": "app_uji.record_access" } }),
        patches: Vec::new(),
        dashboards: Vec::new(),
        form_grid_templates: Vec::new(),
        callables,
        reports: ReportRegistry::default(),
    })
    .unwrap();
    assert!(install_apps(set).is_ok());
}

#[tokio::test]
async fn get_open_count_time_limit_does_not_stay_in_pool() {
    let Ok(sites) = std::env::var("KARAT_TEST_SITES") else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    install();
    // Two idle connections: after the first is released, the next transaction gets the second.
    let site = karat_db::Sites::with_max_connections(PathBuf::from(sites), 2)
        .get("karat.localhost")
        .await
        .unwrap();
    let ss = karat_db::singles::get_detached(&site, "System Settings")
        .await
        .unwrap();
    let mut reg = Registry::new();
    karat_desk::register(&mut reg);
    let spec = reg.get(METHOD).unwrap().clone();

    for swallow in [false, true] {
        SWALLOW.store(swallow, Ordering::SeqCst);
        let mut ctx = Ctx::new(
            site.clone(),
            RequestHead::for_test("GET", &format!("/api/method/{METHOD}"), &[]),
            Arc::new(SystemClock),
            ss.clone(),
        );
        ctx.set_user("user_limited@example.com", Some("System User".into()));
        ctx.ext
            .insert(Arc::new(karat_perm::Bridge) as Arc<dyn karat_http::PermBridge>);
        ctx.ext.insert(Arc::new(ServerPaths {
            apps: AppFiles::new(root.join("var/apps")),
            assets: root.join("var/assets").into(),
            sites: PathBuf::new(),
        }));
        let apps = ["frappe", "karat_fixtures", "app_uji"];
        karat_db::globals::prime_installed_apps(
            &site,
            apps.iter().map(|a| (*a).to_owned()).collect(),
        );
        drop(tokio::join!(site.pool.acquire(), site.pool.acquire()));
        while site.pool.num_idle() < 2 {
            tokio::task::yield_now().await;
        }

        let form = json!({ "doctype": "KT Simple", "name": NAME });
        let args = spec.bind(form.as_object().unwrap()).unwrap();
        let res = (spec.handler)(&mut ctx, args).await;
        ctx.db.rollback_and_chain().await.unwrap();
        set_idx(&ctx, 0).await;
        if swallow {
            assert!(res.unwrap().unwrap().get("count").is_some());
        } else {
            assert_eq!(res.unwrap_err().exc, ExcType::QueryDeadlockError);
        }
        let (used, limit) = SEEN.lock().unwrap().take().expect("the hook did not run");
        assert_eq!(limit, Value::Float(1.0));

        let (a, b) = tokio::join!(site.pool.acquire(), site.pool.acquire());
        for mut conn in [a.unwrap(), b.unwrap()] {
            let rows = karat_db::sql_conn(&mut conn, SESSION, &[]).await.unwrap();
            assert_ne!(rows[0]["id"].as_i64(), Some(used), "swallows: {swallow}");
            assert_eq!(rows[0]["t"], Value::Float(0.0), "swallows: {swallow}");
        }
    }
}
