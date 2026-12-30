//! Port of the Comment permission hooks (FR-PERM-6, M4-D11, stage S13): `frappe/core/doctype/comment/comment.py`
//! `has_permission` (134-160) and `get_permission_query_conditions` (163-178), registered in
//! `frappe/hooks.py:has_permission`/`permission_query_conditions` for the DocType `Comment`.
//!
//! - `has_permission`: only `ptype == "read"` is checked; a Comment is readable as far as the document it refers to
//!   is readable (`frappe.has_permission(reference_doctype, "read", doc=reference_name, user=user)`, without a log).
//!   A Comment -> Comment chain is followed for at most [`MAX_COMMENT_CHAIN_DEPTH`] steps; a circular chain or a
//!   missing Comment reference is rejected. Also used by `comment.py:get_document_comments` (a probe per Comment type,
//!   `karat_desk::form::docinfo`).
//! - `get_permission_query_conditions`: Administrator without a condition; other users only Comments without a
//!   reference or whose `reference_doctype` is in `permissions.py:get_doctypes_with_read(user)` (not the
//!   `request_cache` version).

use super::{col, text};
use crate::{ADMINISTRATOR, HasPerm, has_permission, sql};
use karat_core::{BoxFuture, Ctx, Document, FrappeResult, Value};
use karat_db::query::plan::PermCond;
use karat_sdk::perm_hooks::{HasPermissionHook, QueryConditionHook};
use sea_query::{Condition, Expr, ExprTrait, Query};

const COMMENT_HAS_PERMISSION: &str = "frappe.core.doctype.comment.comment.has_permission";
const COMMENT_QUERY: &str = "frappe.core.doctype.comment.comment.get_permission_query_conditions";

/// `comment.py:MAX_COMMENT_CHAIN_DEPTH`.
pub const MAX_COMMENT_CHAIN_DEPTH: usize = 10;

/// Manifest paths of `has_permission` ported by this submodule.
pub const PORTED_HAS_PERMISSION: [&str; 1] = [COMMENT_HAS_PERMISSION];

/// Manifest paths of `permission_query_conditions` ported by this submodule.
pub const PORTED_QUERY: [&str; 1] = [COMMENT_QUERY];

/// This submodule's `has_permission` implementation for the manifest `path` (None = not owned by this submodule).
pub fn has_permission_hook(path: &str) -> Option<HasPermissionHook> {
    (path == COMMENT_HAS_PERMISSION).then_some(comment_has_permission as HasPermissionHook)
}

/// This submodule's `permission_query_conditions` implementation for the manifest `path` (None = not owned by this
/// submodule).
pub fn query_conditions_hook(path: &str) -> Option<QueryConditionHook> {
    (path == COMMENT_QUERY).then_some(comment_query as QueryConditionHook)
}

/// Text value that is truthy in Python (not None and not `""`).
fn truthy_text(doc: &Document, field: &str) -> Option<String> {
    text(doc, field).filter(|s| !s.is_empty())
}

/// `frappe.db.get_value("Comment", name, ["reference_doctype", "reference_name"])`: `None` when the row does not exist,
/// otherwise the pair of values (None/`""` stay as they are, the caller checks truthiness).
async fn comment_reference(
    ctx: &mut Ctx,
    name: &str,
) -> FrappeResult<Option<(Option<String>, Option<String>)>> {
    let stmt = Query::select()
        .columns(["reference_doctype", "reference_name"])
        .from(sql::table("Comment"))
        .and_where(Expr::col("name").eq(name))
        .limit(1)
        .to_owned();
    let rows = karat_db::qb::select(&mut ctx.db, &stmt).await?;
    Ok(rows.into_iter().next().map(|r| {
        let get = |k: &str| match r.get(k) {
            None | Some(Value::Null) => None,
            Some(v) => Some(sql::py_str(v)),
        };
        (get("reference_doctype"), get("reference_name"))
    }))
}

