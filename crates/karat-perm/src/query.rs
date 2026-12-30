//! Permission answers for the query engine (FR-PERM-5, M2-D6, docs/m2/perm.md 2.10): the permission part of
//! `database/query.py:Engine` (`check_select_permission`, `get_permission_type`, `_get_cached_permitted_fields`,
//! `_get_filterable_fields`, `get_permission_conditions`, `requires_owner_constraint`,
//! `get_user_permission_conditions`, `get_doctype_link_fields`, `get_permission_query_conditions`) as pure data
//! ([`PermPlan`], [`DocPlan`], [`CondPlan`]). The error texts and the order of the checks stay with the query engine.
//!
//! [`PermEnv`] implements [`QueryEnv`] **and** [`QueryPermission`] on top of `&mut Ctx` (interfaces.md part 5):
//! `perm()` = `Some(self)`. `Engine.user` may differ from the session user (the `user` argument of `get_list`); masking
//! still uses the session user as upstream.

use crate::fields::{self, get_permission_type};
use crate::role::{RolePerms, get_role_permissions_for};
use crate::{check, hooks, share, user_perm};
use karat_core::{BoxFuture, Ctx, DocMeta, FrappeError, FrappeResult, Tx};
use karat_db::query::plan::{
    CondPlan, CondRequest, DocPlan, DocPlanRequest, MaskedField, PermCond, PermPlan, PermTable,
    PlanRequest, PlanType,
};
use karat_db::query::{QueryEnv, QueryError, QueryPermission, QueryResult};
use karat_meta::query_env::CtxEnv;
use std::collections::HashMap;
use std::sync::Arc;
use time::{PrimitiveDateTime, Weekday};

/// `Engine.check_select_permission` + `parent_doctype`/`permission_doctype`/`permission_table` at the start of
/// `get_query`.
pub async fn plan(ctx: &mut Ctx, user: &str, req: PlanRequest<'_>) -> FrappeResult<PermPlan> {
    let parent_doctype = match req.parent_doctype.filter(|p| !p.is_empty()) {
        Some(p) if karat_meta::is_table(ctx, req.doctype).await? => Some(p.to_owned()),
        _ => None,
    };
    let has_select = check::has_permission(
        ctx,
        check::HasPerm::new(req.doctype, "select")
            .user(user)
            .parent(parent_doctype.as_deref())
            .quiet(),
    )
    .await?;
    let permission_doctype = parent_doctype
        .clone()
        .unwrap_or_else(|| req.doctype.to_owned());
    let permission_table = if !has_select || permission_doctype == req.doctype {
        PermTable::Own
    } else if karat_meta::get_meta(ctx, &permission_doctype)
        .await?
        .issingle()
    {
        PermTable::SingleParent
    } else {
        PermTable::JoinParent
    };
    let ptype = get_permission_type(ctx, req.doctype, None, user).await?;
    Ok(PermPlan {
        user: user.to_owned(),
        doctype: req.doctype.to_owned(),
        parent_doctype,
        has_select,
        permission_doctype,
        permission_table,
        ptype,
        ignore_user_permissions: req.ignore_user_permissions,
        reference_doctype: req.reference_doctype.map(str::to_owned),
    })
}

/// Permitted fields, filterable fields, permlevel, readability (link target), and masks for one table.
pub async fn doc_plan(ctx: &mut Ctx, user: &str, req: DocPlanRequest<'_>) -> FrappeResult<DocPlan> {
    let parenttype = req.parenttype.filter(|p| !p.is_empty());
    let ptype = match req.ptype {
        Some(p) => p,
        None => get_permission_type(ctx, req.doctype, parenttype, user).await?,
    };
    let meta = karat_meta::get_meta(ctx, req.doctype).await?;
    let parent = match parenttype {
        Some(p) if meta.istable() => Some(karat_meta::get_meta(ctx, p).await?),
        _ => None,
    };
    let has_permissions = !meta.permissions_for(parent.as_deref()).is_empty();
    let permitted =
        fields::permitted_fields(ctx, req.doctype, parenttype, user, Some(ptype), true).await?;
    let filterable =
        fields::filterable_fields(ctx, req.doctype, parenttype, Some(ptype), user).await?;
    let permlevel_access =
        fields::permlevel_access(ctx, &meta, ptype.as_str(), parenttype, user).await?;
    let readable = readable(ctx, req.doctype, user).await?;
    let masked = fields::masked_fields(ctx, &meta, parenttype)
        .await?
        .iter()
        .filter_map(|df| {
            Some(MaskedField {
                fieldname: df.fieldname()?.to_owned(),
                fieldtype: df.fieldtype().to_owned(),
                options: df.options().map(str::to_owned),
            })
        })
        .collect();
    Ok(DocPlan {
        doctype: req.doctype.to_owned(),
        parenttype: parenttype.map(str::to_owned),
        ptype,
        has_permissions,
        permitted,
        filterable,
        permlevel_access,
        readable,
        masked,
    })
}

