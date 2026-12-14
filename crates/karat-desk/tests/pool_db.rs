//! Regresi RF2-1: satu request tidak boleh memegang dua koneksi pool. Cache Single dan `installed_apps` yang
//! dingin dibaca lewat transaksi request (`database/database.py:Database.get_singles_dict` memakai `frappe.db`
//! milik request), jadi `/login` dan `/desk` tetap jalan dengan pool berisi satu koneksi, dan request paralel
//! dengan cache dingin tidak saling menunggu sampai `acquire_timeout`.
//!
//! Butuh DB pribadi berisi snapshot dan `var/apps` + `var/assets` (`make karat-env`), bukan `karat_dev`:
//!
//! ```text
//! KARAT_DB=karat_fx KARAT_SITES_DIR=var/sites-karat_fx scripts/karat-env.sh
//! KARAT_TEST_SITES=$PWD/var/sites-karat_fx cargo test -p karat-desk --test pool_db
//! ```
//!
//! Tanpa `KARAT_TEST_SITES` uji dilewati. Login Administrator menulis `tabSessions` dan `tabUser` di DB itu.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use axum::body::{Body, to_bytes};
use axum::http::Request;
use karat_http::{AppConfig, AppState, Registry};
use std::path::PathBuf;
use std::time::Duration;
use tower::ServiceExt;

const SITE: &str = "karat.localhost";

/// Jauh di bawah `karat_db::ACQUIRE_TIMEOUT` (30 detik): request yang menunggu koneksi kedua gagal di sini.
const LIMIT: Duration = Duration::from_secs(20);

/// Uji di file ini tidak boleh berjalan bersamaan (login Administrator menulis baris `tabUser` yang sama).
static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Router lengkap seperti `karat serve` (tanpa realtime) dengan state baru, jadi semua cache site dingin.
fn router(max_connections: u32) -> Option<axum::Router> {
    let sites = std::env::var("KARAT_TEST_SITES").ok()?;
    let mut reg = Registry::new();
    karat_sdk::register(&mut reg);
    karat_auth::register(&mut reg);
    karat_meta::register(&mut reg);
    karat_desk::register(&mut reg);
    // Seperti `karat-cli`: jembatan permission (kanban form meta, `handle_does_not_exist_error`).
    reg.perm_bridge(std::sync::Arc::new(karat_perm::Bridge));
    // M5 S10: antrean job seperti komposisi `karat-cli` (boot memanggil `is_job_enqueued`).
    karat_jobs::install(&mut reg, karat_jobs::JobsBackend::Inline, 1).unwrap();
    let config = AppConfig {
        sites: PathBuf::from(sites),
        assets: repo_root().join("var/assets"),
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
        .expect("request macet menunggu koneksi pool kedua (RF2-1)")
}

fn get(uri: &str, cookie: Option<&str>) -> Request<Body> {
    let mut b = Request::builder().uri(uri).header("host", SITE);
    if let Some(c) = cookie {
        b = b.header("cookie", c);
    }
    b.body(Body::empty()).unwrap()
}

#[tokio::test]
async fn login_dan_desk_cache_dingin_dengan_satu_koneksi() {
    let Some(router) = router(1) else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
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
async fn login_paralel_cache_dingin_tidak_saling_menunggu() {
    let Some(router) = router(2) else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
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
