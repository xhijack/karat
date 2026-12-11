//! Navigasi Desk dari DB nyata (FR-DESK-2/6, rencana M4 S5a): `DeskViews` (`page_info`, `allowed_reports`,
//! `workspaces`, `dashboards`) dan `get_desktop_page` per workspace untuk Administrator, user_limited, dan user_perm
//! dibandingkan dengan korpus oracle v3 `tests/data/{perm_deskviews,desktop_page}_<user>.json`
//! (`scripts/record-nav-corpus.sh`).
//!
//! Butuh DB pribadi berisi snapshot dan `var/apps` (`make karat-env`), bukan `karat_dev`:
//!
//! ```text
//! KARAT_DB=karat_x KARAT_SITES_DIR=var/sites-x scripts/karat-env.sh
//! KARAT_TEST_SITES=$PWD/var/sites-x cargo test -p karat-desk --test nav_db
//! ```
//!
//! Hanya membaca; transaksi uji di-rollback. Tanpa `KARAT_TEST_SITES` uji dilewati.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::{AppFiles, Ctx, RequestHead, SystemClock};
use karat_desk::nav::{DeskViews, NavCtx, desktop_page};
use karat_http::ServerPaths;
use serde_json::{Map, Value as Json, json};
use std::path::PathBuf;
use std::sync::Arc;

const SITE: &str = "karat.localhost";

/// (berkas korpus, user).
const USERS: [(&str, &str); 3] = [
    ("administrator", "Administrator"),
    ("user_limited", "user_limited@example.com"),
    ("user_perm", "user_perm@example.com"),
];

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn corpus(name: &str) -> Json {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data")
        .join(name);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    serde_json::from_str(&text).unwrap()
}

async fn ctx(user: &str) -> Option<Ctx> {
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
    ctx.set_user(user, Some("System User".into()));
    ctx.ext.insert(Arc::new(ServerPaths {
        apps: AppFiles::new(repo_root().join("var/apps")),
        assets: repo_root().join("var/assets"),
        sites: PathBuf::new(),
    }));
    Some(ctx)
}

/// Selisih pertama dua nilai JSON, termasuk urutan key objek (boot dan respons dikirim apa adanya).
fn first_diff(path: &str, a: &Json, b: &Json) -> Option<String> {
    match (a, b) {
        (Json::Object(x), Json::Object(y)) => {
            let kx: Vec<&String> = x.keys().collect();
            let ky: Vec<&String> = y.keys().collect();
            if kx != ky {
                return Some(format!("{path}: key {kx:?} != {ky:?}"));
            }
            x.iter()
                .find_map(|(k, v)| first_diff(&format!("{path}.{k}"), v, &y[k]))
        }
        (Json::Array(x), Json::Array(y)) => {
            if x.len() != y.len() {
                return Some(format!("{path}: panjang {} != {}", x.len(), y.len()));
            }
            x.iter()
                .zip(y)
                .enumerate()
                .find_map(|(i, (v, w))| first_diff(&format!("{path}[{i}]"), v, w))
        }
        (Json::Number(x), Json::Number(y)) if x.as_f64() == y.as_f64() => None,
        _ if a == b => None,
        _ => Some(format!("{path}: {a} != {b}")),
    }
}

#[tokio::test]
async fn deskviews_sama_dengan_korpus() {
    for (file, user) in USERS {
        let Some(mut ctx) = ctx(user).await else {
            eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
            return;
        };
        let expected = corpus(&format!("perm_deskviews_{file}.json"));
        let mut nav = NavCtx::new(&ctx);
        let views = DeskViews::build_entities(&mut ctx, &mut nav).await.unwrap();
        let mut boot = Map::new();
        views.add_to_boot(&mut boot);
        let got = Json::Object(boot);
        if let Some(d) = first_diff(file, &expected["keys"], &got) {
            panic!("{d}");
        }
    }
}

#[tokio::test]
async fn desktop_page_sama_dengan_korpus() {
    for (file, user) in USERS {
        let Some(mut ctx) = ctx(user).await else {
            eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
            return;
        };
        let expected = corpus(&format!("desktop_page_{file}.json"));
        let Json::Object(pages) = &expected["pages"] else {
            panic!("korpus {file} tanpa pages");
        };
        assert!(!pages.is_empty());
        for (name, exp) in pages {
            let page = json!({"name": name, "title": name, "public": 1});
            let got = desktop_page::desktop_page(&mut ctx, &page).await;
            if exp["status"] != json!(200) {
                // Workspace privat user lain (fixture v4 `KT Private-user_limited@example.com` untuk user_perm):
                // `desktop.py:get_desktop_page` -> `workspace.py:has_permission` False -> `frappe.throw(...,
                // PermissionError)`; korpus merekam status dan `exc_type`.
                let err = got.expect_err(&format!("{file} {name}: oracle {}", exp["status"]));
                assert_eq!(
                    json!(err.http_status_code()),
                    exp["status"],
                    "{file} {name}"
                );
                assert_eq!(
                    json!(err.exc.name()),
                    exp["body"]["exc_type"],
                    "{file} {name}"
                );
                continue;
            }
            let got = got.unwrap();
            if let Some(d) = first_diff(&format!("{file}/{name}"), &exp["body"]["message"], &got) {
                panic!("{d}");
            }
        }
    }
}

#[tokio::test]
async fn is_item_allowed_per_jenis() {
    let Some(mut ctx) = ctx("user_limited@example.com").await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    let mut nav = NavCtx::new(&ctx);
    // `desk/utils.py:is_item_allowed`: workspace lewat get_workspaces, page lewat allowed_pages dan
    // restricted_pages, help/url selalu, jenis lain tidak.
    let cases = [
        ("Build", "Workspace", true),
        ("Users", "workspace", false),
        ("desktop", "Page", true),
        ("permission-manager", "page", false),
        ("x", "URL", true),
        ("x", "help", true),
        ("x", "lain", false),
        ("KT Simple", "DocType", true),
        ("Tidak Ada", "DocType", false),
        ("Permitted Documents For User", "Report", false),
        ("Tidak Ada", "Dashboard", false),
    ];
    for (name, ty, want) in cases {
        assert_eq!(
            nav.is_item_allowed(&mut ctx, name, ty).await.unwrap(),
            want,
            "{name} {ty}"
        );
    }
    // Administrator: workspace tetap disaring, jenis lain selalu boleh.
    let Some(mut admin) = self::ctx("Administrator").await else {
        return;
    };
    let mut nav = NavCtx::new(&admin);
    assert!(
        !nav.is_item_allowed(&mut admin, "Tidak Ada", "workspace")
            .await
            .unwrap()
    );
    assert!(
        nav.is_item_allowed(&mut admin, "Tidak Ada", "doctype")
            .await
            .unwrap()
    );
}
