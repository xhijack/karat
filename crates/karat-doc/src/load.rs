//! Memuat dokumen dari DB: port `model/document.py:Document.load_from_db`, `load_children_from_db`,
//! `_load_child_table_from_db`, `init_valid_columns`, dan `_fix_numeric_types` (Single).
//!
//! Child (tahap S8, M3-D7): setiap field Table (termasuk computed) dimuat `SELECT * ... WHERE parent AND parenttype AND
//! parentfield ORDER BY idx ASC` dengan `FOR UPDATE` bila induk dimuat `for_update`, lalu lewat aturan `append`
//! ([`crate::child::adopt`], [`crate::child::push_row`]).

use crate::{Metas, defaults, num, pyval};
use karat_core::{Ctx, DocMeta, Document, FrappeError, FrappeResult, Value};
use std::sync::Arc;

/// Dokumen beserta meta yang dibutuhkan untuk menserialisasinya.
#[derive(Debug, Clone)]
pub struct Loaded {
    pub doc: Document,
    pub metas: Metas,
}

impl Loaded {
    pub fn meta(&self) -> &Arc<DocMeta> {
        &self.metas.parent
    }
}

/// `Document.load_from_db`: `frappe.throw(_("{0} {1} not found"), frappe.DoesNotExistError(doctype=self.doctype))`.
/// Atribut `doctype` dipakai `permissions.py:handle_does_not_exist_error` (403 bila user tidak punya read DocType
/// itu).
pub fn not_found(ctx: &mut Ctx, doctype: &str, name: &str) -> FrappeError {
    ctx.throw(
        karat_core::ExcType::DoesNotExistError,
        format!("{doctype} {name} not found"),
    )
    .with_doctype(doctype)
}

/// `frappe.get_doc(doctype, name, for_update=...)`. `None` bila tidak ada (pemanggil melempar
/// `DoesNotExistError` atau, seperti `getdoc`, menangkapnya).
pub async fn get_doc(
    ctx: &mut Ctx,
    doctype: &str,
    name: &str,
    for_update: bool,
) -> FrappeResult<Option<Loaded>> {
    get_doc_by(ctx, doctype, &Value::from(name), for_update).await
}

/// [`get_doc`] dengan `name` apa adanya. `Document.load_from_db` (`model/document.py`) punya jalur cepat untuk
/// `isinstance(self.name, str | int)`: SQL mentah `SELECT * FROM tab WHERE name = %s [FOR UPDATE]` tanpa `ORDER BY`
/// maupun `LIMIT`, lalu `d[0]`. Nama int diikat sebagai angka, jadi MariaDB membandingkan secara numerik seperti oracle
/// (`5` cocok dengan nama hash `5qea1m0o4c` dan `5vgn…`); indeks `name` tidak dipakai untuk perbandingan itu, sehingga
/// baris pertama adalah urutan pindai tabel MariaDB yang sama di kedua sisi, bukan baris terbaru. Tipe lain lewat
/// `frappe.db.get_value(doctype, filters=name, fieldname="*")`: `ORDER BY creation DESC LIMIT 1`
/// (`database.py:get_values`, `order_by` default menjadi `creation`).
pub async fn get_doc_by(
    ctx: &mut Ctx,
    doctype: &str,
    name: &Value,
    for_update: bool,
) -> FrappeResult<Option<Loaded>> {
    let metas = Metas::load(ctx, doctype).await?;
    let meta = metas.parent.clone();
    // `get_doc(doctype, name)` memanggil `get_controller(doctype)` sebelum `load_from_db` (DOC-2).
    crate::controller::check_requested_name(ctx, doctype, &meta).await?;
    if doctype == "DocType" || meta.is_virtual() {
        // STUB S-DOC-12: DocType `DocType` (bootstrap khusus) dan DocType virtual (`controller.load_from_db`).
        return Err(FrappeError::not_implemented(format!(
            "memuat dokumen {doctype} (DocType atau virtual)"
        )));
    }
    let mut doc = Document::new(meta.name.clone());
    if meta.issingle() {
        let mut values = singles_dict(ctx, &meta.name, for_update).await?;
        if values.is_empty() {
            // `frappe.new_doc(doctype, as_dict=True)`, name = doctype, tanpa `__islocal`.
            values = defaults::new_doc_template(ctx, &meta).await?;
            values.insert("name".into(), Value::from(meta.name.as_str()));
            values.shift_remove("__islocal");
        }
        doc.fields = values;
        init_valid_columns(&mut doc, &meta);
        fix_numeric_types(&mut doc, &meta);
    } else {
        // Jalur cepat `str | int` tanpa urutan; jalur `get_value` untuk tipe lain.
        let order = match name {
            Value::Str(_) | Value::Int(_) => "",
            _ => " ORDER BY `creation` DESC LIMIT 1",
        };
        let sql = format!(
            "SELECT * FROM {} WHERE `name` = ?{order}{}",
            karat_db::quote_ident(&karat_db::table_name(&meta.name)),
            if for_update { " FOR UPDATE" } else { "" }
        );
        let rows = karat_db::sql(&mut ctx.db, &sql, std::slice::from_ref(name)).await?;
        let Some(row) = rows.into_iter().next() else {
            return Ok(None);
        };
        doc.fields = row;
    }
    // `str(self.name)` untuk SQL; `_init_child` memakai `self.name` apa adanya.
    let parent_value = doc.get("name").cloned().unwrap_or_else(|| name.clone());
    let parent_name = pyval::cstr(&parent_value);
    for df in meta.table_fields(true) {
        let (Some(fieldname), Some(child_doctype)) = (df.fieldname(), df.options()) else {
            continue;
        };
        let child_meta = metas.meta_of(child_doctype)?;
        if child_meta.is_virtual() || df.truthy("is_virtual") {
            // STUB S-DOC-12: child table virtual.
            return Err(FrappeError::not_implemented(format!(
                "child table virtual {doctype}.{fieldname}"
            )));
        }
        let sql = format!(
            "SELECT * FROM {} WHERE `parent` = ? AND `parenttype` = ? AND `parentfield` = ? ORDER BY `idx` ASC{}",
            karat_db::quote_ident(&karat_db::table_name(child_doctype)),
            if for_update { " FOR UPDATE" } else { "" }
        );
        let rows = karat_db::sql(
            &mut ctx.db,
            &sql,
            &[
                Value::from(parent_name.as_str()),
                Value::from(meta.name.as_str()),
                Value::from(fieldname),
            ],
        )
        .await?;
        // `self.set(fieldname, children)` -> `extend` -> `append` -> `_init_child`: baris DB menjadi dokumen child
        // (`init_valid_columns`), parent/parenttype/parentfield dari induk, lalu `idx = len(table)` bila `idx` falsy
        // (baris ber-idx 0 di DB dibaca sebagai posisinya; urutan tetap `ORDER BY idx`).
        let mut children = Vec::with_capacity(rows.len());
        for row in rows {
            let mut child = Document::new(child_doctype);
            child.fields = row;
            init_valid_columns(&mut child, child_meta);
            crate::child::adopt(&mut child, parent_value.clone(), &meta.name, fieldname)?;
            crate::child::push_row(&mut children, child);
        }
        doc.children.insert(fieldname.to_owned(), children);
    }
    Ok(Some(Loaded { doc, metas }))
}

