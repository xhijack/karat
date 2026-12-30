//! Permissions of Attachment Queue and Prepared Report for ordinary users (S-PERM-01, M6 S36): the hooks
//! `has_permission` and `permission_query_conditions` must select the same rows.
//!
//! ```text
//! KARAT_TEST_SITES=$PWD/var/sites-karat_x cargo test -p karat-perm --test m6s36_queues_db
//! ```

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::{Ctx, Document, RequestHead, SystemClock, Value};
use karat_db::query::match_condition;
use karat_perm::hooks::{call_has_permission, call_query_conditions};
use sea_query::{Alias, Order, Query};
use std::path::PathBuf;
use std::sync::Arc;

const LIMITED: &str = "user_limited@example.com";

async fn ctx() -> Option<Ctx> {
    let sites = std::env::var("KARAT_TEST_SITES").ok()?;
    let sites = karat_db::Sites::new(PathBuf::from(sites));
    let site = sites.get("karat.localhost").await.unwrap();
    let settings = karat_db::singles::get_detached(&site, "System Settings")
        .await
        .unwrap();
    let head = RequestHead::for_test("GET", "/api/method/x", &[]);
    Some(Ctx::new(site, head, Arc::new(SystemClock), settings))
}

/// The DocType, the column that determines its permission, and the path prefix of its two hooks.
struct Queue {
    doctype: &'static str,
    column: &'static str,
    has_permission: &'static str,
    query: &'static str,
}

const ATTACHMENT: Queue = Queue {
    doctype: "Attachment Queue",
    column: "document_type",
    has_permission: "frappe.core.doctype.attachment_queue.attachment_queue.has_permission",
    query: "frappe.core.doctype.attachment_queue.attachment_queue.get_permission_query_conditions",
};
const PREPARED: Queue = Queue {
    doctype: "Prepared Report",
    column: "report_name",
    has_permission: "frappe.core.doctype.prepared_report.prepared_report.has_permission",
    query: "frappe.core.doctype.prepared_report.prepared_report.get_permission_query_condition",
};

impl Queue {
    /// Rows (name, owner, column value) are inserted in the test transaction. The result is the names that pass both
    /// hooks for `user`.
    async fn visible(
        &self,
        ctx: &mut Ctx,
        user: &str,
        rows: &[(&str, &str, &str)],
    ) -> (Vec<String>, Vec<String>) {
        ctx.set_user(user, Some("System User".into()));
        let mut allowed = Vec::new();
        for (name, owner, value) in rows {
            let sql = format!(
                "INSERT IGNORE INTO `tab{}` (`name`, `owner`, `{}`) VALUES (?, ?, ?)",
                self.doctype, self.column
            );
            let params: [Value; 3] = [(*name).into(), (*owner).into(), (*value).into()];
            karat_db::execute(&mut ctx.db, &sql, &params).await.unwrap();
            let mut doc = Document::new(self.doctype);
            doc.set("name", *name);
            doc.set("owner", *owner);
            doc.set(self.column, *value);
            if call_has_permission(ctx, self.has_permission, &doc, "read", user)
                .await
                .unwrap()
            {
                allowed.push((*name).to_owned());
            }
        }
        let cond = call_query_conditions(ctx, self.query, user, self.doctype)
            .await
            .unwrap();
        let mut query = Query::select();
        query
            .column(Alias::new("name"))
            .from(Alias::new(format!("tab{}", self.doctype)))
            .order_by(Alias::new("name"), Order::Asc);
        if let Some(cond) = cond {
            query.cond_where(match_condition(&cond));
        }
        let listed = karat_db::qb::select(&mut ctx.db, &query).await.unwrap();
        let listed = listed
            .iter()
            .filter_map(|r| r.get("name").and_then(Value::as_str).map(str::to_owned))
            .filter(|n| n.starts_with("m6s36-"))
            .collect();
        (allowed, listed)
    }
}

/// All rows only exist in the test transaction.
#[tokio::test]
async fn regular_user_only_sees_own_queue() {
    let Some(mut ctx) = ctx().await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let both = |names: &[&str]| {
        let names: Vec<String> = names.iter().map(|n| (*n).to_owned()).collect();
        (names.clone(), names)
    };

    // Attachment Queue follows the read permission of its target DocType, not its owner.
    let rows = [
        ("m6s36-a", "Administrator", "KT Simple"),
        ("m6s36-b", LIMITED, "Error Log"),
        ("m6s36-c", LIMITED, "Tidak Ada"),
        ("m6s36-d", LIMITED, ""),
    ];
    let got = ATTACHMENT.visible(&mut ctx, LIMITED, &rows).await;
    assert_eq!(got, both(&["m6s36-a"]));

    // Prepared Report: the user may open the report and owns the row.
    let rows = [
        ("m6s36-e", LIMITED, "kt4-report-limited"),
        ("m6s36-f", "Administrator", "kt4-report-limited"),
        ("m6s36-g", LIMITED, "Website Analytics"),
    ];
    let got = PREPARED.visible(&mut ctx, LIMITED, &rows).await;
    assert_eq!(got, both(&["m6s36-e"]));
    let got = PREPARED
        .visible(&mut ctx, "user_sysmgr@example.com", &rows)
        .await;
    assert_eq!(got, both(&["m6s36-e", "m6s36-f", "m6s36-g"]));
    ctx.db.rollback_and_chain().await.unwrap();
}
