//! Environment of the async query engine (FR-DB-1, M2-D6, docs/m2/query.md 7.1).
//!
//! Upstream's `database/query.py:Engine` reads globals in the middle of building a query: `frappe.get_meta`,
//! `frappe.db.get_table_columns`, `frappe.db.sql` (nested set, child query), `frappe.session.user`, today's date in the
//! System Settings time zone, and the permission functions. Karat passes all of them through [`QueryEnv`] so that
//! `karat-db` stays independent of `karat-meta`/`karat-perm` (crate graph M2-D7):
//!
//! - `karat-meta` (stage S5, `src/query_env.rs`) implements [`QueryEnv`] for `Ctx` without permissions
//!   ([`QueryEnv::perm`] = `None`, the counterpart of `ignore_permissions=True`).
//! - `karat-perm` (stage S8) implements [`QueryEnv`] **and** [`QueryPermission`] on one struct that holds
//!   `&mut Ctx`, and `perm()` returns `Some(self)`. Permission answers are pure data
//!   ([`crate::query::plan`]); there is no "rebuild when data is needed" pattern.
//!
//! `get_query` (S5) becomes `async fn get_query(q: &GetQuery<'_>, env: &mut dyn QueryEnv)`. `Access::User` (S-QUERY-01)
//! is replaced by `Access::{Ignore, Perm}`: `Perm` requires `env.perm()` to be set; Administrator goes through the plan
//! too.

use super::QueryResult;
use super::plan::{CondPlan, CondRequest, DocPlan, DocPlanRequest, PermPlan, PlanRequest};
use karat_core::{BoxFuture, DocMeta, Message, Tx};
use std::collections::HashMap;
use std::sync::Arc;
use time::{Date, PrimitiveDateTime, Weekday};

/// Environment of one query engine call (trait object: `&mut dyn QueryEnv`).
pub trait QueryEnv: Send {
    /// `frappe.get_meta(doctype)` (meta cache). `Ok(None)`: the DocType does not exist; the engine picks the upstream
    /// error that fits the spot.
    fn meta<'a>(&'a mut self, doctype: &'a str)
    -> BoxFuture<'a, QueryResult<Option<Arc<DocMeta>>>>;

    /// `frappe.db.get_table_columns(doctype)` in ordinal order (cache `table_columns::`). `Ok(None)`: the table does
    /// not exist (`TableMissingError` = `MySQLdb.ProgrammingError: ('DocType', '<dt>')`). Used as the
    /// FR-DB-4 column allowlist (M2-D8).
    fn table_columns<'a>(
        &'a mut self,
        doctype: &'a str,
    ) -> BoxFuture<'a, QueryResult<Option<Arc<Vec<String>>>>>;

    /// Request transaction (`frappe.db`): nested set `lft/rgt` queries, `ChildQuery`, execution.
    fn tx(&mut self) -> &mut Tx;

    /// `frappe.session.user`.
    fn session_user(&self) -> &str;

    /// `frappe.utils.now_datetime()`: naive, System Settings time zone (D-2).
    fn now(&self) -> QueryResult<PrimitiveDateTime>;

    /// `frappe.utils.getdate()` of today.
    fn today(&self) -> QueryResult<Date> {
        Ok(self.now()?.date())
    }

    /// `utils/data.py:get_first_day_of_the_week()` (System Settings `first_day_of_the_week`, default Sunday).
    fn first_day_of_week(&self) -> Weekday;

    /// Permission provider. `None` = `ignore_permissions=True` (`frappe.get_all`, internal callers).
    fn perm(&mut self) -> Option<&mut dyn QueryPermission>;

    /// A `frappe.msgprint` that happens in the middle of building a query whose error is then wrapped (stage S7): the
    /// message of a `frappe.throw` inside nested filters goes into the request's `message_log` before the wrapper
    /// message `Error parsing nested filters` (`database/query.py:Engine.apply_filters`). The request environment puts
    /// it in `ctx.message_log` (unless `flags.mute_messages`); the default drops it (tests without `Ctx`).
    fn log_message(&mut self, _msg: Message) {}
}

/// Permission questions of the query engine (`karat-perm`). All answers are data ([`crate::query::plan`]); `Err` is
/// only for real failures (DB, D-4 for a hook that is not ported yet).
pub trait QueryPermission: Send {
    /// `Engine.user`.
    fn user(&self) -> &str;

    /// Start of `Engine.get_query`: the effective `parent_doctype`, `check_select_permission`, `permission_doctype`.
    fn plan<'a>(&'a mut self, req: PlanRequest<'a>) -> BoxFuture<'a, QueryResult<PermPlan>>;

