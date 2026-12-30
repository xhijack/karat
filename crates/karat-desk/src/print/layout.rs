//! `www/printview.py:make_layout`, `is_visible`, `has_value`, and `get_visible_columns` for the standard format
//! (without the `format_data` of Print Format Builder, STUB S-DESK-11).

use karat_core::html::strip_html;
use karat_core::meta::{permlevel_of, value_truthy};
use karat_core::{DocMeta, Document, MetaRow, Value};
use karat_doc::pyval;
use std::sync::Arc;

/// `get_permlevel_access("read")` of the document; child rows use the permissions of their parent DocType.
pub(super) type Access = [Option<i64>];

/// One DocField in the layout; `start`/`end` cut the table at a `page_break`.
#[derive(Debug, Clone)]
pub(super) struct Field {
    meta: Arc<DocMeta>,
    index: usize,
    pub start: usize,
    pub end: Option<usize>,
}

impl Field {
    /// Field number `index` of `meta`, without copying its row.
    pub(super) fn new(meta: &Arc<DocMeta>, index: usize) -> Self {
        Self {
            meta: meta.clone(),
            index,
            start: 0,
            end: None,
        }
    }

    pub(super) fn df(&self) -> &MetaRow {
        &self.meta.fields[self.index]
    }
}

#[derive(Debug, Default)]
pub(super) struct Section {
    pub label: Option<String>,
    pub columns: Vec<Vec<Field>>,
    pub has_data: bool,
}

/// A page contains sections, which contain columns.
pub(super) type Layout = Vec<Vec<Section>>;

/// `make_layout(doc, meta)`; as upstream, empty HTML and Signature fields are filled in so that they are printed.
pub(super) fn make_layout(doc: &mut Document, meta: &Arc<DocMeta>, access: &Access) -> Layout {
    let mut layout: Layout = Vec::new();
    let mut page: Vec<Section> = Vec::new();
    for (index, df) in meta.fields.iter().enumerate() {
        let fieldtype = df.fieldtype();
        let fieldname = df.fieldname().unwrap_or_default();
        if fieldtype == "Section Break" || page.is_empty() {
            if page.len() > 1 && page.last().is_some_and(|s| !s.has_data) {
                page.pop();
            }
            let label = df.get_str("label").filter(|l| !l.is_empty());
            page.push(Section {
                label: label
                    .filter(|_| fieldtype == "Section Break")
                    .map(str::to_owned),
                ..Section::default()
            });
        } else if fieldtype == "Column Break" {
            if let Some(section) = page.last_mut() {
                section.columns.push(Vec::new());
            }
        } else {
            last_column(&mut page);
        }
        if fieldtype == "HTML" && df.options().is_some_and(|o| !o.is_empty()) {
            doc.set(fieldname, Value::Json(true.into()));
        }
        if fieldtype == "Signature" && !value_truthy(doc.get(fieldname)) {
            doc.set(
                fieldname,
                Value::from("/assets/frappe/images/signature-placeholder.png"),
            );
        }
        if !is_visible(df, doc, meta, access) || !has_value(df, doc) {
            continue;
        }
        let mut field = Field::new(meta, index);
        if fieldtype == "Table" {
            let rows = doc.children.get(fieldname).map_or(&[][..], Vec::as_slice);
            for (i, row) in rows.iter().enumerate() {
                if value_truthy(row.get("page_break")) {
                    let next = Field {
                        start: i,
                        ..field.clone()
                    };
                    field.end = Some(i);
                    push_field(&mut page, std::mem::replace(&mut field, next));
                    layout.push(std::mem::replace(&mut page, vec![Section::default()]));
                }
            }
        }
        push_field(&mut page, field);
    }
    layout.push(page);
    layout
}

/// Upstream does not mark a section on a table's continuation page as `has_data`; this is not visible, because it
/// has no label and the first section of a page is never dropped.
fn push_field(page: &mut Vec<Section>, field: Field) {
    last_column(page).push(field);
    if let Some(section) = page.last_mut() {
        section.has_data = true;
    }
}

/// `append_empty_field_dict_to_page_column`: the last column of the last section, created if it does not exist yet.
fn last_column(page: &mut Vec<Section>) -> &mut Vec<Field> {
    if page.is_empty() {
        page.push(Section::default());
    }
    let last = page.len() - 1;
    let columns = &mut page[last].columns;
    if columns.is_empty() {
        columns.push(Vec::new());
    }
    let last = columns.len() - 1;
    &mut columns[last]
}

/// `is_visible(df, doc)` with `Document.is_print_hide`.
fn is_visible(df: &MetaRow, doc: &Document, meta: &DocMeta, access: &Access) -> bool {
    if matches!(df.fieldtype(), "Section Break" | "Column Break" | "Button") {
        return false;
    }
    let permlevel = permlevel_of(df);
    if permlevel.unwrap_or(0) > 0 && !access.contains(&permlevel) {
        return false;
    }
    let zero = doc
        .get(df.fieldname().unwrap_or_default())
        .is_some_and(|v| pyval::py_eq(v, &Value::Int(0)));
    let hidden = zero && !meta.istable() && df.truthy("print_hide_if_no_value");
    !hidden && !df.truthy("print_hide")
}

/// `has_value(df, doc)`.
fn has_value(df: &MetaRow, doc: &Document) -> bool {
    let fieldname = df.fieldname().unwrap_or_default();
    if let Some(rows) = doc.children.get(fieldname) {
        return !rows.is_empty();
    }
    match doc.get(fieldname) {
        None | Some(Value::Null) => false,
        Some(v) => match pyval::as_str(v) {
            Some("") => false,
            Some(s) if is_blank(s) => matches!(df.fieldtype(), "Text" | "Text Editor"),
            Some(_) => true,
            None => !matches!(v, Value::Json(serde_json::Value::Array(a)) if a.is_empty()),
        },
    }
}

/// `not strip_html(value).strip()`.
fn is_blank(s: &str) -> bool {
    karat_core::pystr::py_strip(&strip_html(s)).is_empty()
}

/// `get_visible_columns(data, table_meta, df)`: the columns that may be printed and are filled in at least one row.
pub(super) fn visible_columns(
    rows: &[Document],
    meta: &Arc<DocMeta>,
    access: &Access,
) -> Vec<Field> {
    let Some(first) = rows.first() else {
        return Vec::new();
    };
    meta.fields
        .iter()
        .enumerate()
        .filter(|(_, df)| is_visible(df, first, meta, access) && column_has_value(rows, df))
        .map(|(index, _)| Field::new(meta, index))
        .collect()
}

fn column_has_value(rows: &[Document], df: &MetaRow) -> bool {
    if matches!(df.fieldtype(), "Float" | "Currency") && !df.truthy("print_hide_if_no_value") {
        return true;
    }
    let fieldname = df.fieldname().unwrap_or_default();
    rows.iter().any(|row| match row.get(fieldname) {
        Some(v) if pyval::truthy(v) => pyval::as_str(v).is_none_or(|s| !is_blank(s)),
        _ => false,
    })
}
