//! S-DOC-10 (G4-fix-u, handoff-wave4 section 10 item 6, K-M5-79): `getdoc` of a `track_views` DocType in read-only
//! mode (`frappe.flags.read_only`, maintenance mode). `model/document.py:Document.add_viewed` 2106-2132 calls
//! `view_log.deferred_insert()` (2310-2325): `RPUSH` of `json.dumps(get_valid_dict(...))` to the Redis queue
//! `insert_queue_for_View Log` without a DB write (moved by the job `deferred_insert.save_to_db`). The only frappe
//! DocType with `track_views` in the snapshot is Event; the test document is inserted in a test transaction that is
//! rolled back, and the test's queue entries are removed at the end. Without `KARAT_TEST_SITES` the test is
//! skipped.
//!
//! ```text
//! KARAT_TEST_SITES=$PWD/var/sites-karat_x cargo test -p karat-desk --test g4fixu_view_log_db
//! ```

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::{Ctx, RequestHead, SystemClock, Value};
use karat_http::Registry;
use serde_json::{Value as Json, json};
use std::path::PathBuf;
use std::sync::Arc;

const SITE: &str = "karat.localhost";
const EVENT: &str = "g4fixu-event-vl";
const QUEUE: &str = "insert_queue_for_View Log";

#[tokio::test]
async fn g4fixu_getdoc_read_only_view_log_deferred_insert() {
    let Ok(sites) = std::env::var("KARAT_TEST_SITES") else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let sites = karat_db::Sites::new(PathBuf::from(sites));
    let site = sites.get(SITE).await.unwrap();
    let ss = karat_db::singles::get_detached(&site, "System Settings")
        .await
        .unwrap();
    let mut ctx = Ctx::new(
        site,
        RequestHead::for_test("GET", "/api/method/frappe.desk.form.load.getdoc", &[]),
        Arc::new(SystemClock),
        ss,
    );
    ctx.set_user("Administrator", Some("System User".into()));
    karat_jobs::testing::install(&mut ctx, &Registry::default());
    let cache = ctx.site.cache.clone();
    let before = cache.llen(QUEUE).await.unwrap();
    karat_db::execute(
        &mut ctx.db,
        "INSERT INTO `tabEvent` (`name`, `creation`, `modified`, `owner`, `modified_by`, `docstatus`, `idx`, \
         `subject`, `starts_on`, `event_type`, `status`) VALUES (?, NOW(6), NOW(6), 'Administrator', \
         'Administrator', 0, 0, 'g4fixu', NOW(6), 'Private', 'Open')",
        &[Value::from(EVENT)],
    )
    .await
    .unwrap();

    ctx.flags.read_only = true;
    let mut reg = Registry::new();
    karat_desk::register(&mut reg);
    let spec = reg.get("frappe.desk.form.load.getdoc").unwrap().clone();
    let Json::Object(form) = json!({ "doctype": "Event", "name": EVENT }) else {
        unreachable!()
    };
    let args = spec.bind(&form).unwrap();
    let res = (spec.handler)(&mut ctx, args).await;
    let view_logs = karat_db::sql(
        &mut ctx.db,
        "SELECT COUNT(*) AS `n` FROM `tabView Log` WHERE `reference_name` = ?",
        &[Value::from(EVENT)],
    )
    .await
    .unwrap()
    .first()
    .and_then(|r| r.get("n").and_then(Value::as_i64))
    .unwrap();
    let commit_flag = ctx.flags.commit;
    ctx.db.rollback_and_chain().await.unwrap();
    let after = cache.llen(QUEUE).await.unwrap();
    let pushed = cache.lrange_raw(QUEUE, before as i64, -1).await.unwrap();
    // Clean up the test entries (the queue belongs to the private DB; other entries are kept).
    let kept = cache.lrange_raw(QUEUE, 0, before as i64 - 1).await.unwrap();
    cache.delete(&[QUEUE]).await.unwrap();
    for item in &kept {
        cache.rpush_raw(QUEUE, item).await.unwrap();
    }

    assert!(res.is_ok(), "{res:?}");
    assert_eq!(
        view_logs, 0,
        "View Log was written to the DB in read-only mode"
    );
    assert!(
        !commit_flag,
        "commit_after_response is installed in read-only mode"
    );
    assert_eq!(after, before + 1, "{pushed:?}");
    let record: Json = serde_json::from_str(&pushed[0]).unwrap();
    // `get_valid_dict` without the key `doctype` (`deferred_insert.save_to_db` fills it from the queue name).
    assert!(record.get("doctype").is_none(), "{record}");
    assert_eq!(record["viewed_by"], json!("Administrator"));
    assert_eq!(record["reference_doctype"], json!("Event"));
    assert_eq!(record["reference_name"], json!(EVENT));
    assert_eq!(record["owner"], json!("Administrator"));
    assert!(record["creation"].is_string(), "{record}");
}
