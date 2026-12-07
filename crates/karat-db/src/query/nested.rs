//! Operator nested set filter (FR-DB-3): `database/query.py:get_nested_set_hierarchy_result` dan cabang
//! `NESTED_SET_OPERATORS` di `Engine._build_criterion_for_simple_filter` (`database/utils.py:NestedSetHierarchy`).
//!
//! Upstream menjalankan dua query saat query utama **dibangun** (juga untuk `run=0`): `SELECT lft, rgt FROM
//! tab<ref> WHERE name=<nilai>` (tidak ada baris -> `lft`/`rgt` = `None`), lalu nama turunan (`lft > l AND rgt < r
//! ORDER BY lft ASC`) atau leluhur (`lft < l AND rgt > r ORDER BY lft DESC`). DocType tanpa kolom `lft` gagal di
//! query pertama dengan error MariaDB (`MySQLdb.OperationalError` 1054), seperti oracle.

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

/// `hierarchy in ("not ancestors of", "not descendants of")`: hasilnya dipakai `NOT IN`.
pub fn is_negated(hierarchy: &str) -> bool {
    matches!(hierarchy, "not ancestors of" | "not descendants of")
}

/// Nilai kolom hasil query sebagai nilai bind query berikutnya.
fn bind_of(v: Option<&Value>) -> Term {
    Term::Val(match v {
        Some(Value::Int(i)) => sea_query::Value::BigInt(Some(*i)),
        Some(Value::Float(f)) => sea_query::Value::Double(Some(*f)),
        Some(Value::Str(s)) => sea_query::Value::String(Some(s.clone())),
        Some(Value::Null) | None => sea_query::Value::String(None),
        Some(other) => sea_query::Value::String(Some(super::py::str_of(&other.to_json()))),
    })
}

/// `get_nested_set_hierarchy_result(doctype, name, hierarchy)`: nama node (urutan `lft`), ditambah `name` di akhir
/// untuk `descendants of (inclusive)`.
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
