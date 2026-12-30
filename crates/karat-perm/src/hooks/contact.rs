//! Port of the Contact and Address permission hooks (FR-PERM-6, M4 W13, stage S9):
//! `frappe/contacts/address_and_contact.py` `has_permission` (71-89),
//! `get_permission_query_conditions_for_contact`/`_for_address` (92-97), `get_permission_query_conditions` (100-120),
//! and `get_permitted_and_not_permitted_links` (123-139), registered in
//! `frappe/hooks.py:has_permission`/`permission_query_conditions` for `Contact` and `Address`.
//!
//! Only Link fields (`Meta.get_link_fields`) with `options` Customer, Supplier, Company, or Sales Partner count. Target
//! DocTypes that are in `frappe.permissions.get_doctypes_with_read()` (without a user argument: always the session
//! user, also when the hook is called for another user) become "permitted", the rest "not permitted". Without a "not
//! permitted" link neither hook restricts anything (a site with frappe only: Contact/Address have no such fields).

use super::{col, text};
use crate::{HasPerm, has_permission};
use karat_core::{BoxFuture, Ctx, Document, FrappeResult};
use karat_db::query::plan::PermCond;
use karat_sdk::perm_hooks::{HasPermissionHook, QueryConditionHook};
use sea_query::{Condition, Expr, ExprTrait, Func};

const HAS_PERMISSION: &str = "frappe.contacts.address_and_contact.has_permission";
const QUERY_CONTACT: &str =
    "frappe.contacts.address_and_contact.get_permission_query_conditions_for_contact";
const QUERY_ADDRESS: &str =
    "frappe.contacts.address_and_contact.get_permission_query_conditions_for_address";

/// Manifest paths of `has_permission` ported by this submodule (Contact and Address use the same function).
pub const PORTED_HAS_PERMISSION: [&str; 1] = [HAS_PERMISSION];

/// Manifest paths of `permission_query_conditions` ported by this submodule.
pub const PORTED_QUERY: [&str; 2] = [QUERY_CONTACT, QUERY_ADDRESS];

/// Link target DocTypes that are checked (`get_permitted_and_not_permitted_links`).
const LINKED: [&str; 4] = ["Customer", "Supplier", "Company", "Sales Partner"];

/// This submodule's `has_permission` implementation for the manifest `path` (None = not owned by this submodule).
pub fn has_permission_hook(path: &str) -> Option<HasPermissionHook> {
    (path == HAS_PERMISSION).then_some(contact_has_permission as HasPermissionHook)
}

/// This submodule's `permission_query_conditions` implementation for the manifest `path` (None = not owned by this
/// submodule).
pub fn query_conditions_hook(path: &str) -> Option<QueryConditionHook> {
    match path {
        QUERY_CONTACT => Some(contact_query as QueryConditionHook),
        QUERY_ADDRESS => Some(address_query as QueryConditionHook),
        _ => None,
    }
}

/// One Link field: `(fieldname, options)`.
type LinkField = (String, String);

/// `{"permitted_links": [...], "not_permitted_links": [...]}`.
#[derive(Debug, Default, PartialEq)]
pub struct Links {
    pub permitted: Vec<LinkField>,
    pub not_permitted: Vec<LinkField>,
}

/// Split the Link fields `(fieldname, options)` by the list of DocTypes the session user can read.
pub fn split_links(link_fields: &[LinkField], readable: &[String]) -> Links {
    let mut out = Links::default();
    for (fieldname, options) in link_fields {
        if !LINKED.contains(&options.as_str()) {
            continue;
        }
        let f = (fieldname.clone(), options.clone());
        if readable.contains(options) {
            out.permitted.push(f);
        } else {
            out.not_permitted.push(f);
        }
    }
    out
}

/// `get_permitted_and_not_permitted_links(doctype)`.
async fn permitted_links(ctx: &mut Ctx, doctype: &str) -> FrappeResult<Links> {
    let meta = karat_meta::get_meta(ctx, doctype).await?;
    let fields: Vec<LinkField> = meta
        .link_fields()
        .into_iter()
        .map(|df| {
            (
                df.fieldname().unwrap_or_default().to_owned(),
                df.options().unwrap_or_default().to_owned(),
            )
        })
        .collect();
    // `frappe.permissions.get_doctypes_with_read()` without a user: the session user.
    let readable = super::desk::doctypes_with_read(ctx, "").await?;
    Ok(split_links(&fields, &readable))
}