/// `frappe.has_permission(doctype, "select", user) or frappe.has_permission(doctype, "read", user)` (without a log).
async fn readable(ctx: &mut Ctx, doctype: &str, user: &str) -> FrappeResult<bool> {
    for ptype in ["select", "read"] {
        if check::has_permission(ctx, check::HasPerm::new(doctype, ptype).user(user).quiet())
            .await?
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// `Engine.requires_owner_constraint(role_permissions)`: `if_owner` is active and neither select nor read is available
/// without being the owner.
pub fn requires_owner_constraint(perms: &RolePerms) -> bool {
    if !perms.has_if_owner_enabled {
        return false;
    }
    let if_owner = perms.if_owner();
    if if_owner.is_empty() {
        return false;
    }
    for ptype in ["select", "read"] {
        if perms.has(ptype) && !if_owner.contains_key(ptype) {
            return false;
        }
    }
    true
}

/// `Engine.get_user_permission_conditions(doctype, table)`: for the field `name` (options = the DocType itself) and
/// every Link field that is not `ignore_user_permissions`, the documents from the User Permission entries of `options`
/// whose `applicable_for` is empty, equals `reference_doctype` (field `name` only), or equals `doctype`. Strict:
/// `col IN (docs)`; non-strict: `IFNULL(col, '') = '' OR col IN (docs)`.
pub async fn user_permission_conditions(
    ctx: &mut Ctx,
    user: &str,
    doctype: &str,
    table: &str,
    reference_doctype: Option<&str>,
    ignore_user_permissions: bool,
) -> FrappeResult<Vec<PermCond>> {
    if ignore_user_permissions {
        return Ok(Vec::new());
    }
    let up = user_perm::get_user_permissions(ctx, user).await?;
    if up.is_empty() {
        return Ok(Vec::new());
    }
    let meta = karat_meta::get_meta(ctx, doctype).await?;
    let mut link_fields: Vec<(String, String)> = vec![(doctype.to_owned(), "name".to_owned())];
    link_fields.extend(
        meta.link_fields()
            .into_iter()
            .filter(|df| !df.truthy("ignore_user_permissions"))
            .filter_map(|df| Some((df.options()?.to_owned(), df.fieldname()?.to_owned()))),
    );
    let strict = ctx.system_settings.truthy("apply_strict_user_permissions");
    Ok(user_permission_conditions_for(
        &up,
        doctype,
        &link_fields,
        table,
        reference_doctype,
        strict,
    ))
}

/// Pure part of [`user_permission_conditions`]: `link_fields` = `(options, fieldname)` from
/// `Engine.get_doctype_link_fields` (field `name` first) without `ignore_user_permissions` fields.
pub fn user_permission_conditions_for(
    up: &user_perm::UserPerms,
    doctype: &str,
    link_fields: &[(String, String)],
    table: &str,
    reference_doctype: Option<&str>,
    strict: bool,
) -> Vec<PermCond> {
    let mut out = Vec::new();
    for (options, fieldname) in link_fields {
        let entries = up.get(options);
        if entries.is_empty() {
            continue;
        }
        let mut docs = Vec::new();
        for e in entries {
            let applicable = e.applicable_for.as_deref().filter(|a| !a.is_empty());
            let take = match applicable {
                None => true,
                Some(a) if fieldname == "name" && reference_doctype.is_some() => {
                    Some(a) == reference_doctype
                }
                Some(a) => a == doctype,
            };
            if take && let Some(d) = &e.doc {
                docs.push(d.clone());
            }
        }
        if !docs.is_empty() {
            out.push(PermCond::UserPerm {
                table: table.to_owned(),
                column: fieldname.clone(),
                docs,
                strict,
            });
        }
    }
    out
}

/// `Engine.get_permission_conditions(doctype, table)`.
///
/// 1. No role with read/select: only shared documents (`name IN (...)`), or [`CondPlan::Denied`] when there are none.
/// 2. The owner constraint **or** (not both) the User Permission conditions, then the hook conditions.
/// 3. No conditions: [`CondPlan::Unrestricted`]. Otherwise: `AND` of all, then `OR name IN (shared)` when there are
///    shared documents ("shared docs trump all other restrictions").
pub async fn conditions(ctx: &mut Ctx, user: &str, req: CondRequest<'_>) -> FrappeResult<CondPlan> {
    let role_perms = get_role_permissions_for(ctx, req.doctype, user, false).await?;
    if !(role_perms.has("read") || role_perms.has("select")) {
        let shared = share::get_shared(ctx, req.doctype, user, &["read"], None, None).await?;
        if shared.is_empty() {
            return Ok(CondPlan::Denied);
        }
        return Ok(CondPlan::Restricted(PermCond::NameIn {
            table: req.table.to_owned(),
            names: shared,
        }));
    }
    let mut conds = Vec::new();
    if requires_owner_constraint(&role_perms) {
        conds.push(PermCond::OwnerEq {
            table: req.table.to_owned(),
            user: user.to_owned(),
        });
    } else {
        conds.extend(
            user_permission_conditions(
                ctx,
                user,
                req.doctype,
                req.table,
                req.reference_doctype,
                req.ignore_user_permissions,
            )
            .await?,
        );
    }
    conds.extend(
        hooks::permission_query_conditions(ctx, req.doctype, req.table, req.aliased, user).await?,
    );
    if conds.is_empty() {
        return Ok(CondPlan::Unrestricted);
    }
    let cond = if conds.len() == 1 {
        conds.remove(0)
    } else {
        PermCond::All(conds)
    };
    let shared = share::get_shared(ctx, req.doctype, user, &["read"], None, None).await?;
    if shared.is_empty() {
        return Ok(CondPlan::Restricted(cond));
    }
    Ok(CondPlan::Restricted(PermCond::Any(vec![
        cond,
        PermCond::NameIn {
            table: req.table.to_owned(),
            names: shared,
        },
    ])))
}

/// Query engine environment with permissions for one `frappe.get_list` call (`Engine.user` = `user`).
pub struct PermEnv<'c> {
    ctx: &'c mut Ctx,
    user: String,
    /// `Engine.permitted_fields_cache` (per call).
    doc_plans: HashMap<(String, Option<String>, Option<PlanType>), Arc<DocPlan>>,
}

impl<'c> PermEnv<'c> {
    /// `user` None = session user (`user or frappe.session.user`).
    pub fn new(ctx: &'c mut Ctx, user: Option<&str>) -> Self {
        let user = user
            .filter(|u| !u.is_empty())
            .map_or_else(|| ctx.user.clone(), str::to_owned);
        Self {
            ctx,
            user,
            doc_plans: HashMap::new(),
        }
    }

    pub fn ctx(&mut self) -> &mut Ctx {
        self.ctx
    }
}

fn q(e: FrappeError) -> QueryError {
    QueryError::Frappe(e)
}

impl QueryPermission for PermEnv<'_> {
    fn user(&self) -> &str {
        &self.user
    }

    fn plan<'a>(&'a mut self, req: PlanRequest<'a>) -> BoxFuture<'a, QueryResult<PermPlan>> {
        Box::pin(async move { plan(self.ctx, &self.user, req).await.map_err(q) })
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
            if let Some(p) = self.doc_plans.get(&key) {
                return Ok(p.clone());
            }
            let p = Arc::new(doc_plan(self.ctx, &self.user, req).await.map_err(q)?);
            self.doc_plans.insert(key, p.clone());
            Ok(p)
        })
    }

    fn conditions<'a>(&'a mut self, req: CondRequest<'a>) -> BoxFuture<'a, QueryResult<CondPlan>> {
        Box::pin(async move { conditions(self.ctx, &self.user, req).await.map_err(q) })
    }
}

