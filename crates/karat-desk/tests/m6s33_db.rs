//! M6 s33 (K-M6-115): branches that the scenarios `write/kanban/board` and `write/list/search_layouts_links` cannot
//! reach or cannot compare: chained delete through a job, a graph of referrers above the limit, search index rows
//! whose document is gone, and a restore of many documents that partly fails. Also the number of Kanban cards
//! (DEV-113).
//!
//! ```sh
//! KARAT_TEST_SITES=$PWD/var/sites-karat_m6s33 cargo test -p karat-desk --test m6s33_db
//! ```
//!
//! `bulk_restore` commits and `__global_search` is not transactional (MyISAM), so the test rows (`s33-*`) are
//! removed at the start and the end ([`Fixture::clean_up`]). Without `KARAT_TEST_SITES` the tests are skipped.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::{Ctx, FrappeError, RequestHead, SystemClock};
use karat_http::Registry;
use serde_json::{Value as Json, json};
use std::path::PathBuf;
use std::sync::Arc;

static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

const LINKED: &str = "frappe.desk.form.linked_with";
const DELETED: &str = "frappe.core.doctype.deleted_document.deleted_document";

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
        karat_doc::delete::register_jobs(&mut reg);
        karat_jobs::testing::install(&mut ctx, &reg);
        ctx.set_user("Administrator", Some("System User".into()));
        let mut u = Self { ctx, reg };
        u.clean_up().await;
        Some(u)
    }

    async fn method(&mut self, name: &str, form: Json) -> Result<Json, FrappeError> {
        let Json::Object(form) = form else {
            panic!("not an object: {form}");
        };
        let spec = self.reg.get(name).unwrap().clone();
        let args = spec.bind(&form).unwrap();
        self.ctx.form_dict = form;
        let out = (spec.handler)(&mut self.ctx, args).await?;
        Ok(out.unwrap_or(Json::Null))
    }

    async fn sql(&mut self, query: &str) {
        karat_db::execute(&mut self.ctx.db, query, &[])
            .await
            .unwrap_or_else(|e| panic!("{query}: {e:?}"));
    }

    fn act_as(&mut self, user: &str) {
        self.ctx.set_user(user, Some("System User".into()));
    }

    /// Property Setter `(DocType, field, property, value)`; empty field = a property of the DocType.
    async fn set_properties(&mut self, list: &[(&str, &str, &str, &str)]) {
        for (dt, field, prop, value) in list {
            let level = if field.is_empty() {
                "DocType"
            } else {
                "DocField"
            };
            self.sql(&format!(
                "INSERT INTO `tabProperty Setter` (`name`, `creation`, `modified`, `doctype_or_field`, `doc_type`, \
                 `field_name`, `property`, `value`) VALUES ('s33-{dt}-{field}-{prop}', '2026-01-01', '2026-01-01', \
                 '{level}', '{dt}', NULLIF('{field}', ''), '{prop}', '{value}')"
            ))
            .await;
        }
        self.drop_meta().await;
    }

    async fn drop_meta(&mut self) {
        for dt in ["KT Validate", "KT AutoInc"] {
            karat_meta::cache::clear_doctype_cache(&mut self.ctx, dt)
                .await
                .unwrap();
        }
        self.commit().await;
    }

    async fn tally(&mut self, from: &str) -> i64 {
        let q = format!("SELECT COUNT(*) AS n FROM {from}");
        let rows = karat_db::sql(&mut self.ctx.db, &q, &[]).await.unwrap();
        karat_core::meta::value_cint(rows[0].get("n"))
    }

    async fn commit(&mut self) {
        self.ctx.db.commit_and_chain().await.unwrap();
        self.ctx.flush_after_commit().await;
    }

    async fn clean_up(&mut self) {
        self.ctx.db.rollback_and_chain().await.unwrap();
        for q in [
            "DELETE FROM `__global_search` WHERE `name` LIKE 's33-%'",
            "DELETE FROM `tabToDo` WHERE `name` LIKE 's33-%' OR `description` LIKE 's33-%'",
            "DELETE FROM `tabKT Attach` WHERE `name` LIKE 's33-%'",
            "DELETE FROM `tabKT Simple` WHERE `name` LIKE 's33-%' OR `title` LIKE 's33-%'",
            "DELETE FROM `tabDeleted Document` WHERE `name` LIKE 's33-%'",
            "DELETE FROM `tabDeleted Document` WHERE `deleted_name` LIKE 's33-%'",
            "DELETE FROM `tabComment` WHERE `content` LIKE 'restored s33-%' OR `reference_name` LIKE 's33-%'",
            "DELETE FROM `tabNotification Log` WHERE `subject` LIKE '%linked documents%' OR `subject` LIKE '%dokumen s33%'",
            "DELETE FROM `tabTranslation` WHERE `name` LIKE 's33-%'",
            "UPDATE `tabUser` SET `language` = 'en' WHERE `name` = 'user_sysmgr@example.com' AND `language` = 'id'",
            "DELETE FROM `tabError Log` WHERE `method` LIKE '%process_linked_docs_in_background'",
            "DELETE FROM `tabOAuth Bearer Token` WHERE `name` LIKE 's33-%'",
            "DELETE FROM `tabOAuth Client` WHERE `name` LIKE 's33-%'",
            "DELETE FROM `tabKanban Board Column` WHERE `parent` LIKE 's33-%'",
            "DELETE FROM `tabKanban Board` WHERE `name` LIKE 's33-%'",
            "DELETE FROM `tabKT Validate` WHERE `name` LIKE 's33-%'",
            "DELETE FROM `tabKT Titled` WHERE `name` LIKE 's33-%'",
            "DELETE FROM `tabKT AutoInc` WHERE `title` LIKE 's33-%'",
            "DELETE FROM `tabProperty Setter` WHERE `name` LIKE 's33-%'",
        ] {
            self.sql(q).await;
        }
        let _ = self.ctx.site.cache.delete(&["global_search"]).await;
        self.drop_meta().await;
    }

    /// The `KT Simple` `s33-akar` and `n` KT Attach that refer to it.
    async fn referrers(&mut self, n: usize) {
        self.sql(
            "INSERT INTO `tabKT Simple` (`name`, `creation`, `modified`, `owner`, `modified_by`, `title`) \
             VALUES ('s33-akar', '2026-01-01', '2026-01-01', 'Administrator', 'Administrator', 's33-akar')",
        )
        .await;
        self.sql(&format!(
            "INSERT INTO `tabKT Attach` (`name`, `creation`, `modified`, `owner`, `modified_by`, `title`, `simple`) \
             SELECT CONCAT('s33-', LPAD(seq, 4, '0')), '2026-01-01', '2026-01-01', 'Administrator', 'Administrator', \
             's33', 's33-akar' FROM seq_1_to_{n}"
        ))
        .await;
    }

    async fn blockers(&mut self) -> Json {
        let form = json!({"doctype": "KT Simple", "name": "s33-akar"});
        self.method(&format!("{LINKED}.get_linked_docs_to_delete"), form)
            .await
            .unwrap()
    }

    async fn delete_all(&mut self, docs: &Json) -> Json {
        // Notification Log is looked up by email, so Administrator never receives it.
        self.act_as("user_sysmgr@example.com");
        let form = json!({"docs": docs, "root_doctype": "KT Simple", "root_name": "s33-akar"});
        self.method(&format!("{LINKED}.delete_all_linked_docs"), form)
            .await
            .unwrap()
    }

    /// The number of referrers and roots that still exist.
    async fn remaining(&mut self) -> (i64, i64) {
        (
            self.tally("`tabKT Attach` WHERE `name` LIKE 's33-%'").await,
            self.tally("`tabKT Simple` WHERE `name` = 's33-akar'").await,
        )
    }

    /// The queued job in its own transaction, like a worker; afterwards the test transaction reads the new state.
    async fn run_jobs(&mut self) {
        self.commit().await;
        assert!(karat_jobs::testing::drain(&mut self.ctx).await.unwrap() > 0);
        self.ctx.db.rollback_and_chain().await.unwrap();
    }

    /// Deleted Document row written directly to the DB.
    async fn add_deleted(&mut self, name: &str, data: &Json) {
        let doctype = data["doctype"].as_str().unwrap().to_owned();
        self.sql(&format!(
            "INSERT INTO `tabDeleted Document` (`name`, `creation`, `modified`, `owner`, `modified_by`, `deleted_name`, \
             `deleted_doctype`, `data`) VALUES ('{name}', '2026-01-01', '2026-01-01', 'Administrator', 'Administrator', \
             '{name}', '{doctype}', '{data}')"
        ))
        .await;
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

/// More than 50 documents are handled by a job: all are deleted together with the root, then the user is notified.
/// A graph above 500 is reported as truncated, without a list.
#[tokio::test]
async fn cascading_delete_via_job() {
    let _g = SERIAL.lock().await;
    let mut u = fixture!();
    u.referrers(501).await;
    assert_eq!(
        u.blockers().await,
        json!({"docs": [], "count": 0, "truncated": true})
    );
    u.sql("DELETE FROM `tabKT Attach` WHERE `name` LIKE 's33-%' AND `name` > 's33-0051'")
        .await;
    u.commit().await;
    let found = u.blockers().await;
    assert_eq!(found["count"], json!(51));
    assert_eq!(found["truncated"], json!(false));

    assert_eq!(u.delete_all(&found["docs"]).await, json!({"queued": true}));
    assert_eq!(u.remaining().await, (51, 1), "not done yet");
    u.run_jobs().await;
    assert_eq!(u.remaining().await, (0, 0));
    let note = "`tabNotification Log` WHERE `subject` = 'Deleted 52 linked documents.'";
    assert_eq!(u.tally(note).await, 1);
    u.clean_up().await;
}

/// The job's notification uses the language of the user who queued it (`utils/translations.py:_`), with
/// Translations made on the site.
#[tokio::test]
async fn job_notification_in_user_language() {
    let _g = SERIAL.lock().await;
    let mut u = fixture!();
    u.referrers(1).await;
    u.sql("UPDATE `tabUser` SET `language` = 'id' WHERE `name` = 'user_sysmgr@example.com'")
        .await;
    u.sql(
        "INSERT INTO `tabTranslation` (`name`, `language`, `source_text`, `translated_text`) VALUES \
         ('s33-hapus', 'id', 'Deleted {0} linked documents.', '{0} dokumen s33 dihapus.')",
    )
    .await;
    u.commit().await;
    assert_eq!(u.delete_all(&Json::Null).await, json!({"queued": true}));
    u.run_jobs().await;
    assert_eq!(u.remaining().await, (0, 0));
    let note = "`tabNotification Log` WHERE `subject` = '2 dokumen s33 dihapus.'";
    assert_eq!(u.tally(note).await, 1);
    u.clean_up().await;
}

/// One submitted referrer makes the job fail: the 51 other documents come back, their after-commit effects (e.g.
/// removing Dynamic Links) do not run, and the user is told why. Empty `docs` = the job looks for the referrers
/// itself.
#[tokio::test]
async fn blocked_delete_job_deletes_nothing() {
    let _g = SERIAL.lock().await;
    let mut u = fixture!();
    u.referrers(51).await;
    u.sql("UPDATE `tabKT Attach` SET `docstatus` = 1 WHERE `name` = 's33-0051'")
        .await;
    u.sql(
        "INSERT INTO `tabToDo` (`name`, `creation`, `modified`, `owner`, `modified_by`, `status`, `description`, \
         `reference_type`, `reference_name`) VALUES ('s33-tugas', '2026-01-01', '2026-01-01', 'Administrator', \
         'Administrator', 'Open', 's33-tugas', 'KT Attach', 's33-0001')",
    )
    .await;
    u.commit().await;

    assert_eq!(u.delete_all(&Json::Null).await, json!({"queued": true}));
    u.run_jobs().await;
    assert_eq!(u.remaining().await, (51, 1));
    let linked = "`tabToDo` WHERE `name` = 's33-tugas' AND `reference_name` = 's33-0001'";
    assert_eq!(u.tally(linked).await, 1);
    let copies = "`tabDeleted Document` WHERE `deleted_name` LIKE 's33-%'";
    assert_eq!(u.tally(copies).await, 0);
    let note = "`tabNotification Log` WHERE `subject` LIKE 'Could not delete 52 linked documents: %s33-0051%'";
    assert_eq!(u.tally(note).await, 1);
    u.clean_up().await;
}

/// Index rows whose document is gone are skipped without a message; the other rows are still returned.
#[tokio::test]
async fn search_skips_missing_documents() {
    let _g = SERIAL.lock().await;
    let mut u = fixture!();
    u.sql(
        "INSERT INTO `tabToDo` (`name`, `creation`, `modified`, `owner`, `modified_by`, `status`, `description`) \
         SELECT CONCAT('s33-000', seq), '2026-01-01', '2026-01-01', 'Administrator', 'Administrator', 'Open', \
         's33-tugas' FROM seq_1_to_2",
    )
    .await;
    for (name, content) in [
        ("s33-0001", "zebra33 kuda"),
        ("s33-hilang", "zebra33 zebra33"),
        ("s33-0002", "gajah"),
        ("s33-x1", "badak"),
        ("s33-x2", "jerapah"),
        ("s33-x3", "singa"),
    ] {
        u.sql(&format!(
            "INSERT INTO `__global_search` (`doctype`, `name`, `content`) VALUES ('ToDo', '{name}', '{content}')"
        ))
        .await;
    }
    let got = u
        .method(
            "frappe.utils.global_search.search",
            json!({"text": "zebra33"}),
        )
        .await
        .unwrap();
    let names: Vec<&str> = got
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|r| r["name"].as_str())
        .collect();
    assert_eq!(names, ["s33-0001"], "{got}");
    assert!(u.ctx.message_log.is_empty(), "{:?}", u.ctx.message_log);
    u.clean_up().await;
}

