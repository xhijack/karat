//! A login over HTTP while another request commits a write to the same `tabUser` row after the login snapshot is open:
//! answered with 200 and the `tabSessions` row is saved (DEV-92). Upstream v16.63.1 can answer 500 on this path (1305
//! `SAVEPOINT ... does not exist`, `sessions.py:update_user_metadata`).
//!
//! Needs a private DB made from the snapshot, like `auth_db.rs`:
//!
//! ```text
//! KARAT_TEST_SITES=$PWD/var/sites-s17 cargo test -p karat-auth --test m6s17_login_conflict_db
//! ```
//!
//! The session row and the User columns are restored at the end of the test; the login's Activity Log row stays.
//! Without `KARAT_TEST_SITES` the test is skipped.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use axum::body::{Body, to_bytes};
use axum::http::Request;
use karat_core::{BoxFuture, Ctx, FrappeError, FrappeResult, Site, SystemClock, Tx, Value};
use karat_doc::activity_log::ActivityLogEvents;
use karat_http::{AppConfig, AppState, AuthEvents, AuthLog, Registry, WebMatch};
use serde_json::json;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use tower::ServiceExt;

const SITE: &str = "karat.localhost";
const USER: &str = "user_perm@example.com";
const RESET_USER: &str = "UPDATE `tabUser` SET `last_active` = NULL, `last_login` = NULL, `last_ip` = NULL WHERE `name` = ?";

/// A real Activity Log; its precheck, which runs in the login transaction right before `Session.start`, also
/// commits one write of another request to the user row.
#[derive(Default)]
struct LoseUserRow {
    calls: AtomicUsize,
}

impl AuthEvents for LoseUserRow {
    fn add_authentication_log<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        log: AuthLog<'a>,
    ) -> BoxFuture<'a, FrappeResult<()>> {
        ActivityLogEvents.add_authentication_log(ctx, log)
    }

    fn precheck_authentication_log<'a>(
        &'a self,
        ctx: &'a mut Ctx,
    ) -> BoxFuture<'a, FrappeResult<()>> {
        Box::pin(async move {
            ActivityLogEvents.precheck_authentication_log(ctx).await?;
            // The login snapshot is certainly open before that write.
            karat_db::sql(&mut ctx.db, "SELECT COUNT(*) AS n FROM `tabUser`", &[]).await?;
            outside(
                &ctx.site,
                "UPDATE `tabUser` SET `last_active` = NOW(6) WHERE `name` = ?",
                &[Value::from(USER)],
            )
            .await;
            self.calls.fetch_add(1, Ordering::SeqCst);
            Ok(())
        })
    }
}

/// Website renderer of the tests (`WebMatch::Any` is required).
fn web_any<'a>(ctx: &'a mut Ctx) -> BoxFuture<'a, Result<axum::response::Response, FrappeError>> {
    Box::pin(async move { Err(ctx.not_implemented("test web page")) })
}

/// One statement in another transaction, committed at once.
async fn outside(site: &Site, sql: &str, params: &[Value]) {
    let mut tx = Tx::new(site.pool.clone());
    karat_db::execute(&mut tx, sql, params).await.unwrap();
    tx.commit_and_chain().await.unwrap();
}

/// The first column of the first committed row; `Null` if there is no row.
async fn committed(site: &Site, sql: &str, params: &[Value]) -> Value {
    let mut tx = Tx::new(site.pool.clone());
    let rows = karat_db::sql(&mut tx, sql, params).await.unwrap();
    tx.rollback_and_chain().await.unwrap();
    rows.first()
        .and_then(|r| r.values().next().cloned())
        .unwrap_or(Value::Null)
}

#[tokio::test]
async fn login_200_and_session_stored_despite_user_row_conflict() {
    let Ok(sites) = std::env::var("KARAT_TEST_SITES").map(PathBuf::from) else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let site = karat_db::Sites::new(sites.clone()).get(SITE).await.unwrap();
    let user = [Value::from(USER)];
    outside(&site, RESET_USER, &user).await;

    let events = Arc::new(LoseUserRow::default());
    let mut reg = Registry::new();
    karat_auth::register(&mut reg);
    reg.auth_events(events.clone());
    reg.web(WebMatch::Any, web_any);
    let config = AppConfig {
        sites,
        ..AppConfig::default()
    };
    let state = AppState::with_clock(config, reg, Arc::new(SystemClock)).unwrap();
    let request = Request::builder()
        .method("POST")
        .uri("/api/method/login")
        .header("host", SITE)
        .header("content-type", "application/json")
        .body(Body::from(
            json!({"usr": USER, "pwd": "Karat#Test1"}).to_string(),
        ))
        .unwrap();
    let res = karat_http::app(state, Vec::new())
        .oneshot(request)
        .await
        .unwrap();
    let status = res.status().as_u16();
    let sid = res
        .headers()
        .get_all("set-cookie")
        .iter()
        .find_map(|c| c.to_str().unwrap().strip_prefix("sid=")?.split(';').next())
        .map(str::to_owned);
    let body = to_bytes(res.into_body(), 1 << 20).await.unwrap();
    assert_eq!(status, 200, "{}", String::from_utf8_lossy(&body));
    assert_eq!(events.calls.load(Ordering::SeqCst), 1);
    assert!(karat_http::tasks::drain(Duration::from_secs(10)).await);

    let hash = karat_auth::session::hash_sid(&sid.expect("cookie sid"));
    let sid = [Value::from(hash.as_str())];
    assert_eq!(
        committed(
            &site,
            "SELECT `user` FROM `tabSessions` WHERE `sid` = ?",
            &sid
        )
        .await,
        Value::from(USER),
        "the session row is missing"
    );
    assert_ne!(
        committed(
            &site,
            "SELECT `last_login` FROM `tabUser` WHERE `name` = ?",
            &user
        )
        .await,
        Value::Null
    );

    karat_auth::session::cache_del(&site, &hash).await.unwrap();
    outside(&site, "DELETE FROM `tabSessions` WHERE `sid` = ?", &sid).await;
    outside(&site, RESET_USER, &user).await;
}
