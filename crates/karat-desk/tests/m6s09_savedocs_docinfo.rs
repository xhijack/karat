//! M6 S9 (M6-D12, rule ADR 0003 K-M5-52): `savedocs` of DocType and Custom Field commits in DDL
//! (`frappe.db.updatedb`) before `send_updated_docs` -> `get_docinfo`, which answers D-4 S-DESK-09 for Comment
//! markdown outside the subset (here a table). That D-4 must be answered before the DDL: 501 without a new column,
//! DocType row, or Custom Field.
//!
//! Control with a plain text comment: the same save succeeds.
//!
//! Other tests call DocType through the real client handlers (`savedocs`, `frappe.client.*`, `run_doc_method`):
//! `permissions` rows with `submit`/`cancel` are accepted ([`karat_doc::shadow`]), and a batch that contains a
//! DocType is rejected before the first document is written.
//!
//! DDL commits, so every test uses its own DocType and removes it at the start and the end. Without
//! `KARAT_TEST_SITES` the tests are skipped.
//!
//! ```sh
//! KARAT_TEST_SITES=$PWD/var/sites-karat_m6s09 cargo test -p karat-desk --test m6s09_savedocs_docinfo
//! ```

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::{Ctx, ExcType, FrappeError, RequestHead, SystemClock, Value};
use karat_http::Registry;
use serde_json::{Value as Json, json};
use std::path::PathBuf;
use std::sync::Arc;

const DT: &str = "KT S9 Docinfo";
const MARKDOWN_TABLE: &str = "a | b\n--- | ---\n1 | 2";

/// The tests in this file remove the same Comments, Versions, and Permission Logs and run DDL; they run one at a
/// time.
static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn new_ctx() -> Option<Ctx> {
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
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../var");
    ctx.ext.insert(Arc::new(karat_http::ServerPaths {
        apps: karat_core::AppFiles::new(root.join("apps")),
        assets: root.join("assets").into(),
        sites: PathBuf::new(),
    }));
    karat_jobs::testing::install(&mut ctx, &Registry::default());
    Some(ctx)
}

async fn exec(ctx: &mut Ctx, sql: &str, params: &[&str]) {
    let params: Vec<Value> = params.iter().map(|p| Value::from(*p)).collect();
    karat_db::execute(&mut ctx.db, sql, &params).await.unwrap();
}

async fn tally(ctx: &mut Ctx, sql: &str, params: &[&str]) -> i64 {
    let params: Vec<Value> = params.iter().map(|p| Value::from(*p)).collect();
    let rows = karat_db::sql(&mut ctx.db, sql, &params).await.unwrap();
    rows[0].get("n").and_then(Value::as_i64).unwrap()
}

async fn clean_up(ctx: &mut Ctx, dt: &str) {
    exec(ctx, &format!("DROP TABLE IF EXISTS `tab{dt}`"), &[]).await;
    for (table, col) in [
        ("tabDocField", "parent"),
        ("tabDocPerm", "parent"),
        ("tabDocType", "name"),
        ("tabCustom Field", "dt"),
        ("tabVersion", "docname"),
        ("tabPermission Log", "for_document"),
    ] {
        exec(
            ctx,
            &format!("DELETE FROM `{table}` WHERE `{col}` = ?"),
            &[dt],
        )
        .await;
    }
    exec(
        ctx,
        "DELETE FROM `tabComment` WHERE `name` LIKE 'kt-s9-docinfo%'",
        &[],
    )
    .await;
    ctx.db.commit_and_chain().await.unwrap();
    karat_meta::cache::clear_doctype_cache(ctx, dt)
        .await
        .unwrap();
}

