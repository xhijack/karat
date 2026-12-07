//! Cache meta tanpa atribut `added` dari dashboard (gaps V14, docs/m2/meta.md 2.5): `frappe.get_meta` menyimpan meta
//! ke cache sebelum `FormMeta.load_dashboard` memutasi baris `links`.
//!
//! Butuh DB pribadi berisi snapshot dan `var/apps`:
//!
//! ```text
//! KARAT_TEST_SITES=$PWD/var/sites-karat_m2s01 cargo test -p karat-meta --test meta_cache_added
//! ```

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::{Ctx, RequestHead, SystemClock};
use std::path::PathBuf;
use std::sync::Arc;

const SITE: &str = "karat.localhost";

async fn ctx() -> Option<Ctx> {
    let sites = std::env::var("KARAT_TEST_SITES").ok()?;
    let sites = karat_db::Sites::new(PathBuf::from(sites));
    let site = sites.get(SITE).await.unwrap();
    let ss = karat_db::singles::get_detached(&site, "System Settings")
        .await
        .unwrap();
    let mut ctx = Ctx::new(
        site,
        RequestHead::for_test("GET", "/api/method/x", &[]),
        Arc::new(SystemClock),
        ss,
    );
    ctx.set_user("Administrator", Some("System User".into()));
    // Kanban form meta lewat `PermBridge` (dipasang pipeline di produksi).
    ctx.ext
        .insert(Arc::new(karat_perm::Bridge) as Arc<dyn karat_http::PermBridge>);
    Some(ctx)
}

/// gaps V14, meta.md 2.5: meta di cache (`frappe.get_meta`, REST v2 meta) disimpan sebelum `load_dashboard`, jadi baris
/// `links` tanpa `added`; form meta (`getdoctype`) dengan `added`.
#[tokio::test]
async fn meta_cache_tanpa_added_dari_dashboard() {
    let Some(mut ctx) = ctx().await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    let apps = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../var/apps");
    if !apps.join("frappe/frappe/modules.txt").exists() {
        eprintln!("var/apps tidak ada, dilewati");
        return;
    }
    ctx.ext.insert(Arc::new(karat_http::ServerPaths {
        apps: karat_core::AppFiles::new(apps),
        assets: PathBuf::new(),
        sites: PathBuf::new(),
    }));
    let form = karat_meta::get_form_meta(&mut ctx, "User").await.unwrap();
    assert!(!form.meta.links.is_empty());
    assert!(form.meta.links.iter().all(|l| l.get("added").is_some()));
    let meta = karat_meta::get_meta(&mut ctx, "User").await.unwrap();
    assert_eq!(meta.links.len(), form.meta.links.len());
    assert!(meta.links.iter().all(|l| l.get("added").is_none()));
}
