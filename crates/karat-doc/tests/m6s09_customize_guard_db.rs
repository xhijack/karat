//! M6 S9: Customize Form, Custom Field, and DocType check the S-DOC-08 guard of the documents written after the DDL
//! before the first DDL (ADR 0003 "Perluasan K-M5-70"). DDL commits, so a D-4 afterwards on Property Setter, the
//! Comment `Deleted`, the Custom Field `auto_repeat`, Permission Log, Version, Document Follow, Deleted Document,
//! DocType Layout, or the rows of DocType Link, DocType Action, and DocType State (K-M6-46) cannot be undone by a
//! rollback. `trim_table` is checked for the same reason.
//!
//! A binary of its own: the configuration (Webhook) must be committed to be readable by the detached connection of
//! `guard::active_config`, and while it is active it makes Property Setter saves in other tests answer D-4. One test,
//! its cases run in order. Without `KARAT_TEST_SITES` the test is skipped.
//!
//! ```sh
//! KARAT_TEST_SITES=$PWD/var/sites-karat_m6s09 cargo test -p karat-doc --test m6s09_customize_guard_db
//! ```

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::{Ctx, ExcType, RequestHead, SystemClock, Value};
use karat_doc::custom::custom_field::{create_custom_field, rename_fieldname};
use karat_doc::custom::customize_form;
use karat_doc::{DocState, lifecycle};
use serde_json::{Value as Json, json};
use std::path::PathBuf;
use std::sync::Arc;

const DT: &str = "KT Simple";
/// A custom DocType that belongs to this test (empty, `autoname: hash`), for Custom Field and DocType saves.
const CUSTOM_DT: &str = "KT S9 Pagar";
const CFG: &str = "s9-pagar-customize";
/// A System Manager who follows the documents they create during one case ([`follow`]).
const FOLLOWER: &str = "user_sysmgr@example.com";

