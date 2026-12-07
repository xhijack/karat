//! `utils/data.py:attach_expanded_links(doctype, docs, fields_to_expand)`: nilai field Link/Dynamic Link di setiap
//! baris diganti record tertaut dari `frappe.get_list(link_doctype, filters={"name": ["in", values]},
//! fields=["*"])` (ber-permission). Urutan key record = urutan `get_permitted_fields` (DEV-14; upstream urutan
//! `set`). Dynamic Link memakai `options` (nama field, bukan DocType) sebagai DocType, bug upstream yang ditiru.

use karat_core::{Ctx, ExcType, FrappeError, FrappeResult};
use karat_db::query::py;
use serde_json::{Map, Value as Json, json};

/// `attach_expanded_links`: `docs` (list of dict JSON) diubah di tempat.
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
    // `{f.fieldname: f for f in get_link_fields() + get_dynamic_link_fields()}` (yang belakang menimpa).
    let mut link_fields: Vec<(String, String)> = Vec::new();
    for df in meta
        .link_fields()
        .into_iter()
        .chain(meta.dynamic_link_fields())
    {
        let Some(name) = df.fieldname() else { continue };
        let options = df.options().unwrap_or_default().to_owned();
        match link_fields.iter_mut().find(|(n, _)| n == name) {
            Some(slot) => slot.1 = options,
            None => link_fields.push((name.to_owned(), options)),
        }
    }

    // `doctype_values` (defaultdict(set)) dan `field_to_doctype`, urutan sisip.
    let mut doctype_values: Vec<(String, Vec<Json>)> = Vec::new();
    let mut field_to_doctype: Vec<(String, String)> = Vec::new();
    let mut rows: Option<Vec<Map<String, Json>>> = None;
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
        let Some((_, link_doctype)) = link_fields.iter().find(|(n, _)| n == fieldname) else {
            continue;
        };
        match field_to_doctype.iter_mut().find(|(n, _)| n == fieldname) {
            Some(slot) => slot.1 = link_doctype.clone(),
            None => field_to_doctype.push((fieldname.clone(), link_doctype.clone())),
        }
        if rows.is_none() {
            rows = Some(rows_of(docs)?);
        }
        for li in rows.iter().flatten() {
            let val = li.get(fieldname).cloned().unwrap_or(Json::Null);
            if py::truthy(&val) {
                let idx = match doctype_values.iter().position(|(d, _)| d == link_doctype) {
                    Some(i) => i,
                    None => {
                        doctype_values.push((link_doctype.clone(), Vec::new()));
                        doctype_values.len() - 1
                    }
                };
                if !doctype_values[idx].1.contains(&val) {
                    doctype_values[idx].1.push(val);
                }
            }
        }
    }

    let mut title_maps: Vec<(String, Vec<(Json, Json)>)> = Vec::new();
    for (link_doctype, values) in doctype_values {
        let mut kwargs = Map::new();
        kwargs.insert("filters".into(), json!({ "name": ["in", values] }));
        kwargs.insert("fields".into(), json!(["*"]));
        let records = crate::client::frappe_get_list(ctx, &link_doctype, kwargs)
            .await?
            .to_json();
        let mut map = Vec::new();
        if let Json::Array(items) = records {
            for r in items {
                let name = r.get("name").cloned().unwrap_or(Json::Null);
                match map.iter_mut().find(|(n, _): &&mut (Json, Json)| *n == name) {
                    Some(slot) => slot.1 = r,
                    None => map.push((name, r)),
                }
            }
        }
        title_maps.push((link_doctype, map));
    }

    if let Json::Array(items) = docs {
        for li in items.iter_mut() {
            let Json::Object(row) = li else { continue };
            for f in fields_to_expand {
                let Json::String(fieldname) = f else { continue };
                let Some((_, link_doctype)) = field_to_doctype.iter().find(|(n, _)| n == fieldname)
                else {
                    continue;
                };
                let val = row.get(fieldname).cloned().unwrap_or(Json::Null);
                let title = title_maps
                    .iter()
                    .find(|(d, _)| d == link_doctype)
                    .and_then(|(_, m)| m.iter().find(|(n, _)| *n == val))
                    .map(|(_, r)| r.clone());
                if py::truthy(&val)
                    && let Some(t) = title
                {
                    row.insert(fieldname.clone(), t);
                }
            }
        }
    }
    Ok(())
}

/// `for li in docs: li.get(...)`: baris harus dict; list (hasil `as_list`) -> `AttributeError`.
fn rows_of(docs: &Json) -> FrappeResult<Vec<Map<String, Json>>> {
    match docs {
        Json::Array(items) => items
            .iter()
            .map(|li| match li {
                Json::Object(m) => Ok(m.clone()),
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
