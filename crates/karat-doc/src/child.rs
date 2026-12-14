//! Child table (FR-DOC-6, M3-D7): port `model/document.py` (v16.63.1) untuk baris child di memori dan di DB.
//!
//! - Konstruksi: `Document.set`/`update` untuk field Table ([`set_table`]), `extend`, `append`, `_init_child`
//!   ([`init_child`]), `remove`. `idx` klien disimpan apa adanya; baris tanpa `idx` (falsy) mendapat `len(table)`;
//!   hanya `remove` yang menomori ulang (errata E-11). Bentuk yang salah memberi `TypeError`/`ValueError` Python
//!   seperti `value["doctype"] = ...` dan `iter(value)` (naming.md 2.12).
//! - Lifecycle: `set_parent_in_children`, `set_name_in_children`, penamaan child di `Document.set_new_name`
//!   (`set_child_names=True`), `_set_defaults` bagian child (template ber-`__unsaved`), `set_user_and_timestamp` dan
//!   `set_docstatus` bagian child, `db_insert` tiap baris saat insert, dan `update_children`/`update_child_table`
//!   saat update (`DELETE … NOT IN`, lalu UPDATE/INSERT per baris).
//! - DEV-25 (U5): UPDATE baris lama juga memfilter `parent`, `parenttype`, dan `parentfield`, jadi baris milik induk
//!   (atau field Table) lain tidak dipindah ke induk yang disimpan; ia "hilang diam-diam" seperti baris ber-`name`
//!   yang tidak ada di DB (upstream: `UPDATE … WHERE name=%s` saja).
//!
//! Urutan baris mengikuti `get_all_children`: field Table non-computed dalam urutan meta, lalu urutan list.

use crate::{DocState, Metas, db, defaults, naming, pyval};
use indexmap::IndexMap;
use karat_core::pyrepr::PyArg;
use karat_core::{Ctx, DocMeta, Document, ExcType, FrappeError, FrappeResult, Value};
use serde_json::Value as Json;
use std::collections::HashMap;
use std::sync::Arc;

/// `doc.is_new()` untuk baris child: `bool(self.get("__islocal"))`.
pub fn is_new(row: &Document) -> bool {
    row.get("__islocal").is_some_and(pyval::truthy)
}

/// `self._table_fieldnames.get(key)`: DocType child untuk field Table `key` (termasuk computed), atau
/// `AttributeError(key)` (`_init_child`).
fn table_doctype(metas: &Metas, doctype: &str, key: &str) -> FrappeResult<String> {
    let meta = metas.meta_of(doctype)?;
    meta.table_doctypes(true)
        .get(key)
        .filter(|d| !d.is_empty())
        .cloned()
        .ok_or_else(|| FrappeError::new(ExcType::AttributeError, key))
}

/// Error Python `value["doctype"] = doctype` untuk nilai yang bukan dict.
fn item_assignment_error(value: &Value) -> FrappeError {
    if pyval::is_list(value) {
        return FrappeError::new(
            ExcType::TypeError,
            "list indices must be integers or slices, not str",
        );
    }
    FrappeError::new(
        ExcType::TypeError,
        format!(
            "'{}' object does not support item assignment",
            pyval::py_type_name(value)
        ),
    )
}

/// `Document._init_child(value, key)` untuk `value` dict (atau `None` -> `{}` dari `append`): dokumen child baru
/// (`child.__init__(value)` = `init_from_dict`, `init_valid_columns`), lalu `parent`/`parenttype`/`parentfield` dari
/// induk (menimpa nilai klien), `docstatus` None -> 0, dan tanpa `name` -> `__islocal = 1` +
/// `__temporary_name = generate_hash(10)`.
pub fn init_child(
    parent: &Document,
    metas: &Metas,
    parentfield: &str,
    value: Value,
) -> FrappeResult<Document> {
    let child_doctype = table_doctype(metas, &parent.doctype, parentfield)?;
    let data = match value {
        Value::Null => serde_json::Map::new(),
        Value::Json(Json::Object(map)) => map,
        other => return Err(item_assignment_error(&other)),
    };
    let child_meta = metas.meta_of(&child_doctype)?;
    let mut child = Document::new(child_doctype.as_str());
    // `Document.__init__`: `self.name = None` sebelum `update(d)` (key `doctype` ditimpa `value["doctype"]` dan
    // termasuk RESERVED_KEYWORDS, jadi tidak masuk `__dict__`).
    child.set("name", Value::Null);
    for (key, v) in &data {
        if crate::RESERVED_KEYWORDS.contains(&key.as_str()) {
            continue;
        }
        child.fields.insert(key.clone(), pyval::from_json(v));
    }
    crate::load::init_valid_columns(&mut child, child_meta);
    let parent_name = parent.get("name").cloned().unwrap_or(Value::Null);
    adopt(&mut child, parent_name, &parent.doctype, parentfield)?;
    Ok(child)
}

/// Bagian akhir `_init_child` setelah `child.__init__(value)`: `parent = self.name` (nilai apa adanya, int untuk
/// induk autoincrement yang dimuat dari DB), `parenttype`, `parentfield`, `docstatus` None -> 0, dan tanpa `name` ->
/// `__islocal = 1` + `__temporary_name = generate_hash(10)`. Dipakai juga `load_children_from_db` (baris DB lewat
/// `self.set(fieldname, children)` -> `extend` -> `append`).
pub fn adopt(
    child: &mut Document,
    parent_name: Value,
    parenttype: &str,
    parentfield: &str,
) -> FrappeResult<()> {
    child.set("parent", parent_name);
    child.set("parenttype", Value::from(parenttype));
    child.set("parentfield", Value::from(parentfield));
    if child.get("docstatus").is_none_or(Value::is_null) {
        child.set("docstatus", Value::Int(0));
    }
    if !child.get("name").is_some_and(pyval::truthy) {
        child.set("__islocal", Value::Int(1));
        let temp = karat_core::random::generate_hash(10).map_err(FrappeError::internal)?;
        child.set("__temporary_name", Value::Str(temp));
    }
    Ok(())
}

