//! Penamaan dokumen baru (FR-DOC-3, FR-DOC-7, FR-DOC-8): port `model/naming.py` (`set_new_name`,
//! `set_name_from_naming_options`, `set_name_by_naming_series`, `make_autoname`, `_get_timestamp_prefix`,
//! `_generate_random_string`, `_field_autoname`, `_prompt_autoname`, `revert_series_if_last`,
//! `get_default_naming_series`, `validate_name`), `model/document.py:Document.set_new_name` (bagian induk), dan
//! `model/delete_doc.py:update_naming_series`.
//!
//! Submodul: [`series`] (NamingSeries, `parse_naming_series`, `getseries`, `format:`), [`amend`] (nama
//! amendment), [`rule`] (Document Naming Rule), [`uuid`] (`uuid7` dan validasi `UUID(str)`). Sequence
//! `autoincrement` ada di `karat_db::sequence`.
//!
//! Urutan bacaan transaksi (M3-D5): untuk DocType seri, statement pertama milik penamaan di transaksi request adalah
//! `SELECT current ... FOR UPDATE` dari [`series::getseries`]; aturan Document Naming Rule dibaca dari cache L1 lewat
//! koneksi lepas ([`rule::rules_for`]).

pub mod amend;
pub mod rule;
pub mod series;
pub mod uuid;

use crate::{DocState, num, pyval};
use karat_core::pystr::py_strip;
use karat_core::{Ctx, DocMeta, Document, ExcType, FrappeError, FrappeResult, Value};
use serde_json::Value as Json;
use time::OffsetDateTime;

pub use series::{NamingSeries, getseries, parse_naming_series};

/// Alfabet `base64.b32hexencode` huruf kecil.
const BASE32HEX: &[u8; 32] = b"0123456789abcdefghijklmnopqrstuv";

/// `frappe.model.log_types`: diabaikan oleh Document Naming Rule.
pub(crate) const LOG_TYPES: [&str; 14] = [
    "Version",
    "Error Log",
    "Scheduled Job Log",
    "Event Sync Log",
    "Event Update Log",
    "Access Log",
    "View Log",
    "Activity Log",
    "Energy Point Log",
    "Notification Log",
    "Email Queue",
    "DocShare",
    "Document Follow",
    "Console Log",
];

/// `_get_timestamp_prefix()` tanpa `request_part`: `ts = int(time.time() * 10) % 32**4`, lalu tiga karakter
/// terakhir `b32hexencode(ts.to_bytes(5, "big"))` = digit base32hex dari 15 bit terbawah.
pub fn timestamp_prefix(now_utc: OffsetDateTime) -> String {
    let deciseconds = now_utc.unix_timestamp_nanos().div_euclid(100_000_000);
    let ts = deciseconds.rem_euclid(32_i128.pow(4));
    [(ts >> 10) & 31, (ts >> 5) & 31, ts & 31]
        .iter()
        .map(|&i| char::from(BASE32HEX[usize::try_from(i).unwrap_or(0)]))
        .collect()
}

/// `_generate_random_string(length)`: `b32hexencode(token_bytes(length))[:length]`, huruf kecil. Setiap karakter
/// adalah 5 bit acak seragam; diambil dari CSPRNG OS lewat `generate_hash` (hex, 4 bit per karakter).
pub fn random_string(length: usize) -> FrappeResult<String> {
    let hex = karat_core::random::generate_hash(length.saturating_mul(5).div_ceil(4))
        .map_err(FrappeError::internal)?;
    let mut bits: u64 = 0;
    let mut nbits = 0u32;
    let mut out = String::with_capacity(length);
    for c in hex.chars() {
        let Some(d) = c.to_digit(16) else { continue };
        bits = (bits << 4) | u64::from(d);
        nbits += 4;
        while nbits >= 5 && out.len() < length {
            nbits -= 5;
            let idx = ((bits >> nbits) & 31) as usize;
            out.push(char::from(BASE32HEX[idx]));
        }
        bits &= (1u64 << nbits) - 1;
    }
    Ok(out)
}

/// `make_autoname("hash")` = `(_get_timestamp_prefix() + _generate_random_string(7))[:10]`. `request_part`
/// (karakter terakhir trace id `monitor`) selalu kosong: `monitor` tidak didukung Karat M1 (S-HTTP-13).
pub fn hash_name(now_utc: OffsetDateTime, random7: &str) -> String {
    let mut s = timestamp_prefix(now_utc);
    s.push_str(random7);
    s.chars().take(10).collect()
}