/// `frappe.db.get_singles_dict(doctype, for_update=...)` tanpa cast: semua nilai teks atau None.
pub async fn singles_dict(
    ctx: &mut Ctx,
    doctype: &str,
    for_update: bool,
) -> FrappeResult<indexmap::IndexMap<String, Value>> {
    let sql = format!(
        "SELECT `field`, `value` FROM `tabSingles` WHERE `doctype` = ?{}",
        if for_update { " FOR UPDATE" } else { "" }
    );
    let rows = karat_db::sql(&mut ctx.db, &sql, &[Value::from(doctype)]).await?;
    let mut out = indexmap::IndexMap::new();
    for r in rows {
        let Some(Value::Str(field)) = r.get("field") else {
            continue;
        };
        out.insert(
            field.clone(),
            r.get("value").cloned().unwrap_or(Value::Null),
        );
    }
    Ok(out)
}

/// `Document.init_valid_columns`: `docstatus` dan `idx` default 0, valid column yang tidak ada diisi `None`.
pub fn init_valid_columns(doc: &mut Document, meta: &DocMeta) {
    if doc.get("docstatus").is_none_or(Value::is_null) {
        doc.set("docstatus", Value::Int(0));
    }
    if doc.get("idx").is_none_or(Value::is_null) {
        doc.set("idx", Value::Int(0));
    }
    for key in meta.valid_columns() {
        if !doc.fields.contains_key(&key) {
            doc.fields.insert(key, Value::Null);
        }
    }
}

/// `Document._fix_numeric_types`: Check selalu `cint`; Int `cint` dan Float/Currency/Percent `flt` bila tidak
/// None; `docstatus` lewat setter `DocStatus` (`DocStatus(value or 0)`).
pub fn fix_numeric_types(doc: &mut Document, meta: &DocMeta) {
    for df in &meta.fields {
        let Some(fieldname) = df.fieldname() else {
            continue;
        };
        let current = doc.get(fieldname).cloned().unwrap_or(Value::Null);
        let fixed = match df.fieldtype() {
            "Check" => Some(Value::Int(num::cint(&current))),
            "Int" if !current.is_null() => Some(Value::Int(num::cint(&current))),
            "Float" | "Currency" | "Percent" if !current.is_null() => {
                Some(Value::Float(num::flt(&current)))
            }
            _ => None,
        };
        if let Some(v) = fixed {
            doc.set(fieldname, v);
        }
    }
    let docstatus = doc.get("docstatus").cloned().unwrap_or(Value::Null);
    doc.set("docstatus", Value::Int(num::cint(&docstatus)));
}
