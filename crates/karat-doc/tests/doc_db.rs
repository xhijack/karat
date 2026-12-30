//! Document lifecycle against a real MariaDB (FR-DOC-1/3/6/9/10): insert of KT Simple (hash name, timestamps, coercion,
//! no Version), update (Version with a formatted diff), `modified` conflict, and a `getdoc`-style load. All
//! writes are rolled back.
//!
//! Needs a private DB with the snapshot (`make karat-env`), not `karat_dev`:
//!
//! ```text
//! KARAT_DB=karat_s8 KARAT_SITES_DIR=var/sites-s8 scripts/karat-env.sh
//! KARAT_TEST_SITES=$PWD/var/sites-s8 cargo test -p karat-doc --test doc_db
//! ```

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::after_commit::{AfterCommit, Invalidate};
use karat_core::{Ctx, ExcType, RequestHead, SystemClock, Value};
use karat_doc::{AsDict, DocState};
use serde_json::{Value as Json, json};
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
    // M5 S10 (M5-D9 a): `delete_doc` enqueues `delete_dynamic_links` through `ctx.enqueue`; the Inline test queue
    // contains the karat-doc jobs (without an installed queue the enqueue fails with a typed error).
    let mut jobs = karat_http::Registry::default();
    karat_doc::delete::register_jobs(&mut jobs);
    karat_jobs::testing::install(&mut ctx, &jobs);
    Some(ctx)
}

fn obj(v: Json) -> serde_json::Map<String, Json> {
    match v {
        Json::Object(m) => m,
        _ => panic!("not an object"),
    }
}

#[tokio::test]
async fn insert_update_version_conflict() {
    let Some(mut ctx) = ctx().await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    // Insert: client values as from Desk, qty as a string.
    let mut st = DocState::from_dict(
        &mut ctx,
        obj(
            json!({"doctype": "KT Simple", "__islocal": 1, "name": "new-kt-simple-x",
                   "owner": "Guest", "title": "e2e-doc-db", "qty": "3"}),
        ),
    )
    .await
    .unwrap();
    st.doc.set("name", Value::Null);
    karat_doc::save::save(&mut ctx, &mut st).await.unwrap();
    let name = st.doc.name().unwrap().to_owned();
    assert_eq!(name.len(), 10);
    assert!(
        name.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'v').contains(&b))
    );
    let d = karat_doc::as_dict(&st.doc, &st.metas, AsDict::default()).unwrap();
    assert_eq!(d["owner"], json!("Administrator"));
    assert_eq!(d["creation"], d["modified"]);
    assert_eq!(d["creation"].as_str().unwrap().len(), 26);
    assert_eq!(d["qty"], json!(3));
    assert_eq!(d["status"], json!("Open"));
    assert_eq!(d["posting_date"], Json::Null);
    assert!(!d.contains_key("__islocal"));
    let versions = karat_db::sql(
        &mut ctx.db,
        "SELECT `data` FROM `tabVersion` WHERE `docname` = ?",
        &[Value::from(name.as_str())],
    )
    .await
    .unwrap();
    assert!(versions.is_empty(), "insert does not create a Version");

    // Reload, then update qty to 5: Version ["qty","3","5"].
    let loaded = karat_doc::get_doc(&mut ctx, "KT Simple", &name, false)
        .await
        .unwrap()
        .unwrap();
    let mut payload =
        karat_doc::as_dict(&loaded.doc, &loaded.metas, AsDict { no_nulls: true }).unwrap();
    payload.insert("qty".into(), json!(5));
    payload.insert("__unsaved".into(), json!(1));
    let modified = payload["modified"].clone();
    let mut st = DocState::from_dict(&mut ctx, payload.clone())
        .await
        .unwrap();
    karat_doc::save::save(&mut ctx, &mut st).await.unwrap();
    let versions = karat_db::sql(
        &mut ctx.db,
        "SELECT `data`, `ref_doctype` FROM `tabVersion` WHERE `docname` = ?",
        &[Value::from(name.as_str())],
    )
    .await
    .unwrap();
    assert_eq!(versions.len(), 1);
    assert_eq!(
        versions[0]["data"],
        Value::from(
            r#"{"added":[],"changed":[["qty","3","5"]],"data_import":null,"removed":[],"row_changed":[],"updater_reference":null}"#
        )
    );
    assert_eq!(versions[0]["ref_doctype"], Value::from("KT Simple"));

    // Old payload (modified from before the update) -> TimestampMismatchError.
    payload.insert("modified".into(), modified);
    let mut st = DocState::from_dict(&mut ctx, payload).await.unwrap();
    let err = karat_doc::save::save(&mut ctx, &mut st).await.unwrap_err();
    assert_eq!(err.exc, ExcType::TimestampMismatchError);
    assert_eq!(err.http_status_code(), 417);

    ctx.db.rollback_and_chain().await.unwrap();
}