/// `make_autoname("hash")` dengan jam `ctx`.
pub fn make_hash(ctx: &Ctx) -> FrappeResult<String> {
    Ok(hash_name(ctx.clock.now_utc(), &random_string(7)?))
}

/// `make_autoname(key, doc=doc, ignore_validate=...)`: `"hash"` atau `NamingSeries(key).generate_next_name(doc)`.
pub async fn make_autoname(
    ctx: &mut Ctx,
    key: &str,
    doc: Option<&Document>,
    ignore_validate: bool,
) -> FrappeResult<String> {
    if key == "hash" {
        return make_hash(ctx);
    }
    NamingSeries::new(key)
        .generate_next_name(ctx, doc, ignore_validate)
        .await
}

/// `is_autoincremented(doctype, meta)`: bukan Single dan `autoname == "autoincrement"`.
pub fn is_autoincremented(meta: &DocMeta) -> bool {
    !meta.issingle() && meta.get_str("autoname") == Some("autoincrement")
}

/// DEV-46 (U5 K1, K-GATE2-10): nama yang boleh sampai ke query hapus `WHERE name = ?`. Upstream meneruskan nama
/// apa adanya (`frappe/client.py:delete` `name: str | int`, pydantic mengubah `True` menjadi `1`; `bool` hasil
/// `json.loads` di `desk/reportview.py:delete_items`), lalu pymysql mengirim angka, sehingga MariaDB membandingkan
/// kolom teks `name` secara numerik: `0`/`False` cocok dengan hampir semua nama berawalan huruf, `1`/`True` dengan
/// nama `1-...` atau nama hash berawalan `1` (`frappe.db.exists`, `delete_from_table` `frappe.db.delete(doctype,
/// {"name": name})`, child `parent = name`, `frappe/utils/password.py:delete_all_passwords_for`). Karat hanya
/// menganggap sebanding `str`, serta angka (`int`, `bool`, float) untuk DocType autoincrement yang kolom `name`-nya
/// bigint (perbandingan numerik di sana tepat satu baris). Nilai lain diperlakukan sebagai dokumen yang tidak ada,
/// tanpa query. Dipakai `delete::delete_doc` (S1), `assign_to.remove`/`remove_multiple` (S14), dan
/// `get_open_count` (S7).
pub fn name_comparable(meta: &DocMeta, name: &Value) -> bool {
    match name {
        Value::Str(_) => true,
        Value::Int(_) | Value::Float(_) | Value::Json(Json::Bool(_)) => is_autoincremented(meta),
        _ => false,
    }
}

/// DEV-46: nilai `name` untuk query `__Auth` (kolom `name` varchar) pada DocType ber-`name` teks: angka diikat
/// sebagai teks yang sama dengan yang disimpan INSERT (`int` desimal, float bulat tanpa pecahan, lainnya `str()`
/// Python), sehingga MariaDB membandingkan teks, bukan angka. Upstream (`frappe/utils/password.py:
/// remove_encrypted_password` 79-80, `delete_all_passwords_for` 180) mengikat angka mentah. DocType autoincrement dan
/// nilai bukan angka dikembalikan apa adanya.
pub fn auth_name(meta: &DocMeta, name: &Value) -> Value {
    if is_autoincremented(meta) {
        return name.clone();
    }
    match name {
        Value::Int(i) => Value::Str(i.to_string()),
        Value::Float(f) if f.is_finite() && f.fract() == 0.0 && f.abs() < 9.0e15 => {
            Value::Str(format!("{}", *f as i64))
        }
        Value::Float(_) => Value::Str(pyval::cstr(name)),
        other => other.clone(),
    }
}

/// `naming.set_new_name(doc)` (naming.py 141–198), urutan naming.md 2.3, untuk dokumen tanpa controller Rust (baris
/// child, `db_insert` baris internal): bagian [`set_new_name_head`] lalu [`set_new_name_tail`]. `run_method("autoname")`
/// di antaranya hanya dijalankan [`set_new_name_with_autoname`] (induk ber-[`DocState`]); baris child dicek fail-closed
/// oleh pemanggilnya (`lifecycle.rs:check_child_naming`).
pub async fn set_new_name(ctx: &mut Ctx, doc: &mut Document, meta: &DocMeta) -> FrappeResult<()> {
    if set_new_name_head(ctx, doc, meta).await? {
        return Ok(());
    }
    set_new_name_tail(ctx, doc, meta).await
}

