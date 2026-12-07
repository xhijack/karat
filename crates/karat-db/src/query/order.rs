//! `ORDER BY` dan `GROUP BY` (`database/query.py`: `apply_group_by`, `apply_order_by`, `_apply_default_order_by`,
//! `_validate_and_parse_field_for_clause`, `_validate_group_by`, `_validate_order_by`;
//! `database/utils.py:get_doctype_sort_info`), FR-DB-5.
//!
//! - Digit (`"1"`) menjadi identifier kolom tabel utama apa adanya (pypika `orderby(str)` -> `Field(str,
//!   table=_from[0])`), lalu ditolak MariaDB 1054 (tiruan allowlist FR-DB-4).
//! - Alias field/fungsi -> `Field(alias)` tanpa tabel dan tanpa cek permission.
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

/// `_validate_and_parse_field_for_clause(field_name, clause_name)`.
async fn clause_field(
    e: &mut Engine<'_>,
    env: &mut dyn QueryEnv,
    field_name: &str,
    clause: &str,
) -> QueryResult<Term> {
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
    use super::*;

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
