//! Controller branches that read the flags of the migrate process (FR-CLI-3, FR-SDK-5):
//! `website_settings.py:validate_redirects` (131-139), `report.py:validate_standard_report` (447-457),
//! `workspace.py:on_trash` (380-414), and `model/meta.py:Meta._valid_fields` (279-281) in Deleted Document and Version.
//! Needs `KARAT_TEST_SITES`; nothing is committed.

#![allow(clippy::unwrap_used)]

use karat_core::{Ctx, ExcType, FrappeResult, RequestHead, SystemClock, Value};
use karat_doc::delete::{DeleteOpts, delete_doc};
use karat_doc::serialize::AsDict;
use karat_doc::{DocState, lifecycle};
use serde_json::{Map, Value as Json, json};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;

/// Two tests change `tabDocType` and `tabDocField` rows; they run one at a time so that they do not wait for each
/// other's locks.
static DOCTYPE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn ctx() -> Option<Ctx> {
    let sites = karat_db::Sites::new(PathBuf::from(std::env::var("KARAT_TEST_SITES").ok()?));
    let site = sites.get("karat.localhost").await.unwrap();
    let settings = karat_db::singles::get_detached(&site, "System Settings")
        .await
        .unwrap();
    let head = RequestHead::for_test("POST", "/api/method/x", &[]);
    let mut ctx = Ctx::new(site, head, Arc::new(SystemClock), settings);
    ctx.set_user("Administrator", Some("System User".into()));
    // The app module map and the job queue, needed to save and delete a DocType.
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../var");
    ctx.ext.insert(Arc::new(karat_http::ServerPaths {
        apps: karat_core::AppFiles::new(root.join("apps")),
        assets: root.join("assets").into(),
        sites: PathBuf::new(),
    }));
    let mut jobs = karat_http::Registry::default();
    karat_doc::delete::register_jobs(&mut jobs);
    karat_jobs::testing::install(&mut ctx, &jobs);
    Some(ctx)
}

fn obj(v: Json) -> Map<String, Json> {
    v.as_object().unwrap().clone()
}

/// A redirect pattern that Python `re` rejects does not stop migrate; outside migrate the row is rejected.
#[tokio::test]
async fn invalid_redirect_pattern_during_migrate() {
    const DOCTYPE: &str = "Website Settings";
    for in_migrate in [false, true] {
        let Some(mut ctx) = ctx().await else {
            return;
        };
        ctx.flags.in_migrate = in_migrate;
        let loaded = karat_doc::get_doc(&mut ctx, DOCTYPE, DOCTYPE, false)
            .await
            .unwrap()
            .unwrap();
        let mut doc = karat_doc::as_dict(&loaded.doc, &loaded.metas, AsDict::default()).unwrap();
        doc.insert(
            "route_redirects".into(),
            json!([{"source": "/lama", "target": "/baru"}, {"source": "a(", "target": "/b"}]),
        );
        let mut st = DocState::from_dict(&mut ctx, doc).await.unwrap();
        let saved = lifecycle::save(&mut ctx, &mut st).await;
        if in_migrate {
            saved.unwrap();
            assert_eq!(st.doc.children["route_redirects"].len(), 2);
        } else {
            let err = saved.unwrap_err();
            assert_eq!(err.exc, ExcType::ValidationError, "{err}");
            let message = "Invalid redirect regex in row #1: ";
            assert!(err.message.starts_with(message), "{err}");
        }
    }
}

async fn save_standard_report(ctx: &mut Ctx) -> FrappeResult<()> {
    let doc = json!({
        "doctype": "Report", "report_name": "uji-m6s10-standar", "ref_doctype": "KT Simple",
        "is_standard": "Yes", "module": "Karat Fixtures", "report_type": "Script Report",
    });
    let mut st = DocState::from_dict(ctx, obj(doc)).await?;
    lifecycle::insert(ctx, &mut st).await
}

