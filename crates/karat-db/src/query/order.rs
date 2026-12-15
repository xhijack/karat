//! `ORDER BY` dan `GROUP BY` (`database/query.py`: `apply_group_by`, `apply_order_by`, `_apply_default_order_by`,
//! `_validate_and_parse_field_for_clause`, `_validate_group_by`, `_validate_order_by`;
//! `database/utils.py:get_doctype_sort_info`), FR-DB-5.
//!
//! - Digit (`"1"`) menjadi identifier kolom tabel utama apa adanya (pypika `orderby(str)` -> `Field(str,
//!   table=_from[0])`), lalu ditolak MariaDB 1054 (tiruan allowlist FR-DB-4).
//! - Alias field/fungsi -> `Field(alias)` tanpa tabel dan tanpa cek permission, kecuali alias yang merujuk kolom
//!   ber-mask (K-M5-6, DEV-45 diperluas: [`masked_alias_guard`], juga untuk nama tanpa tabel yang sama dengan alias).
//! - `` `tabX`.`f` `` -> kolom `tabX` (cek permission filter pada DocType X); kolom tabel asing di ORDER BY/GROUP
//!   BY tidak memicu namespace pypika.
//! - `link.f` / `table.f` -> join ([`super::dynamic`]) dengan cek permission field link dan target, atau field
//!   child menurut permission parent.
//! - Urutan default: `CORE_DOCTYPES` (query.py) -> `creation DESC`; selain itu `sort_field or "creation"`,
//!   `sort_order or "DESC"`, `sort_field` berkoma dipecah `split(maxsplit=1)`. Tanpa arah: compat ASC, qb DESC.

use super::ast::{Dir, TableRef, Term};
use super::dynamic::{self, DynamicField, LinkPerm};
use super::engine::Engine;
use super::env::QueryEnv;
use super::fields::{self, check_field_permission};
use super::plan::DocPlanRequest;
use super::py;
use super::{QueryError, QueryMode, QueryResult};
use karat_core::ExcType;
use serde_json::Value as Json;

/// Satu deklarasi `ORDER BY` hasil `_validate_order_by`: field dan arah (`None` = tanpa arah).
pub(crate) fn split_order_declarations(order_by: &str) -> Vec<(String, Option<String>)> {
    let mut out = Vec::new();
    for declaration in order_by.split(',') {
        let d = karat_core::pystr::py_strip(declaration);
        if d.is_empty() {
            continue;
        }
        let parts: Vec<&str> = d.split_whitespace().collect();
        let last = parts.last().map(|p| p.to_lowercase());
        match last {
            Some(dir) if parts.len() > 1 && (dir == "asc" || dir == "desc") => {
                out.push((parts[..parts.len() - 1].join(" "), Some(dir)));
            }
            _ => out.push((d.to_owned(), None)),
        }
    }
    out
}

/// Arah ORDER BY: compat `desc` -> DESC lainnya ASC; qb `asc` -> ASC lainnya DESC.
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

