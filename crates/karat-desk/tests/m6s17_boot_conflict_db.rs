//! A request whose snapshot loses to another write on the same `tabUser` row (1020 `ER_CHECKREAD`), for example
//! `Session.update` after the response of the previous request:
//!
//! - the Desk boot still succeeds (`utils/change_log.py:update_last_known_versions`,
//!   `suppress(frappe.QueryDeadlockError)`);
//! - login and CSRF token creation still store the `tabSessions` row (DEV-92);
//! - `Dashboard Chart.last_synced_on` (`desk/doctype/dashboard_chart/dashboard_chart.py:update_last_synced_on`);
//! - later writes in the same request are still undone when the request is rolled back.
//!
//! Needs a private DB with the snapshot and `var/apps` + `var/assets` like `boot_db.rs`:
//!
//! ```text
//! KARAT_TEST_SITES=$PWD/var/sites-s17 cargo test -p karat-desk --test m6s17_boot_conflict_db
//! ```
//!
//! Committed rows are restored at the end of the test. Without `KARAT_TEST_SITES` the tests are skipped.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::{AppFiles, Ctx, RequestHead, Site, SystemClock, Tx, Value};
use karat_desk::boot;
use karat_http::ServerPaths;
use std::path::PathBuf;
use std::sync::Arc;

const USER: &str = "user_perm@example.com";

/// All three tests write the same user row and its `bootinfo` entry.
static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn ctx() -> Option<Ctx> {
    let sites = std::env::var("KARAT_TEST_SITES").ok()?;
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    if !root.join("var/apps/frappe/frappe/modules.txt").exists()
        || !root.join("var/assets/assets.json").exists()
    {
        eprintln!("var/apps or var/assets does not exist, skipped");
        return None;
    }
    let site = karat_db::Sites::new(PathBuf::from(sites))
        .get("karat.localhost")
        .await
        .unwrap();
    let ss = karat_db::singles::get_detached(&site, "System Settings")
        .await
        .unwrap();
    let mut ctx = Ctx::new(
        site,
        RequestHead::for_test("GET", "/desk", &[]),
        Arc::new(SystemClock),
        ss,
    );
    ctx.set_user(USER, Some("System User".into()));
    ctx.ext
        .insert(Arc::new(karat_perm::Bridge) as Arc<dyn karat_http::PermBridge>);
    ctx.ext.insert(Arc::new(ServerPaths {
        apps: AppFiles::new(root.join("var/apps")),
        assets: root.join("var/assets").into(),
        sites: PathBuf::new(),
    }));
    karat_jobs::testing::install(&mut ctx, &karat_http::Registry::default());
    Some(ctx)
}

/// One statement in another transaction, committed right away.
async fn outside(site: &Site, sql: &str, params: &[Value]) {
    let mut tx = Tx::new(site.pool.clone());
    karat_db::execute(&mut tx, sql, params).await.unwrap();
    tx.commit_and_chain().await.unwrap();
}

/// The first column of the first committed row; `Null` when there is no row.
async fn committed(site: &Site, sql: &str, params: &[Value]) -> Value {
    let mut tx = Tx::new(site.pool.clone());
    let rows = karat_db::sql(&mut tx, sql, params).await.unwrap();
    tx.rollback_and_chain().await.unwrap();
    rows.first()
        .and_then(|r| r.values().next().cloned())
        .unwrap_or(Value::Null)
}

/// The request snapshot is open, then another request writes `tabUser.last_active` of the same user.
async fn lose_user_row(ctx: &mut Ctx) {
    karat_db::sql(&mut ctx.db, "SELECT COUNT(*) AS n FROM `tabUser`", &[])
        .await
        .unwrap();
    outside(
        &ctx.site,
        "UPDATE `tabUser` SET `last_active` = NOW(6) WHERE `name` = ?",
        &[Value::from(USER)],
    )
    .await;
}

const VERSIONS: &str = "SELECT `last_known_versions` FROM `tabUser` WHERE `name` = ?";
const RESET_USER: &str = "UPDATE `tabUser` SET `last_known_versions` = NULL, `last_active` = NULL, `last_login` = NULL, \
                          `last_ip` = NULL WHERE `name` = ?";

/// Writes that `ctx` leaves without a commit must be gone when the request is rolled back.
async fn assert_next_write_rolls_back(ctx: &mut Ctx) {
    let bio = "SELECT `bio` FROM `tabUser` WHERE `name` = 'Guest'";
    let before = committed(&ctx.site, bio, &[]).await;
    karat_db::execute(
        &mut ctx.db,
        "UPDATE `tabUser` SET `bio` = 'm6s17' WHERE `name` = 'Guest'",
        &[],
    )
    .await
    .unwrap();
    ctx.db.rollback_and_chain().await.unwrap();
    assert_eq!(committed(&ctx.site, bio, &[]).await, before);
}

