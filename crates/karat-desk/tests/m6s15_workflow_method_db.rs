//! M6 S15 (FR-DESK-11 without the evaluator): HTTP methods that change documents with a Workflow. Changing the
//! state field directly (`frappe.client.set_value`, `frappe.client.save`) and cancelling directly
//! (`frappe.client.cancel`) use the same checks as `apply_workflow` (DEV-68, DEV-95); `_bulk_workflow_action`
//! (`frappe/model/workflow.py`) commits or rolls back every document on its own, also when it stops midway because
//! of a D-4.
//!
//! ```sh
//! KARAT_TEST_SITES=$PWD/var/sites-karat_m6s15 cargo test -p karat-desk --test m6s15_workflow_method_db
//! ```
//!
//! Bulk actions commit, so the test rows (named `s15m-*`) and the test Workflow are removed at the start and the
//! end ([`clean_up`]). Without `KARAT_TEST_SITES` the tests are skipped.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::tx::TxEvent;
use karat_core::{Ctx, ExcType, FrappeError, RequestHead, SystemClock};
use karat_http::Registry;
use serde_json::{Map, Value as Json, json};
use std::path::PathBuf;
use std::sync::Arc;

/// All tests use the same DocType and Workflow.
static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

const DT: &str = "KT Sub Hash";
const WORKFLOW: &str = "S15 Massal";
const LIMITED: &str = "user_limited@example.com";
const SYSMGR: &str = "user_sysmgr@example.com";
const FORBIDDEN: &str = "Workflow State transition not allowed from";
const SELF_APPROVAL: &str = "Self approval is not allowed";

struct Fixture {
    ctx: Ctx,
    reg: Registry,
}

impl Fixture {
    async fn new() -> Option<Self> {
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
        let mut reg = Registry::new();
        karat_desk::register(&mut reg);
        karat_jobs::testing::install(&mut ctx, &reg);
        let mut u = Self { ctx, reg };
        u.act_as("Administrator");
        Some(u)
    }

    fn act_as(&mut self, user: &str) {
        self.ctx.set_user(user, Some("System User".into()));
    }

    async fn method(&mut self, name: &str, form: Json) -> Result<Option<Json>, FrappeError> {
        let spec = self.reg.get(name).unwrap().clone();
        let args = spec.bind(&object(form)).unwrap();
        (spec.handler)(&mut self.ctx, args).await
    }

    async fn sql(&mut self, query: &str) {
        karat_db::execute(&mut self.ctx.db, query, &[])
            .await
            .unwrap_or_else(|e| panic!("{query}: {e:?}"));
    }

    async fn text(&mut self, query: &str) -> Vec<String> {
        let rows = karat_db::sql(&mut self.ctx.db, query, &[]).await.unwrap();
        rows.iter()
            .map(|r| {
                let cells: Vec<String> = r.iter().map(|(_, v)| karat_doc::pyval::cstr(v)).collect();
                cells.join("|")
            })
            .collect()
    }

    async fn commit(&mut self) {
        self.ctx.db.commit_and_chain().await.unwrap();
        self.ctx.flush_after_commit().await;
    }

    async fn clean_up(&mut self) {
        self.ctx.db.rollback_and_chain().await.unwrap();
        for q in [
            "DELETE FROM `tabWorkflow Document State` WHERE `parent` = 'S15 Massal'",
            "DELETE FROM `tabWorkflow Transition` WHERE `parent` = 'S15 Massal'",
            "DELETE FROM `tabWorkflow` WHERE `name` = 'S15 Massal'",
            "DELETE FROM `tabWorkflow State` WHERE `name` = 'S15 Batal'",
            "DELETE FROM `tabWorkflow Transition Task` WHERE `parent` = 'S15 Massal Tugas'",
            "DELETE FROM `tabWebhook` WHERE `name` = 's15m-kait'",
            "DELETE FROM `tabWorkflow Action Permitted Role` WHERE `parent` IN \
             (SELECT `name` FROM `tabWorkflow Action` WHERE `reference_name` LIKE 's15m-%')",
            "DELETE FROM `tabWorkflow Action` WHERE `reference_name` LIKE 's15m-%'",
            "DELETE FROM `tabComment` WHERE `reference_name` LIKE 's15m-%'",
            "DELETE FROM `tabVersion` WHERE `docname` LIKE 's15m-%'",
            "DELETE FROM `tabError Log` WHERE `reference_doctype` = 'Workflow' AND `method` LIKE '%s15m-%'",
            "DELETE FROM `tabKT Sub Hash` WHERE `name` LIKE 's15m-%'",
        ] {
            self.sql(q).await;
        }
        karat_meta::cache::clear_doctype_cache(&mut self.ctx, DT)
            .await
            .unwrap();
        self.commit().await;
    }