/// Ekor `Document.append` posisi -1: `table.append(d)`, lalu `d.idx = len(table)` bila `idx` falsy
/// (`getattr(d, "idx", False)`). Mengembalikan indeks baris.
pub fn push_row(table: &mut Vec<Document>, row: Document) -> usize {
    table.push(row);
    let len = table.len();
    if let Some(row) = table.last_mut()
        && !row.get("idx").is_some_and(pyval::truthy)
    {
        row.set("idx", Value::Int(i64::try_from(len).unwrap_or(i64::MAX)));
    }
    len - 1
}

/// `Document.append(key, value)` (posisi -1): `_init_child`, tambahkan di akhir, lalu `idx = len(table)` bila
/// `idx` falsy (`getattr(d, "idx", False)`). Mengembalikan indeks baris di tabel.
pub fn append(
    doc: &mut Document,
    metas: &Metas,
    parentfield: &str,
    value: Value,
) -> FrappeResult<usize> {
    let child = init_child(doc, metas, parentfield, value)?;
    let table = doc.children.entry(parentfield.to_owned()).or_default();
    Ok(push_row(table, child))
}

/// `Document.extend(key, value)` untuk list yang sudah diiterasi: `append` setiap elemen, berhenti di error pertama.
pub fn extend(
    doc: &mut Document,
    metas: &Metas,
    parentfield: &str,
    values: Vec<Value>,
) -> FrappeResult<()> {
    for v in values {
        append(doc, metas, parentfield, v)?;
    }
    Ok(())
}

/// `iter(value)` Python untuk nilai field Table dari klien: list -> elemen, str -> karakter, dict -> key.
/// Selain itu `extend` mengubah `TypeError` menjadi `ValueError` tanpa pesan.
fn py_iter(value: Value) -> FrappeResult<Vec<Value>> {
    match value {
        Value::Json(Json::Array(items)) => Ok(items.iter().map(pyval::from_json).collect()),
        Value::Str(s) | Value::Json(Json::String(s)) => {
            Ok(s.chars().map(|c| Value::Str(c.to_string())).collect())
        }
        Value::Json(Json::Object(map)) => Ok(map.keys().map(|k| Value::Str(k.clone())).collect()),
        _ => Err(FrappeError::new(ExcType::ValueError, "")),
    }
}

/// `Document.set(key, value)` / cabang tabel `Document.update(d)` untuk field Table: tabel diganti `[]`, lalu
/// `extend(key, value)` bila `value` truthy (`iter(value)` gagal -> `ValueError`; elemen bukan dict -> `TypeError`).
pub fn set_table(
    doc: &mut Document,
    metas: &Metas,
    parentfield: &str,
    value: Value,
) -> FrappeResult<()> {
    doc.children.insert(parentfield.to_owned(), Vec::new());
    if !pyval::truthy(&value) {
        return Ok(());
    }
    let values = py_iter(value)?;
    extend(doc, metas, parentfield, values)
}

/// `Document.update(d)` (document.py 2373-2400): semua key selain RESERVED_KEYWORDS di-set apa adanya, lalu setiap
/// field Table `_table_fieldnames` (termasuk computed, urut meta) yang ada di `d` lewat [`set_table`]. Dipakai
/// `DocState::from_values` (`Document(**d)`) dan jalur update dokumen yang sudah dimuat (REST v1 `update_doc`, v2
/// `update_doc`: `doc.update(data)` lalu `save()`); `parent` baris baru = `name` dokumen saat itu. `flags.ignore_children`
/// (tabel tidak disentuh) tidak terjangkau dari klien.
pub fn update_values(
    doc: &mut Document,
    metas: &Metas,
    values: IndexMap<String, Value>,
) -> FrappeResult<()> {
    let meta = metas.parent.clone();
    let table_doctypes = meta.table_doctypes(true);
    let mut tables: HashMap<String, Value> = HashMap::new();
    for (key, value) in values {
        if crate::RESERVED_KEYWORDS.contains(&key.as_str()) {
            continue;
        }
        if table_doctypes.contains_key(&key) {
            tables.insert(key, value);
            continue;
        }
        doc.set(key, value);
    }
    for (fieldname, child_doctype) in &table_doctypes {
        let Some(value) = tables.remove(fieldname) else {
            continue;
        };
        let computed = meta
            .get_field(fieldname)
            .is_some_and(|df| df.truthy("is_virtual"));
        let child_virtual = metas.meta_of(child_doctype)?.is_virtual();
        if (computed || child_virtual)
            && crate::virtuals::registry()
                .get_child(&meta.name, fieldname)
                .is_some()
        {
            // Child virtual terdaftar (M5-D12, K-G2-8): baris klien diabaikan. Upstream `set` menaruhnya di
            // `__dict__`, tetapi properti kelas (`computed_ct_prop`) tetap dibaca ulang, `update_child_table` keluar
            // untuk `df.is_virtual`, dan `get_all_children` hanya `_non_computed_table_fieldnames`.
            continue;
        }
        if (computed || child_virtual) && pyval::truthy(&value) {
            // STUB S-DOC-16: baris untuk child table virtual atau field Table computed.
            return Err(FrappeError::not_implemented(format!(
                "baris child table virtual {}.{fieldname}",
                meta.name
            )));
        }
        set_table(doc, metas, fieldname, value)?;
    }
    Ok(())
}

/// `Document.remove(doc)`: buang baris bernama `row_name` dari tabel `parentfield`, lalu nomori ulang `idx` 1..n.
/// `false` bila baris tidak ada (upstream `list.remove` melempar `ValueError`; pemanggil memilih).
pub fn remove(doc: &mut Document, parentfield: &str, row_name: &str) -> bool {
    let Some(table) = doc.children.get_mut(parentfield) else {
        return false;
    };
    let Some(pos) = table.iter().position(|row| {
        row.get("name")
            .is_some_and(|n| !n.is_null() && pyval::cstr(n) == row_name)
    }) else {
        return false;
    };
    table.remove(pos);
    for (i, row) in table.iter_mut().enumerate() {
        row.set("idx", Value::Int(i64::try_from(i + 1).unwrap_or(i64::MAX)));
    }
    true
}

/// Field Table non-computed induk (`_non_computed_table_fieldnames`) beserta meta child-nya, urut meta.
fn table_metas(metas: &Metas) -> FrappeResult<Vec<(String, Arc<DocMeta>)>> {
    metas
        .parent
        .table_doctypes(false)
        .into_iter()
        .filter(|(_, child)| !child.is_empty())
        .map(|(field, child)| Ok((field, metas.meta_of(&child)?.clone())))
        .collect()
}

