//! K-M6-32, DEV-80: chains of save, delete, and permission checks that follow user data stop with `RecursionError`
//! at the limit [`MAX_NESTED`], not by running out of stack (which kills the process for all users). The upstream
//! threshold was measured on an ephemeral oracle in S9 (22 Dec 2026, `docs/m6/handoff-s09.md`).
//!
//! Every test runs on a thread of 75% of [`THREAD_STACK`]. If [`MAX_NESTED`] levels of the deepest kind do not fit
//! there in this build, the test process aborts ("has overflowed its stack"): lower the limit or raise the stack.
//! To measure the real need (also of a release build), lower `KARAT_TEST_STACK_KIB` until it aborts.
//!
//! ```sh
//! KARAT_TEST_SITES=$PWD/var/sites-karat_m6s09 cargo test -p karat-desk --test m6s09_nested_db
//! ```
//!
//! All writes are rolled back when `Ctx` is dropped, except in the bulk delete test and the test with a commit in
//! the middle (both commit) and in the Error Log test (a MyISAM table), which clean up their own rows. Without
//! `KARAT_TEST_SITES` the tests are skipped.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::after_commit::{AfterCommit, AfterCommitFlush, Job};
use karat_core::ctx::{MAX_NESTED, THREAD_STACK};
use karat_core::jobs::{JobId, JobInfo, QueueName};
use karat_core::{
    AppFiles, Ctx, ExcType, FrappeError, FrappeResult, RequestHead, SystemClock, Value,
};
use karat_doc::delete::{DeleteOpts, Deleted, delete_bulk, delete_doc};
use karat_doc::{DocState, lifecycle, load};
use karat_http::{Registry, ServerPaths};
use karat_perm::HasPerm;
use serde_json::{Value as Json, json};
use std::future::Future;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

const OWNER: &str = "user_limited@example.com";
const READER: &str = "user_sysmgr@example.com";
const URL: &str = "https://contoh.invalid/kt6.txt";

/// One test at a time: they all write `tabFile`, and concurrent transactions lock each other (1213).
static BERGILIR: Mutex<()> = Mutex::new(());

async fn ctx(user: &str) -> Option<Ctx> {
    let dir = PathBuf::from(std::env::var("KARAT_TEST_SITES").ok()?);
    let sites = karat_db::Sites::new(dir.clone());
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
    ctx.set_user(user, Some("System User".into()));
    ctx.request_ip = Some("127.0.0.1".into());
    let var = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../var");
    ctx.ext.insert(Arc::new(ServerPaths {
        apps: AppFiles::new(var.join("apps")),
        assets: var.join("assets").into(),
        sites: dir,
    }));
    // The `has_permission` hook of File is registered by this crate.
    let mut reg = Registry::new();
    karat_desk::register(&mut reg);
    karat_jobs::testing::install(&mut ctx, &reg);
    Some(ctx)
}

/// Run test `f` on a thread of 75% of the `karat` thread stack, or `KARAT_TEST_STACK_KIB`.
fn on_karat_stack<F: Future<Output = ()> + 'static>(f: fn(Ctx) -> F) {
    let _turn = BERGILIR.lock().unwrap_or_else(PoisonError::into_inner);
    let stack = std::env::var("KARAT_TEST_STACK_KIB")
        .ok()
        .and_then(|k| k.parse::<usize>().ok())
        .map_or(THREAD_STACK / 4 * 3, |k| k * 1024);
    std::thread::Builder::new()
        .stack_size(stack)
        .spawn(move || {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap()
                .block_on(async move {
                    match ctx(OWNER).await {
                        Some(c) => f(c).await,
                        None => eprintln!("KARAT_TEST_SITES is not set, skipped"),
                    }
                });
        })
        .unwrap()
        .join()
        .unwrap();
}