/// Replace the Comments on `(doctype, name)` and commit.
async fn comment_record(ctx: &mut Ctx, doctype: &str, name: &str, content: &str) {
    exec(
        ctx,
        "DELETE FROM `tabComment` WHERE `name` = 'kt-s9-docinfo'",
        &[],
    )
    .await;
    exec(
        ctx,
        "INSERT INTO `tabComment` (`name`, `creation`, `modified`, `owner`, `modified_by`, `comment_type`, \
         `reference_doctype`, `reference_name`, `content`) \
         VALUES ('kt-s9-docinfo', NOW(6), NOW(6), 'Administrator', 'Administrator', 'Comment', ?, ?, ?)",
        &[doctype, name, content],
    )
    .await;
    ctx.db.commit_and_chain().await.unwrap();
}

/// Handler of the method `path`; the caller manages the transaction.
async fn run(ctx: &mut Ctx, path: &str, form: Json) -> Result<Option<Json>, FrappeError> {
    let mut reg = Registry::new();
    karat_desk::register(&mut reg);
    let spec = reg.get(path).unwrap().clone();
    let Json::Object(form) = form else {
        panic!("form must be an object")
    };
    let args = spec.bind(&form).unwrap();
    (spec.handler)(ctx, args).await
}

/// The method `path` like one request: commit on success, rollback on error.
async fn call(ctx: &mut Ctx, path: &str, form: Json) -> Result<Option<Json>, FrappeError> {
    let res = run(ctx, path, form).await;
    if res.is_err() {
        ctx.db.rollback_and_chain().await.unwrap();
    } else {
        ctx.db.commit_and_chain().await.unwrap();
    }
    res
}

async fn savedocs(ctx: &mut Ctx, doc: &Json) -> Result<(), FrappeError> {
    let form = json!({"doc": doc.to_string(), "action": "Save"});
    call(ctx, "frappe.desk.form.save.savedocs", form)
        .await
        .map(|_| ())
}

/// The DocType document `name` as Desk sends it (`as_dict`).
async fn document(ctx: &mut Ctx, name: &str) -> Json {
    document_of(ctx, "DocType", name).await
}

async fn document_of(ctx: &mut Ctx, doctype: &str, name: &str) -> Json {
    let st = karat_doc::get_doc(ctx, doctype, name, false)
        .await
        .unwrap()
        .unwrap();
    let doc = karat_doc::as_dict(&st.doc, &st.metas, karat_doc::AsDict { no_nulls: true }).unwrap();
    ctx.db.rollback_and_chain().await.unwrap();
    Json::Object(doc)
}

fn new_doctype(name: &str) -> Json {
    json!({
        "doctype": "DocType", "name": name, "module": "Karat Fixtures V4", "custom": 1,
        "naming_rule": "Random", "autoname": "hash",
        "fields": [{"fieldname": "judul", "label": "Judul", "fieldtype": "Data"}],
    })
}

fn assert_table_error(outcome: Result<(), FrappeError>, case: &str) {
    let e = outcome.expect_err(case);
    assert_eq!(e.exc, ExcType::NotImplementedError, "{case}: {e:?}");
    assert!(e.message.contains("(table)"), "{case}: {e:?}");
}

const DOCTYPE_EXISTS: &str = "SELECT COUNT(*) AS `n` FROM `tabDocType` WHERE `name` = ?";
const TABLE_EXISTS: &str = "SELECT COUNT(*) AS `n` FROM `information_schema`.`tables` WHERE `table_schema` = DATABASE() AND `table_name` = ?";
const COLUMN_EXISTS: &str = "SELECT COUNT(*) AS `n` FROM `information_schema`.`columns` WHERE `table_schema` = DATABASE() AND `table_name` = ? AND `column_name` = ?";

