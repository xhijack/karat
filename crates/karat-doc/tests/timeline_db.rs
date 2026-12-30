//! DB tests of timeline I (M5 S14, `docs/m5/plan.md` section 3.2 S14 completion criteria): the flow assign -> ToDo ->
//! Comment -> `_assign` -> notification job in one transaction (`frappe/desk/form/assign_to.py:_add`,
//! `frappe/desk/doctype/todo/todo.py:ToDo.on_update`, `notification_log.py:enqueue_create_notification` ->
//! `make_notification_logs` after commit), a rollback drops the job, and the `Share` Notification Log from
//! `frappe/share.py:add_docshare`. Jobs run through the Inline queue `karat_jobs::testing::drain` (a new job Ctx, a new
//! transaction, like the upstream worker), so the test data is committed and then cleaned up with raw SQL at the end.
//! Test document names are unique per test (rule A9, K-M5-9: no shared cache key is filled from a transaction that is
//! not committed yet).
//!
//! ```sh
//! KARAT_DB=karat_m5s14 KARAT_SITES_DIR=var/sites-karat_m5s14 scripts/karat-env.sh
//! KARAT_TEST_SITES=$PWD/var/sites-karat_m5s14 cargo test -p karat-doc --test timeline_db
//! ```

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::await_holding_lock)]

use karat_core::{BoxFuture, Ctx, FrappeError, RequestHead, SystemClock, Value};
use karat_doc::DocState;
use karat_doc::collab::notification::MAKE_NOTIFICATION_LOGS;
use karat_http::registry::JobSpec;
use serde_json::{Map, Value as Json, json};
use std::path::PathBuf;
use std::sync::Arc;

/// The tests in this file run in order: all of them commit test documents and then clean them up with
/// `DELETE ... IN (SELECT ...)` on `tabVersion`/`tabToDo`, and `update_in_reference` reads ToDo `FOR UPDATE`; gap locks
/// between concurrent transactions end in 1213 (deadlock) or 1020 (record has changed). The pattern of
/// `child_db.rs:serial`: every test uses a tokio runtime on its own thread, so waiting for the std lock does not block
/// its holder.
static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn serial() -> std::sync::MutexGuard<'static, ()> {
    SERIAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn make_notification_logs<'a>(
    ctx: &'a mut Ctx,
    kwargs: Map<String, Json>,
) -> BoxFuture<'a, Result<Option<Json>, FrappeError>> {
    Box::pin(async move {
        let (doc, users) = karat_doc::notification_log::job_args(&kwargs)?;
        karat_doc::notification_log::make_notification_logs(ctx, &doc, &users).await?;
        Ok(None)
    })
}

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
    let mut jobs = karat_http::Registry::default();
    karat_doc::delete::register_jobs(&mut jobs);
    jobs.job(JobSpec::new(MAKE_NOTIFICATION_LOGS, make_notification_logs));
    karat_jobs::testing::install(&mut ctx, &jobs);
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

fn uniq(tag: &str) -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    format!("s14-db-{tag}-{}", nanos % 1_000_000_000_000)
}

async fn insert_simple(ctx: &mut Ctx, title: &str) -> String {
    let Json::Object(m) = json!({"doctype": "KT Simple", "title": title}) else {
        unreachable!()
    };
    let mut st = DocState::from_dict(ctx, m).await.unwrap();
    karat_doc::lifecycle::insert(ctx, &mut st).await.unwrap();
    karat_doc::pyval::cstr(st.doc.get("name").unwrap())
}

async fn rows(ctx: &mut Ctx, sql: &str, p: &[Value]) -> Vec<karat_db::Row> {
    karat_db::sql(&mut ctx.db, sql, p).await.unwrap()
}

/// Delete all traces of the test documents (raw SQL, then commit).
async fn cleanup(ctx: &mut Ctx, name: &str) {
    let p = [Value::from(name)];
    for sql in [
        "DELETE FROM `tabVersion` WHERE `ref_doctype` = 'ToDo' AND `docname` IN (SELECT `name` FROM `tabToDo` WHERE `reference_name` = ?)",
        "DELETE FROM `tabVersion` WHERE `ref_doctype` = 'DocShare' AND `docname` IN (SELECT `name` FROM `tabDocShare` WHERE `share_name` = ?)",
        "DELETE FROM `tabDeleted Document` WHERE `deleted_doctype` = 'DocShare' AND `data` LIKE CONCAT('%', ?, '%')",
        "DELETE FROM `tabToDo` WHERE `reference_name` = ?",
        "DELETE FROM `tabDocShare` WHERE `share_name` = ?",
        "DELETE FROM `tabComment` WHERE `reference_name` = ?",
        "DELETE FROM `tabNotification Log` WHERE `document_name` = ?",
        "DELETE FROM `tabDocument Follow` WHERE `ref_docname` = ?",
        "DELETE FROM `tabKT Simple` WHERE `name` = ?",
    ] {
        karat_db::execute(&mut ctx.db, sql, &p).await.unwrap();
    }
    ctx.db.commit_and_chain().await.unwrap();
}

