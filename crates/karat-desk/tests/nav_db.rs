//! Desk navigation from a real DB (FR-DESK-2/6, plan M4 S5a): `DeskViews` (`page_info`, `allowed_reports`,
//! `workspaces`, `dashboards`) and `get_desktop_page` per workspace for Administrator, user_limited, and user_perm
//! are compared with the oracle corpus v3 `tests/data/{perm_deskviews,desktop_page}_<user>.json`
//! (`scripts/record-nav-corpus.sh`).
//!
//! Needs a private DB with the snapshot and `var/apps` (`make karat-env`), not `karat_dev`:
//!
//! ```text
//! KARAT_DB=karat_x KARAT_SITES_DIR=var/sites-x scripts/karat-env.sh
//! KARAT_TEST_SITES=$PWD/var/sites-x cargo test -p karat-desk --test nav_db
//! ```
//!
//! Read only; test transactions are rolled back. Without `KARAT_TEST_SITES` the tests are skipped.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::{AppFiles, Ctx, RequestHead, SystemClock};
use karat_desk::nav::{DeskViews, NavCtx, desktop_page};
use karat_http::ServerPaths;
use serde_json::{Map, Value as Json, json};
use std::path::PathBuf;
use std::sync::Arc;

const SITE: &str = "karat.localhost";

/// (corpus file, user).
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
        assets: repo_root().join("var/assets").into(),
        sites: PathBuf::new(),
    }));
    Some(ctx)
}

