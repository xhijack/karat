//! `utils/data.py:attach_expanded_links(doctype, docs, fields_to_expand)`: the value of a Link/Dynamic Link field
//! in each row is replaced by the linked record from `frappe.get_list(link_doctype, filters={"name": ["in",
//! values]}, fields=["*"])` (permission-checked). Record key order = `get_permitted_fields` order (DEV-14; upstream
//! `set` order). Dynamic Link uses `options` (a field name, not a DocType) as the DocType, an upstream bug that is
//! replicated.

use indexmap::{IndexMap, IndexSet};
use karat_core::limits::EXPAND_COPY_BYTES;
use karat_core::{Ctx, ExcType, FrappeError, FrappeResult};
use karat_db::query::py;
use serde_json::{Map, Value as Json, json};
use std::collections::HashMap;

/// What is left of [`EXPAND_COPY_BYTES`] for this request (`ctx.ext`).
struct CopiesLeft(usize);

/// `attach_expanded_links`: `docs` (list of JSON dicts) is changed in place.
pub async fn attach_expanded_links(
    ctx: &mut Ctx,
    doctype: &str,
    docs: &mut Json,
    fields_to_expand: &[Json],
) -> FrappeResult<()> {
    if fields_to_expand.is_empty() {
        return Ok(());
    }
    let meta = karat_meta::get_meta(ctx, doctype).await?;
    // `{f.fieldname: f for f in get_link_fields() + get_dynamic_link_fields()}` (later ones override).
    let link_fields: HashMap<String, String> = meta
        .link_fields()
        .into_iter()
        .chain(meta.dynamic_link_fields())
        .filter_map(|df| {
            let options = df.options().unwrap_or_default();
            Some((df.fieldname()?.to_owned(), options.to_owned()))
        })
        .collect();

    let mut records = IndexMap::new();
    for (link_doctype, values) in linked_values(docs, fields_to_expand, &link_fields)? {
        let mut kwargs = Map::new();
        let values: Vec<Json> = values.into_iter().collect();
        kwargs.insert("filters".into(), json!({ "name": ["in", values] }));
        kwargs.insert("fields".into(), json!(["*"]));
        let found = crate::client::frappe_get_list(ctx, &link_doctype, kwargs)
            .await?
            .to_json();
        records.insert(link_doctype, by_name(found));
    }
    let left = ctx.ext.remove::<CopiesLeft>();
    let mut left = left.map_or(EXPAND_COPY_BYTES, |c| c.0);
    let done = attach(
        docs,
        fields_to_expand,
        &link_fields,
        &mut records,
        &mut left,
    );
    ctx.ext.insert(CopiesLeft(left));
    done
}

/// `doctype_values` (`defaultdict(set)`): the linked values per DocType, both in order of first appearance.
/// Elements of `fields_to_expand` outside `link_fields` (field name -> linked DocType) are skipped.
fn linked_values(
    docs: &Json,
    fields_to_expand: &[Json],
    link_fields: &HashMap<String, String>,
) -> FrappeResult<IndexMap<String, IndexSet<Json>>> {
    let mut out: IndexMap<String, IndexSet<Json>> = IndexMap::new();
    let mut rows = None;
    for f in fields_to_expand {
        let Json::String(fieldname) = f else {
            if f.is_object() || f.is_array() {
                return Err(FrappeError::new(
                    ExcType::TypeError,
                    format!("unhashable type: '{}'", py::type_name(f)),
                ));
            }
            continue;
        };
        let Some(link_doctype) = link_fields.get(fieldname) else {
            continue;
        };
        if rows.is_none() {
            rows = Some(rows_of(docs)?);
        }
        for li in rows.iter().flatten() {
            let Some(val) = li.get(fieldname).filter(|v| py::truthy(v)) else {
                continue;
            };
            match out.get_mut(link_doctype) {
                Some(values) => {
                    if !values.contains(val) {
                        values.insert(val.clone());
                    }
                }
                None => {
                    out.insert(link_doctype.clone(), IndexSet::from([val.clone()]));
                }
            }
        }
    }
    Ok(out)
}

