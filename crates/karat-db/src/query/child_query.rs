//! Child query `{table_field: [fields]}` (`database/query.py:ChildQuery`, `query_builder/utils.py:
//! execute_query`, `execute_child_queries`, `mask_child_query_fields`), FR-DB-2.
//!
//! Setelah query utama berjalan dan hasilnya dict dengan `name` di baris pertama, satu query per child query:
//! `frappe.qb.get_query(child, fields=[*fields, "parent", "parentfield"], filters={parenttype, parentfield,
//! parent in names}, order_by="idx asc")` (mode qb, tanpa permission), lalu hasilnya ditempel sebagai list di key
//! `<fieldname>` setiap baris (`row[fieldname] = []` dulu). `parent`/`parentfield` dibuang dari baris anak bila
//! tidak diminta; karena `del d["parent"]` mengubah baris anak itu, baris induk berikutnya dengan `name` sama
//! tidak lagi cocok (`d.parent` = None) seperti upstream.

use super::engine::{Access, GetQuery, SelectQuery, get_query};
use super::env::QueryEnv;
use super::exec::{self, QueryOutput, RunOpts};
use super::plan::MaskedField;
use super::{QueryError, QueryMode, QueryResult};
use crate::Row;
use karat_core::{BoxFuture, ExcType, Value};
use serde_json::{Value as Json, json};

/// `ChildQuery` lengkap (field Table).
#[derive(Debug, Clone, PartialEq)]
pub struct ChildQuery {
    /// Field Table di DocType induk.
    pub fieldname: String,
    /// Field anak yang diminta (setelah disaring permission bila diterapkan).
    pub fields: Vec<Json>,
    pub parent_doctype: String,
    /// `field.options`.
    pub doctype: String,
    /// `get_masked_fields(parenttype)` anak untuk user sesi; None = permission tidak diterapkan (tanpa mask).
    pub masked: Option<Vec<MaskedField>>,
}

/// Isi `query._child_queries`.
#[derive(Debug, Clone, PartialEq)]
pub enum ChildSlot {
    Full(ChildQuery),
    /// `ChildQuery.__init__` untuk field bukan Table berhenti sebelum mengisi atribut.
    Half,
}

/// `str(x)` Python untuk nilai kolom (`str(d.parent) == str(row.name)`).
fn py_str(v: Option<&Value>) -> String {
    match v {
        None | Some(Value::Null) => "None".into(),
        Some(Value::Str(s)) => s.clone(),
        Some(Value::Int(i)) => i.to_string(),
        Some(Value::Float(f)) => karat_core::json::py_float_repr(*f),
        Some(other) => match other.to_json() {
            Json::String(s) => s,
            j => j.to_string(),
        },
    }
}

/// `"x" in child_query.fields` (perbandingan str Python).
fn requested(fields: &[Json], key: &str) -> bool {
    fields.iter().any(|f| f.as_str() == Some(key))
}

/// Jalankan child query `cq` untuk `parent_names` (`ChildQuery.get_query(parent_names).run(as_dict=1)`).
fn run_child<'a>(
    cq: &'a ChildQuery,
    parent_names: Vec<Json>,
    env: &'a mut dyn QueryEnv,
    log: &'a mut Vec<String>,
) -> BoxFuture<'a, QueryResult<Vec<Row>>> {
    Box::pin(async move {
        let mut fields = cq.fields.clone();
        fields.push(Json::String("parent".into()));
        fields.push(Json::String("parentfield".into()));
        let fields = Json::Array(fields);
        let filters = json!({
            "parenttype": cq.parent_doctype,
            "parentfield": cq.fieldname,
            "parent": ["in", parent_names],
        });
        let order = Json::String("idx asc".into());
        let mut q = GetQuery::new(&cq.doctype, &fields);
        q.filters = Some(&filters);
        q.order_by = Some(&order);
        q.access = Access::Ignore;
        q.mode = QueryMode::Qb;
        let built = get_query(&q, env).await?;
        match exec::run(&built, env, &RunOpts::default(), log).await? {
            QueryOutput::Dicts(rows) => Ok(rows),
            _ => Err(QueryError::unsupported("hasil child query bukan dict")),
        }
    })
}

/// `execute_child_queries(queries, result)` lalu `mask_child_query_fields` (hanya bila permission diterapkan).
pub(crate) async fn execute(
    q: &SelectQuery,
    env: &mut dyn QueryEnv,
    out: &mut QueryOutput,
    log: &mut Vec<String>,
) -> QueryResult<()> {
    let QueryOutput::Dicts(rows) = out else {
        return Ok(());
    };
    let first_has_name = rows
        .first()
        .and_then(|r| r.get("name"))
        .is_some_and(|v| karat_core::meta::value_truthy(Some(v)));
    if !first_has_name {
        return Ok(());
    }
    let parent_names: Vec<Json> = rows
        .iter()
        .map(|r| r.get("name").map_or(Json::Null, Value::to_json))
        .collect();
    for slot in &q.child_queries {
        let ChildSlot::Full(cq) = slot else {
            // `child_query.get_query(...)`: atribut pertama yang dibaca adalah `self.parent_doctype`.
            return Err(QueryError::raise(
                ExcType::AttributeError,
                "'ChildQuery' object has no attribute 'parent_doctype'",
            ));
        };
        let mut data = run_child(cq, parent_names.clone(), env, log).await?;
        if q.mask_doctype.is_some()
            && let Some(masked) = &cq.masked
            && !super::is_query_core_doctype(&cq.doctype)
        {
            for d in &mut data {
                for m in masked {
                    if let Some(v) = d.get_mut(&m.fieldname) {
                        *v = exec::mask_field_value(m, v);
                    }
                }
            }
        }
        let keep_parent = requested(&cq.fields, "parent");
        let keep_parentfield = requested(&cq.fields, "parentfield");
        for row in rows.iter_mut() {
            let row_name = py_str(row.get("name"));
            let mut children = Vec::new();
            for d in &mut data {
                let matches = py_str(d.get("parent")) == row_name
                    && d.get("parentfield").and_then(|v| match v {
                        Value::Str(s) => Some(s.as_str()),
                        _ => None,
                    }) == Some(cq.fieldname.as_str());
                if !matches {
                    continue;
                }
                if !keep_parent {
                    d.shift_remove("parent");
                }
                if !keep_parentfield {
                    d.shift_remove("parentfield");
                }
                children.push(Json::Object(
                    d.iter().map(|(k, v)| (k.clone(), v.to_json())).collect(),
                ));
            }
            row.insert(cq.fieldname.clone(), Value::Json(Json::Array(children)));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn str_python() {
        assert_eq!(py_str(None), "None");
        assert_eq!(py_str(Some(&Value::Int(5))), "5");
        assert_eq!(py_str(Some(&Value::from("a"))), "a");
        assert!(requested(&[json!("parent"), json!(1)], "parent"));
        assert!(!requested(&[json!(["parent"])], "parent"));
    }
}