/// The first difference between two JSON values, including object key order (boot and responses are sent as is).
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
                return Some(format!("{path}: length {} != {}", x.len(), y.len()));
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
async fn deskviews_match_corpus() {
    for (file, user) in USERS {
        let Some(mut ctx) = ctx(user).await else {
            eprintln!("KARAT_TEST_SITES is not set, skipped");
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
async fn desktop_page_matches_corpus() {
    for (file, user) in USERS {
        let Some(mut ctx) = ctx(user).await else {
            eprintln!("KARAT_TEST_SITES is not set, skipped");
            return;
        };
        let expected = corpus(&format!("desktop_page_{file}.json"));
        let Json::Object(pages) = &expected["pages"] else {
            panic!("corpus {file} without pages");
        };
        assert!(!pages.is_empty());
        for (name, exp) in pages {
            let page = json!({"name": name, "title": name, "public": 1});
            let got = desktop_page::desktop_page(&mut ctx, &page).await;
            if exp["status"] != json!(200) {
                // Private workspace of another user (fixture v4 `KT Private-user_limited@example.com` for user_perm):
                // `desktop.py:get_desktop_page` -> `workspace.py:has_permission` False -> `frappe.throw(...,
                // PermissionError)`; the corpus records the status and `exc_type`.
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
async fn is_item_allowed_per_kind() {
    let Some(mut ctx) = ctx("user_limited@example.com").await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let mut nav = NavCtx::new(&ctx);
    // `desk/utils.py:is_item_allowed`: workspaces through get_workspaces, pages through allowed_pages and
    // restricted_pages, help/url always, other kinds never.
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
    // Administrator: workspaces are still filtered, other kinds are always allowed.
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

/// Review G1 D-2: `desktop.py:get_workspaces` without N+1 per page. Upstream reads Workspace documents through
/// `get_cached_doc`; Karat reads the role children of all workspaces in one query and `get_blocked_modules` once,
/// so the number of queries does not grow with the number of pages. The only per-item part left is
/// `get_shown_customization` (4 queries per Custom Workspace, not per page). Before the fix: ±10 queries per page
/// (`get_doc` of the parent + 7 child tables, `blocked_modules`, `Custom Role`). Review G2 A-5: a workspace with a
/// custom module (a `Module Def` outside `modules.txt`) does not add one `Module Def` query per page;
/// `get_module_placement` uses `get_value(cache=True)` (once per module per request). One workspace with a custom
/// module vs all other workspaces with a custom module: the number of queries is the same.
#[tokio::test]
async fn get_workspaces_custom_modules_without_query_per_page() {
    let Some(mut ctx) = ctx("Administrator").await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    NavCtx::new(&ctx).workspaces(&mut ctx).await.unwrap();
    for m in ["ZZ Mod A", "ZZ Mod B"] {
        karat_db::sql(
            &mut ctx.db,
            "INSERT INTO `tabModule Def` (`name`, `module_name`, `custom`, `app_name`) VALUES (?, ?, 1, 'karat_fixtures')",
            &[m.into(), m.into()],
        )
        .await
        .unwrap();
    }
    let measure = async |ctx: &mut Ctx, sql: &str| {
        karat_db::sql(&mut ctx.db, sql, &[]).await.unwrap();
        let counter = karat_db::QueryCounter::new();
        let mut nav = NavCtx::new(ctx);
        ctx.db.start_recording();
        let w = counter
            .clone()
            .scope(async { nav.workspaces(ctx).await.unwrap() })
            .await;
        let module_def = ctx
            .db
            .stop_recording()
            .into_iter()
            .filter(|e| {
                matches!(e, karat_core::tx::TxEvent::Statement { sql, .. } if sql.contains("`tabModule Def`"))
            })
            .count();
        (counter.get(), module_def, w.pages.len())
    };
    let one = measure(
        &mut ctx,
        "UPDATE `tabWorkspace` SET `module` = 'ZZ Mod A' WHERE `name` = 'Build'",
    )
    .await;
    let all = measure(
        &mut ctx,
        "UPDATE `tabWorkspace` SET `module` = 'ZZ Mod B' WHERE `public` = 1",
    )
    .await;
    ctx.db.rollback_and_chain().await.unwrap();
    eprintln!("one custom module {one:?}, all {all:?}");
    assert!(all.2 >= 10, "{all:?}");
    assert_eq!(one.1, 1, "Module Def is read once: {one:?}");
    assert_eq!(all.1, 1, "Module Def is read once per module: {all:?}");
    assert_eq!(
        one.0, all.0,
        "the number of queries grows with the number of workspaces: {one:?} vs {all:?}"
    );
}

#[tokio::test]
async fn get_workspaces_without_query_per_page() {
    for (_, user) in USERS {
        let Some(mut ctx) = ctx(user).await else {
            eprintln!("KARAT_TEST_SITES is not set, skipped");
            return;
        };
        // Warm the site caches that do not depend on the page (meta, installed_apps, active domains).
        NavCtx::new(&ctx).workspaces(&mut ctx).await.unwrap();
        let mut counts = Vec::new();
        for table in ["tabWorkspace", "tabCustom Workspace"] {
            let rows = karat_db::sql(
                &mut ctx.db,
                &format!("SELECT COUNT(*) AS n FROM `{table}`"),
                &[],
            )
            .await
            .unwrap();
            counts.push(rows[0].get("n").and_then(|v| v.as_i64()).unwrap());
        }
        let (total, customized) = (counts[0], counts[1]);
        let counter = karat_db::QueryCounter::new();
        let mut nav = NavCtx::new(&ctx);
        ctx.db.start_recording();
        let w = counter
            .clone()
            .scope(async { nav.workspaces(&mut ctx).await.unwrap() })
            .await;
        let statements: Vec<String> = ctx
            .db
            .stop_recording()
            .into_iter()
            .filter_map(|e| match e {
                karat_core::tx::TxEvent::Statement { sql, .. } => Some(sql),
                _ => None,
            })
            .collect();
        let n = i64::try_from(counter.get()).unwrap();
        eprintln!(
            "{user}: {n} queries, {total} workspaces, {customized} Custom Workspaces, {} pages",
            w.pages.len()
        );
        assert!(
            total >= 10,
            "the v4 fixture has >= 10 workspaces, got {total}"
        );
        // Active domains, `get_all("Workspace")`, names of Custom Workspaces, roles of all workspaces, `block_modules`,
        // the check for `Custom Role` with `page`; plus 4 per Custom Workspace.
        let bound = 6 + 4 * customized;
        let dump = statements.join("\n");
        assert!(
            n <= bound,
            "{user}: {n} queries > {bound} for {total} workspaces (is the N+1 per page back?):\n{dump}"
        );
        let blocked = statements
            .iter()
            .filter(|s| s.contains("`tabBlock Module`"))
            .count();
        assert!(
            blocked <= 1,
            "{user}: block_modules read {blocked} times:\n{dump}"
        );
    }
}