    /// Install the test Workflow: KT User rejects, System Manager approves and cancels, all without self-approval of
    /// one's own documents. "Approve" from Rejected has a Webhook task (S-DOC-27, D-4).
    async fn install(&mut self) {
        self.clean_up().await;
        let state = |state: &str, doc_status: &str| json!({"state": state, "doc_status": doc_status, "allow_edit": "System Manager"});
        let transition = |state: &str, action: &str, next: &str, role: &str| json!({"state": state, "action": action, "next_state": next, "allowed": role, "allow_self_approval": 0});
        for doc in [
            json!({"doctype": "Workflow State", "workflow_state_name": "S15 Batal"}),
            json!({"doctype": "Workflow", "workflow_name": WORKFLOW, "document_type": DT, "is_active": 1,
            "workflow_state_field": "title",
            "states": [state("Pending", "0"), state("Rejected", "0"), state("Approved", "1"), state("S15 Batal", "2")],
            "transitions": [
                transition("Pending", "Approve", "Approved", "System Manager"),
                transition("Pending", "Reject", "Rejected", "KT User"),
                transition("Rejected", "Approve", "Approved", "System Manager"),
                transition("Approved", "Review", "S15 Batal", "System Manager"),
            ]}),
        ] {
            self.method("frappe.client.insert", json!({ "doc": doc }))
                .await
                .unwrap();
        }
        self.sql(
            "UPDATE `tabWorkflow Transition` SET `transition_tasks` = 'S15 Massal Tugas' \
             WHERE `parent` = 'S15 Massal' AND `state` = 'Rejected'",
        )
        .await;
        self.sql(
            "INSERT INTO `tabWebhook` (`name`, `webhook_doctype`, `enabled`) VALUES ('s15m-kait', 'Note', 0)",
        )
        .await;
        self.sql(
            "INSERT INTO `tabWorkflow Transition Task` (`name`, `parent`, `parenttype`, `parentfield`, `idx`, `task`, \
             `link`, `asynchronous`, `enabled`) VALUES ('s15m-tugas', 'S15 Massal Tugas', 'Workflow Transition Tasks', \
             'tasks', 1, 'Webhook', 's15m-kait', 0, 1)",
        )
        .await;
        karat_meta::cache::clear_doctype_cache(&mut self.ctx, DT)
            .await
            .unwrap();
        self.commit().await;
    }

    /// Document row written directly to the DB, already committed.
    async fn document(&mut self, name: &str, owner: &str, state: &str, docstatus: i64) {
        self.sql(&format!(
            "INSERT INTO `tabKT Sub Hash` (`name`, `creation`, `modified`, `owner`, `modified_by`, `title`, `docstatus`) \
             VALUES ('{name}', '2026-01-01', '2026-01-01', '{owner}', '{owner}', '{state}', {docstatus})"
        ))
        .await;
        self.commit().await;
    }

    /// The stored `state|docstatus` that is committed: uncommitted changes are discarded first.
    async fn stored(&mut self, name: &str) -> String {
        self.ctx.db.rollback_and_chain().await.unwrap();
        let q =
            format!("SELECT `title`, `docstatus` FROM `tabKT Sub Hash` WHERE `name` = '{name}'");
        self.text(&q).await.join(",")
    }

    /// The number of committed Workflow Comments, Workflow Actions, and Versions of the document.
    async fn footprint(&mut self, name: &str) -> [usize; 3] {
        self.ctx.db.rollback_and_chain().await.unwrap();
        let mut n = [0; 3];
        for (i, q) in [
            format!("SELECT `name` FROM `tabComment` WHERE `reference_name` = '{name}'"),
            format!("SELECT `name` FROM `tabWorkflow Action` WHERE `reference_name` = '{name}'"),
            format!("SELECT `name` FROM `tabVersion` WHERE `docname` = '{name}'"),
        ]
        .iter()
        .enumerate()
        {
            n[i] = self.text(q).await.len();
        }
        n
    }
}

fn object(v: Json) -> Map<String, Json> {
    match v {
        Json::Object(m) => m,
        other => panic!("not an object: {other}"),
    }
}