/// A new DocType, an existing DocType, then a new Custom Field, each with a Comment with a table on its final name.
#[tokio::test]
async fn savedocs_ddl_docinfo_d4_before_ddl() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = new_ctx().await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let ctx = &mut ctx;
    let table = format!("tab{DT}");
    clean_up(ctx, DT).await;

    // New DocType: a Comment of a DocType of the same name that was deleted earlier (`delete_doc` does not remove it).
    let new = json!({
        "doctype": "DocType", "name": "new-doctype-kts9", "__islocal": 1, "__newname": DT,
        "module": "Karat Fixtures V4", "custom": 1, "naming_rule": "Random", "autoname": "hash",
        "fields": [{"doctype": "DocField", "name": "new-docfield-kts9", "__islocal": 1, "fieldname": "judul",
                    "label": "Judul", "fieldtype": "Data", "parentfield": "fields", "idx": 1}],
    });
    comment_record(ctx, "DocType", DT, MARKDOWN_TABLE).await;
    assert_table_error(savedocs(ctx, &new).await, "new DocType");
    assert_eq!(tally(ctx, TABLE_EXISTS, &[&table]).await, 0);
    assert_eq!(tally(ctx, DOCTYPE_EXISTS, &[DT]).await, 0);
    comment_record(ctx, "DocType", DT, "teks biasa").await;
    savedocs(ctx, &new).await.unwrap();
    assert_eq!(tally(ctx, COLUMN_EXISTS, &[&table, "judul"]).await, 1);

    // Existing DocType with one new field.
    let mut old = document(ctx, DT).await;
    old["fields"].as_array_mut().unwrap().push(json!({
        "doctype": "DocField", "name": "new-docfield-kts9-2", "__islocal": 1, "fieldname": "catatan",
        "label": "Catatan", "fieldtype": "Data", "parentfield": "fields", "idx": 2,
    }));
    comment_record(ctx, "DocType", DT, MARKDOWN_TABLE).await;
    assert_table_error(savedocs(ctx, &old).await, "old DocType");
    assert_eq!(tally(ctx, COLUMN_EXISTS, &[&table, "catatan"]).await, 0);
    comment_record(ctx, "DocType", DT, "teks biasa").await;
    savedocs(ctx, &old).await.unwrap();
    assert_eq!(tally(ctx, COLUMN_EXISTS, &[&table, "catatan"]).await, 1);

    // A DocType with a table that becomes Single and `autoincrement` at once: the sequence and `MODIFY name` follow
    // the old meta.
    let mut single = document(ctx, DT).await;
    single["issingle"] = json!(1);
    single["naming_rule"] = json!("Autoincrement");
    single["autoname"] = json!("autoincrement");
    comment_record(ctx, "DocType", DT, MARKDOWN_TABLE).await;
    assert_table_error(savedocs(ctx, &single).await, "becomes a Single");
    let unchanged = "SELECT COUNT(*) AS `n` FROM `tabDocType` WHERE `name` = ? AND `issingle` = 0 AND `autoname` = 'hash'";
    assert_eq!(tally(ctx, unchanged, &[DT]).await, 1);

    // New Custom Field: its name `<dt>-<fieldname>` is set by the controller, not by the client.
    let field = json!({
        "doctype": "Custom Field", "name": "new-custom-field-kts9", "__islocal": 1, "dt": DT,
        "label": "Kode Gudang", "fieldtype": "Data", "insert_after": "judul",
    });
    let item_name = format!("{DT}-custom_kode_gudang");
    let table_column = [table.as_str(), "custom_kode_gudang"];
    comment_record(ctx, "Custom Field", &item_name, MARKDOWN_TABLE).await;
    assert_table_error(savedocs(ctx, &field).await, "new Custom Field");
    assert_eq!(tally(ctx, COLUMN_EXISTS, &table_column).await, 0);
    comment_record(ctx, "Custom Field", &item_name, "teks biasa").await;
    savedocs(ctx, &field).await.unwrap();
    assert_eq!(tally(ctx, COLUMN_EXISTS, &table_column).await, 1);
    clean_up(ctx, DT).await;
}

