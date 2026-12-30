//! Meta from a real DB compared byte for byte with the oracle output (`get_meta_bundle`, orjson), plus
//! `get_parent_dt` and user settings (FR-META-1, FR-META-4).
//!
//! Needs a private DB with the snapshot and the app sources in `var/apps` (`make karat-env`), not `karat_dev`:
//!
//! ```text
//! KARAT_DB=karat_s4 KARAT_SITES_DIR=var/sites-s4 scripts/karat-env.sh
//! KARAT_TEST_SITES=$PWD/var/sites-s4 cargo test -p karat-meta --test meta_db
//! ```
//!
//! Without `KARAT_TEST_SITES` (or without `var/apps`) these tests are skipped. The fixtures are generated with
//! `tests/data/gen_bundle_fixtures.py`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::json::orjson_dumps;
use karat_core::{AppFiles, Ctx, RequestHead, SystemClock};
use karat_http::ServerPaths;
use serde_json::Value as Json;
use std::path::PathBuf;
use std::sync::Arc;

const SITE: &str = "karat.localhost";

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

async fn ctx() -> Option<Ctx> {
    let sites = std::env::var("KARAT_TEST_SITES").ok()?;
    let apps = repo_root().join("var/apps");
    if !apps.join("frappe/frappe/modules.txt").exists() {
        eprintln!("var/apps does not exist, skipped");
        return None;
    }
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
    // Kanban and `masked_fields` of form meta through `PermBridge` (installed by the pipeline in production).
    ctx.ext
        .insert(Arc::new(karat_perm::Bridge) as Arc<dyn karat_http::PermBridge>);
    ctx.ext.insert(Arc::new(ServerPaths {
        apps: AppFiles::new(apps),
        assets: repo_root().join("var/assets").into(),
        sites: PathBuf::new(),
    }));
    Some(ctx)
}

fn fixture(name: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data")
        .join(format!("bundle.{}.oracle.json", name.replace(' ', "_")));
    std::fs::read_to_string(path).unwrap()
}

#[tokio::test]
async fn meta_bundle_matches_oracle() {
    let Some(mut ctx) = ctx().await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    for name in [
        "KT Simple",
        "Page",
        "KT Parent",
        "DocShare",
        "User Type",
        "Web Page",
    ] {
        let bundle = karat_meta::get_meta_bundle(&mut ctx, name).await.unwrap();
        let got = orjson_dumps(&Json::Array(bundle));
        let want = fixture(name);
        if got != want {
            let at = got
                .bytes()
                .zip(want.bytes())
                .position(|(a, b)| a != b)
                .unwrap_or(got.len().min(want.len()));
            let lo = at.saturating_sub(80);
            panic!(
                "{name}: differs at byte {at}\nkarat:  {}\noracle: {}",
                got.get(lo..(at + 80).min(got.len())).unwrap_or(""),
                want.get(lo..(at + 80).min(want.len())).unwrap_or("")
            );
        }
        // The second time from the form meta cache: same result.
        let again = karat_meta::get_meta_bundle(&mut ctx, name).await.unwrap();
        assert_eq!(
            orjson_dumps(&Json::Array(again)),
            want,
            "{name} from the cache"
        );
    }
    ctx.db.rollback_and_chain().await.unwrap();
}

#[tokio::test]
async fn meta_and_parent_dt() {
    let Some(mut ctx) = ctx().await else {
        return;
    };
    let meta = karat_meta::get_meta(&mut ctx, "kt simple").await.unwrap();
    // Name from the DB (case-insensitive collation).
    assert_eq!(meta.name, "KT Simple");
    assert_eq!(meta.fields.len(), 10);
    assert_eq!(
        meta.get_field("secret_note").unwrap().get_int("permlevel"),
        1
    );
    assert!(!meta.istable());
    assert_eq!(meta.is_large_table, Some(false));
    assert!(meta.valid_columns().contains(&"posting_date".to_owned()));
    assert!(!meta.valid_columns().contains(&"column_break_1".to_owned()));

    assert!(karat_meta::is_table(&mut ctx, "KT Child").await.unwrap());
    assert!(!karat_meta::is_table(&mut ctx, "kt child").await.unwrap());
    assert_eq!(
        karat_meta::get_parent_dt(&mut ctx, "KT Child")
            .await
            .unwrap(),
        "KT Parent"
    );
    // The newest Table DocField that points to Has Role (creation DESC).
    assert_eq!(
        karat_meta::get_parent_dt(&mut ctx, "Has Role")
            .await
            .unwrap(),
        "Sidebar"
    );
    assert_eq!(
        karat_meta::get_parent_dt(&mut ctx, "KT Simple")
            .await
            .unwrap(),
        ""
    );

    let err = karat_meta::get_meta(&mut ctx, "KT Nope").await.unwrap_err();
    assert_eq!(err.to_string(), "DocType KT Nope not found");

    // Special doctype: without is_large_table, the custom field DocPerm-impersonate is still there.
    let docperm = karat_meta::get_meta(&mut ctx, "DocPerm").await.unwrap();
    assert_eq!(docperm.is_large_table, None);
    assert!(docperm.get_field("impersonate").unwrap().is_custom_field());
    ctx.db.rollback_and_chain().await.unwrap();
}

