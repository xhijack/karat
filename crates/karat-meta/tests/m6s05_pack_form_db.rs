//! Form meta (`getdoctype`) from the embedded frappe package = from the app sources in `var/apps` (FR-CLI-15, K-M6-11),
//! for every core DocType in the snapshot DB.
//!
//! ```text
//! KARAT_DB=karat_m6s05 KARAT_SITES_DIR=var/sites-karat_m6s05 scripts/karat-env.sh
//! KARAT_TEST_SITES=$PWD/var/sites-karat_m6s05 cargo test -p karat-meta --test m6s05_pack_form_db
//! ```
//!
//! Skipped without `KARAT_TEST_SITES`. No writes are committed.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::{AppFiles, Ctx, RequestHead, SystemClock};
use karat_meta::{Asset, MetaError};
use serde_json::Value as Json;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

const SITE: &str = "karat.localhost";

async fn ctx() -> Option<Ctx> {
    let Some(sites) = std::env::var_os("KARAT_TEST_SITES") else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return None;
    };
    let site = karat_db::Sites::new(PathBuf::from(sites))
        .get(SITE)
        .await
        .unwrap();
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
    ctx.ext
        .insert(Arc::new(karat_perm::Bridge) as Arc<dyn karat_http::PermBridge>);
    Some(ctx)
}

fn use_apps(ctx: &mut Ctx, apps: AppFiles) {
    ctx.ext.insert(Arc::new(karat_http::ServerPaths {
        apps,
        assets: PathBuf::new().into(),
        sites: PathBuf::new(),
    }));
}

/// Without `--apps`: only the embedded package.
fn packed() -> AppFiles {
    karat_http::layered_apps(PathBuf::from("/tidak/ada"), Vec::new())
}

async fn form(ctx: &mut Ctx, doctype: &str) -> Result<Json, MetaError> {
    let meta = karat_meta::loader::load_meta(ctx, doctype).await?;
    let form = karat_meta::form::build(ctx, meta).await?;
    Ok(Json::Object(form.to_json(false, &[])))
}

/// None of the excluded modules contains `form_grid_templates`, so `load_templates` only needs to know that the module
/// exists.
#[test]
fn excluded_module_without_form_grid_templates() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../reference/frappe/frappe");
    if !root.is_dir() {
        eprintln!("reference/frappe does not exist, skipped");
        return;
    }
    for path in karat_upstream::frappe_app().excluded() {
        let text = std::fs::read_to_string(root.join(path)).unwrap();
        assert!(!text.contains("form_grid_templates"), "{path}");
    }
}

#[tokio::test]
async fn pack_form_meta_matches_var_apps() {
    let Some(mut ctx) = ctx().await else {
        return;
    };
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../var/apps");
    if !root.join("frappe/frappe/modules.txt").exists() {
        eprintln!("var/apps does not exist, skipped");
        return;
    }
    let doctypes: Vec<String> = karat_db::sql(
        &mut ctx.db,
        "SELECT d.`name` FROM `tabDocType` d JOIN `tabModule Def` m ON m.`name` = d.`module` \
         WHERE d.`custom` = 0 AND d.`istable` = 0 AND m.`app_name` = 'frappe' ORDER BY d.`name`",
        &[],
    )
    .await
    .unwrap()
    .iter()
    .map(|r| r["name"].as_str().unwrap().to_owned())
    .collect();
    assert!(doctypes.len() > 150, "{}", doctypes.len());

    let mut problems: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for doctype in &doctypes {
        use_apps(&mut ctx, AppFiles::new(&root));
        let want = form(&mut ctx, doctype).await;
        use_apps(&mut ctx, packed());
        let got = form(&mut ctx, doctype).await;
        let differs = match (&want, &got) {
            (Ok(w), Ok(g)) => {
                let (w, g) = (w.as_object().unwrap(), g.as_object().unwrap());
                w.keys()
                    .chain(g.keys())
                    .filter(|k| w.get(*k) != g.get(*k))
                    .cloned()
                    .collect()
            }
            (Err(w), Err(g)) if w.to_string() == g.to_string() => Vec::new(),
            (w, g) => vec![format!(
                "{:?} / {:?}",
                w.as_ref().err().map(ToString::to_string),
                g.as_ref().err().map(ToString::to_string)
            )],
        };
        if !differs.is_empty() {
            problems.insert(doctype.clone(), differs);
        }
    }
    println!("{} DocTypes compared", doctypes.len());
    // DEV-77: `todo_calendar.js` is not in the package. `__js` of Web Page and Website Settings is the same because
    // frappe's hook `doctype_js` (`hooks.py`) reads `public/js/frappe/utils/web_template.js`, one of the K-M6-8 files.
    let want = BTreeMap::from([("ToDo".to_owned(), vec!["__calendar_js".to_owned(); 2])]);
    assert_eq!(problems, want);
}

