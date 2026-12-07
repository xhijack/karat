//! `/socket.io` dengan lapisan sesi `karat-auth` sungguhan terhadap DB pribadi (bukan `karat_dev`): sesi hasil
//! login dikenali saat CONNECT (room `user:Administrator` dan `all`), sid kedaluwarsa/tak dikenal menjadi Guest.
//!
//! ```text
//! KARAT_DB=karat_s6 KARAT_SITES_DIR=var/sites-s6 scripts/karat-env.sh
//! KARAT_TEST_SITES=$PWD/var/sites-s6 cargo test -p karat-realtime --test socketio_db
//! ```
//!
//! Tanpa `KARAT_TEST_SITES` uji ini dilewati. Login menambah baris `tabSessions` di DB itu (logout di akhir).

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
    let h = [("cookie", cookie)];
    let (_, _, open) = send(
        router,
        "GET",
        "/socket.io/?EIO=4&transport=polling&t=d1",
        &h,
        "",
    )
    .await;
    let v: serde_json::Value = serde_json::from_str(open.strip_prefix('0').unwrap()).unwrap();
    let sid = v["sid"].as_str().unwrap().to_owned();
    let (_, _, ok) = send(
        router,
        "POST",
        &format!("/socket.io/?EIO=4&transport=polling&t=d2&sid={sid}"),
        &h,
        &format!("40{NS},"),
    )
    .await;
    assert_eq!(ok, "ok");
    for _ in 0..20 {
        let (_, _, body) = send(
            router,
            "GET",
            &format!("/socket.io/?EIO=4&transport=polling&t=d3&sid={sid}"),
            &h,
            "",
        )
        .await;
        if let Some(p) = body.split('\u{1e}').find(|p| p.starts_with("4")) {
            return p.to_owned();
        }
    }
    panic!("tidak ada balasan CONNECT");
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
async fn sesi_login_dikenali_saat_connect() {
    let Some(sites) = std::env::var("KARAT_TEST_SITES").ok().map(PathBuf::from) else {
        return;
    };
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

    // sid tak dikenal: sesi Guest (oracle juga menerima), tanpa room `all`.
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

/// Renderer website uji (`WebMatch::Any` wajib, `RegistryError::MissingWebRenderer`): halaman web D-4.
fn web_any<'a>(
    ctx: &'a mut Ctx,
) -> BoxFuture<'a, Result<axum::response::Response, karat_core::FrappeError>> {
    Box::pin(async move { Err(ctx.not_implemented("halaman web uji")) })
}