#[tokio::test]
async fn user_settings_merge_in_process() {
    let Some(mut ctx) = ctx().await else {
        return;
    };
    use karat_meta::user_settings::{HASH, get_user_settings, save};
    let dt = "karat-meta-uji-user-settings";
    // The hash `_user_settings` is in the Karat Redis (S13): drop what an earlier run left.
    let field = format!("{dt}::Administrator");
    ctx.site.cache.hdel(HASH, &[&field]).await.unwrap();
    assert_eq!(get_user_settings(&mut ctx, dt, false).await.unwrap(), "{}");
    let r = save(&mut ctx, dt, r#"{"updated_on": "x", "last_view": "List"}"#)
        .await
        .unwrap();
    assert_eq!(
        r,
        serde_json::json!({"updated_on": "x", "last_view": "List"})
    );
    save(
        &mut ctx,
        dt,
        r#"{"updated_on": "y", "List": {"filters": []}}"#,
    )
    .await
    .unwrap();
    assert_eq!(
        get_user_settings(&mut ctx, dt, false).await.unwrap(),
        r#"{"updated_on": "y", "last_view": "List", "List": {"filters": []}}"#
    );
    let all = karat_meta::user_settings::entries(&ctx.site).await.unwrap();
    assert!(all.iter().any(|(k, _)| k == &field));
    ctx.site.cache.hdel(HASH, &[&field]).await.unwrap();
    ctx.db.rollback_and_chain().await.unwrap();
}

/// Customisations (Custom Field, Property Setter, Custom DocPerm) inside a test transaction that is rolled back: no
/// permanent change in the DB. The oracle has no customisation rows, so the result is checked against the rules of
/// `Meta.process` (meta §2.1-§2.2), not against a fixture.
#[tokio::test]
async fn customization_in_transaction() {
    let Some(mut ctx) = ctx().await else {
        return;
    };
    let inserts: [&str; 5] = [
        "INSERT INTO `tabCustom Field` (name, creation, modified, owner, modified_by, idx, dt, label, \
         fieldname, insert_after, fieldtype) VALUES ('KT Simple-karat_cf', '2026-12-07 00:00:00', \
         '2026-12-07 00:00:00', 'Administrator', 'Administrator', 0, 'KT Simple', 'Karat CF', 'karat_cf', \
         'qty', 'Data')",
        "INSERT INTO `tabProperty Setter` (name, creation, modified, owner, modified_by, doctype_or_field, \
         doc_type, field_name, property, property_type, value) VALUES ('KT Simple-title-label', \
         '2026-12-07 00:00:00', '2026-12-07 00:00:00', 'Administrator', 'Administrator', 'DocField', \
         'KT Simple', 'title', 'label', 'Data', 'Judul')",
        "INSERT INTO `tabProperty Setter` (name, creation, modified, owner, modified_by, doctype_or_field, \
         doc_type, property, property_type, value) VALUES ('KT Simple-main-sort_order', \
         '2026-12-07 00:00:00', '2026-12-07 00:00:00', 'Administrator', 'Administrator', 'DocType', \
         'KT Simple', 'sort_order', 'Select', 'ASC')",
        "INSERT INTO `tabProperty Setter` (name, creation, modified, owner, modified_by, doctype_or_field, \
         doc_type, property, property_type, value) VALUES ('KT Simple-main-quick_entry', \
         '2026-12-07 00:00:00', '2026-12-07 00:00:00', 'Administrator', 'Administrator', 'DocType', \
         'KT Simple', 'quick_entry', 'Check', '1')",
        "INSERT INTO `tabCustom DocPerm` (name, creation, modified, owner, modified_by, parent, role, \
         permlevel, `read`, `write`) VALUES ('karat-cdp-1', '2026-12-07 00:00:00', '2026-12-07 00:00:00', \
         'Administrator', 'Administrator', 'KT Simple', 'KT User', 0, 1, 0)",
    ];
    for sql in inserts {
        karat_db::execute(&mut ctx.db, sql, &[]).await.unwrap();
    }

    let meta = karat_meta::get_meta_uncached(&mut ctx, "KT Simple")
        .await
        .unwrap();
    let names: Vec<&str> = meta.fields.iter().filter_map(|f| f.fieldname()).collect();
    assert_eq!(&names[..4], ["title", "qty", "karat_cf", "rate"]);
    let idx: Vec<i64> = meta.fields.iter().map(|f| f.get_int("idx")).collect();
    assert_eq!(idx, (1..=11).collect::<Vec<i64>>());

    let cf = meta.get_field("karat_cf").unwrap();
    let cf_json = cf.to_json(true);
    let keys: Vec<&str> = cf_json.keys().map(String::as_str).collect();
    assert_eq!(keys.first(), Some(&"doctype"));
    assert_eq!(cf_json["doctype"], "DocField");
    // Columns that only DocField has (e.g. `in_filter`) do not exist in Custom Field: filled with None and then absent.
    assert!(!cf_json.contains_key("in_filter"));
    assert_eq!(
        &keys[keys.len() - 4..],
        ["is_custom_field", "parent", "parentfield", "parenttype"]
    );

    assert_eq!(
        meta.get_field("title").unwrap().get_str("label"),
        Some("Judul")
    );
    // DocType-level Property Setter on an existing column: replaced in place, type from `cast`.
    assert_eq!(meta.get_str("sort_order"), Some("ASC"));
    assert_eq!(
        meta.attrs.get("quick_entry"),
        Some(&karat_core::Value::Int(1))
    );
    assert!(meta.extra_attrs.is_empty());

    // Custom DocPerm replaces all permissions.
    assert_eq!(meta.permissions.len(), 1);
    assert_eq!(meta.permissions[0].doctype, "Custom DocPerm");
    assert_eq!(meta.permissions[0].get_str("role"), Some("KT User"));

    ctx.db.rollback_and_chain().await.unwrap();
    // `get_meta_uncached` filled the cache with customised meta; clear it so that other tests see the original meta.
    karat_meta::clear_cache(&ctx.site, None);
}
