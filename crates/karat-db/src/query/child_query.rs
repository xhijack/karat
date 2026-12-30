//! Child query `{table_field: [fields]}` (`database/query.py:ChildQuery`, `query_builder/utils.py:
//! execute_query`, `execute_child_queries`, `mask_child_query_fields`), FR-DB-2.
//!
//! After the main query has run and its result is dicts with `name` in the first row, there is one query per child
//! query:
//! `frappe.qb.get_query(child, fields=[*fields, "parent", "parentfield"], filters={parenttype, parentfield, parent in
//! names}, order_by="idx asc")` (qb mode, no permissions), then its result is attached as a list under the key
//! `<fieldname>` of each row (`row[fieldname] = []` first). `parent`/`parentfield` are dropped from the child rows if
//! they were not requested; because `del d["parent"]` changes that child row, a later parent row with the same `name`
//! no longer matches (`d.parent` = None), as upstream. Child queries for the same field overwrite each other, so only
//! the last one is run (DEV-83).

use super::bounds::too_large;
use super::engine::{Access, GetQuery, SelectQuery, get_query};
use super::env::QueryEnv;
use super::exec::{self, QueryOutput, RunOpts};
use super::plan::MaskedField;
use super::{QueryError, QueryMode, QueryResult};
use crate::Row;
use indexmap::IndexMap;
use karat_core::busy::Pace;
use karat_core::limits::QUERY_CHILD_COPIES;
use karat_core::{BoxFuture, ExcType, Value};
use serde_json::{Value as Json, json};
use std::collections::HashMap;

/// Complete `ChildQuery` (Table field).
#[derive(Debug, Clone, PartialEq)]
pub struct ChildQuery {
    /// Table field in the parent DocType.
    pub fieldname: String,
    /// Requested child fields (after the permission filter, if it is applied).
    pub fields: Vec<Json>,
    pub parent_doctype: String,
    /// `field.options`.
    pub doctype: String,
    /// The child's `get_masked_fields(parenttype)` for the session user; None = permissions are not applied (no mask).
    pub masked: Option<Vec<MaskedField>>,
}

/// Content of `query._child_queries`.
#[derive(Debug, Clone, PartialEq)]
pub enum ChildSlot {
    Full(ChildQuery),
    /// For a field that is not a Table, `ChildQuery.__init__` stops before it fills the attributes.
    Half,
}

/// Python's `str(x)` for a column value (`str(d.parent) == str(row.name)`).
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

/// `"x" in child_query.fields` (Python str comparison).
fn requested(fields: &[Json], key: &str) -> bool {
    fields.iter().any(|f| f.as_str() == Some(key))
}

/// Run child query `cq` for `parent_names` (`ChildQuery.get_query(parent_names).run(as_dict=1)`).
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
            _ => Err(QueryError::unsupported("child query result is not a dict")),
        }
    })
}

/// `execute_child_queries(queries, result)`, then `mask_child_query_fields` (only if permissions are applied).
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
    // Order of the result keys = first appearance of the field, its content from the last child query.
    let mut queries: IndexMap<&str, &ChildQuery> = IndexMap::new();
    let mut half = false;
    for slot in &q.child_queries {
        let ChildSlot::Full(cq) = slot else {
            half = true;
            break;
        };
        queries.insert(&cq.fieldname, cq);
    }
    let mut copies = QUERY_CHILD_COPIES;
    for cq in queries.into_values() {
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
        let keep = (keep_parent, keep_parentfield);
        attach(rows, data, &cq.fieldname, keep, &mut copies).await?;
    }
    if half {
        // `child_query.get_query(...)`: the first attribute it reads is `self.parent_doctype`.
        return Err(QueryError::raise(
            ExcType::AttributeError,
            "'ChildQuery' object has no attribute 'parent_doctype'",
        ));
    }
    Ok(())
}

