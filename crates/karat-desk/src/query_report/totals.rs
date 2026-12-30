//! `desk/query_report.py:add_total_row`.

use super::columns::{Column, fieldname, index_error, text};
use crate::search::translate::Translator;
use karat_core::{ExcType, FrappeError, FrappeResult, Value};
use karat_db::query::py;
use karat_doc::num::flt;
use karat_doc::pyval::{py_type_name, truthy};
use karat_sdk::report::ReportRow;
use time::Duration;

/// `is_tree` and `parent_field`: rows that have a parent are not summed.
#[derive(Debug, Clone, Copy, Default)]
pub struct Tree<'a> {
    pub is_tree: bool,
    pub parent_field: Option<&'a str>,
}

impl Tree<'_> {
    fn is_child(&self, row: &ReportRow) -> bool {
        match (row, self.parent_field) {
            (ReportRow::Dict(d), Some(f)) => self.is_tree && d.get(f).is_some_and(truthy),
            _ => false,
        }
    }
}

/// Fieldtypes of the first column that cannot hold the text `Total`.
const NO_LABEL: &[&str] = &[
    "Currency", "Int", "Float", "Percent", "Date", "Datetime", "Time",
];

/// The total row starts with `_("Total")`.
pub fn has_label(columns: &[Column]) -> bool {
    columns
        .first()
        .is_some_and(|c| !text(c, "fieldtype").is_some_and(|t| NO_LABEL.contains(&t)))
}

/// Adds the total row (a list) at the end of `rows`.
pub fn add_total_row(
    rows: &mut Vec<ReportRow>,
    columns: &[Column],
    tree: Tree<'_>,
    tr: &Translator,
) -> FrappeResult<()> {
    let first_is_dict = matches!(rows.first(), Some(ReportRow::Dict(_)));
    let mut total = Vec::with_capacity(columns.len());
    for (idx, col) in columns.iter().enumerate() {
        total.push(column_total(rows, first_is_dict, idx, col, tree)?);
    }
    let Some(first) = total.first_mut() else {
        return Err(index_error());
    };
    if has_label(columns) {
        *first = Value::Str(tr.tr("Total"));
    }
    rows.push(ReportRow::List(total));
    Ok(())
}

fn column_total(
    rows: &[ReportRow],
    first_is_dict: bool,
    idx: usize,
    col: &Column,
    tree: Tree<'_>,
) -> FrappeResult<Value> {
    let name = fieldname(col);
    let mut fieldtype = col
        .get("fieldtype")
        .filter(|v| !v.is_null())
        .map(|v| v.as_str().map_or_else(|| py::str_of(v), str::to_owned));
    let mut sum: Option<f64> = None;
    let mut time: Option<Duration> = None;
    for row in rows {
        let cell = match cell(row, first_is_dict, idx, name)? {
            Some(c) => c,
            None => continue,
        };
        if fieldtype.is_none() {
            fieldtype = match cell {
                Value::Int(_) | Value::Json(serde_json::Value::Bool(_)) => Some("Int".into()),
                Value::Float(_) => Some("Float".into()),
                _ => None,
            };
        }
        match fieldtype.as_deref() {
            Some("Currency" | "Int" | "Float" | "Percent" | "Duration") => {
                let n = flt(cell);
                if n != 0.0 && !tree.is_child(row) {
                    sum = Some(sum.unwrap_or(0.0) + n);
                }
            }
            Some("Time") if truthy(cell) => {
                let Value::Time(t) = cell else {
                    return Err(FrappeError::new(
                        ExcType::TypeError,
                        format!(
                            "unsupported operand type(s) for +: 'datetime.timedelta' and '{}'",
                            py_type_name(cell)
                        ),
                    ));
                };
                time = Some(time.unwrap_or(Duration::ZERO) + *t);
            }
            _ => {}
        }
    }
    if fieldtype.as_deref() == Some("Link") && text(col, "options") == Some("Currency") {
        let first = rows.first().ok_or_else(index_error)?;
        return Ok(cell(first, first_is_dict, idx, name)?
            .cloned()
            .unwrap_or(Value::Null));
    }
    if fieldtype.as_deref() == Some("Percent") && !rows.is_empty() {
        let count = rows.iter().filter(|r| !tree.is_child(r)).count().max(1);
        return Ok(Value::Float(sum.unwrap_or(0.0) / count as f64));
    }
    Ok(match (sum, time) {
        (Some(n), _) => Value::Float(n),
        (_, Some(t)) => Value::Time(t),
        _ => Value::from(""),
    })
}