/// `address_and_contact.py:has_permission(doc, ptype, user)`: true when there is no "not permitted" link, when one
/// of the link fields has a value and `frappe.has_permission(options, ptype, doc=name)` holds (session user, default
/// `print_logs`), or when all link fields are empty.
async fn allows(ctx: &mut Ctx, doc: &Document, ptype: &str) -> FrappeResult<bool> {
    let links = permitted_links(ctx, &doc.doctype).await?;
    if links.not_permitted.is_empty() {
        return Ok(true);
    }
    let mut any_name = false;
    for (fieldname, options) in links.permitted.iter().chain(&links.not_permitted) {
        let Some(name) = text(doc, fieldname).filter(|s| !s.is_empty()) else {
            continue;
        };
        any_name = true;
        if has_permission(ctx, HasPerm::new(options, ptype).name(&name)).await? {
            return Ok(true);
        }
    }
    Ok(!any_name)
}

fn contact_has_permission<'a>(
    ctx: &'a mut Ctx,
    doc: &'a Document,
    ptype: &'a str,
    _user: &'a str,
) -> BoxFuture<'a, FrappeResult<bool>> {
    Box::pin(allows(ctx, doc, ptype))
}

/// `get_permission_query_conditions(doctype)` on the result of [`split_links`]: `None` (empty string) when there is no
/// "not permitted" link; without a "permitted" link `` ( ifnull(`tab<dt>`.`f`, '')='' and ... ) ``; otherwise `` (
/// ifnull(`tab<dt>`.`f`, '')!='' or ... ) `` over the "permitted" links.
pub fn link_condition(doctype: &str, links: &Links) -> Option<PermCond> {
    if links.not_permitted.is_empty() {
        return None;
    }
    let ifnull = |f: &str| Expr::expr(Func::if_null(col(doctype, f), ""));
    if links.permitted.is_empty() {
        let mut c = Condition::all();
        for (f, _) in &links.not_permitted {
            c = c.add(ifnull(f).eq(""));
        }
        return Some(PermCond::Expr(c));
    }
    let mut c = Condition::any();
    for (f, _) in &links.permitted {
        c = c.add(ifnull(f).ne(""));
    }
    Some(PermCond::Expr(c))
}

async fn query_for(ctx: &mut Ctx, doctype: &str) -> FrappeResult<Option<PermCond>> {
    let links = permitted_links(ctx, doctype).await?;
    Ok(link_condition(doctype, &links))
}

fn contact_query<'a>(
    ctx: &'a mut Ctx,
    _user: &'a str,
    _doctype: &'a str,
) -> BoxFuture<'a, FrappeResult<Option<PermCond>>> {
    Box::pin(query_for(ctx, "Contact"))
}

fn address_query<'a>(
    ctx: &'a mut Ctx,
    _user: &'a str,
    _doctype: &'a str,
) -> BoxFuture<'a, FrappeResult<Option<PermCond>>> {
    Box::pin(query_for(ctx, "Address"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::{Asterisk, MysqlQueryBuilder, Query};

    fn lf(f: &str, o: &str) -> LinkField {
        (f.to_owned(), o.to_owned())
    }

    fn where_sql(cond: PermCond) -> String {
        let PermCond::Expr(c) = cond else {
            panic!("not a PermCond::Expr");
        };
        Query::select()
            .column(Asterisk)
            .from(sea_query::Alias::new("tabContact"))
            .cond_where(c)
            .to_string(MysqlQueryBuilder)
    }

    #[test]
    fn link_outside_four_doctypes_ignored() {
        let fields = [lf("user", "User"), lf("address", "Address")];
        let links = split_links(&fields, &["User".into()]);
        assert_eq!(links, Links::default());
        assert_eq!(link_condition("Contact", &links), None);
    }

    #[test]
    fn conditions_without_and_with_permitted_link() {
        let fields = [lf("customer", "Customer"), lf("company", "Company")];
        let none = split_links(&fields, &[]);
        assert_eq!(none.not_permitted.len(), 2);
        let sql = where_sql(link_condition("Contact", &none).expect("condition"));
        assert!(
            sql.ends_with(
                "WHERE IFNULL(`tabContact`.`customer`, '') = '' AND IFNULL(`tabContact`.`company`, '') = ''"
            ),
            "{sql}"
        );
        let some = split_links(&fields, &["Company".into()]);
        assert_eq!(some.permitted, vec![lf("company", "Company")]);
        let sql = where_sql(link_condition("Contact", &some).expect("condition"));
        assert!(
            sql.ends_with("WHERE IFNULL(`tabContact`.`company`, '') <> ''"),
            "{sql}"
        );
    }

    #[test]
    fn path_manifest() {
        assert!(has_permission_hook(HAS_PERMISSION).is_some());
        assert!(query_conditions_hook(QUERY_CONTACT).is_some());
        assert!(query_conditions_hook(QUERY_ADDRESS).is_some());
        assert!(query_conditions_hook(HAS_PERMISSION).is_none());
    }
}
