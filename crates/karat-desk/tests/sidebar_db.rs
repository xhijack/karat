//! Module sidebar from a real DB (part of FR-DESK-6, plan M4 S6a N3 and S6b N4): `get_module_sidebars` (including
//! the Custom Sidebar layers of fixture v4, also the anchor mode of user_perm2), `build_entity_module_map`,
//! `code_only_module_heirs`, the `canonical_shell`/`home_shell` ladder, and the dock (`app_rail_host`, `dock`,
//! `app_data`, `studio_apps`) for Administrator, user_limited, user_perm, and user_perm2 are compared with the
//! oracle boot corpus v4 `tests/data/boot-nav_<user>.json` (`tests/data/boot-nav-record.sh`), including key order.
//!
//! Needs a private DB with the snapshot and `var/apps` (`make karat-env`), not `karat_dev`:
//!
//! ```text
//! KARAT_DB=karat_x KARAT_SITES_DIR=var/sites-x scripts/karat-env.sh
//! KARAT_TEST_SITES=$PWD/var/sites-x cargo test -p karat-desk --test sidebar_db
//! ```
//!
//! The corpus tests only read. The tests of layers and D-4 branches write rows in a test transaction and roll it
//! back. Without `KARAT_TEST_SITES` the tests are skipped.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::{AppFiles, Ctx, ExcType, RequestHead, SystemClock, Value};
use karat_desk::nav::NavCtx;
use karat_desk::nav::apps::{get_app_data, studio_apps};
use karat_desk::nav::dock::DockCtx;
use karat_desk::nav::shells::{canonical_json, canonical_shells};
use karat_desk::nav::sidebar::{
    D4_CUSTOM_RULE, build_entity_module_map, code_only_module_heirs, get_module_sidebars,
};
use karat_http::ServerPaths;
use serde_json::{Map, Value as Json, json};
use std::path::PathBuf;
use std::sync::Arc;

const SITE: &str = "karat.localhost";

