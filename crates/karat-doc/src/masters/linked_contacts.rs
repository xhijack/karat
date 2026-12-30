//! Contacts linked to one document (`contacts/doctype/contact/contact.py:contact_query`).

use karat_core::{Ctx, ExcType, FrappeError, FrappeResult, MsgPrint};
use karat_db::Row;
use karat_db::query::{CondPlan, CondRequest, match_condition};
use sea_query::{Alias, Expr, ExprTrait, Order, Query};

const CONTACT: &str = "Contact";
const TABLE: &str = "tabContact";
const LINK_TABLE: &str = "tabDynamic Link";

pub struct LinkedContacts {
    pub link_doctype: Option<String>,
    pub link_name: Option<String>,
    pub ignore_user_permissions: bool,
    /// Contact fields that are known to exist.
    pub searchfield: String,
    pub txt: String,
    pub start: i64,
    pub page_length: i64,
}

impl LinkedContacts {
    /// `name`, `full_name`, and `company_name` of the contacts the user may read (`get_match_cond`).
    pub async fn run(self, ctx: &mut Ctx) -> FrappeResult<Vec<Row>> {
        let user = ctx.user.clone();
        let request = CondRequest {
            doctype: CONTACT,
            table: TABLE,
            aliased: false,
            reference_doctype: None,
            ignore_user_permissions: self.ignore_user_permissions,
            other_tables: &[],
        };
        let allowed = match karat_perm::query::conditions(ctx, &user, request).await? {
            CondPlan::Unrestricted => None,
            CondPlan::Restricted(cond) => Some(match_condition(&cond)),
            CondPlan::Denied => return Err(insufficient_permission(ctx)),
        };

        let contact = |field: &str| Expr::col((Alias::new(TABLE), Alias::new(field)));
        let link = |field: &str| Expr::col((Alias::new(LINK_TABLE), Alias::new(field)));
        let needle = self.txt.replace('%', "");
        let nearest = Expr::cust_with_values(
            "IF(LOCATE(?, `tabContact`.`full_name`), LOCATE(?, `tabContact`.`company_name`), 99999)",
            [needle.clone(), needle],
        );
        let mut query = Query::select();
        query
            .expr(contact("name"))
            .expr(contact("full_name"))
            .expr(contact("company_name"))
            .from(Alias::new(TABLE))
            .from(Alias::new(LINK_TABLE))
            .and_where(link("parent").eq(contact("name")))
            .and_where(link("parenttype").eq(CONTACT))
            .and_where(link("link_doctype").eq(self.link_doctype))
            .and_where(link("link_name").eq(self.link_name))
            .and_where(contact(&self.searchfield).like(format!("%{}%", self.txt)))
            .order_by_expr(nearest, Order::Asc)
            .order_by_expr(contact("idx"), Order::Desc)
            .order_by_expr(contact("full_name"), Order::Asc)
            .limit(u64::try_from(self.page_length).unwrap_or(0))
            .offset(u64::try_from(self.start).unwrap_or(0));
        if let Some(cond) = allowed {
            query.cond_where(cond);
        }
        Ok(karat_db::qb::select(&mut ctx.db, &query).await?)
    }
}

/// `Engine._raise_permission_error()`.
fn insufficient_permission(ctx: &mut Ctx) -> FrappeError {
    let message = format!("Insufficient Permission for <strong>{CONTACT}</strong>");
    ctx.throw_with(
        MsgPrint::new(message)
            .title("Permission Error")
            .indicator("red")
            .raise(ExcType::PermissionError),
    )
}
