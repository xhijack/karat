//! `frappe/desk/link_title.py` (FR-DESK-4, S8 W4): judul `show_title_field_in_link` untuk kumpulan nilai Link,
//! dipakai `reportview.get` dengan `with_link_titles` (`send_compressed_link_titles`, kunci respons `_link_titles`).

use super::pyfn::Cell;
use karat_core::{Ctx, FrappeResult};
use karat_db::query::{QueryOutput, py};
use karat_perm::HasPerm;
use serde_json::{Map, Value as Json, json};

/// `TITLE_BATCH_SIZE`.
pub const TITLE_BATCH_SIZE: usize = 500;

/// Bagian `get_field_info` yang dibaca `get_link_names_by_doctype`: kolom Link beserta DocType tujuan dan
/// `ignore_user_permissions`.
#[derive(Debug, Clone, PartialEq)]
pub struct LinkColumn {
    pub fieldname: String,
    pub fieldtype: String,
    pub options: Option<String>,
    pub ignore_user_permissions: bool,
}

/// `get_link_title_field(doctype)`: `title_field` bila `show_title_field_in_link`, bukan `name`, user punya
/// `select` (`frappe.has_permission`, `print_logs=False`), dan field itu ada di `get_permitted_fields(doctype,
/// ignore_virtual=True)`.
pub async fn get_link_title_field(ctx: &mut Ctx, doctype: &str) -> FrappeResult<Option<String>> {
    let meta = karat_meta::get_meta(ctx, doctype).await?;
    let title_field = meta.get_str("title_field").unwrap_or_default();
    if !(meta.truthy("show_title_field_in_link") && !title_field.is_empty()) {
        return Ok(None);
    }
    let title_field = karat_core::pystr::py_strip(title_field).to_owned();
    if title_field == "name"
        || !karat_perm::has_permission(ctx, HasPerm::new(doctype, "select").quiet()).await?
    {
        return Ok(None);
    }
    let user = ctx.user.clone();
    let permitted =
        karat_perm::fields::permitted_fields(ctx, doctype, None, &user, None, true).await?;
    if !permitted.contains(&title_field) {
        return Ok(None);
    }
    Ok(Some(title_field))
}

/// `get_link_titles(doctype, title_field, names, ignore_user_permissions=...)`: per batch 500 nama,
/// `frappe.get_list(doctype, filters={"name": ("in", batch)}, fields=["name", title_field], limit=len(batch))`;
/// kunci hasil = `row.name` dari database (bisa beda huruf dengan nilai Link, collation case-insensitive).
pub async fn get_link_titles(
    ctx: &mut Ctx,
    doctype: &str,
    title_field: &str,
    names: &[Json],
    ignore_user_permissions: bool,
) -> FrappeResult<Vec<(String, Json)>> {
    let mut titles: Vec<(String, Json)> = Vec::new();
    for batch in names.chunks(TITLE_BATCH_SIZE) {
        let mut kwargs = Map::new();
        kwargs.insert("filters".into(), json!({ "name": ["in", batch] }));
        kwargs.insert("fields".into(), json!(["name", title_field]));
        kwargs.insert("limit".into(), json!(batch.len()));
        kwargs.insert(
            "ignore_user_permissions".into(),
            Json::Bool(ignore_user_permissions),
        );
        let rows = match crate::client::frappe_get_list(ctx, doctype, kwargs).await? {
            QueryOutput::Dicts(rows) => rows,
            _ => Vec::new(),
        };
        for row in rows {
            let name = row
                .get("name")
                .map(|v| Cell::plain(v.clone()).cstr())
                .unwrap_or_default();
            let title = row.get(title_field).map_or(Json::Null, |v| v.to_json());
            match titles.iter_mut().find(|(k, _)| *k == name) {
                Some(slot) => slot.1 = title,
                None => titles.push((name, title)),
            }
        }
    }
    Ok(titles)
}

/// `send_link_titles(link_titles)`: `frappe.local.response["_link_titles"]` dibuat bila belum ada lalu di-`update`.
pub fn send_link_titles(ctx: &mut Ctx, link_titles: Map<String, Json>) {
    let slot = ctx
        .response
        .entry("_link_titles")
        .or_insert_with(|| Json::Object(Map::new()));
    if !slot.is_object() {
        *slot = Json::Object(Map::new());
    }
    if let Json::Object(m) = slot {
        m.extend(link_titles);
    }
}