/// A private File row owned by [`OWNER`], attached to the File `parent`.
async fn file(ctx: &mut Ctx, name: &str, parent: Option<&str>) {
    karat_db::execute(
        &mut ctx.db,
        "INSERT INTO `tabFile` (`name`, `creation`, `modified`, `owner`, `modified_by`, `file_name`, `file_url`, \
         `is_private`, `attached_to_doctype`, `attached_to_name`) VALUES (?, NOW(6), NOW(6), ?, ?, ?, ?, 1, ?, ?)",
        &[
            Value::from(name),
            Value::from(OWNER),
            Value::from(OWNER),
            Value::from(name),
            Value::from(URL),
            parent.map_or(Value::Null, |_| Value::from("File")),
            parent.map_or(Value::Null, Value::from),
        ],
    )
    .await
    .unwrap();
}

/// `n` chained Files `<prefix>-1` .. `<prefix>-n`; returns the first and the last name.
async fn make_chain(ctx: &mut Ctx, prefix: &str, n: u32) -> (String, String) {
    let item_name = |i: u32| format!("{prefix}-{i}");
    for i in 1..=n {
        let parent = (i > 1).then(|| item_name(i - 1));
        file(ctx, &item_name(i), parent.as_deref()).await;
    }
    (item_name(1), item_name(n))
}

async fn total(ctx: &mut Ctx, prefix: &str) -> usize {
    karat_db::sql(
        &mut ctx.db,
        "SELECT `name` FROM `tabFile` WHERE `name` LIKE ?",
        &[Value::Str(format!("{prefix}-%"))],
    )
    .await
    .unwrap()
    .len()
}

async fn delete(ctx: &mut Ctx, name: &str) -> FrappeResult<Deleted> {
    delete_doc(ctx, "File", &Value::from(name), &DeleteOpts::default()).await
}

async fn may_read(ctx: &mut Ctx, name: &str) -> FrappeResult<bool> {
    let doc = load::get_doc(ctx, "File", name, false)
        .await?
        .expect("the File exists")
        .doc;
    karat_perm::has_permission(ctx, HasPerm::new("File", "read").doc(&doc)).await
}

#[track_caller]
fn expect_recursion<T: std::fmt::Debug>(ctx: &Ctx, res: Result<T, FrappeError>) {
    let e = res.expect_err("must be a RecursionError");
    assert_eq!(
        (e.exc, e.message.as_str(), e.http_status_code()),
        (
            ExcType::RecursionError,
            "maximum recursion depth exceeded",
            500
        )
    );
    assert_eq!(ctx.nested_depth(), 0, "count after an error");
}

/// `utils/file_manager.py:remove_all`: Files attached to a File are deleted in a chain.
#[test]
fn delete_file_chain() {
    on_karat_stack(|mut ctx| async move {
        const { assert!(MAX_NESTED >= 20, "K-M6-32: at least 20 levels") };
        let (initial, _) = make_chain(&mut ctx, "kt6n-lulus", MAX_NESTED).await;
        assert_eq!(delete(&mut ctx, &initial).await.unwrap(), Deleted::Done);
        assert_eq!(total(&mut ctx, "kt6n-lulus").await, 0);
        assert_eq!(ctx.nested_depth(), 0, "count after a success");

        let (initial, _) = make_chain(&mut ctx, "kt6n-lebih", MAX_NESTED + 1).await;
        let res = delete(&mut ctx, &initial).await;
        expect_recursion(&ctx, res);
        // The next request is not affected.
        file(&mut ctx, "kt6n-lagi-1", None).await;
        assert_eq!(
            delete(&mut ctx, "kt6n-lagi-1").await.unwrap(),
            Deleted::Done
        );
    });
}