/// S14 completion criteria: assign -> ToDo -> `Assigned` Comment -> `_assign` in the same transaction; the notification
/// job only runs after the commit and creates the `Assignment` Notification Log for the assignee (email = name).
#[tokio::test]
async fn assign_todo_comment_assign_job_in_one_transaction() {
    let _serial = serial();
    let mut ctx = db_ctx!();
    let title = uniq("assign");
    let name = insert_simple(&mut ctx, &title).await;
    let mut args = Map::new();
    args.insert("assign_to".into(), json!("[\"user_limited@example.com\"]"));
    args.insert("doctype".into(), json!("KT Simple"));
    args.insert("name".into(), json!(name));
    args.insert("description".into(), json!(""));
    let out = karat_doc::todo::add(&mut ctx, &mut args, false, true)
        .await
        .unwrap();
    assert_eq!(out.len(), 1);
    assert_eq!(out[0]["owner"], json!("user_limited@example.com"));
    // T-14: an empty description is replaced in args.
    assert_eq!(
        args["description"],
        json!(format!("Assignment for KT Simple {name}"))
    );
    let p = [Value::from(name.as_str())];
    let todo = rows(
        &mut ctx,
        "SELECT `allocated_to`, `status`, `priority`, `assigned_by`, `description` FROM `tabToDo` WHERE `reference_name` = ?",
        &p,
    )
    .await;
    assert_eq!(todo.len(), 1);
    assert_eq!(todo[0].get("status"), Some(&Value::from("Open")));
    assert_eq!(todo[0].get("priority"), Some(&Value::from("Medium")));
    assert_eq!(
        todo[0].get("assigned_by"),
        Some(&Value::from("Administrator"))
    );
    let comment = rows(
        &mut ctx,
        "SELECT `comment_type`, `content` FROM `tabComment` WHERE `reference_name` = ?",
        &p,
    )
    .await;
    assert_eq!(comment.len(), 1);
    assert_eq!(
        comment[0].get("comment_type"),
        Some(&Value::from("Assigned"))
    );
    assert_eq!(
        comment[0].get("content"),
        Some(&Value::from(
            format!("Administrator assigned User Terbatas: Assignment for KT Simple {name}")
                .as_str()
        ))
    );
    let assign = rows(
        &mut ctx,
        "SELECT `_assign` FROM `tabKT Simple` WHERE `name` = ?",
        &p,
    )
    .await;
    assert_eq!(
        assign[0].get("_assign"),
        Some(&Value::from("[\"user_limited@example.com\"]"))
    );
    // Before the commit no job has run and the Notification Log does not exist yet.
    let nl = "SELECT `type`, `for_user`, `from_user`, `subject`, `email_content`, `app` FROM `tabNotification Log` WHERE `document_name` = ?";
    assert!(rows(&mut ctx, nl, &p).await.is_empty());
    ctx.db.commit_and_chain().await.unwrap();
    let ran = karat_jobs::testing::drain(&mut ctx).await.unwrap();
    assert_eq!(ran, 1);
    ctx.db.commit_and_chain().await.unwrap();
    let logs = rows(&mut ctx, nl, &p).await;
    assert_eq!(logs.len(), 1);
    assert_eq!(logs[0].get("type"), Some(&Value::from("Assignment")));
    assert_eq!(
        logs[0].get("for_user"),
        Some(&Value::from("user_limited@example.com"))
    );
    assert_eq!(
        logs[0].get("from_user"),
        Some(&Value::from("Administrator"))
    );
    assert_eq!(logs[0].get("app"), Some(&Value::from("karat_fixtures")));
    assert_eq!(
        logs[0].get("subject"),
        Some(&Value::from(
            format!(
                "<strong>Administrator</strong> assigned a new task <strong>KT Simple</strong> <b class=\"subject-title\">{title}</b> to you"
            )
            .as_str()
        ))
    );
    assert_eq!(
        logs[0].get("email_content"),
        Some(&Value::from(
            format!("<div>Assignment for KT Simple {name}</div>").as_str()
        ))
    );
    cleanup(&mut ctx, &name).await;
}