/// `naming.set_new_name(doc)` untuk induk (`Document.set_new_name` -> `_set_new_name(self)`, K-M5-45 b): sesudah
/// nama dikosongkan, cabang autoincrement/UUID/amendment, nama Single, dan Document Naming Rule, `doc.run_method(
/// "autoname")` dijalankan hanya bila nama masih kosong (`if not doc.name:`, naming.py 186-187), lalu opsi `autoname`
/// meta, hash, dan `validate_name` untuk nama apa pun yang diisi controller. Controller `autoname` (User, Contact, File,
/// Custom Field, Property Setter) cukup mengisi `name` seperti upstream; urutan DNR/`validate_name`/nama child tidak
/// lagi diulang di controller (dulu dikunci `flags.name_set` karena `autoname` Karat jalan sebelum penamaan).
/// `before_naming` dijalankan pemanggil (`lifecycle.rs:set_new_name`) sebelum fungsi ini.
pub async fn set_new_name_with_autoname(
    ctx: &mut Ctx,
    st: &mut DocState,
    meta: &DocMeta,
) -> FrappeResult<()> {
    if set_new_name_head(ctx, &mut st.doc, meta).await? {
        return Ok(());
    }
    if !has_name(&st.doc) {
        crate::shadow::call(st, "autoname")?;
        crate::dispatch::run_method(ctx, st, crate::controller::Event::Autoname).await?;
    }
    set_new_name_tail(ctx, &mut st.doc, meta).await
}

/// Bagian awal `naming.set_new_name` (naming.py 155-184): `doc.name = None` (selain Prompt/UUID), autoincrement dan
/// UUID (selesai, `true`), amendment (selesai bila bernama), nama Single, lalu Document Naming Rule bila masih tanpa
/// nama. `false` = lanjut ke `autoname` controller dan [`set_new_name_tail`].
async fn set_new_name_head(
    ctx: &mut Ctx,
    doc: &mut Document,
    meta: &DocMeta,
) -> FrappeResult<bool> {
    let autoname = meta.get_str("autoname").unwrap_or_default().to_owned();
    // `frappe.flags.in_import` tidak pernah aktif di jalur HTTP Karat.
    if !matches!(autoname.to_lowercase().as_str(), "prompt" | "uuid") {
        doc.set("name", Value::Null);
    }
    if is_autoincremented(meta) {
        // `frappe.db.get_next_sequence_val`: `nextval` tidak transaksional; nama int tanpa `validate_name`.
        let next = karat_db::sequence::get_next_val(&mut ctx.db, &meta.name).await?;
        let Some(next) = next else {
            return Err(FrappeError::new(
                ExcType::IntegrityError,
                format!("nextval sequence {} kosong", meta.name),
            ));
        };
        doc.set("name", Value::Int(next));
        return Ok(true);
    }
    if autoname == "UUID" {
        set_uuid_name(ctx, doc)?;
        return Ok(true);
    }
    if doc.get("amended_from").is_some_and(pyval::truthy) {
        amend::set_amended_name(ctx, doc).await?;
        if has_name(doc) {
            return Ok(true);
        }
    } else if meta.issingle() {
        doc.set("name", Value::from(meta.name.as_str()));
    }
    if !has_name(doc) {
        rule::set_naming_from_document_naming_rule(ctx, doc, meta).await?;
    }
    Ok(false)
}

/// Bagian akhir `naming.set_new_name` (naming.py 189-197): opsi `autoname` meta bila masih tanpa nama, hash, lalu
/// `validate_name`.
async fn set_new_name_tail(ctx: &mut Ctx, doc: &mut Document, meta: &DocMeta) -> FrappeResult<()> {
    let autoname = meta.get_str("autoname").unwrap_or_default().to_owned();
    if !has_name(doc) && !autoname.is_empty() {
        set_name_from_naming_options(ctx, &autoname, doc, meta).await?;
    }
    if !has_name(doc) {
        doc.set("name", Value::Str(make_hash(ctx)?));
    }
    let name = doc.get("name").cloned().unwrap_or(Value::Null);
    let validated = validate_name_value(ctx, meta, &name).await?;
    doc.set("name", validated);
    Ok(())
}