#[tokio::test]
async fn single_and_missing() {
    let Some(mut ctx) = ctx().await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let single = karat_doc::get_doc(&mut ctx, "KT Single", "KT Single", false)
        .await
        .unwrap()
        .unwrap();
    let d = karat_doc::as_dict(&single.doc, &single.metas, AsDict { no_nulls: true }).unwrap();
    assert_eq!(d["idx"], json!("0"));
    assert_eq!(d["docstatus"], json!(0));
    assert!(!d.contains_key("creation"));
    assert!(
        karat_doc::get_doc(&mut ctx, "KT Simple", "tidak-ada", false)
            .await
            .unwrap()
            .is_none()
    );
    ctx.db.rollback_and_chain().await.unwrap();
}

/// Update after submit with a client Time value as text (`savedocs` action Update): `Document.get_value` uses
/// `cast_fieldtype` (`model/document.py` 3656–3663, `utils/data.py:cast_fieldtype` -> `to_timedelta`), so `"10:00:00"`
/// equals the timedelta of the TIME from the DB and an `allow_on_submit` field may change. A Time value that really
/// changes is still `UpdateAfterSubmitError` with `str(timedelta)` in the message (`write/validate/sanitize` step 9).
#[tokio::test]
async fn update_after_submit_client_time_text() {
    let Some(mut ctx) = ctx().await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let mut st = DocState::from_dict(
        &mut ctx,
        obj(json!({
            "doctype": "KT Validate", "title": "e2e-doc-db-uas-time", "posting_date": "2026-12-01",
            "posting_dt": "2026-12-01 10:00:00", "start_time": "10:00:00", "qty": 1.5, "remarks": "awal",
            "items": [{"item": "satu", "qty": 2, "note": "n1"}]
        })),
    )
    .await
    .unwrap();
    karat_doc::lifecycle::submit(&mut ctx, &mut st)
        .await
        .unwrap();
    let name = st.doc.name().unwrap().to_owned();

    // Payload as from Desk: as_dict of the stored document, Time as text, an allow_on_submit field changed.
    let payload = |ctx_doc: &karat_doc::Loaded, start: &str| {
        let mut p =
            karat_doc::as_dict(&ctx_doc.doc, &ctx_doc.metas, AsDict { no_nulls: true }).unwrap();
        p.insert("start_time".into(), json!(start));
        p.insert("remarks".into(), json!(format!("ubah {start}")));
        p
    };
    let loaded = karat_doc::get_doc(&mut ctx, "KT Validate", &name, false)
        .await
        .unwrap()
        .unwrap();
    let mut st = DocState::from_dict(&mut ctx, payload(&loaded, "10:00:00"))
        .await
        .unwrap();
    st.action = Some(karat_doc::Action::UpdateAfterSubmit);
    karat_doc::lifecycle::save(&mut ctx, &mut st).await.unwrap();

    let loaded = karat_doc::get_doc(&mut ctx, "KT Validate", &name, false)
        .await
        .unwrap()
        .unwrap();
    let mut st = DocState::from_dict(&mut ctx, payload(&loaded, "11:00:00"))
        .await
        .unwrap();
    st.action = Some(karat_doc::Action::UpdateAfterSubmit);
    let err = karat_doc::lifecycle::save(&mut ctx, &mut st)
        .await
        .unwrap_err();
    assert_eq!(err.exc, ExcType::UpdateAfterSubmitError);
    assert_eq!(
        err.message,
        " Not allowed to change <strong>Start Time</strong> after submission from <strong>10:00:00</strong> to \
         <strong>11:00:00</strong>"
    );
    ctx.db.rollback_and_chain().await.unwrap();
}

