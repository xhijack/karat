//! Columns and rows of `desk/query_report.py`: `get_column_as_dict`, `normalize_result`, `get_columns_dict`.

use crate::search::link_title::LinkColumn;
use indexmap::IndexMap;
use karat_core::{ExcType, FrappeError, FrappeResult, Value};
use karat_db::query::py;
use karat_sdk::report::{ReportColumn, ReportRow, scrub};
use serde_json::Value as Json;

/// One column after `get_column_as_dict`; always has a `fieldname`.
pub type Column = IndexMap<String, Json>;

/// One row after `normalize_result`.
pub type Row = IndexMap<String, Value>;

/// The columns as response JSON.
pub fn object(col: Column) -> Json {
    Json::Object(col.into_iter().collect())
}

/// The text value of `col.get(key)`; None also for a value that is not text.
pub fn text<'a>(col: &'a Column, key: &str) -> Option<&'a str> {
    col.get(key).and_then(Json::as_str)
}

/// `col["fieldname"]` as a row key.
pub fn fieldname(col: &Column) -> &str {
    text(col, "fieldname").unwrap_or_default()
}

/// `get_column_as_dict(col)`.
pub fn column_as_dict(col: ReportColumn) -> FrappeResult<Column> {
    let spec = match col {
        ReportColumn::Dict(mut d) => {
            if !d.contains_key("fieldname") {
                let label = d.get("label").ok_or_else(|| key_error("label"))?;
                let name = scrub(&py::str_of(label));
                d.insert("fieldname".into(), name.into());
            }
            return Ok(d);
        }
        ReportColumn::Spec(s) => s,
    };
    let parts: Vec<&str> = spec.split(':').collect();
    let mut out = Column::new();
    if let Some(ty) = parts.get(1) {
        match ty.split('/').collect::<Vec<_>>().as_slice() {
            [fieldtype] => {
                out.insert("fieldtype".into(), (*fieldtype).into());
            }
            [fieldtype, options] => {
                out.insert("fieldtype".into(), (*fieldtype).into());
                out.insert("options".into(), (*options).into());
            }
            many => {
                return Err(FrappeError::new(
                    ExcType::ValueError,
                    format!("too many values to unpack (expected 2, got {})", many.len()),
                ));
            }
        }
        if let [_, _, width] = parts.as_slice() {
            out.insert("width".into(), (*width).into());
        }
    }
    let label = parts.first().copied().unwrap_or_default();
    out.insert("label".into(), label.into());
    out.insert("fieldname".into(), scrub(label).into());
    Ok(out)
}

/// Python `KeyError` with a text key.
pub fn key_error(key: &str) -> FrappeError {
    FrappeError::new(ExcType::KeyError, karat_core::pyrepr::py_repr_str(key))
}

/// `normalize_result(result, columns)`: list rows become dicts in column order.
pub fn normalize(rows: Vec<ReportRow>, columns: &[Column]) -> FrappeResult<Vec<Row>> {
    rows.into_iter()
        .map(|row| match row {
            ReportRow::Dict(d) => Ok(d),
            ReportRow::List(cells) => {
                let mut cells = cells.into_iter();
                columns
                    .iter()
                    .map(|col| match cells.next() {
                        Some(v) => Ok((fieldname(col).to_owned(), v)),
                        None => Err(index_error()),
                    })
                    .collect()
            }
        })
        .collect()
}

pub fn index_error() -> FrappeError {
    FrappeError::new(ExcType::IndexError, "list index out of range")
}

/// The columns for `get_report_link_titles`.
pub fn link_columns(columns: &[Column]) -> Vec<Option<LinkColumn>> {
    columns
        .iter()
        .map(|c| {
            Some(LinkColumn {
                fieldname: fieldname(c).to_owned(),
                fieldtype: text(c, "fieldtype").unwrap_or_default().to_owned(),
                options: text(c, "options").map(str::to_owned),
                ignore_user_permissions: c.get("ignore_user_permissions").is_some_and(py::truthy),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn spec(s: &str) -> Json {
        let c = column_as_dict(ReportColumn::Spec(s.into())).unwrap_or_else(|e| panic!("{e:?}"));
        object(c)
    }

    #[test]
    fn text_columns() {
        assert_eq!(
            spec("ID:Link/KT Simple:120").to_string(),
            json!({"fieldtype": "Link", "options": "KT Simple", "width": "120", "label": "ID", "fieldname": "id"})
                .to_string()
        );
        assert_eq!(
            spec("Due Date"),
            json!({"label": "Due Date", "fieldname": "due_date"})
        );
        assert_eq!(
            spec("A::"),
            json!({"fieldtype": "", "width": "", "label": "A", "fieldname": "a"})
        );
        // Width only for exactly three parts.
        assert_eq!(
            spec("A:Data:1:2"),
            json!({"fieldtype": "Data", "label": "A", "fieldname": "a"})
        );
        let e = column_as_dict(ReportColumn::Spec("A:Link/B/C".into())).err();
        assert_eq!(
            e.map(|e| e.exception_line()).as_deref(),
            Some("ValueError: too many values to unpack (expected 2, got 3)")
        );
    }

    #[test]
    fn dict_column_without_fieldname() {
        let col = |v: Json| match v {
            Json::Object(m) => ReportColumn::Dict(m.into_iter().collect()),
            _ => ReportColumn::Spec(String::new()),
        };
        let c = column_as_dict(col(json!({"label": "Total-Qty"}))).ok();
        assert_eq!(
            c.map(object),
            Some(json!({"label": "Total-Qty", "fieldname": "total_qty"}))
        );
        let e = column_as_dict(col(json!({"options": "x"}))).err();
        assert_eq!(
            e.map(|e| e.exception_line()).as_deref(),
            Some("KeyError: 'label'")
        );
    }

    #[test]
    fn list_rows_by_columns() {
        let cols: Vec<Column> = ["a", "b", "a"]
            .iter()
            .filter_map(|s| column_as_dict(ReportColumn::Spec((*s).into())).ok())
            .collect();
        let row = |n: i64| ReportRow::List((1..=n).map(Value::Int).collect());
        let out = normalize(vec![row(4)], &cols).unwrap_or_default();
        assert_eq!(out.len(), 1);
        // Duplicate names: first position, last value; extra cells are dropped.
        assert_eq!(
            out[0]
                .iter()
                .map(|(k, v)| (k.as_str(), v.clone()))
                .collect::<Vec<_>>(),
            [("a", Value::Int(3)), ("b", Value::Int(2))]
        );
        let e = normalize(vec![row(3), row(2)], &cols).err();
        assert_eq!(e.map(|e| e.exc), Some(ExcType::IndexError));
    }
}