/// Cabang `meta.autoname == "UUID"`: tanpa nama -> `str(uuid7())`; nama `str` divalidasi `UUID(name)` dan disimpan
/// apa adanya (kolom `uuid` MariaDB menormalkan). Tanpa `validate_name`.
fn set_uuid_name(ctx: &Ctx, doc: &mut Document) -> FrappeResult<()> {
    let name = doc.get("name").cloned().unwrap_or(Value::Null);
    if !pyval::truthy(&name) {
        let now_ns = ctx.clock.now_utc().unix_timestamp_nanos();
        doc.set("name", Value::Str(uuid::uuid7(now_ns)?));
    } else if let Some(text) = pyval::as_str(&name)
        && !uuid::is_valid_py_uuid(text)
    {
        return Err(FrappeError::throw(
            uuid::INVALID_UUID_VALUE,
            format!("Invalid value specified for UUID: {text}"),
        ));
    }
    Ok(())
}

/// `set_name_from_naming_options(autoname, doc)` (naming.py 210–233).
pub async fn set_name_from_naming_options(
    ctx: &mut Ctx,
    autoname: &str,
    doc: &mut Document,
    meta: &DocMeta,
) -> FrappeResult<()> {
    let lower = autoname.to_lowercase();
    if lower.starts_with("field:") {
        let fieldname: String = autoname.chars().skip(6).collect();
        let name = field_autoname(doc, &fieldname);
        if name.is_empty() {
            // `_("{0} is required").format(doc.meta.get_label(fieldname))`: label NULL -> "None".
            let label = meta.label(&fieldname);
            return Err(FrappeError::throw(
                ExcType::ValidationError,
                format!("{} is required", label.as_deref().unwrap_or("None")),
            ));
        }
        doc.set("name", Value::Str(name));
    } else if lower.starts_with("naming_series:") {
        set_name_by_naming_series(ctx, doc, meta).await?;
    } else if lower.starts_with("prompt") {
        // `_prompt_autoname`: nama diisi dari `__newname` (save.py).
        if !has_name(doc) {
            return Err(FrappeError::throw(
                ExcType::ValidationError,
                "Please set the document name",
            ));
        }
    } else if lower.starts_with("format:") {
        let name = series::format_autoname(ctx, autoname, doc).await?;
        doc.set("name", Value::Str(name));
    } else if autoname.contains('#') {
        let name = make_autoname(ctx, autoname, Some(doc), false).await?;
        doc.set("name", Value::Str(name));
    }
    Ok(())
}

/// `_field_autoname(autoname, doc)`: `(cstr(doc.get(fieldname)) or "").strip()`. Untuk list/dict `cstr` = `str()`
/// = repr Python 3.14 ([`karat_core::pyrepr::py_repr`]: `unicode_repr` dengan tabel `isprintable` oracle, jadi teks
/// non-ASCII printable tetap apa adanya dan yang tidak printable di-escape; temuan review L6-06).
fn field_autoname(doc: &Document, fieldname: &str) -> String {
    let value = doc.get(fieldname).cloned().unwrap_or(Value::Null);
    let text = match &value {
        Value::Json(j @ (Json::Array(_) | Json::Object(_))) => {
            karat_core::pyrepr::py_repr(&karat_core::pyrepr::PyArg::from_json(j))
        }
        other => pyval::cstr(other),
    };
    py_strip(&text).to_owned()
}

/// `set_name_by_naming_series(doc)` (naming.py 260–268).
async fn set_name_by_naming_series(
    ctx: &mut Ctx,
    doc: &mut Document,
    meta: &DocMeta,
) -> FrappeResult<()> {
    if !doc.get("naming_series").is_some_and(pyval::truthy) {
        let default = get_default_naming_series(meta);
        doc.set("naming_series", default.map_or(Value::Null, Value::Str));
    }
    let naming_series = doc.get("naming_series").cloned().unwrap_or(Value::Null);
    if !pyval::truthy(&naming_series) {
        return Err(FrappeError::throw(
            ExcType::ValidationError,
            "Naming Series mandatory",
        ));
    }
    let Some(text) = pyval::as_str(&naming_series) else {
        return Err(concat_str_type_error(&naming_series));
    };
    let key = format!("{text}.#####");
    let name = make_autoname(ctx, &key, Some(doc), false).await?;
    doc.set("name", Value::Str(name));
    Ok(())
}