/// Runs the transaction's ready queue like the karat-http runner (`after_commit::apply_invalidate`): `Bus` raises
/// the L1 epoch of this process (the Redis publish does not matter in the tests).
fn run_ready(ctx: &mut Ctx) {
    for item in ctx.db.take_ready() {
        if let AfterCommit::Invalidate(Invalidate::Bus(m)) = item {
            ctx.site.epochs.bump(m.kind);
        }
    }
}

/// L5-02: a rollback after a Single was written drops the L1 of the Single (`database/database.py:Database.rollback` ->
/// `value_cache.clear()`, `model/document.py:clear_document_cache` -> `after_rollback.add(clear_in_redis)`). A
/// `singles::get` read through a transaction that has written fills L1 with values that are not committed yet; without
/// the after-rollback invalidation those values would still be served after the rollback. The paths are `update_single`
/// (save) and `delete_from_table` (delete_doc of a Single).
#[tokio::test]
async fn single_rollback_drops_l1() {
    let Some(mut ctx) = ctx().await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let initial = karat_db::singles::get_detached(&ctx.site, "KT Single")
        .await
        .unwrap();
    let initial_name = initial.get_str("company_name").map(str::to_owned);
    assert!(initial_name.is_some());

    // save -> update_single.
    let loaded = karat_doc::get_doc(&mut ctx, "KT Single", "KT Single", true)
        .await
        .unwrap()
        .unwrap();
    let mut st = DocState::from_loaded(loaded.doc, loaded.metas);
    st.doc
        .set("company_name", Value::from("e2e-l5-02-rollback"));
    karat_doc::lifecycle::save(&mut ctx, &mut st).await.unwrap();
    let inner = karat_db::singles::get(&ctx.site, &mut ctx.db, "KT Single")
        .await
        .unwrap();
    assert_eq!(inner.get_str("company_name"), Some("e2e-l5-02-rollback"));
    ctx.db.rollback_and_chain().await.unwrap();
    run_ready(&mut ctx);
    let after = karat_db::singles::get_detached(&ctx.site, "KT Single")
        .await
        .unwrap();
    assert_eq!(
        after.get_str("company_name").map(str::to_owned),
        initial_name,
        "the L1 Single still holds the rolled-back value (save)"
    );

    // delete_doc Single -> delete_from_table.
    let opts = karat_doc::delete::DeleteOpts {
        force: true,
        ..karat_doc::delete::DeleteOpts::default()
    };
    karat_doc::delete::delete_doc(&mut ctx, "KT Single", &Value::from("KT Single"), &opts)
        .await
        .unwrap();
    let inner = karat_db::singles::get(&ctx.site, &mut ctx.db, "KT Single")
        .await
        .unwrap();
    assert_eq!(inner.get_str("company_name"), None);
    ctx.db.rollback_and_chain().await.unwrap();
    run_ready(&mut ctx);
    let after = karat_db::singles::get_detached(&ctx.site, "KT Single")
        .await
        .unwrap();
    assert_eq!(
        after.get_str("company_name").map(str::to_owned),
        initial_name,
        "the L1 Single still holds the rolled-back value (delete)"
    );
}