/// `get_all_children()` yang bisa diubah, urut `_non_computed_table_fieldnames` lalu urutan list.
fn all_children_mut<'a>(
    doc: &'a mut Document,
    fields: &[(String, Arc<DocMeta>)],
) -> Vec<&'a mut Document> {
    let mut out = Vec::new();
    for (fieldname, rows) in &mut doc.children {
        if fields.iter().any(|(f, _)| f == fieldname) {
            out.push((fieldname.clone(), rows));
        }
    }
    // `doc.children` urut sisip; `get_all_children` urut meta.
    let mut ordered = Vec::new();
    for (f, _) in fields {
        if let Some(pos) = out.iter().position(|(name, _)| name == f) {
            let (_, rows) = out.swap_remove(pos);
            ordered.extend(rows.iter_mut());
        }
    }
    ordered
}

/// `Document.set_parent_in_children()`: `parent = self.name`, `parenttype = self.doctype` di semua baris.
pub fn set_parent_in_children(st: &mut DocState) {
    let Ok(fields) = table_metas(&st.metas) else {
        return;
    };
    let name = st.doc.get("name").cloned().unwrap_or(Value::Null);
    let doctype = st.doc.doctype.clone();
    for row in all_children_mut(&mut st.doc, &fields) {
        row.set("parent", name.clone());
        row.set("parenttype", Value::from(doctype.as_str()));
    }
}

/// Meta child untuk satu baris (`row.doctype`).
fn row_meta<'a>(
    fields: &'a [(String, Arc<DocMeta>)],
    row: &Document,
) -> FrappeResult<&'a Arc<DocMeta>> {
    fields
        .iter()
        .map(|(_, m)| m)
        .find(|m| m.name == row.doctype)
        .ok_or_else(|| FrappeError::internal(format!("meta child {} tidak dimuat", row.doctype)))
}

/// `Document.set_name_in_children()` (jalur `_save`): baris tanpa `name` dinamai `naming.set_new_name(d)`.
pub async fn set_name_in_children(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let fields = table_metas(&st.metas)?;
    for row in all_children_mut(&mut st.doc, &fields) {
        if row.get("name").is_some_and(pyval::truthy) {
            continue;
        }
        let meta = row_meta(&fields, row)?.clone();
        naming::set_new_name(ctx, row, &meta).await?;
    }
    Ok(())
}

/// Bagian child `Document.set_new_name(set_child_names=True)` (document.py 970-994, jalur insert): setiap baris
/// dinamai `naming.set_new_name(d)`, jadi nama child kiriman klien ditimpa (autoname selain Prompt/UUID). Tidak
/// dipanggil bila `flags.name_set` (REST v2 ber-`name`) atau cabang Prompt `__newname` (keduanya `return` lebih dulu;
/// baris tanpa nama lalu dinamai [`insert_children`] lewat `db_insert`).
pub async fn set_new_name_in_children(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let fields = table_metas(&st.metas)?;
    for row in all_children_mut(&mut st.doc, &fields) {
        let meta = row_meta(&fields, row)?.clone();
        naming::set_new_name(ctx, row, &meta).await?;
    }
    Ok(())
}

/// `frappe.new_doc(df.options, parent_doc=self, parentfield=df.fieldname, as_dict=True)`: template child
/// (`get_new_doc` = `make_new_doc` + `set_dynamic_default_values`), lalu `parent`/`parenttype`/`parentfield`.
async fn child_template(
    ctx: &mut Ctx,
    child_meta: &Arc<DocMeta>,
    parent: &Document,
    parentfield: &str,
) -> FrappeResult<IndexMap<String, Value>> {
    // M3 S9: default `:DocType` child dibaca dari `parent_doc.get(ref_fieldname)`
    // (`create_new.py:get_default_based_on_another_field`), bukan `frappe.db.get_default`; `parent`, `parenttype`,
    // dan `parentfield` diisi `set_dynamic_default_values`.
    defaults::new_child_template(ctx, child_meta, parent, parentfield).await
}

/// `Document.update_if_missing(d)`: key yang nilainya bukan None dan belum terisi (`self.get(key) is None`).
fn update_if_missing(row: &mut Document, template: &IndexMap<String, Value>) {
    for (key, value) in template {
        // `self.get("doctype")` adalah atribut instance yang selalu terisi.
        if key == "doctype" || value.is_null() {
            continue;
        }
        if row.get(key).is_none_or(Value::is_null) {
            row.set(key.clone(), value.clone());
        }
    }
}

/// Bagian child `Document._set_defaults()`: untuk setiap field Table, baris `is_new()` mendapat
/// `update_if_missing(template child)` (termasuk `__unsaved: 1` dan `owner` user sesi). Berlaku untuk insert dan
/// save (di luar cabang `if self.is_new()` induk). Template dihitung untuk SETIAP field tabel, juga tanpa baris baru,
/// seperti `frappe.new_doc(df.options, parent_doc=self, ...)` upstream: bacaannya (`get_default_based_on_another_field`
/// -> `frappe.db.get_value` dengan nilai field induk dari klien) bisa melempar error sebelum `check_permission`,
/// `check_if_latest`, dan `_validate_links` (temuan review L1d-03/L1e-21).
pub async fn set_children_defaults(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let fields = table_metas(&st.metas)?;
    for (fieldname, child_meta) in &fields {
        let template = child_template(ctx, child_meta, &st.doc, fieldname).await?;
        if let Some(rows) = st.doc.children.get_mut(fieldname) {
            for row in rows.iter_mut().filter(|r| is_new(r)) {
                update_if_missing(row, &template);
            }
        }
    }
    Ok(())
}

/// Bagian child `Document.set_user_and_timestamp()`: `modified`/`modified_by` dari induk; `owner`/`creation` dari
/// induk hanya bila kosong (baris baru mewarisi `creation` induk; nilai klien dipertahankan).
pub fn set_children_user_and_timestamp(st: &mut DocState) {
    let Ok(fields) = table_metas(&st.metas) else {
        return;
    };
    let get = |k: &str| st.doc.get(k).cloned().unwrap_or(Value::Null);
    let (modified, modified_by, owner, creation) = (
        get("modified"),
        get("modified_by"),
        get("owner"),
        get("creation"),
    );
    for row in all_children_mut(&mut st.doc, &fields) {
        row.set("modified", modified.clone());
        row.set("modified_by", modified_by.clone());
        if !row.get("owner").is_some_and(pyval::truthy) {
            row.set("owner", owner.clone());
        }
        if !row.get("creation").is_some_and(pyval::truthy) {
            row.set("creation", creation.clone());
        }
    }
}