/// A linked record and the size of one copy, which is computed once at the first copy.
struct Record {
    value: Json,
    size: Option<usize>,
}

impl Record {
    /// One copy. The second and later copies reduce `left` first.
    fn copy(&mut self, left: &mut usize) -> FrappeResult<Json> {
        match self.size {
            None => self.size = Some(json_bytes(&self.value)),
            Some(size) => {
                *left = left.checked_sub(size).ok_or_else(|| {
                    FrappeError::throw(
                        ExcType::ValidationError,
                        format!(
                            "The expanded links are too large: repeated linked documents are limited to {} MB. \
                             Please request fewer rows.",
                            EXPAND_COPY_BYTES / 1_048_576
                        ),
                    )
                })?;
            }
        }
        Ok(self.value.clone())
    }
}

/// Estimated memory of one value: the size of the value and its dict entry plus its text content.
fn json_bytes(v: &Json) -> usize {
    const ENTRY: usize = size_of::<String>() + 2 * size_of::<usize>();
    let inner = match v {
        Json::String(s) => s.len(),
        Json::Array(a) => a.iter().map(json_bytes).sum(),
        Json::Object(m) => m.iter().map(|(k, v)| ENTRY + k.len() + json_bytes(v)).sum(),
        _ => 0,
    };
    size_of::<Json>() + inner
}

/// `{r["name"]: r for r in records}`: the last record wins.
fn by_name(records: Json) -> HashMap<Json, Record> {
    let Json::Array(records) = records else {
        return HashMap::new();
    };
    records
        .into_iter()
        .map(|value| {
            let name = value.get("name").cloned().unwrap_or(Json::Null);
            (name, Record { value, size: None })
        })
        .collect()
}

/// Link field values are replaced by their record in `records` (DocType -> name -> record); those not found stay.
/// `left`: what is left of the budget for repeated copies.
fn attach(
    docs: &mut Json,
    fields_to_expand: &[Json],
    link_fields: &HashMap<String, String>,
    records: &mut IndexMap<String, HashMap<Json, Record>>,
    left: &mut usize,
) -> FrappeResult<()> {
    let targets: Vec<(&str, usize)> = fields_to_expand
        .iter()
        .filter_map(Json::as_str)
        .filter_map(|f| Some((f, records.get_index_of(link_fields.get(f)?)?)))
        .collect();
    let Json::Array(items) = docs else {
        return Ok(());
    };
    for li in items {
        let Json::Object(row) = li else { continue };
        for (fieldname, link_doctype) in &targets {
            let Some(val) = row.get_mut(*fieldname).filter(|v| py::truthy(v)) else {
                continue;
            };
            if let Some(record) = records[*link_doctype].get_mut(&*val) {
                *val = record.copy(left)?;
            }
        }
    }
    Ok(())
}