impl QueryEnv for PermEnv<'_> {
    // Meta and table columns are the same as in the environment without permissions (`karat_meta::query_env::CtxEnv`).
    fn meta<'a>(
        &'a mut self,
        doctype: &'a str,
    ) -> BoxFuture<'a, QueryResult<Option<Arc<DocMeta>>>> {
        Box::pin(async move { CtxEnv::new(self.ctx).meta(doctype).await })
    }

    fn table_columns<'a>(
        &'a mut self,
        doctype: &'a str,
    ) -> BoxFuture<'a, QueryResult<Option<Arc<Vec<String>>>>> {
        Box::pin(async move { CtxEnv::new(self.ctx).table_columns(doctype).await })
    }

    fn tx(&mut self) -> &mut Tx {
        &mut self.ctx.db
    }

    fn session_user(&self) -> &str {
        &self.ctx.user
    }

    fn now(&self) -> QueryResult<PrimitiveDateTime> {
        self.ctx.now().map_err(q)
    }

    fn first_day_of_week(&self) -> Weekday {
        // `utils/data.py:get_first_day_of_the_week()`: System Settings `first_day_of_the_week` or Sunday.
        match self
            .ctx
            .system_settings
            .get_str("first_day_of_the_week")
            .unwrap_or("")
        {
            "Monday" => Weekday::Monday,
            "Tuesday" => Weekday::Tuesday,
            "Wednesday" => Weekday::Wednesday,
            "Thursday" => Weekday::Thursday,
            "Friday" => Weekday::Friday,
            "Saturday" => Weekday::Saturday,
            _ => Weekday::Sunday,
        }
    }

    fn perm(&mut self) -> Option<&mut dyn QueryPermission> {
        Some(self)
    }

    fn log_message(&mut self, msg: karat_core::Message) {
        karat_meta::query_env::log_message(self.ctx, msg);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use indexmap::IndexMap;

    fn perms(if_owner: &[(&str, i64)], rights: &[(&str, i64)], enabled: bool) -> RolePerms {
        RolePerms {
            if_owner: Some(
                if_owner
                    .iter()
                    .map(|(k, v)| ((*k).to_owned(), *v))
                    .collect::<IndexMap<_, _>>(),
            ),
            has_if_owner_enabled: enabled,
            rights: rights.iter().map(|(k, v)| ((*k).to_owned(), *v)).collect(),
        }
    }

    fn up_user_perm() -> user_perm::UserPerms {
        use user_perm::{PyNum, UpEntry};
        let e = |doc: &str, applicable_for: Option<&str>, is_default: i64| UpEntry {
            doc: Some(doc.to_owned()),
            applicable_for: applicable_for.map(str::to_owned),
            is_default: PyNum::Int(is_default),
            hide_descendants: PyNum::Int(0),
        };
        user_perm::UserPerms(
            [(
                "KT Simple".to_owned(),
                vec![
                    e("kt-simple-seed-1", None, 0),
                    e("kt-m2-002", None, 1),
                    e("kt-simple-seed-3", Some("KT Parent"), 0),
                ],
            )]
            .into_iter()
            .collect(),
        )
    }

    fn docs_of(c: &[PermCond]) -> Vec<(String, Vec<String>, bool)> {
        c.iter()
            .map(|p| match p {
                PermCond::UserPerm {
                    column,
                    docs,
                    strict,
                    ..
                } => (column.clone(), docs.clone(), *strict),
                other => panic!("not a UserPerm: {other:?}"),
            })
            .collect()
    }

    /// perm.md 2.10 and 4 [K]: `applicable_for`, `reference_doctype` (field `name` only), strict.
    #[test]
    fn user_permission_condition_cases() {
        let up = up_user_perm();
        let name = vec![("KT Simple".to_owned(), "name".to_owned())];
        let c =
            user_permission_conditions_for(&up, "KT Simple", &name, "tabKT Simple", None, false);
        assert_eq!(
            docs_of(&c),
            vec![(
                "name".into(),
                vec!["kt-simple-seed-1".into(), "kt-m2-002".into()],
                false
            )]
        );
        // reference_doctype=KT Parent: the applicable_for KT Parent entry applies to the field `name`.
        let c = user_permission_conditions_for(
            &up,
            "KT Simple",
            &name,
            "tabKT Simple",
            Some("KT Parent"),
            true,
        );
        assert_eq!(docs_of(&c)[0].1.len(), 3);
        assert!(docs_of(&c)[0].2);
        // Another reference_doctype: the applicable_for entry does not match, without falling back to
        // `applicable_for == doctype`.
        let c = user_permission_conditions_for(
            &up,
            "KT Parent",
            &[
                ("KT Parent".to_owned(), "name".to_owned()),
                ("KT Simple".to_owned(), "simple".to_owned()),
            ],
            "tabKT Parent",
            Some("X"),
            false,
        );
        assert_eq!(
            docs_of(&c),
            vec![(
                "simple".into(),
                vec![
                    "kt-simple-seed-1".into(),
                    "kt-m2-002".into(),
                    "kt-simple-seed-3".into()
                ],
                false
            )]
        );
        // DocType without entries: no condition.
        assert!(
            user_permission_conditions_for(
                &up,
                "KT Tree",
                &[("KT Tree".to_owned(), "name".to_owned())],
                "tabKT Tree",
                None,
                false
            )
            .is_empty()
        );
    }

    /// perm.md 4 S1/S2 [K].
    #[test]
    fn owner_constraint() {
        // S1: only if_owner -> constraint.
        let s1 = perms(
            &[("read", 0), ("write", 0)],
            &[("select", 0), ("read", 1), ("write", 0)],
            true,
        );
        assert!(requires_owner_constraint(&s1));
        // S2: read without if_owner -> no constraint.
        let s2 = perms(
            &[("write", 0)],
            &[("select", 0), ("read", 1), ("write", 0)],
            true,
        );
        assert!(!requires_owner_constraint(&s2));
        // if_owner is active but empty (create only).
        assert!(!requires_owner_constraint(&perms(
            &[],
            &[("read", 1)],
            true
        )));
        assert!(!requires_owner_constraint(&perms(
            &[("read", 0)],
            &[("read", 1)],
            false
        )));
        // Administrator (allow_everything).
        let admin = RolePerms {
            if_owner: None,
            has_if_owner_enabled: false,
            rights: [("read".to_owned(), 1)].into_iter().collect(),
        };
        assert!(!requires_owner_constraint(&admin));
    }
}
