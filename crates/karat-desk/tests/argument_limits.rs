//! An argument with JSON text above the size limit (DEV-82) is answered with `JSONDecodeError`: it is not replaced
//! by a fallback value, and no query runs. The router is called in-process; its DB server is a fake that closes
//! every connection, so a request that gets past this check fails with another error, and its Error Log is not
//! written.

#![allow(clippy::unwrap_used)]

use axum::body::Body;
use axum::http::Request;
use karat_core::limits::JSON_VALUES;
use karat_core::{BoxFuture, Ctx, FrappeResult};
use karat_http::{AppConfig, AppState, Registry};
use std::sync::Arc;
use tower::ServiceExt;

struct Administrator;

impl karat_http::SessionLayer for Administrator {
    fn resume<'a>(&'a self, ctx: &'a mut Ctx) -> BoxFuture<'a, FrappeResult<()>> {
        ctx.set_user("Administrator", Some("System User".into()));
        Box::pin(async { Ok(()) })
    }
}

async fn app(dir: &std::path::Path) -> axum::Router {
    let db = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = db.local_addr().unwrap().port();
    tokio::spawn(async move { while db.accept().await.is_ok() {} });
    let write = |p: &str, text: &str| {
        let p = dir.join(p);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    };
    write(
        "sites/common_site_config.json",
        // `redis_cache` is not a URL: no invalidation bus, which would drop the L1 entries of the test on every failed
        // connect.
        &format!(
            r#"{{"db_host":"127.0.0.1","db_port":{port},"default_site":"test.localhost","redis_cache":"tanpa-bus"}}"#
        ),
    );
    write(
        "sites/test.localhost/site_config.json",
        r#"{"db_name":"karat_nodb","db_password":"x"}"#,
    );
    write("apps/frappe/frappe/__init__.py", "");
    let mut reg = Registry::new();
    karat_desk::register(&mut reg);
    reg.session_layer(Arc::new(Administrator));
    let config = AppConfig {
        sites: dir.join("sites"),
        assets: dir.join("assets").into(),
        apps: dir.join("apps"),
        ..AppConfig::default()
    };
    let state = AppState::new(config, reg).unwrap();
    let site = state.sites.get("test.localhost").await.unwrap();
    karat_db::singles::prime(&site, karat_core::SingleDoc::new("System Settings"));
    karat_db::singles::prime(&site, karat_core::SingleDoc::new("OAuth Settings"));
    karat_db::globals::prime_installed_apps(&site, vec!["frappe".into()]);
    karat_http::app(state, Vec::new())
}

#[tokio::test]
async fn json_argument_over_limit_is_an_error() {
    let dir = std::env::temp_dir().join(format!("karat-argumen-{}", std::process::id()));
    let app = app(&dir).await;
    let form = "application/x-www-form-urlencoded";
    let over = format!("[0{}]", ",0".repeat(JSON_VALUES));
    let assign = "/api/method/frappe.desk.form.assign_to";
    let mut got = Vec::new();
    for (method, uri, content_type, body) in [
        // `get_request_form_data`: the `data` field, and a raw body.
        (
            "POST",
            "/api/resource/ToDo".to_owned(),
            form,
            format!("data={over}"),
        ),
        (
            "PUT",
            "/api/resource/ToDo/x".to_owned(),
            form,
            format!("data={over}"),
        ),
        (
            "PUT",
            "/api/resource/ToDo/x".to_owned(),
            "text/plain",
            over.clone(),
        ),
        (
            "POST",
            format!("{assign}.add_multiple"),
            form,
            format!("name={over}"),
        ),
        (
            "POST",
            format!("{assign}.remove_multiple"),
            form,
            format!("doctype=ToDo&names={over}"),
        ),
    ] {
        let req = Request::builder()
            .method(method)
            .uri(&uri)
            .header("host", "test.localhost")
            .header("accept", "application/json")
            .header("content-type", content_type)
            .body(Body::from(body))
            .unwrap();
        let res = app.clone().oneshot(req).await.unwrap();
        let status = res.status().as_u16();
        let body = axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap();
        let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
        got.push((
            uri,
            status,
            body["exc_type"].as_str().unwrap_or_default().to_owned(),
        ));
    }
    let _ = std::fs::remove_dir_all(&dir);
    for (uri, status, exc) in got {
        assert_eq!((status, exc.as_str()), (500, "JSONDecodeError"), "{uri}");
    }
}