/// Comments whose HTML costs more than half of the budget of one request (DEV-82): `savedocs` of DocType and
/// `getdoc` of Error Log, which commit midway, succeed because the docinfo after the commit uses the result of the
/// pre-check.
#[tokio::test]
async fn docinfo_uses_precheck_result() {
    let _serial = SERIAL.lock().await;
    const DT: &str = "KT S9 Sekali";
    const LOG: &str = "kt-s9-docinfo-log";
    let Some(mut ctx) = new_ctx().await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let ctx = &mut ctx;
    let discard = "DELETE FROM `tabError Log` WHERE `name` = ?";
    clean_up(ctx, DT).await;
    exec(ctx, discard, &[LOG]).await;
    let attributes = (0..(7 * karat_core::limits::HTML_WORK / 5).isqrt()).map(|i| format!(" a{i}"));
    let content = format!("<p{}>x</p>", attributes.collect::<String>());
    let outcome =
        |ctx: &mut Ctx| ctx.response.remove("docinfo").unwrap()["comments"][0]["content"].take();

    let new = json!({"doc": new_doctype(DT).to_string()});
    call(ctx, "frappe.client.insert", new).await.unwrap();
    let mut doc = document(ctx, DT).await;
    doc["description"] = json!("sekali");
    comment_record(ctx, "DocType", DT, &content).await;
    let saved = Box::pin(savedocs(ctx, &doc));
    karat_core::html::per_request(saved).await.unwrap();
    assert_eq!(outcome(ctx), json!("<p>x</p>"));

    let sql = "INSERT INTO `tabError Log` (`name`, `creation`, `modified`, `seen`) VALUES (?, NOW(6), NOW(6), 0)";
    exec(ctx, sql, &[LOG]).await;
    comment_record(ctx, "Error Log", LOG, &content).await;
    let form = json!({"doctype": "Error Log", "name": LOG});
    let reading = Box::pin(call(ctx, "frappe.desk.form.load.getdoc", form));
    karat_core::html::per_request(reading).await.unwrap();
    assert_eq!(outcome(ctx), json!("<p>x</p>"));
    exec(ctx, discard, &[LOG]).await;
    clean_up(ctx, DT).await;
}

/// `permissions` rows always contain the DocPerm fields `submit` and `cancel`, which are also names of `Document`
/// methods: a DocType is accepted on every client path, also when `before_insert` has only just added the
/// permission. Other keys named like a method are still D-4.
#[tokio::test]
async fn doctype_with_permissions_via_client_path() {
    let _serial = SERIAL.lock().await;
    const DT: &str = "KT S9 Klien";
    let Some(mut ctx) = new_ctx().await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let ctx = &mut ctx;
    clean_up(ctx, DT).await;
    let new = json!({"doc": new_doctype(DT).to_string()});
    let out = call(ctx, "frappe.client.insert", new)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(out["permissions"][0]["role"], json!("System Manager"));
    assert_eq!(out["permissions"][0]["submit"], json!(0));
    assert_eq!(tally(ctx, TABLE_EXISTS, &[&format!("tab{DT}")]).await, 1);

    let mut doc = document(ctx, DT).await;
    doc["permissions"][0]["cancel"] = json!(0);
    doc["description"] = json!("disimpan savedocs");
    savedocs(ctx, &doc).await.unwrap();
    let form =
        json!({"doctype": "DocType", "name": DT, "fieldname": "description", "value": "set_value"});
    let out = call(ctx, "frappe.client.set_value", form)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(out["description"], json!("set_value"));

    // `doctype.js` `onload`: `frm.call("check_pending_migration")` sends the whole document. KT Validate has the
    // submit permission.
    for name in [DT, "KT Validate"] {
        let docs = document(ctx, name).await.to_string();
        let form = json!({"docs": docs, "method": "check_pending_migration"});
        call(ctx, "run_doc_method", form).await.unwrap();
    }
    // A function of the `DocType` class that is not whitelisted (`frappe/__init__.py:is_whitelisted`), then an
    // attribute that does not exist (`getattr` in `handler.py:run_doc_method`, with the CPython suggestion). Read from
    // the source, not measured on the OE yet.
    let form = |method: &str| json!({"dt": "DocType", "dn": DT, "method": method});
    for method in ["validate", "make_repeatable"] {
        let e = call(ctx, "run_doc_method", form(method)).await.unwrap_err();
        assert_eq!(e.exc, ExcType::PermissionError, "{method}: {e:?}");
        let function = format!("frappe.core.doctype.doctype.doctype.{method}");
        assert!(e.message.contains(&function), "{method}: {}", e.message);
    }
    for (method, suggestion) in [
        ("nope", ""),
        (
            "check_pending_migratio",
            ". Did you mean: 'check_pending_migration'?",
        ),
    ] {
        let e = call(ctx, "run_doc_method", form(method)).await.unwrap_err();
        assert_eq!(e.exc, ExcType::AttributeError, "{method}: {e:?}");
        assert_eq!(
            e.message,
            format!("'DocType' object has no attribute '{method}'{suggestion}")
        );
    }

    let mut doc = document(ctx, DT).await;
    doc["permissions"][0]["save"] = json!(1);
    let e = savedocs(ctx, &doc).await.unwrap_err();
    assert_eq!(e.exc, ExcType::NotImplementedError, "{e:?}");
    assert!(e.message.contains("child row key \"save\""), "{e:?}");
    clean_up(ctx, DT).await;
}