/// `TypeError` Python untuk `x + ".#####"` bila `x` bukan `str`.
fn concat_str_type_error(value: &Value) -> FrappeError {
    let message = if pyval::is_list(value) {
        "can only concatenate list (not \"str\") to list".to_owned()
    } else {
        format!(
            "unsupported operand type(s) for +: '{}' and 'str'",
            pyval::py_type_name(value)
        )
    };
    FrappeError::new(ExcType::TypeError, message)
}

/// `get_default_naming_series(doctype)`: opsi `naming_series` pertama yang truthy.
pub fn get_default_naming_series(meta: &DocMeta) -> Option<String> {
    meta.naming_series_options()
        .into_iter()
        .find(|o| !o.is_empty())
}

fn has_name(doc: &Document) -> bool {
    doc.get("name").is_some_and(pyval::truthy)
}

/// Nilai `isinstance(x, int)` Python (termasuk `bool`) yang muat di i64.
fn py_int(v: &Value) -> Option<i64> {
    match v {
        Value::Int(i) => Some(*i),
        Value::Json(Json::Bool(b)) => Some(i64::from(*b)),
        Value::Json(Json::Number(n)) => n.as_i64(),
        _ => None,
    }
}

/// `isinstance(x, int)` Python: [`py_int`] ditambah angka JSON di atas i64 sampai u64 (`orjson.loads` memberi `int`
/// untuk rentang itu dan `float` di atasnya, sama dengan `pyval::from_json`; temuan review L1c-21).
fn is_py_int(v: &Value) -> bool {
    py_int(v).is_some() || matches!(v, Value::Json(Json::Number(n)) if n.is_u64())
}

/// `naming.validate_name(doctype, name)` untuk nama selain int milik DocType `autoincrement` (cabang itu butuh DB:
/// [`validate_name_value`]).
pub fn validate_name(doctype: &str, issingle: bool, name: &Value) -> FrappeResult<String> {
    if !pyval::truthy(name) {
        return Err(FrappeError::throw(
            ExcType::ValidationError,
            format!("No Name Specified for {doctype}"),
        ));
    }
    if is_py_int(name) {
        return Err(FrappeError::throw(
            ExcType::NameError,
            "Invalid name type (integer) for varchar name column",
        ));
    }
    let Some(text) = pyval::as_str(name) else {
        // `name.startswith(...)` pada float/list/dict.
        return Err(FrappeError::new(
            ExcType::AttributeError,
            format!(
                "'{}' object has no attribute 'startswith'",
                pyval::py_type_name(name)
            ),
        ));
    };
    if text.starts_with(&format!("New {doctype}")) {
        return Err(FrappeError::throw(
            ExcType::NameError,
            "There were some errors setting the name, please contact the administrator",
        ));
    }
    let trimmed = py_strip(text).to_owned();
    if !issingle && doctype == trimmed && trimmed != "DocType" {
        return Err(FrappeError::throw(
            ExcType::NameError,
            format!("Name of {doctype} cannot be {trimmed}"),
        ));
    }
    if trimmed.contains(['<', '>']) {
        return Err(FrappeError::throw(
            ExcType::NameError,
            "Name cannot contain special characters like '<', '>'",
        ));
    }
    Ok(trimmed)
}

/// `naming.validate_name(doctype, name)` lengkap: nama int pada DocType `autoincrement` memajukan sequence
/// (`set_next_sequence_val(doctype, name, is_val_used=True)`) dan dikembalikan apa adanya.
pub async fn validate_name_value(
    ctx: &mut Ctx,
    meta: &DocMeta,
    name: &Value,
) -> FrappeResult<Value> {
    if pyval::truthy(name) && is_py_int(name) && is_autoincremented(meta) {
        let Some(n) = py_int(name) else {
            // STUB S-DOC-20: nama int di luar i64 pada DocType autoincrement (`set_next_sequence_val` dengan int
            // Python tak terbatas).
            return Err(FrappeError::not_implemented(
                "nama autoincrement di luar i64",
            ));
        };
        karat_db::sequence::set_next_val(&mut ctx.db, &meta.name, n, true).await?;
        return Ok(name.clone());
    }
    validate_name(&meta.name, meta.issingle(), name).map(Value::Str)
}

