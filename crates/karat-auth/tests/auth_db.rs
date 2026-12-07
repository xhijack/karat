//! Login, sesi, CSRF, dan logout terhadap DB nyata (FR-AUTH-1, FR-AUTH-2). Perilaku acuan: docs/m1/auth.md
//! (transkrip oracle T1-T36).
//!
//! Butuh DB pribadi hasil snapshot, bukan `karat_dev`:
//!
//! ```text
//! KARAT_DB=karat_s2 KARAT_SITES_DIR=var/sites-s2 scripts/karat-env.sh
//! KARAT_TEST_SITES=$PWD/var/sites-s2 cargo test -p karat-auth --test auth_db
//! ```
//!
//! Tanpa `KARAT_TEST_SITES` uji ini dilewati. Uji menambah baris `tabSessions`, satu User nonaktif
//! sementara (`karat-auth-disabled@example.com`, dihapus lagi), dan mengisi `home_page` Role `Accounts User` dan
//! `KT User` sementara (dikembalikan ke NULL).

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

/// Login Administrator paralel bisa gagal 500 di upstream maupun Karat (MariaDB `innodb_snapshot_isolation`
/// 1020 pada `update_user_metadata`, gaps J1), jadi uji ini dijalankan serial.
static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

const FORM: &str = "application/x-www-form-urlencoded; charset=UTF-8";

/// Pengganti `/desk` untuk uji: `sessions.get_csrf_token()` lalu token di body.
/// Renderer website uji (`WebMatch::Any` wajib, `RegistryError::MissingWebRenderer`): halaman web D-4.
fn web_any<'a>(ctx: &'a mut Ctx) -> BoxFuture<'a, Result<axum::response::Response, FrappeError>> {
    Box::pin(async move { Err(ctx.not_implemented("halaman web uji")) })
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
    /// Nilai cookie `sid` yang di-set (bukan penghapusan).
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

async fn login(env: &Env, usr: &str, pwd: &str) -> Res {
    send(
        env,
        req("POST", "/api/method/login")
            .header("content-type", "application/json")
            .body(Body::from(json!({"usr": usr, "pwd": pwd}).to_string()))
            .unwrap(),
    )
    .await
}

/// Cookie lengkap sesi Administrator seperti browser setelah login.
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

