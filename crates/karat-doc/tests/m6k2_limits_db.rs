//! K-M6-36 (DEV-83): document work whose number of steps follows the data always finishes.
//!
//! ```sh
//! KARAT_TEST_SITES=$PWD/var/sites-<db> cargo test -p karat-doc --test m6k2_limits_db
//! ```
//!
//! The test rows are not committed. `__global_search` (MyISAM) is rebuilt from the same data. Without
//! `KARAT_TEST_SITES` the tests are skipped.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::{Ctx, RequestHead, SystemClock, Value};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

const LIMIT: Duration = Duration::from_secs(60);

async fn ctx() -> Option<Ctx> {
    let sites = std::env::var("KARAT_TEST_SITES").ok()?;
    let sites = karat_db::Sites::new(PathBuf::from(sites));
    let site = sites.get("karat.localhost").await.unwrap();
    let ss = karat_db::singles::get_detached(&site, "System Settings")
        .await
        .unwrap();
    let mut ctx = Ctx::new(
        site,
        RequestHead::for_test("POST", "/api/method/x", &[]),
        Arc::new(SystemClock),
        ss,
    );
    ctx.set_user("Administrator", Some("System User".into()));
    Some(ctx)
}

async fn exec(ctx: &mut Ctx, sql: &str, params: &[Value]) {
    karat_db::execute(&mut ctx.db, sql, params).await.unwrap();
}

/// `cint(suffix) + 1` on a Python int: a suffix of any size goes up by one.
#[tokio::test]
async fn name_suffix_outside_i64() {
    let Some(mut ctx) = ctx().await else {
        return;
    };
    let mut want = "k2-sufiks".to_owned();
    for tail in [
        "9223372036854775806",
        "9223372036854775807",
        "9223372036854775808",
        "99999999999999999999",
        "100000000000000000000",
    ] {
        exec(
            &mut ctx,
            "INSERT INTO `tabKT Simple` (`name`) VALUES (?)",
            &[Value::from(want.as_str())],
        )
        .await;
        if tail == "99999999999999999999" {
            exec(
                &mut ctx,
                "INSERT INTO `tabKT Simple` (`name`) VALUES (?)",
                &[Value::from("k2-sufiks-99999999999999999998")],
            )
            .await;
        }
        if tail == "9223372036854775806" {
            exec(
                &mut ctx,
                "INSERT INTO `tabKT Simple` (`name`) VALUES (?)",
                &[Value::from("k2-sufiks-9223372036854775805")],
            )
            .await;
        }
        let next =
            karat_doc::contact::append_number_if_name_exists(&mut ctx, "KT Simple", "k2-sufiks");
        want = tokio::time::timeout(LIMIT, next)
            .await
            .expect("the name search did not finish")
            .unwrap();
        assert_eq!(want, format!("k2-sufiks-{tail}"));
    }
}

/// A child table used by other DocTypes and by itself: its parents are still built, and then it finishes.
#[tokio::test]
async fn global_search_circular_children() {
    let Some(mut ctx) = ctx().await else {
        return;
    };
    for (name, parent) in [("k2-df-1", "KT Search Row"), ("k2-df-2", "KT Child")] {
        exec(
            &mut ctx,
            "INSERT INTO `tabDocField` (`name`, `creation`, `parent`, `parenttype`, `parentfield`, `fieldname`, \
             `fieldtype`, `options`) VALUES (?, NOW(6), ?, 'DocType', 'fields', 'k2_rows', 'Table MultiSelect', \
             'KT Search Row')",
            &[Value::from(name), Value::from(parent)],
        )
        .await;
    }
    exec(
        &mut ctx,
        "INSERT INTO `tabKT Search Parent` (`name`, `creation`, `modified`, `docstatus`, `idx`, `title`) \
         VALUES ('k2-gs', NOW(6), NOW(6), 0, 0, 'k2-gs-judul')",
        &[],
    )
    .await;
    let run = karat_doc::global_search::rebuild_for_doctype(&mut ctx, "KT Search Row");
    tokio::time::timeout(LIMIT, run)
        .await
        .expect("the rebuild did not finish")
        .unwrap();
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `content` FROM `__global_search` WHERE `doctype` = 'KT Search Parent' AND `name` = 'k2-gs'",
        &[],
    )
    .await
    .unwrap();
    // The test documents are not committed, but their MyISAM rows survive.
    exec(
        &mut ctx,
        "DELETE FROM `__global_search` WHERE `doctype` = 'KT Search Parent' AND `name` = 'k2-gs'",
        &[],
    )
    .await;
    assert_eq!(rows.len(), 1);
}

/// `zip_files`: the total of the raw content is limited, and several File documents that point to one file count in
/// full.
#[tokio::test]
async fn zip_files_is_limited() {
    const EACH: u64 = 64 * 1024 * 1024;
    let Some(mut ctx) = ctx().await else {
        return;
    };
    // Site files in a temporary directory.
    let root = std::env::temp_dir().join(format!("karat-uji-zip-{}", std::process::id()));
    let dir = root.join("karat.localhost/public/files");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("k2-zip.bin");
    std::fs::File::create(&path).unwrap().set_len(EACH).unwrap();
    let var = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../var");
    ctx.ext.insert(Arc::new(karat_http::ServerPaths {
        apps: karat_core::AppFiles::new(var.join("apps")),
        assets: var.join("assets").into(),
        sites: root.clone(),
    }));
    let count = karat_core::limits::ZIP_BYTES / EACH + 1;
    let mut names = Vec::new();
    for i in 0..count {
        let name = format!("k2-zip-{i}");
        exec(
            &mut ctx,
            "INSERT INTO `tabFile` (`name`, `creation`, `modified`, `owner`, `docstatus`, `idx`, `file_name`, \
             `file_url`, `is_private`, `is_folder`) VALUES (?, NOW(6), NOW(6), 'Administrator', 0, 0, \
             'k2-zip.bin', '/files/k2-zip.bin', 0, 0)",
            &[Value::from(name.as_str())],
        )
        .await;
        names.push(serde_json::Value::from(name));
    }
    let fits = names.len() - 1;
    let ok = karat_doc::file::zip::zip_files(&mut ctx, &names[..fits]).await;
    let over = karat_doc::file::zip::zip_files(&mut ctx, &names).await;
    std::fs::remove_dir_all(&root).unwrap();
    assert!(ok.unwrap().len() < 1024 * 1024);
    let err = over.unwrap_err();
    assert_eq!(err.exc, karat_core::ExcType::ValidationError);
    assert_eq!(
        err.message,
        "The selected files are too large to zip together: the limit is 256 MB"
    );
}