    /// Permitted fields, filterable fields, permlevel, readability of link targets, and masks for one table. May be
    /// cached per call (the counterpart of `Engine.permitted_fields_cache`).
    fn doc_plan<'a>(
        &'a mut self,
        req: DocPlanRequest<'a>,
    ) -> BoxFuture<'a, QueryResult<Arc<DocPlan>>>;

    /// `Engine.get_permission_conditions(doctype, table)`: called at the end of `get_query` for the permission table
    /// and on a link join (`LinkTableField.apply_join`).
    fn conditions<'a>(&'a mut self, req: CondRequest<'a>) -> BoxFuture<'a, QueryResult<CondPlan>>;
}

/// Permission provider with fixed answers, for query engine tests with a hand-made plan (stage S5) and the `karat-perm`
/// comparison tests (stage S8). A key that is not registered gives `QueryError::Unsupported`.
#[derive(Debug, Clone)]
pub struct FixedPermission {
    pub user: String,
    pub plan: PermPlan,
    /// Key `(doctype, parenttype, ptype)`; `ptype` None = a request without an explicit type.
    pub docs: HashMap<(String, Option<String>, Option<super::plan::PlanType>), Arc<DocPlan>>,
    /// Key `(doctype, table)`.
    pub conds: HashMap<(String, String), CondPlan>,
}

impl QueryPermission for FixedPermission {
    fn user(&self) -> &str {
        &self.user
    }

    fn plan<'a>(&'a mut self, _req: PlanRequest<'a>) -> BoxFuture<'a, QueryResult<PermPlan>> {
        Box::pin(async move { Ok(self.plan.clone()) })
    }

    fn doc_plan<'a>(
        &'a mut self,
        req: DocPlanRequest<'a>,
    ) -> BoxFuture<'a, QueryResult<Arc<DocPlan>>> {
        Box::pin(async move {
            let key = (
                req.doctype.to_owned(),
                req.parenttype.map(str::to_owned),
                req.ptype,
            );
            self.docs.get(&key).cloned().ok_or_else(|| {
                super::QueryError::unsupported(format!("FixedPermission without a DocPlan {key:?}"))
            })
        })
    }

    fn conditions<'a>(&'a mut self, req: CondRequest<'a>) -> BoxFuture<'a, QueryResult<CondPlan>> {
        Box::pin(async move {
            let key = (req.doctype.to_owned(), req.table.to_owned());
            self.conds.get(&key).cloned().ok_or_else(|| {
                super::QueryError::unsupported(format!(
                    "FixedPermission without a condition {key:?}"
                ))
            })
        })
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::super::plan::{PermCond, PermTable, PlanType};
    use super::*;

    fn fixed() -> FixedPermission {
        let mut docs = HashMap::new();
        docs.insert(
            ("KT Simple".to_owned(), None, None),
            Arc::new(DocPlan {
                doctype: "KT Simple".into(),
                parenttype: None,
                ptype: PlanType::Read,
                has_permissions: true,
                permitted: vec!["name".into()],
                filterable: vec!["name".into()],
                permlevel_access: vec![Some(0)],
                readable: true,
                masked: Vec::new(),
            }),
        );
        let mut conds = HashMap::new();
        conds.insert(
            ("KT Simple".to_owned(), "tabKT Simple".to_owned()),
            CondPlan::Restricted(PermCond::UserPerm {
                table: "tabKT Simple".into(),
                column: "name".into(),
                docs: vec!["kt-simple-seed-1".into()],
                strict: false,
            }),
        );
        FixedPermission {
            user: "user_perm@example.com".into(),
            plan: PermPlan {
                user: "user_perm@example.com".into(),
                doctype: "KT Simple".into(),
                parent_doctype: None,
                has_select: true,
                permission_doctype: "KT Simple".into(),
                permission_table: PermTable::Own,
                ptype: PlanType::Read,
                ignore_user_permissions: false,
                reference_doctype: None,
            },
            docs,
            conds,
        }
    }

    #[tokio::test]
    async fn fixed_permission_as_trait_object() {
        let mut f = fixed();
        let p: &mut dyn QueryPermission = &mut f;
        assert_eq!(p.user(), "user_perm@example.com");
        let plan = p
            .plan(PlanRequest {
                doctype: "KT Simple",
                parent_doctype: None,
                reference_doctype: None,
                ignore_user_permissions: false,
            })
            .await
            .unwrap();
        assert!(plan.has_select);
        let doc = p
            .doc_plan(DocPlanRequest {
                doctype: "KT Simple",
                parenttype: None,
                ptype: None,
            })
            .await
            .unwrap();
        assert!(doc.is_permitted("name"));
        let missing = p
            .doc_plan(DocPlanRequest {
                doctype: "KT Child",
                parenttype: Some("KT Parent"),
                ptype: None,
            })
            .await;
        assert!(missing.is_err());
        let cond = p
            .conditions(CondRequest {
                doctype: "KT Simple",
                table: "tabKT Simple",
                aliased: false,
                reference_doctype: None,
                ignore_user_permissions: false,
                other_tables: &[],
            })
            .await
            .unwrap();
        assert!(matches!(
            cond,
            CondPlan::Restricted(PermCond::UserPerm { .. })
        ));
    }
}
