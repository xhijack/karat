//! Attachment Queue (`core/doctype/attachment_queue/attachment_queue.py`) and Prepared Report
//! (`core/doctype/prepared_report/prepared_report.py`) (M6 S36, S-PERM-01).

use super::desk::{PageOrReport, doctypes_with_read, user_pages_or_reports};
use super::{col, text};
use crate::{ADMINISTRATOR, HasPerm, roles};
use karat_core::{BoxFuture, Ctx, Document, FrappeResult, Value};
use karat_db::query::plan::PermCond;
use karat_sdk::perm_hooks::{HasPermissionHook, QueryConditionHook};
use sea_query::{Condition, Expr, ExprTrait};

const ATTACHMENT_HAS_PERMISSION: &str =
    "frappe.core.doctype.attachment_queue.attachment_queue.has_permission";
const ATTACHMENT_QUERY: &str =
    "frappe.core.doctype.attachment_queue.attachment_queue.get_permission_query_conditions";
const PREPARED_HAS_PERMISSION: &str =
    "frappe.core.doctype.prepared_report.prepared_report.has_permission";
const PREPARED_QUERY: &str =
    "frappe.core.doctype.prepared_report.prepared_report.get_permission_query_condition";

pub const PORTED_HAS_PERMISSION: [&str; 2] = [ATTACHMENT_HAS_PERMISSION, PREPARED_HAS_PERMISSION];
pub const PORTED_QUERY: [&str; 2] = [ATTACHMENT_QUERY, PREPARED_QUERY];

pub fn has_permission_hook(path: &str) -> Option<HasPermissionHook> {
    match path {
        ATTACHMENT_HAS_PERMISSION => Some(attachment_has_permission),
        PREPARED_HAS_PERMISSION => Some(prepared_has_permission),
        _ => None,
    }
}

pub fn query_conditions_hook(path: &str) -> Option<QueryConditionHook> {
    match path {
        ATTACHMENT_QUERY => Some(attachment_query),
        PREPARED_QUERY => Some(prepared_query),
        _ => None,
    }
}

fn user_or_session(ctx: &Ctx, user: &str) -> String {
    if user.is_empty() {
        ctx.user.clone()
    } else {
        user.to_owned()
    }
}

/// Row permissions follow the target DocType.
fn attachment_has_permission<'a>(
    ctx: &'a mut Ctx,
    doc: &'a Document,
    ptype: &'a str,
    user: &'a str,
) -> BoxFuture<'a, FrappeResult<bool>> {
    Box::pin(async move {
        let Some(target) = text(doc, "document_type").filter(|t| !t.is_empty()) else {
            return Ok(false);
        };
        let found = karat_db::sql(
            &mut ctx.db,
            "SELECT `name` FROM `tabDocType` WHERE `name` = ? LIMIT 1",
            &[Value::from(target.as_str())],
        )
        .await?;
        if found.is_empty() {
            return Ok(false);
        }
        let user = user_or_session(ctx, user);
        crate::has_permission(ctx, HasPerm::new(&target, ptype).user(&user).quiet()).await
    })
}

fn attachment_query<'a>(
    ctx: &'a mut Ctx,
    user: &'a str,
    _doctype: &'a str,
) -> BoxFuture<'a, FrappeResult<Option<PermCond>>> {
    Box::pin(async move {
        let user = user_or_session(ctx, user);
        if user == ADMINISTRATOR {
            return Ok(None);
        }
        let readable = doctypes_with_read(ctx, &user).await?;
        let cond = if readable.is_empty() {
            Expr::cust("1 = 0")
        } else {
            col("Attachment Queue", "document_type").is_in(readable)
        };
        Ok(Some(PermCond::Expr(Condition::all().add(cond))))
    })
}

/// Reports that may be opened; `None` = all (Administrator and System Manager). As upstream, the list belongs to the
/// session user (`DeskViews.get_allowed_reports()`), also when `user` is someone else.
async fn allowed_reports(ctx: &mut Ctx, user: &str) -> FrappeResult<Option<Vec<String>>> {
    if user == ADMINISTRATOR {
        return Ok(None);
    }
    let mine = roles::get_roles(ctx, user).await?;
    if mine.iter().any(|r| r == "System Manager") {
        return Ok(None);
    }
    let session = ctx.user.clone();
    let reports = user_pages_or_reports(ctx, PageOrReport::Report, &session).await?;
    Ok(Some(reports.into_keys().collect()))
}

/// Permitted reports and the rows owned by `user`.
fn prepared_condition(reports: &[String], user: &str) -> PermCond {
    let report = if reports.is_empty() {
        // Upstream writes `in ()`, which MariaDB rejects (1064).
        Expr::cust("`tabPrepared Report`.report_name in ()")
    } else {
        col("Prepared Report", "report_name").is_in(reports.iter().map(String::as_str))
    };
    let owner = col("Prepared Report", "owner").eq(user);
    PermCond::Expr(Condition::all().add(report).add(owner))
}

fn prepared_allows(doc: &Document, reports: &[String], user: &str) -> bool {
    text(doc, "report_name").is_some_and(|r| reports.contains(&r))
        && text(doc, "owner").as_deref() == Some(user)
}

fn prepared_has_permission<'a>(
    ctx: &'a mut Ctx,
    doc: &'a Document,
    _ptype: &'a str,
    user: &'a str,
) -> BoxFuture<'a, FrappeResult<bool>> {
    Box::pin(async move {
        let user = user_or_session(ctx, user);
        let reports = allowed_reports(ctx, &user).await?;
        Ok(reports.is_none_or(|r| prepared_allows(doc, &r, &user)))
    })
}

fn prepared_query<'a>(
    ctx: &'a mut Ctx,
    user: &'a str,
    _doctype: &'a str,
) -> BoxFuture<'a, FrappeResult<Option<PermCond>>> {
    Box::pin(async move {
        let user = user_or_session(ctx, user);
        let reports = allowed_reports(ctx, &user).await?;
        Ok(reports.map(|r| prepared_condition(&r, &user)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn own_prepared_report() {
        let reports = ["KT Report".to_owned()];
        let mut doc = Document::new("Prepared Report");
        doc.set("owner", "a@x.id");
        doc.set("report_name", "KT Report");
        assert!(prepared_allows(&doc, &reports, "a@x.id"));
        assert!(!prepared_allows(&doc, &reports, "b@x.id"));
        assert!(!prepared_allows(&doc, &[], "a@x.id"));
        doc.set("report_name", "Lain");
        assert!(!prepared_allows(&doc, &reports, "a@x.id"));
    }
}
