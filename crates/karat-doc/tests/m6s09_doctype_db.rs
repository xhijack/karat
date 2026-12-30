//! M6 S9 phase 2 (FR-DESK-10): saving a custom DocType with DDL, the D-4 precheck before the first write, and the
//! Module Def that creates its Workspace (`core/doctype/doctype/doctype.py`, `core/doctype/module_def/module_def.py`,
//! `desk/doctype/workspace/workspace.py:make_module_workspace`).
//!
//! The expected values were measured in this stage's ephemeral oracle (22 Dec 2026, `scenarios/write/doctype/*`). The
//! `developer_mode` branch comes only from the source: Karat answers D-4 there (S-DOC-23).
//!
//! DDL commits, so the DocType tests use their own names and remove their tables and rows at the start and the end
//! ([`clean_up`]). The other tests use a transaction that is rolled back.
//!
//! ```sh
//! KARAT_TEST_SITES=$PWD/var/sites-karat_m6s09 cargo test -p karat-doc --test m6s09_doctype_db
//! ```
//!
//! Without `KARAT_TEST_SITES` the tests are skipped.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::{Ctx, ExcType, FrappeError, RequestHead, SystemClock, Value};
use karat_doc::delete::{DeleteOpts, delete_doc};
use karat_doc::{AsDict, DocState, lifecycle};
use serde_json::{Map, Value as Json, json};
use std::path::PathBuf;
use std::sync::Arc;

const MODULE: &str = "KT S9 Modul";

/// The tests in this file use the same document names and DDL; they run one at a time.
static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Administrator Ctx on the test site with extra site config keys.
async fn ctx(extra: &[(&str, Json)]) -> Option<Ctx> {
    let sites = std::env::var("KARAT_TEST_SITES").ok()?;
    let sites = karat_db::Sites::new(PathBuf::from(sites));
    let mut site = sites.get("karat.localhost").await.unwrap();
    if !extra.is_empty() {
        let mut config = site.config.clone();
        for (k, v) in extra {
            config.0.insert((*k).to_owned(), v.clone());
        }
        site = Arc::new(karat_core::Site::new(
            site.name.clone(),
            config,
            site.pool.clone(),
            site.cache.clone(),
            site.epochs.clone(),
        ));
    }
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
    // The app module map (`module_app`).
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../var");
    ctx.ext.insert(Arc::new(karat_http::ServerPaths {
        apps: karat_core::AppFiles::new(root.join("apps")),
        assets: root.join("assets").into(),
        sites: PathBuf::new(),
    }));
    let mut reg = karat_http::Registry::default();
    karat_doc::delete::register_jobs(&mut reg);
    karat_jobs::testing::install(&mut ctx, &reg);
    Some(ctx)
}

macro_rules! db_ctx {
    ($($extra:expr),*) => {
        match ctx(&[$($extra),*]).await {
            Some(c) => c,
            None => {
                eprintln!("KARAT_TEST_SITES is not set, skipped");
                return;
            }
        }
    };
}

fn obj(v: Json) -> Map<String, Json> {
    match v {
        Json::Object(m) => m,
        _ => panic!("not an object"),
    }
}

async fn insert(ctx: &mut Ctx, doc: Json) -> Result<String, FrappeError> {
    let mut st = DocState::from_dict(ctx, obj(doc)).await?;
    lifecycle::insert(ctx, &mut st).await?;
    Ok(st.doc.name().unwrap_or_default().to_owned())
}

async fn dict(ctx: &mut Ctx, doctype: &str, name: &str) -> Result<Json, FrappeError> {
    let loaded = karat_doc::get_doc(ctx, doctype, name, false)
        .await?
        .expect("the document exists");
    karat_doc::as_dict(&loaded.doc, &loaded.metas, AsDict::default()).map(Json::Object)
}

async fn save(ctx: &mut Ctx, doc: Json) -> Result<(), FrappeError> {
    let mut st = DocState::from_dict(ctx, obj(doc)).await?;
    lifecycle::save(ctx, &mut st).await
}

async fn remove(ctx: &mut Ctx, doctype: &str, name: &str) -> Result<(), FrappeError> {
    delete_doc(ctx, doctype, &Value::from(name), &DeleteOpts::default())
        .await
        .map(|_| ())
}

async fn rows(ctx: &mut Ctx, sql: &str, params: &[&str]) -> Vec<Json> {
    let params: Vec<Value> = params.iter().map(|p| Value::from(*p)).collect();
    karat_db::sql(&mut ctx.db, sql, &params)
        .await
        .unwrap()
        .iter()
        .map(|r| {
            Json::Object(
                r.iter()
                    .map(|(k, v)| (k.to_string(), v.to_json()))
                    .collect(),
            )
        })
        .collect()
}

