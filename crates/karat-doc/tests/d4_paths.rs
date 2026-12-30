//! G4 (M4-D13, gaps G4, `docs/m3/report.md` "Jalur `not_implemented` belum diperiksa"): the D-4 paths of `karat-doc`
//! that neither the difftest scenarios nor other tests reach, each with one Karat-only "fail-closed + log" test. Every
//! test checks `ExcType::NotImplementedError` (501), the message `Karat M1: <feature>` (the text that the pipeline log
//! line `tracing::error!(error = %err)` prints and that the D-4 attribution of harness H5 counts), and that no effect
//! is left behind before the error when the path writes.
//!
//! All tests run in a request transaction that is rolled back when the `Ctx` is dropped, except
//! [`active_configuration`]: the configuration guard (`guard::active_config`) reads through a detached connection
//! (M3-D5), so the test's Notification/Milestone Tracker rows are committed and then deleted again (names `d4-paths-*`,
//! also cleaned up at the start of the test).
//!
//! Inventory of the 57 `not_implemented` points in `crates/karat-doc/src` and the paths that are deliberately not
//! tested here (tested elsewhere already, or not reachable with the hooks of `frappe` + `karat_fixtures` and fixture
//! v4): see `docs/m4/handoff-s14.md` section "G4".
//!
//! ```sh
//! KARAT_DB=karat_m4s14 KARAT_SITES_DIR=var/sites-karat_m4s14 scripts/karat-env.sh
//! KARAT_TEST_SITES=$PWD/var/sites-karat_m4s14 cargo test -p karat-doc --test d4_paths
//! ```
//!
//! Without `KARAT_TEST_SITES` the tests are skipped.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::{Ctx, ExcType, FrappeError, RequestHead, SystemClock, Value};
use karat_doc::controller::Event;
use karat_doc::delete::{DeleteOpts, delete_doc};
use karat_doc::lifecycle::{self, DbSetOpts};
use karat_doc::{AsDict, DocState};
use serde_json::{Map, Value as Json, json};
use std::path::PathBuf;
use std::sync::Arc;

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