/// `for li in docs: li.get(...)`: a row must be a dict; a list (from `as_list`) -> `AttributeError`.
fn rows_of(docs: &Json) -> FrappeResult<Vec<&Map<String, Json>>> {
    match docs {
        Json::Array(items) => items
            .iter()
            .map(|li| match li {
                Json::Object(m) => Ok(m),
                other => Err(FrappeError::new(
                    ExcType::AttributeError,
                    format!("'{}' object has no attribute 'get'", py::type_name(other)),
                )),
            })
            .collect(),
        Json::Null => Err(FrappeError::new(
            ExcType::TypeError,
            "'NoneType' object is not iterable",
        )),
        _ => Ok(Vec::new()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// For comparison: a linear search with `==`.
    mod linear {
        use super::*;

        pub fn linked_values(
            docs: &Json,
            fields_to_expand: &[Json],
            link_fields: &HashMap<String, String>,
        ) -> FrappeResult<Vec<(String, Vec<Json>)>> {
            let mut out: Vec<(String, Vec<Json>)> = Vec::new();
            for f in fields_to_expand {
                let Json::String(fieldname) = f else {
                    if f.is_object() || f.is_array() {
                        return Err(FrappeError::new(
                            ExcType::TypeError,
                            format!("unhashable type: '{}'", py::type_name(f)),
                        ));
                    }
                    continue;
                };
                let Some(link_doctype) = link_fields.get(fieldname) else {
                    continue;
                };
                for li in rows_of(docs)? {
                    let val = li.get(fieldname).cloned().unwrap_or(Json::Null);
                    if !py::truthy(&val) {
                        continue;
                    }
                    let i = match out.iter().position(|(d, _)| d == link_doctype) {
                        Some(i) => i,
                        None => {
                            out.push((link_doctype.clone(), Vec::new()));
                            out.len() - 1
                        }
                    };
                    if !out[i].1.contains(&val) {
                        out[i].1.push(val);
                    }
                }
            }
            Ok(out)
        }

        pub fn attach(
            docs: &mut Json,
            fields_to_expand: &[Json],
            link_fields: &HashMap<String, String>,
            records: &[(String, Json)],
        ) {
            for li in docs.as_array_mut().into_iter().flatten() {
                let Json::Object(row) = li else { continue };
                for fieldname in fields_to_expand.iter().filter_map(Json::as_str) {
                    let Some(link_doctype) = link_fields.get(fieldname) else {
                        continue;
                    };
                    let val = row.get(fieldname).cloned().unwrap_or(Json::Null);
                    let record = records
                        .iter()
                        .find(|(d, _)| d == link_doctype)
                        .and_then(|(_, list)| list.as_array())
                        .and_then(|list| {
                            list.iter()
                                .rev()
                                .find(|r| *r.get("name").unwrap_or(&Json::Null) == val)
                        });
                    if py::truthy(&val)
                        && let Some(record) = record
                    {
                        row.insert(fieldname.to_owned(), record.clone());
                    }
                }
            }
        }
    }

    fn link_fields(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(f, d)| ((*f).to_owned(), (*d).to_owned()))
            .collect()
    }

    /// Results and errors equal those of a linear search: order of first appearance, the last record wins, and values
    /// of different types are not considered equal.
    #[test]
    fn expand_matches_linear_search() {
        let pool = [
            Json::Null,
            json!(""),
            json!("a"),
            json!("b"),
            json!("1"),
            json!("true"),
            json!(0),
            json!(1),
            json!(-1),
            json!(1.0),
            json!(1.5),
            json!(0.0),
            json!(-0.0),
            json!(true),
            json!(9_007_199_254_740_993_i64),
            json!(9_007_199_254_740_992.0),
            json!({"x": 1, "y": 2}),
            json!({"y": 2, "x": 1}),
            json!(["a"]),
        ];
        let expand = [
            json!("f0"),
            json!("f0"),
            json!("f1"),
            json!("f1"),
            json!("f2"),
            json!("lain"),
            json!(3),
            json!({"f0": 1}),
        ];
        let links = link_fields(&[("f0", "A"), ("f1", "B"), ("f2", "A")]);
        let mut seed = 7u64;
        let mut next = |n: usize| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            usize::try_from(seed >> 33).unwrap() % n
        };
        let mut attached = 0;
        for _ in 0..4_000 {
            let mut rows = Vec::new();
            for _ in 0..next(7) {
                let mut row = Map::new();
                for f in ["f0", "f1", "f2", "lain"] {
                    if next(5) > 0 {
                        row.insert(f.to_owned(), pool[next(pool.len())].clone());
                    }
                }
                rows.push(Json::Object(row));
            }
            if next(40) == 0 {
                rows.push(json!(["a"]));
            }
            let docs = Json::Array(rows);
            let fields: Vec<Json> = (0..next(5))
                .map(|_| expand[next(expand.len())].clone())
                .collect();

            let got = linked_values(&docs, &fields, &links);
            let want = linear::linked_values(&docs, &fields, &links);
            let (got, want) = match (got, want) {
                (Ok(got), Ok(want)) => (got, want),
                (Err(got), Err(want)) => {
                    assert_eq!((got.exc, got.message), (want.exc, want.message));
                    continue;
                }
                (got, want) => panic!("{got:?} {want:?}"),
            };
            let got: Vec<(String, Vec<Json>)> = got
                .into_iter()
                .map(|(d, v)| (d, v.into_iter().collect()))
                .collect();
            // `Debug` also tells 0.0 and -0.0 apart: the one that appears first is used.
            assert_eq!(format!("{got:?}"), format!("{want:?}"));

            let lists: Vec<(String, Json)> = got
                .into_iter()
                .map(|(d, _)| {
                    let list: Vec<Json> = (0..next(9))
                        .map(|i| match next(12) {
                            0 => json!({"i": i}),
                            _ => json!({"name": pool[next(pool.len())], "i": i}),
                        })
                        .collect();
                    (d, Json::Array(list))
                })
                .collect();
            let mut records = lists
                .iter()
                .map(|(d, list)| (d.clone(), by_name(list.clone())))
                .collect();
            let (mut got, mut want) = (docs.clone(), docs.clone());
            let mut left = usize::MAX;
            attach(&mut got, &fields, &links, &mut records, &mut left).unwrap();
            linear::attach(&mut want, &fields, &links, &lists);
            assert_eq!(got.to_string(), want.to_string());
            attached += usize::from(got != docs);
        }
        assert!(attached > 500, "{attached}");
    }

    /// The cost follows the number of rows: 60,000 rows whose linked values are all different.
    #[test]
    fn expand_many_linked_values() {
        const ROWS: usize = 60_000;
        let links = link_fields(&[("f", "A")]);
        let fields = [json!("f")];
        let name = |i: usize| format!("dokumen-{i:06}");
        let mut docs = Json::Array((0..ROWS).map(|i| json!({"f": name(i)})).collect());
        let list = Json::Array((0..ROWS).rev().map(|i| json!({"name": name(i)})).collect());
        let start = std::time::Instant::now();
        let values = linked_values(&docs, &fields, &links).unwrap();
        assert_eq!(values["A"].len(), ROWS);
        // Records that are all different do not use the copy budget.
        let mut records = IndexMap::from([("A".to_owned(), by_name(list))]);
        attach(&mut docs, &fields, &links, &mut records, &mut 0).unwrap();
        assert!(start.elapsed().as_secs() < 5, "{:?}", start.elapsed());
        assert_eq!(docs[ROWS - 1], json!({"f": {"name": name(ROWS - 1)}}));
    }

    /// Only the second and later copies of one record reduce the budget, also across fields and across calls.
    #[test]
    fn expand_copies_are_limited() {
        let links = link_fields(&[("f", "A"), ("g", "A")]);
        let fields = [json!("f"), json!("g")];
        let record = json!({"name": "a", "teks": "x".repeat(1_000)});
        let size = json_bytes(&record);
        assert!(size > 1_000 && size < 2_000, "{size}");
        let list = json!([record, {"name": "b", "teks": "y".repeat(50_000)}]);
        let rows = json!([{"f": "a", "g": "b"}, {"f": "a", "g": "a"}, {"f": "lain", "g": "a"}]);
        let run = |calls: usize, limit: usize| {
            let mut left = limit;
            for _ in 0..calls {
                let mut docs = rows.clone();
                let mut records = IndexMap::from([("A".to_owned(), by_name(list.clone()))]);
                attach(&mut docs, &fields, &links, &mut records, &mut left)?;
                assert_eq!(docs[2], json!({"f": "lain", "g": record}));
            }
            Ok::<usize, FrappeError>(left)
        };
        // "a" is used four times, so three copies are counted; "b" once, so it is not counted.
        assert_eq!(run(1, 3 * size).unwrap(), 0);
        assert_eq!(run(2, 6 * size).unwrap(), 0);
        for (calls, limit) in [(1, 3 * size - 1), (2, 6 * size - 1)] {
            let e = run(calls, limit).unwrap_err();
            assert_eq!(e.exc, ExcType::ValidationError);
            assert!(e.message.contains("limited to 192 MB"), "{}", e.message);
        }
    }
}
