//! Memuat dokumen dari DB: port `model/document.py:Document.load_from_db`, `load_children_from_db`,
//! `_load_child_table_from_db`, `init_valid_columns`, dan `_fix_numeric_types` (Single).
//!
//! Child (tahap S8, M3-D7): setiap field Table (termasuk computed) dimuat `SELECT * ... WHERE parent AND parenttype AND
//! parentfield ORDER BY idx ASC` dengan `FOR UPDATE` bila induk dimuat `for_update`, lalu lewat aturan `append`
//! ([`crate::child::adopt`], [`crate::child::push_row`]).

use crate::{Metas, defaults, num, pyval};
use karat_core::{Ctx, DocMeta, Document, FrappeError, FrappeResult, Value};
use serde_json::Value as Json;
use std::sync::Arc;

/// Dokumen beserta meta yang dibutuhkan untuk menserialisasinya.
#[derive(Debug, Clone)]
pub struct Loaded {
    pub doc: Document,
    pub metas: Metas,
    /// Child table/field virtual tanpa penyedia terdaftar yang ditemui saat memuat dengan
    /// [`LoadOpts::defer_virtual_stub`]: pemanggil (mis. `getdoc`, yang memeriksa izin lebih dulu, M5-D12) menjawab
    /// D-4 dengan galat ini sebelum dokumen dipakai. `None` bila semua child/field virtual terdaftar.
    pub virtual_stub: Option<FrappeError>,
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
/// `frappe.db.get_value(doctype, filters=name, fieldname="*")` ([`fast_path_key`]).
pub async fn get_doc_by(
    ctx: &mut Ctx,
    doctype: &str,
    name: &Value,
    for_update: bool,
) -> FrappeResult<Option<Loaded>> {
    get_doc_by_opts(
        ctx,
        doctype,
        name,
        LoadOpts {
            for_update,
            defer_virtual_stub: false,
        },
    )
    .await
}

/// Opsi [`get_doc_by_opts`].
#[derive(Debug, Clone, Copy, Default)]
pub struct LoadOpts {
    /// `for_update` (`frappe.get_doc(..., for_update=True)`).
    pub for_update: bool,
    /// Child/field virtual tanpa penyedia tidak langsung D-4, tetapi dicatat di [`Loaded::virtual_stub`] (M5-D12:
    /// `getdoc` memeriksa izin sebelum D-4 child virtual, 403 seperti oracle).
    pub defer_virtual_stub: bool,
}

/// [`get_doc_by`] dengan [`LoadOpts`]. Child table virtual (`df.is_virtual` atau DocType child `is_virtual`) yang
/// punya penyedia di [`crate::virtuals::registry`] dihitung sesudah field induk dimuat dan dibungkus seperti baris DB
/// (`_init_child`, `append`); field virtual (bukan Table) terdaftar diisi nilainya. Child virtual tanpa penyedia:
/// D-4 (S-DOC-12), langsung atau lewat [`Loaded::virtual_stub`].
pub async fn get_doc_by_opts(
    ctx: &mut Ctx,
    doctype: &str,
    name: &Value,
    opts: LoadOpts,
) -> FrappeResult<Option<Loaded>> {
    let for_update = opts.for_update;
    let mut virtual_stub: Option<FrappeError> = None;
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
        // `Document.__init__` memasang `self.name = args[1]` (nama yang diminta) sebelum `load_from_db`, dan
        // `init_from_dict(single_doc)` hanya menimpa key yang ada: tabSingles tanpa baris `name` (Single yang hanya
        // pernah ditulis `frappe.db.set_single_value`) tetap bernama seperti yang diminta, bukan None, sehingga
        // child dimuat dengan `parent` itu dan `save` tidak jatuh ke `insert` (temuan review L1e-02).
        if !values.contains_key("name") {
            let mut with_name = indexmap::IndexMap::with_capacity(values.len() + 1);
            with_name.insert("name".to_owned(), name.clone());
            with_name.extend(values);
            values = with_name;
        }
        doc.fields = values;
        init_valid_columns(&mut doc, &meta);
        fix_numeric_types(&mut doc, &meta)?;
    } else {
        let key = fast_path_key(name)?;
        let sql = format!(
            "SELECT * FROM {} WHERE `name` = ?{}",
            karat_db::quote_ident(&karat_db::table_name(&meta.name)),
            if for_update { " FOR UPDATE" } else { "" }
        );
        let rows = match key {
            Some(key) => karat_db::sql(&mut ctx.db, &sql, std::slice::from_ref(&key)).await?,
            None => Vec::new(),
        };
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
            let Some(provider) = crate::virtuals::registry().get_child(&meta.name, fieldname)
            else {
                // STUB S-DOC-12: child table virtual tanpa penyedia (properti controller atau ekspresi `options`).
                let e = FrappeError::not_implemented(format!(
                    "child table virtual {doctype}.{fieldname}"
                ));
                if !opts.defer_virtual_stub {
                    return Err(e);
                }
                virtual_stub.get_or_insert(e);
                continue;
            };
            let rows = provider(ctx, &doc).await?;
            let mut children = Vec::with_capacity(rows.len());
            for mut child in rows {
                child.doctype = child_doctype.to_owned();
                init_valid_columns(&mut child, child_meta);
                crate::child::adopt(&mut child, parent_value.clone(), &meta.name, fieldname)?;
                crate::child::push_row(&mut children, child);
            }
            doc.children.insert(fieldname.to_owned(), children);
            continue;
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
    // Field virtual bukan Table terdaftar (S11 `Scheduled Job Type.next_execution`): nilai properti dihitung sekarang.
    for df in &meta.fields {
        let Some(fieldname) = df.fieldname() else {
            continue;
        };
        if !df.truthy("is_virtual") || karat_core::meta::is_table_fieldtype(df.fieldtype()) {
            continue;
        }
        if let Some(provider) = crate::virtuals::registry().get_field(&meta.name, fieldname) {
            let value = provider(ctx, &doc).await?;
            doc.set(fieldname, value);
        }
    }
    Ok(Some(Loaded {
        doc,
        metas,
        virtual_stub,
    }))
}

/// Dispatch tipe `Document.load_from_db` (`model/document.py`) untuk DocType bukan Single, temuan review L1a-01:
///
/// - `isinstance(name, str | int)`: jalur cepat SQL; `bool` subkelas `int` dan MySQLdb mengikatnya 1/0, int di atas
///   i64 (angka JSON u64) diikat apa adanya (`karat_db::bind_value`: BIGINT UNSIGNED);
/// - selain itu `frappe.db.get_value(doctype, filters=name, fieldname="*")` (`database/database.py:get_values`):
///   `None` -> `None` tanpa query (`Ok(None)`); float, tanggal/waktu -> `database/query.py:Engine.apply_filters`
///   `ValueError: Unsupported filters type: <type>` sebelum query; dict/list dipakai sebagai filter lalu dokumen
///   lanjut dengan `name` bukan teks (oracle: `TypeError` mysqlclient di `db_update` untuk dict, `ValidationError`
///   "Value for Document Name cannot be a list" untuk list): D-4.
///
/// `Ok(Some(nilai))` = nilai yang diikat ke `WHERE name = ?`.
fn fast_path_key(name: &Value) -> FrappeResult<Option<Value>> {
    let unsupported = |tp: &str| {
        FrappeError::new(
            karat_core::ExcType::ValueError,
            format!("Unsupported filters type: {tp}"),
        )
    };
    Ok(Some(match name {
        Value::Str(_) | Value::Int(_) => name.clone(),
        Value::Json(Json::String(s)) => Value::Str(s.clone()),
        Value::Json(Json::Bool(b)) => Value::Int(i64::from(*b)),
        Value::Json(Json::Number(n)) if !n.is_f64() => name.clone(),
        Value::Null | Value::Json(Json::Null) => return Ok(None),
        Value::Float(_) | Value::Json(Json::Number(_)) => return Err(unsupported("float")),
        Value::Date(_) => return Err(unsupported("date")),
        Value::Datetime(_) => return Err(unsupported("datetime")),
        Value::Time(_) => return Err(unsupported("timedelta")),
        Value::Json(Json::Object(_) | Json::Array(_)) => {
            // STUB S-DOC-12: `frappe.get_doc(doctype, <dict/list>)` (filter `get_value`) lalu dokumen dengan `name`
            // dict/list (`load_doc_before_save` dari dict klien).
            return Err(FrappeError::not_implemented(format!(
                "memuat dokumen dengan nama bertipe {}",
                crate::pyval::py_type_name(name)
            )));
        }
    }))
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
/// None; `docstatus` lewat setter `DocStatus` (`DocStatus(value or 0)`). `cint` Int/Check di luar i64 D-4 S-DOC-20
/// lewat [`num::cint_checked`] (VW-4, K-M5-86; upstream menyimpan `int` besar di dokumen), bukan nilai jenuh.
pub fn fix_numeric_types(doc: &mut Document, meta: &DocMeta) -> FrappeResult<()> {
    for df in &meta.fields {
        let Some(fieldname) = df.fieldname() else {
            continue;
        };
        let current = doc.get(fieldname).cloned().unwrap_or(Value::Null);
        let fixed = match df.fieldtype() {
            "Check" => Some(Value::Int(num::cint_checked(&current)?)),
            "Int" if !current.is_null() => Some(Value::Int(num::cint_checked(&current)?)),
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
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Ctx uji atas DB pribadi (`KARAT_TEST_SITES`, snapshot v3) sebagai Administrator; `None` bila env tidak ada.
    async fn db_ctx() -> Option<Ctx> {
        let sites = std::env::var("KARAT_TEST_SITES").ok()?;
        let sites = karat_db::Sites::new(std::path::PathBuf::from(sites));
        let site = sites.get("karat.localhost").await.unwrap();
        let ss = karat_db::singles::get_detached(&site, "System Settings")
            .await
            .unwrap();
        let mut ctx = Ctx::new(
            site,
            karat_core::RequestHead::for_test("GET", "/api/method/x", &[]),
            std::sync::Arc::new(karat_core::SystemClock),
            ss,
        );
        let user_type = karat_perm::roles::user_type(&mut ctx, "Administrator")
            .await
            .unwrap();
        ctx.set_user("Administrator", user_type);
        Some(ctx)
    }

    /// L1e-02: tabSingles tanpa baris `name` (di transaksi yang di-rollback): nama tetap yang diminta, seperti
    /// `Document.__init__` (oracle: `get_singles_dict` tanpa `name` -> `get_doc('KT Single','KT Single').name` =
    /// `'KT Single'`).
    #[tokio::test]
    async fn single_tanpa_baris_name() {
        let Some(mut ctx) = db_ctx().await else {
            return;
        };
        karat_db::execute(
            &mut ctx.db,
            "DELETE FROM `tabSingles` WHERE `doctype` = 'KT Single' AND `field` = 'name'",
            &[],
        )
        .await
        .unwrap();
        let loaded = get_doc(&mut ctx, "KT Single", "KT Single", false)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(loaded.doc.get("name"), Some(&Value::from("KT Single")));
        assert_eq!(loaded.doc.get("max_items"), Some(&Value::Int(25)));
        ctx.db.rollback_and_chain().await.unwrap();
    }

    /// L1a-01: dispatch tipe `Document.load_from_db` (oracle: `get_doc('KT Simple', 1.5)` -> ValueError,
    /// `get_doc('KT Simple', True)` -> jalur cepat `name = 1`, `None` -> tidak ada).
    #[test]
    fn dispatch_tipe_nama_load_from_db() {
        let key = |v: Value| fast_path_key(&v).map_err(|e| (e.exc, e.message.clone()));
        assert_eq!(key(Value::from("a")), Ok(Some(Value::from("a"))));
        assert_eq!(key(Value::Int(5)), Ok(Some(Value::Int(5))));
        assert_eq!(key(Value::Json(json!(true))), Ok(Some(Value::Int(1))));
        assert_eq!(key(Value::Json(json!(false))), Ok(Some(Value::Int(0))));
        let big = Value::Json(json!(18_446_744_073_709_551_615_u64));
        assert_eq!(key(big.clone()), Ok(Some(big)));
        assert_eq!(key(Value::Null), Ok(None));
        let unsupported = |tp: &str| {
            Err((
                karat_core::ExcType::ValueError,
                format!("Unsupported filters type: {tp}"),
            ))
        };
        assert_eq!(key(Value::Float(3.0)), unsupported("float"));
        assert_eq!(key(Value::Json(json!(1.5))), unsupported("float"));
        for v in [Value::Json(json!({"name": "x"})), Value::Json(json!(["x"]))] {
            let e = fast_path_key(&v).unwrap_err();
            assert_eq!(e.exc, karat_core::ExcType::NotImplementedError, "{v:?}");
        }
    }
}