/// `get_link_names_by_doctype(columns, rows)`: nilai truthy unik tiap kolom Link (dict dengan `fieldtype` Link,
/// `fieldname` dan `options` truthy), dikelompokkan per `(options, bool(ignore_user_permissions))` dalam urutan
/// kemunculan pertama. Baris list (`compress`): `row[index]` bila ada.
pub fn get_link_names_by_doctype(
    columns: &[Option<LinkColumn>],
    rows: &[Json],
) -> Vec<((String, bool), Vec<Json>)> {
    let link_columns: Vec<(usize, (String, bool))> = columns
        .iter()
        .enumerate()
        .filter_map(|(i, c)| {
            let c = c.as_ref()?;
            let options = c.options.as_deref().filter(|o| !o.is_empty())?;
            (c.fieldtype == "Link" && !c.fieldname.is_empty())
                .then(|| (i, (options.to_owned(), c.ignore_user_permissions)))
        })
        .collect();
    let mut out: Vec<((String, bool), Vec<Json>)> = Vec::new();
    for row in rows {
        for (index, key) in &link_columns {
            let name = match row {
                Json::Array(cells) => cells.get(*index).cloned().unwrap_or(Json::Null),
                Json::Object(m) => columns[*index]
                    .as_ref()
                    .and_then(|c| m.get(&c.fieldname))
                    .cloned()
                    .unwrap_or(Json::Null),
                _ => Json::Null,
            };
            if !py::truthy(&name) {
                continue;
            }
            match out.iter_mut().find(|(k, _)| k == key) {
                Some((_, names)) => {
                    if !names.contains(&name) {
                        names.push(name);
                    }
                }
                None => out.push((key.clone(), vec![name])),
            }
        }
    }
    out
}

/// `get_report_link_titles(columns, rows)`: `{"<doctype>::<name>": judul}` untuk DocType tujuan yang punya judul
/// tampil (`get_link_title_field`).
pub async fn get_report_link_titles(
    ctx: &mut Ctx,
    columns: &[Option<LinkColumn>],
    rows: &[Json],
) -> FrappeResult<Map<String, Json>> {
    let mut titles = Map::new();
    for ((doctype, ignore_user_permissions), names) in get_link_names_by_doctype(columns, rows) {
        let Some(title_field) = get_link_title_field(ctx, &doctype).await? else {
            continue;
        };
        for (name, title) in
            get_link_titles(ctx, &doctype, &title_field, &names, ignore_user_permissions).await?
        {
            titles.insert(format!("{doctype}::{name}"), title);
        }
    }
    Ok(titles)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn col(
        fieldname: &str,
        fieldtype: &str,
        options: Option<&str>,
        iup: bool,
    ) -> Option<LinkColumn> {
        Some(LinkColumn {
            fieldname: fieldname.into(),
            fieldtype: fieldtype.into(),
            options: options.map(str::to_owned),
            ignore_user_permissions: iup,
        })
    }

    #[test]
    fn nama_per_doctype_urutan_kemunculan() {
        let columns = vec![
            col("name", "Data", None, false),
            col("titled", "Link", Some("KT Titled"), false),
            col("link_v4", "Link", Some("KT Link V4"), false),
            None,
            col("other", "Link", Some("KT Titled"), true),
            col("empty", "Link", Some(""), false),
        ];
        let rows = vec![
            json!(["kt4-link-2", null, "kt4-link-1", "x", "kt-titled-2", "y"]),
            json!(["kt4-link-1", "kt-titled-1", null, "x", "kt-titled-2"]),
            json!(["kt4-link-3", "kt-titled-1", "", "x"]),
        ];
        let out = get_link_names_by_doctype(&columns, &rows);
        assert_eq!(
            out,
            vec![
                (("KT Link V4".into(), false), vec![json!("kt4-link-1")]),
                (("KT Titled".into(), true), vec![json!("kt-titled-2")]),
                (("KT Titled".into(), false), vec![json!("kt-titled-1")]),
            ]
        );
        assert!(get_link_names_by_doctype(&columns, &[]).is_empty());
    }
}
