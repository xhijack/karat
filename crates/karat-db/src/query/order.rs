//! `ORDER BY` and `GROUP BY` (`database/query.py`: `apply_group_by`, `apply_order_by`, `_apply_default_order_by`,
//! `_validate_and_parse_field_for_clause`, `_validate_group_by`, `_validate_order_by`;
//! `database/utils.py:get_doctype_sort_info`), FR-DB-5.
//!
//! - Digits (`"1"`) become a column identifier of the main table as they are (pypika `orderby(str)` -> `Field(str,
//!   table=_from[0])`), then MariaDB rejects them with 1054 (FR-DB-4 allowlist imitation).
//! - Field/function alias -> `Field(alias)` without a table and without a permission check, except an alias that refers
//!   to a masked column (K-M5-6, DEV-45 extended: [`masked_alias_guard`], also for a name without a table equal to an
//!   alias).
//! - `` `tabX`.`f` `` -> column of `tabX` (filter permission check on DocType X); a column of a foreign table in ORDER
//!   BY/ GROUP BY does not trigger the pypika namespace.
//! - `link.f` / `table.f` -> join ([`super::dynamic`]) with a permission check of the link field and the target, or a
//!   child field by the parent's permissions.
//! - Default order: `CORE_DOCTYPES` (query.py) -> `creation DESC`; otherwise `sort_field or "creation"`,
//!   `sort_order or "DESC"`, a `sort_field` with commas is split by `split(maxsplit=1)`. No direction: compat ASC, qb
//!   DESC.
//! - ORDER BY on a field masked for the session user (K-M5-33, DEV-45 extended; G2D-3): declarations from `sort_field`
//!   meta ([`apply_default_order_by`]) and explicit `order_by` declarations ([`apply_order_by`]) that refer to a masked
//!   field are silently replaced in place with upstream's default order for a DocType without `sort_field`
//!   (`creation desc`, once), without a 403; `search_widget` (`idx desc, <get_order_by>, name asc`) then has exactly
//!   upstream's order for a DocType without `sort_field`. GROUP BY on a masked field is still rejected (K-M5-6).

use super::ast::{Column, Dir, TableRef, Term};
use super::bounds::Parts;
use super::dynamic::{self, DynamicField, LinkPerm};
use super::engine::Engine;
use super::env::QueryEnv;
use super::fields::{self, check_field_permission};
use super::plan::DocPlanRequest;
use super::py;
use super::{QueryError, QueryMode, QueryResult};
use karat_core::ExcType;
use karat_core::busy::Pace;
use serde_json::Value as Json;
use std::collections::{HashMap, HashSet};

/// One `ORDER BY` declaration from `_validate_order_by`: field and direction (`None` = no direction).
pub(crate) fn split_order_declarations(
    order_by: &str,
) -> impl Iterator<Item = (String, Option<String>)> {
    order_by.split(',').filter_map(|declaration| {
        let d = karat_core::pystr::py_strip(declaration);
        if d.is_empty() {
            return None;
        }
        let parts: Vec<&str> = d.split_whitespace().collect();
        let last = parts.last().map(|p| p.to_lowercase());
        Some(match last {
            Some(dir) if parts.len() > 1 && (dir == "asc" || dir == "desc") => {
                (parts[..parts.len() - 1].join(" "), Some(dir))
            }
            _ => (d.to_owned(), None),
        })
    })
}

/// Select aliases of one query for `ORDER BY`/`GROUP BY`, indexed once: each declaration looks them up by name.
pub(crate) struct Aliases {
    /// `Engine.function_aliases` and `Engine.field_aliases`.
    known: HashSet<String>,
    /// Columns that the select items refer to, per lower-case alias; empty without permissions.
    columns: HashMap<String, Vec<Column>>,
    /// Answers of [`alias_masked`] per lower-case name.
    masked: HashMap<String, bool>,
}

impl Aliases {
    pub(crate) fn new(e: &Engine<'_>) -> Self {
        let mut columns: HashMap<String, Vec<Column>> = HashMap::new();
        if e.applied.is_some() {
            for s in &e.sel.select {
                if let Some(a) = &s.alias {
                    let mut refs = Vec::new();
                    s.term.columns(&mut refs);
                    columns
                        .entry(a.to_lowercase())
                        .or_default()
                        .extend(refs.into_iter().cloned());
                }
            }
        }
        Self {
            known: e
                .function_aliases
                .iter()
                .chain(&e.field_aliases)
                .cloned()
                .collect(),
            columns,
            masked: HashMap::new(),
        }
    }
}

