//! Regression RF2-1: one request must not hold two pool connections. The cold Single cache and `installed_apps`
//! are read through the request transaction (`database/database.py:Database.get_singles_dict` uses the request's
//! `frappe.db`), so `/login` and `/desk` still work with a pool of one connection, and parallel requests
//! with cold caches do not wait for each other until `acquire_timeout`.
//!
//! Needs a private DB with the snapshot and `var/apps` + `var/assets` (`make karat-env`), not `karat_dev`:
//!
//! ```text
//! KARAT_DB=karat_fx KARAT_SITES_DIR=var/sites-karat_fx scripts/karat-env.sh
//! KARAT_TEST_SITES=$PWD/var/sites-karat_fx cargo test -p karat-desk --test pool_db
//! ```
//!
//! Without `KARAT_TEST_SITES` the tests are skipped. The Administrator login writes `tabSessions` and `tabUser` in
//! that DB.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use axum::body::{Body, to_bytes};
use axum::http::Request;
use karat_http::{AppConfig, AppState, Registry};
use std::path::PathBuf;
use std::time::Duration;
use tower::ServiceExt;

const SITE: &str = "karat.localhost";

/// Far below `karat_db::ACQUIRE_TIMEOUT` (30 seconds): a request that waits for a second connection fails here.
const LIMIT: Duration = Duration::from_secs(20);

/// The tests in this file must not run at the same time (the Administrator login writes the same `tabUser` row).
static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Full router as in `karat serve` (without realtime) with a new state, so all site caches are cold.
fn router(max_connections: u32) -> Option<axum::Router> {
    let sites = std::env::var("KARAT_TEST_SITES").ok()?;
    let mut reg = Registry::new();
    karat_sdk::register(&mut reg);
    karat_auth::register(&mut reg);
    karat_meta::register(&mut reg);
    karat_desk::register(&mut reg);
    // As in `karat-cli`: the permission bridge (kanban in form meta, `handle_does_not_exist_error`).
    reg.perm_bridge(std::sync::Arc::new(karat_perm::Bridge));
    // M5 S10: the job queue as in the composition of `karat-cli` (boot calls `is_job_enqueued`).
    karat_jobs::install(&mut reg, karat_jobs::JobsBackend::Inline, 1).unwrap();
    let config = AppConfig {
        sites: PathBuf::from(sites),
        assets: repo_root().join("var/assets").into(),
        apps: repo_root().join("var/apps"),
        db_max_connections: max_connections,
        ..AppConfig::default()
    };
    let state = AppState::new(config, reg).unwrap();
    Some(karat_http::app(state, vec![karat_desk::routes()]))
}

struct Res {
    status: u16,
    sid: Option<String>,
    body: String,
}

async fn send(router: &axum::Router, req: Request<Body>) -> Res {
    let fut = async {
        let res = router.clone().oneshot(req).await.unwrap();
        let status = res.status().as_u16();
        let sid = res.headers().get_all("set-cookie").iter().find_map(|v| {
            v.to_str()
                .ok()?
                .strip_prefix("sid=")?
                .split(';')
                .next()
                .filter(|s| !s.is_empty() && *s != "Guest")
                .map(str::to_owned)
        });
        let body = to_bytes(res.into_body(), 16 << 20).await.unwrap();
        Res {
            status,
            sid,
            body: String::from_utf8_lossy(&body).into_owned(),
        }
    };
    tokio::time::timeout(LIMIT, fut)
        .await
        .expect("the request is stuck waiting for a second pool connection (RF2-1)")
}

fn get(uri: &str, cookie: Option<&str>) -> Request<Body> {
    let mut b = Request::builder().uri(uri).header("host", SITE);
    if let Some(c) = cookie {
        b = b.header("cookie", c);
    }
    b.body(Body::empty()).unwrap()
}

#[tokio::test]
async fn login_and_desk_cold_cache_with_one_connection() {
    let Some(router) = router(1) else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let _serial = SERIAL.lock().await;

    let res = send(&router, get("/login", None)).await;
    assert_eq!(res.status, 200, "{}", res.body);

    let res = send(
        &router,
        Request::builder()
            .method("POST")
            .uri("/api/method/login")
            .header("host", SITE)
            .header("content-type", "application/json")
            .body(Body::from(r#"{"usr":"Administrator","pwd":"admin"}"#))
            .unwrap(),
    )
    .await;
    assert_eq!(res.status, 200, "{}", res.body);
    let sid = res.sid.expect("cookie sid");

    let res = send(&router, get("/desk", Some(&format!("sid={sid}")))).await;
    assert_eq!(res.status, 200, "{}", &res.body[..res.body.len().min(500)]);
    assert!(res.body.contains("frappe.boot"));
}

#[tokio::test]
async fn parallel_login_cold_cache_without_mutual_waiting() {
    let Some(router) = router(2) else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let _serial = SERIAL.lock().await;
    let tasks: Vec<_> = (0..8)
        .map(|_| {
            let router = router.clone();
            tokio::spawn(async move { send(&router, get("/login", None)).await.status })
        })
        .collect();
    for t in tasks {
        assert_eq!(t.await.unwrap(), 200);
    }
}
