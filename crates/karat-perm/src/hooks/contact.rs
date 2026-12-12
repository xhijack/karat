//! Port hook permission Contact dan Address (FR-PERM-6, M4 W13, tahap S9): `frappe/contacts/address_and_contact.py`
//! `has_permission` (71-89), `get_permission_query_conditions_for_contact`/`_for_address` (92-97),
//! `get_permission_query_conditions` (100-120), dan `get_permitted_and_not_permitted_links` (123-139), terdaftar di
//! `frappe/hooks.py:has_permission`/`permission_query_conditions` untuk `Contact` dan `Address`.
//!
//! Hanya field Link (`Meta.get_link_fields`) ber-`options` Customer, Supplier, Company, atau Sales Partner yang
//! dihitung. DocType tujuan yang ada di `frappe.permissions.get_doctypes_with_read()` (tanpa argumen user: selalu user
//! sesi, juga saat hook dipanggil untuk user lain) menjadi "permitted", sisanya "not permitted". Tanpa link "not
//! permitted" kedua hook tidak membatasi apa pun (site frappe saja: Contact/Address tidak punya field seperti itu).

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

/// Path manifest `has_permission` yang di-port submodul ini (Contact dan Address memakai fungsi yang sama).
pub const PORTED_HAS_PERMISSION: [&str; 1] = [HAS_PERMISSION];

/// Path manifest `permission_query_conditions` yang di-port submodul ini.
pub const PORTED_QUERY: [&str; 2] = [QUERY_CONTACT, QUERY_ADDRESS];

/// DocType tujuan Link yang diperiksa (`get_permitted_and_not_permitted_links`).
const LINKED: [&str; 4] = ["Customer", "Supplier", "Company", "Sales Partner"];

/// Implementasi `has_permission` submodul ini untuk `path` manifest (None = bukan milik submodul ini).
pub fn has_permission_hook(path: &str) -> Option<HasPermissionHook> {
    (path == HAS_PERMISSION).then_some(contact_has_permission as HasPermissionHook)
}

/// Implementasi `permission_query_conditions` submodul ini untuk `path` manifest (None = bukan milik submodul ini).
pub fn query_conditions_hook(path: &str) -> Option<QueryConditionHook> {
    match path {
        QUERY_CONTACT => Some(contact_query as QueryConditionHook),
        QUERY_ADDRESS => Some(address_query as QueryConditionHook),
        _ => None,
    }
}

/// Satu field Link: `(fieldname, options)`.
type LinkField = (String, String);

/// `{"permitted_links": [...], "not_permitted_links": [...]}`.
#[derive(Debug, Default, PartialEq)]
pub struct Links {
    pub permitted: Vec<LinkField>,
    pub not_permitted: Vec<LinkField>,
}

/// Pilah field Link `(fieldname, options)` menurut daftar DocType yang dapat dibaca user sesi.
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
    // `frappe.permissions.get_doctypes_with_read()` tanpa user: user sesi.
    let readable = super::desk::doctypes_with_read(ctx, "").await?;
    Ok(split_links(&fields, &readable))
}

/// `address_and_contact.py:has_permission(doc, ptype, user)`: benar bila tidak ada link "not permitted", bila salah
/// satu field link terisi dan `frappe.has_permission(options, ptype, doc=name)` (user sesi, `print_logs` bawaan),
/// atau bila semua field link kosong.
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

/// `get_permission_query_conditions(doctype)` atas hasil [`split_links`]: `None` (string kosong) bila tidak ada link
/// "not permitted"; tanpa link "permitted" `` ( ifnull(`tab<dt>`.`f`, '')='' and ... ) ``; selain itu
/// `` ( ifnull(`tab<dt>`.`f`, '')!='' or ... ) `` atas link "permitted".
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
            panic!("bukan PermCond::Expr");
        };
        Query::select()
            .column(Asterisk)
            .from(sea_query::Alias::new("tabContact"))
            .cond_where(c)
            .to_string(MysqlQueryBuilder)
    }

    #[test]
    fn link_di_luar_empat_doctype_diabaikan() {
        let fields = [lf("user", "User"), lf("address", "Address")];
        let links = split_links(&fields, &["User".into()]);
        assert_eq!(links, Links::default());
        assert_eq!(link_condition("Contact", &links), None);
    }

    #[test]
    fn kondisi_tanpa_dan_dengan_link_permitted() {
        let fields = [lf("customer", "Customer"), lf("company", "Company")];
        let none = split_links(&fields, &[]);
        assert_eq!(none.not_permitted.len(), 2);
        let sql = where_sql(link_condition("Contact", &none).expect("kondisi"));
        assert!(
            sql.ends_with(
                "WHERE IFNULL(`tabContact`.`customer`, '') = '' AND IFNULL(`tabContact`.`company`, '') = ''"
            ),
            "{sql}"
        );
        let some = split_links(&fields, &["Company".into()]);
        assert_eq!(some.permitted, vec![lf("company", "Company")]);
        let sql = where_sql(link_condition("Contact", &some).expect("kondisi"));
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