/// `comment.py:has_permission(doc, ptype="read", user=None)`.
pub async fn comment_allows(
    ctx: &mut Ctx,
    doc: &Document,
    ptype: &str,
    user: &str,
) -> FrappeResult<bool> {
    if ptype != "read" {
        return Ok(true);
    }
    let mut reference_doctype = truthy_text(doc, "reference_doctype");
    let mut reference_name = truthy_text(doc, "reference_name");
    // `seen = {doc.name}`: the `get_document_comments` probe has the name None (never equal to a referenced name).
    let mut seen: Vec<String> = text(doc, "name").into_iter().collect();
    for _ in 0..MAX_COMMENT_CHAIN_DEPTH {
        let (Some(rdt), Some(rdn)) = (reference_doctype.take(), reference_name.take()) else {
            return Ok(true);
        };
        if rdt != "Comment" {
            // `frappe.has_permission(..., throw=False)`: `print_logs=False`.
            let mut req = HasPerm::new(&rdt, "read").name(&rdn).quiet();
            if !user.is_empty() {
                req = req.user(user);
            }
            return has_permission(ctx, req).await;
        }
        if seen.contains(&rdn) {
            break;
        }
        let Some((next_dt, next_dn)) = comment_reference(ctx, &rdn).await? else {
            break;
        };
        seen.push(rdn);
        reference_doctype = next_dt.filter(|s| !s.is_empty());
        reference_name = next_dn.filter(|s| !s.is_empty());
    }
    Ok(false)
}

fn comment_has_permission<'a>(
    ctx: &'a mut Ctx,
    doc: &'a Document,
    ptype: &'a str,
    user: &'a str,
) -> BoxFuture<'a, FrappeResult<bool>> {
    Box::pin(comment_allows(ctx, doc, ptype, user))
}

/// `comment.py:get_permission_query_conditions(user)` for a user other than Administrator: Comments without a reference
/// (`` `tabComment`.`reference_doctype` IS NULL OR `tabComment`.`reference_doctype` = '' ``), plus
/// `` OR `tabComment`.`reference_doctype` IN (<readable>) `` when `readable` is not empty.
pub fn comment_condition(readable: &[String]) -> PermCond {
    let unreferenced = Condition::any()
        .add(col("Comment", "reference_doctype").is_null())
        .add(col("Comment", "reference_doctype").eq(""));
    if readable.is_empty() {
        return PermCond::Expr(unreferenced);
    }
    PermCond::Expr(
        unreferenced
            .add(col("Comment", "reference_doctype").is_in(readable.iter().map(String::as_str))),
    )
}