async fn exec(ctx: &mut Ctx, sql: &str, params: &[&str]) {
    let params: Vec<Value> = params.iter().map(|p| Value::from(*p)).collect();
    karat_db::execute(&mut ctx.db, sql, &params).await.unwrap();
}

/// Columns of the table of `dt` outside the standard columns, or `None` if the table does not exist.
async fn table_column(ctx: &mut Ctx, dt: &str) -> Option<Vec<(String, String)>> {
    let table = format!("tab{dt}");
    let r = rows(
        ctx,
        "SELECT `column_name` AS `c`, `column_type` AS `t` FROM `information_schema`.`columns` \
         WHERE `table_schema` = DATABASE() AND `table_name` = ? ORDER BY `ordinal_position`",
        &[&table],
    )
    .await;
    if r.is_empty() {
        return None;
    }
    let standard = [
        "name",
        "creation",
        "modified",
        "modified_by",
        "owner",
        "docstatus",
        "idx",
        "_user_tags",
        "_comments",
        "_assign",
        "_liked_by",
        "_seen",
    ];
    Some(
        r.iter()
            .map(|r| {
                (
                    r["c"].as_str().unwrap().to_owned(),
                    r["t"].as_str().unwrap().to_owned(),
                )
            })
            .filter(|(c, _)| !standard.contains(&c.as_str()))
            .collect(),
    )
}

/// Remove a leftover test DocType `dt`: the table (and sequence), the rows, and its children.
async fn clean_up(ctx: &mut Ctx, dt: &str) {
    exec(ctx, &format!("DROP TABLE IF EXISTS `tab{dt}`"), &[]).await;
    for child in [
        "DocField",
        "DocPerm",
        "DocType Action",
        "DocType Link",
        "DocType State",
    ] {
        exec(
            ctx,
            &format!("DELETE FROM `tab{child}` WHERE `parent` = ? AND `parenttype` = 'DocType'"),
            &[dt],
        )
        .await;
    }
    for (table, col) in [
        ("tabDocType", "name"),
        ("tabVersion", "docname"),
        ("tabPermission Log", "for_document"),
        ("tabDeleted Document", "deleted_name"),
        ("tabComment", "reference_name"),
    ] {
        exec(
            ctx,
            &format!("DELETE FROM `{table}` WHERE `{col}` = ?"),
            &[dt],
        )
        .await;
    }
    ctx.db.commit_and_chain().await.unwrap();
    karat_meta::cache::clear_doctype_cache(ctx, dt)
        .await
        .unwrap();
    let _ = ctx.db.take_ready();
}

fn doctype(name: &str, custom: i64) -> Json {
    json!({
        "doctype": "DocType", "name": name, "module": "Karat Fixtures V4", "custom": custom,
        "naming_rule": "Random", "autoname": "hash",
        "fields": [
            {"fieldname": "title", "label": "Title", "fieldtype": "Data"},
            {"fieldname": "jumlah", "label": "Jumlah", "fieldtype": "Int"},
        ],
    })
}

/// The rows of `dt` and its table columns, which a rejected request must not change.
async fn footprint(ctx: &mut Ctx, dt: &str) -> Vec<Json> {
    let mut out = Vec::new();
    for (t, col) in [
        ("tabDocType", "name"),
        ("tabDocField", "parent"),
        ("tabDocPerm", "parent"),
        ("tabVersion", "docname"),
        ("tabPermission Log", "for_document"),
        ("tabCustom Field", "dt"),
        ("tabProperty Setter", "doc_type"),
    ] {
        let sql =
            format!("SELECT COUNT(*) AS `n`, MAX(`modified`) AS `m` FROM `{t}` WHERE `{col}` = ?");
        out.extend(rows(ctx, &sql, &[dt]).await);
    }
    out.push(json!(table_column(ctx, dt).await));
    out
}

fn assert_d4(e: &FrappeError) {
    assert_eq!(e.exc, ExcType::NotImplementedError, "{e:?}");
}

// --- DocType ---