/// An Administrator request with a new `Sites` registry, so the L1 of `GuardCache` is empty.
async fn ctx() -> Option<Ctx> {
    let sites = std::env::var("KARAT_TEST_SITES").ok()?;
    let site = karat_db::Sites::new(PathBuf::from(sites))
        .get("karat.localhost")
        .await
        .unwrap();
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
    // The app module map (`module_app`) for DocType saves.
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

/// An active Webhook on `doctype` (committed), or no test Webhook when `None`.
async fn webhook(doctype: Option<&str>) {
    let doctypes: Vec<&str> = doctype.into_iter().collect();
    webhooks(&doctypes).await;
}

/// An active Webhook on each of `doctypes` (committed), replacing the previous test Webhooks.
async fn webhooks(doctypes: &[&str]) {
    let mut c = ctx().await.unwrap();
    karat_db::execute(
        &mut c.db,
        &format!("DELETE FROM `tabWebhook` WHERE `name` LIKE '{CFG}%'"),
        &[],
    )
    .await
    .unwrap();
    for (i, dt) in doctypes.iter().enumerate() {
        karat_db::execute(
            &mut c.db,
            "INSERT INTO `tabWebhook` (`name`, `enabled`, `webhook_doctype`, `webhook_docevent`, `request_url`) \
             VALUES (?, 1, ?, 'on_update', 'http://127.0.0.1:9/s9')",
            &[Value::Str(format!("{CFG}-{i}")), Value::from(*dt)],
        )
        .await
        .unwrap();
    }
    c.db.commit_and_chain().await.unwrap();
}

/// Customize Form of `KT Simple` after `fetch_to_customize`.
async fn customize(ctx: &mut Ctx) -> DocState {
    let mut st = DocState::new_doc(ctx, "Customize Form").await.unwrap();
    st.doc.set("doc_type", Value::from(DT));
    customize_form::fetch_to_customize(ctx, &mut st)
        .await
        .unwrap();
    st
}

fn title(st: &mut DocState) -> &mut karat_core::Document {
    st.doc
        .children
        .get_mut("fields")
        .unwrap()
        .iter_mut()
        .find(|r| r.get("fieldname") == Some(&Value::from("title")))
        .unwrap()
}

fn add_field(st: &mut DocState) {
    add_field_of_type(st, "custom_s9_pagar", "Data");
}

fn add_field_of_type(st: &mut DocState, fieldname: &str, fieldtype: &str) {
    let mut new = karat_core::Document::new("Customize Form Field");
    for (k, v) in [
        ("fieldname", Value::from(fieldname)),
        ("label", Value::from("S9 Pagar")),
        ("fieldtype", Value::from(fieldtype)),
        ("is_custom_field", Value::Int(1)),
    ] {
        new.set(k, v);
    }
    st.doc.children.get_mut("fields").unwrap().push(new);
}

/// Property Setters, Custom Fields, DocType rows, and table columns of both test DocTypes.
async fn state(ctx: &mut Ctx) -> Vec<Vec<karat_db::Row>> {
    let mut out = Vec::new();
    for dt in [DT, CUSTOM_DT] {
        for (q, p) in [
            (
                "SELECT `name`, `value` FROM `tabProperty Setter` WHERE `doc_type` = ? ORDER BY `name`",
                dt.to_owned(),
            ),
            (
                "SELECT `name`, `label`, `modified` FROM `tabCustom Field` WHERE `dt` = ? ORDER BY `name`",
                dt.to_owned(),
            ),
            (
                "SELECT `autoname`, `issingle`, `allow_auto_repeat`, `modified` FROM `tabDocType` WHERE `name` = ?",
                dt.to_owned(),
            ),
            (
                "SELECT `COLUMN_NAME`, `COLUMN_KEY`, `COLUMN_TYPE` FROM `information_schema`.`COLUMNS` \
                 WHERE `TABLE_SCHEMA` = DATABASE() AND `TABLE_NAME` = ? ORDER BY `ORDINAL_POSITION`",
                format!("tab{dt}"),
            ),
        ] {
            out.push(
                karat_db::sql(&mut ctx.db, q, &[Value::from(p.as_str())])
                    .await
                    .unwrap(),
            );
        }
    }
    out
}

/// `FOLLOWER` becomes the session user, with `follow_created_documents` and `document_follow_notify` active in this
/// transaction.
async fn follow(ctx: &mut Ctx) {
    set_follow(ctx, 1).await;
    ctx.set_user(FOLLOWER, Some("System User".into()));
}

async fn set_follow(ctx: &mut Ctx, value: i64) {
    karat_db::execute(
        &mut ctx.db,
        "UPDATE `tabUser` SET `follow_created_documents` = ?, `document_follow_notify` = ? WHERE `name` = ?",
        &[Value::Int(value), Value::Int(value), Value::from(FOLLOWER)],
    )
    .await
    .unwrap();
}

/// Drop `CUSTOM_DT`, what the cases left in `KT Simple`, and the leftover user flags, also when a case fails after a
/// DDL committed.
async fn clean_up() {
    let mut c = ctx().await.unwrap();
    set_follow(&mut c, 0).await;
    for sql in [
        "DELETE FROM `tabDocType Layout Field` WHERE `parent` = 's9-pagar-layout'",
        "DELETE FROM `tabDocType Layout` WHERE `name` = 's9-pagar-layout'",
        "DELETE FROM `tabTranslation` WHERE `name` = 's9-pagar-terjemahan'",
        "DELETE FROM `tabCustom Field` WHERE `dt` = 'KT Simple' AND `fieldname` LIKE 'custom\\_s9\\_%'",
        "UPDATE `tabDocType` SET `allow_auto_repeat` = 0 WHERE `name` = 'KT Simple'",
        "ALTER TABLE `tabKT Simple` DROP COLUMN IF EXISTS `s9_yatim`, DROP COLUMN IF EXISTS `custom_s9_pagar`",
        "DELETE FROM `tabDocType Link` WHERE `name` LIKE 's9-pagar-%'",
        "DELETE FROM `tabDocType Action` WHERE `name` LIKE 's9-pagar-%'",
        "DELETE FROM `tabServer Script` WHERE `name` = 's9-pagar-skrip'",
        "DELETE FROM `tabProperty Setter` WHERE `doc_type` = 'KT Simple' \
         AND `property` IN ('field_order', 'links_order')",
    ] {
        karat_db::execute(&mut c.db, sql, &[]).await.unwrap();
    }
    for (table, col) in [
        ("tabDocField", "parent"),
        ("tabDocPerm", "parent"),
        ("tabDocType", "name"),
        ("tabCustom Field", "dt"),
        ("tabVersion", "docname"),
        ("tabPermission Log", "for_document"),
    ] {
        karat_db::execute(
            &mut c.db,
            &format!("DELETE FROM `{table}` WHERE `{col}` = ?"),
            &[Value::from(CUSTOM_DT)],
        )
        .await
        .unwrap();
    }
    karat_db::execute(
        &mut c.db,
        &format!("DROP TABLE IF EXISTS `tab{CUSTOM_DT}`"),
        &[],
    )
    .await
    .unwrap();
    c.db.commit_and_chain().await.unwrap();
    for dt in [DT, CUSTOM_DT] {
        karat_meta::cache::clear_doctype_cache(&mut c, dt)
            .await
            .unwrap();
    }
}

async fn state_from_dict(ctx: &mut Ctx, doc: Json) -> DocState {
    let Json::Object(doc) = doc else {
        panic!("not an object")
    };
    DocState::from_dict(ctx, doc).await.unwrap()
}

/// The stored document as a client dict with `change` on top.
async fn change(ctx: &mut Ctx, doctype: &str, name: &str, change: Json) -> DocState {
    let loaded = karat_doc::get_doc(ctx, doctype, name, false)
        .await
        .unwrap()
        .unwrap();
    let mut doc =
        karat_doc::as_dict(&loaded.doc, &loaded.metas, karat_doc::AsDict::default()).unwrap();
    let Json::Object(change) = change else {
        panic!("not an object")
    };
    doc.extend(change);
    state_from_dict(ctx, Json::Object(doc)).await
}

/// The save must be answered with D-4 `message` and the state must not change, also without relying on the rollback.
async fn assert_d4_without_writes(ctx: &mut Ctx, st: &mut DocState, message: &str) {
    let before = state(ctx).await;
    let res = customize_form::save_customization(ctx, st).await;
    check_d4(ctx, &before, res, message).await;
}

/// `trim_table` through `run_doc_method`: the same as [`assert_d4_without_writes`].
async fn assert_trim_d4(ctx: &mut Ctx, message: &str) {
    let mut st = DocState::new_doc(ctx, "Customize Form").await.unwrap();
    st.doc.set("doc_type", Value::from(DT));
    let before = state(ctx).await;
    let res = karat_doc::ops::run_method_on(ctx, &mut st, "trim_table", serde_json::Map::new())
        .await
        .map(|_| ());
    check_d4(ctx, &before, res, message).await;
}

async fn check_d4(
    ctx: &mut Ctx,
    before: &[Vec<karat_db::Row>],
    res: Result<(), karat_core::FrappeError>,
    message: &str,
) {
    let e = res.expect_err(message);
    let without_rollback = state(ctx).await;
    ctx.db.rollback_and_chain().await.unwrap();
    assert_eq!(e.exc, ExcType::NotImplementedError, "{e:?}");
    assert!(e.message.contains(message), "{}", e.message);
    assert_eq!(without_rollback, before, "{message}");
}

/// `save` (a document without a name is inserted) is answered with D-4 `message` before the DDL: the rollback restores
/// the original state.
async fn assert_d4_without_commit(ctx: &mut Ctx, st: &mut DocState, message: &str) {
    let before = state(ctx).await;
    let res = lifecycle::save(ctx, st).await;
    ctx.db.rollback_and_chain().await.unwrap();
    let e = res.expect_err(message);
    assert_eq!(e.exc, ExcType::NotImplementedError, "{e:?}");
    assert!(e.message.contains(message), "{}", e.message);
    assert_eq!(state(ctx).await, before, "{message}");
}

fn ps_label(value: &str) -> Json {
    json!({
        "doctype": "Property Setter", "doctype_or_field": "DocField", "doc_type": DT, "field_name": "title",
        "property": "label", "property_type": "Data", "value": value,
    })
}

#[tokio::test]
async fn guard_s_doc_08_before_first_ddl() {
    if ctx().await.is_none() {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    }
    // Leftovers of a test process that stopped halfway.
    clean_up().await;
    // Its own task, so that the test Webhook is always deleted, also when a case fails, and so that the stack frames of
    // one group (hundreds of KiB in a debug build) do not pile up on those of another group.
    let mut outcome = tokio::spawn(customize_form_in_sequence()).await;
    webhook(None).await;
    clean_up().await;
    if outcome.is_ok() {
        outcome = tokio::spawn(link_action_state_rows()).await;
        webhook(None).await;
        clean_up().await;
    }
    if outcome.is_ok() {
        outcome = tokio::spawn(layout_and_trim()).await;
        webhook(None).await;
        clean_up().await;
    }
    if outcome.is_ok() {
        outcome = tokio::spawn(custom_field_and_doctype()).await;
        webhook(None).await;
        clean_up().await;
    }
    outcome.unwrap();
}

/// Customize Form with a Webhook on each side document.
async fn customize_form_in_sequence() {
    // Property Setter: a new field and a changed label in the same request.
    webhook(Some("Property Setter")).await;
    let mut c = ctx().await.unwrap();
    let mut st = customize(&mut c).await;
    add_field(&mut st);
    title(&mut st).set("label", "S9 Judul");
    assert_d4_without_writes(
        &mut c,
        &mut st,
        "saving Property Setter with an active Webhook",
    )
    .await;

    // Without a new field there is no DDL before that write: a save without changes is still accepted.
    let mut st = customize(&mut c).await;
    customize_form::save_customization(&mut c, &mut st)
        .await
        .unwrap();
    c.db.rollback_and_chain().await.unwrap();

    // Comment `Deleted`: the old Property Setter is replaced.
    webhook(Some("Comment")).await;
    let mut c = ctx().await.unwrap();
    let Json::Object(ps) = ps_label("S9 Lama") else {
        panic!("not an object")
    };
    let mut ps = DocState::from_dict(&mut c, ps).await.unwrap();
    lifecycle::insert(&mut c, &mut ps).await.unwrap();
    let mut st = customize(&mut c).await;
    add_field(&mut st);
    title(&mut st).set("label", "S9 Baru");
    assert_d4_without_writes(&mut c, &mut st, "saving Comment with an active Webhook").await;

    // `delete_doc` writes the Deleted Document before that Comment, through `db_insert`.
    webhook(Some("Deleted Document")).await;
    let mut c = ctx().await.unwrap();
    let mut ps = state_from_dict(&mut c, ps_label("S9 Lama")).await;
    lifecycle::insert(&mut c, &mut ps).await.unwrap();
    let mut st = customize(&mut c).await;
    add_field(&mut st);
    title(&mut st).set("label", "S9 Baru");
    assert_d4_without_writes(
        &mut c,
        &mut st,
        "saving Deleted Document with an active Webhook",
    )
    .await;

    // The Custom Field `auto_repeat` is created by `fetch_to_customize` after `updatedb` (`unique` changes the schema).
    webhook(Some("Custom Field")).await;
    let mut c = ctx().await.unwrap();
    let mut st = customize(&mut c).await;
    st.doc.set("allow_auto_repeat", Value::Int(1));
    title(&mut st).set("unique", Value::Int(1));
    assert_d4_without_writes(
        &mut c,
        &mut st,
        "saving Custom Field with an active Webhook",
    )
    .await;
    // With Document Follow for that Custom Field.
    webhook(Some("Document Follow")).await;
    let mut c = ctx().await.unwrap();
    follow(&mut c).await;
    let mut st = customize(&mut c).await;
    st.doc.set("allow_auto_repeat", Value::Int(1));
    title(&mut st).set("unique", Value::Int(1));
    assert_d4_without_writes(
        &mut c,
        &mut st,
        "saving Document Follow with an active Webhook",
    )
    .await;

    // Permission Log of the second row: the first row (`Section Break`) is not written to the log, but its DDL has
    // already committed.
    webhook(Some("Permission Log")).await;
    let mut c = ctx().await.unwrap();
    let mut st = customize(&mut c).await;
    add_field_of_type(&mut st, "custom_s9_bagian", "Section Break");
    add_field(&mut st);
    assert_d4_without_writes(
        &mut c,
        &mut st,
        "saving Permission Log with an active Webhook",
    )
    .await;
}

/// A custom DocType Link row of `KT Simple` in this transaction, as Customize Form stores it (its `parenttype` is
/// Customize Form, so it can only be read through `Meta.add_custom_links_and_actions`).
async fn old_links(ctx: &mut Ctx) {
    run_sql(
        ctx,
        "INSERT INTO `tabDocType Link` (`name`, `creation`, `modified`, `owner`, `modified_by`, `parent`, \
         `parenttype`, `parentfield`, `idx`, `link_doctype`, `link_fieldname`, `group`, `custom`) \
         VALUES ('s9-pagar-tautan', NOW(6), NOW(6), 'Administrator', 'Administrator', 'KT Simple', 'Customize Form', \
         'links', 1, 'KT Simple', 'title', 'S9', 1)",
    )
    .await;
}

/// The `links`, `actions`, and `states` rows are saved as documents of their own after the DDL of a new field.
async fn link_action_state_rows() {
    type Values<'a> = &'a [(&'a str, &'a str)];
    let new_rows: [(&str, &str, Values); 3] = [
        (
            "DocType Link",
            "links",
            &[("link_doctype", DT), ("link_fieldname", "title")],
        ),
        (
            "DocType Action",
            "actions",
            &[
                ("label", "S9 Aksi"),
                ("action_type", "Route"),
                ("action", "List/KT Simple"),
            ],
        ),
        (
            "DocType State",
            "states",
            &[("title", "S9 Status"), ("color", "Blue")],
        ),
    ];
    for (doctype, key, value) in new_rows {
        webhook(Some(doctype)).await;
        let mut c = ctx().await.unwrap();
        let mut st = customize(&mut c).await;
        add_field(&mut st);
        let mut entry = karat_core::Document::new(doctype);
        for (k, v) in value {
            entry.set(*k, Value::from(*v));
        }
        st.doc
            .children
            .entry(key.to_owned())
            .or_default()
            .push(entry);
        let message = format!("saving {doctype} with an active Webhook");
        assert_d4_without_writes(&mut c, &mut st, &message).await;
    }

    // Existing custom rows are saved again even when they did not change.
    webhook(Some("DocType Link")).await;
    let mut c = ctx().await.unwrap();
    old_links(&mut c).await;
    let mut st = customize(&mut c).await;
    add_field(&mut st);
    assert_d4_without_writes(
        &mut c,
        &mut st,
        "saving DocType Link with an active Webhook",
    )
    .await;

    // Version only for old custom rows that changed.
    webhook(Some("Version")).await;
    let mut c = ctx().await.unwrap();
    old_links(&mut c).await;
    let mut st = customize(&mut c).await;
    add_field(&mut st);
    st.doc.children.get_mut("links").unwrap()[0].set("group", "S9 Baru");
    assert_d4_without_writes(&mut c, &mut st, "saving Version with an active Webhook").await;

    // What will not be written is not checked: the Version of an unchanged row, DocType Action of a standard row, and
    // the insert events of an existing row.
    webhooks(&["Version", "DocType Action"]).await;
    let mut c = ctx().await.unwrap();
    run_sql(
        &mut c,
        "INSERT INTO `tabServer Script` (`name`, `script_type`, `reference_doctype`, `doctype_event`, `script`) \
         VALUES ('s9-pagar-skrip', 'DocType Event', 'DocType Link', 'Before Insert', 'pass')",
    )
    .await;
    old_links(&mut c).await;
    run_sql(
        &mut c,
        "INSERT INTO `tabDocType Action` (`name`, `creation`, `modified`, `owner`, `modified_by`, `parent`, \
         `parenttype`, `parentfield`, `idx`, `label`, `action_type`, `action`, `custom`) \
         VALUES ('s9-pagar-aksi', NOW(6), NOW(6), 'Administrator', 'Administrator', 'KT Simple', 'DocType', 'actions', \
         1, 'S9 Aksi', 'Route', 'List/KT Simple', 0)",
    )
    .await;
    c.db.commit_and_chain().await.unwrap();
    let mut c = ctx().await.unwrap();
    let mut st = customize(&mut c).await;
    for key in ["links", "actions"] {
        assert_eq!(st.doc.children[key].len(), 1, "{key}");
    }
    add_field(&mut st);
    customize_form::save_customization(&mut c, &mut st)
        .await
        .unwrap();
    c.db.rollback_and_chain().await.unwrap();
    let table_column = karat_db::sql(
        &mut c.db,
        "SELECT `COLUMN_NAME` FROM `information_schema`.`COLUMNS` WHERE `TABLE_SCHEMA` = DATABASE() \
         AND `TABLE_NAME` = 'tabKT Simple' AND `COLUMN_NAME` = 'custom_s9_pagar'",
        &[],
    )
    .await
    .unwrap();
    assert_eq!(table_column.len(), 1, "the new field was not created");
}

async fn run_sql(ctx: &mut Ctx, sql: &str) {
    karat_db::execute(&mut ctx.db, sql, &[]).await.unwrap();
}

/// D-4 without any Webhook: a DocType Layout that contains the dropped field, and Translation after `DROP COLUMN`.
async fn layout_and_trim() {
    // The old field `Section Break` has no column, so `KT Simple` is back in its original state once its row is
    // dropped.
    let mut c = ctx().await.unwrap();
    let old = [
        ("fieldname", "custom_s9_bagian_lama"),
        ("label", "S9 Bagian Lama"),
        ("fieldtype", "Section Break"),
    ]
    .map(|(k, v)| (k.to_owned(), Value::from(v)));
    create_custom_field(&mut c, DT, old.into_iter().collect(), false, false)
        .await
        .unwrap();
    c.db.commit_and_chain().await.unwrap();
    let mut c = ctx().await.unwrap();
    for sql in [
        "INSERT INTO `tabDocType Layout` (`name`, `document_type`, `route`) \
         VALUES ('s9-pagar-layout', 'KT Simple', 's9-pagar-layout')",
        "INSERT INTO `tabDocType Layout Field` (`name`, `parent`, `parenttype`, `parentfield`, `idx`, `fieldname`) \
         VALUES ('s9-pagar-layout-1', 's9-pagar-layout', 'DocType Layout', 'fields', 1, 'custom_s9_bagian_lama')",
    ] {
        run_sql(&mut c, sql).await;
    }
    let mut st = customize(&mut c).await;
    let fields = st.doc.children.get_mut("fields").unwrap();
    let prior = fields.len();
    fields.retain(|r| r.get("fieldname") != Some(&Value::from("custom_s9_bagian_lama")));
    assert_eq!(fields.len(), prior - 1);
    add_field(&mut st);
    assert_d4_without_writes(&mut c, &mut st, "saving DocType Layout").await;

    // `trim_table`: an orphan column is committed first, as on a real site.
    karat_db::schema::sql_ddl(
        &mut c,
        "ALTER TABLE `tabKT Simple` ADD COLUMN `s9_yatim` INT",
    )
    .await
    .unwrap();
    let language = match c.lang.as_str() {
        "" => "en".to_owned(),
        lang => lang.to_owned(),
    };
    karat_db::execute(
        &mut c.db,
        "INSERT INTO `tabTranslation` (`name`, `source_text`, `translated_text`, `language`) \
         VALUES ('s9-pagar-terjemahan', 'KT Simple', 'KT Sederhana', ?)",
        &[Value::Str(language)],
    )
    .await
    .unwrap();
    assert_trim_d4(&mut c, "Customize Form label/Translation KT Simple").await;
    // `fetch_to_customize` creates the Custom Field `auto_repeat`.
    webhook(Some("Custom Field")).await;
    let mut c = ctx().await.unwrap();
    run_sql(
        &mut c,
        "UPDATE `tabDocType` SET `allow_auto_repeat` = 1 WHERE `name` = 'KT Simple'",
    )
    .await;
    assert_trim_d4(&mut c, "saving Custom Field with an active Webhook").await;
    // Without both of them the orphan column is really dropped.
    webhook(None).await;
    let mut c = ctx().await.unwrap();
    let mut st = DocState::new_doc(&mut c, "Customize Form").await.unwrap();
    st.doc.set("doc_type", Value::from(DT));
    karat_doc::ops::run_method_on(&mut c, &mut st, "trim_table", serde_json::Map::new())
        .await
        .unwrap();
    let table_column = karat_db::sql(
        &mut c.db,
        "SELECT `COLUMN_NAME` FROM `information_schema`.`COLUMNS` WHERE `TABLE_SCHEMA` = DATABASE() \
         AND `TABLE_NAME` = 'tabKT Simple' AND `COLUMN_NAME` = 's9_yatim'",
        &[],
    )
    .await
    .unwrap();
    assert!(table_column.is_empty(), "the orphan column was not dropped");
}

/// Saving a Custom Field and the DocType `CUSTOM_DT` directly, without Customize Form.
async fn custom_field_and_doctype() {
    let mut c = ctx().await.unwrap();
    let mut st = state_from_dict(
        &mut c,
        json!({
            "doctype": "DocType", "name": CUSTOM_DT, "module": "Karat Fixtures V4", "custom": 1,
            "naming_rule": "Random", "autoname": "hash",
            "fields": [{"fieldname": "title", "label": "Title", "fieldtype": "Data"}],
        }),
    )
    .await;
    lifecycle::insert(&mut c, &mut st).await.unwrap();
    let old = [("fieldname", "custom_s9_lama"), ("label", "S9 Lama")]
        .map(|(k, v)| (k.to_owned(), Value::from(v)));
    create_custom_field(&mut c, CUSTOM_DT, old.into_iter().collect(), false, false)
        .await
        .unwrap();
    c.db.commit_and_chain().await.unwrap();
    let field = format!("{CUSTOM_DT}-custom_s9_lama");
    let new = json!({"doctype": "Custom Field", "dt": CUSTOM_DT, "label": "S9 Baru", "fieldtype": "Data"});

    // New Custom Field: Permission Log, then Document Follow for a user who follows it.
    webhook(Some("Permission Log")).await;
    let mut c = ctx().await.unwrap();
    let mut st = state_from_dict(&mut c, new.clone()).await;
    assert_d4_without_commit(
        &mut c,
        &mut st,
        "saving Permission Log with an active Webhook",
    )
    .await;
    webhook(Some("Document Follow")).await;
    let mut c = ctx().await.unwrap();
    follow(&mut c).await;
    let mut st = state_from_dict(&mut c, new).await;
    assert_d4_without_commit(
        &mut c,
        &mut st,
        "saving Document Follow with an active Webhook",
    )
    .await;

    // An existing DocType that now ticks `allow_auto_repeat`: its Custom Field `auto_repeat` is what gets followed.
    follow(&mut c).await;
    let mut st = change(
        &mut c,
        "DocType",
        CUSTOM_DT,
        json!({"allow_auto_repeat": 1}),
    )
    .await;
    assert_d4_without_commit(
        &mut c,
        &mut st,
        "saving Document Follow with an active Webhook",
    )
    .await;

    // `rename_fieldname`: `rename_column` commits before `db_set` runs `before_change`/`on_change`.
    webhook(Some("Custom Field")).await;
    let mut c = ctx().await.unwrap();
    let before = state(&mut c).await;
    let e = rename_fieldname(&mut c, &field, "custom_s9_ganti")
        .await
        .unwrap_err();
    c.db.rollback_and_chain().await.unwrap();
    assert_eq!(e.exc, ExcType::NotImplementedError, "{e:?}");
    assert_eq!(state(&mut c).await, before, "rename_fieldname");

    // Version: an existing Custom Field, and a DocType with a table that becomes a Single and `autoincrement` at once
    // (the sequence and `MODIFY name` still run according to the old meta).
    webhook(Some("Version")).await;
    let mut c = ctx().await.unwrap();
    for (doctype, name, changes) in [
        (
            "Custom Field",
            field.as_str(),
            json!({"label": "S9 Diubah"}),
        ),
        (
            "DocType",
            CUSTOM_DT,
            json!({"issingle": 1, "naming_rule": "Autoincrement", "autoname": "autoincrement"}),
        ),
    ] {
        let mut st = change(&mut c, doctype, name, changes).await;
        assert_d4_without_commit(&mut c, &mut st, "saving Version with an active Webhook").await;
    }
}