/// One failing document does not undo other documents that were already restored, and leaves nothing behind.
#[tokio::test]
async fn bulk_restore_partly_fails() {
    let _g = SERIAL.lock().await;
    let mut u = fixture!();
    let simple = |name: &str| {
        json!({"doctype": "KT Simple", "name": name, "title": "s33-pulih", "owner": "user_limited@example.com",
        "creation": "2026-01-02 03:04:05.000006", "modified": "2026-01-03 03:04:05.000006", "modified_by": "user_perm@example.com"})
    };
    u.add_deleted("s33-baik", &simple("s33-lama-1")).await;
    // Without `title`, a mandatory field.
    u.add_deleted("s33-cacat", &json!({"doctype": "KT Simple"}))
        .await;
    u.add_deleted("s33-juga-baik", &simple("s33-lama-2")).await;
    u.commit().await;
    let form = json!({"docnames": ["s33-baik", "s33-cacat", "s33-juga-baik", "s33-baik"]});
    let got = u
        .method(&format!("{DELETED}.bulk_restore"), form)
        .await
        .unwrap();
    assert_eq!(
        got,
        json!({"restored": ["s33-baik", "s33-juga-baik"], "invalid": ["s33-baik"], "failed": ["s33-cacat"]})
    );
    // What remains after the rollback is what was really committed.
    u.ctx.db.rollback_and_chain().await.unwrap();
    let intact = "`tabKT Simple` WHERE `title` = 's33-pulih' AND `owner` = 'user_limited@example.com' \
                AND `creation` = '2026-01-02 03:04:05.000006' AND `modified` = '2026-01-03 03:04:05.000006' \
                AND `modified_by` = 'user_perm@example.com'";
    assert_eq!(u.tally(intact).await, 2);
    let done = "`tabDeleted Document` d JOIN `tabKT Simple` s ON s.`name` = d.`new_name` \
                   WHERE d.`restored` = 1 AND d.`name` LIKE 's33-%'";
    assert_eq!(u.tally(done).await, 2);
    u.clean_up().await;
}