/// Insert creates the table and the default System Manager permission; saving again adds one column; delete removes the
/// DocType row and its children, the table stays (`model/delete_doc.py:delete_doc` 116-157 without `DROP TABLE`).
#[tokio::test]
async fn custom_doctype_created_changed_deleted() {
    let _serial = SERIAL.lock().await;
    const DT: &str = "KT S9 Baru";
    let mut ctx = db_ctx!();
    clean_up(&mut ctx, DT).await;
    assert_eq!(insert(&mut ctx, doctype(DT, 1)).await.unwrap(), DT);
    let item_name = |k: Option<Vec<(String, String)>>| {
        k.map(|v| v.into_iter().map(|(c, _)| c).collect::<Vec<_>>())
    };
    assert_eq!(
        table_column(&mut ctx, DT).await.unwrap(),
        [
            ("title".to_owned(), "varchar(140)".to_owned()),
            ("jumlah".to_owned(), "int(11)".to_owned()),
        ]
    );
    let permission = rows(
        &mut ctx,
        "SELECT `role`, `read`, `submit` FROM `tabDocPerm` WHERE `parent` = ?",
        &[DT],
    )
    .await;
    assert_eq!(
        permission,
        [json!({"role": "System Manager", "read": 1, "submit": 0})]
    );

    let mut doc = dict(&mut ctx, "DocType", DT).await.unwrap();
    doc["fields"]
        .as_array_mut()
        .unwrap()
        .push(json!({"fieldname": "catatan", "label": "Catatan", "fieldtype": "Small Text"}));
    save(&mut ctx, doc).await.unwrap();
    assert_eq!(
        item_name(table_column(&mut ctx, DT).await).unwrap(),
        ["title", "jumlah", "catatan"]
    );
    // A document of the new DocType can be used right away in the same transaction.
    let n = insert(
        &mut ctx,
        json!({"doctype": DT, "title": "a", "catatan": "b"}),
    )
    .await
    .unwrap();
    assert_eq!(
        rows(
            &mut ctx,
            &format!("SELECT `catatan` FROM `tab{DT}` WHERE `name` = ?"),
            &[&n]
        )
        .await,
        [json!({"catatan": "b"})]
    );

    remove(&mut ctx, "DocType", DT).await.unwrap();
    assert!(
        rows(
            &mut ctx,
            "SELECT `name` FROM `tabDocType` WHERE `name` = ?",
            &[DT]
        )
        .await
        .is_empty()
    );
    assert!(
        rows(
            &mut ctx,
            "SELECT `name` FROM `tabDocField` WHERE `parent` = ?",
            &[DT]
        )
        .await
        .is_empty()
    );
    assert!(
        table_column(&mut ctx, DT).await.is_some(),
        "the table is not dropped"
    );
    clean_up(&mut ctx, DT).await;
}

/// A type that does not fit the column content: `sql_ddl` commits the DocType and DocField rows before the
/// `ALTER TABLE` that fails, so the DocField is already `Int` while the column stays varchar (doctype.md J1, E6;
/// `incompatible_type.yaml`). Writes after the DDL (Version) do not exist.
#[tokio::test]
async fn incompatible_type_leaves_new_docfield() {
    let _serial = SERIAL.lock().await;
    const DT: &str = "KT S9 Tipe";
    let mut ctx = db_ctx!();
    clean_up(&mut ctx, DT).await;
    insert(&mut ctx, doctype(DT, 1)).await.unwrap();
    insert(&mut ctx, json!({"doctype": DT, "title": "bukan angka"}))
        .await
        .unwrap();
    ctx.db.commit_and_chain().await.unwrap();
    let before = table_column(&mut ctx, DT).await;
    let mut doc = dict(&mut ctx, "DocType", DT).await.unwrap();
    doc["fields"][0]["fieldtype"] = json!("Int");
    let e = save(&mut ctx, doc).await.unwrap_err();
    ctx.db.rollback_and_chain().await.unwrap();
    assert_eq!(e.exc, ExcType::ValidationError, "{e:?}");
    assert_eq!(
        e.message,
        format!(
            "Cannot change field type in {DT}: some existing values cannot be converted to the new type"
        )
    );
    assert_eq!(table_column(&mut ctx, DT).await, before);
    assert_eq!(
        rows(
            &mut ctx,
            "SELECT `fieldtype` FROM `tabDocField` WHERE `parent` = ? AND `fieldname` = 'title'",
            &[DT],
        )
        .await,
        [json!({"fieldtype": "Int"})]
    );
    assert!(
        rows(
            &mut ctx,
            "SELECT `name` FROM `tabVersion` WHERE `ref_doctype` = 'DocType' AND `docname` = ?",
            &[DT],
        )
        .await
        .is_empty()
    );
    clean_up(&mut ctx, DT).await;
}

/// Without `developer_mode`: a standard DocType is rejected with 417 `CannotCreateStandardDoctypeError` (K-M6-18),
/// except `in_patch`.
#[tokio::test]
async fn standard_doctype_only_via_patch() {
    let _serial = SERIAL.lock().await;
    const DT: &str = "KT S9 Standar";
    let mut ctx = db_ctx!();
    clean_up(&mut ctx, DT).await;
    let initial = footprint(&mut ctx, DT).await;
    let e = insert(&mut ctx, doctype(DT, 0)).await.unwrap_err();
    assert_eq!(e.exc, ExcType::CannotCreateStandardDoctypeError, "{e:?}");
    ctx.db.rollback_and_chain().await.unwrap();
    assert_eq!(footprint(&mut ctx, DT).await, initial);

    ctx.flags.in_patch = true;
    let outcome = insert(&mut ctx, doctype(DT, 0)).await;
    ctx.flags.in_patch = false;
    assert_eq!(outcome.unwrap(), DT);
    assert!(table_column(&mut ctx, DT).await.is_some());
    clean_up(&mut ctx, DT).await;
}

