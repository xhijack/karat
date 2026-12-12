//! Sidebar modul dari DB nyata (FR-DESK-6 bagian, rencana M4 S6a N3 dan S6b N4): `get_module_sidebars` (termasuk
//! lapisan Custom Sidebar fixture v4, juga mode anchor milik user_perm2), `build_entity_module_map`,
//! `code_only_module_heirs`, tangga `canonical_shell`/`home_shell`, serta dock (`app_rail_host`, `dock`, `app_data`,
//! `studio_apps`) untuk Administrator, user_limited, user_perm, dan user_perm2 dibandingkan dengan korpus boot oracle
//! v4 `tests/data/boot-nav_<user>.json` (`tests/data/boot-nav-record.sh`), termasuk urutan key.
//!
//! Butuh DB pribadi berisi snapshot dan `var/apps` (`make karat-env`), bukan `karat_dev`:
//!
//! ```text
//! KARAT_DB=karat_x KARAT_SITES_DIR=var/sites-x scripts/karat-env.sh
//! KARAT_TEST_SITES=$PWD/var/sites-x cargo test -p karat-desk --test sidebar_db
//! ```
//!
//! Uji korpus hanya membaca. Uji lapisan dan cabang D-4 menulis baris di transaksi uji lalu me-rollback-nya. Tanpa
//! `KARAT_TEST_SITES` uji dilewati.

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

/// (berkas korpus, user).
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
        assets: repo_root().join("var/assets"),
        sites: PathBuf::new(),
    }));
    Some(ctx)
}

/// Selisih pertama dua nilai JSON, termasuk urutan key objek (boot dikirim apa adanya).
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

/// Hapus semua lapisan Custom Sidebar di transaksi uji. Fixture v4 punya lapisan situs dan user (handoff-s02.md), jadi
/// uji di luar korpus GET /desk yang butuh keadaan tanpa lapisan menghapusnya lebih dulu.
async fn without_layers(ctx: &mut Ctx) {
    for stmt in [
        "DELETE FROM `tabSidebar Item` WHERE `parenttype` = 'Custom Sidebar'",
        "DELETE FROM `tabCustom Sidebar`",
    ] {
        karat_db::execute(&mut ctx.db, stmt, &[]).await.unwrap();
    }
}

#[tokio::test]
async fn module_sidebars_sama_dengan_korpus() {
    // Temuan review G1 D-3: semua user dibandingkan penuh, termasuk hasil lapisan Custom Sidebar fixture v4 (lapisan
    // situs `kt4-layer-3` berlaku untuk semuanya). Pencacah memastikan tidak ada user yang terlewat.
    let mut compared = 0;
    for (file, user) in USERS {
        let Some(mut ctx) = ctx(user).await else {
            eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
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
        eprintln!("{file}: dibandingkan penuh ({layers} lapisan Custom Sidebar di snapshot)");
        compared += 1;
    }
    assert_eq!(compared, USERS.len(), "user yang dibandingkan penuh");
}

/// Sisipkan lapisan Custom Sidebar `name` (tanpa baris) di transaksi uji.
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

/// Sisipkan baris lapisan `layer` (kolom `Sidebar Item` yang disebut) di transaksi uji.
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
async fn lapisan_custom_sidebar() {
    let Some(mut ctx) = ctx("user_limited@example.com").await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    without_layers(&mut ctx).await;
    let mut nav = NavCtx::new(&ctx);
    let baseline = get_module_sidebars(&mut ctx, &mut nav).await.unwrap();
    let build = baseline["Build"].clone();
    assert_eq!(build["customized"], json!(0));
    let base_labels = labels(&build);
    assert!(base_labels.len() >= 2, "{base_labels:?}");

    // Lapisan milik user lain tidak berlaku: hasil sama dengan tanpa lapisan.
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
        "user_limited.module_sidebars (lapisan user lain)",
        &Json::Object(baseline.clone()),
        &Json::Object(ms),
    );

    // Lapisan user lama yang dikunci modul (tanpa `sidebar`, tanpa anchor): label menang, item pertama disembunyikan
    // lewat kunci tetap, dan satu tautan URL ditambahkan. Lapisan menyebut satu baris basis, jadi ia susunan utuh
    // (`layers.py:apply_layer`): baris yang disebut lebih dulu, sisanya di belakang.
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
    assert_eq!(labels(got), expected, "kunci {first_key}");
    ctx.db.rollback_and_chain().await.unwrap();
}

#[tokio::test]
async fn item_type_aturan_custom_d4() {
    let Some(mut ctx) = ctx("Administrator").await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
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

/// Pernyataan `tests/data/boot-nav-variants.sql` (satu per baris, tanpa komentar `--`).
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
async fn varian_sama_dengan_rekaman_oracle() {
    // Rekaman `boot-nav-variants-record.sh`: SQL varian dijalankan di transaksi oracle yang di-rollback. Di sini SQL
    // yang sama dijalankan di transaksi uji, lalu di-rollback juga.
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/boot-nav-variants.json");
    let recorded: Json = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let statements = variant_statements();
    assert!(statements.len() >= 10, "{statements:?}");
    // Rekaman varian memuat tiga user pertama (tanpa user_perm2).
    for &(file, user) in &USERS[..3] {
        let Some(mut ctx) = ctx(user).await else {
            eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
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
            &format!("varian.{file}.module_sidebars"),
            &expected["module_sidebars"],
            &Json::Object(ms.clone()),
        );
        let em = build_entity_module_map(&mut ctx, &ms).await.unwrap();
        assert_same(
            &format!("varian.{file}.entity_module"),
            &expected["entity_module"],
            &Json::Object(em.clone()),
        );
        let heirs = code_only_module_heirs(&mut ctx).await.unwrap();
        let (canonical, home) = canonical_shells(&mut ctx, &mut nav, &ms, &em, &heirs, None)
            .await
            .unwrap();
        assert_same(
            &format!("varian.{file}.canonical_shell"),
            &expected["canonical_shell"],
            &canonical_json(&canonical),
        );
        assert_eq!(
            json!(home),
            expected["home_shell"],
            "varian.{file}.home_shell"
        );
        ctx.db.rollback_and_chain().await.unwrap();
    }
}
