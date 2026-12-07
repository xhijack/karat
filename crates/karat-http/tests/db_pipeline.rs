//! Aturan commit/rollback akhir request (D-13, `frappe/app.py:sync_database`) terhadap DB nyata.
//!
//! Butuh DB pribadi, bukan `karat_dev`:
//!
//! ```text
//! KARAT_DB=karat_s1 KARAT_SITES_DIR=var/sites-s1 scripts/karat-env.sh
//! KARAT_TEST_SITES=$PWD/var/sites-s1 cargo test -p karat-http --test db_pipeline
//! ```
//!
//! Tanpa `KARAT_TEST_SITES` uji ini dilewati. Tabel `karat_probe` dibuat bila belum ada.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use axum::body::Body;
use axum::http::Request;
use karat_core::{BoxFuture, Ctx, ExcType, FrappeResult, Value};
use karat_http::{
    AppConfig, AppState, Args, MethodResult, MethodSpec, Registry, SessionLayer, WebMatch,
};
use std::path::PathBuf;
use std::sync::Arc;
use tower::ServiceExt;

const SITE: &str = "karat.localhost";

/// Lapisan sesi uji: semua request Guest, tanpa cookie (aturan transaksi tidak bergantung pada sesi).
struct GuestOnly;

impl SessionLayer for GuestOnly {
    fn resume<'a>(&'a self, _ctx: &'a mut Ctx) -> BoxFuture<'a, FrappeResult<()>> {
        Box::pin(async { Ok(()) })
    }
}

fn insert<'a>(ctx: &'a mut Ctx, args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let id = args.str("id").unwrap_or("").to_owned();
        karat_db::execute(
            &mut ctx.db,
            "insert into karat_probe (id) values (?)",
            &[Value::from(id.as_str())],
        )
        .await?;
        if args.truthy("commit_flag") {
            ctx.flags.commit = true;
        }
        if args.truthy("chain") {
            ctx.db.commit_and_chain().await?;
            karat_db::execute(
                &mut ctx.db,
                "insert into karat_probe (id) values (?)",
                &[Value::from(format!("{id}-2"))],
            )
            .await?;
        }
        if args.truthy("fail") {
            return Err(ctx.throw(ExcType::ValidationError, "gagal"));
        }
        Ok(Some(serde_json::json!(ctx.db.query_count())))
    })
}

/// Renderer website uji (`WebMatch::Any` wajib, `RegistryError::MissingWebRenderer`): halaman web D-4.
fn web_any<'a>(
    ctx: &'a mut Ctx,
) -> BoxFuture<'a, Result<axum::response::Response, karat_core::FrappeError>> {
    Box::pin(async move { Err(ctx.not_implemented("halaman web uji")) })
}

async fn setup() -> Option<(AppState, axum::Router)> {
    let sites = std::env::var("KARAT_TEST_SITES").ok()?;
    let mut reg = Registry::new();
    reg.session_layer(Arc::new(GuestOnly));
    reg.web(WebMatch::Any, web_any);
    reg.method(
        MethodSpec::new("frappe.karat_test.insert", insert)
            .kwargs()
            .allow_guest(),
    );
    let config = AppConfig {
        sites: PathBuf::from(sites),
        ..AppConfig::default()
    };
    let state = AppState::new(config, reg).unwrap();
    let site = state.sites.get(SITE).await.unwrap();
    let mut conn = site.pool.acquire().await.unwrap();
    karat_db::execute_conn(
        &mut conn,
        "create table if not exists karat_probe (id varchar(140) primary key)",
        &[],
    )
    .await
    .unwrap();
    let router = karat_http::app(state.clone(), Vec::new());
    Some((state, router))
}

async fn exists(state: &AppState, id: &str) -> bool {
    let site = state.sites.get(SITE).await.unwrap();
    let mut conn = site.pool.acquire().await.unwrap();
    let rows = karat_db::sql_conn(
        &mut conn,
        "select count(*) as n from karat_probe where id = ?",
        &[Value::from(id)],
    )
    .await
    .unwrap();
    rows[0]["n"] == Value::Int(1)
}

async fn call(router: &axum::Router, method: &str, query: &str) -> u16 {
    let req = Request::builder()
        .method(method)
        .uri(format!("/api/method/frappe.karat_test.insert?{query}"))
        .header("host", SITE)
        .body(Body::empty())
        .unwrap();
    router.clone().oneshot(req).await.unwrap().status().as_u16()
}

fn unique(tag: &str) -> String {
    format!(
        "{tag}-{}-{}",
        std::process::id(),
        karat_core::random::generate_hash(8).unwrap()
    )
}

#[tokio::test]
async fn commit_hanya_method_tak_aman_atau_flag() {
    let Some((state, router)) = setup().await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    let cases = [
        ("GET", "", false),
        ("QUERY", "", false),
        ("POST", "", true),
        ("PUT", "", true),
        ("DELETE", "", true),
        ("GET", "&commit_flag=1", true),
        ("POST", "&fail=1", false),
    ];
    for (method, extra, committed) in cases {
        let id = unique(method);
        let status = call(&router, method, &format!("id={id}{extra}")).await;
        assert_eq!(
            exists(&state, &id).await,
            committed,
            "{method}{extra} status {status}"
        );
    }
}

#[tokio::test]
async fn commit_and_chain_di_tengah_get() {
    let Some((state, router)) = setup().await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    let id = unique("chain");
    assert_eq!(call(&router, "GET", &format!("id={id}&chain=1")).await, 200);
    assert!(
        exists(&state, &id).await,
        "tulisan sebelum commit_and_chain tersimpan"
    );
    assert!(
        !exists(&state, &format!("{id}-2")).await,
        "tulisan sesudahnya ikut rollback GET"
    );
}