#[tokio::test]
async fn boot_succeeds_despite_user_row_conflict() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = ctx().await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let user = [Value::from(USER)];
    outside(&ctx.site, RESET_USER, &user).await;
    ctx.site.cache.hdel(boot::BOOTINFO, &[USER]).await.unwrap();

    lose_user_row(&mut ctx).await;
    let b = boot::sessions_get(&mut ctx).await.unwrap();
    assert_eq!(b["user"]["name"], serde_json::json!(USER));
    assert_eq!(b["change_log"], serde_json::json!([]));
    assert_next_write_rolls_back(&mut ctx).await;
    assert_eq!(
        committed(&ctx.site, VERSIONS, &user).await,
        Value::Null,
        "conflict: the column is not filled yet"
    );

    // The next fresh boot, without a conflict, fills it.
    ctx.site.cache.hdel(boot::BOOTINFO, &[USER]).await.unwrap();
    boot::sessions_get(&mut ctx).await.unwrap();
    ctx.db.commit_and_chain().await.unwrap();
    let Value::Str(versions) = committed(&ctx.site, VERSIONS, &user).await else {
        panic!("last_known_versions was not written")
    };
    assert!(versions.contains(r#""version": "16.63.1"}"#), "{versions}");

    outside(&ctx.site, RESET_USER, &user).await;
    ctx.site.cache.hdel(boot::BOOTINFO, &[USER]).await.unwrap();
}

/// Login, then CSRF token, each in a request whose snapshot loses: `tabSessions` and `tabUser` are still written.
#[tokio::test]
async fn session_stored_despite_user_row_conflict() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = ctx().await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let user = [Value::from(USER)];
    outside(&ctx.site, RESET_USER, &user).await;

    lose_user_row(&mut ctx).await;
    let session = karat_auth::session::start(&mut ctx, USER, Some("System User"), Some("Uji"))
        .await
        .unwrap();
    let sid = [Value::Str(session.sid_hash())];
    let data = "SELECT `sessiondata` FROM `tabSessions` WHERE `sid` = ?";
    assert!(
        matches!(committed(&ctx.site, data, &sid).await, Value::Str(_)),
        "the session row is missing"
    );
    let login = "SELECT `last_login` FROM `tabUser` WHERE `name` = ?";
    assert_ne!(committed(&ctx.site, login, &user).await, Value::Null);

    ctx.ext.insert(session);
    lose_user_row(&mut ctx).await;
    let token = karat_auth::get_or_create_csrf_token(&mut ctx)
        .await
        .unwrap();
    let Value::Str(stored) = committed(&ctx.site, data, &sid).await else {
        panic!("the session row is missing")
    };
    assert!(stored.contains(&token), "the CSRF token was not stored");
    assert_next_write_rolls_back(&mut ctx).await;

    let Value::Str(sid_hash) = &sid[0] else {
        unreachable!()
    };
    karat_auth::session::cache_del(&ctx.site, sid_hash)
        .await
        .unwrap();
    outside(&ctx.site, "DELETE FROM `tabSessions` WHERE `sid` = ?", &sid).await;
    outside(&ctx.site, RESET_USER, &user).await;
}

#[tokio::test]
async fn last_synced_on_conflict_is_swallowed() {
    let Some(mut ctx) = ctx().await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let chart = "kt4-chart-errorlog";
    let set = "UPDATE `tabDashboard Chart` SET `last_synced_on` = ? WHERE `name` = ?";
    let get = "SELECT CAST(`last_synced_on` AS CHAR) FROM `tabDashboard Chart` WHERE `name` = ?";
    let name = Value::from(chart);
    assert_eq!(
        committed(&ctx.site, get, std::slice::from_ref(&name)).await,
        Value::Null,
        "not the fixture snapshot"
    );

    karat_db::sql(
        &mut ctx.db,
        "SELECT COUNT(*) AS n FROM `tabDashboard Chart`",
        &[],
    )
    .await
    .unwrap();
    let other = "2026-01-02 03:04:05.000000";
    outside(&ctx.site, set, &[Value::from(other), name.clone()]).await;
    karat_doc::desk_widgets::update_last_synced_on(&mut ctx, chart, "2026-06-07 08:09:10")
        .await
        .unwrap();
    assert_next_write_rolls_back(&mut ctx).await;
    assert_eq!(
        committed(&ctx.site, get, std::slice::from_ref(&name)).await,
        Value::from(other)
    );
    outside(&ctx.site, set, &[Value::Null, name]).await;
}
