//! The request cycle with clients that leave or are slow (M1 review findings RF2-2 and SEC-5).
//!
//! - RF2-2: upstream is WSGI (`frappe/app.py:application` under gunicorn), a request always completes
//!   (including `sync_database`) even if the client closes the connection. A handler future that is dropped must not
//!   cancel the request cycle.
//! - SEC-5: the oracle's nginx closes connections whose header or body is not complete after 60 seconds
//!   (`client_header_timeout`, `client_body_timeout`) and answers 504 if there is no response after
//!   `proxy_read_timeout 120`. The tests use short timeouts through `AppConfig::timeouts` and `serve_with`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use axum::body::Body;
use common::{SITE, SITE_CONFIG, req, send};
use karat_http::Timeouts;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tower::ServiceExt;

const SHORT: Timeouts = Timeouts {
    header_read: Duration::from_millis(400),
    client_body: Duration::from_millis(400),
    proxy_read: Duration::from_millis(400),
};

#[tokio::test]
async fn client_disconnect_does_not_cancel_request() {
    let r = common::router("transport-cancel").await;
    let request = req("GET", "/api/method/frappe.test.slow?ms=300&tag=cancel")
        .body(Body::empty())
        .unwrap();
    // The client gives up before the handler is done: hyper drops the response future.
    let gave_up = tokio::time::timeout(Duration::from_millis(50), r.clone().oneshot(request)).await;
    assert!(gave_up.is_err(), "the handler must not finish yet");
    assert!(
        common::slow_done("cancel", Duration::from_secs(5)).await,
        "the request must keep running to the end after the client leaves"
    );
}