/// K-M6-11: `sms_log.py` is not in the package, but its module exists. In app sources that really do not have that
/// module `getdoctype` is still rejected (`frappe/modules/utils.py:load_doctype_module`, ImportError), and so is a
/// DocType without any directory, from the package as well as from a directory.
#[tokio::test]
async fn sms_log_succeeds_missing_module_rejected() {
    let Some(mut ctx) = ctx().await else {
        return;
    };
    let mut meta = karat_meta::loader::load_meta(&mut ctx, "SMS Log")
        .await
        .unwrap();
    use_apps(&mut ctx, packed());
    let sms = karat_meta::form::build(&mut ctx, meta.clone())
        .await
        .unwrap();
    assert_eq!(sms.asset("__form_grid_templates"), None);
    assert!(matches!(sms.asset("__js"), Some(Asset::Str(_))));

    let root = std::env::temp_dir().join(format!("karat-m6s05-modul-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    for rel in ["modules.txt", "core/doctype/sms_log/sms_log.json"] {
        let path = root.join("frappe/frappe").join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let text = karat_upstream::frappe_app().read(rel).unwrap();
        std::fs::write(path, text).unwrap();
    }
    use_apps(&mut ctx, AppFiles::new(&root));
    let e = karat_meta::form::build(&mut ctx, meta.clone())
        .await
        .unwrap_err();
    std::fs::remove_dir_all(&root).unwrap();
    assert!(matches!(e, MetaError::ModuleImport { .. }), "{e:?}");
    assert!(
        e.to_string()
            .contains("No module named 'frappe.core.doctype.sms_log.sms_log'"),
        "{e}"
    );

    meta.name = "S5T Hilang".into();
    use_apps(&mut ctx, packed());
    let e = karat_meta::form::build(&mut ctx, meta).await.unwrap_err();
    assert_eq!(
        e.to_string(),
        "[Errno 2] No such file or directory: 'apps/frappe/frappe/core/doctype/s5t_hilang'"
    );
}

/// md5 of the package = the `migration_hash` stored by the upstream importer
/// (`frappe/modules/import_file.py:import_file_by_path`, `calculate_hash`) for every core DocType in the snapshot DB.
#[tokio::test]
async fn pack_md5_matches_migration_hash() {
    let Some(mut ctx) = ctx().await else {
        return;
    };
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT d.`name`, d.`module`, d.`migration_hash` FROM `tabDocType` d \
         JOIN `tabModule Def` m ON m.`name` = d.`module` \
         WHERE d.`custom` = 0 AND m.`app_name` = 'frappe' AND d.`migration_hash` IS NOT NULL",
        &[],
    )
    .await
    .unwrap();
    let apps = packed();
    let installed = vec!["frappe".to_owned()];
    let mut wrong = Vec::new();
    for row in &rows {
        let text = |k: &str| row[k].as_str().unwrap().to_owned();
        let dir = karat_meta::modules::DoctypeDir::resolve(
            &apps,
            &installed,
            &text("module"),
            &text("name"),
        )
        .unwrap();
        let rel = dir.file(&format!("{}.json", text("name")));
        let got = apps.md5_hex("frappe", &rel).unwrap();
        if got.as_deref() != Some(text("migration_hash").as_str()) {
            wrong.push((rel, got, text("migration_hash")));
        }
    }
    println!("{} migration_hash values compared", rows.len());
    assert!(rows.len() > 200, "{}", rows.len());
    assert!(wrong.is_empty(), "{wrong:?}");
}
