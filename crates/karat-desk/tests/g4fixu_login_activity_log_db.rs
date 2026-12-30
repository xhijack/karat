//! K-M5-75 (G4-fix-u; review G4 G4B-2 part b, rule K-M5-70): a login with an S-DOC-08 guard on Activity Log does
//! not leave an orphan session. Upstream `auth.py:LoginManager.post_login` -> `make_session` -> `Session.start`
//! (`sessions.py`: `insert_session_record`, `frappe.db.set_value("User", ...)` `last_login`, `frappe.db.commit()`),
//! then `run_trigger("on_session_creation")` -> `core/doctype/activity_log/feed.py:login_feed` (Activity Log
//! insert). In Karat an Activity Log insert with an enabled Notification on Activity Log or a non-standard User
//! Type (sources of `GUARD_SQL`) is answered with D-4 S-DOC-08; since G4-fix-u that guard is checked before the
//! commit of `Session.start` (`feed::login_feed_d4_precheck` through `AuthEvents::precheck_authentication_log`), so
//! it is a 501 without a new session, without an Activity Log, and with `last_login` unchanged. Old code: the
//! session and `last_login` were committed before the D-4.
//!
//! The requests go through the full router (`POST /api/method/login` `user_limited`, fixture v2) as in production.
//! The configuration rows are committed (read over a detached connection) and then deleted; rows that the old code
//! may have committed (session, Activity Log, login columns of User) are restored at the end. Without
//! `KARAT_TEST_SITES` the tests are skipped.
//!
//! ```text
//! KARAT_TEST_SITES=$PWD/var/sites-karat_x cargo test -p karat-desk --test g4fixu_login_activity_log_db
//! ```

#![allow(clippy::unwrap_used, clippy::expect_used)]

use axum::body::{Body, to_bytes};
use axum::http::Request;
use karat_core::{Ctx, RequestHead, SystemClock, Value};
use karat_http::{AppConfig, AppState, Registry};
use std::path::PathBuf;
use std::sync::Arc;
use tower::ServiceExt;

const SITE: &str = "karat.localhost";
const USER: &str = "user_limited@example.com";
const NOTIF: &str = "g4fixu-notif-actlog";
const USER_TYPE: &str = "G4fixu Tipe Login";

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Router as in `karat serve` (without realtime), the pattern of `g4fixu_add_comment_db.rs`, with the Activity Log
/// `AuthEvents` bridge from `karat-doc`.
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

async fn login(router: &axum::Router) -> (u16, String) {
    let req = Request::builder()
        .method("POST")
        .uri("/api/method/login")
        .header("host", SITE)
        .header("content-type", "application/x-www-form-urlencoded")
        .header("accept", "application/json")
        .body(Body::from(
            "usr=user_limited%40example.com&pwd=Karat%23Test1",
        ))
        .unwrap();
    let res = router.clone().oneshot(req).await.unwrap();
    let status = res.status().as_u16();
    let bytes = to_bytes(res.into_body(), 16 << 20).await.unwrap();
    (status, String::from_utf8_lossy(&bytes).into_owned())
}

async fn new_ctx() -> Ctx {
    let sites = std::env::var("KARAT_TEST_SITES").unwrap();
    let sites = karat_db::Sites::new(PathBuf::from(sites));
    let site = sites.get(SITE).await.unwrap();
    let ss = karat_db::singles::get_detached(&site, "System Settings")
        .await
        .unwrap();
    let mut ctx = Ctx::new(
        site,
        RequestHead::for_test("POST", "/api/method/x", &[]),
        Arc::new(SystemClock),
        ss,
    );
    ctx.set_user("Administrator", Some("System User".into()));
    ctx
}

async fn exec(ctx: &mut Ctx, sql: &str, params: &[Value]) {
    karat_db::execute(&mut ctx.db, sql, params).await.unwrap();
}

async fn names(ctx: &mut Ctx, sql: &str) -> Vec<String> {
    ctx.db.rollback_and_chain().await.unwrap();
    karat_db::sql(&mut ctx.db, sql, &[Value::from(USER)])
        .await
        .unwrap()
        .into_iter()
        .filter_map(|r| r.values().next().map(|v| v.to_json().to_string()))
        .collect()
}

/// What a login can write: the session sid, the Activity Log name, and the login columns of User.
#[derive(Debug, PartialEq)]
struct Snapshot {
    sessions: Vec<String>,
    logs: Vec<String>,
    user_login: Vec<String>,
}