/// (corpus file, user).
const USERS: [(&str, &str); 4] = [
    ("administrator", "Administrator"),
    ("user_limited", "user_limited@example.com"),
    ("user_perm", "user_perm@example.com"),
    ("user_perm2", "user_perm2@example.com"),
];

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn corpus(file: &str) -> Json {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data")
        .join(format!("boot-nav_{file}.json"));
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

/// The first difference between two JSON values, including object key order (boot is sent as is).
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

fn assert_same(label: &str, expected: &Json, got: &Json) {
    if let Some(d) = first_diff(label, expected, got) {
        panic!("{d}");
    }
}

async fn count(ctx: &mut Ctx, sql: &str) -> i64 {
    let rows = karat_db::sql(&mut ctx.db, sql, &[]).await.unwrap();
    rows.first()
        .and_then(|r| r.get("n"))
        .and_then(|v| v.to_json().as_i64())
        .unwrap()
}

/// Delete all Custom Sidebar layers in the test transaction. Fixture v4 has site and user layers (handoff-s02.md),
/// so tests outside the GET /desk corpus that need a state without layers delete them first.
async fn without_layers(ctx: &mut Ctx) {
    for stmt in [
        "DELETE FROM `tabSidebar Item` WHERE `parenttype` = 'Custom Sidebar'",
        "DELETE FROM `tabCustom Sidebar`",
    ] {
        karat_db::execute(&mut ctx.db, stmt, &[]).await.unwrap();
    }
}

#[tokio::test]
async fn module_sidebars_match_corpus() {
    // Review G1 finding D-3: all users are compared in full, including the result of the Custom Sidebar layers of
    // fixture v4 (the site layer `kt4-layer-3` applies to all of them). A counter makes sure that no user is left out.
    let mut compared = 0;
    for (file, user) in USERS {
        let Some(mut ctx) = ctx(user).await else {
            eprintln!("KARAT_TEST_SITES is not set, skipped");
            return;
        };
        let layers = count(&mut ctx, "SELECT COUNT(*) AS n FROM `tabCustom Sidebar`").await;
        let expected = corpus(file);
        let keys = &expected["keys"];
        let mut nav = NavCtx::new(&ctx);

        let heirs = code_only_module_heirs(&mut ctx).await.unwrap();
        let heirs_json: Map<String, Json> =
            heirs.iter().map(|(m, h)| (m.clone(), json!(h))).collect();
        assert_same(
            &format!("{file}.code_only_module_heirs"),
            &keys["code_only_module_heirs"],
            &Json::Object(heirs_json),
        );

        let ms = get_module_sidebars(&mut ctx, &mut nav).await.unwrap();
        assert_same(
            &format!("{file}.module_sidebars"),
            &keys["module_sidebars"],
            &Json::Object(ms.clone()),
        );

        let em = build_entity_module_map(&mut ctx, &ms).await.unwrap();
        assert_same(
            &format!("{file}.entity_module"),
            &keys["entity_module"],
            &Json::Object(em.clone()),
        );

        let (canonical, home) = canonical_shells(
            &mut ctx,
            &mut nav,
            &ms,
            &em,
            &heirs,
            expected["default_workspace"].as_str(),
        )
        .await
        .unwrap();
        assert_same(
            &format!("{file}.canonical_shell"),
            &keys["canonical_shell"],
            &canonical_json(&canonical),
        );
        assert_eq!(json!(home), keys["home_shell"], "{file}.home_shell");

        let mut dock = DockCtx::load(&mut ctx).await.unwrap();
        let mounts = dock.mounted_apps(&mut ctx).await.unwrap();
        let mounts: Map<String, Json> = mounts.into_iter().map(|(k, v)| (k, json!(v))).collect();
        assert_same(
            &format!("{file}.app_rail_host"),
            &keys["app_rail_host"],
            &Json::Object(mounts),
        );
        let rails = dock.resolve_dock(&mut ctx, &mut nav).await.unwrap();
        assert_same(&format!("{file}.dock"), &keys["dock"], &Json::Object(rails));
        let app_data = get_app_data(&mut ctx, &mut nav, &mut dock).await.unwrap();
        assert_same(
            &format!("{file}.app_data"),
            &keys["app_data"],
            &json!(app_data),
        );
        let studio = studio_apps(&mut ctx).await.unwrap();
        assert_same(
            &format!("{file}.studio_apps"),
            &keys["studio_apps"],
            &json!(studio),
        );
        eprintln!("{file}: compared in full ({layers} Custom Sidebar layers in the snapshot)");
        compared += 1;
    }
    assert_eq!(compared, USERS.len(), "users compared in full");
}

/// Insert the Custom Sidebar layer `name` (without rows) in the test transaction.
async fn insert_layer(
    ctx: &mut Ctx,
    name: &str,
    module: &str,
    sidebar: Option<&str>,
    user: &str,
    label: &str,
) {
    karat_db::execute(
        &mut ctx.db,
        "INSERT INTO `tabCustom Sidebar` (`name`, `creation`, `modified`, `modified_by`, `owner`, `docstatus`, \
         `idx`, `module`, `sidebar`, `user`, `label`) VALUES (?, NOW(6), NOW(6), 'Administrator', 'Administrator', \
         0, 0, ?, ?, ?, ?)",
        &[
            Value::from(name),
            Value::from(module),
            sidebar.map_or(Value::Null, Value::from),
            Value::from(user),
            Value::from(label),
        ],
    )
    .await
    .unwrap();
}

/// Insert a row of the layer `layer` (the `Sidebar Item` columns that are named) in the test transaction.
async fn insert_layer_row(ctx: &mut Ctx, layer: &str, idx: i64, fields: &[(&str, Value)]) {
    let mut cols = vec![
        "name",
        "creation",
        "modified",
        "modified_by",
        "owner",
        "docstatus",
        "idx",
    ];
    cols.extend(["parent", "parenttype", "parentfield"]);
    let mut marks = vec![
        "?",
        "NOW(6)",
        "NOW(6)",
        "'Administrator'",
        "'Administrator'",
        "0",
        "?",
    ];
    marks.extend(["?", "'Custom Sidebar'", "'sidebar_items'"]);
    let mut values = vec![
        Value::from(format!("{layer}-{idx}")),
        Value::from(idx),
        Value::from(layer),
    ];
    for (c, v) in fields {
        cols.push(c);
        marks.push("?");
        values.push(v.clone());
    }
    let cols: Vec<String> = cols.iter().map(|c| format!("`{c}`")).collect();
    let sql = format!(
        "INSERT INTO `tabSidebar Item` ({}) VALUES ({})",
        cols.join(", "),
        marks.join(", ")
    );
    karat_db::execute(&mut ctx.db, &sql, &values).await.unwrap();
}

fn labels(sidebar: &Json) -> Vec<String> {
    sidebar["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["label"].as_str().unwrap_or_default().to_owned())
        .collect()
}

#[tokio::test]
async fn custom_sidebar_layers() {
    let Some(mut ctx) = ctx("user_limited@example.com").await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    without_layers(&mut ctx).await;
    let mut nav = NavCtx::new(&ctx);
    let baseline = get_module_sidebars(&mut ctx, &mut nav).await.unwrap();
    let build = baseline["Build"].clone();
    assert_eq!(build["customized"], json!(0));
    let base_labels = labels(&build);
    assert!(base_labels.len() >= 2, "{base_labels:?}");

    // A layer of another user does not apply: the result equals the one without layers.
    insert_layer(
        &mut ctx,
        "s6b-uji-lain",
        "Build",
        None,
        "user_perm@example.com",
        "Lain",
    )
    .await;
    let mut nav = NavCtx::new(&ctx);
    let ms = get_module_sidebars(&mut ctx, &mut nav).await.unwrap();
    assert_same(
        "user_limited.module_sidebars (layer of another user)",
        &Json::Object(baseline.clone()),
        &Json::Object(ms),
    );

    // An old user layer that is keyed by module (without `sidebar`, without anchor): the label wins, the first item is
    // hidden by its fixed key, and one URL link is added. The layer names one base row, so it is a complete
    // arrangement (`layers.py:apply_layer`): the rows it names come first, the rest after them.
    insert_layer(
        &mut ctx,
        "s6b-uji-lapisan",
        "Build",
        None,
        "user_limited@example.com",
        "Build Saya",
    )
    .await;
    let first = &build["items"][0];
    let first_key = karat_desk::nav::keys::item_key(first.as_object().unwrap());
    insert_layer_row(
        &mut ctx,
        "s6b-uji-lapisan",
        1,
        &[
            ("key", Value::from(first_key.clone())),
            ("type", Value::from("Link")),
            ("hidden", Value::from(1)),
            ("overrides", Value::from("[\"hidden\"]")),
        ],
    )
    .await;
    insert_layer_row(
        &mut ctx,
        "s6b-uji-lapisan",
        2,
        &[
            ("type", Value::from("Link")),
            ("link_type", Value::from("URL")),
            ("url", Value::from("https://example.com/s6b")),
            ("label", Value::from("Situs S6b")),
            ("added", Value::from(1)),
        ],
    )
    .await;
    let mut nav = NavCtx::new(&ctx);
    let ms = get_module_sidebars(&mut ctx, &mut nav).await.unwrap();
    let got = &ms["Build"];
    assert_eq!(got["label"], json!("Build Saya"), "{got}");
    assert_eq!(got["customized"], json!(1));
    let mut expected = vec!["Situs S6b".to_owned()];
    expected.extend_from_slice(&base_labels[1..]);
    assert_eq!(labels(got), expected, "key {first_key}");
    ctx.db.rollback_and_chain().await.unwrap();
}

#[tokio::test]
async fn item_type_custom_rule_d4() {
    let Some(mut ctx) = ctx("Administrator").await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    without_layers(&mut ctx).await;
    karat_db::execute(
        &mut ctx.db,
        "UPDATE `tabSidebar Item Type` SET `permission_rule` = 'Custom' WHERE `name` = 'Report'",
        &[],
    )
    .await
    .unwrap();
    let mut nav = NavCtx::new(&ctx);
    let err = get_module_sidebars(&mut ctx, &mut nav).await.unwrap_err();
    assert!(err.exc.is_a(ExcType::NotImplementedError), "{err:?}");
    assert!(err.message.contains(D4_CUSTOM_RULE), "{}", err.message);
    ctx.db.rollback_and_chain().await.unwrap();
}

/// The statements of `tests/data/boot-nav-variants.sql` (one per line, without `--` comments).
fn variant_statements() -> Vec<String> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/boot-nav-variants.sql");
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with("--"))
        .map(|l| l.trim_end_matches(';').to_owned())
        .collect()
}