/// Fields with the same name as a `Document` method in a parent document (`submit`, `cancel`, `delete` of Custom
/// DocPerm): `run_doc_method` on the whole document works, because `add_comment` does not call that method.
#[tokio::test]
async fn field_named_like_method_via_run_doc_method() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = new_ctx().await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let ctx = &mut ctx;
    let sql = "SELECT `name` FROM `tabCustom DocPerm` ORDER BY `name` LIMIT 1";
    let rows = karat_db::sql(&mut ctx.db, sql, &[]).await.unwrap();
    let name = karat_doc::pyval::cstr(rows[0].get("name").unwrap());
    let doc = document_of(ctx, "Custom DocPerm", &name).await;
    assert!(doc.get("submit").is_some(), "{doc}");
    let form = json!({
        "docs": doc.to_string(), "method": "add_comment", "args": "{\"text\": \"s9 field method\"}",
    });
    let out = run(ctx, "run_doc_method", form).await;
    ctx.db.rollback_and_chain().await.unwrap();
    let out = out.unwrap().unwrap();
    assert_eq!(out["reference_doctype"], json!("Custom DocPerm"));
    assert_eq!(out["content"], json!("s9 field method"));
}

/// The deepest save path of DocType: savedocs -> DocType -> Custom Field `auto_repeat` (`make_repeatable`) ->
/// Document Follow for a creator who follows their documents. Running out of stack kills the process instead of
/// answering an error, so this path must fit in the default stack of a test thread (2 MiB, the same as a tokio
/// worker).
#[tokio::test]
async fn auto_repeat_followed_by_its_creator() {
    let _serial = SERIAL.lock().await;
    const DT: &str = "KT S9 Ulang";
    const USER: &str = "user_sysmgr@example.com";
    let Some(mut ctx) = new_ctx().await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let ctx = &mut ctx;
    let follow = "UPDATE `tabUser` SET `follow_created_documents` = ?, `document_follow_notify` = ? WHERE `name` = ?";
    let discard = "DELETE FROM `tabDocument Follow` WHERE `ref_docname` LIKE 'KT S9 Ulang%'";
    clean_up(ctx, DT).await;
    exec(ctx, discard, &[]).await;
    ctx.db.commit_and_chain().await.unwrap();
    call(
        ctx,
        "frappe.client.insert",
        json!({"doc": new_doctype(DT).to_string()}),
    )
    .await
    .unwrap();
    exec(ctx, follow, &["1", "1", USER]).await;
    ctx.db.commit_and_chain().await.unwrap();

    let mut doc = document(ctx, DT).await;
    doc["allow_auto_repeat"] = json!(1);
    ctx.set_user(USER, Some("System User".into()));
    let outcome = Box::pin(savedocs(ctx, &doc)).await;
    ctx.set_user("Administrator", Some("System User".into()));
    exec(ctx, follow, &["0", "0", USER]).await;
    ctx.db.commit_and_chain().await.unwrap();
    outcome.unwrap();
    let table_column = [&format!("tab{DT}") as &str, "auto_repeat"];
    assert_eq!(tally(ctx, COLUMN_EXISTS, &table_column).await, 1);
    let followed = "SELECT COUNT(*) AS `n` FROM `tabDocument Follow` WHERE `ref_doctype` = 'Custom Field' AND `ref_docname` = ? \
                   AND `user` = ?";
    let field = format!("{DT}-auto_repeat");
    assert_eq!(tally(ctx, followed, &[&field, USER]).await, 1);
    exec(ctx, discard, &[]).await;
    clean_up(ctx, DT).await;
}

