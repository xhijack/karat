//! M6 S2 (K-M6-14, U11, DEV-62, FR-AUTH-1): an enabled DocType Event Server Script on Activity Log rejects login
//! and logout with 403 `ServerScriptNotEnabled`, like Frappe with `server_script_enabled` off (measured on the OE
//! 22 Dec 2026, `docs/m6/handoff-s02.md`): `auth.py:LoginManager.post_login` -> `make_session` ->
//! `run_trigger("on_session_creation")` -> `core/doctype/activity_log/feed.py:login_feed`, `LoginManager.fail`, and
//! `sessions.py:delete_session` -> `feed.py:logout_feed`.
//!
//! Intended difference (DEV-62 b, K-M5-75): Karat checks for the script before `Session.start` is committed. This test
//! makes sure that no `tabSessions` row, Activity Log, or `last_login` is left behind.
//!
//! The recovery that `karat doctor` prints (S8) is tested too: the script is disabled directly in the DB, then the
//! site cache is cleared from another process ([`karat_meta::cache::clear_site_cache`], the body of
//! `karat clear-cache`). Without the second step the running server keeps rejecting, because its script map is L1
//! without an age limit.
//!
//! ```text
//! KARAT_TEST_SITES=$PWD/var/sites-karat_x cargo test -p karat-desk --test m6s02_login_activity_log_db
//! ```
//!
//! Without `KARAT_TEST_SITES` the test is skipped. The script is committed (read over a detached connection) during
//! this test, so other logins to the same DB are rejected too: this binary holds only one test, and test binaries
//! run one after another. The script, sessions, Activity Log, and login columns of User are restored at the end,
//! also when the test fails.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use axum::body::Body;
use axum::http::Request;
use karat_core::{Ctx, RequestHead, SystemClock, Value};
use karat_http::{AppConfig, AppState, Registry};
use serde_json::Value as Json;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tower::ServiceExt;

const SITE: &str = "karat.localhost";
const USER: &str = "user_limited@example.com";
const SCRIPT: &str = "m6s02-login-actlog";

/// One Karat test process: its own `Sites`, L1, connections, and invalidation bus (the pattern of
/// `karat-http/tests/perm_two_appstate.rs`; registry as in `g4fixu_login_activity_log_db.rs`).
struct Proc {
    state: AppState,
    router: axum::Router,
}

fn start(sites: &Path) -> Proc {
    let var = |sub: &str| {
        sites
            .parent()
            .map_or_else(|| PathBuf::from("var").join(sub), |v| v.join(sub))
    };
    let config = AppConfig {
        sites: sites.to_owned(),
        apps: var("apps"),
        assets: var("assets").into(),
        db_max_connections: 4,
        ..AppConfig::default()
    };
    let mut reg = Registry::new();
    karat_sdk::register(&mut reg);
    karat_auth::register(&mut reg);
    karat_meta::register(&mut reg);
    karat_desk::register(&mut reg);
    reg.perm_bridge(Arc::new(karat_perm::Bridge));
    reg.auth_events(Arc::new(karat_doc::activity_log::ActivityLogEvents));
    karat_jobs::install(&mut reg, karat_jobs::JobsBackend::Inline, 1).unwrap();
    let state = AppState::new(config, reg).unwrap();
    let router = karat_http::app(state.clone(), vec![karat_desk::routes()]);
    Proc { state, router }
}

