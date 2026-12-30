//! `Meta.sort_fields` and `_update_field_order_based_on_insert_after` (`frappe/model/meta.py`), a direct port.
//!
//! The field order is determined (in descending priority) by the Property Setter `field_order`, the standard order of
//! standard fields, then `insert_after` of custom fields. After sorting, `idx` is rewritten as 1..n
//! (`_update_fields_based_on_order`).

use indexmap::IndexMap;
use karat_core::limits::META_ORDER_MIN;
use karat_core::{MetaRow, Value};
use std::collections::{HashMap, HashSet};

/// Error of `json.loads(field_order)`.
#[derive(Debug, thiserror::Error)]
#[error("invalid field_order: {0}")]
pub struct BadFieldOrder(#[from] pub serde_json::Error);

/// `Meta.sort_fields()`. `field_order_attr` = value of the attribute `field_order` (DocType-level Property Setter),
/// when there is one. Returns the sorted field list with new `idx`.
pub fn sort_fields(
    fields: Vec<MetaRow>,
    field_order_attr: Option<&Value>,
) -> Result<Vec<MetaRow>, BadFieldOrder> {
    // `_fields`: dict fieldname -> field, the last entry wins.
    let mut by_name: HashMap<String, usize> = HashMap::new();
    for (i, f) in fields.iter().enumerate() {
        by_name.insert(name_of(f), i);
    }
    let fieldtype_of = |name: &str| -> &str {
        by_name
            .get(name)
            .and_then(|i| fields.get(*i))
            .map_or("", MetaRow::fieldtype)
    };

    let mut field_order: Vec<String> = Vec::new();
    // `if field_order := getattr(self, "field_order", [])`: truthiness of the raw attribute value.
    let raw = field_order_attr.and_then(|v| match v {
        Value::Str(s) if !s.is_empty() => Some(s.as_str()),
        _ => None,
    });
    if let Some(raw) = raw {
        let parsed: serde_json::Value = serde_json::from_str(raw)?;
        field_order = parsed
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str())
                    .filter(|n| by_name.contains_key(*n))
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        if field_order.len() > order_limit(fields.len()) {
            field_order.clear();
        }

        if field_order.len() == fields.len() {
            return Ok(update_fields_based_on_order(
                &fields,
                &by_name,
                &field_order,
            ));
        }

        if let Some(first) = fields.first()
            && !field_order.contains(&name_of(first))
        {
            let mut fields_to_prepend = Vec::new();
            let mut standard_field_found = false;
            // `for fieldname, field in self._fields.items()`: dict insertion order (first occurrence of the name).
            for (fieldname, field) in dict_items(&fields, &by_name) {
                if field.is_custom_field() {
                    break;
                }
                if field_order.contains(&fieldname) {
                    standard_field_found = true;
                    break;
                }
                fields_to_prepend.push(fieldname);
            }
            if standard_field_found {
                fields_to_prepend.extend(field_order);
                field_order = fields_to_prepend;
            } else {
                field_order = fields_to_prepend;
            }
        }
    }

    // `existing_fields = set(field_order) if field_order else False`
    let existing: Option<Vec<String>> = (!field_order.is_empty()).then(|| field_order.clone());
    let mut insertion_map: IndexMap<String, Vec<String>> = IndexMap::new();

    for (index, field) in fields.iter().enumerate() {
        let fieldname = name_of(field);
        if let Some(existing) = &existing
            && existing.contains(&fieldname)
        {
            continue;
        }

        if !field.is_custom_field() {
            if existing.is_some() {
                // `self.fields[index - 1]`: Python index -1 points to the last field.
                let prev = if index == 0 {
                    fields.len() - 1
                } else {
                    index - 1
                };
                let key = fields.get(prev).map(name_of).unwrap_or_default();
                insertion_map.entry(key).or_default().push(fieldname);
            } else {
                field_order.push(fieldname);
            }
        } else if let Some(target) = field
            .get_str("insert_after")
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
        {
            let original_target = target.clone();
            let mut target_position = target;
            let ft = field.fieldtype();
            if (ft == "Section Break" || ft == "Column Break")
                && let Some(pos) = field_order.iter().position(|n| *n == target_position)
            {
                let original_type = fieldtype_of(&original_target);
                for current in &field_order[pos + 1..] {
                    let cur_type = fieldtype_of(current);
                    if cur_type == "Section Break" || cur_type == original_type {
                        break;
                    }
                    target_position = current.clone();
                }
            } else if ft == "Tab Break"
                && let Some(pos) = field_order.iter().position(|n| *n == target_position)
            {
                for current in &field_order[pos + 1..] {
                    if fieldtype_of(current) == "Tab Break" {
                        break;
                    }
                    target_position = current.clone();
                }
            }
            insertion_map
                .entry(target_position)
                .or_default()
                .push(fieldname);
        } else {
            // Custom field at the very top: `insert_after` is empty.
            field_order.insert(0, fieldname);
        }
    }

    if !insertion_map.is_empty() {
        update_field_order_based_on_insert_after(&mut field_order, insertion_map);
    }

    Ok(update_fields_based_on_order(
        &fields,
        &by_name,
        &field_order,
    ))
}