/// `core/doctype/file/file.py:has_permission` passes on to the reference document, and the chain may be circular.
#[test]
fn file_chain_and_cycle_permission() {
    on_karat_stack(|mut ctx| async move {
        let (_, chain_end) = make_chain(&mut ctx, "kt6n-izin", MAX_NESTED).await;
        let (_, over_limit) = make_chain(&mut ctx, "kt6n-izinb", MAX_NESTED + 1).await;
        file(&mut ctx, "kt6n-diri", Some("kt6n-diri")).await;
        file(&mut ctx, "kt6n-dua-1", Some("kt6n-dua-2")).await;
        file(&mut ctx, "kt6n-dua-2", Some("kt6n-dua-1")).await;
        // The owner passes before the reference is read.
        assert!(may_read(&mut ctx, "kt6n-diri").await.unwrap());

        ctx.set_user(READER, Some("System User".into()));
        assert!(!may_read(&mut ctx, &chain_end).await.unwrap());
        assert_eq!(ctx.nested_depth(), 0, "count after a success");
        for name in [over_limit.as_str(), "kt6n-diri", "kt6n-dua-1", "kt6n-dua-2"] {
            let res = may_read(&mut ctx, name).await;
            expect_recursion(&ctx, res);
        }
        assert!(!may_read(&mut ctx, "kt6n-izin-1").await.unwrap());
    });
}

/// `core/doctype/comment/comment.py:has_permission` remembers the Comments it has seen only while the reference is
/// a Comment, so a Comment on a File that is attached to that Comment goes round too. The role permission of
/// Comment is only checked after the hook.
#[test]
fn comment_and_file_cycle_permission() {
    on_karat_stack(|mut ctx| async move {
        file(&mut ctx, "kt6n-komentar-1", None).await;
        karat_db::execute(
            &mut ctx.db,
            "INSERT INTO `tabComment` (`name`, `creation`, `modified`, `owner`, `modified_by`, `comment_type`, \
             `reference_doctype`, `reference_name`) VALUES ('kt6n-c', NOW(6), NOW(6), ?, ?, 'Comment', 'File', ?)",
            &[
                Value::from(OWNER),
                Value::from(OWNER),
                Value::from("kt6n-komentar-1"),
            ],
        )
        .await
        .unwrap();
        karat_db::execute(
            &mut ctx.db,
            "UPDATE `tabFile` SET `attached_to_doctype` = 'Comment', `attached_to_name` = 'kt6n-c' WHERE `name` = ?",
            &[Value::from("kt6n-komentar-1")],
        )
        .await
        .unwrap();
        assert!(may_read(&mut ctx, "kt6n-komentar-1").await.unwrap());
        for (user, type_name) in [(READER, Some("System User")), ("Guest", None)] {
            ctx.set_user(user, type_name.map(Into::into));
            let res = may_read(&mut ctx, "kt6n-komentar-1").await;
            expect_recursion(&ctx, res);
            let req = HasPerm::new("Comment", "read").name("kt6n-c");
            let res = karat_perm::has_permission(&mut ctx, req).await;
            expect_recursion(&ctx, res);
        }
    });
}

/// Turn the standard field `fields` of `doctype` into an Attach with the default value `url` (Property Setter, no
/// DDL).
async fn default_attachment(ctx: &mut Ctx, doctype: &str, fields: &[&str], url: &str) {
    for field in fields {
        for (property, property_type, value) in
            [("fieldtype", "Select", "Attach"), ("default", "Text", url)]
        {
            insert_doc(
                ctx,
                json!({"doctype": "Property Setter", "doctype_or_field": "DocField", "doc_type": doctype,
                       "field_name": field, "property": property, "property_type": property_type, "value": value}),
            )
            .await
            .unwrap();
        }
    }
}

async fn insert_doc(ctx: &mut Ctx, doc: Json) -> FrappeResult<DocState> {
    let Json::Object(map) = doc else {
        unreachable!()
    };
    let mut st = DocState::from_dict(ctx, map).await?;
    lifecycle::insert(ctx, &mut st).await?;
    Ok(st)
}

async fn tally(ctx: &mut Ctx, table: &str) -> usize {
    karat_db::sql(&mut ctx.db, &format!("SELECT `name` FROM `{table}`"), &[])
        .await
        .unwrap()
        .len()
}