fn comment_query<'a>(
    ctx: &'a mut Ctx,
    user: &'a str,
    _doctype: &'a str,
) -> BoxFuture<'a, FrappeResult<Option<PermCond>>> {
    Box::pin(async move {
        // `user = user or frappe.session.user`.
        let user = if user.is_empty() {
            ctx.user.clone()
        } else {
            user.to_owned()
        };
        if user == ADMINISTRATOR {
            return Ok(None);
        }
        let readable = super::desk::doctypes_with_read(ctx, &user).await?;
        Ok(Some(comment_condition(&readable)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::{Asterisk, MysqlQueryBuilder};

    fn where_sql(cond: PermCond) -> String {
        let PermCond::Expr(c) = cond else {
            panic!("not a PermCond::Expr");
        };
        Query::select()
            .column(Asterisk)
            .from(sql::table("Comment"))
            .cond_where(c)
            .to_string(MysqlQueryBuilder)
    }

    /// The condition text is equivalent to the upstream string: without readable DocTypes only the `unreferenced`
    /// branch.
    #[test]
    fn conditions_without_readable_doctype() {
        assert_eq!(
            where_sql(comment_condition(&[])),
            "SELECT * FROM `tabComment` WHERE `tabComment`.`reference_doctype` IS NULL OR \
             `tabComment`.`reference_doctype` = ''"
        );
    }

    #[test]
    fn conditions_with_readable_doctype() {
        let readable = vec!["KT Simple".to_owned(), "KT Owned".to_owned()];
        assert_eq!(
            where_sql(comment_condition(&readable)),
            "SELECT * FROM `tabComment` WHERE `tabComment`.`reference_doctype` IS NULL OR \
             `tabComment`.`reference_doctype` = '' OR `tabComment`.`reference_doctype` IN ('KT Simple', 'KT Owned')"
        );
    }

    #[test]
    fn path_manifest() {
        assert!(has_permission_hook(COMMENT_HAS_PERMISSION).is_some());
        assert!(has_permission_hook(COMMENT_QUERY).is_none());
        assert!(query_conditions_hook(COMMENT_QUERY).is_some());
        assert!(query_conditions_hook(COMMENT_HAS_PERMISSION).is_none());
    }

    /// Ctx on a private DB (`KARAT_TEST_SITES`, site `karat.localhost` from the snapshot) with session user `user`.
    async fn db_ctx(user: &str) -> Option<Ctx> {
        let sites = std::env::var("KARAT_TEST_SITES").ok()?;
        let sites = karat_db::Sites::new(std::path::PathBuf::from(sites));
        let site = sites.get("karat.localhost").await.unwrap();
        let ss = karat_db::singles::get_detached(&site, "System Settings")
            .await
            .unwrap();
        let mut ctx = Ctx::new(
            site,
            karat_core::RequestHead::for_test("GET", "/api/method/x", &[]),
            std::sync::Arc::new(karat_core::SystemClock),
            ss,
        );
        let user_type = crate::roles::user_type(&mut ctx, user).await.unwrap();
        ctx.set_user(user, user_type);
        Some(ctx)
    }

    /// A `Comment` probe like a loaded document: `name` and its reference.
    fn probe(name: &str, rdt: &str, rdn: &str) -> Document {
        let mut d = Document::new("Comment");
        d.set("name", name);
        d.set("reference_doctype", rdt);
        d.set("reference_name", rdn);
        d
    }

    /// `comment.py:has_permission` (134-160) on synthetic Comment rows in a transaction that is rolled back, as
    /// user_perm (User Permission KT Simple `kt-simple-seed-1`): direct reference, Comment chain, missing reference,
    /// circular chain, empty reference, a ptype other than read, and the limit MAX_COMMENT_CHAIN_DEPTH (10 hops).
    #[tokio::test]
    async fn comment_chain_db() {
        let user = "user_perm@example.com";
        let Some(mut ctx) = db_ctx(user).await else {
            eprintln!("KARAT_TEST_SITES is not set, skipped");
            return;
        };
        let mut rows: Vec<(String, &str, String)> = vec![
            ("s13-c-ok".into(), "KT Simple", "kt-simple-seed-1".into()),
            ("s13-c-deny".into(), "KT Simple", "kt-simple-seed-2".into()),
            ("s13-c-chain1".into(), "Comment", "s13-c-ok".into()),
            ("s13-c-chain2".into(), "Comment", "s13-c-chain1".into()),
            ("s13-c-chain-deny".into(), "Comment", "s13-c-deny".into()),
            ("s13-c-missing".into(), "Comment", "s13-c-tidak-ada".into()),
            ("s13-c-loop-a".into(), "Comment", "s13-c-loop-b".into()),
            ("s13-c-loop-b".into(), "Comment", "s13-c-loop-a".into()),
            ("s13-c-empty".into(), "Comment", String::new()),
            ("s13-d-0".into(), "KT Simple", "kt-simple-seed-1".into()),
        ];
        for i in 1..=10 {
            rows.push((format!("s13-d-{i}"), "Comment", format!("s13-d-{}", i - 1)));
        }
        for (name, rdt, rdn) in &rows {
            karat_db::sql(
                &mut ctx.db,
                "INSERT INTO `tabComment` (`name`, `creation`, `modified`, `comment_type`, `reference_doctype`, \
                 `reference_name`) VALUES (?, NOW(6), NOW(6), 'Info', ?, ?)",
                &[
                    Value::from(name.as_str()),
                    Value::from(*rdt),
                    Value::from(rdn.as_str()),
                ],
            )
            .await
            .unwrap();
        }
        let get = |name: &str| {
            let (_, rdt, rdn) = rows.iter().find(|r| r.0 == name).unwrap();
            probe(name, rdt, rdn)
        };
        for (name, want) in [
            ("s13-c-ok", true),
            ("s13-c-deny", false),
            ("s13-c-chain2", true),
            ("s13-c-chain-deny", false),
            ("s13-c-missing", false),
            ("s13-c-loop-a", false),
            ("s13-c-empty", true),
            ("s13-d-9", true),
            ("s13-d-10", false),
        ] {
            let doc = get(name);
            let got = comment_allows(&mut ctx, &doc, "read", user).await.unwrap();
            assert_eq!(got, want, "{name}");
        }
        // A ptype other than read is not checked; a Comment without a reference may be read.
        let deny = get("s13-c-deny");
        assert!(
            comment_allows(&mut ctx, &deny, "write", user)
                .await
                .unwrap()
        );
        let bare = probe("s13-c-bare", "", "");
        assert!(comment_allows(&mut ctx, &bare, "read", user).await.unwrap());
        ctx.db.rollback_and_chain().await.unwrap();
    }
}