/// A DocType that Karat cannot delete yet makes the job fail like any other blocker: nothing is deleted, the user
/// is notified, and the reason is in the Error Log.
#[tokio::test]
async fn unsupported_delete_job_notifies_user() {
    let _g = SERIAL.lock().await;
    let mut u = fixture!();
    u.sql("INSERT INTO `tabOAuth Client` (`name`, `app_name`) VALUES ('s33-klien', 's33')")
        .await;
    u.sql(
        "INSERT INTO `tabOAuth Bearer Token` (`name`, `client`) VALUES ('s33-token', 's33-klien')",
    )
    .await;
    u.commit().await;
    u.act_as("user_sysmgr@example.com");
    let form = json!({"root_doctype": "OAuth Client", "root_name": "s33-klien"});
    let got = u
        .method(&format!("{LINKED}.delete_all_linked_docs"), form)
        .await;
    assert_eq!(got.unwrap(), json!({"queued": true}));
    u.run_jobs().await;
    for from in [
        "`tabOAuth Client` WHERE `name` = 's33-klien'",
        "`tabOAuth Bearer Token` WHERE `name` = 's33-token'",
        "`tabNotification Log` WHERE `subject` LIKE 'Could not delete 2 linked documents: %OAuth Bearer Token%'",
        "`tabError Log` WHERE `method` = 'frappe.desk.form.linked_with.process_linked_docs_in_background'",
    ] {
        assert_eq!(u.tally(from).await, 1, "{from}");
    }
    u.clean_up().await;
}

