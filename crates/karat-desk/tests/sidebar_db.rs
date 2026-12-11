//! Sidebar modul dari DB nyata (FR-DESK-6 bagian, rencana M4 S6a N3): `get_module_sidebars`,
//! `build_entity_module_map`, `code_only_module_heirs`, dan tangga `canonical_shell`/`home_shell` untuk
//! Administrator, user_limited, dan user_perm dibandingkan dengan korpus boot oracle v3
//! `tests/data/boot-nav_<user>.json` (`tests/data/boot-nav-record.sh`), termasuk urutan key.
//!
//! Butuh DB pribadi berisi snapshot dan `var/apps` (`make karat-env`), bukan `karat_dev`:
//!
//! ```text
//! KARAT_DB=karat_x KARAT_SITES_DIR=var/sites-x scripts/karat-env.sh
//! KARAT_TEST_SITES=$PWD/var/sites-x cargo test -p karat-desk --test sidebar_db
//! ```
//!
//! Uji korpus hanya membaca. Uji cabang D-4 menulis baris di transaksi uji lalu me-rollback-nya. Tanpa
//! `KARAT_TEST_SITES` uji dilewati.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::{AppFiles, Ctx, ExcType, RequestHead, SystemClock, Value};
use karat_desk::nav::NavCtx;
use karat_desk::nav::shells::{canonical_json, canonical_shells};
use karat_desk::nav::sidebar::{
    D4_CUSTOM_RULE, D4_LAYERS, build_entity_module_map, code_only_module_heirs, get_module_sidebars,
};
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

/// Hapus semua lapisan Custom Sidebar di transaksi uji (jalur lapisan milik S6b N4). Fixture v4 punya lapisan situs
/// dan user (handoff-s02.md), jadi uji di luar korpus GET /desk menghapusnya lebih dulu supaya tetap berlaku di v3
/// dan v4.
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
    for (file, user) in USERS {
        let Some(mut ctx) = ctx(user).await else {
            eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
            return;
        };
        let layers = count(&mut ctx, "SELECT COUNT(*) AS n FROM `tabCustom Sidebar`").await;
        let expected = corpus(file);
        let keys = &expected["keys"];
        let mut nav = NavCtx::new(&ctx);

        let ms = match get_module_sidebars(&mut ctx, &mut nav).await {
            // Korpus v3 tanpa lapisan dibandingkan penuh. Bila snapshot memuat lapisan yang berlaku untuk user ini
            // (fixture v4), korpus GET /desk memuat hasil lapisan dan Karat menjawab D-4 sampai S6b N4 memasang
            // `nav/layers.rs`; S6b menjadikan cabang ini perbandingan penuh. Keadaan tanpa lapisan tetap
            // dibandingkan penuh di `varian_sama_dengan_rekaman_oracle`.
            Err(e) if layers > 0 && e.message.contains(D4_LAYERS) => {
                eprintln!(
                    "{file}: {layers} lapisan Custom Sidebar, D-4 sampai S6b N4: {}",
                    e.message
                );
                continue;
            }
            r => r.unwrap(),
        };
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

        let heirs = code_only_module_heirs(&mut ctx).await.unwrap();
        let heirs_json: Map<String, Json> =
            heirs.iter().map(|(m, h)| (m.clone(), json!(h))).collect();
        assert_same(
            &format!("{file}.code_only_module_heirs"),
            &keys["code_only_module_heirs"],
            &Json::Object(heirs_json),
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
    }
}

#[tokio::test]
async fn lapisan_custom_sidebar_d4() {
    let Some(mut ctx) = ctx("user_limited@example.com").await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    without_layers(&mut ctx).await;
    // Lapisan user lama yang dikunci modul (tanpa `sidebar`): berlaku untuk setiap shell modul Build.
    karat_db::execute(
        &mut ctx.db,
        "INSERT INTO `tabCustom Sidebar` (`name`, `creation`, `modified`, `modified_by`, `owner`, `docstatus`, \
         `idx`, `module`, `user`) VALUES ('s6a-uji-lapisan', NOW(6), NOW(6), 'Administrator', 'Administrator', 0, \
         0, 'Build', ?)",
        &[Value::from("user_limited@example.com")],
    )
    .await
    .unwrap();
    let mut nav = NavCtx::new(&ctx);
    let err = get_module_sidebars(&mut ctx, &mut nav).await.unwrap_err();
    assert!(err.exc.is_a(ExcType::NotImplementedError), "{err:?}");
    assert!(err.message.contains(D4_LAYERS), "{}", err.message);
    assert!(err.message.contains("s6a-uji-lapisan"), "{}", err.message);
    ctx.db.rollback_and_chain().await.unwrap();

    // Lapisan milik user lain tidak berlaku: hasil sama dengan tanpa lapisan.
    without_layers(&mut ctx).await;
    let mut nav = NavCtx::new(&ctx);
    let baseline = get_module_sidebars(&mut ctx, &mut nav).await.unwrap();
    assert!(baseline.contains_key("Build"), "{:?}", baseline.keys());
    karat_db::execute(
        &mut ctx.db,
        "INSERT INTO `tabCustom Sidebar` (`name`, `creation`, `modified`, `modified_by`, `owner`, `docstatus`, \
         `idx`, `module`, `user`) VALUES ('s6a-uji-lapisan', NOW(6), NOW(6), 'Administrator', 'Administrator', 0, \
         0, 'Build', 'user_perm@example.com')",
        &[],
    )
    .await
    .unwrap();
    let mut nav = NavCtx::new(&ctx);
    let ms = get_module_sidebars(&mut ctx, &mut nav).await.unwrap();
    assert_same(
        "user_limited.module_sidebars (lapisan user lain)",
        &Json::Object(baseline),
        &Json::Object(ms),
    );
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
    for (file, user) in USERS {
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
