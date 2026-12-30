//! Nested set filter operators (FR-DB-3): `database/query.py:get_nested_set_hierarchy_result` and the
//! `NESTED_SET_OPERATORS` branch in `Engine._build_criterion_for_simple_filter`
//! (`database/utils.py:NestedSetHierarchy`).
//!
//! Upstream runs two queries while the main query is being **built** (also for `run=0`):
//! `SELECT lft, rgt FROM tab<ref> WHERE name=<value>` (no row -> `lft`/`rgt` = `None`), then the names of the
//! descendants (`lft > l AND rgt < r ORDER BY lft ASC`) or ancestors (`lft < l AND rgt > r ORDER BY lft DESC`). A
//! DocType without an `lft` column fails in the first query with the MariaDB error (`MySQLdb.OperationalError` 1054),
//! like the oracle.

use super::QueryResult;
use super::ast::CmpOp;
use super::ast::{Criterion, Dir, Select, Selected, TableRef, Term};
use super::env::QueryEnv;
use super::filters::operand_eq;
use karat_core::Value;
use serde_json::Value as Json;

/// `NestedSetHierarchy` (`database/utils.py`).
pub const NESTED_SET_OPERATORS: [&str; 5] = [
    "ancestors of",
    "descendants of",
    "not ancestors of",
    "not descendants of",
    "descendants of (inclusive)",
];

/// `hierarchy in ("not ancestors of", "not descendants of")`: the result is used for `NOT IN`.
pub fn is_negated(hierarchy: &str) -> bool {
    matches!(hierarchy, "not ancestors of" | "not descendants of")
}

/// Column value of a query result as the bind value of the next query.
fn bind_of(v: Option<&Value>) -> Term {
    Term::Val(match v {
        Some(Value::Int(i)) => sea_query::Value::BigInt(Some(*i)),
        Some(Value::Float(f)) => sea_query::Value::Double(Some(*f)),
        Some(Value::Str(s)) => sea_query::Value::String(Some(s.clone())),
        Some(Value::Null) | None => sea_query::Value::String(None),
        Some(other) => sea_query::Value::String(Some(super::py::str_of(&other.to_json()))),
    })
}

/// `get_nested_set_hierarchy_result(doctype, name, hierarchy)`: node names (in `lft` order), plus `name` at the end
/// for `descendants of (inclusive)`.
pub async fn hierarchy_result(
    env: &mut dyn QueryEnv,
    doctype: &str,
    name: &Json,
    hierarchy: &str,
) -> QueryResult<Vec<Json>> {
    let table = TableRef::doctype(doctype);
    let col = |c: &str| Term::col(&table, c);

    // `frappe.qb.from_(table).select("lft", "rgt").where(table.name == name).run()[0]`.
    let mut first = Select::new(doctype);
    for c in ["lft", "rgt"] {
        first.select.push(Selected {
            term: col(c),
            alias: None,
        });
    }
    first.wheres.push(operand_eq(col("name"), name));
    let (sql, params) = crate::qb::build(&first.statement())?;
    let rows = crate::sql(env.tx(), &sql, &params).await?;
    let (lft, rgt) = match rows.first() {
        Some(r) => (bind_of(r.get("lft")), bind_of(r.get("rgt"))),
        None => (bind_of(None), bind_of(None)),
    };

    let descendants = matches!(
        hierarchy,
        "descendants of" | "not descendants of" | "descendants of (inclusive)"
    );
    let mut second = Select::new(doctype);
    second.select.push(Selected {
        term: col("name"),
        alias: None,
    });
    let (l_op, r_op, dir) = if descendants {
        (CmpOp::Gt, CmpOp::Lt, Dir::Asc)
    } else {
        (CmpOp::Lt, CmpOp::Gt, Dir::Desc)
    };
    second.wheres.push(Criterion::cmp(col("lft"), l_op, lft));
    second.wheres.push(Criterion::cmp(col("rgt"), r_op, rgt));
    second.order_by.push((col("lft"), dir));
    let (sql, params) = crate::qb::build(&second.statement())?;
    let rows = crate::sql(env.tx(), &sql, &params).await?;
    let mut out: Vec<Json> = rows
        .iter()
        .map(|r| match r.get("name") {
            Some(v) => v.to_json(),
            None => Json::Null,
        })
        .collect();
    if hierarchy == "descendants of (inclusive)" {
        out.push(name.clone());
    }
    Ok(out)
}