/// S-DOC-23: `developer_mode` with a standard DocType writes app files upstream. Karat answers D-4 before the first
/// write, also when the client sends `custom: 1` for a DocType that is standard in the DB. A custom DocType is still
/// accepted.
#[tokio::test]
async fn developer_mode_standard_d4_without_writes() {
    let _serial = SERIAL.lock().await;
    const DT: &str = "KT S9 Dev";
    let mut ctx = db_ctx!(("developer_mode", json!(1)));
    clean_up(&mut ctx, DT).await;
    let initial = footprint(&mut ctx, DT).await;
    assert_d4(&insert(&mut ctx, doctype(DT, 0)).await.unwrap_err());
    // Before the rollback: nothing has been written, including by DDL that commits.
    assert_eq!(footprint(&mut ctx, DT).await, initial);

    let initial = footprint(&mut ctx, "KT Simple").await;
    let mut doc = dict(&mut ctx, "DocType", "KT Simple").await.unwrap();
    doc["custom"] = json!(1);
    doc["fields"]
        .as_array_mut()
        .unwrap()
        .push(json!({"fieldname": "s9_dev", "label": "S9 Dev", "fieldtype": "Data"}));
    assert_d4(&save(&mut ctx, doc).await.unwrap_err());
    assert_eq!(footprint(&mut ctx, "KT Simple").await, initial);
    ctx.db.rollback_and_chain().await.unwrap();

    insert(&mut ctx, doctype(DT, 1)).await.unwrap();
    assert!(table_column(&mut ctx, DT).await.is_some());
    clean_up(&mut ctx, DT).await;
}

/// `sync_doctype_layouts` saves DocType Layout, which is not ported yet: D-4 before the first write.
#[tokio::test]
async fn doctype_layout_d4_without_writes() {
    let _serial = SERIAL.lock().await;
    const DT: &str = "KT S9 Layout";
    let mut ctx = db_ctx!();
    clean_up(&mut ctx, DT).await;
    insert(&mut ctx, doctype(DT, 1)).await.unwrap();
    ctx.db.commit_and_chain().await.unwrap();
    let mut doc = dict(&mut ctx, "DocType", DT).await.unwrap();
    doc["fields"]
        .as_array_mut()
        .unwrap()
        .push(json!({"fieldname": "baru", "label": "Baru", "fieldtype": "Data"}));
    exec(
        &mut ctx,
        "INSERT INTO `tabDocType Layout` (`name`, `document_type`, `route`) VALUES ('kt-s9-layout', ?, 'kt-s9-layout')",
        &[DT],
    )
    .await;
    let initial = footprint(&mut ctx, DT).await;
    assert_d4(&save(&mut ctx, doc.clone()).await.unwrap_err());
    assert_eq!(footprint(&mut ctx, DT).await, initial);
    // The transaction is still intact: DDL that commits would make this layout row survive the rollback.
    ctx.db.rollback_and_chain().await.unwrap();
    assert!(
        rows(
            &mut ctx,
            "SELECT `name` FROM `tabDocType Layout` WHERE `name` = 'kt-s9-layout'",
            &[]
        )
        .await
        .is_empty()
    );
    save(&mut ctx, doc).await.unwrap();
    clean_up(&mut ctx, DT).await;
}

/// The DocType `DocType` is loaded through the general path with its five children (V7).
#[tokio::test]
async fn doctype_loaded_with_children() {
    let _serial = SERIAL.lock().await;
    let mut ctx = db_ctx!();
    let doc = dict(&mut ctx, "DocType", "KT Simple").await.unwrap();
    for (field, child) in [("fields", "DocField"), ("permissions", "DocPerm")] {
        let n = rows(
            &mut ctx,
            &format!("SELECT `name` FROM `tab{child}` WHERE `parent` = 'KT Simple' ORDER BY `idx`"),
            &[],
        )
        .await;
        let present: Vec<Json> = doc[field]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| json!({"name": r["name"]}))
            .collect();
        assert!(!n.is_empty());
        assert_eq!(present, n, "{field}");
    }
    for field in ["actions", "links", "states"] {
        assert!(doc[field].is_array(), "{field}");
    }
}