/// Outside `developer_mode` a standard Report may only be saved by migrate, patch, install, and import. Without
/// `developer_mode` `export_doc` writes no files (`report.py` 169-174), and `set_doctype_roles` only fills the roles of
/// site reports (157).
#[tokio::test]
async fn standard_report_by_process_flags() {
    type SetFlags = fn(&mut Ctx);
    let case: [(&str, SetFlags); 5] = [
        ("no flag", |_| {}),
        ("in_migrate", |ctx| ctx.flags.in_migrate = true),
        ("in_patch", |ctx| ctx.flags.in_patch = true),
        ("in_install", |ctx| {
            ctx.flags.in_install = Some("uji".into())
        }),
        ("in_import", |ctx| ctx.flags.in_import = true),
    ];
    for (item_name, install) in case {
        let Some(mut ctx) = ctx().await else {
            return;
        };
        install(&mut ctx);
        let outcome = save_standard_report(&mut ctx).await;
        let stored = karat_db::sql(
            &mut ctx.db,
            "select concat_ws('|', `report_name`, `ref_doctype`, `is_standard`, `module`, `report_type`, `disabled`, \
             (select count(*) from `tabHas Role` where `parent` = `tabReport`.`name`)) as `isi` \
             from `tabReport` where `name` = 'uji-m6s10-standar'",
            &[],
        )
        .await
        .unwrap();
        let stored: Vec<_> = stored.iter().map(|r| r["isi"].as_str()).collect();
        if item_name == "no flag" {
            let err = outcome.unwrap_err();
            assert_eq!(err.exc, ExcType::ValidationError, "{item_name}: {err}");
            let message = "Standard reports can only be created in developer mode.";
            assert!(err.message.contains(message), "{item_name}: {err}");
            assert!(stored.is_empty(), "{item_name}: {stored:?}");
        } else {
            outcome.unwrap_or_else(|e| panic!("{item_name}: {e}"));
            let content = "uji-m6s10-standar|KT Simple|Yes|Karat Fixtures|Script Report|0|0";
            assert_eq!(stored, [Some(content)], "{item_name}");
        }
    }
}

/// Deleting a Workspace during migrate and by a user (M6 s35): Deleted Document, child rows, the `bootinfo` cache, and
/// the rows of user-arranged sidebars that point to it. While an icon still refers to it (`Desktop Icons` mode) nothing
/// changes.
#[tokio::test]
async fn delete_workspace_with_its_references() {
    const PAGE: &str = "uji-m6s10-halaman";
    const USER_LAYOUT: &str =
        "insert into `tabCustom Sidebar` (`name`, `user`) values ('uji-m6s10', 'Administrator')";
    let entry = |kind: &str| {
        format!(
            "insert into `tabSidebar Item` (`name`, `parent`, `parenttype`, `parentfield`, `item_type`, `link_to`) \
             values ('uji-m6s10', 'uji-m6s10', 'Custom Sidebar', 'sidebar_items', '{kind}', '{PAGE}')"
        )
    };
    let icon = format!(
        "insert into `tabDesktop Icon` (`name`, `label`, `icon_type`) values ('{PAGE}', '{PAGE}', 'Link')"
    );
    let mode = "update `tabSingles` set `value` = 'Desktop Icons' \
                where `doctype` = 'Desktop Settings' and `field` = 'desktop_page'";
    for (in_migrate, public, standard, references, message) in [
        (false, 1, 1, vec![], None),
        (true, 0, 1, vec![], None),
        (true, 1, 0, vec![], None),
        (
            true,
            1,
            1,
            vec![icon.clone(), mode.to_owned()],
            Some("still referenced by Desktop Icon uji-m6s10-halaman"),
        ),
        (
            true,
            1,
            1,
            vec![USER_LAYOUT.to_owned(), entry("Workspace")],
            None,
        ),
        // `Apps` mode: the icon is left alone.
        (true, 1, 1, vec![icon], None),
        (
            true,
            1,
            1,
            vec![USER_LAYOUT.to_owned(), entry("Page")],
            None,
        ),
        (true, 1, 1, vec![], None),
    ] {
        let case = format!("{in_migrate} {public} {standard} {references:?}");
        let Some(mut ctx) = ctx().await else {
            return;
        };
        let page = format!(
            "insert into `tabWorkspace` (`name`, `label`, `title`, `module`, `type`, `public`, `standard`) \
             values ('{PAGE}', '{PAGE}', '{PAGE}', 'Karat Fixtures', 'Workspace', {public}, {standard})"
        );
        let pintasan = format!(
            "insert into `tabWorkspace Shortcut` (`name`, `parent`, `parenttype`, `parentfield`, `idx`, `type`, `link_to`, `label`) \
             values ('uji-m6s10', '{PAGE}', 'Workspace', 'shortcuts', 1, 'DocType', 'KT Simple', 'Uji Pintasan')"
        );
        for sql in [page, pintasan].into_iter().chain(references) {
            karat_db::execute(&mut ctx.db, &sql, &[]).await.unwrap();
        }
        // A hash as on the server: another test in this binary drops one of its fields at the same time
        // (`clear_user_cache`).
        ctx.site.cache.hset("bootinfo", PAGE, "lama").await.unwrap();
        ctx.flags.in_migrate = in_migrate;
        let opts = DeleteOpts {
            force: true,
            ..DeleteOpts::default()
        };
        let outcome = delete_doc(&mut ctx, "Workspace", &Value::from(PAGE), &opts).await;
        let left_behind = "select `name` from `tabSidebar Item` where `item_type` = 'Workspace' \
                          and `link_to` = 'uji-m6s10-halaman' and `parent` = 'uji-m6s10'";
        let left_behind = karat_db::sql(&mut ctx.db, left_behind, &[]).await.unwrap();
        assert!(left_behind.is_empty(), "{case}");
        let mut remaining = Vec::new();
        for sql in [
            "select `name` as `n` from `tabWorkspace` where `name` = 'uji-m6s10-halaman'",
            "select `name` as `n` from `tabWorkspace Shortcut` where `parent` = 'uji-m6s10-halaman'",
            "select `data` as `n` from `tabDeleted Document` where `deleted_name` = 'uji-m6s10-halaman'",
        ] {
            remaining.push(karat_db::sql(&mut ctx.db, sql, &[]).await.unwrap());
        }
        let total = [remaining[0].len(), remaining[1].len(), remaining[2].len()];
        let Some(message) = message else {
            outcome.unwrap();
            assert_eq!(total, [0, 0, 1], "{case}");
            assert!(!ctx.site.cache.exists("bootinfo").await.unwrap(), "{case}");
            let data = remaining[2][0]["n"].as_str().unwrap();
            assert!(data.contains("Uji Pintasan"), "{data}");
            continue;
        };
        let err = outcome.unwrap_err();
        assert_eq!(err.exc, ExcType::NotImplementedError, "{case}: {err}");
        assert!(err.message.ends_with(message), "{case}: {err}");
        assert_eq!(total, [1, 1, 0], "{case}");
    }
}