/// ORDER BY direction: compat `desc` -> DESC, anything else ASC; qb `asc` -> ASC, anything else DESC.
fn direction(mode: QueryMode, dir: Option<&str>) -> Dir {
    match mode {
        QueryMode::Compat if dir == Some("desc") => Dir::Desc,
        QueryMode::Compat => Dir::Asc,
        QueryMode::Qb if dir == Some("asc") => Dir::Asc,
        QueryMode::Qb => Dir::Desc,
    }
}

/// `check_filter_field_permission(doctype, fieldname, parent_doctype)`.
async fn check_filter(
    e: &Engine<'_>,
    env: &mut dyn QueryEnv,
    doctype: &str,
    parent: Option<&str>,
    fieldname: &str,
) -> QueryResult<()> {
    let Some(a) = e.applied.as_ref() else {
        return Ok(());
    };
    check_field_permission(
        env,
        (e.q.doctype, &e.meta, &a.filter),
        doctype,
        parent,
        fieldname,
        true,
    )
    .await
}

/// Select column `c` is masked for the session user (K-M5-6): the main table by the filter plan and the select plan
/// (`get_masked_fields` without a parent and with `parent_doctype`), another DocType (child or link target) by the
/// `doc_plan` of its table (child with parent = the main DocType).
pub(crate) async fn masked_column(
    e: &Engine<'_>,
    env: &mut dyn QueryEnv,
    c: &Column,
) -> QueryResult<bool> {
    let doctype = c.table.as_ref().map_or(e.q.doctype, |t| t.doctype.as_str());
    masked_in(e, env, doctype, &c.name, false).await
}

/// Content of [`masked_column`]. `filterable_only` (G2D-3): a field that does not pass `_get_filterable_fields`
/// (unreadable permlevel) is answered `false`, so that ORDER BY on it stays a 403 through the upstream path
/// ([`clause_field`]) and is not silently replaced.
async fn masked_in(
    e: &Engine<'_>,
    env: &mut dyn QueryEnv,
    doctype: &str,
    fieldname: &str,
    filterable_only: bool,
) -> QueryResult<bool> {
    let Some(a) = e.applied.as_ref() else {
        return Ok(false);
    };
    let unreadable = |p: &super::plan::DocPlan| {
        filterable_only && p.has_permissions && !p.is_filterable(fieldname)
    };
    if doctype == e.q.doctype {
        return Ok(!unreadable(&a.filter)
            && (a.filter.is_masked(fieldname) || a.select.is_masked(fieldname)));
    }
    let parenttype = match env.meta(doctype).await? {
        Some(m) if m.istable() => Some(e.q.doctype),
        _ => None,
    };
    let plan = super::engine::perm_of(env)?
        .doc_plan(DocPlanRequest {
            doctype,
            parenttype,
            ptype: None,
        })
        .await?;
    Ok(!unreadable(&plan) && plan.is_masked(fieldname))
}

/// K-M5-6 (DEV-45 extended): an ORDER BY/GROUP BY name equal to the alias of a select field (ignoring upper/lower case:
/// MariaDB resolves a column name without a table in ORDER BY to a select alias first) that refers to a masked column
/// is rejected like the alias of an unreadable field in upstream: `validate_args` drops that field so that its alias is
/// not registered, then `check_filter_field_permission(self.doctype, alias)` raises
/// `You do not have permission to access field: <strong>DocType.alias</strong>`. Upstream lets an alias pass without a
/// check (`field_name in self.function_aliases or field_name in self.field_aliases`), so the order and grouping of
/// masked values are exposed.
async fn masked_alias_guard(
    e: &Engine<'_>,
    env: &mut dyn QueryEnv,
    aliases: &mut Aliases,
    name: &str,
) -> QueryResult<()> {
    if alias_masked(e, env, aliases, name).await? {
        return Err(super::perm::no_field_permission(e.q.doctype, name));
    }
    Ok(())
}

/// Name `name` equals a select alias (ignoring upper/lower case) that refers to a masked column
/// ([`masked_alias_guard`]).
async fn alias_masked(
    e: &Engine<'_>,
    env: &mut dyn QueryEnv,
    aliases: &mut Aliases,
    name: &str,
) -> QueryResult<bool> {
    let wanted = name.to_lowercase();
    if let Some(known) = aliases.masked.get(&wanted) {
        return Ok(*known);
    }
    let Some(cols) = aliases.columns.get(&wanted) else {
        return Ok(false);
    };
    let mut masked = false;
    for c in cols {
        if masked_column(e, env, c).await? {
            masked = true;
            break;
        }
    }
    aliases.masked.insert(wanted, masked);
    Ok(masked)
}