async fn snapshot(ctx: &mut Ctx) -> Snapshot {
    Snapshot {
        sessions: names(
            ctx,
            "SELECT `sid` FROM `tabSessions` WHERE `user` = ? ORDER BY `sid`",
        )
        .await,
        logs: names(
            ctx,
            "SELECT `name` FROM `tabActivity Log` WHERE `user` = ? ORDER BY `name`",
        )
        .await,
        user_login: names(
            ctx,
            "SELECT CONCAT_WS('|', CAST(`last_login` AS CHAR), `last_ip`, CAST(`last_active` AS CHAR)) \
             FROM `tabUser` WHERE `name` = ?",
        )
        .await,
    }
}

/// The S-DOC-08 guard configurations on Activity Log under test.
#[derive(Debug, Clone, Copy)]
enum Config {
    /// Notification on Activity Log (event New, System Notification).
    NotificationActivityLog,
    /// Non-standard User Type (a global `GUARD_SQL` source).
    UserType,
}

async fn set_config(config: Config, on: bool) {
    let mut c = new_ctx().await;
    exec(
        &mut c,
        "DELETE FROM `tabNotification` WHERE `name` = ?",
        &[Value::from(NOTIF)],
    )
    .await;
    exec(
        &mut c,
        "DELETE FROM `tabUser Type` WHERE `name` = ?",
        &[Value::from(USER_TYPE)],
    )
    .await;
    if on {
        match config {
            Config::NotificationActivityLog => {
                exec(
                    &mut c,
                    "INSERT INTO `tabNotification` (`name`, `enabled`, `channel`, `event`, `document_type`, \
                     `subject`) VALUES (?, 1, 'System Notification', 'New', 'Activity Log', 'g4fixu')",
                    &[Value::from(NOTIF)],
                )
                .await;
            }
            Config::UserType => {
                exec(
                    &mut c,
                    "INSERT INTO `tabUser Type` (`name`, `is_standard`) VALUES (?, 0)",
                    &[Value::from(USER_TYPE)],
                )
                .await;
            }
        }
    }
    c.db.commit_and_chain().await.unwrap();
}

/// Restore the rows written by the login (only happens with the old code or when the test fails).
async fn restore(before: &Snapshot) {
    let mut c = new_ctx().await;
    let after = snapshot(&mut c).await;
    for sid in after
        .sessions
        .iter()
        .filter(|s| !before.sessions.contains(s))
    {
        exec(
            &mut c,
            "DELETE FROM `tabSessions` WHERE `sid` = ?",
            &[Value::from(sid.trim_matches('"'))],
        )
        .await;
    }
    for name in after.logs.iter().filter(|n| !before.logs.contains(n)) {
        exec(
            &mut c,
            "DELETE FROM `tabActivity Log` WHERE `name` = ?",
            &[Value::from(name.trim_matches('"'))],
        )
        .await;
    }
    c.db.commit_and_chain().await.unwrap();
}

#[tokio::test]
async fn g4fixu_login_activity_log_guard_without_orphan_session() {
    if router().is_none() {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    }
    let mut c = new_ctx().await;
    let user_row = karat_db::sql(
        &mut c.db,
        "SELECT `last_login`, `last_ip`, `last_active` FROM `tabUser` WHERE `name` = ?",
        &[Value::from(USER)],
    )
    .await
    .unwrap();
    let user_row = user_row.into_iter().next().unwrap();
    let mut failures = Vec::new();
    for config in [Config::NotificationActivityLog, Config::UserType] {
        let before = snapshot(&mut c).await;
        set_config(config, true).await;
        // A new router per configuration: the L1 cache of the `GUARD_SQL` guard is read again over a detached
        // connection.
        let router = router().unwrap();
        let (status, body) = login(&router).await;
        set_config(config, false).await;
        let after = snapshot(&mut c).await;
        if status != 501 || !body.contains("saving Activity Log") {
            failures.push(format!(
                "{config:?}: status {status}, body {body}; expected 501 from the Activity Log guard"
            ));
        }
        if after != before {
            failures.push(format!(
                "{config:?}: writes were committed before D-4 (orphan session): before {before:?}, after {after:?}"
            ));
        }
        restore(&before).await;
    }
    // The login columns of User are restored to their initial values (the old code committed
    // `last_login`/`last_ip`/`last_active`).
    exec(
        &mut c,
        "UPDATE `tabUser` SET `last_login` = ?, `last_ip` = ?, `last_active` = ? WHERE `name` = ?",
        &[
            user_row.get("last_login").cloned().unwrap_or(Value::Null),
            user_row.get("last_ip").cloned().unwrap_or(Value::Null),
            user_row.get("last_active").cloned().unwrap_or(Value::Null),
            Value::from(USER),
        ],
    )
    .await;
    c.db.commit_and_chain().await.unwrap();
    assert!(failures.is_empty(), "{failures:#?}");
}