/// Largest number of names in `field_order`, `links_order`, and the like for a list of `len` rows. Duplicate names
/// duplicate their rows in the meta; an order longer than this counts as absent.
pub(crate) fn order_limit(len: usize) -> usize {
    len.saturating_mul(2).max(META_ORDER_MIN)
}

fn name_of(f: &MetaRow) -> String {
    f.fieldname().unwrap_or_default().to_owned()
}

/// `self._fields.items()`: (name, last field with that name) in order of first occurrence.
fn dict_items<'a>(
    fields: &'a [MetaRow],
    by_name: &HashMap<String, usize>,
) -> Vec<(String, &'a MetaRow)> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut out = Vec::new();
    for f in fields {
        let n = name_of(f);
        if !seen.insert(n.clone()) {
            continue;
        }
        if let Some(last) = by_name.get(&n).and_then(|i| fields.get(*i)) {
            out.push((n, last));
        }
    }
    out
}

/// `_update_field_order_based_on_insert_after`.
pub fn update_field_order_based_on_insert_after(
    field_order: &mut Vec<String>,
    mut insert_after_map: IndexMap<String, Vec<String>>,
) {
    let mut retry = true;
    while retry {
        retry = false;
        let keys: Vec<String> = insert_after_map.keys().cloned().collect();
        for fieldname in keys {
            let Some(pos) = field_order.iter().position(|n| *n == fieldname) else {
                continue;
            };
            let mut custom_field_index = pos;
            if let Some(children) = insert_after_map.shift_remove(&fieldname) {
                for name in children {
                    custom_field_index += 1;
                    field_order.insert(custom_field_index, name);
                }
            }
            retry = true;
        }
    }
    // `insert_after` target that is never found: its fields go to the end.
    for (_, names) in insert_after_map {
        field_order.extend(names);
    }
}

