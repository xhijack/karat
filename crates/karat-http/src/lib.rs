//! Router, API v1 dan v2, method registry, static, upload.
//!
//! M0: hanya `/api/method/ping`. Acuan: `frappe/__init__.py::ping`
//! (`@whitelist(allow_guest=True)`, mengembalikan `"pong"`) dan
//! `frappe/handler.py` yang membungkus hasil method ke `{"message": ...}`.

use axum::{
    Json, Router,
    extract::Request,
    middleware::{self, Next},
    response::Response,
    routing::get,
};
use serde_json::{Value, json};
use std::time::Instant;
use tracing::{Instrument, field::Empty};

/// Router HTTP Karat.
pub fn router() -> Router {
    Router::new()
        .route("/api/method/ping", get(ping).post(ping))
        .layer(middleware::from_fn(trace_request))
}

/// NFR-4: satu span per request. `site`, `user`, dan `queries` diisi mulai M1/M2
/// (resolusi site, session, DB); sampai itu kosong/0.
async fn trace_request(req: Request, next: Next) -> Response {
    let span = tracing::info_span!(
        "request",
        method = %req.method(),
        path = %req.uri().path(),
        site = Empty,
        user = Empty,
        queries = 0u64,
        status = Empty,
        duration_ms = Empty,
    );
    let started = Instant::now();
    let res = next.run(req).instrument(span.clone()).await;
    let elapsed = started.elapsed();
    span.record("status", res.status().as_u16());
    span.record("duration_ms", elapsed.as_secs_f64() * 1000.0);
    tracing::info!(parent: &span, "request");
    res
}

/// Layani `router()` di `listener` sampai `shutdown` selesai, lalu tunggu
/// request yang sedang berjalan (NFR-3).
pub async fn serve<F>(listener: tokio::net::TcpListener, shutdown: F) -> std::io::Result<()>
where
    F: std::future::Future<Output = ()> + Send + 'static,
{
    axum::serve(listener, router())
        .with_graceful_shutdown(shutdown)
        .await
}

async fn ping() -> Json<Value> {
    Json(json!({ "message": "pong" }))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use axum::body::{Body, to_bytes};
    use axum::http::{Request, StatusCode};
    use tower::ServiceExt;

    #[tokio::test]
    async fn ping_returns_pong() {
        let res = router()
            .oneshot(
                Request::get("/api/method/ping")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let body = to_bytes(res.into_body(), 1024).await.unwrap();
        let v: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(v, json!({ "message": "pong" }));
    }
}