#[tokio::test]
async fn variants_match_oracle_recording() {
    // Recording of `boot-nav-variants-record.sh`: the variant SQL ran in an oracle transaction that was rolled back.
    // Here the same SQL runs in the test transaction, which is rolled back too.
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/boot-nav-variants.json");
    let recorded: Json = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let statements = variant_statements();
    assert!(statements.len() >= 10, "{statements:?}");
    // The variant recording holds the first three users (without user_perm2).
    for &(file, user) in &USERS[..3] {
        let Some(mut ctx) = ctx(user).await else {
            eprintln!("KARAT_TEST_SITES is not set, skipped");
            return;
        };
        let expected = &recorded["users"][file];
        assert_eq!(expected["user"], json!(user));
        for stmt in &statements {
            karat_db::execute(&mut ctx.db, stmt, &[]).await.unwrap();
        }
        let mut nav = NavCtx::new(&ctx);
        let ms = get_module_sidebars(&mut ctx, &mut nav).await.unwrap();
        assert_same(
            &format!("variant.{file}.module_sidebars"),
            &expected["module_sidebars"],
            &Json::Object(ms.clone()),
        );
        let em = build_entity_module_map(&mut ctx, &ms).await.unwrap();
        assert_same(
            &format!("variant.{file}.entity_module"),
            &expected["entity_module"],
            &Json::Object(em.clone()),
        );
        let heirs = code_only_module_heirs(&mut ctx).await.unwrap();
        let (canonical, home) = canonical_shells(&mut ctx, &mut nav, &ms, &em, &heirs, None)
            .await
            .unwrap();
        assert_same(
            &format!("variant.{file}.canonical_shell"),
            &expected["canonical_shell"],
            &canonical_json(&canonical),
        );
        assert_eq!(
            json!(home),
            expected["home_shell"],
            "variant.{file}.home_shell"
        );
        ctx.db.rollback_and_chain().await.unwrap();
    }
}