/// Saving `doc` must end in `RecursionError`, with at most one File per level: the error reaches the caller and is
/// not swallowed at every level, which with k Attach fields would mean k to the power of the limit saves.
async fn must_recurse(ctx: &mut Ctx, doc: Json) {
    let before = tally(ctx, "tabFile").await;
    let res = insert_doc(ctx, doc).await;
    expect_recursion(ctx, res.map(|_| ()));
    let new = tally(ctx, "tabFile").await - before;
    assert!((2..=MAX_NESTED as usize).contains(&new), "{new} new Files");
}

/// `core/doctype/file/utils.py:attach_files_to_document`: an Attach field with a default value in the DocType File
/// creates a new File for every File that is inserted. Upstream swallows the `RecursionError` there (DEV-80).
#[test]
fn attach_default_on_file() {
    on_karat_stack(|mut ctx| async move {
        ctx.set_user("Administrator", Some("System User".into()));
        let new = json!({"doctype": "File", "file_name": "kt6n-bawaan", "file_url": "https://contoh.invalid/a"});
        default_attachment(&mut ctx, "File", &["thumbnail_url"], URL).await;
        must_recurse(&mut ctx, new.clone()).await;
        default_attachment(
            &mut ctx,
            "File",
            &["old_parent"],
            "https://contoh.invalid/b",
        )
        .await;
        must_recurse(&mut ctx, new).await;
    });
}

/// The same chain through another DocType: an attached File writes an `Attachment` Comment on its document
/// (`file.py:add_comment_in_reference_doc`), and that Comment attaches a File again.
#[test]
fn attach_default_on_comment() {
    on_karat_stack(|mut ctx| async move {
        ctx.set_user("Administrator", Some("System User".into()));
        let parent = insert_doc(&mut ctx, json!({"doctype": "KT Simple", "title": "kt6n"}))
            .await
            .unwrap();
        let parent = parent.doc.get("name").unwrap().to_json();
        let new = json!({"doctype": "File", "file_name": "kt6n-komentar", "file_url": "https://contoh.invalid/a",
                          "attached_to_doctype": "KT Simple", "attached_to_name": parent});
        default_attachment(&mut ctx, "Comment", &["ip_address"], URL).await;
        must_recurse(&mut ctx, new.clone()).await;
        default_attachment(
            &mut ctx,
            "Comment",
            &["comment_by"],
            "https://contoh.invalid/b",
        )
        .await;
        must_recurse(&mut ctx, new).await;
    });
}

/// `attach_files_to_document` records a failed attachment as an Error Log, and an Error Log whose default
/// attachment fails records an Error Log again (`utils/error.py:log_error`).
#[test]
fn attach_default_on_error_log() {
    const MISSING: &str = "/files/kt6n-tidak-ada.png";
    /// The table is MyISAM: rows of a run that died midway are still there.
    async fn clean_up(ctx: &mut Ctx) {
        karat_db::execute(
            &mut ctx.db,
            "DELETE FROM `tabError Log` WHERE `trace_id` = ?",
            &[Value::from(MISSING)],
        )
        .await
        .unwrap();
    }
    on_karat_stack(|mut ctx| async move {
        ctx.set_user("Administrator", Some("System User".into()));
        clean_up(&mut ctx).await;
        default_attachment(&mut ctx, "Error Log", &["trace_id"], MISSING).await;
        let error = FrappeError::new(ExcType::ValidationError, "kt6n");
        let res = karat_doc::error_log::log_error(&mut ctx, "kt6n", &error).await;
        let entry = karat_db::sql(
            &mut ctx.db,
            "SELECT `name` FROM `tabError Log` WHERE `trace_id` = ?",
            &[Value::from(MISSING)],
        )
        .await
        .unwrap()
        .len();
        clean_up(&mut ctx).await;
        expect_recursion(&ctx, res);
        assert!(
            (2..=MAX_NESTED as usize).contains(&entry),
            "{entry} Error Log"
        );
    });
}