/// The name of an autoincrement document stays a number in the list of blockers, and that list can be sent back to
/// delete them.
#[tokio::test]
async fn autoincrement_referrer() {
    let _g = SERIAL.lock().await;
    let mut u = fixture!();
    u.referrers(1).await;
    // `get_link_fields` reads `options` from Property Setter.
    u.set_properties(&[("KT AutoInc", "title", "options", "KT Simple")])
        .await;
    u.sql("INSERT INTO `tabKT AutoInc` (`name`, `title`) VALUES (330033, 's33-akar')")
        .await;
    u.commit().await;
    let found = u.blockers().await;
    let docs = json!([{"doctype": "KT Attach", "name": "s33-0001"}, {"doctype": "KT AutoInc", "name": 330033}]);
    let mut got = found["docs"].as_array().unwrap().clone();
    got.sort_by_key(|d| d["doctype"].to_string());
    assert_eq!(json!(got), docs);
    u.delete_all(&docs).await;
    assert_eq!(u.remaining().await, (0, 0));
    assert_eq!(u.tally("`tabKT AutoInc` WHERE `name` = 330033").await, 0);
    u.clean_up().await;
}

/// DEV-113: the number of cards in a column equals the cards that the user may read.
#[tokio::test]
async fn card_count_by_row_permission() {
    let _g = SERIAL.lock().await;
    let mut u = fixture!();
    for (name, user) in [
        ("s33-milik", "user_limited@example.com"),
        ("s33-orang", "user_sysmgr@example.com"),
    ] {
        u.sql(&format!(
            "INSERT INTO `tabToDo` (`name`, `creation`, `modified`, `owner`, `modified_by`, `status`, `description`, \
             `allocated_to`) VALUES ('{name}', '2026-01-01', '2026-01-01', '{user}', '{user}', 'Open', 's33-tugas', \
             '{user}')"
        ))
        .await;
    }
    u.commit().await;
    let board = "frappe.desk.doctype.kanban_board.kanban_board";
    let mut total = Vec::new();
    for user in ["user_limited@example.com", "user_sysmgr@example.com"] {
        u.act_as(user);
        let board_name = format!("s33-{user}");
        let form = json!({"doctype": "ToDo", "board_name": board_name, "field_name": "status"});
        u.method(&format!("{board}.quick_kanban_board"), form)
            .await
            .unwrap();
        let form = json!({"board_name": board_name, "column_name": "Open", "doctype": "ToDo", "fields": "[\"name\"]",
            "filters": "[[\"ToDo\", \"description\", \"=\", \"s33-tugas\"]]"});
        let got = u
            .method(&format!("{board}.get_kanban_column_page"), form)
            .await
            .unwrap();
        let cards = got["cards"]["values"].as_array().unwrap().len();
        total.push((got["total"].clone(), cards));
    }
    assert_eq!(total, [(json!(1), 1), (json!(2), 2)]);
    u.clean_up().await;
}