/// Kolom select `c` ber-mask bagi session user (K-M5-6): tabel utama menurut plan filter dan plan select
/// (`get_masked_fields` tanpa parent dan dengan `parent_doctype`), DocType lain (child atau target link) menurut
/// `doc_plan` tabelnya (child dengan parent = DocType utama).
async fn masked_column(
    e: &Engine<'_>,
    env: &mut dyn QueryEnv,
    c: &super::ast::Column,
) -> QueryResult<bool> {
    let Some(a) = e.applied.as_ref() else {
        return Ok(false);
    };
    let doctype = c.table.as_ref().map_or(e.q.doctype, |t| t.doctype.as_str());
    if doctype == e.q.doctype {
        return Ok(a.filter.is_masked(&c.name) || a.select.is_masked(&c.name));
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
    Ok(plan.is_masked(&c.name))
}

/// K-M5-6 (DEV-45 diperluas): nama ORDER BY/GROUP BY yang sama dengan alias select field (tanpa beda huruf
/// besar/kecil: MariaDB menyelesaikan nama kolom tanpa tabel di ORDER BY ke alias select lebih dulu) yang merujuk kolom
/// ber-mask ditolak seperti alias field tak terbaca di upstream: `validate_args` membuang field itu sehingga aliasnya
/// tidak terdaftar, lalu `check_filter_field_permission(self.doctype, alias)` melempar `You do not have permission to
/// access field: <strong>DocType.alias</strong>`. Upstream melewati alias tanpa cek (`field_name in
/// self.function_aliases or field_name in self.field_aliases`), sehingga urutan dan kelompok nilai ber-mask terbuka.
async fn masked_alias_guard(e: &Engine<'_>, env: &mut dyn QueryEnv, name: &str) -> QueryResult<()> {
    if e.applied.is_none() {
        return Ok(());
    }
    let wanted = name.to_lowercase();
    let mut cols: Vec<super::ast::Column> = Vec::new();
    for s in &e.sel.select {
        if s.alias.as_deref().map(str::to_lowercase).as_deref() == Some(wanted.as_str()) {
            let mut refs = Vec::new();
            s.term.columns(&mut refs);
            cols.extend(refs.into_iter().cloned());
        }
    }
    for c in &cols {
        if masked_column(e, env, c).await? {
            return Err(super::perm::no_field_permission(e.q.doctype, name));
        }
    }
    Ok(())
}

/// `_validate_and_parse_field_for_clause(field_name, clause_name)`.
async fn clause_field(
    e: &mut Engine<'_>,
    env: &mut dyn QueryEnv,
    field_name: &str,
    clause: &str,
) -> QueryResult<Term> {
    masked_alias_guard(e, env, field_name).await?;
    if py::is_digit(field_name) {
        return Ok(Term::col(&e.table, field_name));
    }
    if e.function_aliases.iter().any(|a| a == field_name)
        || e.field_aliases.iter().any(|a| a == field_name)
    {
        return Ok(Term::bare(field_name));
    }
    if field_name.contains('`') {
        if let Some((table_doctype, name)) = fields::parse_backtick_field(field_name)? {
            check_filter(e, env, &table_doctype, None, &name).await?;
            if table_doctype == e.q.doctype {
                // Kolom tabel utama ditulis tanpa nama tabel bila query tanpa join (aturan pypika).
                masked_alias_guard(e, env, &name).await?;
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
    for part in g.split(',') {
        let f = karat_core::pystr::py_strip(part);
        if f.is_empty() {
            continue;
        }
        exprs.push(clause_field(e, env, f, "Group By").await?);
    }
    e.sel.group_by.extend(exprs);
    Ok(())
}

/// `apply_order_by(order_by)` untuk nilai truthy selain sentinel (`_validate_order_by`).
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
    for (field, dir) in split_order_declarations(o) {
        let order = direction(e.q.mode, dir.as_deref());
        parsed.push((clause_field(e, env, &field, "Order By").await?, order));
    }
    e.sel.order_by.extend(parsed);
    Ok(())
}

/// `_apply_default_order_by()`: `get_doctype_sort_info`, kolom `self.table[field_name]` tanpa cek permission.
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
    if sort_field.contains(',') {
        for spec in sort_field.split(',') {
            let spec = karat_core::pystr::py_strip(spec);
            // `split(maxsplit=1)`.
            let mut it = spec.splitn(2, char::is_whitespace);
            let Some(field) = it.next().filter(|f| !f.is_empty()) else {
                continue;
            };
            let rest = it.next().map(karat_core::pystr::py_strip);
            let spec_order = match rest {
                Some(r) if !r.is_empty() => r.to_lowercase(),
                _ => sort_order.to_lowercase(),
            };
            let dir = direction(mode, Some(spec_order.as_str()));
            e.sel.order_by.push((Term::col(&e.table, field), dir));
        }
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
    use serde_json::json;
    use std::collections::HashMap;
    use std::sync::Arc;

    /// `user_limited` tanpa izin unmask atas `title` (Data) KT Simple; field lain terbaca dan bisa difilter.
    fn masked_env() -> TestEnv {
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
            masked: vec![MaskedField {
                fieldname: "title".into(),
                fieldtype: "Data".into(),
                options: None,
            }],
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

    /// Argumen query uji: `(fields, filters, or_filters, order_by, group_by)`.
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

    /// K-M5-6 (DEV-45 diperluas, R0A-2): filter, `or_filters`, ORDER BY, GROUP BY, dan alias ORDER BY/GROUP BY atas
    /// field ber-mask ditolak seperti field permlevel tak terbaca (`You do not have permission to access field`,
    /// judul `Permission Error`); select field ber-mask, field lain, Administrator, dan `ignore_permissions` tetap.
    #[tokio::test]
    async fn field_bermask_di_filter_order_group_k_m5_6() {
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
            (case(name(), None, Some("title asc")), "title"),
            (case(name(), None, Some("qty desc, title")), "title"),
            (
                case(name(), None, Some("`tabKT Simple`.`title` desc")),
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
            (
                case(json!(["name", "title as m"]), None, Some("m asc")),
                "m",
            ),
            // Alias bernama field lain: MariaDB menyelesaikan nama ORDER BY ke alias select lebih dulu.
            (
                case(json!(["name", "title as qty"]), None, Some("qty asc")),
                "qty",
            ),
            (
                case(json!(["name", "title as QTY"]), None, Some("qty")),
                "qty",
            ),
            (
                case(
                    json!(["name", "title as qty"]),
                    None,
                    Some("`tabKT Simple`.`qty`"),
                ),
                "qty",
            ),
            // Argumen fungsi/operator ber-mask (select): nilai ekspresi tidak bisa dimasker aman (`mask_field_value`
            // membiarkan nilai falsy: LOCATE 0, NULLIF NULL, selisih 0).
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

        // `ignore_permissions` (query internal) dan Administrator (tanpa field ber-mask): tidak ada penolakan.
        for (c, _) in &denied {
            let r = build(&mut env, Access::Ignore, c).await;
            assert!(r.is_ok(), "ignore {c:?}: {r:?}");
            let mut admin = TestEnv::new(vec![kt_simple()]);
            let r = build(&mut admin, Access::Perm, c).await;
            assert!(r.is_ok(), "admin {c:?}: {r:?}");
        }
    }

    #[test]
    fn deklarasi_order() {
        assert_eq!(
            split_order_declarations("`tabKT Simple`.`creation` desc, title,qty ASC, qty sideways"),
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