/// Attach the child rows `data` to their parent rows (`str(d.parent) == str(row.name) and d.parentfield == fieldname`)
/// under the key `fieldname`; `keep` = `parent` and `parentfield` were requested. The child rows are grouped per parent
/// only once, so the cost is the sum of both sides. If both were requested, parents with the same name get a copy of
/// the same children; the second and later copies use the `copies` budget.
async fn attach(
    rows: &mut [Row],
    mut data: Vec<Row>,
    fieldname: &str,
    (keep_parent, keep_parentfield): (bool, bool),
    copies: &mut usize,
) -> QueryResult<()> {
    let mut pace = Pace::default();
    // Child rows per parent, and a flag that they were already attached.
    let mut of_parent: HashMap<String, (Vec<usize>, bool)> = HashMap::new();
    for (i, d) in data.iter().enumerate() {
        pace.step().await;
        if matches!(d.get("parentfield"), Some(Value::Str(s)) if s == fieldname) {
            let group = of_parent.entry(py_str(d.get("parent"))).or_default();
            group.0.push(i);
        }
    }
    // `del d["parent"]` makes `str(d.parent)` of that row "None": it matches a parent without a name again, and the
    // second `del` fails.
    let none = py_str(None);
    let mut deleted = false;
    for row in rows {
        pace.step().await;
        let name = py_str(row.get("name"));
        if deleted && name == none {
            return Err(QueryError::raise(ExcType::KeyError, "'parent'"));
        }
        let mut children = Vec::new();
        if let Some((group, used)) = of_parent.get_mut(&name) {
            for &i in group.iter() {
                pace.step().await;
                let Some(d) = data.get_mut(i) else {
                    continue;
                };
                if !keep_parent {
                    d.shift_remove("parent");
                }
                if !keep_parentfield {
                    d.shift_remove("parentfield");
                }
                if *used {
                    *copies = copies.checked_sub(d.len()).ok_or_else(too_large)?;
                }
                children.push(Json::Object(
                    d.iter().map(|(k, v)| (k.clone(), v.to_json())).collect(),
                ));
            }
            *used = true;
            if !keep_parent || !keep_parentfield {
                deleted |= keep_parentfield && !group.is_empty();
                group.clear();
            }
        }
        row.insert(fieldname.to_owned(), Value::Json(Json::Array(children)));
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

    fn row(name: Option<&str>) -> Row {
        let name = name.map_or(Value::Null, Value::from);
        [("name".to_owned(), name)].into_iter().collect()
    }

    fn child(i: usize, parent: Option<&str>, parentfield: &str) -> Row {
        let mut d = row(Some(&i.to_string()));
        d.insert("parent".into(), parent.map_or(Value::Null, Value::from));
        d.insert("parentfield".into(), Value::from(parentfield));
        d
    }

    fn attached(rows: &mut [Row], data: Vec<Row>, keep: (bool, bool)) -> QueryResult<()> {
        let mut copies = QUERY_CHILD_COPIES;
        tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(attach(rows, data, "items", keep, &mut copies))
    }

    /// `execute_child_queries` as it is: every child row is compared with every parent row. `Err` = `del` on a
    /// key that is already gone (`KeyError`).
    fn upstream(
        rows: &mut [Row],
        mut data: Vec<Row>,
        (keep_parent, keep_parentfield): (bool, bool),
    ) -> Result<(), &'static str> {
        for row in rows {
            let mut children = Vec::new();
            for d in &mut data {
                if py_str(d.get("parent")) == py_str(row.get("name"))
                    && d.get("parentfield") == Some(&Value::from("items"))
                {
                    if !keep_parent {
                        d.shift_remove("parent").ok_or("'parent'")?;
                    }
                    if !keep_parentfield {
                        d.shift_remove("parentfield").ok_or("'parentfield'")?;
                    }
                    children.push(Json::Object(
                        d.iter().map(|(k, v)| (k.clone(), v.to_json())).collect(),
                    ));
                }
            }
            row.insert("items".into(), Value::Json(Json::Array(children)));
        }
        Ok(())
    }

    /// Parents with the same name, without a name, or named "None", and another `parentfield`: the same result or error
    /// as upstream.
    #[test]
    fn children_attach_like_upstream() {
        let names = [
            Some("a"),
            Some("b"),
            Some("None"),
            None,
            Some("a"),
            Some("c"),
        ];
        let data: Vec<Row> = (0..40)
            .map(|i| child(i, names[i * 7 % 6], ["items", "items", "other"][i % 3]))
            .collect();
        let mut failed = 0;
        for keep in [(true, true), (true, false), (false, true), (false, false)] {
            for start in 0..names.len() {
                for len in 1..=12 {
                    let mut a: Vec<Row> = (0..len)
                        .map(|i| row(names[(start + i * 5) % names.len()]))
                        .collect();
                    let mut b = a.clone();
                    let got = attached(&mut a, data.clone(), keep);
                    match (got, upstream(&mut b, data.clone(), keep)) {
                        (Ok(()), Ok(())) => assert_eq!(a, b, "{keep:?} {start} {len}"),
                        (Err(QueryError::Raise { exc, message }), Err(key)) => {
                            assert_eq!((exc, message.as_str()), (ExcType::KeyError, key));
                            failed += 1;
                        }
                        (got, want) => panic!("{keep:?} {start} {len}: {got:?} {want:?}"),
                    }
                }
            }
        }
        assert!(failed > 0);
    }

    /// Child copies for parents with the same name use the budget, counted per column value; the first copy does not.
    #[test]
    fn child_copies_are_limited() {
        let run = |parents: usize, children: usize| {
            let mut rows = vec![row(Some("a")); parents];
            let data = (0..children).map(|i| child(i, Some("a"), "items"));
            attached(&mut rows, data.collect(), (true, true)).map(|()| rows)
        };
        // Three values per child row.
        let children = QUERY_CHILD_COPIES / 3 / 10;
        assert!(run(1, children * 12).is_ok());
        let rows = run(11, children).unwrap();
        assert_eq!(rows[0]["items"], rows[10]["items"]);
        let e = run(12, children).unwrap_err();
        assert!(
            matches!(&e, QueryError::Limit(e) if e.http_status_code() == 417),
            "{e:?}"
        );
    }

    /// The cost is the sum of parent rows and child rows: at this size, comparing every pair takes more than ten
    /// seconds.
    #[test]
    fn children_grouped_once() {
        let name = |i: usize| format!("INV-{i:05}");
        let mut rows: Vec<Row> = (0..5_000).map(|i| row(Some(&name(i)))).collect();
        let data = (0..25_000)
            .map(|i| child(i, Some(&name(i % 5_000)), "items"))
            .collect();
        let start = std::time::Instant::now();
        attached(&mut rows, data, (false, false)).unwrap();
        let took = start.elapsed();
        println!("TIME child {} ms", took.as_millis());
        assert!(took.as_secs() < 5, "{took:?}");
        assert!(rows.iter().all(|r| {
            r["items"]
                .to_json()
                .as_array()
                .is_some_and(|c| c.len() == 5)
        }));
    }
}