/// `_update_fields_based_on_order`: take `_fields[fieldname]` per name, rewrite `idx`. Upstream sets `idx` on the same
/// object, so a fieldname that occurs more than once in `field_order` (Property Setter `field_order` from a Customize
/// Form payload with duplicate fieldnames) shares the `idx` of its last occurrence (`check_unique_fieldname`: "rows 4,
/// 4").
fn update_fields_based_on_order(
    fields: &[MetaRow],
    by_name: &HashMap<String, usize>,
    field_order: &[String],
) -> Vec<MetaRow> {
    let last: HashMap<&str, usize> = field_order
        .iter()
        .enumerate()
        .map(|(i, n)| (n.as_str(), i))
        .collect();
    let mut out = Vec::with_capacity(field_order.len());
    for (i, name) in field_order.iter().enumerate() {
        if let Some(f) = by_name.get(name).and_then(|i| fields.get(*i)) {
            let pos = last.get(name.as_str()).copied().unwrap_or(i);
            let mut f = f.clone();
            f.set("idx", Value::Int(pos as i64 + 1));
            out.push(f);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn std_field(name: &str, ft: &str) -> MetaRow {
        let mut r = MetaRow::new("DocField", IndexMap::new());
        r.set("name", Value::from(format!("df-{name}")));
        r.set("idx", Value::Int(0));
        r.set("fieldname", Value::from(name));
        r.set("fieldtype", Value::from(ft));
        r
    }

    fn custom(name: &str, ft: &str, insert_after: Option<&str>) -> MetaRow {
        let mut r = std_field(name, ft);
        r.set(
            "insert_after",
            insert_after.map_or(Value::Null, Value::from),
        );
        r.set("is_custom_field", Value::Int(1));
        r
    }

    fn names(fields: &[MetaRow]) -> Vec<String> {
        fields.iter().map(name_of).collect()
    }

    fn idxs(fields: &[MetaRow]) -> Vec<i64> {
        fields.iter().map(|f| f.get_int("idx")).collect()
    }

    #[test]
    fn without_custom_order_kept_idx_rewritten() {
        let f = vec![std_field("a", "Data"), std_field("b", "Int")];
        let out = sort_fields(f, None).unwrap();
        assert_eq!(names(&out), ["a", "b"]);
        assert_eq!(idxs(&out), [1, 2]);
    }

    #[test]
    fn custom_insert_after_simple() {
        // The Custom Field query has `ORDER BY idx DESC`: of two fields with the same target, the one loaded first
        // appears first.
        let f = vec![
            std_field("a", "Data"),
            std_field("b", "Data"),
            custom("c2", "Data", Some("a")),
            custom("c1", "Data", Some("a")),
        ];
        let out = sort_fields(f, None).unwrap();
        assert_eq!(names(&out), ["a", "c2", "c1", "b"]);
        assert_eq!(idxs(&out), [1, 2, 3, 4]);
    }

    /// `field_order` with duplicate fieldnames: all copies share the `idx` of the last occurrence (the same object in
    /// upstream `_update_fields_based_on_order`; `write/customize/validation_errors`).
    #[test]
    fn duplicate_field_order_shares_last_idx() {
        let f = vec![
            std_field("a", "Data"),
            std_field("b", "Data"),
            custom("c", "Data", Some("a")),
        ];
        let order = Value::from(r#"["a", "c", "c", "b"]"#);
        let out = sort_fields(f, Some(&order)).unwrap();
        assert_eq!(names(&out), ["a", "c", "c", "b"]);
        assert_eq!(idxs(&out), [1, 3, 3, 4]);
    }

    #[test]
    fn custom_without_insert_after_goes_to_top() {
        let f = vec![std_field("a", "Data"), custom("top", "Data", None)];
        assert_eq!(names(&sort_fields(f, None).unwrap()), ["top", "a"]);
    }

    #[test]
    fn unknown_target_goes_to_end() {
        let f = vec![
            std_field("a", "Data"),
            custom("x", "Data", Some("nope")),
            std_field("b", "Data"),
        ];
        assert_eq!(names(&sort_fields(f, None).unwrap()), ["a", "b", "x"]);
    }

    #[test]
    fn section_break_moved_to_end_of_section() {
        let f = vec![
            std_field("s1", "Section Break"),
            std_field("a", "Data"),
            std_field("cb", "Column Break"),
            std_field("b", "Data"),
            std_field("s2", "Section Break"),
            std_field("c", "Data"),
            custom("new_sb", "Section Break", Some("a")),
            custom("new_cb", "Column Break", Some("a")),
        ];
        let out = sort_fields(f, None).unwrap();
        // The target moves forward while the next field is not a Section Break and does not have the type of the
        // original target (`a`, Data): `cb` is passed over, `b` (Data) stops it, so both are inserted after `cb`.
        assert_eq!(
            names(&out),
            ["s1", "a", "cb", "new_sb", "new_cb", "b", "s2", "c"]
        );
    }

    #[test]
    fn tab_break_moved_to_end_of_tab() {
        let f = vec![
            std_field("t1", "Tab Break"),
            std_field("a", "Data"),
            std_field("b", "Data"),
            std_field("t2", "Tab Break"),
            std_field("c", "Data"),
            custom("newtab", "Tab Break", Some("t1")),
        ];
        let out = sort_fields(f, None).unwrap();
        assert_eq!(names(&out), ["t1", "a", "b", "newtab", "t2", "c"]);
    }

    #[test]
    fn field_order_complete() {
        let f = vec![std_field("a", "Data"), std_field("b", "Data")];
        let order = Value::from(r#"["b", "a"]"#);
        let out = sort_fields(f, Some(&order)).unwrap();
        assert_eq!(names(&out), ["b", "a"]);
        assert_eq!(idxs(&out), [1, 2]);
    }

    #[test]
    fn field_order_partial_with_prepend() {
        // field_order does not contain `a` (first field) and `d` (new in the standard version).
        let f = vec![
            std_field("a", "Data"),
            std_field("b", "Data"),
            std_field("c", "Data"),
            std_field("d", "Data"),
            custom("x", "Data", Some("b")),
        ];
        let order = Value::from(r#"["c", "b", "x", "ghost"]"#);
        let out = sort_fields(f, Some(&order)).unwrap();
        // prepend [a] (stops at b, which is in field_order) -> [a, c, b, x]; d is inserted after c (the previous field
        // in load order).
        assert_eq!(names(&out), ["a", "c", "d", "b", "x"]);
    }

    #[test]
    fn field_order_without_standard_fields_discarded() {
        let f = vec![std_field("a", "Data"), std_field("b", "Data")];
        let order = Value::from(r#"["ghost"]"#);
        let out = sort_fields(f, Some(&order)).unwrap();
        assert_eq!(names(&out), ["a", "b"]);
    }

    #[test]
    fn field_order_malformed_json() {
        let f = vec![std_field("a", "Data")];
        assert!(sort_fields(f, Some(&Value::from("[oops"))).is_err());
    }

    #[test]
    fn chained_insert_after() {
        let mut order = vec!["a".to_owned(), "b".to_owned()];
        let mut map = IndexMap::new();
        map.insert("x".to_owned(), vec!["y".to_owned()]);
        map.insert("a".to_owned(), vec!["x".to_owned()]);
        update_field_order_based_on_insert_after(&mut order, map);
        assert_eq!(order, ["a", "x", "y", "b"]);
    }

    /// `field_order` with duplicate names is still used up to [`order_limit`]; above it, it counts as absent.
    #[test]
    fn duplicate_names_are_limited() {
        let fields = || vec![std_field("a", "Data"), std_field("b", "Data")];
        let order = |n: usize| {
            let mut names = vec!["b"; n - 1];
            names.push("a");
            Value::from(serde_json::to_string(&names).unwrap())
        };
        let max = order_limit(2);
        assert_eq!(max, META_ORDER_MIN);
        let got = sort_fields(fields(), Some(&order(max))).unwrap();
        assert_eq!(got.len(), max);
        let got = sort_fields(fields(), Some(&order(max + 1))).unwrap();
        assert_eq!(names(&got), ["a", "b"]);
        // Large DocType: twice the number of fields.
        assert_eq!(order_limit(600), 1_200);
    }
}