/// Deleted Document for a DocType: during migrate and install its data holds all table columns of the DocType and its
/// children (`model/meta.py:Meta._valid_fields`), otherwise only its DocFields.
#[tokio::test]
async fn deleted_document_of_doctype_by_process_flags() {
    let _turn = DOCTYPE.lock().await;
    const NAME: &str = "KT UUID";
    type SetFlags = fn(&mut Ctx);
    let case: [(&str, SetFlags); 3] = [
        ("no flag", |_| {}),
        ("in_migrate", |ctx| ctx.flags.in_migrate = true),
        ("in_install", |ctx| {
            ctx.flags.in_install = Some("uji".into())
        }),
    ];
    for (item_name, install) in case {
        let Some(mut ctx) = ctx().await else {
            return;
        };
        for sql in [
            "update `tabDocType` set `_comments` = 'uji-komentar', `_assign` = 'uji-tugas' where `name` = 'KT UUID'",
            "update `tabDocField` set `trigger` = 'uji-anak' where `parent` = 'KT UUID'",
        ] {
            karat_db::execute(&mut ctx.db, sql, &[]).await.unwrap();
        }
        install(&mut ctx);
        let opts = DeleteOpts {
            force: true,
            ..DeleteOpts::default()
        };
        delete_doc(&mut ctx, "DocType", &Value::from(NAME), &opts)
            .await
            .unwrap();
        let sql = "select `data` as `n` from `tabDeleted Document` \
                   where `deleted_doctype` = 'DocType' and `deleted_name` = 'KT UUID'";
        let rows = karat_db::sql(&mut ctx.db, sql, &[]).await.unwrap();
        assert_eq!(rows.len(), 1, "{item_name}");
        let data: Json = serde_json::from_str(rows[0]["n"].as_str().unwrap()).unwrap();
        for (table, dict, additions) in [
            (
                "tabDocType",
                &data,
                &[
                    "doctype",
                    "fields",
                    "permissions",
                    "actions",
                    "links",
                    "states",
                ][..],
            ),
            ("tabDocField", &data["fields"][0], &["doctype"][..]),
            ("tabDocPerm", &data["permissions"][0], &["doctype"][..]),
        ] {
            let sql = "select `COLUMN_NAME` as `n` from information_schema.COLUMNS \
                       where `TABLE_SCHEMA` = database() and `TABLE_NAME` = ?";
            let mut table_column: BTreeSet<String> =
                karat_db::sql(&mut ctx.db, sql, &[Value::from(table)])
                    .await
                    .unwrap()
                    .iter()
                    .map(|r| r["n"].as_str().unwrap().to_owned())
                    .collect();
            table_column.extend(additions.iter().map(|k| (*k).to_owned()));
            let key: BTreeSet<String> = dict.as_object().unwrap().keys().cloned().collect();
            if item_name == "no flag" {
                assert!(key.is_subset(&table_column), "{table}");
                assert!(table != "tabDocType" || !key.contains("_assign"));
            } else {
                assert_eq!(key, table_column, "{item_name} {table}");
            }
        }
        for (dict, table_column, value) in [
            (&data, "_comments", "uji-komentar"),
            (&data, "_assign", "uji-tugas"),
            (&data["fields"][0], "trigger", "uji-anak"),
        ] {
            let value = (item_name != "no flag").then_some(value);
            assert_eq!(
                dict[table_column].as_str(),
                value,
                "{item_name} {table_column}"
            );
        }
    }
}