/// Bagian child `Document.set_docstatus()`: `docstatus` induk (sudah dinormalkan `DocStatus`) ke semua baris.
pub fn set_children_docstatus(st: &mut DocState, docstatus: Value) {
    let Ok(fields) = table_metas(&st.metas) else {
        return;
    };
    for row in all_children_mut(&mut st.doc, &fields) {
        row.set("docstatus", docstatus.clone());
    }
}

/// Langkah children `Document.insert()` (document.py 738-741): `d.db_insert()` untuk setiap baris
/// (`get_all_children`), kecuali DocType induk virtual. `db_insert` menamai baris yang belum bernama (`if not
/// self.name: set_new_name(self)`; cabang Prompt `__newname` dan REST v2 ber-`name` melewati penamaan child di
/// `set_new_name`).
pub async fn insert_children(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    if st.metas.parent.is_virtual() {
        return Ok(());
    }
    let fields = table_metas(&st.metas)?;
    for row in all_children_mut(&mut st.doc, &fields) {
        let meta = row_meta(&fields, row)?.clone();
        insert_row(ctx, row, &meta).await?;
    }
    Ok(())
}

/// `d.db_insert()` untuk satu baris child ([`db::db_insert`] menamai baris tanpa nama lewat `naming.set_new_name`
/// dan menyetel `__islocal` false; `__unsaved` tetap ada di respons).
async fn insert_row(ctx: &mut Ctx, row: &mut Document, meta: &DocMeta) -> FrappeResult<()> {
    db::db_insert(ctx, row, meta).await
}

/// `Document.update_children()` (document.py 887-894): `update_child_table` untuk setiap field Table non-computed;
/// DocType induk virtual dilewati.
pub async fn update_children(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    if st.metas.parent.is_virtual() {
        return Ok(());
    }
    let fields = table_metas(&st.metas)?;
    let parent_name = pyval::cstr(st.doc.get("name").unwrap_or(&Value::Null));
    let parenttype = st.doc.doctype.clone();
    for (fieldname, child_meta) in &fields {
        let skip_delete =
            st.flags.ignore_children_type.contains(&child_meta.name) || child_meta.is_virtual();
        let rows = st.doc.children.entry(fieldname.clone()).or_default();
        let target = ParentRef {
            name: &parent_name,
            doctype: &parenttype,
            field: fieldname,
        };
        update_child_table(ctx, rows, child_meta, target, skip_delete).await?;
    }
    Ok(())
}

/// Induk satu tabel child: `str(self.name)`, `self.doctype`, `fieldname`.
#[derive(Debug, Clone, Copy)]
pub struct ParentRef<'a> {
    pub name: &'a str,
    pub doctype: &'a str,
    pub field: &'a str,
}

/// `Document.update_child_table(fieldname, df)` (document.py 896-928): hapus baris DB yang tidak ada di list
/// (`existing_row_names` = nama baris yang bukan `is_new()`), lalu `d.db_update()` per baris (`__islocal` atau tanpa
/// nama -> `db_insert`).
async fn update_child_table(
    ctx: &mut Ctx,
    rows: &mut [Document],
    meta: &DocMeta,
    parent: ParentRef<'_>,
    skip_delete: bool,
) -> FrappeResult<()> {
    if !skip_delete {
        let existing: Vec<Value> = rows
            .iter()
            .filter(|r| r.get("name").is_some_and(pyval::truthy) && !is_new(r))
            .filter_map(|r| r.get("name").cloned())
            .collect();
        if let Some(failed) = check_delete_names(&meta.name, parent, &existing)? {
            // Statement teks lebih besar dari `max_allowed_packet`: MariaDB menolak paketnya sebelum mem-parse
            // (1153, koneksi putus), jadi tidak ada `Syntax error in query` (temuan review L1e-41).
            karat_db::check_text_packet(
                ctx.db.conn().await.map_err(karat_db::DbError::from)?,
                failed.packet_len,
            )
            .await?;
            ctx.debug_log.push(failed.log);
            return Err(failed.err);
        }
        let (sql, params) = delete_sql(&meta.name, parent, &existing);
        karat_db::execute(&mut ctx.db, &sql, &params).await?;
    }
    for row in rows.iter_mut() {
        if is_new(row) || !row.get("name").is_some_and(pyval::truthy) {
            insert_row(ctx, row, meta).await?;
        } else {
            update_row(ctx, row, meta, parent).await?;
        }
    }
    Ok(())
}

/// `DELETE FROM tab<child> WHERE parent=%s AND parenttype=%s AND parentfield=%s [AND name NOT IN (...)]` (query
/// builder upstream). Nama lama diikat apa adanya (nama int dibandingkan numerik oleh MariaDB, seperti pypika).
pub fn delete_sql(
    child_doctype: &str,
    parent: ParentRef<'_>,
    existing: &[Value],
) -> (String, Vec<Value>) {
    let mut sql = format!(
        "DELETE FROM {} WHERE `parent` = ? AND `parenttype` = ? AND `parentfield` = ?",
        karat_db::quote_ident(&karat_db::table_name(child_doctype))
    );
    let mut params = vec![
        Value::from(parent.name),
        Value::from(parent.doctype),
        Value::from(parent.field),
    ];
    if !existing.is_empty() {
        let marks = vec!["?"; existing.len()].join(", ");
        sql.push_str(&format!(" AND `name` NOT IN ({marks})"));
        params.extend(existing.iter().map(db_param_lossy));
    }
    (sql, params)
}