#[tokio::test]
async fn slow_response_504_nginx_and_request_still_completes() {
    let (_, r) = common::setup_with("transport-proxy", SITE_CONFIG, SHORT).await;
    let started = Instant::now();
    let res = send(
        &r,
        req("GET", "/api/method/frappe.test.slow?ms=1200&tag=proxy")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert!(started.elapsed() < Duration::from_millis(1100));
    assert_eq!(res.status, 504);
    assert_eq!(res.header("content-type"), Some("text/html"));
    assert!(res.body.contains("<title>504 Gateway Time-out</title>"));
    assert_eq!(res.header("x-frame-options"), Some("SAMEORIGIN"));
    assert!(common::slow_done("proxy", Duration::from_secs(5)).await);

    // Responses within the limit are not affected.
    let res = send(
        &r,
        req("GET", "/api/method/frappe.test.slow?ms=10&tag=cepat")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(res.status, 200);
    assert_eq!(res.body, r#"{"message":"cepat"}"#);
}

/// A real server on a random port with a short header timeout.
async fn server(name: &str) -> (std::net::SocketAddr, tokio::sync::oneshot::Sender<()>) {
    let (_, router) = common::setup_with(name, SITE_CONFIG, SHORT).await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (stop_tx, stop_rx) = tokio::sync::oneshot::channel::<()>();
    tokio::spawn(karat_http::serve_with(
        vec![listener],
        router,
        SHORT.header_read,
        async move {
            let _ = stop_rx.await;
        },
    ));
    (addr, stop_tx)
}

/// Send `head`, then read until the server closes the connection (or `limit` runs out).
async fn send_partial(
    addr: std::net::SocketAddr,
    head: String,
    limit: Duration,
) -> (Vec<u8>, bool, Duration) {
    let mut s = tokio::net::TcpStream::connect(addr).await.unwrap();
    s.write_all(head.as_bytes()).await.unwrap();
    let started = Instant::now();
    let mut buf = Vec::new();
    let closed = tokio::time::timeout(limit, async {
        let mut chunk = [0u8; 4096];
        loop {
            match s.read(&mut chunk).await {
                Ok(0) | Err(_) => break,
                Ok(n) => buf.extend_from_slice(&chunk[..n]),
            }
        }
    })
    .await
    .is_ok();
    (buf, closed, started.elapsed())
}

#[tokio::test]
async fn incomplete_header_closed_without_response() {
    let (addr, _stop) = server("transport-header").await;
    let (got, closed, elapsed) = send_partial(
        addr,
        format!("GET /api/method/ping HTTP/1.1\r\nHost: {SITE}\r\n"),
        Duration::from_secs(5),
    )
    .await;
    assert!(closed, "the server must close the connection");
    assert!(elapsed >= Duration::from_millis(300), "{elapsed:?}");
    assert!(got.is_empty(), "nginx closes without a response: {got:?}");
}

#[tokio::test]
async fn incomplete_body_408_then_closed() {
    let (addr, _stop) = server("transport-body").await;
    let (got, closed, elapsed) = send_partial(
        addr,
        format!(
            "POST /api/method/ping HTTP/1.1\r\nHost: {SITE}\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: 100\r\n\r\na="
        ),
        Duration::from_secs(5),
    )
    .await;
    assert!(closed, "the server must close the connection");
    assert!(elapsed >= Duration::from_millis(300), "{elapsed:?}");
    let text = String::from_utf8_lossy(&got);
    assert!(text.starts_with("HTTP/1.1 408 "), "{text}");
    assert!(
        text.contains("<title>408 Request Time-out</title>"),
        "{text}"
    );
}

#[tokio::test]
async fn idle_keep_alive_closed() {
    let (addr, _stop) = server("transport-idle").await;
    let (got, closed, _) = send_partial(
        addr,
        format!("GET /api/method/ping HTTP/1.1\r\nHost: {SITE}\r\n\r\n"),
        Duration::from_secs(5),
    )
    .await;
    assert!(closed, "an idle keep-alive connection must be closed");
    let text = String::from_utf8_lossy(&got);
    assert!(text.starts_with("HTTP/1.1 200 "), "{text}");
    assert!(text.ends_with(r#"{"message":"pong"}"#), "{text}");
}

/// RF2-4 (NFR-3): shutdown waits for request cycles whose client has already left and for after-response work
/// (`Session.update`), like gunicorn's graceful shutdown over the request's `ClosingIterator`. Formerly `serve`
/// returned as soon as the connections were done and the runtime cancelled those tasks.
#[tokio::test]
async fn shutdown_waits_for_request_tasks_and_after_response() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    let (_state, router) = common::setup_with("transport-drain", SITE_CONFIG, SHORT).await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (stop_tx, stop_rx) = tokio::sync::oneshot::channel::<()>();
    let server = tokio::spawn(karat_http::serve_with(
        vec![listener],
        router,
        SHORT.header_read,
        async move {
            let _ = stop_rx.await;
        },
    ));

    // The client sends a slow request and then leaves before the response.
    let mut s = tokio::net::TcpStream::connect(addr).await.unwrap();
    s.write_all(
        format!(
            "GET /api/method/frappe.test.slow?ms=600&tag=drain HTTP/1.1\r\nHost: {SITE}\r\n\r\n"
        )
        .as_bytes(),
    )
    .await
    .unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    drop(s);

    // After-response work that is still running when the stop signal arrives.
    let after_done = Arc::new(AtomicBool::new(false));
    let flag = after_done.clone();
    karat_http::spawn_after_response(
        SITE,
        "Administrator",
        Box::pin(async move {
            tokio::time::sleep(Duration::from_millis(400)).await;
            flag.store(true, Ordering::SeqCst);
        }),
    );

    let _ = stop_tx.send(());
    server.await.unwrap().unwrap();
    assert!(
        after_done.load(Ordering::SeqCst),
        "serve must wait for after-response"
    );
    assert!(
        common::slow_done("drain", Duration::ZERO).await
            || common::slow_done("drain", Duration::from_millis(1)).await,
        "serve must wait for the request cycle whose client is already gone"
    );
}