async fn admin_ctx(p: &Proc) -> Ctx {
    let site = p.state.sites.get(SITE).await.unwrap();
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

/// The answer to one request: status, `sid` from `Set-Cookie`, JSON body.
#[derive(Debug)]
struct Reply {
    status: u16,
    sid: Option<String>,
    body: Json,
}

async fn send(p: &Proc, method: &str, path: &str, sid: Option<&str>, form: &str) -> Reply {
    let mut req = Request::builder()
        .method(method)
        .uri(path)
        .header("host", SITE)
        .header("accept", "application/json");
    if let Some(sid) = sid {
        req = req.header("cookie", format!("sid={sid}"));
    }
    if method == "POST" {
        req = req.header("content-type", "application/x-www-form-urlencoded");
    }
    let req = req.body(Body::from(form.to_owned())).unwrap();
    let res = p.router.clone().oneshot(req).await.unwrap();
    let status = res.status().as_u16();
    let sid = res
        .headers()
        .get_all("set-cookie")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find_map(|c| c.strip_prefix("sid="))
        .and_then(|c| c.split(';').next())
        .map(str::to_owned);
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    Reply {
        status,
        sid,
        body: serde_json::from_slice(&bytes).unwrap_or(Json::Null),
    }
}

async fn login(p: &Proc, pwd: &str) -> Reply {
    let form = format!("usr=user_limited%40example.com&pwd={pwd}");
    send(p, "POST", "/api/method/login", None, &form).await
}

const TEST_PASSWORD: &str = "Karat%23Test1";

async fn logout(p: &Proc, sid: &str) -> Reply {
    send(p, "POST", "/api/method/logout", Some(sid), "").await
}

/// The user of session `sid` according to the server, None when that session is no longer valid.
async fn owner(p: &Proc, sid: &str) -> Option<String> {
    let path = "/api/method/frappe.auth.get_logged_user";
    let j = send(p, "GET", path, Some(sid), "").await;
    (j.status == 200)
        .then(|| j.body["message"].as_str().map(str::to_owned))
        .flatten()
}

async fn exec(ctx: &mut Ctx, sql: &str, params: &[Value]) {
    karat_db::execute(&mut ctx.db, sql, params).await.unwrap();
}

async fn table_column(ctx: &mut Ctx, sql: &str) -> Vec<String> {
    karat_db::sql(&mut ctx.db, sql, &[Value::from(USER)])
        .await
        .unwrap()
        .into_iter()
        .filter_map(|r| r.values().next().and_then(Value::as_str).map(str::to_owned))
        .collect()
}

/// Everything a login writes: sessions, Activity Log, and the login columns of User.
#[derive(Debug, PartialEq, Clone)]
struct Footprint {
    active_session: Vec<String>,
    log: Vec<String>,
    user: Vec<String>,
}

async fn footprint(ctx: &mut Ctx) -> Footprint {
    ctx.db.rollback_and_chain().await.unwrap();
    Footprint {
        active_session: table_column(
            ctx,
            "SELECT `sid` FROM `tabSessions` WHERE `user` = ? ORDER BY `sid`",
        )
        .await,
        log: table_column(
            ctx,
            "SELECT `name` FROM `tabActivity Log` WHERE `user` = ? ORDER BY `name`",
        )
        .await,
        user: table_column(
            ctx,
            "SELECT CONCAT_WS('|', IFNULL(CAST(`last_login` AS CHAR), '-'), IFNULL(`last_ip`, '-')) FROM `tabUser` \
             WHERE `name` = ?",
        )
        .await,
    }
}

/// Wait until the script map of process `p` contains (or no longer contains) the test script: invalidation messages
/// across processes are not instant. Checks the map, not a login, so that waiting writes no sessions.
async fn wait_for(p: &Proc, event: &str, present: bool) {
    let t0 = Instant::now();
    loop {
        let mut ctx = admin_ctx(p).await;
        let map = karat_perm::hooks::server_script_map(&mut ctx)
            .await
            .unwrap();
        if map.doc_event("Activity Log", event).is_empty() != present {
            return;
        }
        assert!(
            t0.elapsed() < Duration::from_secs(10),
            "the script map did not change within 10 seconds ({event}, present = {present})"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// 403 `ServerScriptNotEnabled`; `active_session` = the sid that may be sent again in `Set-Cookie` (a request with
/// a session sends its own sid again in every response, `sessions.py`/`auth.py:CookieManager.init_cookies`), None =
/// no new session.
fn assert_disabled(j: &Reply, active_session: Option<&str>, what: &str) {
    assert_eq!(j.status, 403, "{what}: {j:?}");
    assert_eq!(
        j.body["exc_type"], "ServerScriptNotEnabled",
        "{what}: {j:?}"
    );
    let sid = j.sid.as_deref().filter(|s| *s != "Guest");
    assert!(
        sid.is_none() || sid == active_session,
        "{what}: session cookie {j:?}"
    );
}

/// `server`: the process that serves HTTP; `another`: a second process that writes the DB and clears the cache (the
/// role of `karat clear-cache`).
async fn case(server: Arc<Proc>, another: Arc<Proc>) {
    let mut ctx = admin_ctx(&another).await;
    let initial = login(&server, TEST_PASSWORD).await;
    assert_eq!(initial.status, 200, "login without a script: {initial:?}");
    let active_session = initial.sid.unwrap();
    assert_eq!(owner(&server, &active_session).await.as_deref(), Some(USER));

    for event in ["Before Insert", "After Insert"] {
        exec(
            &mut ctx,
            "INSERT INTO `tabServer Script` (`name`, `creation`, `modified`, `owner`, `modified_by`, `script_type`, \
             `reference_doctype`, `doctype_event`, `disabled`, `script`) \
             VALUES (?, NOW(6), NOW(6), 'Administrator', 'Administrator', 'DocType Event', 'Activity Log', ?, 0, 'pass')",
            &[Value::from(SCRIPT), Value::from(event)],
        )
        .await;
        ctx.db.commit_and_chain().await.unwrap();
        karat_meta::cache::clear_site_cache(&mut ctx).await.unwrap();
        wait_for(&server, event, true).await;

        let before = footprint(&mut ctx).await;
        assert!(!before.active_session.is_empty());
        let correct_login = login(&server, TEST_PASSWORD).await;
        assert_disabled(&correct_login, None, &format!("{event}: correct password"));
        assert_eq!(
            footprint(&mut ctx).await,
            before,
            "{event}: a correct password writes"
        );

        let wrong = login(&server, "salah").await;
        assert_disabled(&wrong, None, &format!("{event}: wrong password"));
        assert_eq!(wrong.body["message"], "Invalid login credentials");
        assert_eq!(
            footprint(&mut ctx).await,
            before,
            "{event}: a wrong password writes"
        );

        let logout_reply = logout(&server, &active_session).await;
        assert_disabled(
            &logout_reply,
            Some(&active_session),
            &format!("{event}: logout"),
        );
        assert_eq!(owner(&server, &active_session).await.as_deref(), Some(USER));
        assert_eq!(footprint(&mut ctx).await, before, "{event}: logout writes");

        // Recovery: disable in the DB. The running server still uses the old map until the cache is cleared.
        exec(
            &mut ctx,
            "UPDATE `tabServer Script` SET `disabled` = 1 WHERE `name` = ?",
            &[Value::from(SCRIPT)],
        )
        .await;
        ctx.db.commit_and_chain().await.unwrap();
        assert_disabled(
            &login(&server, TEST_PASSWORD).await,
            None,
            &format!("{event}: disabled without clear-cache"),
        );
        karat_meta::cache::clear_site_cache(&mut ctx).await.unwrap();
        wait_for(&server, event, false).await;
        let recovery = login(&server, TEST_PASSWORD).await;
        assert_eq!(
            recovery.status, 200,
            "{event}: after clear-cache {recovery:?}"
        );
        let new = recovery.sid.unwrap();
        assert_eq!(owner(&server, &new).await.as_deref(), Some(USER));
        let logout_reply = logout(&server, &new).await;
        assert_eq!(
            logout_reply.status, 200,
            "{event}: logout after recovery {logout_reply:?}"
        );
        assert_ne!(owner(&server, &new).await.as_deref(), Some(USER));

        exec(
            &mut ctx,
            "DELETE FROM `tabServer Script` WHERE `name` = ?",
            &[Value::from(SCRIPT)],
        )
        .await;
        ctx.db.commit_and_chain().await.unwrap();
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn login_and_logout_with_activity_log_script() {
    let Some(sites) = std::env::var("KARAT_TEST_SITES").ok().map(PathBuf::from) else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let server = Arc::new(start(&sites));
    let another = Arc::new(start(&sites));
    let mut ctx = admin_ctx(&another).await;
    // Leftovers of a run that was killed.
    exec(
        &mut ctx,
        "DELETE FROM `tabServer Script` WHERE `name` = ?",
        &[Value::from(SCRIPT)],
    )
    .await;
    ctx.db.commit_and_chain().await.unwrap();
    let initial = footprint(&mut ctx).await;
    let user = karat_db::sql(
        &mut ctx.db,
        "SELECT `last_login`, `last_ip`, `last_active` FROM `tabUser` WHERE `name` = ?",
        &[Value::from(USER)],
    )
    .await
    .unwrap()
    .remove(0);

    // A separate task, so that the cleanup also runs when an assertion fails.
    let outcome = tokio::spawn(case(server.clone(), another.clone())).await;

    let ending = footprint(&mut ctx).await;
    exec(
        &mut ctx,
        "DELETE FROM `tabServer Script` WHERE `name` = ?",
        &[Value::from(SCRIPT)],
    )
    .await;
    for sid in ending
        .active_session
        .iter()
        .filter(|s| !initial.active_session.contains(s))
    {
        exec(
            &mut ctx,
            "DELETE FROM `tabSessions` WHERE `sid` = ?",
            &[Value::from(sid.as_str())],
        )
        .await;
    }
    for log in ending.log.iter().filter(|n| !initial.log.contains(n)) {
        exec(
            &mut ctx,
            "DELETE FROM `tabActivity Log` WHERE `name` = ?",
            &[Value::from(log.as_str())],
        )
        .await;
    }
    let value = |f: &str| user.get(f).cloned().unwrap_or(Value::Null);
    exec(
        &mut ctx,
        "UPDATE `tabUser` SET `last_login` = ?, `last_ip` = ?, `last_active` = ? WHERE `name` = ?",
        &[
            value("last_login"),
            value("last_ip"),
            value("last_active"),
            Value::from(USER),
        ],
    )
    .await;
    ctx.db.commit_and_chain().await.unwrap();
    karat_meta::cache::clear_site_cache(&mut ctx).await.unwrap();
    if let Err(e) = outcome {
        std::panic::resume_unwind(e.into_panic());
    }
}
