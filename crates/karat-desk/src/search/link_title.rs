//! `frappe/desk/link_title.py` (FR-DESK-4, S8 W4): the `show_title_field_in_link` titles for a set of Link values,
//! used by `reportview.get` with `with_link_titles` (`send_compressed_link_titles`, response key `_link_titles`).

use super::pyfn::Cell;
use indexmap::{IndexMap, IndexSet};
use karat_core::busy::{MANY_ROWS, in_place};
use karat_core::{Ctx, FrappeResult};
use karat_db::Row;
use karat_db::query::{QueryOutput, py};
use karat_perm::HasPerm;
use serde_json::{Map, Value as Json, json};

/// `TITLE_BATCH_SIZE`.
pub const TITLE_BATCH_SIZE: usize = 500;

/// The part of `get_field_info` that `get_link_names_by_doctype` reads: the Link columns with their target DocType
/// and `ignore_user_permissions`.
#[derive(Debug, Clone, PartialEq)]
pub struct LinkColumn {
    pub fieldname: String,
    pub fieldtype: String,
    pub options: Option<String>,
    pub ignore_user_permissions: bool,
}

/// `get_link_title_field(doctype)`: `title_field` if `show_title_field_in_link`, not `name`, the user has
/// `select` (`frappe.has_permission`, `print_logs=False`), and the field is in `get_permitted_fields(doctype,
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

/// `get_link_titles(doctype, title_field, names, ignore_user_permissions=...)`: per batch of 500 names,
/// `frappe.get_list(doctype, filters={"name": ("in", batch)}, fields=["name", title_field], limit=len(batch))`;
/// the result key = `row.name` from the database (its letter case can differ from the Link value, case-insensitive
/// collation).
pub async fn get_link_titles(
    ctx: &mut Ctx,
    doctype: &str,
    title_field: &str,
    names: &[Json],
    ignore_user_permissions: bool,
) -> FrappeResult<Vec<(String, Json)>> {
    let mut titles = IndexMap::new();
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
        update_titles(&mut titles, &rows, title_field);
    }
    Ok(in_place(titles.len() >= MANY_ROWS, || {
        titles.into_iter().collect()
    }))
}

/// `titles.update({row.name: row.get(title_field) for row in rows})`: a name that is already there keeps its place.
fn update_titles(titles: &mut IndexMap<String, Json>, rows: &[Row], title_field: &str) {
    for row in rows {
        let name = row
            .get("name")
            .map(|v| Cell::plain(v.clone()).cstr())
            .unwrap_or_default();
        let title = row.get(title_field).map_or(Json::Null, |v| v.to_json());
        titles.insert(name, title);
    }
}

/// `send_link_titles(link_titles)`: `frappe.local.response["_link_titles"]` is created if it does not exist, then
/// `update`d.
pub fn send_link_titles(ctx: &mut Ctx, link_titles: Map<String, Json>) {
    let slot = ctx
        .response
        .entry("_link_titles")
        .or_insert_with(|| Json::Object(Map::new()));
    if !slot.is_object() {
        *slot = Json::Object(Map::new());
    }
    if let Json::Object(m) = slot {
        in_place(link_titles.len() >= MANY_ROWS, || m.extend(link_titles));
    }
}

/// `get_link_names_by_doctype(columns, rows)`: the unique truthy values of each Link column (a dict with
/// `fieldtype` Link, truthy `fieldname` and `options`), grouped by `(options, bool(ignore_user_permissions))` in
/// order of first appearance. List rows (`compress`): `row[index]` if there is one.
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
    // There can be as many unique values as result rows: looked up by hash, not by scanning a list (K-M6-36).
    let mut out: IndexMap<&(String, bool), IndexSet<&Json>> = IndexMap::new();
    for row in rows {
        for (index, key) in &link_columns {
            let name = match row {
                Json::Array(cells) => cells.get(*index),
                Json::Object(m) => columns[*index].as_ref().and_then(|c| m.get(&c.fieldname)),
                _ => None,
            };
            if let Some(name) = name.filter(|n| py::truthy(n)) {
                out.entry(key).or_default().insert(name);
            }
        }
    }
    out.into_iter()
        .map(|(key, names)| (key.clone(), names.into_iter().cloned().collect()))
        .collect()
}

/// `get_report_link_titles(columns, rows)`: `{"<doctype>::<name>": title}` for target DocTypes that have a visible
/// title (`get_link_title_field`).
pub async fn get_report_link_titles(
    ctx: &mut Ctx,
    columns: &[Option<LinkColumn>],
    rows: &[Json],
) -> FrappeResult<Map<String, Json>> {
    let mut titles = Map::new();
    let names = in_place(rows.len() >= MANY_ROWS, || {
        get_link_names_by_doctype(columns, rows)
    });
    for ((doctype, ignore_user_permissions), names) in names {
        let Some(title_field) = get_link_title_field(ctx, &doctype).await? else {
            continue;
        };
        let found =
            get_link_titles(ctx, &doctype, &title_field, &names, ignore_user_permissions).await?;
        in_place(names.len() >= MANY_ROWS, || {
            for (name, title) in found {
                titles.insert(format!("{doctype}::{name}"), title);
            }
            drop(names);
        });
    }
    Ok(titles)
}

#[cfg(test)]
mod tests {
    use super::*;
    use karat_core::Value;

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
    fn names_per_doctype_in_order_of_appearance() {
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

    /// The same name in two DocTypes stands on its own in each, and names that differ only in letter case stay two
    /// names; the order is that of first appearance.
    #[test]
    fn duplicate_names_and_case_differences() {
        let columns = vec![
            col("a", "Link", Some("KT Titled"), false),
            col("b", "Link", Some("KT Link V4"), false),
            col("c", "Link", Some("KT Titled"), false),
        ];
        let rows = vec![
            json!({"a": "Satu", "b": "Satu", "c": "dua"}),
            json!({"a": "satu", "b": "SATU", "c": "Satu"}),
            json!({"a": "dua", "b": "satu", "c": "Dua"}),
            json!(["Satu", "Satu", "tiga"]),
        ];
        assert_eq!(
            get_link_names_by_doctype(&columns, &rows),
            vec![
                (
                    ("KT Titled".into(), false),
                    ["Satu", "dua", "satu", "Dua", "tiga"]
                        .map(Json::from)
                        .to_vec()
                ),
                (
                    ("KT Link V4".into(), false),
                    ["Satu", "SATU", "satu"].map(Json::from).to_vec()
                ),
            ]
        );
    }

    /// `dict.update`: a name that appears again in a later batch updates the title without moving.
    #[test]
    fn titles_by_first_appearance() {
        let row = |name: &str, title: &str| -> Row {
            [
                ("name".to_owned(), Value::from(name)),
                ("title".to_owned(), Value::from(title)),
            ]
            .into_iter()
            .collect()
        };
        let mut titles = IndexMap::new();
        update_titles(&mut titles, &[row("Satu", "A"), row("satu", "B")], "title");
        update_titles(&mut titles, &[row("dua", "C"), row("Satu", "D")], "title");
        assert_eq!(
            titles.into_iter().collect::<Vec<_>>(),
            [("Satu", "D"), ("satu", "B"), ("dua", "C")].map(|(k, v)| (k.to_owned(), json!(v)))
        );
    }
}