macro_rules! db_ctx {
    () => {
        match ctx().await {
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

/// Fail-closed D-4: 501 `NotImplementedError`, a `Karat M1: ...` message that contains `needle`.
#[track_caller]
fn assert_d4(err: &FrappeError, needle: &str) {
    assert_eq!(err.exc, ExcType::NotImplementedError, "{err:?}");
    assert_eq!(err.http_status_code(), 501, "{err:?}");
    assert!(
        err.message.starts_with("Karat M1: "),
        "D-4 message without the marker: {}",
        err.message
    );
    assert!(
        err.message.contains(needle),
        "{} (looked for {needle:?})",
        err.message
    );
    // The pipeline log line (`pipeline.rs:handle_exception`, `error = %err`) contains the marker that the harness
    // counts.
    assert!(err.to_string().contains("Karat M1: "), "{err}");
}

async fn count(ctx: &mut Ctx, sql: &str, params: &[Value]) -> i64 {
    let rows = karat_db::sql(&mut ctx.db, sql, params).await.unwrap();
    match rows.first().and_then(|r| r.get("n")) {
        Some(Value::Int(n)) => *n,
        other => panic!("count: {other:?}"),
    }
}

async fn insert_err(ctx: &mut Ctx, doc: Json) -> FrappeError {
    let mut st = DocState::from_dict(ctx, obj(doc)).await.unwrap();
    lifecycle::insert(ctx, &mut st).await.unwrap_err()
}

async fn title_count(ctx: &mut Ctx, doctype: &str, title: &str) -> i64 {
    count(
        ctx,
        &format!("SELECT COUNT(*) AS n FROM `tab{doctype}` WHERE `title` = ?"),
        &[Value::from(title)],
    )
    .await
}

/// `load.rs:get_doc_by` (STUB S-DOC-12): a virtual DocType without a port (`Recorder`) is not loaded; a DocType document is loaded with
/// its five child tables since M6 S7a (V7, `DOCTYPE_TABLE_FIELDS`).
#[tokio::test]
async fn load_doctype_and_virtual() {
    let mut ctx = db_ctx!();
    let err = karat_doc::get_doc(&mut ctx, "Recorder", "d4-paths", false)
        .await
        .err()
        .unwrap_or_else(|| panic!("Recorder must be D-4"));
    assert_d4(&err, "loading document Recorder (virtual DocType)");
    let loaded = karat_doc::get_doc(&mut ctx, "DocType", "KT Simple", false)
        .await
        .unwrap()
        .unwrap();
    let tables: Vec<&str> = loaded.doc.children.keys().map(String::as_str).collect();
    assert_eq!(
        tables,
        ["fields", "permissions", "actions", "links", "states"]
    );
    let n = count(
        &mut ctx,
        "SELECT COUNT(*) AS n FROM `tabDocField` WHERE `parent` = 'KT Simple' AND `parenttype` = 'DocType'",
        &[],
    )
    .await;
    assert!(n > 0);
    assert_eq!(
        i64::try_from(loaded.doc.children["fields"].len()).unwrap(),
        n
    );
    // Since M6 S9 saving a standard DocType is answered as upstream (without `developer_mode`), not with D-4.
    let mut st = DocState::from_loaded(loaded.doc, loaded.metas);
    let err = lifecycle::save(&mut ctx, &mut st).await.unwrap_err();
    assert_eq!(
        err.exc,
        ExcType::CannotCreateStandardDoctypeError,
        "{err:?}"
    );
}

/// `load.rs:get_doc_by` for a registered virtual child table (M5 S7, K-G2-8; formerly D-4 S-DOC-12):
/// `User.active_sessions` is computed by the `karat_doc::virtuals` provider (`user.py` 160-195): empty for another
/// User, one row per stored session for the session user, wrapped by `_init_child` (parent/parenttype/parentfield, idx
/// 1..n, masked `id`).
#[tokio::test]
async fn load_virtual_child_table() {
    let mut ctx = db_ctx!();
    let other = karat_doc::get_doc(&mut ctx, "User", "user_limited@example.com", false)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        other.doc.children.get("active_sessions").map(Vec::len),
        Some(0)
    );
    let sid = "d4-paths-sid-0123456789";
    karat_db::execute(
        &mut ctx.db,
        "INSERT INTO `tabSessions` (`user`, `sid`, `sessiondata`, `lastupdate`, `status`) VALUES ('Administrator', ?, ?, NOW(), 'Active')",
        &[
            Value::from(sid),
            Value::from(r#"{"session_ip":"127.0.0.9","last_updated":"2026-12-14 01:02:03.000004","creation":"2026-12-14 01:00:00.000001","user_agent":"d4"}"#),
        ],
    )
    .await
    .unwrap();
    let loaded = karat_doc::get_doc(&mut ctx, "User", "Administrator", false)
        .await
        .unwrap()
        .unwrap();
    let rows = loaded.doc.children.get("active_sessions").unwrap();
    let row = rows
        .iter()
        .find(|r| r.get("name") == Some(&Value::from(sid)))
        .unwrap();
    assert_eq!(row.doctype, "User Session Display");
    assert_eq!(row.get("id"), Some(&Value::from("d4-p**********")));
    assert_eq!(row.get("parent"), Some(&Value::from("Administrator")));
    assert_eq!(
        row.get("parentfield"),
        Some(&Value::from("active_sessions"))
    );
    assert_eq!(row.get("ip_address"), Some(&Value::from("127.0.0.9")));
    assert!(
        rows.iter()
            .enumerate()
            .all(|(i, r)| r.get("idx") == Some(&Value::Int(i as i64 + 1)))
    );
    let d = karat_doc::as_dict(&loaded.doc, &loaded.metas, AsDict { no_nulls: true }).unwrap();
    let out = d["active_sessions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["name"] == sid)
        .unwrap();
    assert_eq!(out["is_current"], json!(0));
    assert_eq!(out["session_created"], json!("2026-12-14 01:00:00.000001"));
    assert!(out.get("creation").is_none());
}

/// `load.rs:fast_path_key` (STUB S-DOC-12): `frappe.get_doc(doctype, <dict/list>)` (`Document.load_from_db` ->
/// `frappe.db.get_value(doctype, filters=name, fieldname="*")`, then a document whose `name` is not text).
#[tokio::test]
async fn load_dict_list_name() {
    let mut ctx = db_ctx!();
    for (name, tp) in [
        (json!({"title": "x"}), "dict"),
        (json!(["kt-m2-001"]), "list"),
    ] {
        let err = karat_doc::load::get_doc_by(&mut ctx, "KT Simple", &Value::Json(name), false)
            .await
            .err()
            .unwrap_or_else(|| panic!("{tp} must be D-4"));
        assert_d4(
            &err,
            &format!("loading a document with a name of type {tp}"),
        );
    }
}

/// `child.rs:update_values` (M5 S7, K-G2-8; formerly D-4 S-DOC-16): client rows for a registered virtual child table
/// (`User.active_sessions`) are ignored (`update_child_table` returns for `df.is_virtual`); `as_dict` of a document
/// that was not loaded (virtual rows not computed yet) stays D-4.
#[tokio::test]
async fn virtual_child_table_rows() {
    let mut ctx = db_ctx!();
    let doc = json!({"doctype": "User", "email": "d4-paths@example.com", "first_name": "D4",
        "active_sessions": [{"session_created": "2026-12-01 00:00:00"}]});
    let st = DocState::from_dict(&mut ctx, obj(doc)).await.unwrap();
    assert!(!st.doc.children.contains_key("active_sessions"));
    let err = karat_doc::as_dict(&st.doc, &st.metas, AsDict::default()).unwrap_err();
    assert_d4(&err, "virtual child table User.active_sessions");
}

/// `serialize.rs:as_dict` (STUB S-DOC-16): `as_dict` of a document with a virtual Table field (`User.active_sessions`).
#[tokio::test]
async fn as_dict_child_table_virtual() {
    let mut ctx = db_ctx!();
    let doc = json!({"doctype": "User", "email": "d4-paths@example.com", "first_name": "D4"});
    let st = DocState::from_dict(&mut ctx, obj(doc)).await.unwrap();
    let err = karat_doc::as_dict(&st.doc, &st.metas, AsDict::default()).unwrap_err();
    assert_d4(&err, "virtual child table User.active_sessions");
}

/// `serialize.rs:get_valid_dict` (STUB S-DOC-16): a virtual field without a provider (`Prepared Report.queued_by`,
/// property `PreparedReport.queued_by`, the first virtual field in `field_order`). `Scheduled Job Type.next_execution`
/// is registered since M5 S11 (`karat_doc::scheduled_job_type`), so it is no longer D-4.
#[tokio::test]
async fn as_dict_field_virtual() {
    let mut ctx = db_ctx!();
    let doc = json!({"doctype": "Prepared Report", "report_name": "d4-paths-x",
        "queued_by": "Administrator"});
    let st = DocState::from_dict(&mut ctx, obj(doc)).await.unwrap();
    let err = karat_doc::as_dict(&st.doc, &st.metas, AsDict::default()).unwrap_err();
    assert_d4(&err, "field virtual Prepared Report.queued_by");
}

/// `links.rs:get_invalid_links` (STUB S-DOC-16): Link to a virtual DocType (`Submission Queue.job_id` -> `RQ Job`).
#[tokio::test]
async fn link_to_virtual_doctype() {
    let mut ctx = db_ctx!();
    let doc = json!({"doctype": "Submission Queue", "job_id": "d4-paths-job"});
    let mut st = DocState::from_dict(&mut ctx, obj(doc)).await.unwrap();
    let err = karat_doc::links::validate_links(&mut ctx, &mut st)
        .await
        .unwrap_err();
    assert_d4(&err, "Link to virtual DocType RQ Job");
}

/// `delete.rs:delete_doc`: a virtual DocType (STUB S-DOC-12), then a standard DocType without `developer_mode` (M6 S9:
/// rejected as upstream, its row is still there).
#[tokio::test]
async fn delete_virtual_and_doctype() {
    let mut ctx = db_ctx!();
    let opts = DeleteOpts {
        ignore_missing: false,
        ..DeleteOpts::default()
    };
    let err = delete_doc(&mut ctx, "Recorder", &Value::from("d4-paths"), &opts)
        .await
        .unwrap_err();
    assert_d4(&err, "deleting Recorder (virtual DocType)");
    let err = delete_doc(&mut ctx, "DocType", &Value::from("KT Disable"), &opts)
        .await
        .unwrap_err();
    assert_eq!(err.exc, ExcType::ValidationError, "{err:?}");
    assert_eq!(err.message, "Standard DocType can not be deleted.");
    let n = count(
        &mut ctx,
        "SELECT COUNT(*) AS n FROM `tabDocType` WHERE `name` = 'KT Disable'",
        &[],
    )
    .await;
    assert_eq!(n, 1);
}

/// `guard.rs:check_status` (STUB S-DOC-12): a Python controller that is not ported yet (OAuth Client) rejects the save.
#[tokio::test]
async fn save_python_controller() {
    let mut ctx = db_ctx!();
    let err = insert_err(
        &mut ctx,
        json!({"doctype": "OAuth Client", "app_name": "d4-paths-oauth", "default_redirect_uri": "https://contoh.test"}),
    )
    .await;
    assert_d4(&err, "saving OAuth Client (Python controller)");
    let sql = "SELECT COUNT(*) AS n FROM `tabOAuth Client` WHERE `app_name` = ?";
    assert_eq!(count(&mut ctx, sql, &["d4-paths-oauth".into()]).await, 0);
}

/// The Print Format controller is in karat-desk (`register_controllers`). Without it the same guard rejects the save,
/// so that a template is never stored without `validate`.
#[tokio::test]
async fn save_print_format_without_controller() {
    let mut ctx = db_ctx!();
    let err = insert_err(
        &mut ctx,
        json!({"doctype": "Print Format", "name": "d4-paths-format", "doc_type": "KT Simple", "custom_format": 1,
               "html": "{% if %}"}),
    )
    .await;
    assert_d4(&err, "saving Print Format (Python controller)");
    let sql = "SELECT COUNT(*) AS n FROM `tabPrint Format` WHERE `name` = ?";
    assert_eq!(count(&mut ctx, sql, &["d4-paths-format".into()]).await, 0);
}

/// `validate.rs:validate_data_fields_doc` (STUB S-DOC-13) and `validate_code_fields_doc` (STUB S-DOC-14): a non-empty
/// Phone fieldtype (`phonenumbers`) and a non-empty Python Code field (`validate_python_code`).
#[tokio::test]
async fn phone_and_python_code_validation() {
    let mut ctx = db_ctx!();
    let err = insert_err(
        &mut ctx,
        json!({"doctype": "KT Types", "name": "d4-paths-phone", "title": "d4-paths-phone",
            "phone": "+62 21 2992 4000"}),
    )
    .await;
    assert_d4(&err, "validation of fieldtype Phone phone (phonenumbers)");
    let err = insert_err(
        &mut ctx,
        json!({"doctype": "KT Types", "name": "d4-paths-code", "title": "d4-paths-code", "code": "x = 1"}),
    )
    .await;
    assert_d4(&err, "validation of Python code code");
    for t in ["d4-paths-phone", "d4-paths-code"] {
        assert_eq!(title_count(&mut ctx, "KT Types", t).await, 0, "{t}");
    }
}

/// Save KT Validate `ktv-seed-2` (docstatus 1) again with `field` replaced by `value`: the
/// `validate_update_after_submit` path (`docstatus.rs`, `Document.get_value` -> `cast_fieldtype`, `model/document.py`
/// 3656-3663). Upstream only reaches `cast_fieldtype` here and in `_sync_autoname_field`; an ordinary insert passes the
/// text on to MariaDB (1292, the same as Karat).
async fn save_submitted(ctx: &mut Ctx, field: &str, value: Json) -> FrappeError {
    let loaded = karat_doc::get_doc(ctx, "KT Validate", "ktv-seed-2", false)
        .await
        .unwrap()
        .unwrap();
    let mut payload =
        karat_doc::as_dict(&loaded.doc, &loaded.metas, AsDict { no_nulls: true }).unwrap();
    payload.insert(field.into(), value);
    let mut st = DocState::from_dict(ctx, payload).await.unwrap();
    lifecycle::save(ctx, &mut st).await.unwrap_err()
}

async fn seed_2_intact(ctx: &mut Ctx) {
    let n = count(
        ctx,
        "SELECT COUNT(*) AS n FROM `tabKT Validate` WHERE `name` = 'ktv-seed-2' AND `docstatus` = 1 \
         AND `start_time` = '23:59:59.999999' AND `posting_dt` = '2026-12-02 09:00:00.000001'",
        &[],
    )
    .await;
    assert_eq!(n, 1, "ktv-seed-2 changed");
}

/// `validate.rs:to_timedelta` (formerly D-4 S-DOC-15, ported in S23 through `karat_core::dateutil`): Time text outside
/// `H:MM[:SS[.f]]` is parsed by `dateutil.parser.parse` (`"10 am"` = 10:00), so `validate_update_after_submit` rejects
/// the change as upstream (`str(timedelta)` in the message), without writing.
#[tokio::test]
async fn time_non_iso() {
    let mut ctx = db_ctx!();
    let err = save_submitted(&mut ctx, "start_time", json!("10 am")).await;
    assert_eq!(err.exc, ExcType::UpdateAfterSubmitError, "{err:?}");
    assert!(
        err.message
            .ends_with("from <strong>23:59:59.999999</strong> to <strong>10:00:00</strong>"),
        "{}",
        err.message
    );
    seed_2_intact(&mut ctx).await;
}

/// `validate.rs:cast_datetime` (formerly D-4 S-DOC-15): a zoned ISO Datetime becomes an aware datetime; `!=` with a
/// naive DB value is true and the message uses `str(dt)`.
#[tokio::test]
async fn datetime_berzona() {
    let mut ctx = db_ctx!();
    let err = save_submitted(&mut ctx, "posting_dt", json!("2026-12-01T10:00:00+07:00")).await;
    assert_eq!(err.exc, ExcType::UpdateAfterSubmitError, "{err:?}");
    assert!(
        err.message.ends_with(
            "from <strong>2026-12-02 09:00:00.000001</strong> to <strong>2026-12-01 10:00:00+07:00</strong>"
        ),
        "{}",
        err.message
    );
    seed_2_intact(&mut ctx).await;
}

/// `serialize.rs:cint_exact` through an insert (STUB S-DOC-20): an Int float >= 2^63 (a large int literal cannot be
/// told apart) is reached by `validate_length` -> `get_valid_dict` before `db_insert`. The float branch of
/// `validate.rs:int_abs_exceeds` itself is only for Long Int fields (an Int has already been through `cint_exact` in
/// `get_valid_dict`), and fixture v4 has no Long Int field: not reachable here.
#[tokio::test]
async fn large_int_float() {
    let mut ctx = db_ctx!();
    let err = insert_err(
        &mut ctx,
        json!({"doctype": "KT Types", "name": "d4-paths-int", "title": "d4-paths-int", "count": 1e30}),
    )
    .await;
    assert_d4(&err, "Int value outside i64 (unbounded Python int)");
    assert_eq!(title_count(&mut ctx, "KT Types", "d4-paths-int").await, 0);
}

/// `serialize.rs:cint_exact` (STUB S-DOC-20): `as_dict` of an Int field with text outside i64.
#[tokio::test]
async fn as_dict_large_int_text() {
    let mut ctx = db_ctx!();
    let doc =
        json!({"doctype": "KT Types", "title": "d4-paths-cint", "count": "99999999999999999999"});
    let st = DocState::from_dict(&mut ctx, obj(doc)).await.unwrap();
    let err = karat_doc::as_dict(&st.doc, &st.metas, AsDict::default()).unwrap_err();
    assert_d4(&err, "Int value outside i64 (unbounded Python int)");
}

/// `serialize.rs:write_json_compact` (STUB S-DOC-20): a JSON field with a number >= 2^63 that was parsed as a float.
#[tokio::test]
async fn large_json_numbers() {
    let mut ctx = db_ctx!();
    let err = insert_err(
        &mut ctx,
        json!({"doctype": "KT Types", "name": "d4-paths-json", "title": "d4-paths-json",
            "json_data": {"n": 1e19}}),
    )
    .await;
    assert_d4(&err, "JSON number outside i64 for a JSON field");
    assert_eq!(title_count(&mut ctx, "KT Types", "d4-paths-json").await, 0);
}

/// `naming/mod.rs:validate_name_value` (STUB S-DOC-20): an int name outside i64 (JSON u64 int) on an autoincrement
/// DocType; the sequence is not touched. Upstream reaches `naming.py:validate_name` with an int through
/// `Document.insert(set_name=...)` (`document.py` 985) and `rename_doc.py:validate_rename` (389); neither has a
/// caller in Karat yet (an autoincrement insert uses `nextval` and ignores `name`), so the function is called directly.
#[tokio::test]
async fn large_autoincrement_name() {
    let mut ctx = db_ctx!();
    let seq = "SELECT `next_not_cached_value` AS v FROM `kt_autoinc_id_seq`";
    let before = karat_db::sql(&mut ctx.db, seq, &[]).await.unwrap();
    let meta = karat_meta::get_meta(&mut ctx, "KT AutoInc").await.unwrap();
    let name = Value::Json(json!(18_446_744_073_709_551_615_u64));
    let err = karat_doc::naming::validate_name_value(&mut ctx, &meta, &name)
        .await
        .unwrap_err();
    assert_d4(&err, "autoincrement name outside i64");
    let after = karat_db::sql(&mut ctx.db, seq, &[]).await.unwrap();
    assert_eq!(before, after);
}

/// `lifecycle.rs:check_if_latest` (STUB S-DOC-20): docstatus outside i64 on a Single.
#[tokio::test]
async fn large_single_docstatus() {
    let mut ctx = db_ctx!();
    let loaded = karat_doc::get_doc(&mut ctx, "KT Single", "KT Single", false)
        .await
        .unwrap()
        .unwrap();
    let mut payload =
        karat_doc::as_dict(&loaded.doc, &loaded.metas, AsDict { no_nulls: true }).unwrap();
    payload.insert("docstatus".into(), json!("99999999999999999999"));
    payload.insert("company_name".into(), json!("d4-paths-single"));
    let mut st = DocState::from_dict(&mut ctx, payload).await.unwrap();
    let err = lifecycle::save(&mut ctx, &mut st).await.unwrap_err();
    assert_d4(&err, "docstatus outside i64 on a Single");
    let n = count(
        &mut ctx,
        "SELECT COUNT(*) AS n FROM `tabSingles` WHERE `doctype` = 'KT Single' AND `value` = 'd4-paths-single'",
        &[],
    )
    .await;
    assert_eq!(n, 0);
}

/// `lifecycle.rs:insert_with` (formerly STUB S-DOC-19, ported in M5 S14): a user with `follow_created_documents` calls
/// `document_follow.py:_follow_document`; Administrator is rejected with the toast `Administrator can't follow` without
/// a Document Follow (`model/document.py:insert` 763-765), the insert still succeeds.
#[tokio::test]
async fn follow_created_documents() {
    let mut ctx = db_ctx!();
    karat_db::execute(
        &mut ctx.db,
        "UPDATE `tabUser` SET `follow_created_documents` = 1 WHERE `name` = 'Administrator'",
        &[],
    )
    .await
    .unwrap();
    let mut st = DocState::from_dict(
        &mut ctx,
        obj(json!({"doctype": "KT Simple", "title": "d4-paths-follow"})),
    )
    .await
    .unwrap();
    lifecycle::insert(&mut ctx, &mut st).await.unwrap();
    let toast = ctx.message_log.last().expect("toast follow");
    assert!(toast.alert, "{toast:?}");
    assert_eq!(toast.message, json!("Administrator can't follow"));
    let name = st.doc.get("name").cloned().unwrap();
    let n = count(
        &mut ctx,
        "SELECT COUNT(*) AS n FROM `tabDocument Follow` WHERE `ref_doctype` = 'KT Simple' AND `ref_docname` = ?",
        &[name],
    )
    .await;
    assert_eq!(n, 0);
}

/// `db_set` on a Single writes `tabSingles` (formerly D-4; ported in M6 S36).
#[tokio::test]
async fn db_set_single() {
    let mut ctx = db_ctx!();
    let loaded = karat_doc::get_doc(&mut ctx, "KT Single", "KT Single", false)
        .await
        .unwrap()
        .unwrap();
    let mut st = DocState::from_loaded(loaded.doc, loaded.metas);
    let value = Value::from("d4-paths-dbset");
    lifecycle::db_set(
        &mut ctx,
        &mut st,
        &[("company_name", value.clone())],
        DbSetOpts::default(),
    )
    .await
    .unwrap();
    assert_eq!(st.doc.get("company_name"), Some(&value));
    let n = count(
        &mut ctx,
        "SELECT COUNT(*) AS n FROM `tabSingles` WHERE `doctype` = 'KT Single' AND `field` = 'company_name' \
         AND `value` = 'd4-paths-dbset'",
        &[],
    )
    .await;
    assert_eq!(n, 1);
}

/// `ops.rs:get_doc_for_update` (STUB S-HTTP-21): a name that is not str/int.
#[tokio::test]
async fn get_doc_for_update_non_str_name() {
    let mut ctx = db_ctx!();
    for (name, tp) in [(json!(1.5), "float"), (json!(["kt-m2-001"]), "list")] {
        let err = karat_doc::ops::get_doc_for_update(&mut ctx, "KT Simple", &name)
            .await
            .err()
            .unwrap();
        assert_d4(
            &err,
            &format!("get_doc for_update with a name of type {tp}"),
        );
    }
}

/// `ops.rs:run_method_on` (STUB S-HTTP-21): whitelisted `Document` methods other than submit/cancel/discard.
#[tokio::test]
async fn other_run_method() {
    let mut ctx = db_ctx!();
    let loaded = karat_doc::get_doc(&mut ctx, "KT Simple", "kt-m2-001", false)
        .await
        .unwrap()
        .unwrap();
    let mut st = DocState::from_loaded(loaded.doc, loaded.metas);
    let err = karat_doc::ops::run_method_on(&mut ctx, &mut st, "rename", Map::new())
        .await
        .err()
        .unwrap();
    assert_d4(&err, "run_method KT Simple.rename");
}

/// The module of a DocType outside the request pipeline (no `KARAT_APPS`): `ops.rs:import_error` (STUB S-DOC-12),
/// `lib.rs:non_str_doctype`, `controller.rs:check_requested_name`. Inside the pipeline the same path becomes an
/// `ImportError` like the oracle; outside the pipeline it is fail-closed.
#[tokio::test]
async fn module_outside_pipeline() {
    let mut ctx = db_ctx!();
    let err = karat_doc::ops::get_doc_for_update(&mut ctx, "KT Tidak Ada", &json!("x"))
        .await
        .err()
        .unwrap();
    assert_d4(
        &err,
        "module of DocType \"KT Tidak Ada\" outside the request pipeline",
    );
    let err = karat_doc::non_str_doctype(&mut ctx, &json!(null)).await;
    assert_d4(&err, "module of DocType None outside the request pipeline");
    let err = karat_doc::get_doc(&mut ctx, "KT Simple ", "kt-m2-001", false)
        .await
        .err()
        .unwrap();
    assert_d4(
        &err,
        "module of DocType \"KT Simple \" outside the request pipeline",
    );
}

/// `comment.rs:get_comments_from_parent` (STUB S-DOC-12): since Comment is fully `Ported` (S19 M5, `ca9e1a0`) the
/// remaining D-4 of the Comment controller is a `_comments` of the reference document with valid JSON that is not a
/// list of dicts (`frappe/core/doctype/comment/comment.py:get_comments_from_parent`; upstream
/// `AttributeError`/`TypeError` 500). The column is changed in the test transaction, which is rolled back when the
/// `Ctx` is dropped.
#[tokio::test]
async fn acting_comment() {
    let mut ctx = db_ctx!();
    karat_db::execute(
        &mut ctx.db,
        "UPDATE `tabKT Simple` SET `_comments` = ? WHERE `name` = ?",
        &[Value::from("{\"a\": 1}"), Value::from("kt-m2-001")],
    )
    .await
    .unwrap();
    let err = karat_doc::comment::get_comments_from_parent(
        &mut ctx,
        &Value::from("KT Simple"),
        &Value::from("kt-m2-001"),
    )
    .await
    .unwrap_err();
    assert_d4(
        &err,
        "Comment: _comments KT Simple is not a list of dicts (dict)",
    );
}

/// `version.rs:VersionOnload` (STUB S-DOC-12): since S19 M5 `Version.onload` is real for `data` without HTML diff
/// items; a `changed` item that needs `difflib.HtmlDiff.make_table` (text with newlines or > 80 characters on both
/// sides, `frappe/core/doctype/version/version.py:Version.onload`) stays D-4 through the dispatcher.
#[tokio::test]
async fn controller_internal_onload() {
    let mut ctx = db_ctx!();
    let doc = json!({"doctype": "Version", "ref_doctype": "KT Simple", "docname": "kt-m2-001",
        "data": "{\"changed\": [[\"title\", \"a\\nb\", \"c\"]]}"});
    let mut st = DocState::from_dict(&mut ctx, obj(doc)).await.unwrap();
    let err = karat_doc::dispatch::run_method(&mut ctx, &mut st, Event::Onload)
        .await
        .unwrap_err();
    assert_d4(&err, "Version.onload (html_diffs)");
}

/// `lifecycle.rs:py_format_kwargs` (STUB S-DOC-12, `set_title_field`): nested fields and non-ASCII repr.
#[test]
fn format_title_field() {
    let values = obj(json!({"title": "é"}));
    // Nested format spec (`{` inside a field), then attribute/item/format spec (`.`, `[`, `:`).
    for template in ["{a{b}}", "{title.upper}", "{title:>5}"] {
        let err = lifecycle::py_format_kwargs(template, &values).unwrap_err();
        assert_d4(&err, "set_title_field with a format spec");
    }
    let err = lifecycle::py_format_kwargs("{title!r}", &values).unwrap_err();
    assert_d4(&err, "set_title_field with a non-ASCII repr");
}

/// `validate.rs:py_datetime` (STUB S-DOC-22): a datetime with an offset with fractional seconds
/// (`datetime.fromisoformat`) is not represented by `PyDatetime` (offset in seconds). Non-ISO text is now parsed by
/// `dateutil` (formerly D-4 S-DOC-15).
#[test]
fn get_datetime_fractional_second_offset() {
    let err = karat_doc::validate::get_datetime(&Value::from("2026-12-07T10:00:00+05:30:15.5"))
        .unwrap_err();
    assert_d4(
        &err,
        "get_datetime with a fractional-second offset 2026-12-07 10:00:00+05:30:15.500000",
    );
    assert_eq!(
        karat_doc::validate::get_datetime(&Value::from("Dec 7 2026")).unwrap(),
        Some(karat_doc::validate::PyDatetime::Naive(
            time::PrimitiveDateTime::new(
                time::Date::from_calendar_date(2026, time::Month::December, 7).unwrap(),
                time::Time::MIDNIGHT
            )
        ))
    );
}

/// `file/ops.rs:setup_folder_path` (STUB S-DOC-12): a moved folder needs `rename_doc` of File.
#[tokio::test]
async fn move_folder() {
    let mut ctx = db_ctx!();
    let err = karat_doc::file::ops::setup_folder_path(
        &mut ctx,
        &Value::from("Home/kt4-folder"),
        "Home/Attachments",
    )
    .await
    .unwrap_err();
    assert_d4(&err, "move_file folder (rename_doc File)");
}

/// `file/attach.rs` (M5 S9, S-DOC-17 split up): the File insert for an Attach field fails ->
/// `del frappe.local.message_log[messages:]`, then `doc.log_error("Error Attaching File")`
/// (`core/doctype/file/utils.py:attach_files_to_document`), saving the document still succeeds. `tabError Log` is
/// MyISAM and survives a rollback, so its row is deleted at the end of the test.
#[tokio::test]
async fn attach_fails() {
    let mut ctx = db_ctx!();
    let doc = json!({"doctype": "KT Attach", "title": "d4-paths-attach", "attach": "/files/d4-paths-tidak-ada.txt"});
    let mut st = DocState::from_dict(&mut ctx, obj(doc)).await.unwrap();
    let messages = ctx.message_log.len();
    lifecycle::insert(&mut ctx, &mut st).await.unwrap();
    let name = st.doc.get("name").cloned().unwrap();
    let where_ =
        "FROM `tabError Log` WHERE `reference_doctype` = 'KT Attach' AND `reference_name` = ?";
    let rows = karat_db::sql(
        &mut ctx.db,
        &format!("SELECT `method`, `error` {where_}"),
        std::slice::from_ref(&name),
    )
    .await
    .unwrap();
    karat_db::execute(
        &mut ctx.db,
        &format!("DELETE {where_}"),
        std::slice::from_ref(&name),
    )
    .await
    .unwrap();
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(
        rows[0].get("method"),
        Some(&Value::from("Error Attaching File"))
    );
    assert!(
        rows[0].get("error").is_some_and(|v| !v.is_null()),
        "{rows:?}"
    );
    // The validation message of File is dropped (`del message_log[messages:]`), the File is not stored.
    assert_eq!(ctx.message_log.len(), messages);
    let files = count(
        &mut ctx,
        "SELECT COUNT(*) AS n FROM `tabFile` WHERE `attached_to_doctype` = 'KT Attach' AND `attached_to_name` = ?",
        std::slice::from_ref(&name),
    )
    .await;
    assert_eq!(files, 0);
}

/// Delete the test's configuration rows (commit).
async fn delete_configuration() {
    let mut ctx = ctx().await.unwrap();
    for sql in [
        "DELETE FROM `tabNotification` WHERE `name` = 'd4-paths-notification'",
        "DELETE FROM `tabMilestone Tracker` WHERE `name` = 'd4-paths-milestone'",
    ] {
        karat_db::execute(&mut ctx.db, sql, &[]).await.unwrap();
    }
    ctx.db.commit_and_chain().await.unwrap();
}

async fn write_configuration(sql: &str) {
    let mut ctx = ctx().await.unwrap();
    karat_db::execute(&mut ctx.db, sql, &[]).await.unwrap();
    ctx.db.commit_and_chain().await.unwrap();
}

/// Active configuration guard (STUB S-DOC-08): `guard.rs:check_config` (save and delete), `dispatch.rs:after_hooks`
/// (Notification, through `db_set`, which does not go through `check_save`), and `doc_events.rs:guarded` (Milestone
/// Tracker, `*` handler `on_change`). The configuration rows are committed (read by a detached connection) for KT
/// Disable and then deleted.
#[tokio::test]
async fn active_configuration() {
    if ctx().await.is_none() {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    }
    delete_configuration().await;
    let body = tokio::spawn(async {
        write_configuration(
            "INSERT INTO `tabNotification` (`name`, `creation`, `modified`, `owner`, `modified_by`, `enabled`, \
             `subject`, `event`, `document_type`) VALUES ('d4-paths-notification', NOW(6), NOW(6), \
             'Administrator', 'Administrator', 1, 'd4-paths', 'Save', 'KT Disable')",
        )
        .await;
        let mut ctx = ctx().await.unwrap();
        let err = insert_err(
            &mut ctx,
            json!({"doctype": "KT Disable", "title": "d4-paths-config"}),
        )
        .await;
        assert_d4(&err, "saving KT Disable with an active Notification");
        assert_eq!(title_count(&mut ctx, "KT Disable", "d4-paths-config").await, 0);
        let err = delete_doc(
            &mut ctx,
            "KT Disable",
            &Value::from("kt-disable-1"),
            &DeleteOpts::default(),
        )
        .await
        .unwrap_err();
        assert_d4(&err, "saving KT Disable with an active Notification");
        let loaded = karat_doc::get_doc(&mut ctx, "KT Disable", "kt-disable-1", false)
            .await
            .unwrap()
            .expect("kt-disable-1 is not deleted");
        let mut st = DocState::from_loaded(loaded.doc, loaded.metas);
        let err = lifecycle::db_set(
            &mut ctx,
            &mut st,
            &[("title", Value::from("d4-paths-dbset"))],
            DbSetOpts::default(),
        )
        .await
        .unwrap_err();
        assert_d4(&err, "saving KT Disable with an active Notification");
        drop(ctx);
        delete_configuration().await;

        write_configuration(
            "INSERT INTO `tabMilestone Tracker` (`name`, `creation`, `modified`, `owner`, `modified_by`, \
             `document_type`, `track_field`, `disabled`) VALUES ('d4-paths-milestone', NOW(6), NOW(6), \
             'Administrator', 'Administrator', 'KT Disable', 'title', 0)",
        )
        .await;
        let mut ctx = crate::ctx().await.unwrap();
        let loaded = karat_doc::get_doc(&mut ctx, "KT Disable", "kt-disable-1", false)
            .await
            .unwrap()
            .unwrap();
        let mut st = DocState::from_loaded(loaded.doc, loaded.metas);
        let err = lifecycle::db_set(
            &mut ctx,
            &mut st,
            &[("title", Value::from("d4-paths-dbset"))],
            DbSetOpts::default(),
        )
        .await
        .unwrap_err();
        assert_d4(&err, "saving KT Disable with an active Milestone Tracker");
    })
    .await;
    delete_configuration().await;
    if let Err(e) = body {
        std::panic::resume_unwind(e.into_panic());
    }
}