/// Bulk delete job (`desk/reportview.py:delete_bulk`): an item that exceeds the limit fails on its own, the items
/// after it are still deleted. The function commits per item, so its rows are cleaned up before and after the test.
#[test]
fn bulk_delete_continues_with_other_items() {
    async fn clean_up(ctx: &mut Ctx) {
        for (table, table_column) in [("tabFile", "name"), ("tabDeleted Document", "deleted_name")]
        {
            karat_db::execute(
                &mut ctx.db,
                &format!("DELETE FROM `{table}` WHERE `{table_column}` LIKE 'kt6n-%'"),
                &[],
            )
            .await
            .unwrap();
        }
        ctx.db.commit_and_chain().await.unwrap();
    }
    on_karat_stack(|mut ctx| async move {
        clean_up(&mut ctx).await;
        let (initial, _) = make_chain(&mut ctx, "kt6n-massal", MAX_NESTED + 5).await;
        file(&mut ctx, "kt6n-lepas-1", None).await;
        ctx.db.commit_and_chain().await.unwrap();
        let failed = delete_bulk(
            &mut ctx,
            "File",
            vec![initial.clone(), "kt6n-lepas-1".into()],
        )
        .await;
        let remaining = (
            total(&mut ctx, "kt6n-massal").await,
            total(&mut ctx, "kt6n-lepas").await,
        );
        clean_up(&mut ctx).await;
        assert_eq!(failed.unwrap(), vec![initial]);
        assert_eq!(remaining, (MAX_NESTED as usize + 5, 0));
        assert_eq!(ctx.nested_depth(), 0);
    });
}

/// A commit in the middle of a save (`updatedb` of DocType, `form/save.rs:commits_mid_save`) inside a job runs the
/// after-commit items right away (`karat_http::after_commit::CommitFlush`), with a new `Ctx` on top of the stack of
/// the save that is still running. Its count starts from zero, so [`MAX_NESTED`] levels of the deepest kind must
/// fit on top of that save, and their error does not disturb the outer save.
#[test]
fn job_on_top_of_mid_save_commit() {
    const DT: &str = "KT6N Tengah";
    static INSIDE_SAVE: AtomicBool = AtomicBool::new(false);
    static OUTCOME: Mutex<Option<(u32, usize)>> = Mutex::new(None);
    async fn clean_up(ctx: &mut Ctx) {
        let sql = format!("DROP TABLE IF EXISTS `tab{DT}`");
        karat_db::execute(&mut ctx.db, &sql, &[]).await.unwrap();
        for (table, table_column) in [
            ("tabDocField", "parent"),
            ("tabDocPerm", "parent"),
            ("tabDocType", "name"),
            ("tabCustom Field", "dt"),
            ("tabVersion", "docname"),
            ("tabPermission Log", "for_document"),
        ] {
            let sql = format!("DELETE FROM `{table}` WHERE `{table_column}` = ?");
            karat_db::execute(&mut ctx.db, &sql, &[Value::from(DT)])
                .await
                .unwrap();
        }
        ctx.db.commit_and_chain().await.unwrap();
        karat_meta::cache::clear_doctype_cache(ctx, DT)
            .await
            .unwrap();
    }
    on_karat_stack(|mut ctx| async move {
        ctx.set_user("Administrator", Some("System User".into()));
        clean_up(&mut ctx).await;
        ctx.ext
            .insert::<Arc<dyn AfterCommitFlush>>(karat_http::after_commit::commit_flush());
        ctx.ext.insert(JobInfo {
            id: JobId("kt6n".into()),
            site: ctx.site.name.clone(),
            method: "kt6n".into(),
            job_name: None,
            queue: QueueName::Short,
            kwargs: serde_json::Map::new(),
            user: "Administrator".into(),
        });
        let job = Job::new("kt6n", "Administrator", |job| {
            Box::pin(async move {
                let level = job.nested_depth();
                default_attachment(job, "File", &["thumbnail_url"], URL).await;
                let before = tally(job, "tabFile").await;
                let new = json!({"doctype": "File", "file_name": "kt6n-tengah", "file_url": "https://contoh.invalid/a"});
                let res = insert_doc(job, new).await;
                expect_recursion(job, res.map(|_| ()));
                let entry = tally(job, "tabFile").await - before;
                if INSIDE_SAVE.load(Ordering::SeqCst) {
                    *OUTCOME.lock().unwrap() = Some((level, entry));
                }
                // The Property Setter and File above are undone.
                Err(FrappeError::new(ExcType::ValidationError, "kt6n: rollback"))
            })
        });
        ctx.db.after_commit(AfterCommit::Job(job));
        INSIDE_SAVE.store(true, Ordering::SeqCst);
        let res = insert_doc(
            &mut ctx,
            json!({"doctype": "DocType", "name": DT, "module": "Karat Fixtures V4", "custom": 1, "allow_auto_repeat": 1,
                   "naming_rule": "Random", "autoname": "hash",
                   "fields": [{"fieldname": "judul", "label": "Judul", "fieldtype": "Data"}]}),
        )
        .await;
        INSIDE_SAVE.store(false, Ordering::SeqCst);
        let table_column = karat_db::sql(
            &mut ctx.db,
            "SELECT `name` FROM `tabCustom Field` WHERE `dt` = ?",
            &[Value::from(DT)],
        )
        .await
        .unwrap()
        .len();
        let level = ctx.nested_depth();
        clean_up(&mut ctx).await;
        res.unwrap();
        assert_eq!(
            (level, table_column),
            (0, 1),
            "the save outside the job completes in full"
        );
        let (level, entry) = OUTCOME
            .lock()
            .unwrap()
            .take()
            .expect("the job runs inside the save");
        assert_eq!(level, 0, "the job Ctx counts from zero");
        assert!(
            (2..=MAX_NESTED as usize).contains(&entry),
            "{entry} new Files"
        );
    });
}

