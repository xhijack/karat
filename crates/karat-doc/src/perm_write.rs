//! Field-level permissions of the write path (FR-DOC-4, FR-PERM write path), `model/document.py`:
//! `Document.validate_higher_perm_levels`, `reset_values_if_no_permlevel_access`, `_restore_masked_fields_from_db`,
//! `_check_transition_permission`, `_has_fieldlevel_read_restrictions`, and `copy_with_fieldlevel_read_permissions`.
//!
//! Permlevel rights are read from the permissions of the parent DocType for the session user's roles
//! (`Document.get_permlevel_access`, [`karat_perm::fields::doc_permlevel_access`]); `masked_fields` through
//! [`karat_perm::fields::masked_fields`].

use crate::{DocState, defaults, lifecycle, load, pyval};
use karat_core::meta::permlevel_of;
use karat_core::model::{is_display_fieldtype, is_table_fieldtype};
use karat_core::{Ctx, DocMeta, Document, FrappeResult, MetaRow, Value};
use karat_perm::fields::{self, MaskedNames};
use std::collections::BTreeSet;

const ADMINISTRATOR: &str = "Administrator";

/// `Meta.get_high_permlevel_fields()`: `(df.permlevel or 0) > 0`.
fn high_permlevel_fields(meta: &DocMeta) -> Vec<&MetaRow> {
    meta.fields
        .iter()
        .filter(|df| permlevel_of(df).unwrap_or(0) > 0)
        .collect()
}

/// The `to_reset` part of `reset_values_if_no_permlevel_access`: a permlevel outside `has_access_to` and not a
/// display fieldtype (`display_fieldtypes`). The HTTP path never fills `flags.ignore_permlevel_for_fields`.
fn fields_to_reset(high: &[&MetaRow], has_access_to: &[Option<i64>]) -> Vec<(String, bool)> {
    high.iter()
        .filter(|df| {
            !has_access_to.contains(&permlevel_of(df)) && !is_display_fieldtype(df.fieldtype())
        })
        .filter_map(|df| {
            df.fieldname()
                .map(|f| (f.to_owned(), is_table_fieldtype(df.fieldtype())))
        })
        .collect()
}

/// Source of the reset values (`ref_doc`): the template `frappe.new_doc(doctype)` for a new document/row, otherwise the
/// old document (`get_latest()` or the old row with the same `name`).
enum RefDoc {
    Template(indexmap::IndexMap<String, Value>),
    Doc(Document),
}

impl RefDoc {
    fn value(&self, fieldname: &str) -> Value {
        match self {
            RefDoc::Template(t) => t.get(fieldname).cloned().unwrap_or(Value::Null),
            RefDoc::Doc(d) => d.get(fieldname).cloned().unwrap_or(Value::Null),
        }
    }

    fn rows(&self, fieldname: &str) -> Vec<Document> {
        match self {
            RefDoc::Template(_) => Vec::new(),
            RefDoc::Doc(d) => d.children.get(fieldname).cloned().unwrap_or_default(),
        }
    }
}

/// `self.set(df.fieldname, ref_doc.get(df.fieldname))`: a Table field receives the rows of the reference document
/// (empty for a template).
fn apply_reset(doc: &mut Document, to_reset: &[(String, bool)], ref_doc: &RefDoc) {
    for (fieldname, is_table) in to_reset {
        if *is_table {
            doc.children
                .insert(fieldname.clone(), ref_doc.rows(fieldname));
        } else {
            doc.set(fieldname.clone(), ref_doc.value(fieldname));
        }
    }
}