/// Field `fieldname` of DocType `doctype` is masked for the session user and may be used in a clause (passes
/// `_get_filterable_fields`), see [`masked_in`].
async fn field_masked(
    e: &Engine<'_>,
    env: &mut dyn QueryEnv,
    doctype: &str,
    fieldname: &str,
) -> QueryResult<bool> {
    masked_in(e, env, doctype, fieldname, true).await
}

/// G2D-3 (K-M5-33): the ORDER BY declaration `field_name` refers to a field masked for the session user, with the same
/// name resolution as [`clause_field`]: select alias, `` `tabX`.`f` ``, `link.f`/`child.f` (the link field in the main
/// table and the target field), or a field of the main table. An invalid name is answered `false` so that
/// [`clause_field`] raises its error as usual.
async fn order_field_masked(
    e: &Engine<'_>,
    env: &mut dyn QueryEnv,
    aliases: &mut Aliases,
    field_name: &str,
) -> QueryResult<bool> {
    if e.applied.is_none() {
        return Ok(false);
    }
    if alias_masked(e, env, aliases, field_name).await? {
        return Ok(true);
    }
    if py::is_digit(field_name) || aliases.known.contains(field_name) {
        return Ok(false);
    }
    let main = e.q.doctype;
    if field_name.contains('`') {
        let Ok(Some((table_doctype, name))) = fields::parse_backtick_field(field_name) else {
            return Ok(false);
        };
        if table_doctype == main && alias_masked(e, env, aliases, &name).await? {
            return Ok(true);
        }
        return field_masked(e, env, &table_doctype, &name).await;
    }
    match dynamic::parse(field_name, main, &e.meta, false) {
        Ok(Some(DynamicField::Child {
            doctype, fieldname, ..
        })) => return field_masked(e, env, &doctype, &fieldname).await,
        Ok(Some(DynamicField::Link {
            doctype,
            fieldname,
            link_fieldname,
            ..
        })) => {
            return Ok(field_masked(e, env, main, &link_fieldname).await?
                || field_masked(e, env, &doctype, &fieldname).await?);
        }
        Ok(None) => {}
        Err(_) => return Ok(false),
    }
    if !matches!(fields::is_simple_field(field_name), Ok(true)) {
        return Ok(false);
    }
    field_masked(e, env, main, field_name).await
}

/// Upstream's default order for a DocType without `sort_field` (`get_doctype_sort_info` and
/// `frappe/model/db_query.py:get_order_by`: `creation desc`), the replacement for an ORDER BY declaration on a masked
/// field (G2D-3, K-M5-33).
fn unmasked_default_order(e: &Engine<'_>) -> (Term, Dir) {
    (
        Term::col(&e.table, "creation"),
        direction(e.q.mode, Some("desc")),
    )
}

/// `_validate_and_parse_field_for_clause(field_name, clause_name)`.
async fn clause_field(
    e: &mut Engine<'_>,
    env: &mut dyn QueryEnv,
    aliases: &mut Aliases,
    field_name: &str,
    clause: &str,
) -> QueryResult<Term> {
    masked_alias_guard(e, env, aliases, field_name).await?;
    if py::is_digit(field_name) {
        return Ok(Term::col(&e.table, field_name));
    }
    if aliases.known.contains(field_name) {
        return Ok(Term::bare(field_name));
    }
    if field_name.contains('`') {
        if let Some((table_doctype, name)) = fields::parse_backtick_field(field_name)? {
            check_filter(e, env, &table_doctype, None, &name).await?;
            if table_doctype == e.q.doctype {
                // A column of the main table is written without the table name if the query has no join (pypika's
                // rule).
                masked_alias_guard(e, env, aliases, &name).await?;
            }
            let table = if table_doctype == e.q.doctype {
                e.table.clone()
            } else {
                TableRef::doctype(&table_doctype)
            };
            return Ok(Term::col(&table, &name));
        }
        return Err(QueryError::throw(
            ExcType::ValidationError,
            format!("{clause} has invalid backtick notation: {field_name}"),
        ));
    }
    if let Some(d) = dynamic::parse(field_name, e.q.doctype, &e.meta, false)? {
        let table = match &d {
            DynamicField::Child {
                doctype,
                fieldname,
                parent_doctype,
                parent_fieldname,
                ..
            } => {
                check_filter(e, env, doctype, Some(parent_doctype), fieldname).await?;
                dynamic::join_child(
                    &mut e.sel,
                    doctype,
                    parent_doctype,
                    parent_fieldname.as_deref(),
                )
            }
            DynamicField::Link {
                doctype,
                fieldname,
                link_fieldname,
                ..
            } => {
                let main = e.q.doctype;
                check_filter(e, env, main, None, link_fieldname).await?;
                check_filter(e, env, doctype, None, fieldname).await?;
                let perm = e.applied.as_ref().map(|a| LinkPerm {
                    reference_doctype: a.plan.reference_doctype.as_deref(),
                    ignore_user_permissions: a.plan.ignore_user_permissions,
                });
                dynamic::join_link(
                    &mut e.sel,
                    &mut e.link_aliases,
                    env,
                    perm,
                    doctype,
                    link_fieldname,
                )
                .await?
            }
        };
        return Ok(Term::col(&table, d.fieldname()));
    }
    if !fields::is_simple_field(field_name)? {
        return Err(QueryError::throw(
            ExcType::ValidationError,
            format!(
                "Invalid field format in {clause}: {field_name}. Use 'field', 'link_field.field', or 'child_table.field'."
            ),
        ));
    }
    let main = e.q.doctype;
    check_filter(e, env, main, None, field_name).await?;
    Ok(Term::col(&e.table, field_name))
}