macro_rules! fixture {
    () => {
        match Fixture::new().await {
            Some(u) => u,
            None => {
                eprintln!("KARAT_TEST_SITES is not set, skipped");
                return;
            }
        }
    };
}

/// The state field changed directly through a client method, and a direct cancel.
#[tokio::test]
async fn change_state_via_client_method() {
    let _g = SERIAL.lock().await;
    let mut u = fixture!();
    u.install().await;
    let perm = Some((ExcType::WorkflowPermissionError, FORBIDDEN));
    let own = Some((ExcType::ValidationError, SELF_APPROVAL));
    // (method, user, owner, stored state and docstatus, new state, error, final state)
    for (i, (method, user, owner, (from, docstatus), to, expected, ending)) in [
        (
            "set_value",
            LIMITED,
            LIMITED,
            ("Pending", 0),
            "Approved",
            perm,
            "Pending|0",
        ),
        (
            "set_value",
            LIMITED,
            LIMITED,
            ("Pending", 0),
            "Rejected",
            own,
            "Pending|0",
        ),
        (
            "set_value",
            SYSMGR,
            LIMITED,
            ("Rejected", 0),
            "Pending",
            perm,
            "Rejected|0",
        ),
        (
            "set_value",
            LIMITED,
            SYSMGR,
            ("Pending", 0),
            "Rejected",
            None,
            "Rejected|0",
        ),
        (
            "save",
            LIMITED,
            LIMITED,
            ("Pending", 0),
            "Approved",
            perm,
            "Pending|0",
        ),
        (
            "save",
            SYSMGR,
            SYSMGR,
            ("Pending", 0),
            "Rejected",
            own,
            "Pending|0",
        ),
        (
            "submit",
            LIMITED,
            LIMITED,
            ("Pending", 0),
            "Pending",
            perm,
            "Pending|0",
        ),
        (
            "submit",
            SYSMGR,
            SYSMGR,
            ("Pending", 0),
            "Pending",
            own,
            "Pending|0",
        ),
        (
            "cancel",
            LIMITED,
            LIMITED,
            ("Approved", 1),
            "",
            perm,
            "Approved|1",
        ),
        (
            "cancel",
            SYSMGR,
            SYSMGR,
            ("Approved", 1),
            "",
            own,
            "Approved|1",
        ),
        (
            "cancel",
            SYSMGR,
            LIMITED,
            ("Approved", 1),
            "",
            None,
            "Approved|2",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let label = format!("{i} {method} {user} {owner} {from} -> {to}");
        let name = format!("s15m-klien-{i}");
        u.document(&name, owner, from, docstatus).await;
        u.act_as(user);
        let form = match method {
            "set_value" => json!({"doctype": DT, "name": name, "fieldname": "title", "value": to}),
            "cancel" => json!({"doctype": DT, "name": name}),
            _ => {
                let get = json!({"doctype": DT, "name": name});
                let mut doc = u.method("frappe.client.get", get).await.unwrap().unwrap();
                doc["title"] = json!(to);
                json!({ "doc": doc })
            }
        };
        let res = u.method(&format!("frappe.client.{method}"), form).await;
        match (res, expected) {
            (Ok(_), None) => u.commit().await,
            (Err(e), Some((exc, needle))) => {
                assert_eq!(e.exc, exc, "{label}: {e:?}");
                assert!(e.message.contains(needle), "{label}: {e:?}");
            }
            (res, _) => panic!("{label}: {res:?}"),
        }
        assert_eq!(u.stored(&name).await, ending, "{label}");
        u.act_as("Administrator");
    }

    // A new document that is submitted right away; the `owner` from the client is not used.
    for (user, owner, title, expected) in [
        (LIMITED, SYSMGR, "Pending", perm),
        (LIMITED, SYSMGR, "Approved", perm),
        (SYSMGR, LIMITED, "Pending", own),
        ("Administrator", LIMITED, "Pending", None),
    ] {
        let label = format!("insert {user} {owner} {title}");
        u.act_as(user);
        let doc = json!({"doctype": DT, "title": title, "docstatus": 1, "owner": owner});
        let res = u
            .method("frappe.client.insert", json!({ "doc": doc }))
            .await;
        match (res, expected) {
            (Ok(Some(doc)), None) => {
                let found = (&doc["owner"], &doc["title"], &doc["docstatus"]);
                assert_eq!(
                    found,
                    (&json!(user), &json!("Approved"), &json!(1)),
                    "{label}"
                );
            }
            (Err(e), Some((exc, needle))) => {
                assert_eq!(e.exc, exc, "{label}: {e:?}");
                assert!(e.message.contains(needle), "{label}: {e:?}");
            }
            (res, _) => panic!("{label}: {res:?}"),
        }
        u.ctx.db.rollback_and_chain().await.unwrap();
        u.act_as("Administrator");
    }
    u.clean_up().await;
}

/// The order of commits and rollbacks of the transaction.
fn transaction_ends(events: &[TxEvent]) -> Vec<&'static str> {
    events
        .iter()
        .filter_map(|e| match e {
            TxEvent::Commit => Some("commit"),
            TxEvent::Rollback => Some("rollback"),
            _ => None,
        })
        .collect()
}

