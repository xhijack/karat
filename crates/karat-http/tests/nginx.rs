//! Uji router lapisan nginx (`karat_http::nginx`, tahap S3) tanpa DB: `/assets/**` dari `KARAT_ASSETS`,
//! rewrite 301, `/protected/`, file publik site, header keamanan. Bentuk yang diharapkan diambil dari nginx
//! oracle (docs/m1/www.md §2.13, Lampiran B).

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use axum::body::Body;
use common::{req, send};
use std::time::{Duration, UNIX_EPOCH};

async fn setup(name: &str) -> (karat_http::AppState, axum::Router) {
    let (state, router) = common::setup(name, common::SITE_CONFIG).await;
    let assets = state.assets.join("frappe/sounds");
    std::fs::create_dir_all(&assets).unwrap();
    let mp3 = assets.join("email.mp3");
    std::fs::write(&mp3, vec![7u8; 9743]).unwrap();
    std::fs::File::options()
        .write(true)
        .open(&mp3)
        .unwrap()
        .set_modified(UNIX_EPOCH + Duration::from_secs(1_796_608_338))
        .unwrap();
    let public = state
        .sites
        .sites_path()
        .join(common::SITE)
        .join("public/files");
    std::fs::create_dir_all(&public).unwrap();
    std::fs::write(public.join("a.txt"), "halo").unwrap();
    std::fs::write(public.join("b.svg"), "<svg/>").unwrap();
    (state, router)
}

#[tokio::test]
async fn aset_seperti_nginx() {
    let (_s, r) = setup("assets").await;
    let res = send(
        &r,
        req("GET", "/assets/frappe/sounds/email.mp3?v=1")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(res.status, 200);
    assert_eq!(res.header("content-type"), Some("audio/mpeg"));
    assert_eq!(res.header("content-length"), Some("9743"));
    assert_eq!(res.header("etag"), Some("\"6b161152-260f\""));
    assert_eq!(
        res.header("last-modified"),
        Some("Mon, 07 Dec 2026 01:52:18 GMT")
    );
    assert_eq!(res.header("accept-ranges"), Some("bytes"));
    assert!(res.header("cache-control").is_none());
    assert!(res.header("set-cookie").is_none());
    assert_eq!(res.header("x-frame-options"), Some("SAMEORIGIN"));

    let res = send(
        &r,
        req("GET", "/assets/frappe/sounds/email.mp3")
            .header("range", "bytes=0-")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(res.status, 206);
    assert_eq!(res.header("content-range"), Some("bytes 0-9742/9743"));
    assert!(res.header("accept-ranges").is_none());

    let res = send(
        &r,
        req("GET", "/assets/frappe/sounds/email.mp3")
            .header("if-none-match", "\"6b161152-260f\"")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(res.status, 304);
    assert!(res.body.is_empty());

    for (method, path, status) in [
        ("POST", "/assets/frappe/sounds/email.mp3", 405),
        ("POST", "/assets/frappe/nope.mp3", 404),
        ("GET", "/assets/frappe/sounds/", 404),
        ("GET", "/assets", 404),
        ("GET", "/protected/x", 404),
    ] {
        let res = send(&r, req(method, path).body(Body::empty()).unwrap()).await;
        assert_eq!(res.status, status, "{method} {path}");
        assert_eq!(res.header("content-type"), Some("text/html"), "{path}");
        assert!(
            res.body
                .ends_with("<hr><center>nginx</center>\r\n</body>\r\n</html>\r\n")
        );
    }
}

#[tokio::test]
async fn rewrite_slash_dan_html() {
    let (_s, r) = setup("rewrite").await;
    for (path, location) in [
        ("/desk/?a=b", "/desk?a=b"),
        ("/login.html", "/login"),
        ("/x/index.html", "/x"),
        ("/api/method/ping/", "/api/method/ping"),
        ("/desk%20x/", "/desk%20x"),
    ] {
        let res = send(&r, req("POST", path).body(Body::empty()).unwrap()).await;
        assert_eq!(res.status, 301, "{path}");
        assert_eq!(res.header("location"), Some(location), "{path}");
        assert_eq!(res.body.len(), 162);
    }
    // Path yang tidak cocok rewrite diteruskan ke siklus Frappe.
    let res = send(
        &r,
        req("GET", "/api/method/ping").body(Body::empty()).unwrap(),
    )
    .await;
    assert_eq!(res.body, r#"{"message":"pong"}"#);
    assert_eq!(
        res.header("referrer-policy"),
        Some("same-origin, strict-origin-when-cross-origin")
    );
}

#[tokio::test]
async fn file_publik_site() {
    let (_s, r) = setup("public").await;
    let res = send(&r, req("GET", "/files/a.txt").body(Body::empty()).unwrap()).await;
    assert_eq!(res.status, 200);
    assert_eq!(res.body, "halo");
    assert_eq!(res.header("content-type"), Some("text/plain"));
    assert!(res.header("content-disposition").is_none());
    let res = send(&r, req("GET", "/files/b.svg").body(Body::empty()).unwrap()).await;
    assert_eq!(res.header("content-disposition"), Some("attachment"));
    assert_eq!(res.header("content-type"), Some("image/svg+xml"));
}

/// SEC-3: nginx oracle (`@webserver`) menimpa `X-Forwarded-For` dengan `$remote_addr` sebelum Frappe, jadi
/// `auth.py:set_request_ip` tidak pernah melihat nilai klien. Lapisan Karat menimpanya untuk semua request yang
/// diteruskan ke siklus Frappe; `/socket.io` mendapat `$proxy_add_x_forwarded_for`.
#[tokio::test]
async fn x_forwarded_for_dari_klien_tidak_diteruskan() {
    use axum::extract::{ConnectInfo, Request};
    use axum::middleware;
    use std::net::SocketAddr;

    let (state, _r) = setup("xff").await;
    let echo = |req: Request| async move {
        let h = |n: &str| {
            req.headers()
                .get_all(n)
                .iter()
                .map(|v| v.to_str().unwrap().to_owned())
                .collect::<Vec<_>>()
                .join("|")
        };
        format!("xff={} remote={}", h("x-forwarded-for"), h("remote-addr"))
    };
    let router = axum::Router::new()
        .fallback(echo)
        .layer(middleware::from_fn_with_state(
            state.clone(),
            karat_http::nginx::front,
        ))
        .with_state(state);
    let call = |path: &'static str, peer: &'static str| {
        let router = router.clone();
        async move {
            let mut rq = req("GET", path)
                .header("x-forwarded-for", "6.6.6.6")
                .header("remote-addr", "7.7.7.7")
                .body(Body::empty())
                .unwrap();
            let peer: SocketAddr = peer.parse().unwrap();
            rq.extensions_mut().insert(ConnectInfo(peer));
            send(&router, rq).await.body
        }
    };
    assert_eq!(
        call("/api/method/login", "10.0.2.1:5000").await,
        "xff=10.0.2.1 remote=7.7.7.7"
    );
    // set_real_ip_from 127.0.0.1: proxy lokal tepercaya meneruskan alamat terakhir X-Forwarded-For.
    assert_eq!(
        call("/api/method/login", "127.0.0.1:5000").await,
        "xff=6.6.6.6 remote=7.7.7.7"
    );
    assert_eq!(
        call("/socket.io/?EIO=4", "10.0.2.1:5000").await,
        "xff=6.6.6.6, 10.0.2.1 remote=7.7.7.7"
    );
}