/// `Meta(doc)` of a document that is not written yet (`setup_fields_to_fetch`): it holds the new field, and the L1 meta
/// stays the same entry. Karat does not store meta in Redis.
#[tokio::test]
async fn meta_from_document_does_not_fill_cache() {
    let _serial = SERIAL.lock().await;
    let mut ctx = db_ctx!();
    let before = karat_meta::get_meta(&mut ctx, "KT Simple").await.unwrap();
    let mut doc = dict(&mut ctx, "DocType", "KT Simple").await.unwrap();
    doc["fields"]
        .as_array_mut()
        .unwrap()
        .push(json!({"fieldname": "s9_meta", "label": "S9 Meta", "fieldtype": "Data"}));
    let st = DocState::from_dict(&mut ctx, obj(doc)).await.unwrap();
    let meta = karat_meta::loader::meta_from_doc(&mut ctx, &st.doc)
        .await
        .unwrap();
    assert!(meta.has_field("s9_meta"));
    let after = karat_meta::get_meta(&mut ctx, "KT Simple").await.unwrap();
    assert!(Arc::ptr_eq(&before, &after), "the L1 entry was replaced");
    assert!(!after.has_field("s9_meta"));
}

/// Deleting a table DocType also removes the `Table` Custom Fields that use it, not other Custom Fields; the Deleted
/// Document and the `Deleted` Comment are written (`delete_doc.py` 137-150, 236-250).
#[tokio::test]
async fn deleted_doctype_drops_table_custom_fields() {
    let _serial = SERIAL.lock().await;
    const DT: &str = "KT S9 Anak";
    let mut ctx = db_ctx!();
    clean_up(&mut ctx, DT).await;
    let mut doc = doctype(DT, 1);
    doc["istable"] = json!(1);
    insert(&mut ctx, doc).await.unwrap();
    for (name, fieldtype, options) in [
        ("kt-s9-tabel", "Table", DT),
        ("kt-s9-link", "Link", DT),
        ("kt-s9-lain", "Table", "KT Ref Doc Item"),
    ] {
        exec(
            &mut ctx,
            "INSERT INTO `tabCustom Field` (`name`, `dt`, `fieldname`, `fieldtype`, `options`) VALUES (?, 'KT Simple', ?, ?, ?)",
            &[name, name, fieldtype, options],
        )
        .await;
    }
    remove(&mut ctx, "DocType", DT).await.unwrap();
    assert_eq!(
        rows(
            &mut ctx,
            "SELECT `name` FROM `tabCustom Field` WHERE `name` LIKE 'kt-s9-%' ORDER BY `name`",
            &[]
        )
        .await,
        [json!({"name": "kt-s9-lain"}), json!({"name": "kt-s9-link"})]
    );
    for sql in [
        "SELECT `name` FROM `tabDeleted Document` WHERE `deleted_doctype` = 'DocType' AND `deleted_name` = ?",
        "SELECT `name` FROM `tabComment` WHERE `comment_type` = 'Deleted' AND `subject` = CONCAT('DocType ', ?)",
    ] {
        assert_eq!(rows(&mut ctx, sql, &[DT]).await.len(), 1, "{sql}");
    }
    // Deleting a DocType does not commit: the test rows above are rolled back too.
    ctx.db.rollback_and_chain().await.unwrap();
    clean_up(&mut ctx, DT).await;
}

/// Standard DocType: without `developer_mode` only `force` or a patch may delete it; with `developer_mode` upstream
/// removes the controller folder, so D-4 (S-DOC-23) before the first row is deleted.
#[tokio::test]
async fn standard_doctype_is_not_deleted() {
    let _serial = SERIAL.lock().await;
    const DT: &str = "KT Disable";
    let mut ctx = db_ctx!();
    let initial = footprint(&mut ctx, DT).await;
    let e = remove(&mut ctx, "DocType", DT).await.unwrap_err();
    assert_eq!(e.exc, ExcType::ValidationError, "{e:?}");
    assert_eq!(e.message, "Standard DocType can not be deleted.");
    assert_eq!(footprint(&mut ctx, DT).await, initial);

    let force = DeleteOpts {
        force: true,
        ..DeleteOpts::default()
    };
    delete_doc(&mut ctx, "DocType", &Value::from(DT), &force)
        .await
        .unwrap();
    assert_ne!(footprint(&mut ctx, DT).await, initial);
    ctx.db.rollback_and_chain().await.unwrap();
    karat_meta::cache::clear_doctype_cache(&mut ctx, DT)
        .await
        .unwrap();

    let mut ctx = db_ctx!(("developer_mode", json!(1)));
    assert_d4(&remove(&mut ctx, "DocType", DT).await.unwrap_err());
    assert_eq!(footprint(&mut ctx, DT).await, initial);

    // `check_permission_and_not_submitted` rejects another user before the `delete` permission and before
    // `delete_controllers` (`model/delete_doc.py` 306-312), with or without that permission.
    for user in ["user_sysmgr@example.com", "user_limited@example.com"] {
        ctx.set_user(user, Some("System User".into()));
        let e = remove(&mut ctx, "DocType", DT).await.unwrap_err();
        assert_eq!(e.exc, ExcType::ValidationError, "{user}: {e:?}");
        assert_eq!(
            e.message,
            "Only the Administrator can delete a standard DocType."
        );
        assert_eq!(footprint(&mut ctx, DT).await, initial, "{user}");
    }
}