/// Run a bulk action in this request, or through the handler of the job that is queued for 20 names or more.
async fn bulk(u: &mut Fixture, names: &[&str], job: bool) -> Result<(), FrappeError> {
    u.act_as(SYSMGR);
    let res = if job {
        let spec = u
            .reg
            .get_job("frappe.model.workflow._bulk_workflow_action")
            .unwrap()
            .clone();
        let kwargs = json!({"docnames": names, "doctype": DT, "action": "Approve"});
        (spec.handler)(&mut u.ctx, object(kwargs)).await
    } else {
        let docnames = json!(names).to_string();
        u.method(
            "frappe.model.workflow.bulk_workflow_approval",
            json!({"docnames": docnames, "doctype": DT, "action": "Approve"}),
        )
        .await
    };
    u.act_as("Administrator");
    res.map(|_| ())
}

/// Every document stands on its own: a failure does not undo those that succeeded and does not stop the rest.
#[tokio::test]
async fn bulk_per_document() {
    let _g = SERIAL.lock().await;
    let mut u = fixture!();
    u.install().await;
    for job in [false, true] {
        for (name, owner) in [
            ("s15m-a", LIMITED),
            ("s15m-milikku", SYSMGR),
            ("s15m-b", LIMITED),
        ] {
            u.document(name, owner, "Pending", 0).await;
        }
        let names = ["s15m-a", "s15m-milikku", "s15m-hilang", "s15m-b"];
        u.ctx.db.start_recording();
        bulk(&mut u, &names, job).await.unwrap();
        let ending = transaction_ends(&u.ctx.db.stop_recording());
        assert_eq!(
            ending,
            ["commit", "rollback", "rollback", "commit"],
            "{job}"
        );
        for (name, state, footprint) in [
            ("s15m-a", "Approved|1", [1, 1, 1]),
            ("s15m-milikku", "Pending|0", [0, 0, 0]),
            ("s15m-b", "Approved|1", [1, 1, 1]),
        ] {
            assert_eq!(u.stored(name).await, state, "{job} {name}");
            assert_eq!(u.footprint(name).await, footprint, "{job} {name}");
        }
        u.install().await;
    }
    u.clean_up().await;
}

/// A D-4 midway (S-DOC-27) stops the bulk action: earlier documents stay done, that document and those after it do
/// not change at all.
#[tokio::test]
async fn bulk_d4_midway() {
    let _g = SERIAL.lock().await;
    let mut u = fixture!();
    u.install().await;
    for job in [false, true] {
        for (name, state) in [
            ("s15m-a", "Pending"),
            ("s15m-tugas", "Rejected"),
            ("s15m-b", "Pending"),
        ] {
            u.document(name, LIMITED, state, 0).await;
        }
        u.ctx.db.start_recording();
        let err = bulk(&mut u, &["s15m-a", "s15m-tugas", "s15m-b"], job)
            .await
            .unwrap_err();
        let ending = transaction_ends(&u.ctx.db.stop_recording());
        assert_eq!(err.exc, ExcType::NotImplementedError, "{err:?}");
        assert!(err.message.contains("Webhook s15m-kait"), "{err:?}");
        assert_eq!(ending, ["commit", "rollback"], "{job}");
        assert!(!u.ctx.db.has_writes());
        for (name, state, footprint) in [
            ("s15m-a", "Approved|1", [1, 1, 1]),
            ("s15m-tugas", "Rejected|0", [0, 0, 0]),
            ("s15m-b", "Pending|0", [0, 0, 0]),
        ] {
            assert_eq!(u.stored(name).await, state, "{job} {name}");
            assert_eq!(u.footprint(name).await, footprint, "{job} {name}");
        }
        u.install().await;
    }
    u.clean_up().await;
}