/// `Document.set_new_name(force, set_name, set_child_names=True)` (document.py 970–994) bagian induk. `Ok(true)`
/// bila baris child masih harus dinamai (`set_child_names`: pemanggil lalu memanggil
/// `child::set_new_name_in_children`); `Ok(false)` bila dilewati (`flags.name_set` tanpa `force`) atau cabang
/// Prompt `__newname` (return sebelum child). `flags.name_set` disetel di sini.
pub async fn document_set_new_name(
    ctx: &mut Ctx,
    st: &mut DocState,
    force: bool,
    set_name: Option<&Value>,
) -> FrappeResult<bool> {
    if st.flags.name_set && !force {
        return Ok(false);
    }
    let meta = st.metas.parent.clone();
    let autoname = meta.get_str("autoname").unwrap_or_default().to_lowercase();
    if autoname == "prompt"
        && let Some(newname) = st
            .doc
            .get("__newname")
            .filter(|v| pyval::truthy(v))
            .cloned()
    {
        let name = validate_name_value(ctx, &meta, &newname).await?;
        st.doc.set("name", name);
        st.flags.name_set = true;
        return Ok(false);
    }
    match set_name {
        Some(name) if pyval::truthy(name) => {
            let name = validate_name_value(ctx, &meta, name).await?;
            st.doc.set("name", name);
        }
        _ => set_new_name_with_autoname(ctx, st, &meta).await?,
    }
    st.flags.name_set = true;
    Ok(true)
}

/// `revert_series_if_last(key, name, doc)` (naming.py 435–487): mundurkan counter bila `name` adalah nomor
/// terakhir seri. Prefix bertanda tanggal di-resolve hanya untuk panjangnya, lalu prefix dan counter diiris dari
/// nama dokumen.
pub async fn revert_series_if_last(
    ctx: &mut Ctx,
    key: &str,
    name: &str,
    doc: Option<&Document>,
) -> FrappeResult<()> {
    let mut name = name.to_owned();
    let mut prefix = key.to_owned();
    if key.contains(".#")
        && let Some((head, hashes)) = key.rsplit_once('.')
    {
        prefix = head.to_owned();
        if !hashes.contains('#') {
            // `re.search("#+", key)`.
            let Some(run) = first_hash_run(key) else {
                return Ok(());
            };
            name = name.replace(hashes, "");
            prefix = prefix.replace(run, "");
        }
    }
    let (prefix, count) = if prefix.contains('.') {
        let parts: Vec<&str> = prefix.split('.').collect();
        let resolved = series::parse_naming_series(ctx, &parts, doc).await?;
        let boundary = resolved.chars().count();
        let head: String = name.chars().take(boundary).collect();
        let tail: String = name.chars().skip(boundary).collect();
        (head, num::cint(&Value::Str(tail)))
    } else {
        let rest = name.replace(prefix.as_str(), "");
        (prefix, num::cint(&Value::Str(rest)))
    };
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `current` FROM `tabSeries` WHERE `name`=? FOR UPDATE",
        &[Value::from(prefix.as_str())],
    )
    .await?;
    let current = rows.first().and_then(|r| r.get("current")).and_then(py_int);
    if current == Some(count) {
        karat_db::execute(
            &mut ctx.db,
            "UPDATE `tabSeries` SET `current` = `current` - 1 WHERE `name`=?",
            &[Value::from(prefix.as_str())],
        )
        .await?;
    }
    Ok(())
}

/// Potongan `#` berurutan pertama di `key`.
fn first_hash_run(key: &str) -> Option<&str> {
    let start = key.find('#')?;
    let len = key[start..].bytes().take_while(|&b| b == b'#').count();
    Some(&key[start..start + len])
}

