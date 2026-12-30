//! Login, sessions, CSRF, and logout against a real DB (FR-AUTH-1, FR-AUTH-2). Reference behaviour: docs/m1/auth.md
//! (oracle transcripts T1-T36).
//!
//! Needs a private DB made from the snapshot, not `karat_dev`:
//!
//! ```text
//! KARAT_DB=karat_s2 KARAT_SITES_DIR=var/sites-s2 scripts/karat-env.sh
//! KARAT_TEST_SITES=$PWD/var/sites-s2 cargo test -p karat-auth --test auth_db
//! ```
//!
//! Without `KARAT_TEST_SITES` these tests are skipped. They add `tabSessions` and `tabActivity Log` rows, one temporary
//! disabled User (`karat-auth-disabled@example.com`, deleted again), and temporarily fill (then restore) `home_page` of
//! the Roles `Accounts User`/`KT User`, `restrict_ip`/`default_workspace` of User, and System Settings
//! `deny_multiple_sessions`/`bypass_restrict_ip_check_if_2fa_enabled`. The M2 tests (FR-AUTH-1..5, docs/m2/auth.md 7.7)
//! use Karat's Redis from `redis_cache` of the site config (hash `<db>|session`) and the `AuthEvents` bridge of
//! `karat-doc` (Activity Log), like the composition of `karat serve`. `user_website` is used by the argon2 rehash test:
//! its final hash is pbkdf2 for the same password.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use axum::body::{Body, to_bytes};
use axum::http::Request;
use karat_core::clock::{Clock, FixedClock};
use karat_core::{BoxFuture, Ctx, FrappeError, SystemClock, Value};
use karat_http::{AppConfig, AppState, Registry, WebMatch};
use serde_json::{Value as Json, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tower::ServiceExt;

const SITE: &str = "karat.localhost";

/// Parallel Administrator logins can fail with 500 upstream (MariaDB `innodb_snapshot_isolation` 1020 in
/// `update_user_metadata`, gaps J1); not in Karat since DEV-92. These tests stay serial: they share their data.
static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

const FORM: &str = "application/x-www-form-urlencoded; charset=UTF-8";

/// Stand-in for `/desk` in the tests: `sessions.get_csrf_token()` and then the token in the body.
/// Website renderer of the tests (`WebMatch::Any` is required, `RegistryError::MissingWebRenderer`): web pages are D-4.
fn web_any<'a>(ctx: &'a mut Ctx) -> BoxFuture<'a, Result<axum::response::Response, FrappeError>> {
    Box::pin(async move { Err(ctx.not_implemented("test web page")) })
}

fn desk_token<'a>(
    ctx: &'a mut Ctx,
) -> BoxFuture<'a, Result<axum::response::Response, FrappeError>> {
    Box::pin(async move {
        let token = karat_auth::get_or_create_csrf_token(ctx).await?;
        Ok(axum::response::Response::new(Body::from(format!(
            "frappe.csrf_token = \"{token}\";"
        ))))
    })
}

struct Env {
    state: AppState,
    router: axum::Router,
    clock: Arc<FixedClock>,
}

fn sites_path() -> Option<PathBuf> {
    std::env::var("KARAT_TEST_SITES").ok().map(PathBuf::from)
}

async fn env_with(sites: PathBuf, clock: Arc<FixedClock>) -> Env {
    let mut reg = Registry::new();
    karat_auth::register(&mut reg);
    reg.auth_events(Arc::new(karat_doc::activity_log::ActivityLogEvents));
    reg.web(WebMatch::Exact("/desk-token".into()), desk_token);
    reg.web(WebMatch::Any, web_any);
    let config = AppConfig {
        sites,
        ..AppConfig::default()
    };
    let state = AppState::with_clock(config, reg, clock.clone()).unwrap();
    let router = karat_http::app(state.clone(), Vec::new());
    Env {
        state,
        router,
        clock,
    }
}

async fn env() -> Option<(Env, tokio::sync::MutexGuard<'static, ()>)> {
    let sites = sites_path()?;
    let guard = SERIAL.lock().await;
    let clock = Arc::new(FixedClock::new(SystemClock.now_utc()));
    Some((env_with(sites, clock).await, guard))
}

struct Res {
    status: u16,
    cookies: Vec<String>,
    headers: axum::http::HeaderMap,
    body: String,
}

impl Res {
    fn json(&self) -> Json {
        serde_json::from_str(&self.body).unwrap()
    }
    /// The `sid` cookie value that is set (not a deletion).
    fn sid(&self) -> Option<String> {
        self.cookies.iter().find_map(|c| {
            c.strip_prefix("sid=")
                .and_then(|r| r.split(';').next())
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
        })
    }
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).and_then(|v| v.to_str().ok())
    }
}

async fn send(env: &Env, req: Request<Body>) -> Res {
    let res = env.router.clone().oneshot(req).await.unwrap();
    let status = res.status().as_u16();
    let headers = res.headers().clone();
    let cookies = headers
        .get_all("set-cookie")
        .iter()
        .map(|v| v.to_str().unwrap().to_owned())
        .collect();
    let body = to_bytes(res.into_body(), 1 << 20).await.unwrap();
    Res {
        status,
        cookies,
        headers,
        body: String::from_utf8(body.to_vec()).unwrap(),
    }
}

fn req(method: &str, uri: &str) -> axum::http::request::Builder {
    Request::builder()
        .method(method)
        .uri(uri)
        .header("host", SITE)
}

/// A login after the `Session.update` of the previous request is done. That write runs after the response is sent. Only
/// upstream answers a conflict with it on the `tabUser` row with 500 (1305) (docs/m1/auth.md, parallel logins that get
/// a 500 on the oracle; DEV-92). `drain` is still needed: that write also fills `tabSessions.lastupdate`, the column
/// that decides which session a login with `deny_multiple_sessions` deletes, and a conflict on that `DELETE` is outside
/// DEV-92.
async fn login(env: &Env, usr: &str, pwd: &str) -> Res {
    assert!(karat_http::tasks::drain(Duration::from_secs(10)).await);
    send(
        env,
        req("POST", "/api/method/login")
            .header("content-type", "application/json")
            .body(Body::from(json!({"usr": usr, "pwd": pwd}).to_string()))
            .unwrap(),
    )
    .await
}

/// The full cookies of an Administrator session, as a browser has them after login.
fn admin_cookies(sid: &str) -> String {
    format!(
        "sid={sid}; system_user=yes; full_name=Administrator; user_id=Administrator; user_lang=en"
    )
}

fn sid_hash(sid: &str) -> String {
    karat_auth::session::hash_sid(sid)
}