/// A patch that saves a DocType with one `fields` row added and one removed: the Version `data` holds all `tabDocField`
/// columns (also those that are not DocFields) only during migrate. The DocType is a Single: saving a DocType with a
/// table always commits (`database.py:updatedb`), saving a Single does not.
#[tokio::test]
async fn doctype_version_from_patch_by_in_migrate() {
    let _turn = DOCTYPE.lock().await;
    for in_migrate in [false, true] {
        let Some(mut ctx) = ctx().await else {
            return;
        };
        let sql = "update `tabDocField` set `show_preview_popup` = 1, `trigger` = 'uji-anak' \
                   where `parent` = 'KT Single' and `fieldname` = 'start_date'";
        karat_db::execute(&mut ctx.db, sql, &[]).await.unwrap();
        ctx.flags.in_patch = true;
        ctx.flags.in_migrate = in_migrate;
        let loaded = karat_doc::get_doc(&mut ctx, "DocType", "KT Single", false)
            .await
            .unwrap()
            .unwrap();
        let mut doc = karat_doc::as_dict(&loaded.doc, &loaded.metas, AsDict::default()).unwrap();
        let fields = doc["fields"].as_array_mut().unwrap();
        fields.retain(|f| f["fieldname"] != "start_date");
        fields.push(json!({"fieldname": "uji_m6s10", "label": "Uji", "fieldtype": "Data"}));
        let mut st = DocState::from_dict(&mut ctx, doc).await.unwrap();
        lifecycle::save(&mut ctx, &mut st).await.unwrap();

        let sql = "select `data` as `n` from `tabVersion` \
                   where `ref_doctype` = 'DocType' and `docname` = 'KT Single' order by `creation` desc limit 1";
        let rows = karat_db::sql(&mut ctx.db, sql, &[]).await.unwrap();
        let data: Json = serde_json::from_str(rows[0]["n"].as_str().unwrap()).unwrap();
        for (kind, fieldname, table_column) in [
            ("added", "uji_m6s10", json!([null, null])),
            ("removed", "start_date", json!([1, "uji-anak"])),
        ] {
            assert_eq!(data[kind].as_array().unwrap().len(), 1, "{kind}: {data}");
            assert_eq!(data[kind][0][0], "fields");
            let entry = data[kind][0][1].as_object().unwrap();
            assert_eq!(entry["fieldname"], fieldname);
            let value: Vec<Option<&Json>> = ["show_preview_popup", "trigger"]
                .iter()
                .map(|k| entry.get(*k))
                .collect();
            if in_migrate {
                assert_eq!(
                    value,
                    [Some(&table_column[0]), Some(&table_column[1])],
                    "{kind}"
                );
            } else {
                assert!(value.iter().all(Option::is_none), "{kind}: {value:?}");
            }
        }
    }
}