/// The preview card shows the link title as is, also an empty one (`www/printview.py`), not the document name.
#[tokio::test]
async fn preview_of_empty_link_title() {
    let _g = SERIAL.lock().await;
    let mut u = fixture!();
    u.sql("INSERT INTO `tabKT Titled` (`name`, `title`) VALUES ('s33-kosong', ''), ('s33-isi', 'Judul')")
        .await;
    for target in ["kosong", "isi", "hilang"] {
        u.sql(&format!(
            "INSERT INTO `tabKT Validate` (`name`, `title`, `titled`) VALUES ('s33-{target}', 'v', 's33-{target}')"
        ))
        .await;
    }
    u.set_properties(&[
        ("KT Validate", "", "show_preview_popup", "1"),
        ("KT Validate", "", "show_title_field_in_link", "1"),
        ("KT Validate", "titled", "in_preview", "1"),
    ])
    .await;
    let mut title = Vec::new();
    for target in ["kosong", "isi", "hilang"] {
        let form = json!({"doctype": "KT Validate", "docname": format!("s33-{target}")});
        let got = u
            .method("frappe.desk.link_preview.get_preview_data", form)
            .await
            .unwrap();
        title.push(got["KT Titled"].clone());
    }
    assert_eq!(title, [json!(""), json!("Judul"), Json::Null]);
    u.clean_up().await;
}