async fn session_row(env: &Env, sid: &str) -> Option<(Json, Value)> {
    let site = env.state.sites.get(SITE).await.unwrap();
    let mut conn = site.pool.acquire().await.unwrap();
    let rows = karat_db::sql_conn(
        &mut conn,
        "select `sessiondata`, `lastupdate`, `status`, `user` from `tabSessions` where `sid` = ?",
        &[Value::from(sid_hash(sid).as_str())],
    )
    .await
    .unwrap();
    let row = rows.into_iter().next()?;
    assert_eq!(row["status"], Value::from("Active"));
    let data = match &row["sessiondata"] {
        Value::Str(s) => serde_json::from_str(s).unwrap(),
        other => panic!("sessiondata {other:?}"),
    };
    Some((data, row["lastupdate"].clone()))
}

/// Waits until the `Session.update` write after the response (a future spawned by the pipeline) is done: as upstream
/// (`sessions.py:Session.update`), the Redis field is only written after the DB commit.
async fn wait_lastupdate_change(env: &Env, sid: &str, before: &Value) -> Option<Value> {
    for _ in 0..50 {
        if let Some((_, lu)) = session_row(env, sid).await
            && &lu != before
        {
            assert!(karat_http::tasks::drain(Duration::from_secs(10)).await);
            return Some(lu);
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    None
}

#[tokio::test]
async fn login_resume_logout() {
    let Some((env, _serial)) = env().await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    // T5: JSON login without cookies.
    let res = login(&env, "Administrator", "admin").await;
    assert_eq!(res.status, 200, "{}", res.body);
    assert_eq!(
        res.body,
        r#"{"message":"Logged In","home_page":"desk","full_name":"Administrator"}"#
    );
    assert_eq!(res.header("content-type"), Some("application/json"));
    let sid = res.sid().unwrap();
    assert_eq!(sid.len(), 56);
    assert!(sid.bytes().all(|b| b.is_ascii_hexdigit()));
    let names: Vec<&str> = res
        .cookies
        .iter()
        .map(|c| c.split('=').next().unwrap())
        .collect();
    assert_eq!(
        names,
        ["sid", "system_user", "full_name", "user_id", "user_lang"]
    );
    assert!(res.cookies[0].ends_with("; Max-Age=612000; HttpOnly; Path=/; SameSite=Lax"));
    assert_eq!(res.cookies[1], "system_user=yes; Path=/; SameSite=Lax");
    assert_eq!(res.cookies[4], "user_lang=en; Path=/; SameSite=Lax");

    // tabSessions: sha256(sid), sessiondata sorted and compact, full_name null.
    let (data, _) = session_row(&env, &sid).await.unwrap();
    let keys: Vec<&str> = data
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(
        keys,
        [
            "creation",
            "full_name",
            "last_updated",
            "session_expiry",
            "session_ip",
            "user",
            "user_agent",
            "user_type"
        ]
    );
    assert_eq!(data["full_name"], Json::Null);
    assert_eq!(data["session_expiry"], "170:00:00");
    assert_eq!(data["user_type"], "System User");

    // Resume with the full cookies: only sid is sent again (dedup).
    let res = send(
        &env,
        req("GET", "/api/method/frappe.auth.get_logged_user")
            .header("cookie", admin_cookies(&sid))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(res.body, r#"{"message":"Administrator"}"#);
    assert_eq!(res.cookies.len(), 1);
    assert_eq!(res.sid().as_deref(), Some(sid.as_str()));

    // T23: logout. Set (sid=Guest, system_user, full_name, user_id), then six cookies are deleted.
    let res = send(
        &env,
        req("POST", "/api/method/logout")
            .header("cookie", admin_cookies(&sid))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(res.status, 200, "{}", res.body);
    assert_eq!(
        res.body,
        r#"{"message":"No App","home_page":"/login","full_name":"Guest"}"#
    );
    assert_eq!(res.cookies.len(), 10, "{:?}", res.cookies);
    assert!(res.cookies[0].starts_with("sid=Guest; Expires="));
    assert_eq!(res.cookies[1], "system_user=no; Path=/; SameSite=Lax");
    assert_eq!(res.cookies[2], "full_name=Guest; Path=/; SameSite=Lax");
    assert_eq!(res.cookies[3], "user_id=Guest; Path=/; SameSite=Lax");
    assert!(
        res.cookies[4..]
            .iter()
            .all(|c| c.contains("=; Expires=") && c.ends_with("; Path=/"))
    );
    assert!(session_row(&env, &sid).await.is_none());

    // T18: the old sid is no longer known: 401 SessionExpired, Guest cookies, then six deletions.
    let res = send(
        &env,
        req("GET", "/api/method/frappe.auth.get_logged_user")
            .header("cookie", admin_cookies(&sid))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(res.status, 401);
    assert_eq!(
        res.body,
        r#"{"session_expired":1,"exc_type":"SessionExpired"}"#
    );
    assert_eq!(res.cookies.len(), 10);
}

#[tokio::test]
async fn login_form_cmd_with_guest_cookie() {
    let Some((env, _serial)) = env().await else {
        return;
    };
    // T8: form `cmd=login` with Guest cookies and the CSRF token "None"; user_lang is not sent (dedup).
    let res = send(
        &env,
        req("POST", "/api/method/login")
            .header("content-type", FORM)
            .header("x-frappe-csrf-token", "None")
            .header(
                "cookie",
                "sid=Guest; system_user=no; full_name=Guest; user_id=Guest; user_lang=en",
            )
            .body(Body::from("cmd=login&usr=Administrator&pwd=admin"))
            .unwrap(),
    )
    .await;
    assert_eq!(res.status, 200, "{}", res.body);
    assert_eq!(res.cookies.len(), 4, "{:?}", res.cookies);
    assert!(res.cookies.iter().all(|c| !c.starts_with("user_lang")));
}

#[tokio::test]
async fn failed_login() {
    let Some((env, _serial)) = env().await else {
        return;
    };
    let cases = [
        (
            json!({"usr": "user_limited@example.com", "pwd": "salah"}),
            r#"{"message":"Invalid login credentials","exc_type":"AuthenticationError"}"#,
        ),
        (
            json!({"usr": "tidak-ada@example.com", "pwd": "x"}),
            r#"{"message":"Invalid login credentials","exc_type":"AuthenticationError"}"#,
        ),
        (
            json!({"usr": "admin@example.com", "pwd": "admin"}),
            r#"{"message":"Invalid login credentials","exc_type":"AuthenticationError"}"#,
        ),
        (
            json!({"usr": "Administrator", "pwd": ""}),
            r#"{"message":"Incomplete login details","exc_type":"AuthenticationError"}"#,
        ),
        (
            json!({"usr": "Administrator", "pwd": "é".repeat(513)}),
            r#"{"message":"Password size exceeded the maximum allowed size","exc_type":"AuthenticationError"}"#,
        ),
    ];
    for (body, want) in cases {
        let res = send(
            &env,
            req("POST", "/api/method/login")
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await;
        assert_eq!(res.status, 401, "{body}");
        assert_eq!(res.body, want, "{body}");
        assert!(res.cookies.is_empty(), "{body}: {:?}", res.cookies);
        assert!(
            res.header("www-authenticate")
                .is_some_and(|v| v.contains("/.well-known/oauth-protected-resource")),
            "{body}"
        );
    }
    // Lowercase and spaces: find_by_credentials strips and lowercases.
    let res = login(&env, " administrator ", "admin").await;
    assert_eq!(res.status, 200, "{}", res.body);
    assert!(
        res.cookies
            .contains(&"user_id=Administrator; Path=/; SameSite=Lax".to_owned())
    );
    // A password that is not a string: passlib rejects it (TypeError 500), as upstream.
    let res = send(
        &env,
        req("POST", "/api/method/login")
            .header("content-type", "application/json")
            .body(Body::from(r#"{"usr":"Administrator","pwd":["a"]}"#))
            .unwrap(),
    )
    .await;
    assert_eq!(res.status, 500);
    assert_eq!(res.json()["exc_type"], "TypeError");
}

#[tokio::test]
async fn disabled_user_rejected() {
    let Some((env, _serial)) = env().await else {
        return;
    };
    let site = env.state.sites.get(SITE).await.unwrap();
    let mut conn = site.pool.acquire().await.unwrap();
    let name = "karat-auth-disabled@example.com";
    for sql in [
        "delete from `tabUser` where `name` = ?",
        "delete from `__Auth` where `doctype` = 'User' and `name` = ?",
    ] {
        karat_db::execute_conn(&mut conn, sql, &[Value::from(name)])
            .await
            .unwrap();
    }
    karat_db::execute_conn(
        &mut conn,
        "insert into `tabUser` (`name`, `email`, `first_name`, `enabled`, `user_type`, `creation`, `modified`) \
         values (?, ?, 'Nonaktif', 0, 'System User', now(6), now(6))",
        &[Value::from(name), Value::from(name)],
    )
    .await
    .unwrap();
    // The same hash as user_limited (password `Karat#Test1`).
    karat_db::execute_conn(
        &mut conn,
        "insert into `__Auth` (`doctype`, `name`, `fieldname`, `password`, `encrypted`) \
         select 'User', ?, 'password', `password`, 0 from `__Auth` \
         where `doctype` = 'User' and `name` = 'user_limited@example.com' and `fieldname` = 'password'",
        &[Value::from(name)],
    )
    .await
    .unwrap();
    let res = login(&env, name, "Karat#Test1").await;
    let wrong = login(&env, name, "salah").await;
    for sql in [
        "delete from `tabUser` where `name` = ?",
        "delete from `__Auth` where `doctype` = 'User' and `name` = ?",
    ] {
        karat_db::execute_conn(&mut conn, sql, &[Value::from(name)])
            .await
            .unwrap();
    }
    assert_eq!(res.status, 401);
    assert_eq!(
        res.body,
        r#"{"message":"User disabled or missing","exc_type":"AuthenticationError"}"#
    );
    // The wrong password is checked first.
    assert_eq!(
        wrong.body,
        r#"{"message":"Invalid login credentials","exc_type":"AuthenticationError"}"#
    );
}

#[tokio::test]
async fn csrf_after_token_created() {
    let Some((env, _serial)) = env().await else {
        return;
    };
    let sid = login(&env, "Administrator", "admin").await.sid().unwrap();
    let call = |method: &'static str, token: Option<String>, form: Option<String>| {
        let mut b = req(method, "/api/method/frappe.auth.get_logged_user")
            .header("cookie", admin_cookies(&sid))
            .header("accept", "application/json");
        if let Some(t) = token {
            b = b.header("x-frappe-csrf-token", t);
        }
        match form {
            Some(f) => b.header("content-type", FORM).body(Body::from(f)).unwrap(),
            None => b.body(Body::empty()).unwrap(),
        }
    };
    // T9: there is no token in the session yet.
    assert_eq!(send(&env, call("POST", None, None)).await.status, 200);

    // The token creation (GET) is written to the DB although the GET is rolled back at the end of the request
    // (commit_and_chain).
    let res = send(
        &env,
        req("GET", "/desk-token")
            .header("cookie", admin_cookies(&sid))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(res.status, 200, "{}", res.body);
    let token = res.body.split('"').nth(1).unwrap().to_owned();
    assert_eq!(token.len(), 56);
    let (data, _) = session_row(&env, &sid).await.unwrap();
    assert_eq!(data["csrf_token"], token.as_str());
    assert_eq!(data["lang"], "en");
    // The token is stable.
    let again = send(
        &env,
        req("GET", "/desk-token")
            .header("cookie", admin_cookies(&sid))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert!(again.body.contains(&token));

    // T11, T12, T16, T17, T31: rejected with 400 without a traceback; the sid cookie is still sent.
    for (method, t) in [
        ("POST", None),
        ("POST", Some("deadbeef".to_owned())),
        ("PUT", None),
        ("DELETE", None),
        ("PATCH", None),
    ] {
        let res = send(&env, call(method, t.clone(), None)).await;
        assert_eq!(res.status, 400, "{method} {t:?}");
        let body = res.json();
        assert_eq!(body["exc_type"], "CSRFTokenError");
        assert!(body.get("exception").is_none());
        let msgs: Vec<String> =
            serde_json::from_str(body["_server_messages"].as_str().unwrap()).unwrap();
        let msg: Json = serde_json::from_str(&msgs[0]).unwrap();
        assert_eq!(msg["message"], "Invalid Request");
        assert_eq!(res.sid().as_deref(), Some(sid.as_str()));
    }
    // T13, T14, T15, T30: correct header, form csrf_token, GET and QUERY.
    assert_eq!(
        send(&env, call("POST", Some(token.clone()), None))
            .await
            .body,
        r#"{"message":"Administrator"}"#
    );
    assert_eq!(
        send(
            &env,
            call("POST", None, Some(format!("csrf_token={token}")))
        )
        .await
        .status,
        200
    );
    assert_eq!(send(&env, call("GET", None, None)).await.status, 200);
    assert_eq!(send(&env, call("QUERY", None, None)).await.status, 200);
    // Empty header: the token from the form is used.
    assert_eq!(
        send(
            &env,
            call(
                "POST",
                Some(String::new()),
                Some(format!("csrf_token={token}"))
            )
        )
        .await
        .status,
        200
    );
    // A second login uses a new session, so the token "None" is not checked (auth §6.2).
    let res = send(
        &env,
        req("POST", "/api/method/login")
            .header("cookie", admin_cookies(&sid))
            .header("content-type", FORM)
            .header("x-frappe-csrf-token", "None")
            .body(Body::from("cmd=login&usr=Administrator&pwd=admin"))
            .unwrap(),
    )
    .await;
    assert_eq!(res.status, 200, "{}", res.body);
    assert_ne!(res.sid().unwrap(), sid);
}

#[tokio::test]
async fn session_update_and_expiry() {
    let Some((env, _serial)) = env().await else {
        return;
    };
    let sid = login(&env, "Administrator", "admin").await.sid().unwrap();
    let (_, lu0) = session_row(&env, &sid).await.unwrap();
    let get = || {
        req("GET", "/api/method/frappe.auth.get_logged_user")
            .header("cookie", admin_cookies(&sid))
            .body(Body::empty())
            .unwrap()
    };
    // 300 seconds: below the threshold min(612000/2, 600), no write.
    env.clock.advance(time::Duration::seconds(300));
    assert_eq!(send(&env, get()).await.status, 200);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(session_row(&env, &sid).await.unwrap().1, lu0);
    // 601 seconds since login: Session.update after the response writes lastupdate and lang.
    env.clock.advance(time::Duration::seconds(301));
    assert_eq!(send(&env, get()).await.status, 200);
    let lu1 = wait_lastupdate_change(&env, &sid, &lu0).await.unwrap();
    let (data, _) = session_row(&env, &sid).await.unwrap();
    assert_eq!(data["lang"], "en");
    assert_eq!(
        Json::String(data["last_updated"].as_str().unwrap().to_owned()),
        lu1.to_json()
    );

    // Past session_expiry (612000 seconds) since last_updated: the cache branch deletes the session.
    env.clock.advance(time::Duration::seconds(612_001));
    let res = send(
        &env,
        req("GET", "/api/method/ping")
            .header("cookie", admin_cookies(&sid))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(res.status, 200);
    assert_eq!(res.body, r#"{"session_expired":1,"message":"pong"}"#);
    assert_eq!(res.cookies.len(), 10, "{:?}", res.cookies);
    assert!(session_row(&env, &sid).await.is_none());
}

/// Full CI `20261227T111441Z` (`write/print/settings`): two `Session.update`s after the response interleaved, so
/// `lastupdate` and `last_active` came from different requests. Upstream writes both in one transaction.
#[tokio::test]
async fn update_after_response_in_one_transaction() {
    let Some((env, _serial)) = env().await else {
        return;
    };
    let sid = login(&env, "Administrator", "admin").await.sid().unwrap();
    let (_, lu0) = session_row(&env, &sid).await.unwrap();
    env.clock.advance(time::Duration::seconds(601));

    // Another transaction holds the User row, so `Session.update` waits in its second statement.
    let site = env.state.sites.get(SITE).await.unwrap();
    let mut another = karat_core::Tx::new(site.pool.clone());
    karat_db::sql(
        &mut another,
        "select `name` from `tabUser` where `name` = 'Administrator' for update",
        &[],
    )
    .await
    .unwrap();
    let res = send(
        &env,
        req("GET", "/api/method/frappe.auth.get_logged_user")
            .header("cookie", admin_cookies(&sid))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(res.status, 200);
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(session_row(&env, &sid).await.unwrap().1, lu0);

    another.rollback_and_chain().await.unwrap();
    let lu1 = wait_lastupdate_change(&env, &sid, &lu0).await.unwrap();
    let user = db_rows(
        &env,
        "select `last_active` from `tabUser` where `name` = ?",
        &[Value::from("Administrator")],
    )
    .await;
    assert_eq!(user[0]["last_active"], lu1);
}

#[tokio::test]
async fn resume_from_db_after_restart() {
    let Some((env, _serial)) = env().await else {
        return;
    };
    let sid = login(&env, "Administrator", "admin").await.sid().unwrap();
    let (_, lu0) = session_row(&env, &sid).await.unwrap();
    // A new process, the same DB, the Redis hash field `session` is gone (e.g. Redis was emptied): cache miss -> DB.
    env.clock.advance(time::Duration::seconds(1));
    let fresh = env_with(sites_path().unwrap(), env.clock.clone()).await;
    let site = fresh.state.sites.get(SITE).await.unwrap();
    karat_auth::session::cache_del(&site, &sid_hash(&sid))
        .await
        .unwrap();
    let res = send(
        &fresh,
        req("GET", "/api/method/frappe.auth.get_logged_user")
            .header("cookie", admin_cookies(&sid))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(res.body, r#"{"message":"Administrator"}"#);
    // _update_in_cache: a write even below the threshold, then the Redis field is filled again.
    assert!(wait_lastupdate_change(&fresh, &sid, &lu0).await.is_some());
    assert!(
        karat_auth::session::cache_get(&site, &sid_hash(&sid))
            .await
            .unwrap()
            .is_some()
    );

    // A session whose lastupdate is past the System Settings threshold is not loaded from the DB.
    let stale = env_with(sites_path().unwrap(), env.clock.clone()).await;
    env.clock.advance(time::Duration::seconds(612_001));
    let res = send(
        &stale,
        req("GET", "/api/method/frappe.auth.get_logged_user")
            .header("cookie", admin_cookies(&sid))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(res.status, 401);
    assert!(session_row(&stale, &sid).await.is_none());
}

#[tokio::test]
async fn sid_from_parameter_and_guest() {
    let Some((env, _serial)) = env().await else {
        return;
    };
    let sid = login(&env, "Administrator", "admin").await.sid().unwrap();
    // form_dict.sid beats the cookie and is removed from form_dict.
    let res = send(
        &env,
        req(
            "GET",
            &format!("/api/method/frappe.auth.get_logged_user?sid={sid}"),
        )
        .header("cookie", "sid=Guest; user_lang=en")
        .body(Body::empty())
        .unwrap(),
    )
    .await;
    assert_eq!(res.body, r#"{"message":"Administrator"}"#);
    // T21: a plain Guest on a non-guest method: 403, not SessionExpired.
    let res = send(
        &env,
        req("GET", "/api/method/frappe.auth.get_logged_user")
            .header("cookie", "sid=Guest")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(res.status, 403);
    assert_eq!(res.json()["exc_type"], "PermissionError");
    // T33: OPTIONS without a session and without cookies.
    let res = send(
        &env,
        req("OPTIONS", "/api/method/ping")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(res.status, 200);
    assert!(res.cookies.is_empty());
    // A two-part Authorization with a key that does not exist: 401 AuthenticationError without a message
    // (auth.py:validate_auth).
    let res = send(
        &env,
        req("GET", "/api/method/ping")
            .header("authorization", "token abc:def")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(res.status, 401);
    assert_eq!(res.body, r#"{"exc_type":"AuthenticationError"}"#);
    // A single part is ignored, as upstream.
    let res = send(
        &env,
        req("GET", "/api/method/ping")
            .header("authorization", "garbage")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(res.body, r#"{"message":"pong"}"#);
}

/// DOC-5: `get_role_home_page` picks the first non-`None` value in the default Role order (`creation DESC`).
/// `Accounts User` is older than `KT User` in the snapshot; `""` on the newest role is still picked and then treated as
/// empty (`if not home_page`), so it falls through to `desk`.
#[tokio::test]
async fn role_home_page_by_creation_desc() {
    let Some((env, _serial)) = env().await else {
        return;
    };
    let site = env.state.sites.get(SITE).await.unwrap();
    let mut conn = site.pool.acquire().await.unwrap();
    let set = "update `tabRole` set `home_page` = ? where `name` = ?";
    let mut results = Vec::new();
    for (older, newest) in [("/accounts-older", "/kt-newest"), ("/accounts-older", "")] {
        karat_db::execute_conn(
            &mut conn,
            set,
            &[Value::from(older), Value::from("Accounts User")],
        )
        .await
        .unwrap();
        karat_db::execute_conn(
            &mut conn,
            set,
            &[Value::from(newest), Value::from("KT User")],
        )
        .await
        .unwrap();
        let admin = login(&env, "Administrator", "admin").await;
        let limited = login(&env, "user_limited@example.com", "Karat#Test1").await;
        results.push((admin, limited));
    }
    karat_db::execute_conn(
        &mut conn,
        "update `tabRole` set `home_page` = null where `name` in ('Accounts User', 'KT User')",
        &[],
    )
    .await
    .unwrap();
    let home = |r: &Res| r.json()["home_page"].clone();
    assert_eq!(
        home(&results[0].0),
        json!("kt-newest"),
        "{}",
        results[0].0.body
    );
    assert_eq!(
        home(&results[0].1),
        json!("kt-newest"),
        "{}",
        results[0].1.body
    );
    assert_eq!(home(&results[1].0), json!("desk"), "{}", results[1].0.body);
    assert_eq!(home(&results[1].1), json!("desk"), "{}", results[1].1.body);
}

// ---------------------------------------------------------------------------------------------------------
// M2 (FR-AUTH-1..5): Karat's Redis, Activity Log, API tokens, restrict_ip, deny_multiple_sessions, home page,
// rehash (docs/m2/auth.md 7.7).

async fn db_rows(env: &Env, sql: &str, params: &[Value]) -> Vec<karat_db::Row> {
    let site = env.state.sites.get(SITE).await.unwrap();
    let mut conn = site.pool.acquire().await.unwrap();
    karat_db::sql_conn(&mut conn, sql, params).await.unwrap()
}

async fn db_exec(env: &Env, sql: &str, params: &[Value]) {
    let site = env.state.sites.get(SITE).await.unwrap();
    let mut conn = site.pool.acquire().await.unwrap();
    karat_db::execute_conn(&mut conn, sql, params)
        .await
        .unwrap();
}

/// Changes one System Settings field in the DB (`tabSingles`). Singles are L1-cached per process, so the caller creates
/// a new `Env` afterwards.
async fn set_system_setting(env: &Env, field: &str, value: &str) {
    db_exec(
        env,
        "update `tabSingles` set `value` = ? where `doctype` = 'System Settings' and `field` = ?",
        &[Value::from(value), Value::from(field)],
    )
    .await;
}

fn str_col(row: &karat_db::Row, col: &str) -> Option<String> {
    match row.get(col) {
        Some(Value::Str(s)) => Some(s.clone()),
        _ => None,
    }
}

/// The TCP peer address (`ConnectInfo`, filled by `karat_http::serve`): the nginx layer turns it into `X-Forwarded-For`
/// (`$remote_addr`), then `set_request_ip` reads it. Without a peer, the client header is dropped and the IP =
/// `127.0.0.1`.
fn peer(ip: &str) -> axum::extract::ConnectInfo<std::net::SocketAddr> {
    axum::extract::ConnectInfo(std::net::SocketAddr::new(ip.parse().unwrap(), 40000))
}

fn get_logged_user(cookie: &str) -> Request<Body> {
    req("GET", "/api/method/frappe.auth.get_logged_user")
        .header("cookie", cookie)
        .body(Body::empty())
        .unwrap()
}

/// D-1 ends (M2-D1): a session created by one process is served by another process from the Redis hash without writing
/// `tabSessions` (`get_session_data_from_cache`), and a logout in the first process is visible at once in the second.
#[tokio::test]
async fn redis_session_across_processes() {
    let Some((env, _serial)) = env().await else {
        return;
    };
    let res = login(&env, "user_perm@example.com", "Karat#Test1").await;
    assert_eq!(res.status, 200, "{}", res.body);
    let sid = res.sid().unwrap();
    let (_, lu0) = session_row(&env, &sid).await.unwrap();
    let other = env_with(sites_path().unwrap(), env.clock.clone()).await;
    env.clock.advance(time::Duration::seconds(5));
    let res = send(&other, get_logged_user(&format!("sid={sid}"))).await;
    assert_eq!(res.body, r#"{"message":"user_perm@example.com"}"#);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(session_row(&other, &sid).await.unwrap().1, lu0);
    let site = other.state.sites.get(SITE).await.unwrap();
    let cached = karat_auth::session::cache_get(&site, &sid_hash(&sid))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(cached["user"], "user_perm@example.com");
    assert_eq!(cached["user_type"], "System User");

    let res = send(
        &env,
        req("POST", "/api/method/logout")
            .header("cookie", format!("sid={sid}"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(res.status, 200, "{}", res.body);
    let res = send(&other, get_logged_user(&format!("sid={sid}"))).await;
    assert_eq!(res.status, 401);
    assert_eq!(
        res.body,
        r#"{"session_expired":1,"exc_type":"SessionExpired"}"#
    );
}

/// The session content in Redis follows `tabSessions` after `Session.update` writes, both after the response and inside
/// a request (DEV-102).
#[tokio::test]
async fn ended_session_does_not_stay_in_redis() {
    let Some((env, _serial)) = env().await else {
        return;
    };
    let site = env.state.sites.get(SITE).await.unwrap();
    let ss = karat_db::singles::get_detached(&site, "System Settings")
        .await
        .unwrap();
    for (after_response, logout) in [(true, true), (true, false), (false, true), (false, false)] {
        let res = login(&env, "user_perm@example.com", "Karat#Test1").await;
        assert_eq!(res.status, 200, "{}", res.body);
        let sid = res.sid().unwrap();
        // A request that loads the session from the DB (empty cache), so its `Session.update` must write.
        karat_auth::session::cache_del(&site, &sid_hash(&sid))
            .await
            .unwrap();
        let cookie = format!("sid={sid}");
        let mut ctx = Ctx::new(
            site.clone(),
            karat_core::RequestHead::for_test("GET", "/api/method/ping", &[("cookie", &cookie)]),
            env.clock.clone(),
            ss.clone(),
        );
        let active_session = karat_auth::session::resume(&mut ctx).await.unwrap();
        assert_eq!(active_session.user, "user_perm@example.com");
        ctx.set_user(&active_session.user, Some("System User".into()));
        ctx.ext.insert(active_session);
        ctx.db.rollback_and_chain().await.unwrap();
        let write_step = after_response
            .then(|| karat_auth::session::after_response_update(&ctx).expect("must write"));
        if logout {
            let res = send(
                &env,
                req("POST", "/api/method/logout")
                    .header("cookie", &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await;
            assert_eq!(res.status, 200, "{}", res.body);
            assert!(karat_http::tasks::drain(Duration::from_secs(10)).await);
        }
        match write_step {
            Some(f) => f.await,
            None => assert!(karat_auth::session::update(&mut ctx, true).await.unwrap()),
        }
        let case = format!("after_response={after_response} logout={logout}");
        let cached = karat_auth::session::cache_get(&site, &sid_hash(&sid))
            .await
            .unwrap();
        assert_eq!(cached.is_some(), !logout, "{case}");
        let res = send(&env, get_logged_user(&cookie)).await;
        assert_eq!(res.status, if logout { 401 } else { 200 }, "{case}");
    }
}

/// An unreachable Redis equals a cache miss (`RedisWrapper` swallows `ConnectionError`): login, resume, and
/// logout still work from `tabSessions`; every resume writes the DB (`_update_in_cache`).
#[tokio::test]
async fn redis_unreachable_session_from_db() {
    let Some((env, _serial)) = env().await else {
        return;
    };
    let src = sites_path().unwrap();
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("karat-auth-redis-down-{}", std::process::id()));
    std::fs::create_dir_all(dir.join(SITE)).unwrap();
    let mut common: Json = serde_json::from_str(
        &std::fs::read_to_string(src.join("common_site_config.json")).unwrap(),
    )
    .unwrap();
    // Nothing listens on port 9 (discard): the connection is refused at once.
    common["redis_cache"] = json!("redis://127.0.0.1:9");
    std::fs::write(dir.join("common_site_config.json"), common.to_string()).unwrap();
    std::fs::copy(
        src.join(SITE).join("site_config.json"),
        dir.join(SITE).join("site_config.json"),
    )
    .unwrap();
    let down = env_with(dir.clone(), env.clock.clone()).await;

    let res = login(&down, "user_limited@example.com", "Karat#Test1").await;
    assert_eq!(res.status, 200, "{}", res.body);
    let sid = res.sid().unwrap();
    let (_, lu0) = session_row(&down, &sid).await.unwrap();
    env.clock.advance(time::Duration::seconds(2));
    let res = send(&down, get_logged_user(&format!("sid={sid}"))).await;
    assert_eq!(res.body, r#"{"message":"user_limited@example.com"}"#);
    assert!(wait_lastupdate_change(&down, &sid, &lu0).await.is_some());
    let res = send(
        &down,
        req("POST", "/api/method/logout")
            .header("cookie", format!("sid={sid}"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(res.status, 200, "{}", res.body);
    assert!(session_row(&down, &sid).await.is_none());
    std::fs::remove_dir_all(&dir).unwrap();
}

/// API tokens and Basic (FR-AUTH-3, `auth.py:validate_api_key_secret`): the Fernet `api_secret` of fixture v2 is
/// decrypted with `encryption_key` of the site config; the response carries Guest cookies; after the response
/// `Session.update` writes `tabUser.last_active`/`last_ip` of the token user (`last_updated` of a `set_user` session is
/// always empty).
#[tokio::test]
async fn api_token_writes_last_active() {
    let Some((env, _serial)) = env().await else {
        return;
    };
    let user = "user_limited@example.com";
    db_exec(
        &env,
        "update `tabUser` set `last_ip` = null where `name` = ?",
        &[Value::from(user)],
    )
    .await;
    let res = send(
        &env,
        req("GET", "/api/method/frappe.auth.get_logged_user")
            .header("authorization", "token ktlimitedkey001:ktlimitedsec001")
            .extension(peer("10.7.7.7"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(res.status, 200, "{}", res.body);
    assert_eq!(res.body, r#"{"message":"user_limited@example.com"}"#);
    assert!(res.cookies.iter().any(|c| c.starts_with("sid=Guest;")));
    assert!(
        res.cookies
            .contains(&"user_id=Guest; Path=/; SameSite=Lax".to_owned())
    );
    let mut last_ip = None;
    for _ in 0..50 {
        let rows = db_rows(
            &env,
            "select `last_ip`, `last_active` from `tabUser` where `name` = ?",
            &[Value::from(user)],
        )
        .await;
        last_ip = rows.first().and_then(|r| str_col(r, "last_ip"));
        if last_ip.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(last_ip.as_deref(), Some("10.7.7.7"));

    // Basic base64("ktpermkey000001:ktpermsec000001"), an explicit User source, an uppercase api_key (collation).
    let basic = "a3RwZXJta2V5MDAwMDAxOmt0cGVybXNlYzAwMDAwMQ==";
    for (auth, source) in [
        (format!("Basic {basic}"), None),
        (
            "token ktpermkey000001:ktpermsec000001".to_owned(),
            Some("User"),
        ),
        ("token KTPERMKEY000001:ktpermsec000001".to_owned(), None),
    ] {
        let mut r =
            req("GET", "/api/method/frappe.auth.get_logged_user").header("authorization", &auth);
        if let Some(s) = source {
            r = r.header("frappe-authorization-source", s);
        }
        let res = send(&env, r.body(Body::empty()).unwrap()).await;
        assert_eq!(res.body, r#"{"message":"user_perm@example.com"}"#, "{auth}");
    }
    // The secret is case-sensitive (Python comparison) and a disabled user: 401.
    for auth in [
        "token ktpermkey000001:KTPERMSEC000001",
        "token ktdisabledkey01:ktdisabledsec01",
    ] {
        let res = send(
            &env,
            req("GET", "/api/method/ping")
                .header("authorization", auth)
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(res.status, 401, "{auth}");
        assert_eq!(res.body, r#"{"exc_type":"AuthenticationError"}"#, "{auth}");
    }
}

/// RULE2-5: a `Frappe-Authorization-Source` that fails `TABLE_NAME_PATTERN`
/// (`query_builder/builder.py: Base.validate_doctype`, ASCII) gives one message "Invalid DocType: X" before the meta is
/// read; a name that passes the pattern but does not exist gives two messages "DocType X not found". A non-ASCII header
/// (which the difftest harness cannot send) is decoded as latin-1 as in WSGI: the oracle gives `Invalid DocType: Ã\x9c`
/// for `Ü`.
#[tokio::test]
async fn authorization_source_fails_with_one_message_pattern() {
    let Some((env, _serial)) = env().await else {
        return;
    };
    // `Ü` is sent as raw UTF-8 bytes (C3 9C); latin-1 reads it as two characters.
    for (raw, want, count) in [
        (&b"\xc3\x9c"[..], "Invalid DocType: \u{c3}\u{9c}", 1),
        (&b"KT.Simple"[..], "Invalid DocType: KT.Simple", 1),
        (&b"Nope"[..], "DocType Nope not found", 2),
    ] {
        let res = send(
            &env,
            req("GET", "/api/method/frappe.auth.get_logged_user")
                .header("authorization", "token ktlimitedkey001:ktlimitedsec001")
                .header(
                    "frappe-authorization-source",
                    axum::http::HeaderValue::from_bytes(raw).unwrap(),
                )
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(res.status, 401, "{want}");
        let body: Json = serde_json::from_str(&res.body).unwrap();
        assert_eq!(body["exc_type"], "AuthenticationError");
        let msgs: Vec<String> =
            serde_json::from_str::<Vec<String>>(body["_server_messages"].as_str().unwrap())
                .unwrap()
                .iter()
                .map(|m| {
                    serde_json::from_str::<Json>(m).unwrap()["message"]
                        .as_str()
                        .unwrap()
                        .to_owned()
                })
                .collect();
        assert_eq!(msgs, vec![want.to_owned(); count], "{}", res.body);
    }
}

/// `deny_multiple_sessions` (System Settings): `clear_sessions(user, keep_current=True)` at login leaves the
/// current session and the `simultaneous_sessions - 1` newest other sessions; a deleted session writes the Activity Log
/// "Logged In From Another Session".
#[tokio::test]
async fn deny_multiple_sessions_deletes_old_sessions() {
    let Some((env, _serial)) = env().await else {
        return;
    };
    // Other tests move their clock forward, so a logout log of the same user can have a later `creation` than this
    // test's log.
    db_exec(
        &env,
        "delete from `tabActivity Log` where `user` = 'user_perm@example.com' and `operation` = 'Logout'",
        &[],
    )
    .await;
    set_system_setting(&env, "deny_multiple_sessions", "1").await;
    let deny = env_with(sites_path().unwrap(), env.clock.clone()).await;
    let mut sids = Vec::new();
    for _ in 0..3 {
        env.clock.advance(time::Duration::seconds(1));
        let res = login(&deny, "user_perm@example.com", "Karat#Test1").await;
        sids.push((res.status, res.sid()));
    }
    let present: Vec<bool> = {
        let mut v = Vec::new();
        for (_, sid) in &sids {
            v.push(
                session_row(&deny, sid.as_deref().unwrap_or(""))
                    .await
                    .is_some(),
            );
        }
        v
    };
    let logs = db_rows(
        &deny,
        "select `subject`, `operation`, `status`, `owner` from `tabActivity Log` \
         where `user` = 'user_perm@example.com' and `operation` = 'Logout' order by `creation` desc limit 1",
        &[],
    )
    .await;
    set_system_setting(&env, "deny_multiple_sessions", "0").await;
    assert!(
        sids.iter().all(|(s, sid)| *s == 200 && sid.is_some()),
        "{sids:?}"
    );
    assert_eq!(present, [false, true, true]);
    let log = logs.first().unwrap();
    assert_eq!(
        str_col(log, "subject").as_deref(),
        Some("User Permission logged out: <strong>Logged In From Another Session</strong>")
    );
    assert_eq!(
        str_col(log, "owner").as_deref(),
        Some("user_perm@example.com")
    );
}

/// `restrict_ip` at three points (`post_login`, `Session.resume`, `validate_auth`), the text prefix, and the System
/// Settings bypass even with 2FA off (`auth.py:validate_ip_address`).
#[tokio::test]
async fn restrict_ip_three_points() {
    let Some((env, _serial)) = env().await else {
        return;
    };
    let user = "user_perm@example.com";
    let set_ip = |v: Option<&'static str>| {
        let env = &env;
        async move {
            db_exec(
                env,
                "update `tabUser` set `restrict_ip` = ? where `name` = ?",
                &[v.map_or(Value::Null, Value::from), Value::from(user)],
            )
            .await;
        }
    };
    let res = login(&env, user, "Karat#Test1").await;
    let sid = res.sid().unwrap();
    set_ip(Some(" 10.9.9.9 , 192.168.")).await;
    let denied = login(&env, user, "Karat#Test1").await;
    let allowed = send(
        &env,
        req("POST", "/api/method/login")
            .header("content-type", "application/json")
            .extension(peer("192.168.1.5"))
            .body(Body::from(
                json!({"usr": user, "pwd": "Karat#Test1"}).to_string(),
            ))
            .unwrap(),
    )
    .await;
    let resumed = send(&env, get_logged_user(&format!("sid={sid}"))).await;
    let token = |ip: &'static str| {
        req("GET", "/api/method/frappe.auth.get_logged_user")
            .header("authorization", "token ktpermkey000001:ktpermsec000001")
            .extension(peer(ip))
            .body(Body::empty())
            .unwrap()
    };
    let token_denied = send(&env, token("127.0.0.1")).await;
    let token_ok = send(&env, token("10.9.9.9")).await;
    set_system_setting(&env, "bypass_restrict_ip_check_if_2fa_enabled", "1").await;
    let bypass_env = env_with(sites_path().unwrap(), env.clock.clone()).await;
    let bypass = login(&bypass_env, user, "Karat#Test1").await;
    set_system_setting(&env, "bypass_restrict_ip_check_if_2fa_enabled", "0").await;
    set_ip(None).await;

    let msg = "Access not allowed from this IP Address: 127.0.0.1";
    assert_eq!(denied.status, 401, "{}", denied.body);
    assert_eq!(denied.json()["exc_type"], "AuthenticationError");
    assert!(denied.body.contains(msg), "{}", denied.body);
    assert!(denied.cookies.is_empty(), "{:?}", denied.cookies);
    assert_eq!(allowed.status, 200, "{}", allowed.body);
    assert_eq!(resumed.status, 401, "{}", resumed.body);
    assert!(resumed.body.contains(msg), "{}", resumed.body);
    assert!(resumed.cookies.is_empty(), "{:?}", resumed.cookies);
    assert_eq!(token_denied.status, 401, "{}", token_denied.body);
    assert!(token_denied.body.contains(msg), "{}", token_denied.body);
    // validate_auth: login_manager exists, so AuthenticationError deletes the session cookies.
    assert!(
        token_denied
            .cookies
            .iter()
            .any(|c| c.starts_with("sid=; Expires=") || c.starts_with("sid=Guest")),
        "{:?}",
        token_denied.cookies
    );
    assert_eq!(token_ok.body, r#"{"message":"user_perm@example.com"}"#);
    assert_eq!(bypass.status, 200, "{}", bypass.body);
}

/// The login `home_page` with `default_workspace` (`website/utils.py:get_home_page`, `get_url_to_workspace`):
/// an existing Workspace becomes `/desk/<slug>`, a missing one is ignored (`DoesNotExistError` is swallowed).
#[tokio::test]
async fn home_page_default_workspace() {
    let Some((env, _serial)) = env().await else {
        return;
    };
    let user = "user_limited@example.com";
    let set_ws = "update `tabUser` set `default_workspace` = ? where `name` = ?";
    db_exec(&env, set_ws, &[Value::from("Build"), Value::from(user)]).await;
    let build = login(&env, user, "Karat#Test1").await;
    db_exec(&env, set_ws, &[Value::from("Tidak Ada"), Value::from(user)]).await;
    let missing = login(&env, user, "Karat#Test1").await;
    db_exec(&env, set_ws, &[Value::Null, Value::from(user)]).await;
    let site = env.state.sites.get(SITE).await.unwrap();
    site.cache.hdel("home_page", &[user]).await.unwrap();
    assert_eq!(build.json()["home_page"], "/desk/build", "{}", build.body);
    assert_eq!(missing.json()["home_page"], "desk", "{}", missing.body);
}

/// DEV-7 + FR-AUTH-5: an argon2 hash outside passlib's default parameters (the Rust crate's default `m=19456`) is
/// accepted, then `needs_update` -> `update_password` writes the default hash `pbkdf2_sha256` with 29000 rounds for the
/// same password.
#[tokio::test]
async fn argon2_rehashed_as_pbkdf2() {
    use argon2::password_hash::PasswordHasher;
    let Some((env, _serial)) = env().await else {
        return;
    };
    let user = "user_website@example.com";
    let argon = argon2::Argon2::default()
        .hash_password(b"Karat#Test1")
        .unwrap()
        .to_string();
    let read_hash = || async {
        db_rows(
            &env,
            "select `password` from `__Auth` where `doctype` = 'User' and `name` = ? and `fieldname` = 'password'",
            &[Value::from(user)],
        )
        .await
        .first()
        .and_then(|r| str_col(r, "password"))
        .unwrap()
    };
    let before = read_hash().await;
    db_exec(
        &env,
        "update `__Auth` set `password` = ? where `doctype` = 'User' and `name` = ? and `fieldname` = 'password'",
        &[Value::from(argon.as_str()), Value::from(user)],
    )
    .await;
    let res = login(&env, user, "Karat#Test1").await;
    let after = read_hash().await;
    if !after.starts_with("$pbkdf2-sha256$") {
        // Restores the original hash so that the private DB stays usable.
        db_exec(
            &env,
            "update `__Auth` set `password` = ? where `doctype` = 'User' and `name` = ? and `fieldname` = 'password'",
            &[Value::from(before.as_str()), Value::from(user)],
        )
        .await;
    }
    assert_eq!(res.status, 200, "{}", res.body);
    assert_eq!(res.json()["message"], "No App");
    assert!(after.starts_with("$pbkdf2-sha256$29000$"), "{after}");
    assert_eq!(
        karat_auth::password::verify("Karat#Test1", &after),
        Ok(true)
    );
}

/// Expired session on resume: the Activity Log "Session Expired" is written without `owner` (`frappe.session.user` is
/// None inside `Session.__init__`, docs/m2/auth.md pitfall 30).
#[tokio::test]
async fn expiry_writes_activity_log_without_owner() {
    let Some((env, _serial)) = env().await else {
        return;
    };
    let sid = login(&env, "user_limited@example.com", "Karat#Test1")
        .await
        .sid()
        .unwrap();
    env.clock.advance(time::Duration::seconds(612_001));
    let res = send(&env, get_logged_user(&format!("sid={sid}"))).await;
    assert_eq!(res.status, 401);
    let logs = db_rows(
        &env,
        "select `subject`, `operation`, `status`, `owner`, `modified_by`, `full_name` from `tabActivity Log` \
         where `user` = 'user_limited@example.com' order by `creation` desc limit 1",
        &[],
    )
    .await;
    let log = logs.first().unwrap();
    assert_eq!(
        str_col(log, "subject").as_deref(),
        Some("User Terbatas logged out: <strong>Session Expired</strong>")
    );
    assert_eq!(str_col(log, "operation").as_deref(), Some("Logout"));
    assert_eq!(log.get("owner"), Some(&Value::Null));
    assert_eq!(log.get("modified_by"), Some(&Value::Null));
    assert_eq!(str_col(log, "full_name").as_deref(), Some("User Terbatas"));
}

/// `set_user_info(resume=True)` (`get_cached_value("User", ...)`) is read through a detached connection (M3-D5; finding
/// of S7, Gate 2): it does not open the request transaction (a read view before `getseries` makes concurrent inserts
/// fail with 1020), and its content equals a read in the transaction.
#[tokio::test]
async fn resume_user_info_via_detached_connection() {
    let Some(sites) = sites_path() else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let site = karat_db::Sites::new(sites).get(SITE).await.unwrap();
    let ss = karat_db::singles::get_detached(&site, "System Settings")
        .await
        .unwrap();
    let mut ctx = Ctx::new(
        site,
        karat_core::RequestHead::for_test("GET", "/api/method/ping", &[]),
        Arc::new(SystemClock),
        ss,
    );
    ctx.db.start_recording();
    let detached_step = karat_auth::user::get_user_info_detached(&mut ctx, "Administrator")
        .await
        .unwrap();
    assert!(
        !ctx.db.in_transaction(),
        "a detached read opens a transaction"
    );
    let ev = ctx.db.stop_recording();
    assert!(
        matches!(ev.as_slice(), [karat_core::tx::TxEvent::Detached { .. }]),
        "{ev:?}"
    );
    let in_tx = karat_auth::user::get_user_info(&mut ctx, "Administrator")
        .await
        .unwrap();
    assert!(detached_step.is_some());
    assert_eq!(detached_step, in_tx);
    let absent = karat_auth::user::get_user_info_detached(&mut ctx, "tidak-ada@example.com")
        .await
        .unwrap();
    assert_eq!(absent, None);
    // B7 (call site `login.rs:login_manager` since G3): `get_user_info_cached` equals the detached read; the next
    // hit has no `Tx` event at all. A User that no other test in this file uses; the key is dropped again.
    let u = "user_perm2@example.com";
    karat_auth::user::clear_user_info_cache(&ctx.site.cache, Some(u)).await;
    let detached_u = karat_auth::user::get_user_info_detached(&mut ctx, u)
        .await
        .unwrap();
    let miss = karat_auth::user::get_user_info_cached(&mut ctx, u)
        .await
        .unwrap();
    ctx.db.start_recording();
    let hit = karat_auth::user::get_user_info_cached(&mut ctx, u)
        .await
        .unwrap();
    let ev = ctx.db.stop_recording();
    karat_auth::user::clear_user_info_cache(&ctx.site.cache, Some(u)).await;
    assert!(detached_u.is_some());
    assert_eq!(miss, detached_u);
    assert_eq!(hit, detached_u);
    assert!(
        ev.is_empty(),
        "a User info cache hit touches the DB: {ev:?}"
    );
    ctx.db.rollback_and_chain().await.unwrap();
}
