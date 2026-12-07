//! Siklus request terhadap klien yang pergi atau lambat (temuan review M1 RF2-2 dan SEC-5).
//!
//! - RF2-2: upstream adalah WSGI (`frappe/app.py:application` di bawah gunicorn), request selalu selesai
//!   (termasuk `sync_database`) walau klien memutus koneksi. Future handler yang di-drop tidak boleh
//!   membatalkan siklus request.
//! - SEC-5: nginx oracle menutup koneksi yang header atau body-nya tidak lengkap setelah 60 detik
//!   (`client_header_timeout`, `client_body_timeout`) dan menjawab 504 bila respons belum ada setelah
//!   `proxy_read_timeout 120`. Uji memakai batas waktu pendek lewat `AppConfig::timeouts` dan `serve_with`.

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
async fn klien_pergi_tidak_membatalkan_request() {
    let r = common::router("transport-cancel").await;
    let request = req("GET", "/api/method/frappe.test.slow?ms=300&tag=cancel")
        .body(Body::empty())
        .unwrap();
    // Klien menyerah sebelum handler selesai: hyper men-drop future respons.
    let gave_up = tokio::time::timeout(Duration::from_millis(50), r.clone().oneshot(request)).await;
    assert!(gave_up.is_err(), "handler belum boleh selesai");
    assert!(
        common::slow_done("cancel", Duration::from_secs(5)).await,
        "request harus tetap berjalan sampai selesai setelah klien pergi"
    );
}

#[tokio::test]
async fn respons_lambat_504_nginx_dan_request_tetap_selesai() {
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

    // Respons di bawah batas tidak terpengaruh.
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

/// Server nyata di port acak dengan batas header pendek.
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

/// Kirim `head`, lalu baca sampai koneksi ditutup server (atau `limit` habis).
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
async fn header_tidak_lengkap_ditutup_tanpa_respons() {
    let (addr, _stop) = server("transport-header").await;
    let (got, closed, elapsed) = send_partial(
        addr,
        format!("GET /api/method/ping HTTP/1.1\r\nHost: {SITE}\r\n"),
        Duration::from_secs(5),
    )
    .await;
    assert!(closed, "koneksi harus ditutup server");
    assert!(elapsed >= Duration::from_millis(300), "{elapsed:?}");
    assert!(got.is_empty(), "nginx menutup tanpa respons: {got:?}");
}

#[tokio::test]
async fn body_tidak_lengkap_408_lalu_ditutup() {
    let (addr, _stop) = server("transport-body").await;
    let (got, closed, elapsed) = send_partial(
        addr,
        format!(
            "POST /api/method/ping HTTP/1.1\r\nHost: {SITE}\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: 100\r\n\r\na="
        ),
        Duration::from_secs(5),
    )
    .await;
    assert!(closed, "koneksi harus ditutup server");
    assert!(elapsed >= Duration::from_millis(300), "{elapsed:?}");
    let text = String::from_utf8_lossy(&got);
    assert!(text.starts_with("HTTP/1.1 408 "), "{text}");
    assert!(
        text.contains("<title>408 Request Time-out</title>"),
        "{text}"
    );
}

#[tokio::test]
async fn keep_alive_menganggur_ditutup() {
    let (addr, _stop) = server("transport-idle").await;
    let (got, closed, _) = send_partial(
        addr,
        format!("GET /api/method/ping HTTP/1.1\r\nHost: {SITE}\r\n\r\n"),
        Duration::from_secs(5),
    )
    .await;
    assert!(closed, "koneksi keep-alive menganggur harus ditutup");
    let text = String::from_utf8_lossy(&got);
    assert!(text.starts_with("HTTP/1.1 200 "), "{text}");
    assert!(text.ends_with(r#"{"message":"pong"}"#), "{text}");
}

/// RF2-4 (NFR-3): shutdown menunggu siklus request yang klien-nya sudah pergi dan pekerjaan after-response
/// (`Session.update`), seperti graceful shutdown gunicorn atas `ClosingIterator` request. Dulu `serve` kembali
/// segera setelah koneksi selesai dan runtime membatalkan task itu.
#[tokio::test]
async fn shutdown_menunggu_task_request_dan_after_response() {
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

    // Klien mengirim request lambat lalu pergi sebelum respons.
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

    // Pekerjaan after-response yang masih berjalan saat sinyal berhenti datang.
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
        "serve harus menunggu after-response"
    );
    assert!(
        common::slow_done("drain", Duration::ZERO).await
            || common::slow_done("drain", Duration::from_millis(1)).await,
        "serve harus menunggu siklus request yang klien-nya sudah pergi"
    );
}