/// `delete_doc.update_naming_series(doc)` (delete_doc.py 264–270): dipanggil jalur hapus (S12).
pub async fn update_naming_series(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    let meta = st.meta();
    let autoname = meta.get_str("autoname").unwrap_or_default();
    if autoname.is_empty() {
        return Ok(());
    }
    let name = pyval::cstr(st.doc.get("name").unwrap_or(&Value::Null));
    let naming_series = st
        .doc
        .get("naming_series")
        .filter(|v| pyval::truthy(v))
        .map(pyval::cstr);
    if autoname.starts_with("naming_series:")
        && let Some(series) = naming_series
    {
        return revert_series_if_last(ctx, &series, &name, Some(&st.doc)).await;
    }
    let kind = autoname.split_once(':').map_or(autoname, |(k, _)| k);
    if !matches!(kind, "Prompt" | "field" | "hash" | "autoincrement") {
        revert_series_if_last(ctx, autoname, &name, Some(&st.doc)).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::datetime;

    fn meta_autoname(autoname: &str, single: bool) -> DocMeta {
        let mut m = DocMeta::new("KT Uji");
        m.set_attr("autoname", Value::from(autoname));
        m.set_attr("issingle", Value::Int(i64::from(single)));
        m
    }

    /// DEV-46: hanya `str` (dan angka untuk DocType autoincrement) yang sebanding dengan kolom `name`.
    #[test]
    fn name_comparable_dev46() {
        let text = meta_autoname("hash", false);
        let auto = meta_autoname("autoincrement", false);
        let single_auto = meta_autoname("autoincrement", true);
        let cases = [
            Value::from("kt-simple-seed-1"),
            Value::Int(0),
            Value::Int(1),
            Value::Float(1.0),
            Value::Json(Json::Bool(true)),
            Value::Json(Json::Bool(false)),
            Value::Null,
            Value::Json(serde_json::json!(["a"])),
            Value::Json(serde_json::json!({"a": 1})),
        ];
        let got: Vec<(bool, bool, bool)> = cases
            .iter()
            .map(|v| {
                (
                    name_comparable(&text, v),
                    name_comparable(&auto, v),
                    name_comparable(&single_auto, v),
                )
            })
            .collect();
        assert_eq!(
            got,
            [
                (true, true, true),
                (false, true, false),
                (false, true, false),
                (false, true, false),
                (false, true, false),
                (false, true, false),
                (false, false, false),
                (false, false, false),
                (false, false, false),
            ]
        );
    }

    /// DEV-46: `__Auth` mengikat teks untuk DocType ber-`name` teks, apa adanya untuk autoincrement.
    #[test]
    fn auth_name_dev46() {
        let text = meta_autoname("hash", false);
        let auto = meta_autoname("autoincrement", false);
        assert_eq!(auth_name(&text, &Value::Int(1)), Value::from("1"));
        assert_eq!(auth_name(&text, &Value::Int(-3)), Value::from("-3"));
        assert_eq!(auth_name(&text, &Value::Float(1.0)), Value::from("1"));
        assert_eq!(auth_name(&text, &Value::Float(1.5)), Value::from("1.5"));
        assert_eq!(auth_name(&text, &Value::from("x")), Value::from("x"));
        assert_eq!(
            auth_name(&text, &Value::Json(Json::Bool(true))),
            Value::Json(Json::Bool(true))
        );
        assert_eq!(auth_name(&auto, &Value::Int(1)), Value::Int(1));
    }

    /// L6-06: `str()` list/dict di `_field_autoname` (oracle: `"['é']"`, `"{'é': 'ü\\u200b'}"`).
    #[test]
    fn field_autoname_repr_list_dict() {
        let named = |v: serde_json::Value| {
            let mut doc = Document::new("KT Tree");
            doc.set("node_name", pyval::from_json(&v));
            field_autoname(&doc, "node_name")
        };
        assert_eq!(named(serde_json::json!(["é"])), "['é']");
        assert_eq!(
            named(serde_json::json!({"é": "ü\u{200b}"})),
            "{'é': 'ü\\u200b'}"
        );
        assert_eq!(
            named(serde_json::json!(["a", 2.5, null, true])),
            "['a', 2.5, None, True]"
        );
        assert_eq!(named(serde_json::json!("  x  ")), "x");
        assert_eq!(named(serde_json::json!(null)), "");
    }

    /// document.md §2.7: insert pukul 03:51:00.80-03:51:00.85 UTC menghasilkan prefix `grg` (`grg0st7bd1`).
    #[test]
    fn prefix_waktu_seperti_oracle() {
        assert_eq!(
            timestamp_prefix(datetime!(2026-12-07 03:51:00.85 UTC)),
            "grg"
        );
        assert_eq!(
            timestamp_prefix(datetime!(2026-12-07 03:51:00.80 UTC)),
            "grg"
        );
        // gaps V6: `d6135g609s` pukul 04:39:21.77 UTC.
        assert_eq!(
            timestamp_prefix(datetime!(2026-12-07 04:39:21.77 UTC)),
            "d61"
        );
    }

    #[test]
    fn hash_sepuluh_karakter_base32hex() {
        let name = hash_name(datetime!(2026-12-07 03:51:00.85 UTC), "0st7bd1");
        assert_eq!(name, "grg0st7bd1");
        let r = random_string(7).unwrap();
        assert_eq!(r.len(), 7);
        assert!(r.bytes().all(|b| BASE32HEX.contains(&b)));
        assert_ne!(random_string(7).unwrap(), random_string(7).unwrap());
    }

    #[test]
    fn validate_name_seperti_upstream() {
        assert_eq!(
            validate_name("KT Simple", false, &Value::from(" abc ")).unwrap(),
            "abc"
        );
        let e = validate_name("KT Simple", false, &Value::from("KT Simple")).unwrap_err();
        assert_eq!(e.exc, ExcType::NameError);
        assert_eq!(e.message, "Name of KT Simple cannot be KT Simple");
        let e = validate_name("KT Simple", false, &Value::from("a<b")).unwrap_err();
        assert_eq!(
            e.message,
            "Name cannot contain special characters like '<', '>'"
        );
        let e = validate_name("KT Simple", false, &Value::from("New KT Simple 1")).unwrap_err();
        assert_eq!(e.exc, ExcType::NameError);
        let e = validate_name("KT Simple", false, &Value::Null).unwrap_err();
        assert_eq!(e.message, "No Name Specified for KT Simple");
        assert!(validate_name("KT Single", true, &Value::from("KT Single")).is_ok());
    }

    /// naming.md 2.10: cabang int (bukan autoincrement) dan tipe tanpa `startswith`.
    #[test]
    fn validate_name_tipe_bukan_str() {
        let e = validate_name("KT Simple", false, &Value::Int(5)).unwrap_err();
        assert_eq!(e.exc, ExcType::NameError);
        assert_eq!(
            e.message,
            "Invalid name type (integer) for varchar name column"
        );
        let e = validate_name("KT Simple", false, &Value::Json(Json::Bool(true))).unwrap_err();
        assert_eq!(e.exc, ExcType::NameError);
        let e = validate_name("KT Simple", false, &Value::Float(1.5)).unwrap_err();
        assert_eq!(e.exc, ExcType::AttributeError);
        assert_eq!(e.message, "'float' object has no attribute 'startswith'");
        let e =
            validate_name("KT Simple", false, &Value::Json(serde_json::json!([1]))).unwrap_err();
        assert_eq!(e.message, "'list' object has no attribute 'startswith'");
        // `0` dan `[]` falsy: "No Name Specified" lebih dulu.
        let e = validate_name("KT Simple", false, &Value::Int(0)).unwrap_err();
        assert_eq!(e.message, "No Name Specified for KT Simple");
        // L1c-21: angka JSON 2^63..2^64-1 tetap `int` Python (orjson), bukan AttributeError.
        for n in [9_223_372_036_854_775_808_u64, u64::MAX] {
            let v = crate::pyval::from_json(&serde_json::json!(n));
            let e = validate_name("KT Types", false, &v).unwrap_err();
            assert_eq!(e.exc, ExcType::NameError, "{n}");
            assert_eq!(
                e.message,
                "Invalid name type (integer) for varchar name column"
            );
        }
        // Di atas u64 sudah float (orjson dan serde_json): AttributeError 'float' seperti oracle.
        let v = crate::pyval::from_json(&serde_json::json!(18_446_744_073_709_551_616.0_f64));
        let e = validate_name("KT Types", false, &v).unwrap_err();
        assert_eq!(e.message, "'float' object has no attribute 'startswith'");
    }

    #[test]
    fn concat_naming_series_bukan_str() {
        let e = concat_str_type_error(&Value::Int(3));
        assert_eq!(e.exc, ExcType::TypeError);
        assert_eq!(
            e.message,
            "unsupported operand type(s) for +: 'int' and 'str'"
        );
        let e = concat_str_type_error(&Value::Json(serde_json::json!(["A"])));
        assert_eq!(e.message, "can only concatenate list (not \"str\") to list");
        let e = concat_str_type_error(&Value::Json(serde_json::json!({"a": 1})));
        assert_eq!(
            e.message,
            "unsupported operand type(s) for +: 'dict' and 'str'"
        );
    }

    #[test]
    fn potongan_hash_pertama() {
        assert_eq!(first_hash_run("SINV-.####.-2021"), Some("####"));
        assert_eq!(first_hash_run("A-.##.B.###"), Some("##"));
        assert_eq!(first_hash_run("ABC"), None);
    }
}