/// A rollback drops the after-commit job (`frappe.db.after_commit` is never called): no Notification Log.
#[tokio::test]
async fn assign_rollback_without_job() {
    let _serial = serial();
    let mut ctx = db_ctx!();
    let name = insert_simple(&mut ctx, &uniq("rollback")).await;
    ctx.db.commit_and_chain().await.unwrap();
    let mut args = Map::new();
    args.insert("assign_to".into(), json!(["user_limited@example.com"]));
    args.insert("doctype".into(), json!("KT Simple"));
    args.insert("name".into(), json!(name));
    args.insert("description".into(), json!("<p>tugas</p>"));
    karat_doc::todo::add(&mut ctx, &mut args, false, false)
        .await
        .unwrap();
    ctx.db.rollback_and_chain().await.unwrap();
    let ran = karat_jobs::testing::drain(&mut ctx).await.unwrap();
    assert_eq!(ran, 0);
    let p = [Value::from(name.as_str())];
    assert!(
        rows(
            &mut ctx,
            "SELECT `name` FROM `tabToDo` WHERE `reference_name` = ?",
            &p
        )
        .await
        .is_empty()
    );
    assert!(
        rows(
            &mut ctx,
            "SELECT `name` FROM `tabNotification Log` WHERE `document_name` = ?",
            &p
        )
        .await
        .is_empty()
    );
    cleanup(&mut ctx, &name).await;
}

/// `enqueue_create_notification` queues nothing while an app is being installed (`frappe.flags.in_install`).
#[tokio::test]
async fn install_queues_no_notification() {
    let _serial = serial();
    let mut ctx = db_ctx!();
    let name = insert_simple(&mut ctx, &uniq("install")).await;
    let users = ["user_perm@example.com".to_owned()];
    let doc = json!({
        "type": "Alert",
        "document_type": "KT Simple",
        "document_name": name,
        "subject": "install",
        "from_user": "Administrator",
    });
    for (in_install, jobs) in [(Some("frappe".to_owned()), 0), (None, 1)] {
        ctx.flags.in_install = in_install;
        karat_doc::collab::notification::enqueue_create_notification(&mut ctx, &users, &doc)
            .await
            .unwrap();
        ctx.flags.in_install = None;
        ctx.db.commit_and_chain().await.unwrap();
        assert_eq!(karat_jobs::testing::drain(&mut ctx).await.unwrap(), jobs);
    }
    cleanup(&mut ctx, &name).await;
}

/// `add_docshare(..., notify=1)`: DocShare, the `Shared` Comment (fullname of the owner), and the `Share` Notification
/// Log after the commit; `set_docshare_permission` read 0 deletes the share and writes an `Unshared` Comment.
#[tokio::test]
async fn share_notify_then_unshare() {
    let _serial = serial();
    let mut ctx = db_ctx!();
    let title = uniq("share");
    let name = insert_simple(&mut ctx, &title).await;
    let perms = karat_doc::share::SharePerms {
        write: 1,
        notify: 1,
        ..Default::default()
    };
    let st = karat_doc::share::add_docshare_with(
        &mut ctx,
        "KT Simple",
        &Value::from(name.as_str()),
        Some("user_perm@example.com"),
        &perms,
        false,
    )
    .await
    .unwrap();
    assert_eq!(st.doc.get("read"), Some(&Value::Int(1)));
    assert_eq!(st.doc.get("write"), Some(&Value::Int(1)));
    ctx.db.commit_and_chain().await.unwrap();
    assert_eq!(karat_jobs::testing::drain(&mut ctx).await.unwrap(), 1);
    ctx.db.commit_and_chain().await.unwrap();
    let p = [Value::from(name.as_str())];
    let logs = rows(
        &mut ctx,
        "SELECT `type`, `for_user`, `subject` FROM `tabNotification Log` WHERE `document_name` = ?",
        &p,
    )
    .await;
    assert_eq!(logs.len(), 1);
    assert_eq!(logs[0].get("type"), Some(&Value::from("Share")));
    assert_eq!(
        logs[0].get("subject"),
        Some(&Value::from(
            format!(
                "<strong>Administrator</strong> shared a document <strong>KT Simple</strong> <b class=\"subject-title\">{title}</b> with you"
            )
            .as_str()
        ))
    );
    let gone = karat_doc::share::set_docshare_permission(
        &mut ctx,
        "KT Simple",
        &Value::from(name.as_str()),
        Some("user_perm@example.com"),
        "read",
        &json!(0),
        0,
        false,
    )
    .await
    .unwrap();
    assert!(gone.is_none());
    let comments = rows(
        &mut ctx,
        "SELECT `comment_type`, `content` FROM `tabComment` WHERE `reference_name` = ? ORDER BY `creation`",
        &p,
    )
    .await;
    let texts: Vec<String> = comments
        .iter()
        .map(|r| karat_doc::pyval::cstr(r.get("content").unwrap()))
        .collect();
    assert_eq!(
        texts,
        vec![
            "Administrator shared this document with User Permission".to_owned(),
            "Administrator un-shared this document with User Permission".to_owned(),
        ]
    );
    ctx.db.commit_and_chain().await.unwrap();
    cleanup(&mut ctx, &name).await;
}