/// `apply_group_by(group_by)` (`_validate_group_by`).
pub(crate) async fn apply_group_by(
    e: &mut Engine<'_>,
    env: &mut dyn QueryEnv,
    group_by: &Json,
) -> QueryResult<()> {
    let Json::String(g) = group_by else {
        return Err(QueryError::throw(
            ExcType::TypeError,
            "Group By must be a string",
        ));
    };
    let mut exprs = Vec::new();
    let mut aliases = Aliases::new(e);
    let (mut parts, mut pace) = (Parts::default(), Pace::default());
    for part in g.split(',') {
        let f = karat_core::pystr::py_strip(part);
        if f.is_empty() {
            continue;
        }
        parts.take(1)?;
        pace.step().await;
        exprs.push(clause_field(e, env, &mut aliases, f, "Group By").await?);
    }
    e.sel.group_by.extend(exprs);
    Ok(())
}

/// `apply_order_by(order_by)` for truthy values other than the sentinel (`_validate_order_by`).
pub(crate) async fn apply_order_by(
    e: &mut Engine<'_>,
    env: &mut dyn QueryEnv,
    order_by: &Json,
) -> QueryResult<()> {
    let Json::String(o) = order_by else {
        return Err(QueryError::throw(
            ExcType::TypeError,
            "Order By must be a string",
        ));
    };
    let mut parsed = Vec::new();
    let mut replaced = false;
    let mut aliases = Aliases::new(e);
    let (mut parts, mut pace) = (Parts::default(), Pace::default());
    for (field, dir) in split_order_declarations(o) {
        parts.take(1)?;
        pace.step().await;
        // G2D-3 (K-M5-33): a declaration on a masked field is not rejected like a filter (403) and not used;
        // `creation desc` takes its place, once. Other declarations are still validated (their errors are still raised
        // as upstream) and do not expose the order of masked values.
        if order_field_masked(e, env, &mut aliases, &field).await? {
            if !replaced {
                parsed.push(unmasked_default_order(e));
                replaced = true;
            }
            continue;
        }
        let order = direction(e.q.mode, dir.as_deref());
        parsed.push((
            clause_field(e, env, &mut aliases, &field, "Order By").await?,
            order,
        ));
    }
    e.sel.order_by.extend(parsed);
    Ok(())
}