// --- Module Def and Workspace ---

fn module(name: &str, custom: i64) -> Json {
    json!({"doctype": "Module Def", "module_name": name, "custom": custom, "app_name": "frappe"})
}

async fn page(ctx: &mut Ctx, name: &str) -> Vec<Json> {
    rows(
        ctx,
        "SELECT `label`, `title`, `module`, `public`, `standard`, `for_user`, `content` FROM `tabWorkspace` WHERE `name` = ?",
        &[name],
    )
    .await
}

/// A custom module creates a public page named after the module, with two welcome blocks.
#[tokio::test]
async fn custom_module_def_creates_workspace() {
    let _serial = SERIAL.lock().await;
    let mut ctx = db_ctx!();
    assert_eq!(insert(&mut ctx, module(MODULE, 1)).await.unwrap(), MODULE);
    let h = page(&mut ctx, MODULE).await;
    assert_eq!(h.len(), 1);
    assert_eq!(h[0]["label"], json!(MODULE));
    assert_eq!(h[0]["title"], json!(MODULE));
    assert_eq!(h[0]["module"], json!(MODULE));
    assert_eq!(h[0]["public"], json!(1));
    assert_eq!(h[0]["standard"], json!(0));
    let content: Json = serde_json::from_str(h[0]["content"].as_str().unwrap()).unwrap();
    assert_eq!(
        content,
        json!([
            {"type": "header", "data": {"text": format!("Welcome to the {MODULE} workspace")}},
            {"type": "paragraph", "data": {"text": "Click on the \u{22ef} menu to edit"}},
        ])
    );
    // Saving again does not create a second page.
    let doc = dict(&mut ctx, "Module Def", MODULE).await.unwrap();
    save(&mut ctx, doc).await.unwrap();
    assert_eq!(
        rows(
            &mut ctx,
            "SELECT `name` FROM `tabWorkspace` WHERE `module` = ?",
            &[MODULE]
        )
        .await,
        [json!({"name": MODULE})]
    );
    ctx.db.rollback_and_chain().await.unwrap();
}

/// Every condition of `ModuleDef.after_insert` that skips `make_module_workspace`, one by one.
#[tokio::test]
async fn module_def_without_workspace() {
    let _serial = SERIAL.lock().await;
    let mut ctx = db_ctx!();
    type SetFlags = fn(&mut karat_core::ctx::RequestFlags);
    let flag: [(&str, SetFlags); 5] = [
        ("in_install", |f| {
            f.in_install = Some("karat_fixtures".into())
        }),
        ("in_migrate", |f| f.in_migrate = true),
        ("in_patch", |f| f.in_patch = true),
        ("in_import", |f| f.in_import = true),
        ("in_fixtures", |f| f.in_fixtures = true),
    ];
    for (item_name, install) in flag {
        let mut under_test = ctx.flags.clone();
        install(&mut under_test);
        let prior = std::mem::replace(&mut ctx.flags, under_test);
        let outcome = insert(&mut ctx, module(MODULE, 1)).await;
        ctx.flags = prior;
        outcome.unwrap_or_else(|e| panic!("{item_name}: {e:?}"));
        assert!(page(&mut ctx, MODULE).await.is_empty(), "{item_name}");
        ctx.db.rollback_and_chain().await.unwrap();
    }

    insert(&mut ctx, module(MODULE, 0)).await.unwrap();
    assert!(page(&mut ctx, MODULE).await.is_empty(), "not custom");
    ctx.db.rollback_and_chain().await.unwrap();

    exec(
        &mut ctx,
        "DELETE FROM `tabModule Def` WHERE `name` = 'Private'",
        &[],
    )
    .await;
    exec(
        &mut ctx,
        "DELETE FROM `tabWorkspace` WHERE `name` = 'Private'",
        &[],
    )
    .await;
    insert(&mut ctx, module("Private", 1)).await.unwrap();
    assert!(page(&mut ctx, "Private").await.is_empty(), "Private");
    ctx.db.rollback_and_chain().await.unwrap();

    // Control: without those conditions the page is created.
    insert(&mut ctx, module(MODULE, 1)).await.unwrap();
    assert_eq!(page(&mut ctx, MODULE).await.len(), 1);
    ctx.db.rollback_and_chain().await.unwrap();
}