/// Tunggu tulisan `Session.update` setelah respons (future di-spawn pipeline).
async fn wait_lastupdate_change(env: &Env, sid: &str, before: &Value) -> Option<Value> {
    for _ in 0..50 {
        if let Some((_, lu)) = session_row(env, sid).await
            && &lu != before
        {
            return Some(lu);
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    None
}

#[tokio::test]
async fn login_resume_logout() {
    let Some((env, _serial)) = env().await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    // T5: login JSON tanpa cookie.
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

    // tabSessions: sha256(sid), sessiondata terurut kompak, full_name null.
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

    // Resume dengan cookie lengkap: hanya sid yang dikirim ulang (dedup).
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

    // T23: logout. Set (sid=Guest, system_user, full_name, user_id) lalu enam cookie dihapus.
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

    // T18: sid lama tidak dikenal lagi: 401 SessionExpired, cookie Guest lalu enam hapus.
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
async fn login_form_cmd_dengan_cookie_guest() {
    let Some((env, _serial)) = env().await else {
        return;
    };
    // T8: form `cmd=login` dengan cookie Guest dan token CSRF "None"; user_lang tidak dikirim (dedup).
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
async fn login_gagal() {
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
    // Huruf kecil dan spasi: find_by_credentials men-strip dan me-lowercase.
    let res = login(&env, " administrator ", "admin").await;
    assert_eq!(res.status, 200, "{}", res.body);
    assert!(
        res.cookies
            .contains(&"user_id=Administrator; Path=/; SameSite=Lax".to_owned())
    );
    // Password bukan string: passlib menolak (TypeError 500), seperti upstream.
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
async fn user_nonaktif_ditolak() {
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
    // Hash yang sama dengan user_limited (password `Karat#Test1`).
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
    // Password salah diperiksa lebih dulu.
    assert_eq!(
        wrong.body,
        r#"{"message":"Invalid login credentials","exc_type":"AuthenticationError"}"#
    );
}

#[tokio::test]
async fn csrf_setelah_token_dibuat() {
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
    // T9: belum ada token di sesi.
    assert_eq!(send(&env, call("POST", None, None)).await.status, 200);

    // Pembuatan token (GET) ditulis ke DB walau GET di-rollback di akhir request (commit_and_chain).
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
    // Token stabil.
    let again = send(
        &env,
        req("GET", "/desk-token")
            .header("cookie", admin_cookies(&sid))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert!(again.body.contains(&token));

    // T11, T12, T16, T17, T31: ditolak 400 tanpa traceback; cookie sid tetap dikirim.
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
    // T13, T14, T15, T30: header benar, form csrf_token, GET dan QUERY.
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
    // Header kosong: token dari form dipakai.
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
    // Login ulang memakai sesi baru, jadi token "None" tidak diperiksa (auth §6.2).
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
async fn update_dan_kedaluwarsa_sesi() {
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
    // 300 detik: di bawah ambang min(612000/2, 600), tidak ada tulisan.
    env.clock.advance(time::Duration::seconds(300));
    assert_eq!(send(&env, get()).await.status, 200);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(session_row(&env, &sid).await.unwrap().1, lu0);
    // 601 detik sejak login: Session.update setelah respons menulis lastupdate dan lang.
    env.clock.advance(time::Duration::seconds(301));
    assert_eq!(send(&env, get()).await.status, 200);
    let lu1 = wait_lastupdate_change(&env, &sid, &lu0).await.unwrap();
    let (data, _) = session_row(&env, &sid).await.unwrap();
    assert_eq!(data["lang"], "en");
    assert_eq!(
        Json::String(data["last_updated"].as_str().unwrap().to_owned()),
        lu1.to_json()
    );

    // Lewat session_expiry (612000 detik) sejak last_updated: cabang cache menghapus sesi.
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

#[tokio::test]
async fn resume_dari_db_setelah_restart() {
    let Some((env, _serial)) = env().await else {
        return;
    };
    let sid = login(&env, "Administrator", "admin").await.sid().unwrap();
    let (_, lu0) = session_row(&env, &sid).await.unwrap();
    // Proses baru (cache in-process kosong), DB sama.
    env.clock.advance(time::Duration::seconds(1));
    let fresh = env_with(sites_path().unwrap(), env.clock.clone()).await;
    let res = send(
        &fresh,
        req("GET", "/api/method/frappe.auth.get_logged_user")
            .header("cookie", admin_cookies(&sid))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(res.body, r#"{"message":"Administrator"}"#);
    // _update_in_cache: tulisan walau di bawah ambang.
    assert!(wait_lastupdate_change(&fresh, &sid, &lu0).await.is_some());

    // Sesi yang lastupdate-nya lewat ambang System Settings tidak dimuat dari DB.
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
async fn sid_dari_parameter_dan_guest() {
    let Some((env, _serial)) = env().await else {
        return;
    };
    let sid = login(&env, "Administrator", "admin").await.sid().unwrap();
    // form_dict.sid mengalahkan cookie dan dibuang dari form_dict.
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
    // T21: Guest biasa ke method non-guest: 403, bukan SessionExpired.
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
    // T33: OPTIONS tanpa sesi dan tanpa cookie.
    let res = send(
        &env,
        req("OPTIONS", "/api/method/ping")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(res.status, 200);
    assert!(res.cookies.is_empty());
    // Authorization dua bagian belum didukung (S-AUTH-07): D-4, bukan diabaikan diam-diam.
    let res = send(
        &env,
        req("GET", "/api/method/ping")
            .header("authorization", "token abc:def")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(res.status, 501);
    // Satu bagian diabaikan seperti upstream.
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

/// DOC-5: `get_role_home_page` memilih nilai non-`None` pertama menurut urutan default Role (`creation DESC`).
/// `Accounts User` lebih tua dari `KT User` di snapshot; `""` pada peran terbaru tetap terpilih lalu dianggap
/// kosong (`if not home_page`), sehingga jatuh ke `desk`.
#[tokio::test]
async fn home_page_peran_menurut_creation_desc() {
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