/// Nilai bind untuk nama baris di `NOT IN`, sama dengan `db.rs:to_sea` (MySQLdb): `bool` -> 0/1, tanggal -> teks.
/// Nama list/dict sudah ditolak [`check_delete_names`]; teks `cstr` di sini hanya jaring pengaman.
fn db_param_lossy(v: &Value) -> Value {
    match v {
        Value::Json(Json::Bool(b)) => Value::Int(i64::from(*b)),
        Value::Json(Json::String(s)) => Value::Str(s.clone()),
        Value::Json(Json::Null) => Value::Null,
        // u64 tetap angka JSON (`karat_db::bind_value`: BIGINT UNSIGNED, temuan review L1e-01).
        Value::Json(Json::Number(n)) => match (n.as_i64(), n.is_u64()) {
            (Some(i), _) => Value::Int(i),
            (None, true) => v.clone(),
            (None, false) => n.as_f64().map_or(Value::Null, Value::Float),
        },
        Value::Json(_) => Value::Str(pyval::cstr(v)),
        Value::Date(_) | Value::Datetime(_) | Value::Time(_) => Value::Str(pyval::cstr(v)),
        other => other.clone(),
    }
}

/// Satu nilai di `tbl.name.notin(existing_row_names)` pypika (`terms.py:Term.wrap_constant`, Frappe
/// `query_builder/terms.py:ParameterizedValueWrapper`): str menjadi parameter `%(paramN)s`, int/float `str()`,
/// bool `true`/`false`, None `NullValue` `null`, list `Array` `[a,b]` tanpa spasi, dict `str(dict)` apa adanya
/// (`ValueWrapper.get_formatted_value`). `err_at` = posisi di `tpl` token error parser MariaDB pertama: `[` (tidak
/// dikenal lexer) atau karakter setelah `{` (escape ODBC `{ident expr}` menolak string/`}`).
fn push_pypika(
    v: &PyArg,
    tpl: &mut String,
    params: &mut Vec<(String, String)>,
    err_at: &mut Option<usize>,
) {
    match v {
        PyArg::Str(s) => {
            let key = format!("param{}", params.len() + 1);
            tpl.push_str(&format!("%({key})s"));
            params.push((key, s.clone()));
        }
        PyArg::None => tpl.push_str("null"),
        PyArg::Bool(b) => tpl.push_str(if *b { "true" } else { "false" }),
        PyArg::Int(i) => tpl.push_str(&i.to_string()),
        PyArg::Float(f) => tpl.push_str(&karat_core::pyrepr::py_float_repr(*f)),
        PyArg::List(items) | PyArg::Tuple(items) => {
            err_at.get_or_insert(tpl.len());
            tpl.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    tpl.push(',');
                }
                push_pypika(item, tpl, params, err_at);
            }
            tpl.push(']');
        }
        PyArg::Dict(_) | PyArg::Exc { .. } => {
            err_at.get_or_insert(tpl.len() + 1);
            tpl.push_str(&karat_core::pyrepr::py_repr(v));
        }
    }
}

/// Nama baris list/dict di `existing_row_names` (`update_child_table`): pypika merender list sebagai `[...]` dan dict
/// sebagai `str(dict)` di dalam `NOT IN (...)`. mysqlclient lalu menjalankan `query % params` (`%` di teks dict ikut
/// ditafsirkan: `not enough arguments for format string`, `KeyError`, dst., lihat [`db::mogrify_named`]); bila lolos,
/// MariaDB menolak query DELETE (1064 `ProgrammingError`, baris 1) dan `Database.sql` mencatat `Syntax error in
/// query:\n<query pypika> <repr dict parameter>`. Teks hanya dibangun untuk pesan; statement Karat tidak dikirim
/// (FR-DB-4).
fn check_delete_names(
    child_doctype: &str,
    parent: ParentRef<'_>,
    existing: &[Value],
) -> FrappeResult<Option<DeleteSyntax>> {
    if !existing
        .iter()
        .any(|v| matches!(v, Value::Json(Json::Array(_) | Json::Object(_))))
    {
        return Ok(None);
    }
    let mut tpl = format!(
        "DELETE FROM `tab{child_doctype}` WHERE `parent`=%(param1)s AND `parenttype`=%(param2)s AND `parentfield`=%(param3)s AND `name` NOT IN ("
    );
    let mut params: Vec<(String, String)> = [parent.name, parent.doctype, parent.field]
        .iter()
        .enumerate()
        .map(|(i, v)| (format!("param{}", i + 1), (*v).to_owned()))
        .collect();
    let mut err_at = None;
    for (i, v) in existing.iter().enumerate() {
        if i > 0 {
            tpl.push(',');
        }
        push_pypika(&db::py_arg(v), &mut tpl, &mut params, &mut err_at);
    }
    tpl.push(')');
    let Some(mark) = err_at else {
        return Ok(None);
    };
    let literals: Vec<(String, Vec<u8>)> = params
        .iter()
        .map(|(k, v)| {
            let mut lit = String::new();
            db::push_string_literal(&mut lit, v);
            (k.clone(), lit.into_bytes())
        })
        .collect();
    let m = db::mogrify_named(&tpl, &literals, mark)?;
    let values = PyArg::Dict(
        params
            .into_iter()
            .map(|(k, v)| (PyArg::Str(k), PyArg::Str(v)))
            .collect(),
    );
    Ok(Some(DeleteSyntax {
        err: db::parse_error(&m.text, m.mark.unwrap_or(m.text.len())),
        log: db::syntax_error_log(&tpl, &karat_core::pyrepr::py_repr(&values)),
        packet_len: m.len.saturating_add(1),
    }))
}

/// Query DELETE `update_child_table` yang ditolak parser MariaDB (dibentuk dari teks, tidak dikirim).
struct DeleteSyntax {
    /// 1064 `ProgrammingError`.
    err: FrappeError,
    /// `Syntax error in query:\n...` (`Database.sql`).
    log: String,
    /// Paket `COM_QUERY` statement teks mysqlclient (1 + panjang `query % args`).
    packet_len: u64,
}

/// `d.db_update()` baris lama dengan varian DEV-25: `UPDATE tab<child> SET <semua valid column kecuali name>
/// WHERE name=%s AND parent=%s AND parenttype=%s AND parentfield=%s` lewat [`db::db_update_filtered`] (tahap S7,
/// M3-D9; dipasang Gerbang 2). Baris yang tidak cocok (nama tidak ada, atau milik induk/field lain) tidak berubah
/// dan bukan error (upstream juga tidak memeriksa `rowcount`). Error tulis baris yang cocok (1406 "Value Too
/// Long", 1062 `UniqueValidationError`) dibentuk di satu query, sama dengan `db_update` induk.
async fn update_row(
    ctx: &mut Ctx,
    row: &Document,
    meta: &DocMeta,
    parent: ParentRef<'_>,
) -> FrappeResult<()> {
    db::db_update_filtered(ctx, row, meta, &parent_filter(parent)).await
}