/// A page left over from a module with the same name is reused; a page of another module is not touched.
#[tokio::test]
async fn module_def_reuses_old_page() {
    let _serial = SERIAL.lock().await;
    let mut ctx = db_ctx!();
    for owner in [MODULE, "Karat Fixtures V4"] {
        exec(
            &mut ctx,
            "INSERT INTO `tabWorkspace` (`name`, `label`, `title`, `module`, `public`, `content`) VALUES (?, ?, 'lama', ?, 1, '[]')",
            &[MODULE, MODULE, owner],
        )
        .await;
        let before = page(&mut ctx, MODULE).await;
        insert(&mut ctx, module(MODULE, 1))
            .await
            .unwrap_or_else(|e| panic!("{owner}: {e:?}"));
        assert_eq!(page(&mut ctx, MODULE).await, before, "{owner}");
        // `module_page`: a page of another module is not given to the caller.
        let item_name = karat_doc::workspace::make_module_workspace(&mut ctx, MODULE)
            .await
            .unwrap();
        assert_eq!(
            item_name.is_some(),
            owner == MODULE,
            "{owner}: {item_name:?}"
        );
        ctx.db.rollback_and_chain().await.unwrap();
    }
}

/// `ModuleDef.on_trash`: a module that has a Sidebar is D-4 before the first write; the Custom Sidebar layer is deleted
/// too, and its page stays.
#[tokio::test]
async fn module_def_deleted() {
    let _serial = SERIAL.lock().await;
    const COUNTS: &str = "SELECT (SELECT COUNT(*) FROM `tabModule Def` WHERE `name` = 'KT S9 Modul') AS `modul`, \
        (SELECT COUNT(*) FROM `tabCustom Sidebar` WHERE `module` = 'KT S9 Modul') AS `lapisan`, \
        (SELECT COUNT(*) FROM `tabDeleted Document` WHERE `deleted_name` = 'KT S9 Modul') AS `salinan`";
    let mut ctx = db_ctx!();
    insert(&mut ctx, module(MODULE, 1)).await.unwrap();
    for table in ["tabSidebar", "tabCustom Sidebar"] {
        let sql = format!("INSERT INTO `{table}` (`name`, `module`) VALUES ('kt-s9-sidebar', ?)");
        exec(&mut ctx, &sql, &[MODULE]).await;
    }
    assert_d4(&remove(&mut ctx, "Module Def", MODULE).await.unwrap_err());
    let intact = json!({"modul": 1, "lapisan": 1, "salinan": 0});
    assert_eq!(rows(&mut ctx, COUNTS, &[]).await[0], intact);
    exec(
        &mut ctx,
        "DELETE FROM `tabSidebar` WHERE `name` = 'kt-s9-sidebar'",
        &[],
    )
    .await;
    remove(&mut ctx, "Module Def", MODULE).await.unwrap();
    let clean = json!({"modul": 0, "lapisan": 0, "salinan": 1});
    assert_eq!(rows(&mut ctx, COUNTS, &[]).await[0], clean);
    assert_eq!(page(&mut ctx, MODULE).await.len(), 1);
    ctx.db.rollback_and_chain().await.unwrap();
}

/// `CustomSidebar.validate_target`: a layer with an outdated module follows the module of its Sidebar once it is saved,
/// so that deleting the old module does not delete it too.
#[tokio::test]
async fn layer_module_follows_sidebar() {
    let _serial = SERIAL.lock().await;
    const LAYERS: &str = "SELECT `module`, (SELECT COUNT(*) FROM `tabSidebar Item` WHERE `parent` = layer.`name` \
        AND `link_to` = 'KT S9 Halaman') AS `baris` FROM `tabCustom Sidebar` layer \
        WHERE `sidebar` = 'KT Sidebar' AND IFNULL(`user`, '') = ''";
    let mut ctx = db_ctx!();
    let change = "UPDATE `tabCustom Sidebar` SET `module` = ? WHERE `sidebar` = 'KT Sidebar'";
    exec(&mut ctx, change, &["Karat Fixtures V4"]).await;
    let old = json!({"module": "Karat Fixtures V4", "baris": 0});
    assert_eq!(rows(&mut ctx, LAYERS, &[]).await, [old]);
    let item = obj(json!({
        "type": "Link", "label": "KT S9 Halaman", "link_type": "Workspace", "link_to": "KT S9 Halaman",
    }));
    karat_doc::custom_sidebar::add_site_sidebar_item(&mut ctx, "Karat Fixtures", &item)
        .await
        .unwrap();
    let new = json!({"module": "Karat Fixtures", "baris": 1});
    assert_eq!(rows(&mut ctx, LAYERS, &[]).await, [new]);
    ctx.db.rollback_and_chain().await.unwrap();
}