/// `self.get_latest()`: `_doc_before_save`, loaded when it is not there yet.
async fn latest(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<Document> {
    if let Some(d) = &st.doc_before_save {
        return Ok(d.clone());
    }
    let doctype = st.doc.doctype.clone();
    let name = st.doc.get("name").cloned().unwrap_or(Value::Null);
    match load::get_doc_by(ctx, &doctype, &name, false).await? {
        Some(l) => {
            st.doc_before_save = Some(l.doc.clone());
            Ok(l.doc)
        }
        None => Err(load::not_found(ctx, &doctype, &pyval::cstr(&name))),
    }
}

/// `Document.validate_higher_perm_levels()`: a user without write permission on permlevel > 0 gets the old value
/// (existing document) or the default (new document) for that field. Children: only for an existing document; a new row
/// uses the child template without `parent_doc`, an existing row uses the row with the same `name` in the old document
/// (none -> left alone). Does not apply to Administrator and `flags.ignore_permissions`.
pub async fn validate_higher_perm_levels(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    if st.flags.ignore_permissions || ctx.user == ADMINISTRATOR {
        return Ok(());
    }
    let meta = st.metas.parent.clone();
    let has_access_to = fields::doc_permlevel_access(ctx, &st.doc, &meta, "write").await?;
    let to_reset = fields_to_reset(&high_permlevel_fields(&meta), &has_access_to);
    let is_new = st.is_new();
    if !to_reset.is_empty() {
        let ref_doc = if is_new {
            RefDoc::Template(defaults::new_doc_template(ctx, &meta).await?)
        } else {
            RefDoc::Doc(latest(ctx, st).await?)
        };
        apply_reset(&mut st.doc, &to_reset, &ref_doc);
    }
    if is_new {
        return Ok(());
    }
    for (table_field, child_doctype) in meta.table_doctypes(false) {
        let child_meta = st.metas.meta_of(&child_doctype)?.clone();
        let to_reset = fields_to_reset(&high_permlevel_fields(&child_meta), &has_access_to);
        if to_reset.is_empty() {
            continue;
        }
        let count = st.doc.children.get(&table_field).map_or(0, Vec::len);
        for i in 0..count {
            let Some(row) = st.doc.children.get(&table_field).and_then(|r| r.get(i)) else {
                continue;
            };
            let row_is_new = row.get("__islocal").is_some_and(pyval::truthy);
            let row_name = row.get("name").cloned().unwrap_or(Value::Null);
            let ref_doc = if row_is_new {
                RefDoc::Template(defaults::new_doc_template(ctx, &child_meta).await?)
            } else {
                // `self.parent_doc.get_latest()`, then the row with `d.name == self.name`.
                let parent_latest = latest(ctx, st).await?;
                let found = parent_latest
                    .children
                    .get(&table_field)
                    .and_then(|rows| {
                        rows.iter().find(|d| {
                            pyval::py_eq(d.get("name").unwrap_or(&Value::Null), &row_name)
                        })
                    })
                    .cloned();
                match found {
                    Some(d) => RefDoc::Doc(d),
                    None => continue,
                }
            };
            if let Some(row) = st
                .doc
                .children
                .get_mut(&table_field)
                .and_then(|r| r.get_mut(i))
            {
                apply_reset(row, &to_reset, &ref_doc);
            }
        }
    }
    Ok(())
}

/// `Document._restore_masked_fields_from_db()`: when the session user is not Administrator, an existing document takes
/// back the values of masked fields (parent, and children with `parenttype` = the parent DocType) from
/// `frappe.get_doc(doctype, name)`, so that the `XXXXXXXX` placeholder from the client is not stored. New child rows
/// (no matching name in the DB) are skipped.
pub async fn restore_masked_fields_from_db(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    if ctx.user == ADMINISTRATOR || st.is_new() {
        return Ok(());
    }
    let meta = st.metas.parent.clone();
    let mask_fields = fields::masked_fields(ctx, &meta, None).await?;
    let mut child_mask_fields = Vec::new();
    for (table_field, child_doctype) in meta.table_doctypes(false) {
        let child_meta = st.metas.meta_of(&child_doctype)?.clone();
        let masked = fields::masked_fields(ctx, &child_meta, Some(&meta.name)).await?;
        if !masked.is_empty() {
            child_mask_fields.push((table_field, masked));
        }
    }
    if mask_fields.is_empty() && child_mask_fields.is_empty() {
        return Ok(());
    }
    let name = st.doc.get("name").cloned().unwrap_or(Value::Null);
    let db_doc = match load::get_doc_by(ctx, &meta.name, &name, false).await? {
        Some(l) => l.doc,
        None => return Err(load::not_found(ctx, &meta.name, &pyval::cstr(&name))),
    };
    for df in mask_fields.iter() {
        if let Some(f) = df.fieldname() {
            st.doc.set(f, db_doc.get(f).cloned().unwrap_or(Value::Null));
        }
    }
    for (table_field, masked) in child_mask_fields {
        let db_rows = db_doc
            .children
            .get(&table_field)
            .cloned()
            .unwrap_or_default();
        let Some(rows) = st.doc.children.get_mut(&table_field) else {
            continue;
        };
        for row in rows.iter_mut() {
            let row_name = row.get("name").cloned().unwrap_or(Value::Null);
            if !pyval::truthy(&row_name) {
                continue;
            }
            // `{row.name: row for row in db_doc.get(fieldname)}`: the last name wins.
            let Some(db_row) = db_rows
                .iter()
                .rev()
                .find(|d| pyval::py_eq(d.get("name").unwrap_or(&Value::Null), &row_name))
            else {
                continue;
            };
            for df in masked.iter() {
                if let Some(f) = df.fieldname() {
                    row.set(f, db_row.get(f).cloned().unwrap_or(Value::Null));
                }
            }
        }
    }
    Ok(())
}

/// `Document._check_transition_permission(permtype)`: `check_permission(permtype)` for the current document, then
/// (without `ignore_permissions`) `frappe.has_permission(doctype, permtype, doc_before_save, throw=True)`.
pub async fn check_transition_permission(
    ctx: &mut Ctx,
    st: &DocState,
    ptype: &str,
) -> FrappeResult<()> {
    lifecycle::check_permission(ctx, st, ptype).await?;
    if let Some(before) = &st.doc_before_save
        && !st.flags.ignore_permissions
    {
        let doctype = st.doc.doctype.clone();
        karat_perm::has_permission_or_throw(
            ctx,
            karat_perm::HasPerm::new(&doctype, ptype).doc(before),
        )
        .await?;
    }
    Ok(())
}

/// `Document._has_fieldlevel_read_restrictions()`: there is a masked field (parent, or child with `parenttype`), or a
/// non-zero permlevel (parent and all children, including computed tables) that the session user cannot read.
pub async fn has_fieldlevel_read_restrictions(ctx: &mut Ctx, st: &DocState) -> FrappeResult<bool> {
    let meta = st.metas.parent.clone();
    if !fields::masked_fields(ctx, &meta, None).await?.is_empty() {
        return Ok(true);
    }
    let mut permlevels: BTreeSet<Option<i64>> = meta
        .fields
        .iter()
        .map(permlevel_of)
        .filter(|p| p.is_some_and(|v| v != 0))
        .collect();
    for (_, child_doctype) in meta.table_doctypes(true) {
        let child_meta = karat_meta::get_meta(ctx, &child_doctype).await?;
        permlevels.extend(
            child_meta
                .fields
                .iter()
                .map(permlevel_of)
                .filter(|p| p.is_some_and(|v| v != 0)),
        );
        if !fields::masked_fields(ctx, &child_meta, Some(&meta.name))
            .await?
            .is_empty()
        {
            return Ok(true);
        }
    }
    let access = fields::doc_permlevel_access(ctx, &st.doc, &meta, "read").await?;
    Ok(permlevels.iter().any(|p| !access.contains(p)))
}

/// `copy_with_fieldlevel_read_permissions()` together with the masked fieldnames (for the serializer). Administrator or
/// no read restrictions: a full copy without masks.
pub async fn copy_with_fieldlevel_read_permissions_masked(
    ctx: &mut Ctx,
    st: &DocState,
) -> FrappeResult<(Document, MaskedNames)> {
    if ctx.user == ADMINISTRATOR || !has_fieldlevel_read_restrictions(ctx, st).await? {
        return Ok((st.doc.clone(), MaskedNames::default()));
    }
    // `get_doc(copy.deepcopy(self.as_dict()))`: a separate document, the original stays whole for jobs and webhooks.
    let mut doc = st.doc.clone();
    let masked = fields::apply_fieldlevel_read_permissions(ctx, &mut doc).await?;
    Ok((doc, masked))
}

/// `Document.copy_with_fieldlevel_read_permissions()`: a copy without the values that the session user may not read
/// (permlevel and mask); the original document does not change.
pub async fn copy_with_fieldlevel_read_permissions(
    ctx: &mut Ctx,
    st: &DocState,
) -> FrappeResult<Document> {
    Ok(copy_with_fieldlevel_read_permissions_masked(ctx, st)
        .await?
        .0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use indexmap::IndexMap;

    fn df(fieldname: &str, fieldtype: &str, permlevel: i64) -> MetaRow {
        let mut v = IndexMap::new();
        v.insert("fieldname".into(), Value::from(fieldname));
        v.insert("fieldtype".into(), Value::from(fieldtype));
        v.insert("permlevel".into(), Value::Int(permlevel));
        MetaRow::new("DocField", v)
    }

    /// `reset_values_if_no_permlevel_access`: only permlevels outside the write rights, without display fieldtypes; a
    /// Table is marked so that its rows are replaced too.
    #[test]
    fn selects_fields_to_reset() {
        let rows = [
            df("a", "Data", 1),
            df("b", "Data", 2),
            df("sec", "Section Break", 2),
            df("t", "Table", 2),
        ];
        let high: Vec<&MetaRow> = rows.iter().collect();
        let got = fields_to_reset(&high, &[Some(0), Some(1)]);
        assert_eq!(got, vec![("b".to_owned(), false), ("t".to_owned(), true)]);
        assert!(fields_to_reset(&high, &[Some(1), Some(2)]).is_empty());
    }

    /// A new template empties the Table and gives `None` for a missing field; an old document gives its value.
    #[test]
    fn reset_is_applied() {
        let mut doc = Document::new("KT Simple");
        doc.set("secret_note", Value::from("baru"));
        doc.children
            .insert("items".into(), vec![Document::new("KT Child")]);
        let to_reset = vec![
            ("secret_note".to_owned(), false),
            ("items".to_owned(), true),
        ];
        apply_reset(&mut doc, &to_reset, &RefDoc::Template(IndexMap::new()));
        assert_eq!(doc.get("secret_note"), Some(&Value::Null));
        assert_eq!(doc.children.get("items").map(Vec::len), Some(0));

        let mut old = Document::new("KT Simple");
        old.set("secret_note", Value::from("lama"));
        old.children.insert(
            "items".into(),
            vec![Document::new("KT Child"), Document::new("KT Child")],
        );
        apply_reset(&mut doc, &to_reset, &RefDoc::Doc(old));
        assert_eq!(doc.get("secret_note"), Some(&Value::from("lama")));
        assert_eq!(doc.children.get("items").map(Vec::len), Some(2));
    }

    #[test]
    fn fields_of_high_permlevel() {
        let mut meta = DocMeta::new("KT X");
        meta.fields = vec![df("a", "Data", 0), df("b", "Data", 1), df("c", "Int", 2)];
        let got: Vec<&str> = high_permlevel_fields(&meta)
            .iter()
            .filter_map(|d| d.fieldname())
            .collect();
        assert_eq!(got, vec!["b", "c"]);
    }
}