/// `_apply_default_order_by()`: `get_doctype_sort_info`, column `self.table[field_name]` without a permission check.
/// G2D-3 (K-M5-33, DEV-45): a `sort_field` column that is masked for the session user (filter or select plan of the
/// main table) is replaced by `creation desc`, once (upstream's order for a DocType without `sort_field`).
pub(crate) fn apply_default_order_by(e: &mut Engine<'_>) {
    let (sort_field, sort_order) = if super::is_query_core_doctype(e.q.doctype) {
        ("creation".to_owned(), "DESC".to_owned())
    } else {
        (
            e.meta
                .get_str("sort_field")
                .filter(|s| !s.is_empty())
                .unwrap_or("creation")
                .to_owned(),
            e.meta
                .get_str("sort_order")
                .filter(|s| !s.is_empty())
                .unwrap_or("DESC")
                .to_owned(),
        )
    };
    let mode = e.q.mode;
    let masked = |e: &Engine<'_>, f: &str| {
        e.applied
            .as_ref()
            .is_some_and(|a| a.filter.is_masked(f) || a.select.is_masked(f))
    };
    let mut replaced = false;
    if sort_field.contains(',') {
        for spec in sort_field.split(',') {
            let spec = karat_core::pystr::py_strip(spec);
            // `split(maxsplit=1)`.
            let mut it = spec.splitn(2, char::is_whitespace);
            let Some(field) = it.next().filter(|f| !f.is_empty()) else {
                continue;
            };
            if masked(e, field) {
                if !replaced {
                    let o = unmasked_default_order(e);
                    e.sel.order_by.push(o);
                    replaced = true;
                }
                continue;
            }
            let rest = it.next().map(karat_core::pystr::py_strip);
            let spec_order = match rest {
                Some(r) if !r.is_empty() => r.to_lowercase(),
                _ => sort_order.to_lowercase(),
            };
            let dir = direction(mode, Some(spec_order.as_str()));
            e.sel.order_by.push((Term::col(&e.table, field), dir));
        }
    } else if masked(e, &sort_field) {
        let o = unmasked_default_order(e);
        e.sel.order_by.push(o);
    } else {
        let dir = direction(mode, Some(sort_order.to_lowercase().as_str()));
        e.sel.order_by.push((Term::col(&e.table, &sort_field), dir));
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::query::engine::{Access, GetQuery, get_query};
    use crate::query::env::FixedPermission;
    use crate::query::perm::tests::kt_simple;
    use crate::query::plan::{CondPlan, DocPlan, MaskedField, PermPlan, PermTable, PlanType};
    use crate::query::testenv::TestEnv;
    use karat_core::Value;
    use serde_json::json;
    use std::collections::HashMap;
    use std::sync::Arc;

    /// `user_limited` without unmask permission on `title` (Data) of KT Simple; other fields are readable and
    /// filterable.
    fn masked_env() -> TestEnv {
        masked_env_with(&["title"])
    }

    fn masked_env_with(masked: &[&str]) -> TestEnv {
        let permitted: Vec<String> = [
            "name",
            "owner",
            "creation",
            "modified",
            "modified_by",
            "docstatus",
            "idx",
            "title",
            "qty",
            "rate",
            "amount",
            "status",
            "posting_date",
            "user",
            "notes",
        ]
        .iter()
        .map(|s| (*s).to_owned())
        .collect();
        let plan = Arc::new(DocPlan {
            doctype: "KT Simple".into(),
            parenttype: None,
            ptype: PlanType::Read,
            has_permissions: true,
            permitted: permitted.clone(),
            filterable: permitted,
            permlevel_access: vec![Some(0)],
            readable: true,
            masked: masked
                .iter()
                .map(|f| MaskedField {
                    fieldname: (*f).into(),
                    fieldtype: "Data".into(),
                    options: None,
                })
                .collect(),
        });
        let mut docs = HashMap::new();
        docs.insert(
            ("KT Simple".to_owned(), None, Some(PlanType::Read)),
            plan.clone(),
        );
        docs.insert(("KT Simple".to_owned(), None, None), plan);
        let mut conds = HashMap::new();
        conds.insert(
            ("KT Simple".to_owned(), "tabKT Simple".to_owned()),
            CondPlan::Unrestricted,
        );
        let user = "user_limited@example.com";
        TestEnv::new(vec![kt_simple()]).fixed(FixedPermission {
            user: user.into(),
            plan: PermPlan {
                user: user.into(),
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
        })
    }

    /// Arguments of the test query: `(fields, filters, or_filters, order_by, group_by)`.
    type Case = (Json, Option<Json>, Option<Json>, Option<Json>, Option<Json>);

    async fn build(env: &mut TestEnv, access: Access, c: &Case) -> QueryResult<()> {
        let (fields, filters, or_filters, order_by, group_by) = c;
        let mut gq = GetQuery::new("KT Simple", fields);
        gq.filters = filters.as_ref();
        gq.or_filters = or_filters.as_ref();
        gq.order_by = order_by.as_ref();
        gq.group_by = group_by.as_ref();
        gq.access = access;
        get_query(&gq, env).await.map(|_| ())
    }

    fn case(fields: Json, filters: Option<Json>, order_by: Option<&str>) -> Case {
        (fields, filters, None, order_by.map(|o| json!(o)), None)
    }

    /// K-M5-6 (DEV-45 extended, R0A-2): filters, `or_filters`, GROUP BY, GROUP BY aliases, and function arguments on a
    /// masked field are rejected like a field of an unreadable permlevel (`You do not have permission to access field`,
    /// title `Permission Error`); selecting a masked field, other fields, Administrator, and `ignore_permissions` stay
    /// the same. ORDER BY on a masked field since K-M5-33: [`masked_order_by_replaced_with_creation_desc_g2d3`].
    #[tokio::test]
    async fn masked_field_in_filter_order_group_k_m5_6() {
        let mut env = masked_env();
        let name = || json!(["name"]);
        let denied: Vec<(Case, &str)> = vec![
            (
                case(name(), Some(json!([["title", "like", "rah%"]])), None),
                "title",
            ),
            (
                case(name(), Some(json!({"title": "rahasia"})), None),
                "title",
            ),
            (
                case(
                    name(),
                    Some(json!([["KT Simple", "title", "in", ["a", "b"]]])),
                    None,
                ),
                "title",
            ),
            (
                case(
                    name(),
                    Some(json!([["title", "between", ["a", "b"]]])),
                    None,
                ),
                "title",
            ),
            (
                case(name(), Some(json!([["title", "is", "set"]])), None),
                "title",
            ),
            (
                case(name(), Some(json!([["title", "not like", "%x"]])), None),
                "title",
            ),
            (
                (name(), None, Some(json!([["title", "=", "x"]])), None, None),
                "title",
            ),
            (
                (
                    json!([{"COUNT": "*", "as": "c"}]),
                    None,
                    None,
                    None,
                    Some(json!("title")),
                ),
                "title",
            ),
            // Masked function/operator arguments (select): the value of an expression cannot be masked safely
            // (`mask_field_value` leaves falsy values alone: LOCATE 0, NULLIF NULL, difference 0).
            (case(json!([{"MAX": "title"}]), None, None), "title"),
            (
                case(json!([{"MAX": "title", "as": "mx"}]), None, Some("mx desc")),
                "title",
            ),
            (
                case(
                    json!([{"LOCATE": ["'ra'", "title"], "as": "p"}]),
                    None,
                    None,
                ),
                "title",
            ),
            (
                case(json!([{"NULLIF": ["title", "'rahasia'"]}]), None, None),
                "title",
            ),
            (
                case(json!([{"IFNULL": ["title", "''"]}]), None, None),
                "title",
            ),
            (
                case(json!([{"SUB": ["qty", "title"], "as": "d"}]), None, None),
                "title",
            ),
            (
                case(
                    json!([{"COUNT": "`tabKT Simple`.`title`", "as": "c"}]),
                    None,
                    None,
                ),
                "title",
            ),
            (
                case(
                    json!([{"ABS": [{"SUB": ["title", 1]}], "as": "d"}]),
                    None,
                    None,
                ),
                "title",
            ),
        ];
        for (c, field) in &denied {
            let err = build(&mut env, Access::Perm, c).await;
            let want = format!(
                "You do not have permission to access field: <strong>KT Simple.{field}</strong>"
            );
            assert!(
                matches!(
                    &err,
                    Err(QueryError::Throw {
                        exc: ExcType::PermissionError,
                        message,
                        title: Some("Permission Error"),
                    }) if *message == want
                ),
                "{c:?}: {err:?}"
            );
        }

        let allowed: Vec<Case> = vec![
            case(json!(["name", "title"]), None, None),
            case(
                json!(["name", "title as m", {"MAX": "qty", "as": "mx"}]),
                None,
                None,
            ),
            case(
                json!([{"LOCATE": ["'ra'", "name"], "as": "p"}]),
                None,
                Some("p desc"),
            ),
            case(
                name(),
                Some(json!([["qty", ">", 1], ["name", "like", "kt-%"]])),
                None,
            ),
            case(json!(["name", "qty as q"]), None, Some("q desc")),
            case(json!(["name", "title as m"]), None, Some("qty desc, name")),
            case(name(), None, Some("`tabKT Simple`.`qty` asc")),
            (
                json!([{"COUNT": "*", "as": "c"}]),
                None,
                None,
                None,
                Some(json!("status")),
            ),
        ];
        for c in &allowed {
            let r = build(&mut env, Access::Perm, c).await;
            assert!(r.is_ok(), "{c:?}: {r:?}");
        }

        // `ignore_permissions` (internal queries) and Administrator (no masked fields): nothing is rejected.
        for (c, _) in &denied {
            let r = build(&mut env, Access::Ignore, c).await;
            assert!(r.is_ok(), "ignore {c:?}: {r:?}");
            let mut admin = TestEnv::new(vec![kt_simple()]);
            let r = build(&mut admin, Access::Perm, c).await;
            assert!(r.is_ok(), "admin {c:?}: {r:?}");
        }
    }

    async fn sql_of(
        env: &mut TestEnv,
        access: Access,
        c: &Case,
        distinct: bool,
    ) -> QueryResult<String> {
        let (fields, filters, or_filters, order_by, group_by) = c;
        let mut gq = GetQuery::new("KT Simple", fields);
        gq.filters = filters.as_ref();
        gq.or_filters = or_filters.as_ref();
        gq.order_by = order_by.as_ref();
        gq.group_by = group_by.as_ref();
        gq.access = access;
        gq.distinct = distinct;
        Ok(get_query(&gq, env).await?.sql().unwrap().0)
    }

    /// G2D-3 (K-M5-33, DEV-45): an explicit ORDER BY declaration that refers to a masked field (directly, in backticks,
    /// by a select alias, including an alias named after another field, which MariaDB resolves to the alias first) is
    /// replaced in place by `creation DESC` (once) without a 403; the `search_widget` shape
    /// (`idx desc, <sort_field> asc, name asc`) gets upstream's order for a DocType without `sort_field`. Other
    /// declarations are still validated (a field of an unreadable permlevel stays 403). Administrator and
    /// `ignore_permissions` use the requested order.
    #[tokio::test]
    async fn masked_order_by_replaced_with_creation_desc_g2d3() {
        let mut env = masked_env();
        let name = || json!(["name"]);
        let replaced: Vec<(Case, &str)> = vec![
            (case(name(), None, Some("title asc")), "`creation` DESC"),
            (
                case(name(), None, Some("qty desc, title")),
                "`qty` DESC, `creation` DESC",
            ),
            (
                case(name(), None, Some("title desc, qty asc, title asc")),
                "`creation` DESC, `qty` ASC",
            ),
            (
                case(
                    name(),
                    None,
                    Some("idx desc, title asc, `tabKT Simple`.`name` asc"),
                ),
                "`idx` DESC, `creation` DESC, `name` ASC",
            ),
            (
                case(name(), None, Some("`tabKT Simple`.`title` desc")),
                "`creation` DESC",
            ),
            (
                case(json!(["name", "title as m"]), None, Some("m asc")),
                "`creation` DESC",
            ),
            (
                case(json!(["name", "title as qty"]), None, Some("qty asc")),
                "`creation` DESC",
            ),
            (
                case(json!(["name", "title as QTY"]), None, Some("qty")),
                "`creation` DESC",
            ),
            (
                case(
                    json!(["name", "title as qty"]),
                    None,
                    Some("`tabKT Simple`.`qty`"),
                ),
                "`creation` DESC",
            ),
        ];
        for (c, want) in &replaced {
            let sql = sql_of(&mut env, Access::Perm, c, false).await;
            let sql = sql.unwrap_or_else(|e| panic!("{c:?}: {e:?}"));
            assert!(sql.ends_with(&format!(" ORDER BY {want}")), "{c:?}: {sql}");
            let order = sql.split(" ORDER BY ").nth(1).unwrap_or_default();
            assert!(!order.contains("title"), "{c:?}: {sql}");
            let r = build(&mut env, Access::Ignore, c).await;
            assert!(r.is_ok(), "ignore {c:?}: {r:?}");
            let mut admin = TestEnv::new(vec![kt_simple()]);
            let sql = sql_of(&mut admin, Access::Perm, c, false).await.unwrap();
            assert!(
                !sql.ends_with(" ORDER BY `creation` DESC"),
                "admin {c:?}: {sql}"
            );
        }
        // Another invalid declaration still raises even if there is a masked declaration.
        let bad = case(name(), None, Some("title asc, nope.x"));
        assert!(build(&mut env, Access::Perm, &bad).await.is_err());
        // A masked field whose permlevel is unreadable stays 403 through the upstream path (not silently replaced).
        let mut env2 = masked_env_with(&["title", "secret_note"]);
        for o in ["secret_note asc", "title asc, secret_note desc"] {
            let r = build(&mut env2, Access::Perm, &case(name(), None, Some(o))).await;
            assert!(
                matches!(
                    &r,
                    Err(QueryError::Throw {
                        exc: ExcType::PermissionError,
                        message,
                        ..
                    }) if message == "You do not have permission to access field: <strong>KT Simple.secret_note</strong>"
                ),
                "{o}: {r:?}"
            );
        }
        // GROUP BY on a masked field stays 403 (K-M5-6), ORDER BY on an ordinary field is not replaced.
        let sql = sql_of(
            &mut env,
            Access::Perm,
            &case(name(), None, Some("qty asc")),
            false,
        )
        .await
        .unwrap();
        assert!(sql.ends_with(" ORDER BY `qty` ASC"), "{sql}");
    }

    /// G2D-3: a masked meta `sort_field` column (default sort `_apply_default_order_by`) is replaced by `creation DESC`
    /// in place; ordinary fields and Administrator use `sort_field`.
    #[tokio::test]
    async fn masked_meta_sort_field_replaced_g2d3() {
        for (sort_field, sort_order, masked_want, admin_want) in [
            ("title", "ASC", "`creation` DESC", "`title` ASC"),
            (
                "qty desc, title asc",
                "",
                "`qty` DESC, `creation` DESC",
                "`qty` DESC, `title` ASC",
            ),
            (
                "title desc, qty asc",
                "",
                "`creation` DESC, `qty` ASC",
                "`title` DESC, `qty` ASC",
            ),
            ("qty", "ASC", "`qty` ASC", "`qty` ASC"),
        ] {
            let mut meta = kt_simple();
            meta.set_attr("sort_field", Value::from(sort_field));
            meta.set_attr("sort_order", Value::from(sort_order));
            let mut env = masked_env();
            env.metas.insert("KT Simple".into(), Arc::new(meta.clone()));
            let c = case(json!(["name"]), None, None);
            let sql = sql_of(&mut env, Access::Perm, &c, false).await.unwrap();
            assert!(
                sql.ends_with(&format!(" ORDER BY {masked_want}")),
                "{sort_field}: {sql}"
            );
            let mut admin = TestEnv::new(vec![meta]);
            let sql = sql_of(&mut admin, Access::Perm, &c, false).await.unwrap();
            assert!(
                sql.ends_with(&format!(" ORDER BY {admin_want}")),
                "admin {sort_field}: {sql}"
            );
        }
    }

    /// G2D-2 (K-M5-33, DEV-45): `SELECT DISTINCT` that contains a masked column (directly, alias, backticks) is
    /// rejected like GROUP BY; DISTINCT without a masked column, Administrator, and `ignore_permissions` stay the same.
    #[tokio::test]
    async fn masked_distinct_rejected_g2d2() {
        let mut env = masked_env();
        for fields in [
            json!(["title"]),
            json!(["name", "title"]),
            json!(["title as t"]),
            json!(["`tabKT Simple`.`title`"]),
        ] {
            let c = case(fields.clone(), None, None);
            let err = sql_of(&mut env, Access::Perm, &c, true).await;
            assert!(
                matches!(
                    &err,
                    Err(QueryError::Throw {
                        exc: ExcType::PermissionError,
                        message,
                        title: Some("Permission Error"),
                    }) if message == "You do not have permission to access field: <strong>KT Simple.title</strong>"
                ),
                "{fields}: {err:?}"
            );
            assert!(
                sql_of(&mut env, Access::Perm, &c, false).await.is_ok(),
                "{fields} without distinct"
            );
            assert!(
                sql_of(&mut env, Access::Ignore, &c, true).await.is_ok(),
                "{fields} ignore"
            );
            let mut admin = TestEnv::new(vec![kt_simple()]);
            let sql = sql_of(&mut admin, Access::Perm, &c, true).await.unwrap();
            assert!(sql.starts_with("SELECT DISTINCT"), "admin {fields}: {sql}");
        }
        let c = case(json!(["qty", "status"]), None, None);
        let sql = sql_of(&mut env, Access::Perm, &c, true).await.unwrap();
        assert!(sql.starts_with("SELECT DISTINCT"), "{sql}");
    }

    #[test]
    fn order_declarations() {
        assert_eq!(
            split_order_declarations("`tabKT Simple`.`creation` desc, title,qty ASC, qty sideways")
                .collect::<Vec<_>>(),
            [
                ("`tabKT Simple`.`creation`".into(), Some("desc".into())),
                ("title".into(), None),
                ("qty".into(), Some("asc".into())),
                ("qty sideways".into(), None),
            ]
        );
        assert_eq!(direction(QueryMode::Compat, None), Dir::Asc);
        assert_eq!(direction(QueryMode::Qb, None), Dir::Desc);
        assert_eq!(direction(QueryMode::Qb, Some("asc")), Dir::Asc);
    }
}
