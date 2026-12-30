//! NFR-4 (review finding DOC-8): one span per request with site, user, method, duration, and number of queries,
//! also for requests answered by the nginx layer before the Frappe cycle. Without a DB (see `db_pipeline.rs` for
//! queries outside the request transaction and work after the response).

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use axum::body::Body;
use common::{LogCapture, req, send};

#[tokio::test]
async fn nginx_layer_span_contains_site() {
    let logs = LogCapture::global();
    let (state, router) = common::setup("observe-nginx", common::SITE_CONFIG).await;
    let public = state
        .sites
        .sites_path()
        .join(common::SITE)
        .join("public/files");
    std::fs::create_dir_all(&public).unwrap();
    std::fs::write(public.join("a.txt"), "halo").unwrap();

    let res = send(
        &router,
        req("GET", "/assets/frappe/tidak-ada.js")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(res.status, 404);
    let res = send(
        &router,
        req("GET", "/files/a.txt").body(Body::empty()).unwrap(),
    )
    .await;
    assert_eq!(res.status, 200);

    let spans = logs.spans("request", |s| {
        s["path"] == "/assets/frappe/tidak-ada.js" || s["path"] == "/files/a.txt"
    });
    assert_eq!(spans.len(), 2, "{spans:?}");
    for (span, path, status) in [
        (&spans[0], "/assets/frappe/tidak-ada.js", 404),
        (&spans[1], "/files/a.txt", 200),
    ] {
        assert_eq!(span["path"], path);
        assert_eq!(span["method"], "GET");
        assert_eq!(span["status"], status);
        assert_eq!(span["site"], common::SITE, "{span}");
        assert_eq!(span["queries"], 0);
        assert!(span["duration_ms"].is_number());
        // The oracle's nginx does not authenticate: the user is not guessed.
        assert!(span.get("user").is_none(), "{span}");
    }
}

#[tokio::test]
async fn frappe_cycle_span_contains_site_and_user() {
    let logs = LogCapture::global();
    let router = common::router("observe-pipeline").await;
    let res = send(
        &router,
        req("GET", "/api/method/frappe.test.echo?a=1")
            .header("x-test-user", "Administrator")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(res.status, 200);
    // Unknown site: the site is still recorded (Werkzeug 404), the user is empty.
    let res = send(
        &router,
        axum::http::Request::builder()
            .method("GET")
            .uri("/api/method/ping")
            .header("host", "tidak-ada.localhost")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(res.status, 404);

    let spans = logs.spans("request", |s| {
        s["path"] == "/api/method/frappe.test.echo" || s["path"] == "/api/method/ping"
    });
    assert_eq!(spans.len(), 2, "{spans:?}");
    assert_eq!(spans[0]["site"], common::SITE);
    assert_eq!(spans[0]["user"], "Administrator");
    assert_eq!(spans[0]["queries"], 0);
    assert_eq!(spans[1]["site"], "tidak-ada.localhost");
    assert!(spans[1].get("user").is_none());
}
