//! `/socket.io` with the real `karat-auth` session layer against a private DB (not `karat_dev`): a session from a
//! login is recognised at CONNECT (rooms `user:Administrator` and `all`), an expired/unknown sid becomes Guest.
//!
//! ```text
//! KARAT_DB=karat_s6 KARAT_SITES_DIR=var/sites-s6 scripts/karat-env.sh
//! KARAT_TEST_SITES=$PWD/var/sites-s6 cargo test -p karat-realtime --test socketio_db
//! ```
//!
//! Without `KARAT_TEST_SITES` these tests are skipped. The login adds a `tabSessions` row to that DB (logout at the
//! end).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::Request;
use karat_core::{BoxFuture, Ctx};
use karat_http::{AppConfig, AppState, Registry, WebMatch};
use karat_realtime::{Realtime, RealtimeConfig};
use std::path::PathBuf;
use std::time::Duration;
use tower::ServiceExt;

const HOST: &str = "karat.localhost";
const NS: &str = "/karat.localhost";

async fn send(
    router: &Router,
    method: &str,
    uri: &str,
    headers: &[(&str, &str)],
    body: &str,
) -> (u16, Vec<String>, String) {
    let mut req = Request::builder()
        .method(method)
        .uri(uri)
        .header("host", HOST);
    for (k, v) in headers {
        req = req.header(*k, *v);
    }
    let res = router
        .clone()
        .oneshot(req.body(Body::from(body.to_owned())).unwrap())
        .await
        .unwrap();
    let status = res.status().as_u16();
    let cookies = res
        .headers()
        .get_all("set-cookie")
        .iter()
        .map(|v| v.to_str().unwrap().to_owned())
        .collect();
    let bytes = to_bytes(res.into_body(), 1 << 20).await.unwrap();
    (status, cookies, String::from_utf8(bytes.to_vec()).unwrap())
}

async fn connect(router: &Router, cookie: &str) -> String {
    connect_with(router, &[("cookie", cookie)]).await
}

/// Polling handshake and then CONNECT to the site namespace with the headers `h`; returns the reply packet
/// `40...`/`44...`.
async fn connect_with(router: &Router, h: &[(&str, &str)]) -> String {
    let (_, _, open) = send(
        router,
        "GET",
        "/socket.io/?EIO=4&transport=polling&t=d1",
        h,
        "",
    )
    .await;
    let v: serde_json::Value = serde_json::from_str(open.strip_prefix('0').unwrap()).unwrap();
    let sid = v["sid"].as_str().unwrap().to_owned();
    let (_, _, ok) = send(
        router,
        "POST",
        &format!("/socket.io/?EIO=4&transport=polling&t=d2&sid={sid}"),
        h,
        &format!("40{NS},"),
    )
    .await;
    assert_eq!(ok, "ok");
    for _ in 0..20 {
        let (_, _, body) = send(
            router,
            "GET",
            &format!("/socket.io/?EIO=4&transport=polling&t=d3&sid={sid}"),
            h,
            "",
        )
        .await;
        if let Some(p) = body.split('\u{1e}').find(|p| p.starts_with("4")) {
            return p.to_owned();
        }
    }
    panic!("no CONNECT reply");
}

fn rooms(rt: &Realtime) -> Vec<Vec<String>> {
    rt.io()
        .of(NS)
        .map(|op| {
            op.sockets()
                .iter()
                .map(|s| {
                    let mut r: Vec<String> = s.rooms().iter().map(ToString::to_string).collect();
                    r.sort();
                    r
                })
                .collect()
        })
        .unwrap_or_default()
}