/// Saving a DocType commits, so a D-4 of the next document in the batch cannot take it back: a batch with a DocType
/// and other documents is rejected before the first document. One DocType per call still works.
#[tokio::test]
async fn batch_with_doctype_rejected_before_writes() {
    let _serial = SERIAL.lock().await;
    const DT: &str = "KT S9 Batch";
    const TITLE: &str = "e2e-s9-batch";
    let Some(mut ctx) = new_ctx().await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let ctx = &mut ctx;
    clean_up(ctx, DT).await;
    let simple_exists =
        "SELECT COUNT(*) AS `n` FROM `tabKT Simple` WHERE `title` LIKE 'e2e-s9-batch%'";
    exec(
        ctx,
        "DELETE FROM `tabKT Simple` WHERE `title` LIKE 'e2e-s9-batch%'",
        &[],
    )
    .await;
    ctx.db.commit_and_chain().await.unwrap();

    let simple = json!({"doctype": "KT Simple", "title": TITLE});
    let entry = json!({
        "doctype": "DocField", "parenttype": "DocType", "parent": "KT Simple", "parentfield": "fields",
        "fieldname": "s9_batch", "label": "S9 Batch", "fieldtype": "Data",
    });
    for docs in [
        json!([new_doctype(DT), simple]),
        json!([simple, new_doctype(DT)]),
        json!([simple, entry]),
    ] {
        let form = json!({"docs": docs.to_string()});
        let e = call(ctx, "frappe.client.insert_many", form)
            .await
            .unwrap_err();
        assert_eq!(e.exc, ExcType::NotImplementedError, "{e:?}");
        assert!(e.message.contains("frappe.client.insert_many"), "{e:?}");
        assert_eq!(tally(ctx, DOCTYPE_EXISTS, &[DT]).await, 0);
        assert_eq!(tally(ctx, simple_exists, &[]).await, 0);
    }

    let form = json!({"docs": json!([new_doctype(DT)]).to_string()});
    let out = call(ctx, "frappe.client.insert_many", form).await.unwrap();
    assert_eq!(out, Some(json!([DT])));
    let form = json!({"docs": json!([simple]).to_string()});
    let item_name = call(ctx, "frappe.client.insert_many", form)
        .await
        .unwrap()
        .unwrap();

    let change = json!({"doctype": "DocType", "docname": DT, "description": "bulk"});
    let change_simple =
        json!({"doctype": "KT Simple", "docname": item_name[0], "title": "e2e-s9-batch-2"});
    let content =
        "SELECT COUNT(*) AS `n` FROM `tabDocType` WHERE `name` = ? AND `description` = 'bulk'";
    let form = json!({"docs": json!([change, change_simple]).to_string()});
    let e = call(ctx, "frappe.client.bulk_update", form)
        .await
        .unwrap_err();
    assert_eq!(e.exc, ExcType::NotImplementedError, "{e:?}");
    assert!(e.message.contains("frappe.client.bulk_update"), "{e:?}");
    assert_eq!(tally(ctx, content, &[DT]).await, 0);
    let form = json!({"docs": json!([change]).to_string()});
    let out = call(ctx, "frappe.client.bulk_update", form).await.unwrap();
    assert_eq!(out, Some(json!({"failed_docs": []})));
    assert_eq!(tally(ctx, content, &[DT]).await, 1);

    exec(
        ctx,
        "DELETE FROM `tabKT Simple` WHERE `title` LIKE 'e2e-s9-batch%'",
        &[],
    )
    .await;
    clean_up(ctx, DT).await;
}