/// A cell of one row; None: index outside a list row. The shape of the first row decides how all rows are read.
fn cell<'a>(
    row: &'a ReportRow,
    as_dict: bool,
    idx: usize,
    name: &str,
) -> FrappeResult<Option<&'a Value>> {
    match (row, as_dict) {
        (ReportRow::Dict(d), true) => Ok(Some(d.get(name).unwrap_or(&Value::Null))),
        (ReportRow::List(l), false) => Ok(l.get(idx)),
        (ReportRow::List(_), true) => Err(FrappeError::new(
            ExcType::AttributeError,
            "'list' object has no attribute 'get'",
        )),
        (ReportRow::Dict(d), false) if idx >= d.len() => Ok(None),
        (ReportRow::Dict(_), false) => Err(FrappeError::new(ExcType::KeyError, idx.to_string())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value as Json, json};

    fn columns(types: &[(&str, Json)]) -> Vec<Column> {
        types
            .iter()
            .map(|(name, extra)| {
                let mut c = Column::new();
                c.insert("fieldname".into(), json!(name));
                if let Json::Object(m) = extra {
                    c.extend(m.clone());
                }
                c
            })
            .collect()
    }

    fn dict(cells: &[(&str, Value)]) -> ReportRow {
        ReportRow::Dict(
            cells
                .iter()
                .map(|(k, v)| ((*k).to_owned(), v.clone()))
                .collect(),
        )
    }

    fn total(mut rows: Vec<ReportRow>, cols: &[Column], tree: Tree<'_>) -> Vec<Value> {
        add_total_row(&mut rows, cols, tree, &Translator::identity())
            .unwrap_or_else(|e| panic!("{e:?}"));
        match rows.pop() {
            Some(ReportRow::List(l)) => l,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn sums_per_fieldtype() {
        let cols = columns(&[
            ("name", json!({"fieldtype": "Link", "options": "X"})),
            ("qty", json!({"fieldtype": "Int"})),
            ("auto", json!({"fieldtype": null})),
            ("pct", json!({"fieldtype": "Percent"})),
            ("dur", json!({"fieldtype": "Time"})),
            ("cur", json!({"fieldtype": "Link", "options": "Currency"})),
            ("txt", json!({"fieldtype": "Data"})),
            ("nol", json!({"fieldtype": "Float"})),
        ]);
        let row = |n: i64, parent: &str| {
            dict(&[
                ("name", Value::from("a")),
                ("qty", Value::Int(n)),
                ("auto", Value::Float(0.5)),
                ("pct", Value::Int(50)),
                ("dur", Value::Time(Duration::minutes(n))),
                ("cur", Value::from("IDR")),
                ("txt", Value::Int(9)),
                ("nol", Value::Null),
                ("induk", Value::from(parent)),
            ])
        };
        let rows = vec![row(1, ""), row(2, "a"), row(3, "a")];
        assert_eq!(
            total(rows.clone(), &cols, Tree::default()),
            [
                Value::from("Total"),
                Value::Float(6.0),
                Value::Float(1.5),
                Value::Float(50.0),
                Value::Time(Duration::minutes(6)),
                Value::from("IDR"),
                Value::from(""),
                Value::from(""),
            ]
        );
        // Tree: rows with a parent are skipped, also in the Percent divisor; Time is still summed over all rows.
        let tree = Tree {
            is_tree: true,
            parent_field: Some("induk"),
        };
        let t = total(rows, &cols, tree);
        assert_eq!(
            t[1..5],
            [
                Value::Float(1.0),
                Value::Float(0.5),
                Value::Float(50.0),
                Value::Time(Duration::minutes(6))
            ]
        );
    }

    #[test]
    fn numeric_first_column_and_empty_rows() {
        let cols = columns(&[("qty", json!({"fieldtype": "Int"})), ("a", json!({}))]);
        assert_eq!(
            total(vec![dict(&[])], &cols, Tree::default()),
            [Value::from(""), Value::from("")]
        );
        let cols = columns(&[("a", json!({}))]);
        assert_eq!(
            total(Vec::new(), &cols, Tree::default()),
            [Value::from("Total")]
        );
        let cur = columns(&[("a", json!({"fieldtype": "Link", "options": "Currency"}))]);
        let e = add_total_row(
            &mut Vec::new(),
            &cur,
            Tree::default(),
            &Translator::identity(),
        )
        .err();
        assert_eq!(e.map(|e| e.exc), Some(ExcType::IndexError));
    }
}