#[tokio::test]
async fn login_session_recognized_on_connect() {
    let Some(sites) = std::env::var("KARAT_TEST_SITES").ok().map(PathBuf::from) else {
        return;
    };
    let logs = logs();
    let mut reg = Registry::new();
    karat_auth::register(&mut reg);
    reg.web(WebMatch::Any, web_any);
    let state = AppState::new(
        AppConfig {
            sites,
            ..AppConfig::default()
        },
        reg,
    )
    .unwrap();
    let rt = Realtime::new(RealtimeConfig {
        ping_interval: Duration::from_millis(300),
        ..RealtimeConfig::default()
    })
    .unwrap();
    let router = karat_http::app(state, vec![rt.routes()]);

    let (status, cookies, body) = send(
        &router,
        "POST",
        "/api/method/login",
        &[("content-type", "application/json")],
        r#"{"usr":"Administrator","pwd":"admin"}"#,
    )
    .await;
    assert_eq!(status, 200, "{body}");
    let sid = cookies
        .iter()
        .find_map(|c| c.strip_prefix("sid="))
        .and_then(|c| c.split(';').next())
        .unwrap()
        .to_owned();

    let pkt = connect(
        &router,
        &format!("full_name=Administrator; sid={sid}; system_user=yes"),
    )
    .await;
    assert!(pkt.starts_with("40/karat.localhost,{\"sid\":\""), "{pkt}");
    assert_eq!(
        rooms(&rt),
        vec![vec![
            "all".to_owned(),
            "user:Administrator".into(),
            "website".into()
        ]]
    );

    // Unknown sid: a Guest session (the oracle accepts it too), without the room `all`.
    let pkt = connect(
        &router,
        "sid=0000000000000000000000000000000000000000000000000000000a",
    )
    .await;
    assert!(pkt.starts_with("40/karat.localhost,"), "{pkt}");
    let mut all = rooms(&rt);
    all.sort();
    assert!(
        all.contains(&vec!["user:Guest".to_owned(), "website".into()]),
        "{all:?}"
    );

    // NFR-4 (review finding DOC-8): CONNECT is processed in a socketioxide task, so the identity lookup has its own
    // span with site, user, and number of queries; the HTTP request `/socket.io` carries the site from the nginx layer.
    let connects = spans(&logs, "socketio_connect");
    assert_eq!(connects.len(), 2, "{connects:?}");
    assert_eq!(connects[0]["site"], HOST);
    assert_eq!(connects[0]["user"], "Administrator");
    assert_eq!(connects[1]["user"], "Guest");
    for c in &connects {
        assert!(c["queries"].as_u64().unwrap() >= 1, "{c}");
        assert!(c["duration_ms"].is_number(), "{c}");
    }
    let polls: Vec<serde_json::Value> = spans(&logs, "request")
        .into_iter()
        .filter(|s| s["path"] == "/socket.io/")
        .collect();
    assert!(!polls.is_empty());
    assert!(polls.iter().all(|s| s["site"] == HOST), "{polls:?}");

    // Review G2 D-1: rejected credentials (wrong token, token of a disabled user, garbage Basic) -> the same rejection
    // text as the oracle's Node server (`authenticate.js`: `get_user_info` response 401 without `message` -> TypeError
    // at `message.installed_apps` -> `Unauthorized: ${e}`); the original error is only in the log `socketio_connect`.
    for auth in [
        "token ktlimitedkey001:salah",
        "token ktdisabledkey01:ktdisabledsec01",
        "Basic Zm9vOmJhcg==",
    ] {
        let pkt = connect_with(&router, &[("authorization", auth)]).await;
        assert_eq!(
            pkt,
            "44/karat.localhost,{\"message\":\"Unauthorized: TypeError: Cannot read properties of undefined \
             (reading 'installed_apps')\"}",
            "{auth}"
        );
    }

    let (status, _, _) = send(
        &router,
        "POST",
        "/api/method/logout",
        &[("cookie", &format!("sid={sid}"))],
        "",
    )
    .await;
    assert_eq!(status, 200);
    rt.close().await;
}

/// Website renderer for tests (`WebMatch::Any` is required, `RegistryError::MissingWebRenderer`): D-4 web page.
fn web_any<'a>(
    ctx: &'a mut Ctx,
) -> BoxFuture<'a, Result<axum::response::Response, karat_core::FrappeError>> {
    Box::pin(async move { Err(ctx.not_implemented("test web page")) })
}

/// JSON log (the format of `karat serve`) of this test binary, through a global subscriber (one test in this binary).
#[derive(Clone, Default)]
struct Logs(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);

impl std::io::Write for Logs {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn logs() -> Logs {
    let cap = Logs::default();
    let writer = cap.clone();
    let sub = tracing_subscriber::fmt()
        .json()
        .with_max_level(tracing::Level::INFO)
        .with_writer(move || writer.clone())
        .finish();
    tracing::subscriber::set_global_default(sub).unwrap();
    cap
}

/// Span fields of every log line with that `message`.
fn spans(logs: &Logs, message: &str) -> Vec<serde_json::Value> {
    let text = String::from_utf8(logs.0.lock().unwrap().clone()).unwrap();
    text.lines()
        .map(|l| serde_json::from_str::<serde_json::Value>(l).unwrap())
        .filter(|l| l["fields"]["message"] == message)
        .map(|l| l["span"].clone())
        .collect()
}