/// Every entry point goes up one level: save and delete check the permission below them (two levels), so with one
/// level left everything is rejected, and the caller's count stays intact.
#[test]
fn every_entry_point_counts() {
    on_karat_stack(|mut ctx| async move {
        let mut st = DocState::from_dict(&mut ctx, submittable()).await.unwrap();
        lifecycle::insert(&mut ctx, &mut st).await.unwrap();
        let item_name = st.doc.get("name").cloned().unwrap();
        let mut new = DocState::from_dict(&mut ctx, submittable()).await.unwrap();
        for entry_point in ["izin", "insert", "save", "submit", "delete"] {
            // One level left; the count is reset to zero first because the previous error closes every new level.
            for _ in 1..MAX_NESTED {
                ctx.enter_nested().unwrap();
            }
            let opts = DeleteOpts::default();
            let res = match entry_point {
                "izin" => {
                    let allowed = HasPerm::new("KT Submittable", "read");
                    assert!(karat_perm::has_permission(&mut ctx, allowed).await.unwrap());
                    ctx.enter_nested().unwrap();
                    let res = karat_perm::has_permission(&mut ctx, allowed).await;
                    ctx.leave_nested();
                    res.map(|_| ())
                }
                "insert" => lifecycle::insert(&mut ctx, &mut new).await,
                "save" => lifecycle::save(&mut ctx, &mut st.clone()).await,
                "submit" => lifecycle::submit(&mut ctx, &mut st.clone()).await,
                _ => delete_doc(&mut ctx, "KT Submittable", &item_name, &opts)
                    .await
                    .map(|_| ()),
            };
            assert_eq!(
                res.expect_err(entry_point).exc,
                ExcType::RecursionError,
                "{entry_point}"
            );
            assert_eq!(ctx.nested_depth(), MAX_NESTED - 1, "{entry_point}");
            for _ in 1..MAX_NESTED {
                ctx.leave_nested();
            }
        }
        lifecycle::submit(&mut ctx, &mut st).await.unwrap();
        lifecycle::cancel(&mut ctx, &mut st).await.unwrap();
        assert_eq!(ctx.nested_depth(), 0);
    });
}

fn submittable() -> serde_json::Map<String, Json> {
    match json!({"doctype": "KT Submittable", "title": "kt6n"}) {
        Json::Object(m) => m,
        _ => unreachable!(),
    }
}