/// Filter `WHERE` tambahan DEV-25 untuk UPDATE baris child: `parent`, `parenttype`, `parentfield` (urutan SQL).
fn parent_filter(parent: ParentRef<'_>) -> [(&'static str, Value); 3] {
    [
        ("parent", Value::from(parent.name)),
        ("parenttype", Value::from(parent.doctype)),
        ("parentfield", Value::from(parent.field)),
    ]
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use karat_core::MetaRow;
    use serde_json::json;

    fn df(parent: &str, fieldname: &str, fieldtype: &str, options: Option<&str>) -> MetaRow {
        let mut v = IndexMap::new();
        v.insert("fieldname".into(), Value::from(fieldname));
        v.insert("fieldtype".into(), Value::from(fieldtype));
        v.insert("label".into(), Value::from(fieldname));
        v.insert("parent".into(), Value::from(parent));
        if let Some(o) = options {
            v.insert("options".into(), Value::from(o));
        }
        MetaRow::new("DocField", v)
    }

    /// KT Ref Doc + KT Ref Doc Item (fixture v3).
    pub(crate) fn ref_doc_metas() -> Metas {
        let mut parent = DocMeta::new("KT Ref Doc");
        parent
            .attrs
            .insert("name".into(), Value::from("KT Ref Doc"));
        parent.attrs.insert("autoname".into(), Value::from("hash"));
        parent.fields = vec![
            df("KT Ref Doc", "title", "Data", None),
            df("KT Ref Doc", "items", "Table", Some("KT Ref Doc Item")),
        ];
        let mut child = DocMeta::new("KT Ref Doc Item");
        child
            .attrs
            .insert("name".into(), Value::from("KT Ref Doc Item"));
        child.attrs.insert("autoname".into(), Value::from("hash"));
        child.attrs.insert("istable".into(), Value::Int(1));
        child.fields = vec![
            df("KT Ref Doc Item", "sub", "Link", Some("KT Submittable")),
            df("KT Ref Doc Item", "note", "Data", None),
        ];
        let parent = Arc::new(parent);
        let child = Arc::new(child);
        let mut by_name = std::collections::HashMap::new();
        by_name.insert(parent.name.clone(), parent.clone());
        by_name.insert(child.name.clone(), child);
        Metas { parent, by_name }
    }

    fn parent_doc() -> Document {
        let mut d = Document::new("KT Ref Doc");
        d.set("name", Value::from("p1"));
        d
    }

    fn err_of(r: FrappeResult<usize>) -> (ExcType, String) {
        let e = r.expect_err("harus error");
        (e.exc, e.exception_line())
    }

    #[test]
    fn append_idx_falsy_jadi_panjang_tabel() {
        let metas = ref_doc_metas();
        let mut d = parent_doc();
        for v in [
            json!({"note": "a"}),
            json!({"note": "b", "idx": 7}),
            json!({"note": "c"}),
            json!({"note": "d", "idx": "0"}),
            json!({"note": "e", "idx": 0}),
        ] {
            append(&mut d, &metas, "items", pyval::from_json(&v)).unwrap();
        }
        append(&mut d, &metas, "items", Value::Null).unwrap();
        let idx: Vec<Value> = d.children["items"]
            .iter()
            .map(|r| r.get("idx").cloned().unwrap())
            .collect();
        assert_eq!(
            idx,
            vec![
                Value::Int(1),
                Value::Int(7),
                Value::Int(3),
                Value::from("0"),
                Value::Int(5),
                Value::Int(6)
            ],
            "idx klien dipertahankan, tidak dinomori ulang (E-11)"
        );
    }

    #[test]
    fn init_child_menimpa_parent_dan_menandai_baris_baru() {
        let metas = ref_doc_metas();
        let d = parent_doc();
        let v = pyval::from_json(&json!({
            "note": "c", "name": "klien", "parentfield": "bogus", "doctype": "Bogus",
            "parent": "zzz", "parenttype": "Zzz", "foo": "bar", "docstatus": 1
        }));
        let row = init_child(&d, &metas, "items", v).unwrap();
        assert_eq!(row.doctype, "KT Ref Doc Item");
        assert_eq!(row.get("parent"), Some(&Value::from("p1")));
        assert_eq!(row.get("parenttype"), Some(&Value::from("KT Ref Doc")));
        assert_eq!(row.get("parentfield"), Some(&Value::from("items")));
        assert_eq!(row.get("foo"), Some(&Value::from("bar")));
        assert_eq!(row.get("docstatus"), Some(&Value::Int(1)));
        assert!(!is_new(&row), "baris ber-name bukan baris baru");
        assert!(row.get("doctype").is_none());
        let baru = init_child(&d, &metas, "items", Value::Null).unwrap();
        assert!(is_new(&baru));
        assert_eq!(
            baru.get("__temporary_name")
                .and_then(|v| pyval::as_str(v).map(str::len)),
            Some(10)
        );
        assert_eq!(baru.get("note"), Some(&Value::Null), "init_valid_columns");
        assert_eq!(baru.get("idx"), Some(&Value::Int(0)));
    }

    #[test]
    fn bentuk_salah_seperti_python() {
        let metas = ref_doc_metas();
        let mut d = parent_doc();
        let cases = [
            (
                json!("abc"),
                "TypeError: 'str' object does not support item assignment",
            ),
            (
                json!({"x": 1}),
                "TypeError: 'str' object does not support item assignment",
            ),
            (json!(5), "ValueError"),
            (json!(true), "ValueError"),
            (json!(1.5), "ValueError"),
            (
                json!([5]),
                "TypeError: 'int' object does not support item assignment",
            ),
            (
                json!([[1]]),
                "TypeError: list indices must be integers or slices, not str",
            ),
            (
                json!(["s"]),
                "TypeError: 'str' object does not support item assignment",
            ),
            (
                json!([true]),
                "TypeError: 'bool' object does not support item assignment",
            ),
            (
                json!([1.5]),
                "TypeError: 'float' object does not support item assignment",
            ),
        ];
        for (v, want) in cases {
            let e = set_table(&mut d, &metas, "items", pyval::from_json(&v)).unwrap_err();
            assert_eq!(e.exception_line(), want, "{v}");
            assert_eq!(e.http_status_code(), 500);
        }
        for v in [
            json!(0),
            json!(""),
            json!({}),
            json!(null),
            json!(false),
            json!([]),
        ] {
            set_table(&mut d, &metas, "items", pyval::from_json(&v)).unwrap();
            assert!(d.children["items"].is_empty(), "{v}");
        }
        let (exc, line) = err_of(append(&mut d, &metas, "nope", Value::Null));
        assert_eq!(exc, ExcType::AttributeError);
        assert_eq!(line, "AttributeError: nope");
    }

    #[test]
    fn update_values_seperti_document_update() {
        let metas = ref_doc_metas();
        let mut d = parent_doc();
        append(&mut d, &metas, "items", Value::Null).unwrap();
        let mut values = IndexMap::new();
        values.insert(
            "items".to_owned(),
            pyval::from_json(&json!([{"note": "x"}, {"note": "y", "idx": 9}])),
        );
        values.insert("name".to_owned(), Value::from("p2"));
        values.insert("flags".to_owned(), pyval::from_json(&json!({"a": 1})));
        values.insert("title".to_owned(), Value::from("t"));
        update_values(&mut d, &metas, values).unwrap();
        assert_eq!(d.get("title"), Some(&Value::from("t")));
        assert!(d.get("flags").is_none(), "RESERVED_KEYWORDS");
        let rows = &d.children["items"];
        assert_eq!(rows.len(), 2, "tabel diganti");
        assert_eq!(
            rows[0].get("parent"),
            Some(&Value::from("p2")),
            "name diset sebelum tabel"
        );
        assert_eq!(rows[1].get("idx"), Some(&Value::Int(9)));
        let mut values = IndexMap::new();
        values.insert("title".to_owned(), Value::from("u"));
        update_values(&mut d, &metas, values).unwrap();
        assert_eq!(d.children["items"].len(), 2, "tanpa key items tabel tetap");
    }

    #[test]
    fn remove_menomori_ulang() {
        let metas = ref_doc_metas();
        let mut d = parent_doc();
        for (n, idx) in [("a", 1), ("b", 5), ("c", 9)] {
            let v = pyval::from_json(&json!({"name": n, "idx": idx}));
            append(&mut d, &metas, "items", v).unwrap();
        }
        assert!(remove(&mut d, "items", "b"));
        assert!(!remove(&mut d, "items", "zzz"));
        let got: Vec<(String, Value)> = d.children["items"]
            .iter()
            .map(|r| {
                (
                    pyval::cstr(r.get("name").unwrap()),
                    r.get("idx").cloned().unwrap(),
                )
            })
            .collect();
        assert_eq!(
            got,
            vec![("a".into(), Value::Int(1)), ("c".into(), Value::Int(2))]
        );
    }

    #[test]
    fn timestamp_docstatus_dan_parent_ke_child() {
        let metas = ref_doc_metas();
        let mut doc = parent_doc();
        for v in [
            json!({"note": "a"}),
            json!({"note": "b", "owner": "someone@x", "creation": "2020-01-01 00:00:00"}),
        ] {
            append(&mut doc, &metas, "items", pyval::from_json(&v)).unwrap();
        }
        let mut st = DocState::from_loaded(doc, metas);
        st.doc.set("name", Value::from("final"));
        st.doc.set("owner", Value::from("Administrator"));
        st.doc
            .set("creation", Value::from("2026-12-08 10:00:00.000001"));
        st.doc
            .set("modified", Value::from("2026-12-08 11:00:00.000002"));
        st.doc.set("modified_by", Value::from("u@x"));
        set_parent_in_children(&mut st);
        set_children_user_and_timestamp(&mut st);
        set_children_docstatus(&mut st, Value::Int(1));
        let rows = &st.doc.children["items"];
        assert_eq!(rows[0].get("parent"), Some(&Value::from("final")));
        assert_eq!(rows[0].get("owner"), Some(&Value::from("Administrator")));
        assert_eq!(
            rows[0].get("creation"),
            Some(&Value::from("2026-12-08 10:00:00.000001"))
        );
        assert_eq!(rows[1].get("owner"), Some(&Value::from("someone@x")));
        assert_eq!(
            rows[1].get("creation"),
            Some(&Value::from("2020-01-01 00:00:00"))
        );
        for r in rows {
            assert_eq!(r.get("modified_by"), Some(&Value::from("u@x")));
            assert_eq!(r.get("docstatus"), Some(&Value::Int(1)));
        }
    }

    #[test]
    fn update_if_missing_hanya_yang_kosong() {
        let mut row = Document::new("KT Ref Doc Item");
        row.set("note", Value::from("ada"));
        row.set("sub", Value::Null);
        let mut t = IndexMap::new();
        t.insert("doctype".into(), Value::from("KT Ref Doc Item"));
        t.insert("note".into(), Value::from("template"));
        t.insert("sub".into(), Value::from("KTS-1"));
        t.insert("name".into(), Value::Null);
        t.insert("__unsaved".into(), Value::Int(1));
        update_if_missing(&mut row, &t);
        assert_eq!(row.get("note"), Some(&Value::from("ada")));
        assert_eq!(row.get("sub"), Some(&Value::from("KTS-1")));
        assert_eq!(row.get("__unsaved"), Some(&Value::Int(1)));
        assert!(row.get("name").is_none());
        assert!(row.get("doctype").is_none());
    }

    #[test]
    fn sql_delete_dan_update_dev25() {
        let p = ParentRef {
            name: "p1",
            doctype: "KT Ref Doc",
            field: "items",
        };
        let (sql, params) = delete_sql("KT Ref Doc Item", p, &[]);
        assert_eq!(
            sql,
            "DELETE FROM `tabKT Ref Doc Item` WHERE `parent` = ? AND `parenttype` = ? AND `parentfield` = ?"
        );
        assert_eq!(params.len(), 3);
        let (sql, params) = delete_sql(
            "KT Ref Doc Item",
            p,
            &[Value::from("a"), Value::Int(5), Value::Json(json!(true))],
        );
        assert!(sql.ends_with(" AND `name` NOT IN (?, ?, ?)"), "{sql}");
        assert_eq!(params[4], Value::Int(5), "nama int tetap int");
        assert_eq!(params[5], Value::Int(1));

        let metas = ref_doc_metas();
        let mut d = parent_doc();
        let v = pyval::from_json(&json!({"name": 7, "note": "x", "idx": 2}));
        append(&mut d, &metas, "items", v).unwrap();
        let row = &d.children["items"][0];
        let meta = metas.meta_of("KT Ref Doc Item").unwrap();
        let (sql, params) = db::update_sql(row, meta, &parent_filter(p), &mut Vec::new()).unwrap();
        assert_eq!(
            sql,
            "UPDATE `tabKT Ref Doc Item` SET `owner` = ?, `creation` = ?, `modified` = ?, `modified_by` = ?, `docstatus` = ?, `idx` = ?, `sub` = ?, `note` = ?, `parent` = ?, `parentfield` = ?, `parenttype` = ? WHERE `name` = ? AND `parent` = ? AND `parenttype` = ? AND `parentfield` = ?"
        );
        let n = params.len();
        assert_eq!(params[n - 4], Value::from("7"), "cstr(name)");
        assert_eq!(params[n - 3], Value::from("p1"));
        assert_eq!(params[n - 1], Value::from("items"));
    }

    /// `update_child_table` dengan nama baris list/dict (oracle savedocs KT Ref Doc `research-s17-c6/c7`, K13).
    fn delete_names(existing: Json, log: &mut Vec<String>) -> FrappeResult<()> {
        let Json::Array(items) = existing else {
            panic!("existing harus list")
        };
        let existing: Vec<Value> = items
            .into_iter()
            .map(|v| match v {
                Json::String(s) => Value::Str(s),
                v => Value::Json(v),
            })
            .collect();
        let parent = ParentRef {
            name: "d1q5cq0obd",
            doctype: "KT Ref Doc",
            field: "items",
        };
        match check_delete_names("KT Ref Doc Item", parent, &existing)? {
            None => Ok(()),
            Some(failed) => {
                log.push(failed.log);
                Err(failed.err)
            }
        }
    }

    const DELETE_TPL: &str = "Syntax error in query:\nDELETE FROM `tabKT Ref Doc Item` WHERE `parent`=%(param1)s AND `parenttype`=%(param2)s AND `parentfield`=%(param3)s AND `name` NOT IN (";

    fn parse_message(near: &str) -> String {
        db::mysqldb_error(
            1064,
            &format!(
                "You have an error in your SQL syntax; check the manual that corresponds to your MariaDB server version for the right syntax to use near '{near}' at line 1"
            ),
        )
        .message
    }

    #[test]
    fn nama_baris_list_dict_di_delete() {
        // Tanpa list/dict: tidak ada pemeriksaan (nama int/bool dibandingkan MariaDB seperti biasa).
        let mut log = Vec::new();
        delete_names(json!(["a", 5, true]), &mut log).unwrap();
        assert!(log.is_empty());

        let e = delete_names(json!([[null], "d1qftrs50c"]), &mut log).unwrap_err();
        assert_eq!(e.exc, ExcType::ProgrammingError);
        assert_eq!(e.message, parse_message("[null],'d1qftrs50c')"));
        assert_eq!(
            log,
            [format!(
                "{DELETE_TPL}[null],%(param4)s) {{'param1': 'd1q5cq0obd', 'param2': 'KT Ref Doc', 'param3': 'items', 'param4': 'd1qftrs50c'}}"
            )]
        );

        let mut log = Vec::new();
        let e = delete_names(json!([[true, 1.5, "x'y"], "b"]), &mut log).unwrap_err();
        assert_eq!(e.message, parse_message("[true,1.5,'x\\'y'],'b')"));
        assert_eq!(
            log,
            [format!(
                "{DELETE_TPL}[true,1.5,%(param4)s],%(param5)s) {{'param1': 'd1q5cq0obd', 'param2': 'KT Ref Doc', 'param3': 'items', 'param4': \"x'y\", 'param5': 'b'}}"
            )]
        );

        // dict: token error setelah `{`.
        let e = delete_names(json!([{"a": "n0"}, "d1qftrs50c"]), &mut Vec::new()).unwrap_err();
        assert_eq!(e.message, parse_message("'a': 'n0'},'d1qftrs50c')"));
        // `%` di teks dict ikut ditafsirkan `query % params` mysqlclient.
        let mut log = Vec::new();
        let e = delete_names(json!([{"a": "5%%x"}, "d1qftrs50c"]), &mut log).unwrap_err();
        assert_eq!(e.message, parse_message("'a': '5%x'},'d1qftrs50c')"));
        assert_eq!(
            log,
            [format!(
                "{DELETE_TPL}{{'a': '5%%x'}},%(param4)s) {{'param1': 'd1q5cq0obd', 'param2': 'KT Ref Doc', 'param3': 'items', 'param4': 'd1qftrs50c'}}"
            )]
        );
        let e =
            delete_names(json!([{"a": "%(param1)s"}, "d1qftrs50c"]), &mut Vec::new()).unwrap_err();
        assert_eq!(
            e.message,
            parse_message("'a': ''d1q5cq0obd''},'d1qftrs50c')")
        );
        let e =
            delete_names(json!([{"a": "%(param1)r"}, "d1qftrs50c"]), &mut Vec::new()).unwrap_err();
        assert_eq!(
            e.message,
            parse_message("'a': 'b\"'d1q5cq0obd'\"'},'d1qftrs50c')")
        );

        // Error format: tanpa log `Syntax error in query`.
        let mut log = Vec::new();
        for (name, want) in [
            (
                json!({"a": "50%"}),
                "MySQLdb.ProgrammingError: not enough arguments for format string",
            ),
            (
                json!({"%s": 1}),
                "MySQLdb.ProgrammingError: not enough arguments for format string",
            ),
            (json!({"a": "%(zz)s"}), "KeyError: b'zz'"),
            (
                json!({"a": "%(param1)d"}),
                "MySQLdb.ProgrammingError: %d format: a real number is required, not bytes",
            ),
            (
                json!({"a": "%(param1"}),
                "KeyError: b\"param1'},%(param4)s\"",
            ),
        ] {
            let e = delete_names(json!([name, "d1qftrs50c"]), &mut log).unwrap_err();
            assert_eq!(e.exception_line(), want);
        }
        assert!(log.is_empty());
    }
}