/// Workspace save by a client: the module is mandatory, widget labels are unique, and the content of a standard page
/// belongs to the app. The app file import (`ignore_validate`) sanitizes `content`.
#[tokio::test]
async fn workspace_saved() {
    let _serial = SERIAL.lock().await;
    const PAGE: &str = "KT S9 Halaman";
    let mut ctx = db_ctx!();
    let doc = |public: i64, extra: Json| {
        let mut d = obj(json!({
            "doctype": "Workspace", "label": PAGE, "title": PAGE, "public": public,
            "module": "Karat Fixtures V4", "content": "[{\"data\": {\"text\": \"<b>x</b>\"}}]",
        }));
        d.extend(obj(extra));
        d
    };
    let pintasan =
        json!({"label": "a", "type": "Report", "link_to": "Permitted Documents For User"});
    for (case, content, message) in [
        (
            "duplicate label",
            doc(1, json!({"shortcuts": [pintasan, pintasan]})),
            "Duplicate Shortcut labels",
        ),
        (
            "Private module",
            doc(1, json!({"module": "Private"})),
            "A shared workspace needs a module other than Private.",
        ),
        (
            "not a list",
            doc(1, json!({"content": "{}"})),
            "Content data shoud be a list",
        ),
    ] {
        if case == "Private module" {
            let present = "SELECT `name` FROM `tabModule Def` WHERE `name` = 'Private'";
            if rows(&mut ctx, present, &[]).await.is_empty() {
                insert(&mut ctx, module("Private", 1)).await.unwrap();
            }
        }
        let e = insert(&mut ctx, Json::Object(content)).await.unwrap_err();
        assert!(e.message.contains(message), "{case}: {e:?}");
        assert!(page(&mut ctx, PAGE).await.is_empty(), "{case}");
    }
    ctx.db.savepoint("standar").await.unwrap();
    let content = json!({"standard": 1, "shortcuts": [pintasan]});
    insert(&mut ctx, Json::Object(doc(1, content)))
        .await
        .unwrap();
    let mut old = dict(&mut ctx, "Workspace", PAGE).await.unwrap();
    assert_eq!(
        old["shortcuts"][0]["report_ref_doctype"],
        rows(
            &mut ctx,
            "SELECT `ref_doctype` FROM `tabReport` WHERE `name` = 'Permitted Documents For User'",
            &[]
        )
        .await[0]["ref_doctype"]
    );
    old["icon"] = json!("grid");
    save(&mut ctx, old).await.unwrap();
    let mut old = dict(&mut ctx, "Workspace", PAGE).await.unwrap();
    old["content"] = json!("[]");
    let e = save(&mut ctx, old).await.unwrap_err();
    assert!(e.message.contains("can't be edited directly"), "{e:?}");
    ctx.db.rollback_to("standar").await.unwrap();
    // `sanitize_content`: JSON above the size limit (DEV-82) is an error and nothing is stored; content that is not
    // JSON is passed to the Long Text sanitizer as upstream does.
    let over = format!("[0{}]", ",0".repeat(karat_core::limits::JSON_VALUES));
    for (content, saved) in [
        (over.as_str(), None),
        ("<b>x</b><script>y</script>", Some("<b>x</b>")),
    ] {
        let mut st = DocState::from_dict(&mut ctx, doc(1, json!({"content": content})))
            .await
            .unwrap();
        st.flags.ignore_validate = true;
        ctx.db.savepoint("isi").await.unwrap();
        let outcome = lifecycle::insert(&mut ctx, &mut st).await;
        assert_eq!(
            outcome.err().map(|e| e.exc),
            saved.is_none().then_some(ExcType::JSONDecodeError)
        );
        let entry = page(&mut ctx, PAGE).await;
        let content: Vec<_> = entry.iter().map(|b| b["content"].as_str()).collect();
        assert_eq!(content, saved.map(Some).into_iter().collect::<Vec<_>>());
        ctx.db.rollback_to("isi").await.unwrap();
    }
    let mut st = DocState::from_dict(&mut ctx, doc(1, json!({})))
        .await
        .unwrap();
    st.flags.ignore_validate = true;
    lifecycle::insert(&mut ctx, &mut st).await.unwrap();
    assert_eq!(
        page(&mut ctx, PAGE).await[0]["content"],
        json!(r#"[{"data": {"text": "\u003cb\u003ex\u003c/b\u003e"}}]"#)
    );
    ctx.db.rollback_and_chain().await.unwrap();
}
