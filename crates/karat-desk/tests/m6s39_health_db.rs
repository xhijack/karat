//! M6 (K-M6-128): numbers of the System Health Report over rows written by the test. The scenario
//! `read/misc/system_health_report` only compares the shape and the values that are equal on both sides; counts,
//! time limits, and order are tested here.
//!
//! ```sh
//! KARAT_TEST_SITES=$PWD/var/sites-karat_m6flow cargo test -p karat-desk --test m6s39_health_db
//! ```
//!
//! Test rows are written in a transaction that is not committed, except Error Log (MyISAM), which is removed at the
//! start and the end. Without `KARAT_TEST_SITES` the tests are skipped.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::{Ctx, ExcType, FrappeError, RequestHead, SystemClock};
use karat_http::{Registry, ServerPaths};
use serde_json::{Value as Json, json};
use std::path::PathBuf;
use std::sync::Arc;

const REPORT: &str = "System Health Report";
const GET_JOB_STATUS: &str =
    "frappe.desk.doctype.system_health_report.system_health_report.get_job_status";

struct Fixture {
    ctx: Ctx,
    reg: Registry,
}

impl Fixture {
    async fn new() -> Option<Self> {
        let sites = PathBuf::from(std::env::var("KARAT_TEST_SITES").ok()?);
        std::fs::create_dir_all(sites.join("karat.localhost/private/backups")).unwrap();
        let site = karat_db::Sites::new(sites.clone())
            .get("karat.localhost")
            .await
            .unwrap();
        let ss = karat_db::singles::get_detached(&site, "System Settings")
            .await
            .unwrap();
        let mut ctx = Ctx::new(
            site,
            RequestHead::for_test("GET", "/api/method/x", &[]),
            Arc::new(SystemClock),
            ss,
        );
        ctx.ext.insert(Arc::new(ServerPaths {
            apps: karat_core::AppFiles::new(sites.join("apps")),
            assets: sites.join("assets").into(),
            sites,
        }));
        let mut reg = Registry::new();
        karat_http::builtin::register(&mut reg);
        karat_desk::register(&mut reg);
        karat_jobs::testing::install(&mut ctx, &reg);
        ctx.set_user("Administrator", Some("System User".into()));
        Some(Self { ctx, reg })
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

    async fn report(&mut self) -> Json {
        self.ctx.response.remove("docs");
        self.method(
            "frappe.desk.form.load.getdoc",
            json!({"doctype": REPORT, "name": REPORT}),
        )
        .await
        .unwrap();
        assert!(
            self.ctx.message_log.is_empty(),
            "some steps failed: {:?}",
            self.ctx.message_log
        );
        self.ctx.response.get("docs").unwrap()[0].clone()
    }

    async fn sql(&mut self, query: &str) {
        karat_db::execute(&mut self.ctx.db, query, &[])
            .await
            .unwrap_or_else(|e| panic!("{query}: {e:?}"));
    }

    /// One `doctype` row that is `hours` hours old.
    async fn entry(
        &mut self,
        doctype: &str,
        name: &str,
        hours: f64,
        table_column: &[(&str, &str)],
    ) {
        let now = self.ctx.now().unwrap() - time::Duration::seconds_f64(hours * 3600.0);
        let at = format!(
            "{} {:02}:{:02}:{:02}",
            now.date(),
            now.hour(),
            now.minute(),
            now.second()
        );
        let (mut names, mut values) = (String::new(), String::new());
        for (k, v) in table_column {
            names += &format!(", `{k}`");
            values += &format!(", '{v}'");
        }
        self.sql(&format!(
            "INSERT INTO `tab{doctype}` (name, creation, modified{names}) VALUES ('{name}', '{at}', '{at}'{values})"
        ))
        .await;
    }

    async fn clear_error_log(&mut self) {
        self.sql("DELETE FROM `tabError Log` WHERE name LIKE 's39-%'")
            .await;
    }
}

fn difference(after: &Json, before: &Json, field: &str) -> i64 {
    after[field].as_i64().unwrap() - before[field].as_i64().unwrap()
}

#[tokio::test]
async fn report_numbers_by_rows_and_time_limits() {
    let Some(mut u) = Fixture::new().await else {
        return;
    };
    u.clear_error_log().await;
    let initial = u.report().await;

    let day = 24.0;
    u.entry("Email Queue", "s39-1", 1.0, &[("status", "Not Sent")])
        .await;
    u.entry("Email Queue", "s39-2", 6.0 * day, &[("status", "Error")])
        .await;
    u.entry("Email Queue", "s39-3", 8.0 * day, &[("status", "Error")])
        .await;
    u.entry("Unhandled Email", "s39-1", 1.0, &[]).await;
    let incoming = [
        ("sent_or_received", "Received"),
        ("communication_type", "Communication"),
    ];
    u.entry("Communication", "s39-1", 1.0, &incoming).await;
    u.entry(
        "Communication",
        "s39-2",
        1.0,
        &[("sent_or_received", "Sent"), incoming[1]],
    )
    .await;
    let failed = [("operation", "login"), ("status", "Failed")];
    u.entry("Activity Log", "s39-1", 29.0 * day, &failed).await;
    u.entry("Activity Log", "s39-2", 31.0 * day, &failed).await;
    u.entry(
        "Activity Log",
        "s39-3",
        1.0,
        &[failed[0], ("status", "Success")],
    )
    .await;
    for (i, hours) in [1.0, 2.0, 3.0, 25.0].into_iter().enumerate() {
        u.entry(
            "Error Log",
            &format!("s39-{i}"),
            hours,
            &[("method", "s39 galat")],
        )
        .await;
    }
    // One failure out of four; those that are ten minutes or eight days old are not counted.
    for (i, (hours, status)) in [
        (1.0, "Failed"),
        (2.0, "Complete"),
        (3.0, "Complete"),
        (4.0, "Complete"),
        (0.16, "Failed"),
        (8.0 * day, "Failed"),
    ]
    .into_iter()
    .enumerate()
    {
        u.entry(
            "Scheduled Job Log",
            &format!("s39-{i}"),
            hours,
            &[("status", status), ("scheduled_job_type", "s39-job")],
        )
        .await;
    }
    // Only this job is late.
    u.sql("UPDATE `tabScheduled Job Type` SET stopped = 1")
        .await;
    u.sql(
        "UPDATE `tabScheduled Job Type` SET stopped = 0, last_execution = NULL WHERE method = \
         'frappe.email.queue.flush'",
    )
    .await;

    let current = u.report().await;
    u.clear_error_log().await;

    for (field, n) in [
        ("total_outgoing_emails", 2),
        ("pending_emails", 1),
        ("failed_emails", 1),
        ("unhandled_emails", 1),
        ("handled_emails", 1),
        ("failed_logins", 1),
        ("total_errors", 3),
        ("total_users", 0),
        ("new_users", 0),
    ] {
        assert_eq!(difference(&current, &initial, field), n, "{field}");
    }
    let entry = |table: &str, key: &str, value: &str| {
        let rows = current[table].as_array().unwrap();
        assert!(rows.len() <= 5, "{table}: {}", rows.len());
        rows.iter().find(|r| r[key] == value).cloned()
    };
    assert_eq!(
        entry("top_errors", "title", "s39 galat").unwrap()["occurrences"],
        3
    );
    let failed = entry("failing_scheduled_jobs", "scheduled_job_type", "s39-job").unwrap();
    assert_eq!(failed["failure_rate"], 25.0);
    let overdue = current["oldest_unscheduled_job"].as_str().unwrap();
    assert_eq!(
        current["scheduler_status"], "Process Not Found",
        "the test queue has no scheduler process"
    );
    let method = karat_db::sql(
        &mut u.ctx.db,
        "SELECT method FROM `tabScheduled Job Type` WHERE name = ?",
        &[overdue.into()],
    )
    .await
    .unwrap();
    assert_eq!(
        method[0].get("method").unwrap().as_str(),
        Some("frappe.email.queue.flush")
    );
    assert_eq!(current["top_db_tables"].as_array().unwrap().len(), 5);
    assert_eq!(current["queue_status"][0]["queue"], "short");
}

#[tokio::test]
async fn test_job_status_and_permission() {
    let Some(mut u) = Fixture::new().await else {
        return;
    };
    let id = u.report().await["test_job_id"].clone();
    let status = u.method(GET_JOB_STATUS, json!({"job_id": id})).await;
    assert_eq!(status.unwrap(), "queued");
    // The test queue only runs a job after the transaction that made it has ended.
    u.ctx.db.commit_and_chain().await.unwrap();
    assert_eq!(karat_jobs::testing::drain(&mut u.ctx).await.unwrap(), 1);
    // The test queue does not keep finished jobs; the Redis queue answers "finished" for `rq_results_ttl`.
    let status = u.method(GET_JOB_STATUS, json!({"job_id": id})).await;
    assert_eq!(status.unwrap(), Json::Null);

    u.ctx
        .set_user("user_limited@example.com", Some("System User".into()));
    for (method, form) in [
        (GET_JOB_STATUS, json!({"job_id": id})),
        (
            "frappe.desk.form.load.getdoc",
            json!({"doctype": REPORT, "name": REPORT}),
        ),
    ] {
        let err = u.method(method, form).await.unwrap_err();
        assert_eq!(err.exc, ExcType::PermissionError, "{method}");
    }
}
