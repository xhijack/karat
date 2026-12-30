//! M6 S15 (FR-DESK-11 without the evaluator): transition permission rules (DEV-68, DEV-95), the parts that are not
//! ported yet (S-DOC-24, S-DOC-27), the submit queue, and the Workflow definition cache (`frappe/model/workflow.py`,
//! `workflow/doctype/workflow/workflow.py`).
//!
//! The full cycle is tested by the scenarios `scenarios/write/workflow/*`; here are the per-user permission rules and
//! the branches that scenarios cannot reach.
//!
//! The Workflow definition is read through a detached connection (M3-D5), so the test Workflow rows are committed and
//! then removed again ([`clean_up`], also at the start of a test). The test documents live in a transaction that is
//! rolled back, except those named `s15-*`.
//!
//! ```sh
//! KARAT_TEST_SITES=$PWD/var/sites-karat_m6s15 cargo test -p karat-doc --test m6s15_workflow_db
//! ```
//!
//! Without `KARAT_TEST_SITES` the tests are skipped.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::cache::CacheKind;
use karat_core::jobs::EnqueueRequest;
use karat_core::tx::TxEvent;
use karat_core::{Ctx, ExcType, FrappeError, RequestHead, SystemClock, Value};
use karat_doc::delete::{DeleteOpts, delete_doc};
use karat_doc::{DocState, lifecycle, submission_queue, workflow};
use serde_json::{Map, Value as Json, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The tests in this file use the same DocType and Workflow names; they run one at a time.
static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

const DT: &str = "KT Sub Hash";
/// `queue_in_background`.
const QUEUED: &str = "KT Queued Submit";
const WORKFLOW: &str = "S15 Alur";
const LIMITED: &str = "user_limited@example.com";
const SYSMGR: &str = "user_sysmgr@example.com";

/// Administrator `Ctx` in its own "process": a new [`karat_db::Sites`] has its own L1 cache and Redis subscription,
/// which live as long as the value is held.
async fn open_process() -> Option<(karat_db::Sites, Ctx)> {
    let sites = std::env::var("KARAT_TEST_SITES").ok()?;
    let sites = karat_db::Sites::new(PathBuf::from(sites));
    let site = sites.get("karat.localhost").await.unwrap();
    let ctx = ctx_on(site).await;
    Some((sites, ctx))
}

async fn ctx() -> Option<Ctx> {
    Some(open_process().await?.1)
}

async fn ctx_on(site: Arc<karat_core::Site>) -> Ctx {
    let ss = karat_db::singles::get_detached(&site, "System Settings")
        .await
        .unwrap();
    let mut ctx = Ctx::new(
        site,
        RequestHead::for_test("POST", "/api/method/x", &[]),
        Arc::new(SystemClock),
        ss,
    );
    karat_jobs::testing::install(&mut ctx, &karat_http::Registry::default());
    act_as(&mut ctx, "Administrator");
    ctx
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

fn act_as(ctx: &mut Ctx, user: &str) {
    ctx.set_user(user, Some("System User".into()));
}

async fn commit(ctx: &mut Ctx) {
    ctx.db.commit_and_chain().await.unwrap();
    ctx.flush_after_commit().await;
}

async fn sql(ctx: &mut Ctx, query: &str) -> Vec<karat_db::Row> {
    karat_db::sql(&mut ctx.db, query, &[]).await.unwrap()
}

async fn count(ctx: &mut Ctx, from: &str) -> i64 {
    match sql(ctx, &format!("SELECT COUNT(*) AS n FROM {from}")).await[0]["n"] {
        Value::Int(n) => n,
        ref other => panic!("{other:?}"),
    }
}

/// Remove all committed test rows and their cache, then commit.
async fn clean_up(ctx: &mut Ctx) {
    ctx.db.rollback_and_chain().await.unwrap();
    for q in [
        "DELETE FROM `tabWorkflow Document State` WHERE `parent` LIKE 'S15 Alur%'",
        "DELETE FROM `tabWorkflow Transition` WHERE `parent` LIKE 'S15 Alur%'",
        "DELETE FROM `tabWorkflow` WHERE `name` LIKE 'S15 Alur%'",
        "DELETE FROM `tabVersion` WHERE `ref_doctype` = 'Workflow' AND `docname` LIKE 'S15 Alur%'",
        "DELETE FROM `tabDeleted Document` WHERE `deleted_doctype` = 'Workflow' AND `deleted_name` LIKE 'S15 Alur%'",
        "DELETE FROM `tabComment` WHERE `reference_doctype` = 'Workflow' AND `subject` LIKE 'Workflow S15 Alur%'",
        "DELETE FROM `tabWorkflow State` WHERE `name` IN ('S15 Batal', 'S15 Lanjut')",
        "DELETE FROM `tabWebhook` WHERE `name` LIKE 's15-%'",
        "DELETE FROM `tabProperty Setter` WHERE `name` LIKE 's15-%'",
        "DELETE FROM `tabWorkflow Action Permitted Role` WHERE `parent` IN \
         (SELECT `name` FROM `tabWorkflow Action` WHERE `reference_name` LIKE 's15-%')",
        "DELETE FROM `tabWorkflow Action` WHERE `reference_name` LIKE 's15-%'",
        "DELETE FROM `tabSubmission Queue` WHERE `ref_docname` LIKE 's15-%'",
        "DELETE FROM `tabComment` WHERE `reference_name` LIKE 's15-%'",
        "DELETE FROM `tabKT Queued Submit` WHERE `name` LIKE 's15-%'",
    ] {
        karat_db::execute(&mut ctx.db, q, &[]).await.unwrap();
    }
    drop_cache(ctx).await;
}

/// Drop the cache of the DocTypes the tests use, then commit.
async fn drop_cache(ctx: &mut Ctx) {
    for dt in [DT, QUEUED, "User", "Workflow Action"] {
        karat_meta::cache::clear_doctype_cache(ctx, dt)
            .await
            .unwrap();
    }
    commit(ctx).await;
}

fn state(state: &str, doc_status: &str) -> Json {
    json!({"doctype": "Workflow Document State", "state": state, "doc_status": doc_status, "allow_edit": "System Manager"})
}

fn transition(state: &str, action: &str, next: &str, role: &str, own: i64) -> Json {
    json!({"doctype": "Workflow Transition", "state": state, "action": action, "next_state": next, "allowed": role,
           "allow_self_approval": own})
}

/// An active Workflow document on `doctype` with its state in the field `title`.
fn workflow_doc(name: &str, doctype: &str, states: &[Json], transitions: &[Json]) -> Json {
    json!({"doctype": "Workflow", "workflow_name": name, "document_type": doctype, "is_active": 1,
           "workflow_state_field": "title", "states": states, "transitions": transitions})
}

/// The full flow: KT User rejects and submits for approval again, System Manager approves and cancels.
fn full_workflow() -> Json {
    workflow_doc(
        WORKFLOW,
        DT,
        &[
            state("Pending", "0"),
            state("Rejected", "0"),
            state("Approved", "1"),
            state("S15 Batal", "2"),
        ],
        &[
            transition("Pending", "Approve", "Approved", "System Manager", 0),
            transition("Pending", "Reject", "Rejected", "KT User", 0),
            transition("Rejected", "Review", "Pending", "KT User", 1),
            transition("Approved", "Review", "S15 Batal", "System Manager", 0),
        ],
    )
}

async fn saved(ctx: &mut Ctx, doc: Json) -> Result<DocState, FrappeError> {
    let Json::Object(doc) = doc else {
        panic!("not an object")
    };
    let mut st = DocState::from_dict(ctx, doc).await?;
    lifecycle::insert(ctx, &mut st).await?;
    Ok(st)
}

/// Install one Workflow (after [`clean_up`]) and commit.
async fn install(ctx: &mut Ctx, doc: Json) {
    clean_up(ctx).await;
    for state in ["S15 Lanjut", "S15 Batal"] {
        let doc = json!({"doctype": "Workflow State", "workflow_state_name": state});
        saved(ctx, doc).await.unwrap();
    }
    saved(ctx, doc).await.unwrap();
    commit(ctx).await;
}

/// Change columns of the test Workflow directly in the DB, like a site that comes from Frappe, then drop the cache.
async fn change(ctx: &mut Ctx, update: &str) {
    karat_db::execute(&mut ctx.db, update, &[]).await.unwrap();
    drop_cache(ctx).await;
}

async fn load_state(ctx: &mut Ctx, doctype: &str, name: &Value) -> DocState {
    let loaded = karat_doc::get_doc(ctx, doctype, karat_doc::pyval::as_str(name).unwrap(), false)
        .await
        .unwrap()
        .unwrap();
    DocState::from_loaded(loaded.doc, loaded.metas)
}

/// A new document owned by `owner` that is already in `state` (the column is set directly), reloaded.
async fn document(ctx: &mut Ctx, owner: &str, state: &str, docstatus: i64) -> DocState {
    let user = ctx.user.clone();
    act_as(ctx, owner);
    let st = saved(ctx, json!({"doctype": DT, "title": "Pending"}))
        .await
        .unwrap();
    let name = st.doc.get("name").cloned().unwrap();
    karat_db::execute(
        &mut ctx.db,
        "UPDATE `tabKT Sub Hash` SET `title` = ?, `docstatus` = ? WHERE `name` = ?",
        &[Value::from(state), Value::Int(docstatus), name.clone()],
    )
    .await
    .unwrap();
    act_as(ctx, &user);
    load_state(ctx, DT, &name).await
}

/// The stored `title` and `docstatus`.
async fn stored(ctx: &mut Ctx, st: &DocState) -> (String, i64) {
    let name = st.doc.get("name").cloned().unwrap();
    let doctype = st.doc.doctype.clone();
    let st = load_state(ctx, &doctype, &name).await;
    (
        karat_doc::pyval::cstr(st.doc.get("title").unwrap()),
        st.doc.docstatus(),
    )
}

fn s(title: &str, docstatus: i64) -> (String, i64) {
    (title.to_owned(), docstatus)
}

#[track_caller]
fn assert_err(res: Result<(), FrappeError>, exc: ExcType, needle: &str) {
    let err = res.unwrap_err();
    assert_eq!(err.exc, exc, "{err:?}");
    assert!(err.message.contains(needle), "{err:?}");
}

const FORBIDDEN: &str = "Workflow State transition not allowed from";
const SELF_APPROVAL: &str = "Self approval is not allowed";

/// Saving a draft that changes the state (DEV-68): needs a transition whose role the user holds, and approval of one's
/// own document.
#[tokio::test]
async fn save_that_changes_state() {
    let _g = SERIAL.lock().await;
    let mut ctx = db_ctx!();
    install(&mut ctx, full_workflow()).await;

    // (user, document owner, stored state, new state, error)
    let perm = Some((ExcType::WorkflowPermissionError, FORBIDDEN));
    let own = Some((ExcType::ValidationError, SELF_APPROVAL));
    for (user, owner, from, to, expected) in [
        // Role and approval are sufficient.
        (SYSMGR, LIMITED, "Pending", "Rejected", None),
        // Own document without `allow_self_approval`.
        (SYSMGR, SYSMGR, "Pending", "Rejected", own),
        (LIMITED, LIMITED, "Pending", "Rejected", own),
        // Own document with `allow_self_approval`.
        (LIMITED, LIMITED, "Rejected", "Pending", None),
        // Administrator may approve their own document.
        (
            "Administrator",
            "Administrator",
            "Pending",
            "Rejected",
            None,
        ),
        // The transition exists, its role is not held.
        (LIMITED, SYSMGR, "Pending", "Approved", perm),
        // No transition exists.
        (SYSMGR, LIMITED, "Rejected", "Approved", perm),
        // The state does not change: no transition is needed.
        (LIMITED, LIMITED, "Rejected", "Rejected", None),
    ] {
        let label = format!("{user} {owner} {from} {to}");
        let mut st = document(&mut ctx, owner, from, 0).await;
        act_as(&mut ctx, user);
        st.doc.set("title", to);
        let res = lifecycle::save(&mut ctx, &mut st).await;
        match expected {
            None => {
                res.unwrap_or_else(|e| panic!("{label}: {e:?}"));
                assert_eq!(stored(&mut ctx, &st).await, s(to, 0), "{label}");
            }
            Some((exc, needle)) => {
                assert_err(res, exc, needle);
                assert_eq!(stored(&mut ctx, &st).await, s(from, 0), "{label}");
            }
        }
        act_as(&mut ctx, "Administrator");
    }

    // A new document only starts from the first state, whoever the user is.
    for user in [LIMITED, "Administrator"] {
        act_as(&mut ctx, user);
        let res = saved(&mut ctx, json!({"doctype": DT, "title": "Rejected"})).await;
        assert_err(res.map(|_| ()), ExcType::WorkflowPermissionError, FORBIDDEN);
    }
    // A stored state that the Workflow does not know.
    act_as(&mut ctx, "Administrator");
    let mut st = document(&mut ctx, LIMITED, "Hilang", 0).await;
    let res = lifecycle::save(&mut ctx, &mut st).await;
    assert_err(
        res,
        ExcType::ValidationError,
        "is not a valid Workflow State",
    );
    clean_up(&mut ctx).await;
}

/// A plain submit that makes the Workflow set the submitted state (DEV-68) and a plain cancel (DEV-95): both need the
/// same transition as `apply_workflow`.
#[tokio::test]
async fn plain_submit_and_cancel() {
    let _g = SERIAL.lock().await;
    let mut ctx = db_ctx!();
    install(&mut ctx, full_workflow()).await;
    let perm = Some((ExcType::WorkflowPermissionError, FORBIDDEN));
    let own = Some((ExcType::ValidationError, SELF_APPROVAL));

    for (user, owner, from, expected) in [
        (SYSMGR, LIMITED, "Pending", None),
        ("Administrator", "Administrator", "Pending", None),
        (SYSMGR, SYSMGR, "Pending", own),
        (LIMITED, LIMITED, "Pending", perm),
        (LIMITED, SYSMGR, "Pending", perm),
        (SYSMGR, LIMITED, "Rejected", perm),
    ] {
        let label = format!("submit {user} {owner} {from}");
        let mut st = document(&mut ctx, owner, from, 0).await;
        act_as(&mut ctx, user);
        let res = lifecycle::submit(&mut ctx, &mut st).await;
        match expected {
            None => {
                res.unwrap_or_else(|e| panic!("{label}: {e:?}"));
                assert_eq!(stored(&mut ctx, &st).await, s("Approved", 1), "{label}");
            }
            Some((exc, needle)) => {
                assert_err(res, exc, needle);
                assert_eq!(stored(&mut ctx, &st).await, s(from, 0), "{label}");
            }
        }
        act_as(&mut ctx, "Administrator");
    }

    // (user, owner, stored state, state in the request, error); a cancel that succeeds does not change the state by
    // itself.
    for (user, owner, from, to, expected) in [
        (SYSMGR, LIMITED, "Approved", "Approved", None),
        (SYSMGR, LIMITED, "Approved", "S15 Batal", None),
        (
            "Administrator",
            "Administrator",
            "Approved",
            "Approved",
            None,
        ),
        (SYSMGR, SYSMGR, "Approved", "Approved", own),
        (LIMITED, LIMITED, "Approved", "Approved", perm),
        (LIMITED, SYSMGR, "Approved", "S15 Batal", perm),
        // The state in the request must be the cancelled state of that transition.
        (SYSMGR, LIMITED, "Approved", "Rejected", perm),
        // From a state without a cancel transition.
        (SYSMGR, LIMITED, "Rejected", "Rejected", perm),
        (SYSMGR, LIMITED, "Rejected", "Approved", perm),
    ] {
        let label = format!("cancel {user} {owner} {from} {to}");
        let mut st = document(&mut ctx, owner, from, 1).await;
        act_as(&mut ctx, user);
        st.doc.set("title", to);
        let res = lifecycle::cancel(&mut ctx, &mut st).await;
        match expected {
            None => {
                res.unwrap_or_else(|e| panic!("{label}: {e:?}"));
                assert_eq!(stored(&mut ctx, &st).await, s(to, 2), "{label}");
            }
            Some((exc, needle)) => {
                assert_err(res, exc, needle);
                assert_eq!(stored(&mut ctx, &st).await, s(from, 1), "{label}");
            }
        }
        act_as(&mut ctx, "Administrator");
    }
    clean_up(&mut ctx).await;
}

/// A state field with permlevel 1 that the user may not write: what the client sends is reset to the DB value before
/// the cancel rule (DEV-95) is evaluated, so a field that was not sent or a false value is not a state change.
#[tokio::test]
async fn cancel_with_permlevel_state() {
    let _g = SERIAL.lock().await;
    let mut ctx = db_ctx!();
    install(&mut ctx, full_workflow()).await;
    change(
        &mut ctx,
        "INSERT INTO `tabProperty Setter` (`name`, `creation`, `modified`, `owner`, `modified_by`, `doctype_or_field`, \
         `doc_type`, `field_name`, `property`, `property_type`, `value`) VALUES ('s15-permlevel', NOW(6), NOW(6), \
         'Administrator', 'Administrator', 'DocField', 'KT Sub Hash', 'title', 'permlevel', 'Int', '1')",
    )
    .await;

    for (user, title, expected) in [
        (SYSMGR, None, None),
        (SYSMGR, Some("Rejected"), None),
        // Without the role of the cancel transition it is still rejected.
        (LIMITED, None, Some(FORBIDDEN)),
        (LIMITED, Some("S15 Batal"), Some(FORBIDDEN)),
    ] {
        let label = format!("{user} {title:?}");
        let st = document(&mut ctx, "Administrator", "Approved", 1).await;
        let mut doc = json!({"doctype": DT, "docstatus": 1});
        for key in ["name", "modified"] {
            doc[key] = json!(karat_doc::pyval::cstr(st.doc.get(key).unwrap()));
        }
        if let Some(title) = title {
            doc["title"] = json!(title);
        }
        let Json::Object(doc) = doc else {
            unreachable!()
        };
        let mut client = DocState::from_dict(&mut ctx, doc).await.unwrap();
        act_as(&mut ctx, user);
        let res = lifecycle::cancel(&mut ctx, &mut client).await;
        match expected {
            None => {
                res.unwrap_or_else(|e| panic!("{label}: {e:?}"));
                assert_eq!(stored(&mut ctx, &st).await, s("Approved", 2), "{label}");
            }
            Some(needle) => {
                assert_err(res, ExcType::WorkflowPermissionError, needle);
                assert_eq!(stored(&mut ctx, &st).await, s("Approved", 1), "{label}");
            }
        }
        act_as(&mut ctx, "Administrator");
    }
    clean_up(&mut ctx).await;
}

/// A Workflow without a transition to a submitted or cancelled state: submit and cancel use the DocType permission. A
/// cancel that also changes the state is still rejected (DEV-95).
#[tokio::test]
async fn without_submit_and_cancel_transitions() {
    let _g = SERIAL.lock().await;
    let mut ctx = db_ctx!();
    let doc = workflow_doc(
        WORKFLOW,
        DT,
        &[
            state("Pending", "0"),
            state("Rejected", "0"),
            state("Approved", "1"),
            state("S15 Batal", "2"),
        ],
        &[transition(
            "Pending",
            "Reject",
            "Rejected",
            "System Manager",
            0,
        )],
    );
    install(&mut ctx, doc).await;
    assert!(workflow::can_cancel_document(&mut ctx, DT).await.unwrap());
    let mut st = document(&mut ctx, LIMITED, "Pending", 0).await;
    act_as(&mut ctx, LIMITED);
    lifecycle::submit(&mut ctx, &mut st).await.unwrap();
    assert_eq!(stored(&mut ctx, &st).await, s("Approved", 1));
    st.doc.set("title", "Pending");
    let res = lifecycle::cancel(&mut ctx, &mut st).await;
    assert_err(res, ExcType::WorkflowPermissionError, FORBIDDEN);
    assert_eq!(stored(&mut ctx, &st).await, s("Approved", 1));
    let name = st.doc.get("name").cloned().unwrap();
    let mut st = load_state(&mut ctx, DT, &name).await;
    lifecycle::cancel(&mut ctx, &mut st).await.unwrap();
    assert_eq!(stored(&mut ctx, &st).await, s("Approved", 2));
    clean_up(&mut ctx).await;
}

/// `run_workflow_transition`: the checks are the same for REST, Desk, and bulk because all of them go through here.
#[tokio::test]
async fn run_transition() {
    let _g = SERIAL.lock().await;
    let mut ctx = db_ctx!();
    install(&mut ctx, full_workflow()).await;
    assert!(!workflow::can_cancel_document(&mut ctx, DT).await.unwrap());

    let not_valid = "Not a valid Workflow Action";
    let wrong = Some((ExcType::WorkflowTransitionError, not_valid));
    let own = Some((ExcType::ValidationError, SELF_APPROVAL));
    for (user, owner, (from, docstatus), action, expected, ending) in [
        (
            SYSMGR,
            LIMITED,
            ("Pending", 0),
            "Approve",
            None,
            s("Approved", 1),
        ),
        (
            SYSMGR,
            SYSMGR,
            ("Pending", 0),
            "Approve",
            own,
            s("Pending", 0),
        ),
        (
            LIMITED,
            LIMITED,
            ("Pending", 0),
            "Approve",
            wrong,
            s("Pending", 0),
        ),
        (
            SYSMGR,
            LIMITED,
            ("Rejected", 0),
            "Approve",
            wrong,
            s("Rejected", 0),
        ),
        (
            LIMITED,
            LIMITED,
            ("Rejected", 0),
            "Review",
            None,
            s("Pending", 0),
        ),
        (
            SYSMGR,
            LIMITED,
            ("Approved", 1),
            "Review",
            None,
            s("S15 Batal", 2),
        ),
        (
            SYSMGR,
            SYSMGR,
            ("Approved", 1),
            "Review",
            own,
            s("Approved", 1),
        ),
        (
            LIMITED,
            LIMITED,
            ("Approved", 1),
            "Review",
            wrong,
            s("Approved", 1),
        ),
    ] {
        let label = format!("{user} {owner} {from} {action}");
        let mut st = document(&mut ctx, owner, from, docstatus).await;
        let comments = format!(
            "tabComment WHERE comment_type = 'Workflow' AND reference_name = '{}'",
            karat_doc::pyval::cstr(st.doc.get("name").unwrap())
        );
        act_as(&mut ctx, user);
        let res = workflow::run_workflow_transition(&mut ctx, &mut st, action).await;
        match expected {
            None => {
                res.unwrap_or_else(|e| panic!("{label}: {e:?}"));
                assert_eq!(count(&mut ctx, &comments).await, 1, "{label}");
            }
            Some((exc, needle)) => {
                assert_err(res, exc, needle);
                assert_eq!(count(&mut ctx, &comments).await, 0, "{label}");
            }
        }
        assert_eq!(stored(&mut ctx, &st).await, ending, "{label}");
        act_as(&mut ctx, "Administrator");
    }

    // Two transitions with the same action whose roles the user both holds: the last one is run.
    ctx.db.rollback_and_chain().await.unwrap();
    change(
        &mut ctx,
        "UPDATE `tabWorkflow Transition` SET `action` = 'Approve' WHERE `parent` = 'S15 Alur' AND `action` = 'Reject'",
    )
    .await;
    let mut st = document(&mut ctx, LIMITED, "Pending", 0).await;
    act_as(&mut ctx, SYSMGR);
    workflow::run_workflow_transition(&mut ctx, &mut st, "Approve")
        .await
        .unwrap();
    assert_eq!(stored(&mut ctx, &st).await, s("Rejected", 0));
    act_as(&mut ctx, "Administrator");
    clean_up(&mut ctx).await;
}

/// A Workflow Action is only readable by holders of a role in its `permitted_roles`
/// (`workflow_action.py:has_permission`).
#[tokio::test]
async fn workflow_action_permission() {
    let _g = SERIAL.lock().await;
    let mut ctx = db_ctx!();
    let mut doc = full_workflow();
    let second = transition("Pending", "Review", "Rejected", "Administrator", 0);
    doc["transitions"].as_array_mut().unwrap().push(second);
    install(&mut ctx, doc).await;
    let st = document(&mut ctx, LIMITED, "Pending", 0).await;
    let name = karat_doc::pyval::cstr(st.doc.get("name").unwrap());
    // Inserting a document creates one Workflow Action for all roles of the transitions from Pending.
    let rows = sql(
        &mut ctx,
        &format!("SELECT `name` FROM `tabWorkflow Action` WHERE `reference_name` = '{name}' AND `status` = 'Open'"),
    )
    .await;
    assert_eq!(rows.len(), 1);
    let action = karat_doc::pyval::cstr(&rows[0]["name"]);
    let roles = format!("`tabWorkflow Action Permitted Role` WHERE `parent` = '{action}'");
    let found = sql(
        &mut ctx,
        &format!("SELECT `role` FROM {roles} ORDER BY `idx`"),
    )
    .await;
    let found: Vec<String> = found
        .iter()
        .map(|r| karat_doc::pyval::cstr(&r["role"]))
        .collect();
    assert_eq!(found, ["System Manager", "KT User", "Administrator"]);
    karat_db::execute(
        &mut ctx.db,
        &format!("DELETE FROM {roles} AND `role` = 'KT User'"),
        &[],
    )
    .await
    .unwrap();
    let doc = load_state(&mut ctx, "Workflow Action", &rows[0]["name"])
        .await
        .doc;
    for (user, allowed) in [("Administrator", true), (SYSMGR, true), (LIMITED, false)] {
        act_as(&mut ctx, user);
        let res = karat_perm::check_permission(&mut ctx, &doc, "read").await;
        assert_eq!(res.is_ok(), allowed, "{user}: {res:?}");
    }
    // The completed action is recorded for the role the user holds, not another role whose transition leads to the same
    // state.
    act_as(&mut ctx, "Administrator");
    let mut st = document(&mut ctx, LIMITED, "Pending", 0).await;
    act_as(&mut ctx, SYSMGR);
    workflow::run_workflow_transition(&mut ctx, &mut st, "Reject")
        .await
        .unwrap();
    let name = karat_doc::pyval::cstr(st.doc.get("name").unwrap());
    let done = format!(
        "`tabWorkflow Action` WHERE `reference_name` = '{name}' AND `status` = 'Completed' \
         AND `completed_by` = '{SYSMGR}' AND `completed_by_role` = 'KT User'"
    );
    assert_eq!(count(&mut ctx, &done).await, 1);
    act_as(&mut ctx, "Administrator");
    clean_up(&mut ctx).await;
}

#[track_caller]
fn assert_d4(res: Result<(), FrappeError>, needle: &str) {
    let err = res.unwrap_err();
    assert_eq!(err.exc, ExcType::NotImplementedError, "{err:?}");
    assert!(err.message.contains(needle), "{err:?}");
}

/// S-DOC-24: an active Workflow with a part that is not ported yet is rejected before the first write, when its
/// document is saved and when the Workflow itself is saved.
#[tokio::test]
async fn parts_not_yet_ported() {
    let _g = SERIAL.lock().await;
    let mut ctx = db_ctx!();
    install(&mut ctx, full_workflow()).await;

    // Saving the Workflow. `set_active` has not run yet: the old Workflow stays active, there are no new rows.
    let mut second = full_workflow();
    second["workflow_name"] = json!("S15 Alur Kedua");
    second["transitions"][0]["condition"] = json!("doc.amount > 10");
    let now_active = "`tabWorkflow` WHERE `name` LIKE 'S15 Alur%' AND `is_active` = 1";
    ctx.db.start_recording();
    let res = saved(&mut ctx, second.clone()).await.map(|_| ());
    assert_eq!(writes(&ctx.db.stop_recording()), [""; 0]);
    assert_d4(res, "transition with a condition");
    assert_eq!(count(&mut ctx, now_active).await, 1);
    // An inactive one may be saved: no document uses it yet. Except `condition`: a filled Code field with the Python
    // option is rejected by S-DOC-14 on every save, active or not.
    second["transitions"][0]["condition"] = json!("");
    second["send_email_alert"] = json!(1);
    second["states"][0]["send_email"] = json!(1);
    let res = saved(&mut ctx, second.clone()).await.map(|_| ());
    assert_d4(res, "email workflow");
    ctx.db.rollback_and_chain().await.unwrap();
    second["is_active"] = json!(0);
    saved(&mut ctx, second).await.unwrap();
    ctx.db.rollback_and_chain().await.unwrap();

    // A site that comes from Frappe: the definition is already in the DB.
    change(
        &mut ctx,
        "UPDATE `tabWorkflow Transition` SET `condition` = 'doc.amount > 10' \
         WHERE `parent` = 'S15 Alur' AND `action` = 'Approve'",
    )
    .await;
    let what = "transition with a condition";
    ctx.db.start_recording();
    let res = saved(&mut ctx, json!({"doctype": DT, "title": "Pending"})).await;
    assert_d4(res.map(|_| ()), what);
    assert_eq!(writes(&ctx.db.stop_recording()), [""; 0]);

    let draft = insert_row(&mut ctx, DT, "s15-draf", "Pending", 0).await;
    let submitted = insert_row(&mut ctx, DT, "s15-kirim", "Approved", 1).await;
    act_as(&mut ctx, SYSMGR);
    ctx.db.start_recording();
    let mut st = load_state(&mut ctx, DT, &draft).await;
    assert_d4(lifecycle::save(&mut ctx, &mut st).await, what);
    let mut st = load_state(&mut ctx, DT, &draft).await;
    assert_d4(lifecycle::submit(&mut ctx, &mut st).await, what);
    let mut st = load_state(&mut ctx, DT, &draft).await;
    let res = workflow::run_workflow_transition(&mut ctx, &mut st, "Reject").await;
    assert_d4(res, what);
    let doc = load_state(&mut ctx, DT, &draft).await.doc;
    let res = workflow::get_transitions(&mut ctx, &doc, false).await;
    assert_d4(res.map(|_| ()), what);
    let mut st = load_state(&mut ctx, DT, &submitted).await;
    assert_d4(lifecycle::cancel(&mut ctx, &mut st).await, what);
    assert_eq!(writes(&ctx.db.stop_recording()), [""; 0]);
    // A transition with a condition that the user does not hold is not evaluated, as upstream.
    act_as(&mut ctx, LIMITED);
    let found = workflow::get_transitions(&mut ctx, &doc, false)
        .await
        .unwrap();
    assert_eq!(found.len(), 1);
    // Deleting a document does not use that part.
    act_as(&mut ctx, "Administrator");
    delete_doc(&mut ctx, DT, &draft, &DeleteOpts::default())
        .await
        .unwrap();
    clean_up(&mut ctx).await;
}

/// All recorded queries, including those through a detached connection.
fn query(events: &[TxEvent]) -> Vec<String> {
    events
        .iter()
        .filter_map(|e| match e {
            TxEvent::Statement { sql, .. } | TxEvent::Detached { sql } => {
                Some(sql.trim().to_owned())
            }
            _ => None,
        })
        .collect()
}

/// Queries that change data in the request transaction.
fn writes(events: &[TxEvent]) -> Vec<&str> {
    events
        .iter()
        .filter_map(|e| match e {
            TxEvent::Statement { sql, write: true } => Some(sql.as_str()),
            _ => None,
        })
        .collect()
}

/// A document row directly in the DB, without the lifecycle.
async fn insert_row(
    ctx: &mut Ctx,
    doctype: &str,
    name: &str,
    state: &str,
    docstatus: i64,
) -> Value {
    karat_db::execute(
        &mut ctx.db,
        &format!(
            "INSERT INTO `tab{doctype}` (`name`, `creation`, `modified`, `owner`, `modified_by`, `title`, `docstatus`) \
             VALUES (?, NOW(6), NOW(6), 'Administrator', 'Administrator', ?, ?)"
        ),
        &[Value::from(name), Value::from(state), Value::Int(docstatus)],
    )
    .await
    .unwrap();
    Value::from(name)
}

/// S-DOC-27: transition tasks. A synchronous Server Script is answered with 403 like Frappe with Server Script off;
/// Webhook and asynchronous tasks are D-4; both before the first write.
#[tokio::test]
async fn transition_tasks() {
    let _g = SERIAL.lock().await;
    let mut ctx = db_ctx!();
    install(&mut ctx, full_workflow()).await;
    change(
        &mut ctx,
        "UPDATE `tabWorkflow Transition` SET `transition_tasks` = 'S15 Tugas' \
         WHERE `parent` = 'S15 Alur' AND `action` = 'Approve'",
    )
    .await;
    for q in [
        "INSERT INTO `tabServer Script` (`name`, `script_type`, `script`, `disabled`) VALUES \
         ('s15-tugas', 'Workflow Task', 'pass', 0), ('s15-api', 'API', 'pass', 0)",
        "INSERT INTO `tabWebhook` (`name`, `webhook_doctype`, `enabled`) VALUES ('s15-kait', 'Note', 0)",
    ] {
        karat_db::execute(&mut ctx.db, q, &[]).await.unwrap();
    }
    type TransitionTask<'a> = &'a [(&'a str, &'a str, i64, i64)];
    let case: &[(TransitionTask<'_>, Option<(ExcType, &str)>)] = &[
        (&[], None),
        // Disabled ones are not run.
        (&[("Webhook", "s15-kait", 0, 0)], None),
        (
            &[("Server Script", "s15-tugas", 0, 1)],
            Some((ExcType::ServerScriptNotEnabled, "")),
        ),
        (
            &[("Server Script", "s15-api", 0, 1)],
            Some((ExcType::DoesNotExistError, "")),
        ),
        (
            &[("Server Script", "s15-hilang", 0, 1)],
            Some((ExcType::DoesNotExistError, "s15-hilang")),
        ),
        (
            &[("tidak.ada", "", 0, 1)],
            Some((
                ExcType::ValidationError,
                "There is no task called \"tidak.ada\"",
            )),
        ),
        (
            &[("Webhook", "s15-kait", 0, 1)],
            Some((ExcType::NotImplementedError, "Webhook s15-kait")),
        ),
        (
            &[("Server Script", "s15-tugas", 1, 1)],
            Some((ExcType::NotImplementedError, "Server Script s15-tugas")),
        ),
        // The synchronous ones run first.
        (
            &[
                ("Webhook", "s15-kait", 1, 1),
                ("Server Script", "s15-tugas", 0, 1),
            ],
            Some((ExcType::ServerScriptNotEnabled, "")),
        ),
    ];
    for (rows, expected) in case {
        karat_db::execute(
            &mut ctx.db,
            "DELETE FROM `tabWorkflow Transition Task`",
            &[],
        )
        .await
        .unwrap();
        for (idx, (task, link, asynchronous, enabled)) in rows.iter().enumerate() {
            karat_db::execute(
                &mut ctx.db,
                "INSERT INTO `tabWorkflow Transition Task` (`name`, `parent`, `parenttype`, `parentfield`, `idx`, \
                 `task`, `link`, `asynchronous`, `enabled`) VALUES (?, 'S15 Tugas', 'Workflow Transition Tasks', \
                 'tasks', ?, ?, ?, ?, ?)",
                &[
                    Value::from(format!("s15-t{idx}").as_str()),
                    Value::Int(i64::try_from(idx).unwrap() + 1),
                    Value::from(*task),
                    Value::from(*link),
                    Value::Int(*asynchronous),
                    Value::Int(*enabled),
                ],
            )
            .await
            .unwrap();
        }
        let mut st = document(&mut ctx, LIMITED, "Pending", 0).await;
        ctx.db.start_recording();
        let res = workflow::run_workflow_transition(&mut ctx, &mut st, "Approve").await;
        let recording = ctx.db.stop_recording();
        match expected {
            None => {
                res.unwrap_or_else(|e| panic!("{rows:?}: {e:?}"));
                assert_eq!(stored(&mut ctx, &st).await, s("Approved", 1));
            }
            Some((exc, needle)) => {
                assert_err(res, *exc, needle);
                assert_eq!(writes(&recording), [""; 0], "{rows:?}");
            }
        }
    }
    clean_up(&mut ctx).await;
}

/// Two workers hold the same Submission Queue job (the lease expired while the job was running, DEV-47): the result
/// that is committed first is not overwritten by the `Failed` of the slower one.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn submission_queue_result_of_other_worker() {
    let _g = SERIAL.lock().await;
    let mut ctx = db_ctx!();
    let mut another = db_ctx!();
    let mut intip = db_ctx!();
    let dir = std::env::temp_dir().join(format!("karat-m6s15-lain-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("karat.localhost/locks")).unwrap();
    ctx.ext.insert(Arc::new(karat_http::ServerPaths {
        apps: karat_core::AppFiles::new(dir.join("apps")),
        assets: dir.join("assets").into(),
        sites: dir.clone(),
    }));
    let mut reg = karat_http::Registry::default();
    karat_doc::submission_queue::register_http(&mut reg);
    karat_jobs::testing::install(&mut ctx, &reg);
    let name = insert_row(&mut ctx, QUEUED, "s15-antre-lain", "Pending", 0).await;
    let st = load_state(&mut ctx, QUEUED, &name).await;
    let payload = submission_queue::doc_payload(&st.doc);
    let insert_doc = "INSERT INTO `tabSubmission Queue` (`name`, `creation`, `modified`, `owner`, `modified_by`, `status`, \
                 `ref_doctype`, `ref_docname`) VALUES ('s15-sq-lain', NOW(6), NOW(6), 'Administrator', \
                 'Administrator', 'Queued', 'KT Queued Submit', 's15-antre-lain')";
    change(&mut ctx, insert_doc).await;
    commit(&mut ctx).await;

    // `another` is submitting: its document is locked, its result is not committed yet.
    let key = "SELECT `name` FROM `tabKT Queued Submit` WHERE `name` = 's15-antre-lain' FOR UPDATE";
    sql(&mut another, key).await;
    let mut job = EnqueueRequest::new(submission_queue::EXECUTE_ACTION);
    job.enqueue_after_commit = true;
    job.kwargs = Map::from_iter([
        ("__doctype".into(), json!(submission_queue::DOCTYPE)),
        ("__name".into(), json!("s15-sq-lain")),
        (
            "__action".into(),
            json!(submission_queue::BACKGROUND_SUBMISSION),
        ),
        ("to_be_queued_doc".into(), payload),
        ("action_for_queuing".into(), json!("Submit")),
    ]);
    ctx.enqueue(job).await.unwrap();
    commit(&mut ctx).await;
    let winner = async {
        // Read on a third connection without a lock: a locking read would hold up the job's `job_id` write.
        let start = "`tabSubmission Queue` WHERE `name` = 's15-sq-lain' AND `job_id` IS NOT NULL";
        let limit = Instant::now() + Duration::from_secs(10);
        while count(&mut intip, start).await == 0 {
            assert!(Instant::now() < limit, "the job did not start");
            tokio::time::sleep(Duration::from_millis(20)).await;
            intip.db.rollback_and_chain().await.unwrap();
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
        for q in [
            "UPDATE `tabKT Queued Submit` SET `docstatus` = 1, `modified` = NOW(6) WHERE `name` = 's15-antre-lain'",
            "UPDATE `tabSubmission Queue` SET `status` = 'Finished' WHERE `name` = 's15-sq-lain'",
        ] {
            karat_db::execute(&mut another.db, q, &[]).await.unwrap();
        }
        commit(&mut another).await;
    };
    let (total, ()) = tokio::join!(karat_jobs::testing::drain(&mut ctx), winner);
    assert_eq!(total.unwrap(), 1);
    ctx.db.rollback_and_chain().await.unwrap();
    let entry = sql(
        &mut ctx,
        "SELECT `status`, `exception` FROM `tabSubmission Queue` WHERE `name` = 's15-sq-lain'",
    )
    .await;
    assert_eq!(entry[0]["status"].to_json(), json!("Finished"));
    assert!(entry[0]["exception"].is_null(), "{:?}", entry[0]);
    clean_up(&mut ctx).await;
    let _ = std::fs::remove_dir_all(&dir);
}

/// DocType with `queue_in_background`: submit and cancel go through the Submission Queue while the scheduler is on,
/// directly when it is off. The job stores the target state of the transition (not the first submitted state) and
/// `update_field`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn submit_and_cancel_via_queue() {
    let _g = SERIAL.lock().await;
    let mut ctx = db_ctx!();
    let mut proceed = state("S15 Lanjut", "1");
    proceed["update_field"] = json!("amount");
    proceed["update_value"] = json!("7");
    let doc = workflow_doc(
        WORKFLOW,
        QUEUED,
        &[
            state("Pending", "0"),
            state("Approved", "1"),
            proceed,
            state("S15 Batal", "2"),
        ],
        &[
            transition("Pending", "Approve", "S15 Lanjut", "KT User", 0),
            transition("S15 Lanjut", "Review", "S15 Batal", "KT User", 0),
        ],
    );
    install(&mut ctx, doc).await;
    let dir = std::env::temp_dir().join(format!("karat-m6s15-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("karat.localhost/locks")).unwrap();
    ctx.ext.insert(Arc::new(karat_http::ServerPaths {
        apps: karat_core::AppFiles::new(dir.join("apps")),
        assets: dir.join("assets").into(),
        sites: dir.clone(),
    }));
    let mut reg = karat_http::Registry::default();
    karat_doc::submission_queue::register_http(&mut reg);
    karat_jobs::testing::install(&mut ctx, &reg);
    for enabled in [false, true] {
        let mut settings = (*ctx.system_settings).clone();
        let value = if enabled { "1" } else { "0" };
        settings
            .values
            .insert("enable_scheduler".into(), Some(value.into()));
        ctx.system_settings = Arc::new(settings);
        let item_name = format!("s15-antre-{value}");
        let name = insert_row(&mut ctx, QUEUED, &item_name, "Pending", 0).await;
        commit(&mut ctx).await;
        let queue = format!("`tabSubmission Queue` WHERE `ref_docname` = '{item_name}'");
        let comment_record = format!(
            "`tabComment` WHERE `comment_type` = 'Workflow' AND `reference_name` = '{item_name}'"
        );
        for (i, action, initial, ending) in [
            (1, "Approve", s("Pending", 0), s("S15 Lanjut", 1)),
            (2, "Review", s("S15 Lanjut", 1), s("S15 Batal", 2)),
        ] {
            let label = format!("{enabled} {action}");
            act_as(&mut ctx, LIMITED);
            let mut st = load_state(&mut ctx, QUEUED, &name).await;
            let before = submission_queue::doc_payload(&st.doc);
            workflow::run_workflow_transition(&mut ctx, &mut st, action)
                .await
                .unwrap();
            if enabled {
                assert_eq!(stored(&mut ctx, &st).await, initial, "{label}");
                commit(&mut ctx).await;
                assert_eq!(
                    karat_jobs::testing::drain(&mut ctx).await.unwrap(),
                    1,
                    "{label}"
                );
                ctx.db.rollback_and_chain().await.unwrap();
                let done = format!("{queue} AND `status` = 'Finished'");
                assert_eq!(count(&mut ctx, &done).await, i, "{label}");
                // The same job is repeated because the worker died before it recorded the job as finished (DEV-47): the
                // result is left alone.
                let ordered =
                    format!("SELECT `name` FROM {queue} ORDER BY `creation` DESC LIMIT 1");
                let entry = sql(&mut ctx, &ordered).await[0]["name"].to_json();
                let mut repeated = EnqueueRequest::new(submission_queue::EXECUTE_ACTION);
                repeated.enqueue_after_commit = true;
                repeated.kwargs = Map::from_iter([
                    ("__doctype".into(), json!(submission_queue::DOCTYPE)),
                    ("__name".into(), entry),
                    (
                        "__action".into(),
                        json!(submission_queue::BACKGROUND_SUBMISSION),
                    ),
                    ("to_be_queued_doc".into(), before),
                    ("action_for_queuing".into(), json!(action)),
                ]);
                ctx.enqueue(repeated).await.unwrap();
                commit(&mut ctx).await;
                assert_eq!(
                    karat_jobs::testing::drain(&mut ctx).await.unwrap(),
                    1,
                    "{label}"
                );
                ctx.db.rollback_and_chain().await.unwrap();
                assert_eq!(count(&mut ctx, &done).await, i, "{label}");
            }
            assert_eq!(stored(&mut ctx, &st).await, ending, "{label}");
            let amount = load_state(&mut ctx, QUEUED, &name)
                .await
                .doc
                .get("amount")
                .cloned();
            assert_eq!(amount.unwrap().to_json(), json!(7.0), "{label}");
            // The "Workflow" Comment is only written when the action is direct, as upstream.
            let (n_queued, n_comments) = if enabled { (i, 0) } else { (0, i) };
            assert_eq!(count(&mut ctx, &queue).await, n_queued, "{label}");
            assert_eq!(
                count(&mut ctx, &comment_record).await,
                n_comments,
                "{label}"
            );
        }
        act_as(&mut ctx, "Administrator");
    }

    // The scheduler is still on: approval of one's own document and D-4 are answered before the Submission Queue row is
    // written.
    let name = insert_row(&mut ctx, QUEUED, "s15-antre-sendiri", "Pending", 0).await;
    act_as(&mut ctx, LIMITED);
    let mut st = load_state(&mut ctx, QUEUED, &name).await;
    st.doc.set("owner", LIMITED);
    ctx.db.start_recording();
    let res = workflow::run_workflow_transition(&mut ctx, &mut st, "Approve").await;
    assert_err(res, ExcType::ValidationError, SELF_APPROVAL);
    assert_eq!(writes(&ctx.db.stop_recording()), [""; 0]);
    act_as(&mut ctx, "Administrator");
    change(
        &mut ctx,
        "UPDATE `tabWorkflow Document State` SET `evaluate_as_expression` = 1 \
         WHERE `parent` = 'S15 Alur' AND `state` = 'S15 Lanjut'",
    )
    .await;
    let name = insert_row(&mut ctx, QUEUED, "s15-antre-d4", "Pending", 0).await;
    act_as(&mut ctx, LIMITED);
    let mut st = load_state(&mut ctx, QUEUED, &name).await;
    ctx.db.start_recording();
    let res = workflow::run_workflow_transition(&mut ctx, &mut st, "Approve").await;
    assert_d4(res, "evaluate_as_expression");
    assert_eq!(writes(&ctx.db.stop_recording()), [""; 0]);
    act_as(&mut ctx, "Administrator");
    clean_up(&mut ctx).await;
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Saving a User that can reach a mid-way commit checks the Workflow Action insert first (K-M6-86), only when there is
/// an active Workflow for User.
#[tokio::test]
async fn user_save_precheck() {
    let _g = SERIAL.lock().await;
    let mut ctx = db_ctx!();
    let webhook = "INSERT INTO `tabWebhook` (`name`, `webhook_doctype`, `enabled`) VALUES ('s15-kait', 'Workflow Action', 1)";
    let workflow_doc = "INSERT INTO `tabWorkflow` (`name`, `creation`, `document_type`, `is_active`, `workflow_state_field`) \
                VALUES ('S15 Alur User', NOW(6), 'User', 1, 'bio')";
    for (entry, rejected) in [
        (&[webhook][..], false),
        (&[workflow_doc][..], false),
        (&[webhook, workflow_doc][..], true),
    ] {
        clean_up(&mut ctx).await;
        for q in entry {
            karat_db::execute(&mut ctx.db, q, &[]).await.unwrap();
        }
        drop_cache(&mut ctx).await;
        let writes = karat_doc::user::side_writes::SideWrites {
            user: LIMITED,
            enabled: 1,
            update: true,
            attach_files: false,
            extract_images: false,
        };
        let res = karat_doc::user::side_writes::precheck(&mut ctx, writes).await;
        if rejected {
            assert_d4(res, "saving Workflow Action");
        } else {
            res.unwrap();
        }
    }
    clean_up(&mut ctx).await;
}

/// The active Workflow of the test DocType according to the process of `ctx`, awaited until it equals `expected` (Redis
/// message).
async fn wait_for(ctx: &mut Ctx, expected: Option<(&str, usize)>) {
    let limit = Instant::now() + Duration::from_secs(5);
    loop {
        let wf = workflow::active(ctx, DT).await.unwrap();
        let found = wf.as_ref().map(|w| (w.name.as_str(), w.transitions.len()));
        if found == expected {
            return;
        }
        assert!(Instant::now() < limit, "{found:?}, expected {expected:?}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// A Workflow change in one process takes effect at once in another process that has already cached the old definition.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn two_process_cache() {
    let _g = SERIAL.lock().await;
    let (Some((_a, mut a)), Some((_b, mut b))) = (open_process().await, open_process().await)
    else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    clean_up(&mut a).await;
    wait_for(&mut b, None).await;

    install(&mut a, full_workflow()).await;
    wait_for(&mut a, Some((WORKFLOW, 4))).await;
    wait_for(&mut b, Some((WORKFLOW, 4))).await;

    let item_name = Value::from(WORKFLOW);
    let mut st = load_state(&mut a, "Workflow", &item_name).await;
    st.doc.children.get_mut("transitions").unwrap().pop();
    lifecycle::save(&mut a, &mut st).await.unwrap();
    commit(&mut a).await;
    wait_for(&mut b, Some((WORKFLOW, 3))).await;

    // Another active Workflow for the same DocType disables the old one (`set_active`).
    let mut second = full_workflow();
    second["workflow_name"] = json!("S15 Alur Kedua");
    saved(&mut a, second).await.unwrap();
    commit(&mut a).await;
    wait_for(&mut b, Some(("S15 Alur Kedua", 4))).await;

    let mut st = load_state(&mut a, "Workflow", &Value::from("S15 Alur Kedua")).await;
    st.doc.set("is_active", 0);
    lifecycle::save(&mut a, &mut st).await.unwrap();
    commit(&mut a).await;
    wait_for(&mut b, None).await;

    let mut st = load_state(&mut a, "Workflow", &item_name).await;
    st.doc.set("is_active", 1);
    lifecycle::save(&mut a, &mut st).await.unwrap();
    commit(&mut a).await;
    wait_for(&mut b, Some((WORKFLOW, 3))).await;
    delete_doc(&mut a, "Workflow", &item_name, &DeleteOpts::default())
        .await
        .unwrap();
    commit(&mut a).await;
    wait_for(&mut b, None).await;
    clean_up(&mut a).await;
}

/// K-M6-77 e: a Workflow change that is not committed yet only applies to the transaction of its writer. Other requests
/// in the same process keep using the committed definition, also after the writer has loaded its own.
#[tokio::test]
async fn uncommitted_changes_do_not_leak() {
    async fn role(ctx: &mut Ctx) -> Option<String> {
        let wf = workflow::active(ctx, DT).await.unwrap();
        wf.map(|w| w.transitions[0].allowed.clone())
    }
    let _g = SERIAL.lock().await;
    let mut ctx = db_ctx!();
    install(&mut ctx, full_workflow()).await;
    let mut another = ctx_on(ctx.site.clone()).await;
    for (update, writer) in [
        (
            "UPDATE `tabWorkflow Transition` SET `allowed` = 'Guest' WHERE `parent` = 'S15 Alur'",
            Some("Guest"),
        ),
        (
            "UPDATE `tabWorkflow` SET `is_active` = 0 WHERE `name` = 'S15 Alur'",
            None,
        ),
    ] {
        karat_db::execute(&mut ctx.db, update, &[]).await.unwrap();
        ctx.site.epochs.bump(CacheKind::Meta);
        assert_eq!(role(&mut ctx).await.as_deref(), writer);
        assert_eq!(role(&mut another).await.as_deref(), Some("System Manager"));
    }
    clean_up(&mut ctx).await;
}

/// A document without a Workflow: the cycle of insert, save, submit, cancel, and delete does not read the workflow
/// tables, also not through a detached connection. What remains existed before Workflow was ported: the configuration
/// guard (`GUARD_SQL`, once per DocType) and the site-wide dynamic link map on cancel
/// (`model/dynamic_links.py:get_dynamic_link_map`).
#[tokio::test]
async fn no_workflow_no_queries() {
    let _g = SERIAL.lock().await;
    let mut ctx = db_ctx!();
    clean_up(&mut ctx).await;
    for round in 0..2 {
        let mut n = Vec::new();
        let mut record = |ctx: &mut Ctx, step: &str| {
            let found = query(&ctx.db.stop_recording());
            let guard_queries = found
                .iter()
                .filter(|q| *q == karat_doc::guard::GUARD_SQL)
                .count();
            let another: Vec<&String> = found
                .iter()
                .filter(|q| q.contains("tabWorkflow") && *q != karat_doc::guard::GUARD_SQL)
                .filter(|q| !q.starts_with("select distinct `"))
                .collect();
            eprintln!(
                "{round} {step}: {} queries, {guard_queries} guards, {another:?}",
                found.len()
            );
            n.push((guard_queries, another.len()));
            ctx.db.start_recording();
        };
        ctx.db.start_recording();
        let mut st = saved(&mut ctx, json!({"doctype": DT, "title": "bebas"}))
            .await
            .unwrap();
        record(&mut ctx, "insert");
        st.doc.set("title", "bebas juga");
        lifecycle::save(&mut ctx, &mut st).await.unwrap();
        record(&mut ctx, "save");
        lifecycle::submit(&mut ctx, &mut st).await.unwrap();
        record(&mut ctx, "submit");
        lifecycle::cancel(&mut ctx, &mut st).await.unwrap();
        record(&mut ctx, "cancel");
        let name = st.doc.get("name").cloned().unwrap();
        delete_doc(&mut ctx, DT, &name, &DeleteOpts::default())
            .await
            .unwrap();
        record(&mut ctx, "deleting");
        let _ = ctx.db.stop_recording();
        assert_eq!(n.iter().map(|x| x.1).sum::<usize>(), 0);
        if round == 1 {
            assert_eq!(n.iter().map(|x| x.0).sum::<usize>(), 0);
        }
    }
    ctx.db.rollback_and_chain().await.unwrap();
}
