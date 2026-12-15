//! Validasi meta DocType (FR-DESK-8 prasyarat, dipakai ulang M6 FR-DESK-10; plan M5 bagian 3.2 S13, M5-D10 d).
//!
//! Port `frappe/core/doctype/doctype/doctype.py` (v16.63.1):
//!
//! - [`validate_fields_for_doctype`] (1349-1352): meta segar lalu [`validate_links_table_fieldnames`] dan
//!   [`validate_fields`].
//! - [`validate_fields`] (1375-1938): 31 pemeriksaan bersarang yang dipanggil (`check_width` dan `check_precision`
//!   didefinisikan upstream tetapi tidak pernah dipanggil, jadi tidak di-port), urutan dan mutasi sama: `permlevel`
//!   0, `allow_bulk_edit` 0, opsi Select dirapikan, `fetch_from` dipangkas, default Check `"0"`, `unique` dan
//!   `search_index` 0 untuk Single. Pemeriksaan murni mengembalikan [`Fail`] (pesan persis, diuji per pemeriksaan);
//!   yang butuh DB/meta memakai `Ctx`.
//! - Pendamping: [`validate_series`] (1172-1220, `validate_empty_name` 1223-1234),
//!   [`validate_autoincrement_autoname`] (1237-1275), [`validate_decimal_length`] (1355-1371),
//!   [`get_fields_not_allowed_in_list_view`] (1941-1946), [`check_fieldname_conflicts`] (2140-2149, manifest atribut
//!   kelas `dir()` di `data/core_controllers.v16.63.1.json`), [`check_email_append_to`] (2156-2184).
//!
//! Pemakai: S16 (Custom Field, Property Setter, Customize Form; `docs/m5/interfaces.md` bagian 10) dan M6 (controller
//! DocType). `frappe.flags.in_patch`, `in_fixtures`, `in_install`, dan `in_migrate` tidak pernah benar di Karat
//! (tanpa jalur patch/fixture/install/migrate), jadi cabang `if not frappe.flags.in_migrate or in_ci` selalu jalan.
//!
//! Beda yang disengaja dari objek Python: `validate_fields_for_doctype` memutasi salinan meta, bukan objek yang juga
//! disimpan di `client_cache` proses (upstream: mutasi di atas terlihat oleh `get_meta` berikutnya di proses yang
//! sama sampai cache dibuang; semua pemanggil upstream membuang cache DocType itu sesudahnya).

use crate::pyval::{self, py_type_name};
use indexmap::IndexMap;
use karat_core::meta::{MetaRow, value_cint, value_truthy};
use karat_core::model::{
    CHILD_TABLE_FIELDS, DATA_FIELD_OPTIONS, DEFAULT_FIELDS, DOCTYPES_FOR_DOCTYPE, NO_VALUE_FIELDS,
    RESERVED_KEYWORDS, is_no_value_fieldtype, is_table_fieldtype,
};
use karat_core::pystr::{is_py_space, py_int_str, py_strip, py_word_char, to_ascii_decimal};
use karat_core::{Ctx, DocMeta, Document, ExcType, FrappeError, FrappeResult, MsgPrint, Value};
use karat_db::query::dbutil::{self, OneValue, ValuesOpts};
use karat_db::query::{ExecuteArgs, run_list};
use karat_db::schema::type_map::{
    CONFIGURABLE_DECIMAL_TYPES, DEFAULT_DECIMAL_LENGTH, MAX_COLUMN_LENGTH, MAX_DECIMAL_LENGTH,
};
use karat_meta::query_env::CtxEnv;
use serde_json::{Map, Value as Json, json};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::OnceLock;

/// Satu atribut dokumen/baris (`__dict__`).
pub type Row = IndexMap<String, Value>;

// --- Kegagalan ---

/// Kegagalan pemeriksaan sebelum dilempar lewat `Ctx` (uji murni membandingkan kelas, pesan, dan judul persis).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fail {
    /// `frappe.throw(message, exc, title=title)`: pesan merah di `message_log`, lalu exception.
    Throw {
        exc: ExcType,
        message: String,
        title: Option<&'static str>,
    },
    /// Exception Python biasa tanpa `msgprint` (`TypeError`, `ValueError`, `IndexError`, `AttributeError`,
    /// `ProgrammingError` mysqlclient).
    Raise { exc: ExcType, message: String },
}

impl Fail {
    /// `frappe.throw(message)` (`ValidationError`, tanpa judul).
    fn throw(message: impl Into<String>) -> Self {
        Self::Throw {
            exc: ExcType::ValidationError,
            message: message.into(),
            title: None,
        }
    }

    /// `frappe.throw(message, exc)`.
    fn exc(exc: ExcType, message: impl Into<String>) -> Self {
        Self::Throw {
            exc,
            message: message.into(),
            title: None,
        }
    }

    /// `frappe.throw(message, title=title)` (`ValidationError`).
    fn titled(message: impl Into<String>, title: &'static str) -> Self {
        Self::Throw {
            exc: ExcType::ValidationError,
            message: message.into(),
            title: Some(title),
        }
    }

    fn raise(exc: ExcType, message: impl Into<String>) -> Self {
        Self::Raise {
            exc,
            message: message.into(),
        }
    }

    /// `FrappeError` bertipe dari validator lain (mis. `validate_column_name` S12) yang dibuat
    /// `FrappeError::throw`.
    fn from_thrown(e: FrappeError) -> Self {
        Self::Throw {
            exc: e.exc,
            message: e.message,
            title: None,
        }
    }

    /// Kelas exception.
    pub fn exc_type(&self) -> ExcType {
        match self {
            Self::Throw { exc, .. } | Self::Raise { exc, .. } => *exc,
        }
    }

    /// `str(e)`.
    pub fn message(&self) -> &str {
        match self {
            Self::Throw { message, .. } | Self::Raise { message, .. } => message,
        }
    }

    /// Lempar lewat `Ctx`: `Throw` menulis pesan merah ke `message_log` seperti `frappe.throw`; `Raise` tanpa pesan.
    pub fn into_error(self, ctx: &mut Ctx) -> FrappeError {
        match self {
            Self::Throw {
                exc,
                message,
                title,
            } => {
                let mut m = MsgPrint::new(message).raise(exc).indicator("red");
                if let Some(t) = title {
                    m = m.title(t);
                }
                ctx.throw_with(m)
            }
            Self::Raise { exc, message } => FrappeError::new(exc, message),
        }
    }
}

/// `Result<T, Fail>` -> `FrappeResult<T>` lewat `Ctx`.
fn lift<T>(ctx: &mut Ctx, r: Result<T, Fail>) -> FrappeResult<T> {
    r.map_err(|f| f.into_error(ctx))
}

// --- Objek yang divalidasi ---

/// Baris field atau link (`DocField`/`DocType Link` di meta, atau dokumen child di dokumen DocType/Customize Form).
pub trait FieldRow: Send + Sync {
    fn values(&self) -> &Row;
    fn values_mut(&mut self) -> &mut Row;
}

impl FieldRow for MetaRow {
    fn values(&self) -> &Row {
        &self.values
    }
    fn values_mut(&mut self) -> &mut Row {
        &mut self.values
    }
}

impl FieldRow for Document {
    fn values(&self) -> &Row {
        &self.fields
    }
    fn values_mut(&mut self) -> &mut Row {
        &mut self.fields
    }
}

/// Objek `meta` yang diterima `validate_fields(meta)`: `Meta` dari `validate_fields_for_doctype` ([`DocMeta`]) atau
/// dokumen DocType sendiri (`DocType.validate` memanggil `validate_fields(self)`, M6; [`Document`] ber-child
/// `fields`/`links`).
pub trait FieldsHost: Send {
    type Row: FieldRow;
    /// `meta.get("name")`.
    fn host_name(&self) -> Option<&str>;
    /// `meta.<key>` / `meta.get(key)`.
    fn attr(&self, key: &str) -> Option<&Value>;
    /// `meta.get("fields")`.
    fn rows(&self) -> &[Self::Row];
    fn rows_mut(&mut self) -> &mut [Self::Row];
    /// `meta.links`.
    fn links(&self) -> &[Self::Row];
}

impl FieldsHost for DocMeta {
    type Row = MetaRow;
    fn host_name(&self) -> Option<&str> {
        Some(&self.name)
    }
    fn attr(&self, key: &str) -> Option<&Value> {
        self.get(key)
    }
    fn rows(&self) -> &[MetaRow] {
        &self.fields
    }
    fn rows_mut(&mut self) -> &mut [MetaRow] {
        &mut self.fields
    }
    fn links(&self) -> &[MetaRow] {
        &self.links
    }
}

impl FieldsHost for Document {
    type Row = Document;
    fn host_name(&self) -> Option<&str> {
        self.name()
    }
    fn attr(&self, key: &str) -> Option<&Value> {
        self.fields.get(key)
    }
    fn rows(&self) -> &[Document] {
        self.children.get("fields").map_or(&[], Vec::as_slice)
    }
    fn rows_mut(&mut self) -> &mut [Document] {
        match self.children.get_mut("fields") {
            Some(v) => v.as_mut_slice(),
            None => Default::default(),
        }
    }
    fn links(&self) -> &[Document] {
        self.children.get("links").map_or(&[], Vec::as_slice)
    }
}

// --- Semantik nilai Python ---

fn get<'a>(r: &'a Row, key: &str) -> Option<&'a Value> {
    r.get(key)
}

fn text<'a>(r: &'a Row, key: &str) -> Option<&'a str> {
    r.get(key).and_then(pyval::as_str)
}

fn truthy(r: &Row, key: &str) -> bool {
    value_truthy(r.get(key))
}

fn cint(r: &Row, key: &str) -> i64 {
    value_cint(r.get(key))
}

/// `str(x)` Python (`"{}".format(x)`): `None` -> `"None"`.
fn py_str(v: Option<&Value>) -> String {
    match v {
        None | Some(Value::Null) | Some(Value::Json(Json::Null)) => "None".to_owned(),
        Some(v) => pyval::cstr(v),
    }
}

/// `str(d.<key>)`.
fn s(r: &Row, key: &str) -> String {
    py_str(r.get(key))
}

/// `a or b` lalu `str()`: `docfield.label or docfield.fieldname`.
fn label_or_fieldname(r: &Row) -> String {
    if truthy(r, "label") {
        s(r, "label")
    } else {
        s(r, "fieldname")
    }
}

/// `a == b` Python untuk atribut yang mungkin tidak ada (`None`).
fn py_eq_opt(a: Option<&Value>, b: Option<&Value>) -> bool {
    pyval::py_eq(a.unwrap_or(&Value::Null), b.unwrap_or(&Value::Null))
}

/// `frappe.bold(text)`.
fn bold(text: &str) -> String {
    format!("<strong>{text}</strong>")
}

/// `d.fieldtype == ft`.
fn ft_is(r: &Row, ft: &str) -> bool {
    text(r, "fieldtype") == Some(ft)
}

/// `d.fieldtype in no_value_fields`.
fn ft_no_value(r: &Row) -> bool {
    text(r, "fieldtype").is_some_and(is_no_value_fieldtype)
}

/// `d.fieldtype in table_fields`.
fn ft_table(r: &Row) -> bool {
    text(r, "fieldtype").is_some_and(is_table_fieldtype)
}

/// `meta.<key>` sebagai nilai Python.
fn attr_truthy<H: FieldsHost + ?Sized>(h: &H, key: &str) -> bool {
    value_truthy(h.attr(key))
}

/// `meta.get(key)` bila truthy, sebagai `str()`.
fn attr_text<H: FieldsHost + ?Sized>(h: &H, key: &str) -> Option<String> {
    let v = h.attr(key)?;
    value_truthy(Some(v)).then(|| pyval::cstr(v))
}

/// `[d.fieldname for d in fields]` (nilai non-str dicatat `None`: tidak pernah sama dengan teks).
fn fieldname_list<H: FieldsHost + ?Sized>(h: &H) -> Vec<Option<String>> {
    h.rows()
        .iter()
        .map(|r| text(r.values(), "fieldname").map(str::to_owned))
        .collect()
}

fn in_list(list: &[Option<String>], x: &str) -> bool {
    list.iter().any(|f| f.as_deref() == Some(x))
}

/// `meta.get("fields", {"fieldname": value})` (`model/document.py:_filter`): teks berawalan `^` dicocokkan
/// `startswith`, selain itu `==`.
fn filter_by_fieldname<'a, R: FieldRow>(rows: &'a [R], value: &str) -> Vec<&'a Row> {
    rows.iter()
        .map(FieldRow::values)
        .filter(|r| match value.strip_prefix('^') {
            Some(prefix) => text(r, "fieldname").unwrap_or_default().starts_with(prefix),
            None => text(r, "fieldname") == Some(value),
        })
        .collect()
}

// --- Konstanta upstream ---

/// `check_invalid_fieldnames.RESERVED_DOCFIELD_NAMES`.
const RESERVED_DOCFIELD_NAMES: [&str; 1] = ["autoname"];
/// `check_unique_and_text`: fieldtype yang boleh `unique`.
const UNIQUE_FIELDTYPES: [&str; 4] = ["Data", "Link", "Read Only", "Int"];
/// `check_unique_and_text`: fieldtype teks yang tidak boleh `search_index`.
const UNINDEXABLE_FIELDTYPES: [&str; 5] =
    ["Text", "Long Text", "Small Text", "Code", "Text Editor"];
/// `check_illegal_depends_on_conditions.depends_on_fields` dan `frappe.unscrub(field)`.
const DEPENDS_ON_FIELDS: [(&str, &str); 4] = [
    ("depends_on", "Depends On"),
    ("collapsible_depends_on", "Collapsible Depends On"),
    ("mandatory_depends_on", "Mandatory Depends On"),
    ("read_only_depends_on", "Read Only Depends On"),
];
/// `check_email_append_to`: fieldtype Subject Field.
const SUBJECT_FIELDTYPES: [&str; 5] = ["Data", "Text", "Long Text", "Small Text", "Text Editor"];

// --- Pemeriksaan per field (validate_fields, bagian pertama) ---

/// `check_illegal_characters(fieldname)` = `database/schema.py:validate_column_name` (S12,
/// `karat_db::schema::validate_column_name`); fieldname bukan teks -> `TypeError` `re.findall`. Mengembalikan
/// fieldname yang lolos.
fn check_illegal_characters(fieldname: Option<&Value>) -> Result<String, Fail> {
    match fieldname.and_then(pyval::as_str) {
        Some(f) => karat_db::schema::validate_column_name(f)
            .map(str::to_owned)
            .map_err(Fail::from_thrown),
        None => Err(Fail::raise(
            ExcType::TypeError,
            format!(
                "expected string or bytes-like object, got '{}'",
                py_type_name(fieldname.unwrap_or(&Value::Null))
            ),
        )),
    }
}

/// `check_invalid_fieldnames(docname, fieldname)`.
fn check_invalid_fieldnames(docname: Option<&str>, fieldname: &str) -> Result<(), Fail> {
    let dn = docname.unwrap_or("None");
    if RESERVED_KEYWORDS.contains(&fieldname) {
        return Err(Fail::titled(
            format!(
                "{}: fieldname cannot be set to reserved keyword {}",
                bold(dn),
                bold(fieldname)
            ),
            "Invalid Fieldname",
        ));
    }
    if RESERVED_DOCFIELD_NAMES.contains(&fieldname)
        && !matches!(docname, Some("DocType" | "Customize Form"))
    {
        return Err(Fail::titled(
            format!(
                "{}: fieldname cannot be set to reserved field {} in DocType",
                bold(dn),
                bold(fieldname)
            ),
            "Invalid Fieldname",
        ));
    }
    Ok(())
}

/// `check_fieldname_length(fieldname)` = `database/schema.py:validate_column_length` (`len` code point >
/// `MAX_COLUMN_LENGTH` 64).
fn check_fieldname_length(fieldname: &str) -> Result<(), Fail> {
    if fieldname.chars().count() > MAX_COLUMN_LENGTH {
        return Err(Fail::throw(format!(
            "Fieldname is limited to 64 characters ({fieldname})"
        )));
    }
    Ok(())
}

/// `check_hidden_and_mandatory(docname, d)` (`in_migrate` tidak pernah benar).
fn check_hidden_and_mandatory(docname: &str, d: &Row) -> Result<(), Fail> {
    if truthy(d, "hidden") && truthy(d, "reqd") && !truthy(d, "default") {
        return Err(Fail::exc(
            ExcType::HiddenAndMandatoryWithoutDefaultError,
            format!(
                "{docname}: Field {} in row {} cannot be hidden and mandatory without default",
                s(d, "label"),
                s(d, "idx")
            ),
        ));
    }
    Ok(())
}

/// Bagian murni `check_unique_and_text(docname, d)` sebelum query nilai ganda: mutasi Single, lalu fieldtype yang
/// tidak boleh unik. Mengembalikan `true` bila query nilai ganda perlu dijalankan (`unique` dan bukan
/// `__islocal`).
fn unique_and_text_pre(
    docname: &str,
    d: &mut Row,
    is_virtual: bool,
    issingle: bool,
) -> Result<bool, Fail> {
    if is_virtual {
        return Ok(false);
    }
    if issingle {
        d.insert("unique".into(), Value::Int(0));
        d.insert("search_index".into(), Value::Int(0));
    }
    if truthy(d, "unique") {
        if !text(d, "fieldtype").is_some_and(|ft| UNIQUE_FIELDTYPES.contains(&ft)) {
            return Err(Fail::exc(
                ExcType::NonUniqueError,
                format!(
                    "{docname}: Fieldtype {} for {} cannot be unique",
                    s(d, "fieldtype"),
                    s(d, "label")
                ),
            ));
        }
        return Ok(!truthy(d, "__islocal"));
    }
    Ok(false)
}

/// Ekor `check_unique_and_text`: fieldtype teks ber-`search_index`.
fn unique_and_text_post(docname: &str, d: &Row, is_virtual: bool) -> Result<(), Fail> {
    if is_virtual {
        return Ok(());
    }
    if truthy(d, "search_index")
        && text(d, "fieldtype").is_some_and(|ft| UNINDEXABLE_FIELDTYPES.contains(&ft))
    {
        return Err(Fail::exc(
            ExcType::CannotIndexedError,
            format!(
                "{docname}:Fieldtype {} for {} cannot be indexed",
                s(d, "fieldtype"),
                s(d, "label")
            ),
        ));
    }
    Ok(())
}

/// Query nilai ganda `check_unique_and_text`: `frappe.db.has_column(d.parent, d.fieldname)` (tabel tidak ada ->
/// `TableMissingError("DocType", parent)`), lalu `select <f>, count(*) from tab<parent> where ifnull(<f>, '') != ''
/// group by <f> having count(*) > 1 limit 1`; nilai pertama truthy -> `NonUniqueError`.
async fn unique_values_check(ctx: &mut Ctx, docname: &str, d: &Row) -> FrappeResult<()> {
    let Some(parent) = text(d, "parent").map(str::to_owned) else {
        // `"tab" + doctype` dengan `None` di `get_table_columns`.
        return Err(FrappeError::new(
            ExcType::TypeError,
            format!(
                "can only concatenate str (not \"{}\") to str",
                py_type_name(get(d, "parent").unwrap_or(&Value::Null))
            ),
        ));
    };
    let fieldname = text(d, "fieldname").unwrap_or_default().to_owned();
    let columns = karat_meta::schema::table_columns(ctx, &parent).await?;
    if columns.is_empty() {
        return Err(FrappeError::new(
            ExcType::ProgrammingError,
            format!("('DocType', {})", karat_core::pystr::repr_str(&parent)),
        ));
    }
    if !columns.contains(&fieldname) {
        return Ok(());
    }
    let col = karat_db::quote_ident(&fieldname);
    let sql = format!(
        "select {col}, count(*) from {} where ifnull({col}, '') != '' group by {col} having count(*) > 1 \
         limit 1",
        karat_db::quote_ident(&karat_db::table_name(&parent))
    );
    let rows = karat_db::sql(&mut ctx.db, &sql, &[]).await?;
    let first = rows.first().and_then(|r| r.values().next());
    if value_truthy(first) {
        return lift(
            ctx,
            Err(Fail::exc(
                ExcType::NonUniqueError,
                format!(
                    "{docname}: Field '{}' cannot be set as Unique as it has non-unique values",
                    s(d, "label")
                ),
            )),
        );
    }
    Ok(())
}

/// `check_table_multiselect_option(docfield)`: DocType opsi Table MultiSelect harus punya field Link
/// (`frappe.get_meta(doctype)`; DocType tidak ada -> `DoesNotExistError` meta).
async fn check_table_multiselect_option(ctx: &mut Ctx, d: &Row) -> FrappeResult<()> {
    if !ft_is(d, "Table MultiSelect") {
        return Ok(());
    }
    let doctype = s(d, "options");
    let meta = karat_meta::get_meta(ctx, &doctype).await?;
    if !meta.fields.iter().any(|f| f.fieldtype() == "Link") {
        return lift(
            ctx,
            Err(Fail::throw(format!(
                "DocType <b>{doctype}</b> provided for the field <b>{}</b> must have atleast one Link field",
                s(d, "fieldname")
            ))),
        );
    }
    Ok(())
}

/// `scrub_options_in_select(field)`: setiap baris opsi Select dipangkas (`str.strip`); baris kosong dibuang kecuali
/// yang pertama.
fn scrub_options_in_select(d: &mut Row) {
    if !ft_is(d, "Select") {
        return;
    }
    let Some(options) = text(d, "options") else {
        return;
    };
    let scrubbed: Vec<&str> = options
        .split('\n')
        .enumerate()
        .filter_map(|(i, o)| {
            let o = py_strip(o);
            (i == 0 || !o.is_empty()).then_some(o)
        })
        .collect();
    let joined = scrubbed.join("\n");
    d.insert("options".into(), Value::Str(joined));
}

/// `validate_fetch_from(field)`: `fetch_from` dipangkas; sumber sama dengan fieldname sendiri ditolak.
fn validate_fetch_from(d: &mut Row) -> Result<(), Fail> {
    if !truthy(d, "fetch_from") {
        return Ok(());
    }
    let Some(fetch_from) = text(d, "fetch_from").map(|f| py_strip(f).to_owned()) else {
        return Ok(());
    };
    d.insert("fetch_from".into(), Value::Str(fetch_from.clone()));
    let Some((source, _)) = fetch_from.split_once('.') else {
        return Ok(());
    };
    if text(d, "fieldname") == Some(source) {
        // `_(field.label, context=field.parent)`: tanpa terjemahan, label apa adanya (`None` -> "None").
        return Err(Fail::titled(
            format!(
                "{} contains an invalid Fetch From expression, Fetch From can't be self-referential.",
                s(d, "label")
            ),
            "Recursive Fetch From",
        ));
    }
    Ok(())
}

/// `validate_data_field_type(docfield)`: opsi Data di luar `data_field_options` hanya diberi `msgprint` alert.
fn validate_data_field_type(d: &Row) -> Option<MsgPrint> {
    if truthy(d, "is_virtual") {
        return None;
    }
    let old_non_data = truthy(d, "oldfieldtype") && text(d, "oldfieldtype") != Some("Data");
    if !ft_is(d, "Data") || old_non_data || !truthy(d, "options") {
        return None;
    }
    if text(d, "options").is_some_and(|o| DATA_FIELD_OPTIONS.contains(&o)) {
        return None;
    }
    let text_str = format!(
        "{} is an invalid Data field.<br><br>Only Options allowed for Data field are:<br>",
        bold(&s(d, "label"))
    );
    let options = format!("<ul><li>{}</ul>", DATA_FIELD_OPTIONS.join("</li><li>"));
    Some(
        MsgPrint::new(text_str + &options)
            .title("Invalid Data Field")
            .alert(),
    )
}

/// `check_decimal_config(docfield)`: presisi Currency/Float/Percent tidak boleh melebihi `length`.
fn check_decimal_config(d: &Row) -> Result<(), Fail> {
    if !text(d, "fieldtype").is_some_and(|ft| ["Currency", "Float", "Percent"].contains(&ft)) {
        return Ok(());
    }
    if truthy(d, "length") && truthy(d, "precision") && cint(d, "precision") > cint(d, "length") {
        return Err(Fail::throw(format!(
            "Precision ({}) for {} cannot be greater than its length ({}).",
            s(d, "precision"),
            bold(&s(d, "label")),
            s(d, "length")
        )));
    }
    Ok(())
}

/// `validate_link_filters(docfield)`: `link_filters` harus JSON (`json.loads`) berupa list filter empat elemen;
/// Attachment Gallery hanya boleh memfilter File.
fn validate_link_filters(d: &Row) -> Result<(), Fail> {
    if !truthy(d, "link_filters") {
        return Ok(());
    }
    let who = bold(&label_or_fieldname(d));
    // `json.loads` atas nilai bukan str -> `TypeError`, ditangkap bersama `ValueError`.
    let parsed = match text(d, "link_filters") {
        Some(t) => py_json::shape(t)?,
        None => None,
    };
    let Some(parsed) = parsed else {
        return Err(Fail::throw(format!(
            "Invalid Filters for field {who}. Filters must be valid JSON."
        )));
    };
    let rows = match &parsed {
        py_json::Shape::List(items)
            if items
                .iter()
                .all(|r| matches!(r, py_json::Shape::List(v) if v.len() == 4)) =>
        {
            items
        }
        _ => {
            return Err(Fail::throw(format!(
                "Invalid Filters for field {who}. Filters must be a list of filters, where each filter is a list with \
                 four values: doctype, fieldname, operator, and value."
            )));
        }
    };
    if ft_is(d, "Attachment Gallery")
        && rows.iter().any(|r| match r {
            py_json::Shape::List(v) => {
                !matches!(v.first(), Some(py_json::Shape::Str(s)) if s == "File")
            }
            _ => true,
        })
    {
        return Err(Fail::throw("Attachment Gallery filters must target File."));
    }
    Ok(())
}

// --- Pemeriksaan per field (bagian kedua, `if not frappe.flags.in_migrate or in_ci`) ---

/// `check_unique_fieldname(docname, fieldname)`: `str(df.idx)` semua baris ber-fieldname sama.
fn check_unique_fieldname<R: FieldRow>(
    docname: &str,
    fieldname: &str,
    rows: &[R],
) -> Result<(), Fail> {
    let duplicates: Vec<String> = rows
        .iter()
        .map(FieldRow::values)
        .filter(|r| text(r, "fieldname") == Some(fieldname))
        .map(|r| s(r, "idx"))
        .filter(|i| !i.is_empty())
        .collect();
    if duplicates.len() > 1 {
        return Err(Fail::exc(
            ExcType::UniqueFieldnameError,
            format!(
                "{docname}: Fieldname {fieldname} appears multiple times in rows {}",
                duplicates.join(", ")
            ),
        ));
    }
    Ok(())
}

/// Bagian murni `check_link_table_options`: opsi wajib untuk Link/Table/Table MultiSelect; `Ok(Some(options))` bila
/// opsi perlu dicari di `tabDocType` (bukan `[Select]` dan bukan DocType induk).
fn link_table_options_pre(docname: &str, d: &Row) -> Result<Option<String>, Fail> {
    let is_link_or_table = ft_is(d, "Link") || ft_table(d);
    if !is_link_or_table {
        return Ok(None);
    }
    if !truthy(d, "options") {
        return Err(Fail::exc(
            ExcType::DoctypeLinkError,
            format!(
                "{docname}: Options required for Link or Table type field {} in row {}",
                s(d, "label"),
                s(d, "idx")
            ),
        ));
    }
    let options = s(d, "options");
    if options == "[Select]" || py_eq_opt(get(d, "options"), get(d, "parent")) {
        return Ok(None);
    }
    Ok(Some(options))
}

/// Ekor `check_link_table_options`: `frappe.db.get_value("DocType", d.options, "name")` (collation tanpa beda huruf)
/// tidak ada -> `WrongOptionsDoctypeLinkError`; beda huruf -> `DoctypeLinkError` (upstream melempar sebelum cabang
/// "fix case" sempat mengubah opsi).
fn link_table_options_post(
    docname: &str,
    d: &Row,
    options: &str,
    found: Option<&str>,
) -> Result<(), Fail> {
    match found.filter(|f| !f.is_empty()) {
        None => Err(Fail::exc(
            ExcType::WrongOptionsDoctypeLinkError,
            format!(
                "{docname}: Options must be a valid DocType for field {} in row {}",
                s(d, "label"),
                s(d, "idx")
            ),
        )),
        Some(f) if f != options => Err(Fail::exc(
            ExcType::DoctypeLinkError,
            format!(
                "{docname}: Options {options} must be the same as doctype name {f} for the field {}",
                s(d, "label")
            ),
        )),
        Some(_) => Ok(()),
    }
}

/// `frappe.db.get_value("DocType", name, "name")`.
async fn doctype_name(ctx: &mut Ctx, name: &str) -> FrappeResult<Option<String>> {
    let mut log = Vec::new();
    let res = {
        let mut env = CtxEnv::new(ctx);
        dbutil::get_value(
            &mut env,
            "DocType",
            Some(&Json::String(name.to_owned())),
            &json!("name"),
            &ValuesOpts::default(),
            &mut log,
        )
        .await
    };
    ctx.debug_log.extend(log);
    Ok(match res? {
        Some(OneValue::Scalar(v)) => pyval::as_str(&v).map(str::to_owned),
        _ => None,
    })
}

/// `check_illegal_mandatory(docname, d)`.
fn check_illegal_mandatory(docname: &str, d: &Row) -> Result<(), Fail> {
    if ft_no_value(d) && !ft_table(d) && truthy(d, "reqd") {
        return Err(Fail::exc(
            ExcType::IllegalMandatoryError,
            format!(
                "{docname}: Field {} of type {} cannot be mandatory",
                s(d, "label"),
                s(d, "fieldtype")
            ),
        ));
    }
    Ok(())
}

/// `check_dynamic_link_options(d)`: opsi Dynamic Link menunjuk field Link ber-opsi `DocType` atau Select.
fn check_dynamic_link_options<R: FieldRow>(d: &Row, rows: &[R]) -> Result<(), Fail> {
    if !ft_is(d, "Dynamic Link") {
        return Ok(());
    }
    let pointer = rows
        .iter()
        .map(FieldRow::values)
        .find(|df| py_eq_opt(get(df, "fieldname"), get(d, "options")));
    let ok = pointer.is_some_and(|p| {
        let ft = text(p, "fieldtype");
        matches!(ft, Some("Link" | "Select"))
            && !(ft == Some("Link") && text(p, "options") != Some("DocType"))
    });
    if !ok {
        return Err(Fail::throw(
            "Options 'Dynamic Link' type of field must point to another Link Field with options as 'DocType'",
        ));
    }
    Ok(())
}

/// `check_in_list_view(is_table, d)`.
fn check_in_list_view(is_table: bool, d: &Row, not_allowed: &[&str]) -> Result<(), Fail> {
    if truthy(d, "in_list_view") && text(d, "fieldtype").is_some_and(|ft| not_allowed.contains(&ft))
    {
        let property_label = if is_table {
            "In Grid View"
        } else {
            "In List View"
        };
        return Err(Fail::throw(format!(
            "'{property_label}' not allowed for type {} in row {}",
            s(d, "fieldtype"),
            s(d, "idx")
        )));
    }
    Ok(())
}

/// `check_in_global_search(d)`.
fn check_in_global_search(d: &Row) -> Result<(), Fail> {
    if truthy(d, "in_global_search") && ft_no_value(d) {
        return Err(Fail::throw(format!(
            "'In Global Search' not allowed for type {} in row {}",
            s(d, "fieldtype"),
            s(d, "idx")
        )));
    }
    Ok(())
}

/// `DEPENDS_ON_PATTERN.match(s)` dengan `DEPENDS_ON_PATTERN = r'[\w\.:_]+\s*={1}\s*[\w\.@\'"]+'` (`\w`/`\s` pola
/// `str` Unicode: [`py_word_char`], [`is_py_space`]). Kelas pertama tidak memuat `=` maupun spasi, jadi pencocokan
/// rakus tanpa backtracking setara.
fn depends_on_matches(s: &str) -> bool {
    let mut it = s.chars().peekable();
    let mut n = 0;
    while it
        .peek()
        .is_some_and(|&c| py_word_char(c) || matches!(c, '.' | ':' | '_'))
    {
        it.next();
        n += 1;
    }
    if n == 0 {
        return false;
    }
    while it.peek().is_some_and(|&c| is_py_space(c)) {
        it.next();
    }
    if it.next() != Some('=') {
        return false;
    }
    while it.peek().is_some_and(|&c| is_py_space(c)) {
        it.next();
    }
    it.next()
        .is_some_and(|c| py_word_char(c) || matches!(c, '.' | '@' | '\'' | '"'))
}

/// `check_illegal_depends_on_conditions(docfield)`: penugasan di kondisi `*depends_on` ditolak.
fn check_illegal_depends_on_conditions(d: &Row) -> Result<(), Fail> {
    for (field, label) in DEPENDS_ON_FIELDS {
        if let Some(v) = text(d, field)
            && !v.is_empty()
            && v.contains('=')
            && depends_on_matches(v)
        {
            return Err(Fail::throw(format!("Invalid {label} condition")));
        }
    }
    Ok(())
}

/// `check_illegal_default(d)`: default Check kosong menjadi `"0"`, harus `"0"`/`"1"` sesudah dipangkas (lalu disimpan
/// terpangkas); default Select harus salah satu baris opsi.
fn check_illegal_default(d: &mut Row) -> Result<(), Fail> {
    if ft_is(d, "Check") {
        if !truthy(d, "default") {
            d.insert("default".into(), Value::Str("0".into()));
        }
        let default_value =
            py_strip(&pyval::cstr(get(d, "default").unwrap_or(&Value::Null))).to_owned();
        if default_value != "0" && default_value != "1" {
            return Err(Fail::throw(format!(
                "The default value for the Check field {} must be either '0' or '1'",
                bold(&label_or_fieldname(d))
            )));
        }
        d.insert("default".into(), Value::Str(default_value));
    }
    if ft_is(d, "Select") && truthy(d, "default") {
        if !truthy(d, "options") {
            return Err(Fail::throw(format!(
                "Options for {} must be set before setting the default value.",
                bold(&s(d, "fieldname"))
            )));
        }
        let default = s(d, "default");
        let in_options = text(d, "options").is_some_and(|o| o.split('\n').any(|x| x == default));
        if !in_options {
            return Err(Fail::throw(format!(
                "Default value for {} must be in the list of options.",
                bold(&s(d, "fieldname"))
            )));
        }
    }
    Ok(())
}

/// `check_child_table_option(docfield)`: opsi Table/Table MultiSelect harus child table (virtual mengikuti induk).
async fn check_child_table_option(
    ctx: &mut Ctx,
    host_name: &str,
    istable: bool,
    is_virtual: bool,
    d: &Row,
) -> FrappeResult<()> {
    let ft = text(d, "fieldtype");
    if !matches!(ft, Some("Table MultiSelect" | "Table")) {
        return Ok(());
    }
    let fieldname = s(d, "fieldname");
    if ft == Some("Table") && istable {
        return lift(
            ctx,
            Err(Fail::titled(
                format!(
                    "Child Table {} cannot have a Table field {}",
                    bold(host_name),
                    bold(&fieldname)
                ),
                "Invalid Field Type",
            )),
        );
    }
    let doctype = s(d, "options");
    let child = karat_meta::get_meta(ctx, &doctype).await?;
    let fail = if !child.istable() {
        Some(Fail::titled(
            format!(
                "Option {} for field {} is not a child table",
                bold(&doctype),
                bold(&fieldname)
            ),
            "Invalid Option",
        ))
    } else if is_virtual && !child.is_virtual() {
        Some(Fail::titled(
            format!(
                "Child Table {} for field {} must be virtual",
                bold(&doctype),
                bold(&fieldname)
            ),
            "Invalid Option",
        ))
    } else if !is_virtual && child.is_virtual() && !truthy(d, "is_virtual") {
        Some(Fail::titled(
            format!(
                "Field {} must be a virtual field to support virtual doctype.",
                bold(&fieldname)
            ),
            "Virtual tables must be virtual fields",
        ))
    } else {
        None
    };
    match fail {
        Some(f) => lift(ctx, Err(f)),
        None => Ok(()),
    }
}

/// `check_max_height(docfield)`: dua karakter terakhir `max_height` harus `px` atau `em` (pesan tanpa terjemahan
/// menyebut juga `rem`).
fn check_max_height(d: &Row) -> Result<(), Fail> {
    if !truthy(d, "max_height") {
        return Ok(());
    }
    let Some(h) = text(d, "max_height") else {
        return Ok(());
    };
    let tail: String = {
        let chars: Vec<char> = h.chars().collect();
        chars[chars.len().saturating_sub(2)..].iter().collect()
    };
    if tail != "px" && tail != "em" {
        return Err(Fail::throw(format!(
            "Max for {} height must be in px, em, rem",
            bold(&s(d, "fieldname"))
        )));
    }
    Ok(())
}

/// `int(s)` Python (basis 10) untuk perbandingan: nilai di luar i64 dijenuhkan menurut tanda; `None` bila bukan
/// literal int (`ValueError`).
fn py_int_saturating(s: &str) -> Option<i64> {
    if let Some(n) = py_int_str(s) {
        return Some(n);
    }
    let ascii = to_ascii_decimal(s)?;
    let t = ascii.trim();
    let (neg, digits) = match t.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, t.strip_prefix('+').unwrap_or(t)),
    };
    let chars: Vec<char> = digits.chars().collect();
    let valid = !chars.is_empty()
        && chars.first().is_some_and(char::is_ascii_digit)
        && chars.last().is_some_and(char::is_ascii_digit)
        && chars.iter().enumerate().all(|(i, c)| {
            c.is_ascii_digit()
                || (*c == '_'
                    && chars.get(i + 1).is_some_and(char::is_ascii_digit)
                    && i.checked_sub(1)
                        .and_then(|j| chars.get(j))
                        .is_some_and(char::is_ascii_digit))
        });
    valid.then_some(if neg { i64::MIN } else { i64::MAX })
}

/// `check_no_of_ratings(docfield)`: opsi Rating 3..10 (`int(options)`; bukan angka -> `ValueError`).
fn check_no_of_ratings(d: &Row) -> Result<(), Fail> {
    if !ft_is(d, "Rating") || !truthy(d, "options") {
        return Ok(());
    }
    let raw = s(d, "options");
    let Some(n) = py_int_saturating(&raw) else {
        return Err(Fail::raise(
            ExcType::ValueError,
            format!(
                "invalid literal for int() with base 10: {}",
                karat_core::pyrepr::py_repr_str(&raw)
            ),
        ));
    };
    if !(3..=10).contains(&n) {
        return Err(Fail::throw(
            "Options for Rating field can range from 3 to 10",
        ));
    }
    Ok(())
}

/// Bagian murni `check_vue_component_options(docfield)`: opsi wajib. `Ok(Some(island))` bila island perlu dicek.
fn vue_component_pre(d: &Row) -> Result<Option<String>, Fail> {
    if !ft_is(d, "Vue Component") {
        return Ok(None);
    }
    if !truthy(d, "options") {
        return Err(Fail::titled(
            format!(
                "Options required for Vue Component field {}",
                bold(&label_or_fieldname(d))
            ),
            "Missing Island",
        ));
    }
    Ok(Some(s(d, "options")))
}

/// Ekor `check_vue_component_options`: island harus ada di `get_ui_islands()`.
fn vue_component_post(island: &str, islands: &HashSet<String>) -> Result<(), Fail> {
    if !islands.contains(island) {
        return Err(Fail::titled(
            format!("Island \"{island}\" is not on this site."),
            "Missing Island",
        ));
    }
    Ok(())
}

/// `utils/island.py:get_ui_islands()` (`functools.cache` per pemanggilan `validate_fields`): key `assets.json` (lalu
/// `assets-rtl.json`) berakhiran `.island.js` yang app-nya terpasang (`<app>.page.<page>` atau URL
/// `/assets/<app>/`). Logika sama dengan `karat_desk::boot::keys::ui_islands` (karat-desk tidak bisa dipakai dari
/// karat-doc).
async fn get_islands_on_site(ctx: &mut Ctx) -> FrappeResult<HashSet<String>> {
    let Some(paths) = karat_http::ServerPaths::of(ctx) else {
        return Err(FrappeError::internal(
            "ServerPaths tidak ada di ctx.ext (get_ui_islands)",
        ));
    };
    let installed = karat_db::globals::installed_apps(&ctx.site, &mut ctx.db).await?;
    let mut assets: Map<String, Json> = Map::new();
    for f in ["assets.json", "assets-rtl.json"] {
        let path = paths.assets.join(f);
        let raw = match std::fs::read_to_string(&path) {
            Ok(raw) => raw,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => {
                return Err(FrappeError::internal(format!(
                    "gagal membaca {}: {e}",
                    path.display()
                )));
            }
        };
        if let Ok(Json::Object(m)) = serde_json::from_str::<Json>(&raw) {
            assets.extend(m);
        }
    }
    Ok(assets
        .iter()
        .filter_map(|(key, url)| {
            let name = key.strip_suffix(".island.js")?;
            let app = match name.split_once(".page.") {
                Some((app, _)) => app.to_owned(),
                None => url
                    .as_str()
                    .and_then(|u| u.strip_prefix("/assets/"))
                    .and_then(|rest| rest.split_once('/'))
                    .map(|(app, _)| app.to_owned())?,
            };
            installed.contains(&app).then(|| name.to_owned())
        })
        .collect())
}

// --- Pemeriksaan tingkat meta (sesudah loop) ---

/// `check_fold(fields)`.
fn check_fold<R: FieldRow>(rows: &[R]) -> Result<(), Fail> {
    let mut fold_exists = false;
    for (i, f) in rows.iter().enumerate() {
        if !ft_is(f.values(), "Fold") {
            continue;
        }
        if fold_exists {
            return Err(Fail::throw("There can be only one Fold in a form"));
        }
        fold_exists = true;
        match rows.get(i + 1) {
            Some(nxt) => {
                if !ft_is(nxt.values(), "Section Break") {
                    return Err(Fail::throw("Fold must come before a Section Break"));
                }
            }
            None => return Err(Fail::throw("Fold can not be at the end of the form")),
        }
    }
    Ok(())
}

/// `check_search_fields(meta, fields)`.
fn check_search_fields<H: FieldsHost + ?Sized>(
    h: &H,
    names: &[Option<String>],
) -> Result<(), Fail> {
    let Some(sf) = attr_text(h, "search_fields") else {
        return Ok(());
    };
    let search_fields: Vec<&str> = sf.split(',').map(py_strip).collect();
    let mut mapper: HashMap<&str, Option<&str>> = HashMap::new();
    for r in h.rows() {
        let r = r.values();
        if let Some(f) = text(r, "fieldname")
            && search_fields.contains(&f)
        {
            mapper.insert(f, text(r, "fieldtype"));
        }
    }
    for fieldname in search_fields {
        let no_value = mapper
            .get(fieldname)
            .copied()
            .flatten()
            .is_some_and(is_no_value_fieldtype);
        if no_value || !in_list(names, fieldname) {
            return Err(Fail::throw(format!(
                "Search field {fieldname} is not valid"
            )));
        }
    }
    Ok(())
}

/// `FIELD_PATTERN.findall(pattern)` dengan `FIELD_PATTERN = re.compile("{(.*?)}")`: isi kurung kurawal terdekat, `.`
/// tanpa `\n`.
fn field_pattern_findall(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < s.len() {
        let Some(c) = s[i..].chars().next() else {
            break;
        };
        if c == '{' {
            let rest = &s[i + 1..];
            if let Some(j) = rest.find(['}', '\n'])
                && rest[j..].starts_with('}')
            {
                out.push(&rest[..j]);
                i += 1 + j + 1;
                continue;
            }
        }
        i += c.len_utf8();
    }
    out
}

/// `check_title_field(meta)` dan `_validate_title_field_pattern` atas `options`/`default` field judul.
fn check_title_field<H: FieldsHost + ?Sized>(h: &H, names: &[Option<String>]) -> Result<(), Fail> {
    let Some(title_field) = attr_text(h, "title_field") else {
        return Ok(());
    };
    if !in_list(names, &title_field) {
        return Err(Fail::exc(
            ExcType::InvalidFieldNameError,
            "Title field must be a valid fieldname",
        ));
    }
    let matches = filter_by_fieldname(h.rows(), &title_field);
    let Some(df) = matches.first() else {
        return Err(Fail::raise(ExcType::IndexError, "list index out of range"));
    };
    for key in ["options", "default"] {
        let Some(pattern) = text(df, key).filter(|p| !p.is_empty()) else {
            continue;
        };
        for fieldname in field_pattern_findall(pattern) {
            if fieldname.starts_with('{') {
                continue;
            }
            if !in_list(names, fieldname) {
                return Err(Fail::exc(
                    ExcType::InvalidFieldNameError,
                    format!(
                        "{{{fieldname}}} is not a valid fieldname pattern. It should be {{field_name}}."
                    ),
                ));
            }
        }
    }
    Ok(())
}

/// `check_timeline_field(meta)`.
fn check_timeline_field<H: FieldsHost + ?Sized>(
    h: &H,
    names: &[Option<String>],
) -> Result<(), Fail> {
    let Some(tf) = attr_text(h, "timeline_field") else {
        return Ok(());
    };
    if !in_list(names, &tf) {
        return Err(Fail::exc(
            ExcType::InvalidFieldNameError,
            "Timeline field must be a valid fieldname",
        ));
    }
    let matches = filter_by_fieldname(h.rows(), &tf);
    let Some(df) = matches.first() else {
        return Err(Fail::raise(ExcType::IndexError, "list index out of range"));
    };
    if !matches!(text(df, "fieldtype"), Some("Link" | "Dynamic Link")) {
        return Err(Fail::exc(
            ExcType::InvalidFieldNameError,
            "Timeline field must be a Link or Dynamic Link",
        ));
    }
    Ok(())
}

/// `check_is_published_field(meta)`.
fn check_is_published_field<H: FieldsHost + ?Sized>(
    h: &H,
    names: &[Option<String>],
) -> Result<(), Fail> {
    match attr_text(h, "is_published_field") {
        Some(f) if !in_list(names, &f) => Err(Fail::exc(
            ExcType::InvalidFieldNameError,
            "Is Published Field must be a valid fieldname",
        )),
        _ => Ok(()),
    }
}

/// `check_website_search_field(meta)`.
fn check_website_search_field<H: FieldsHost + ?Sized>(
    h: &H,
    names: &[Option<String>],
) -> Result<(), Fail> {
    let Some(f) = attr_text(h, "website_search_field") else {
        return Ok(());
    };
    if !in_list(names, &f) {
        return Err(Fail::exc(
            ExcType::InvalidFieldNameError,
            "Website Search Field must be a valid fieldname",
        ));
    }
    if !in_list(names, "title") {
        return Err(Fail::titled(
            "Field \"title\" is mandatory if \"Website Search Field\" is set.",
            "Missing Field",
        ));
    }
    Ok(())
}

/// `check_sort_field(meta)`: setiap bagian `sort_field` (dipisah koma, kata pertama) harus fieldname, `default_fields`,
/// atau `child_table_fields`; bagian kosong -> `IndexError` sebelum pemeriksaan apa pun (list comprehension).
fn check_sort_field<H: FieldsHost + ?Sized>(h: &H, names: &[Option<String>]) -> Result<(), Fail> {
    let Some(sort_field) = attr_text(h, "sort_field") else {
        return Ok(());
    };
    let sort_fields: Vec<&str> = if sort_field.contains(',') {
        let mut out = Vec::new();
        for part in sort_field.split(',') {
            match part.split(is_py_space).find(|t| !t.is_empty()) {
                Some(first) => out.push(first),
                None => return Err(Fail::raise(ExcType::IndexError, "list index out of range")),
            }
        }
        out
    } else {
        vec![sort_field.as_str()]
    };
    for fieldname in sort_fields {
        let known = in_list(names, fieldname)
            || DEFAULT_FIELDS.contains(&fieldname)
            || CHILD_TABLE_FIELDS.contains(&fieldname);
        if !known {
            return Err(Fail::exc(
                ExcType::InvalidFieldNameError,
                format!("Sort field {fieldname} must be a valid fieldname"),
            ));
        }
    }
    Ok(())
}

/// `check_image_field(meta)`.
fn check_image_field<H: FieldsHost + ?Sized>(h: &H) -> Result<(), Fail> {
    let Some(image_field) = attr_text(h, "image_field") else {
        return Ok(());
    };
    let matches = filter_by_fieldname(h.rows(), &image_field);
    let Some(df) = matches.first() else {
        return Err(Fail::exc(
            ExcType::InvalidFieldNameError,
            "Image field must be a valid fieldname",
        ));
    };
    if !ft_is(df, "Attach Image") {
        return Err(Fail::exc(
            ExcType::InvalidFieldNameError,
            "Image field must be of type Attach Image",
        ));
    }
    Ok(())
}

// --- validate_fields ---

/// `get_fields_not_allowed_in_list_view(meta)`: `no_value_fields` tanpa `Button` dan `HTML` untuk child table.
pub fn get_fields_not_allowed_in_list_view<H: FieldsHost + ?Sized>(meta: &H) -> Vec<&'static str> {
    not_allowed_in_list_view(attr_truthy(meta, "istable"))
}

fn not_allowed_in_list_view(istable: bool) -> Vec<&'static str> {
    NO_VALUE_FIELDS
        .iter()
        .copied()
        .filter(|ft| !(istable && (*ft == "Button" || *ft == "HTML")))
        .collect()
}

/// Bagian satu baris loop `validate_fields` yang tidak butuh DB, antara `check_unique_and_text` dan
/// `check_unique_fieldname`.
fn row_part_one_tail(d: &mut Row) -> Result<Option<MsgPrint>, Fail> {
    scrub_options_in_select(d);
    validate_fetch_from(d)?;
    let msg = validate_data_field_type(d);
    Ok(msg)
}

/// `doctype.py:validate_fields(meta)`: 31 pemeriksaan dalam urutan upstream (lihat dokumentasi modul). Field dan
/// atribut meta yang diubah upstream juga diubah di `meta`.
pub async fn validate_fields<H: FieldsHost>(ctx: &mut Ctx, meta: &mut H) -> FrappeResult<()> {
    let docname_opt = meta.host_name().map(str::to_owned);
    let docname = docname_opt.clone().unwrap_or_else(|| "None".to_owned());
    let istable = attr_truthy(meta, "istable");
    let issingle = attr_truthy(meta, "issingle");
    let is_virtual = attr_truthy(meta, "is_virtual");
    let names = fieldname_list(meta);
    let not_allowed = not_allowed_in_list_view(istable);
    let mut islands: Option<HashSet<String>> = None;
    let n = meta.rows().len();
    for i in 0..n {
        // Bagian pertama (selalu).
        let fieldname = {
            let Some(row) = meta.rows_mut().get_mut(i) else {
                break;
            };
            let d = row.values_mut();
            if !truthy(d, "permlevel") {
                d.insert("permlevel".into(), Value::Int(0));
            }
            if !ft_table(d) {
                d.insert("allow_bulk_edit".into(), Value::Int(0));
            }
            check_illegal_characters(get(d, "fieldname"))
        };
        let fieldname = lift(ctx, fieldname)?;
        lift(
            ctx,
            check_invalid_fieldnames(docname_opt.as_deref(), &fieldname),
        )?;
        lift(ctx, check_fieldname_length(&fieldname))?;
        let pre = {
            let Some(row) = meta.rows_mut().get_mut(i) else {
                break;
            };
            let d = row.values_mut();
            check_hidden_and_mandatory(&docname, d)
                .and_then(|()| unique_and_text_pre(&docname, d, is_virtual, issingle))
        };
        if lift(ctx, pre)? {
            let d = meta.rows()[i].values().clone();
            unique_values_check(ctx, &docname, &d).await?;
        }
        let d = meta.rows()[i].values().clone();
        lift(ctx, unique_and_text_post(&docname, &d, is_virtual))?;
        check_table_multiselect_option(ctx, &d).await?;
        let (tail, d) = {
            let Some(row) = meta.rows_mut().get_mut(i) else {
                break;
            };
            let d = row.values_mut();
            (row_part_one_tail(d), d.clone())
        };
        if let Some(m) = lift(ctx, tail)? {
            ctx.msgprint(m)?;
        }
        lift(ctx, check_decimal_config(&d))?;
        lift(ctx, validate_link_filters(&d))?;

        // Bagian kedua (`if not frappe.flags.in_migrate or in_ci`: selalu di Karat).
        lift(
            ctx,
            check_unique_fieldname(&docname, &fieldname, meta.rows()),
        )?;
        if let Some(options) = lift(ctx, link_table_options_pre(&docname, &d))? {
            let found = doctype_name(ctx, &options).await?;
            lift(
                ctx,
                link_table_options_post(&docname, &d, &options, found.as_deref()),
            )?;
            // Cabang "fix case" upstream (`d.options = options`) hanya tercapai bila nilainya sama persis.
        }
        lift(ctx, check_illegal_mandatory(&docname, &d))?;
        lift(ctx, check_dynamic_link_options(&d, meta.rows()))?;
        lift(ctx, check_in_list_view(istable, &d, &not_allowed))?;
        lift(ctx, check_in_global_search(&d))?;
        lift(ctx, check_illegal_depends_on_conditions(&d))?;
        let (default_res, d) = {
            let Some(row) = meta.rows_mut().get_mut(i) else {
                break;
            };
            let d = row.values_mut();
            (check_illegal_default(d), d.clone())
        };
        lift(ctx, default_res)?;
        check_child_table_option(ctx, &docname, istable, is_virtual, &d).await?;
        lift(ctx, check_max_height(&d))?;
        lift(ctx, check_no_of_ratings(&d))?;
        if let Some(island) = lift(ctx, vue_component_pre(&d))? {
            let set = match islands.take() {
                Some(set) => set,
                None => get_islands_on_site(ctx).await?,
            };
            let r = vue_component_post(&island, &set);
            islands = Some(set);
            lift(ctx, r)?;
        }
    }

    lift(ctx, check_fold(meta.rows()))?;
    lift(ctx, check_search_fields(meta, &names))?;
    lift(ctx, check_title_field(meta, &names))?;
    lift(ctx, check_timeline_field(meta, &names))?;
    lift(ctx, check_is_published_field(meta, &names))?;
    lift(ctx, check_website_search_field(meta, &names))?;
    lift(ctx, check_sort_field(meta, &names))?;
    lift(ctx, check_image_field(meta))?;
    Ok(())
}

// --- validate_links_table_fieldnames ---

/// Bagian murni `validate_links_table_fieldnames` sesudah `_test_connection_query` untuk satu baris link
/// (`index` mulai 1). `field_exists` = `link.table_fieldname` ada di meta `parent_doctype`.
fn link_row_check(index: usize, link: &Row, field_exists: Option<bool>) -> Result<(), Fail> {
    if !truthy(link, "is_child_table") {
        return Ok(());
    }
    if !truthy(link, "parent_doctype") {
        return Err(Fail::titled(
            format!("Document Links Row #{index}: Parent DocType is mandatory for internal links"),
            "Parent Missing",
        ));
    }
    if !truthy(link, "table_fieldname") {
        return Err(Fail::titled(
            format!("Document Links Row #{index}: Table Fieldname is mandatory for internal links"),
            "Table Fieldname Missing",
        ));
    }
    if field_exists == Some(false) {
        return Err(Fail::titled(
            format!(
                "Document Links Row #{index}: Could not find field {} in {} DocType",
                bold(&s(link, "table_fieldname")),
                bold(&s(link, "parent_doctype"))
            ),
            "Invalid Table Fieldname",
        ));
    }
    Ok(())
}

/// `_test_connection_query(doctype, field, idx)`: `frappe.get_all(doctype, filters={**get_filters_for(doctype),
/// field: ""}, limit=1, distinct=True, ignore_ifnull=True)`; exception apa pun -> `clear_last_message()` lalu
/// `InvalidFieldNameError` "Document Links Row #idx: Invalid doctype or fieldname.<br>str(e)".
async fn test_connection_query(
    ctx: &mut Ctx,
    doctype: &str,
    field: &str,
    idx: usize,
) -> FrappeResult<()> {
    let result = async {
        let mut filters = crate::doc_events::notification_filters_for(ctx, doctype)
            .await?
            .unwrap_or_default();
        filters.insert(field.to_owned(), Json::String(String::new()));
        let args = ExecuteArgs::new()
            .set("filters", Json::Object(filters))
            .set("limit", json!(1))
            .set("distinct", json!(true))
            .set("ignore_ifnull", json!(true));
        run_list(&mut CtxEnv::new(ctx), doctype, args)
            .await
            .map_err(FrappeError::from)
    }
    .await;
    let Err(e) = result else {
        return Ok(());
    };
    // `frappe.clear_last_message()`: pesan exception yang sudah masuk `message_log` (atau pesan sebelumnya bila
    // exception tanpa msgprint) dibuang; pesan yang masih ditahan error (`FrappeError::throw`) tidak pernah masuk.
    if e.pending_message.is_none() {
        ctx.clear_last_message();
    }
    lift(
        ctx,
        Err(Fail::exc(
            ExcType::InvalidFieldNameError,
            format!(
                "Document Links Row #{idx}: Invalid doctype or fieldname.<br>{}",
                e.message
            ),
        )),
    )
}

/// `doctype.py:validate_links_table_fieldnames(meta)` (1290-1323): per baris Document Links, query koneksi lalu
/// pemeriksaan link internal (`is_child_table`).
pub async fn validate_links_table_fieldnames<H: FieldsHost>(
    ctx: &mut Ctx,
    meta: &H,
) -> FrappeResult<()> {
    if meta.links().is_empty() {
        return Ok(());
    }
    let names = fieldname_list(meta);
    let host = meta.host_name().map(str::to_owned);
    let links: Vec<Row> = meta.links().iter().map(|l| l.values().clone()).collect();
    for (i, link) in links.iter().enumerate() {
        let index = i + 1;
        test_connection_query(
            ctx,
            &s(link, "link_doctype"),
            &s(link, "link_fieldname"),
            index,
        )
        .await?;
        let mut field_exists = None;
        if truthy(link, "is_child_table")
            && truthy(link, "parent_doctype")
            && truthy(link, "table_fieldname")
        {
            let parent = s(link, "parent_doctype");
            let table_fieldname = s(link, "table_fieldname");
            field_exists = Some(if host.as_deref() == Some(parent.as_str()) {
                in_list(&names, &table_fieldname)
            } else {
                karat_meta::get_meta(ctx, &parent)
                    .await?
                    .has_field(&table_fieldname)
            });
        }
        lift(ctx, link_row_check(index, link, field_exists))?;
    }
    Ok(())
}

/// `doctype.py:validate_fields_for_doctype(doctype)`: `frappe.get_meta(doctype, cached=False)`, lalu
/// [`validate_links_table_fieldnames`] dan [`validate_fields`] atas salinan meta itu.
pub async fn validate_fields_for_doctype(ctx: &mut Ctx, doctype: &str) -> FrappeResult<()> {
    let meta = karat_meta::get_meta_uncached(ctx, doctype).await?;
    let mut meta = DocMeta::clone(&meta);
    validate_links_table_fieldnames(ctx, &meta).await?;
    validate_fields(ctx, &mut meta).await
}

// --- Pendamping ---

/// `doctype.py:validate_decimal_length(df, old_df=None)`: `length` Currency/Float/Percent yang diubah harus di antara
/// `DEFAULT_DECIMAL_LENGTH` (21) dan `MAX_DECIMAL_LENGTH` (65). `df`/`old_df`: atribut field (Custom Field,
/// `frappe._dict(df.as_dict(), length=value)` Property Setter, baris Customize Form Field).
pub fn validate_decimal_length(df: &Row, old_df: Option<&Row>) -> Result<(), Fail> {
    let decimal = text(df, "fieldtype").is_some_and(|ft| CONFIGURABLE_DECIMAL_TYPES.contains(&ft));
    if !decimal || cint(df, "length") == 0 {
        return Ok(());
    }
    if let Some(old) = old_df
        && py_eq_opt(get(old, "fieldtype"), get(df, "fieldtype"))
        && cint(old, "length") == cint(df, "length")
    {
        return Ok(());
    }
    let length = cint(df, "length");
    if !(DEFAULT_DECIMAL_LENGTH..=MAX_DECIMAL_LENGTH).contains(&length) {
        return Err(Fail::titled(
            format!(
                "Length of {} must be between {DEFAULT_DECIMAL_LENGTH} and {MAX_DECIMAL_LENGTH}",
                bold(&label_or_fieldname(df))
            ),
            "Invalid Length",
        ));
    }
    Ok(())
}

/// `dt.get("fields", {"fieldname": value})` tidak kosong.
fn doc_has_field(dt: &Document, value: &str) -> bool {
    !filter_by_fieldname(FieldsHost::rows(dt), value).is_empty()
}

/// Bagian murni `validate_series` sebelum query seri: `autoname` efektif (argumen atau `dt.autoname`), mutasi
/// `dt.autoname = "naming_series:"` dan `df.unique = 1` untuk `field:<fieldname>`. Mengembalikan prefix seri yang
/// harus dicek di `tabDocType` (`None` bila autoname bukan pola seri).
fn series_pre(dt: &mut Document, autoname: Option<&str>) -> Result<Option<String>, Fail> {
    let dt_autoname = dt
        .fields
        .get("autoname")
        .and_then(pyval::as_str)
        .map(str::to_owned);
    let autoname = autoname
        .filter(|a| !a.is_empty())
        .map(str::to_owned)
        .or_else(|| dt_autoname.clone().filter(|a| !a.is_empty()));
    if autoname.is_none() && doc_has_field(dt, "naming_series") {
        dt.set("autoname", "naming_series:");
    } else if dt_autoname
        .as_deref()
        .is_some_and(|a| !a.is_empty() && a.starts_with("naming_series:"))
    {
        // `dt.autoname.split("naming_series:", 1)[0] or "naming_series"`: bagian sebelum awalan selalu kosong.
        let fieldname = "naming_series";
        if !doc_has_field(dt, fieldname) {
            return Err(Fail::titled(
                format!(
                    "Fieldname called {} must exist to enable autonaming",
                    bold(fieldname)
                ),
                "Field Missing",
            ));
        }
    }
    let Some(autoname) = autoname else {
        return Ok(None);
    };
    if let Some(rest) = autoname.strip_prefix("field:") {
        let field = rest.split(':').next().unwrap_or_default();
        let rows = match dt.children.get_mut("fields") {
            Some(rows) => rows.as_mut_slice(),
            None => Default::default(),
        };
        let pos = rows
            .iter()
            .position(|df| text(&df.fields, "fieldname") == Some(field));
        match (field.is_empty(), pos) {
            (false, Some(p)) => {
                if let Some(df) = rows.get_mut(p) {
                    df.set("unique", 1i64);
                }
            }
            _ => {
                return Err(Fail::throw(format!(
                    "Invalid fieldname '{field}' in autoname"
                )));
            }
        }
    }
    let lower = autoname.to_lowercase();
    let is_series = !autoname.starts_with("field:")
        && !autoname.starts_with("eval:")
        && lower != "prompt"
        && lower != "hash"
        && !autoname.starts_with("naming_series:")
        && !autoname.starts_with("format:");
    Ok(is_series.then(|| autoname.split('.').next().unwrap_or_default().to_owned()))
}

/// `doctype.py:validate_series(dt, autoname=None, name=None)`: `dt` dokumen DocType atau Customize Form (child
/// `fields`). Prefix seri yang sudah dipakai DocType lain (`autoname LIKE CONCAT(prefix, '.%')`, tanpa escape
/// wildcard seperti upstream) ditolak; lalu `validate_empty_name`.
pub async fn validate_series(
    ctx: &mut Ctx,
    dt: &mut Document,
    autoname: Option<&str>,
    name: Option<&str>,
) -> FrappeResult<()> {
    let effective = autoname
        .filter(|a| !a.is_empty())
        .map(str::to_owned)
        .or_else(|| {
            dt.fields
                .get("autoname")
                .and_then(pyval::as_str)
                .filter(|a| !a.is_empty())
                .map(str::to_owned)
        });
    let name = name
        .filter(|n| !n.is_empty())
        .map(str::to_owned)
        .or_else(|| dt.name().map(str::to_owned));
    let prefix = lift(ctx, series_pre(dt, autoname))?;
    if let Some(prefix) = prefix {
        let used_in = karat_db::sql(
            &mut ctx.db,
            "SELECT `name` FROM `tabDocType` WHERE `autoname` LIKE CONCAT(?, '.%') AND `name` <> ?",
            &[
                Value::from(prefix.as_str()),
                name.as_deref().map_or(Value::Null, Value::from),
            ],
        )
        .await?;
        if let Some(first) = used_in.first().and_then(|r| r.values().next()) {
            return lift(
                ctx,
                Err(Fail::throw(format!(
                    "Series {prefix} already used in {}",
                    py_str(Some(first))
                ))),
            );
        }
    }
    validate_empty_name(ctx, dt, effective.as_deref()).await
}

/// `doctype.py:validate_empty_name(dt, autoname)`: DocType tanpa autoname (bukan Single/child) yang controller-nya
/// tidak punya atribut `autoname` diberi toast kuning "Warning: Naming is not set". Kelas controller dari manifest
/// `dir()` ([`controller_dir`]); DocType di luar manifest (kustom, fixture `pass`, atau belum ada) memakai
/// `Document`/`NestedSet` yang tidak punya `autoname`.
async fn validate_empty_name(
    ctx: &mut Ctx,
    dt: &Document,
    autoname: Option<&str>,
) -> FrappeResult<()> {
    if dt.doctype == "Customize Form" {
        return Ok(());
    }
    let single_or_table =
        value_truthy(dt.fields.get("issingle")) || value_truthy(dt.fields.get("istable"));
    if autoname.is_some() || single_or_table {
        return Ok(());
    }
    let has_autoname = dt
        .name()
        .and_then(|n| dir_manifest().ok()?.doctypes.get(n))
        .is_some_and(|e| {
            e.error.is_none()
                && (e.delta.contains_key("autoname") || e.class_attrs.contains("autoname"))
        });
    if !has_autoname {
        ctx.msgprint(
            MsgPrint::new("Warning: Naming is not set")
                .indicator("yellow")
                .alert(),
        )?;
    }
    Ok(())
}

/// `doctype.py:validate_autoincrement_autoname(dt)`: `dt` dokumen DocType (dengan `doc_before_save`) atau Customize
/// Form (autoname sebelum simpan dari Property Setter `autoname`, lalu `tabDocType`). Peralihan ke/dari
/// `autoincrement` hanya boleh di DocType tanpa data; `Ok(true)` = kolom `name` perlu diubah tipenya.
pub async fn validate_autoincrement_autoname(
    ctx: &mut Ctx,
    dt: &Document,
    doc_before_save: Option<&Document>,
) -> FrappeResult<bool> {
    if crate::child::is_new(dt) {
        return Ok(false);
    }
    let customize_form = dt.doctype == "Customize Form";
    let before: Option<Value> = if customize_form {
        let doc_type = dt.fields.get("doc_type").map_or(Json::Null, Value::to_json);
        let filters = json!({"doc_type": doc_type, "property": "autoname"});
        let ps = db_get_value(ctx, "Property Setter", &filters, "value").await?;
        if value_truthy(ps.as_ref()) {
            ps
        } else {
            let v = db_get_value(ctx, "DocType", &doc_type, "autoname").await?;
            Some(if value_truthy(v.as_ref()) {
                v.unwrap_or(Value::Null)
            } else {
                Value::Str(String::new())
            })
        }
    } else {
        // `getattr(dt.get_doc_before_save(), "autoname", "")`.
        Some(match doc_before_save {
            None => Value::Str(String::new()),
            Some(b) => b.fields.get("autoname").cloned().unwrap_or(Value::Null),
        })
    };
    let before_is_ai = before.as_ref().and_then(pyval::as_str) == Some("autoincrement");
    let is_ai = dt.fields.get("autoname").and_then(pyval::as_str) == Some("autoincrement");
    if is_ai == before_is_ai {
        return Ok(false);
    }
    if customize_form {
        return lift(
            ctx,
            Err(Fail::throw(
                "Cannot change to/from autoincrement autoname in Customize Form",
            )),
        );
    }
    let name = dt.name().unwrap_or("None").to_owned();
    if karat_meta::get_meta(ctx, &name).await?.issingle() {
        return Ok(false);
    }
    let rows = run_list(
        &mut CtxEnv::new(ctx),
        &name,
        ExecuteArgs::new().set("limit", json!(1)),
    )
    .await
    .map_err(FrappeError::from)?;
    if rows.is_empty() {
        return Ok(true);
    }
    lift(
        ctx,
        Err(Fail::throw(
            "Can only change to/from Autoincrement naming rule when there is no data in the doctype",
        )),
    )
}

/// `frappe.db.get_value(doctype, filters, fieldname)` satu kolom.
async fn db_get_value(
    ctx: &mut Ctx,
    doctype: &str,
    filters: &Json,
    fieldname: &str,
) -> FrappeResult<Option<Value>> {
    let mut log = Vec::new();
    let res = {
        let mut env = CtxEnv::new(ctx);
        dbutil::get_value(
            &mut env,
            doctype,
            Some(filters),
            &Json::String(fieldname.to_owned()),
            &ValuesOpts::default(),
            &mut log,
        )
        .await
    };
    ctx.debug_log.extend(log);
    Ok(match res? {
        Some(OneValue::Scalar(v)) => Some(v),
        _ => None,
    })
}

/// `doctype.py:get_field(doc, fieldname)`: baris `doc.fields` pertama yang `fieldname == fieldname` (`None` cocok
/// dengan fieldname `None`).
fn get_field<'a>(doc: &'a Document, fieldname: Option<&Value>) -> Option<&'a Row> {
    FieldsHost::rows(doc)
        .iter()
        .map(|r| &r.fields)
        .find(|r| py_eq_opt(get(r, "fieldname"), fieldname))
}

/// `doc.<key> = doc.<key>.strip() if doc.<key> else None`.
fn strip_or_none(doc: &mut Document, key: &str) -> Option<Value> {
    let v = if value_truthy(doc.fields.get(key)) {
        doc.fields
            .get(key)
            .and_then(pyval::as_str)
            .map_or(Value::Null, |s| Value::Str(py_strip(s).to_owned()))
    } else {
        Value::Null
    };
    doc.fields.insert(key.to_owned(), v.clone());
    (!matches!(v, Value::Null)).then_some(v)
}

/// `doctype.py:check_email_append_to(doc)` (DocType atau Customize Form): Subject Field dan Sender Field dipangkas
/// lalu harus field yang sesuai. Sender Field kosong -> `AttributeError` upstream (`None.options`).
pub fn check_email_append_to(doc: &mut Document) -> Result<(), Fail> {
    if !value_truthy(doc.fields.get("email_append_to")) {
        return Ok(());
    }
    let subject = strip_or_none(doc, "subject_field");
    let subject_row = get_field(doc, subject.as_ref());
    if value_truthy(subject.as_ref()) && subject_row.is_none() {
        return Err(Fail::throw(
            "Select a valid Subject field for creating documents from Email",
        ));
    }
    if let Some(r) = subject_row
        && !text(r, "fieldtype").is_some_and(|ft| SUBJECT_FIELDTYPES.contains(&ft))
    {
        return Err(Fail::throw(
            "Subject Field type should be Data, Text, Long Text, Small Text, Text Editor",
        ));
    }
    let sender = strip_or_none(doc, "sender_field");
    let sender_row = get_field(doc, sender.as_ref());
    if value_truthy(sender.as_ref()) && sender_row.is_none() {
        return Err(Fail::throw(
            "Select a valid Sender Field for creating documents from Email",
        ));
    }
    let Some(r) = sender_row else {
        return Err(Fail::raise(
            ExcType::AttributeError,
            "'NoneType' object has no attribute 'options'",
        ));
    };
    if text(r, "options") != Some("Email") {
        return Err(Fail::throw("Sender Field should have Email in options"));
    }
    Ok(())
}

// --- check_fieldname_conflicts: manifest atribut kelas dir() ---

/// Klasifikasi satu nama `dir(cls)` (`gen_core_controllers.py:classify`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// `property`/`cached_property`.
    Property,
    /// `callable(getattr(cls, x))`, bukan property.
    Callable,
    /// Ada tetapi bukan keduanya (delta `"-"`), atau tidak ada.
    Neither,
    /// `getattr` melempar saat manifest dibangkitkan (`"?"`): Karat fail-closed.
    Unknown,
}

fn kind_of(code: &str) -> Kind {
    match code {
        "p" => Kind::Property,
        "c" => Kind::Callable,
        "-" => Kind::Neither,
        _ => Kind::Unknown,
    }
}

/// Satu DocType di manifest: `dir_delta`, `dir_init_attrs`, `dir_error`, nama `class_attrs`.
#[derive(Debug, Default)]
struct DirEntry {
    delta: BTreeMap<String, Kind>,
    init_attrs: Vec<String>,
    error: Option<String>,
    class_attrs: HashSet<String>,
}

/// Kunci `dir_*` manifest controller inti (`data/core_controllers.v16.63.1.json`, M5 S13).
#[derive(Debug, Default)]
struct DirManifest {
    base: HashMap<String, Kind>,
    nested_delta: BTreeMap<String, Kind>,
    nested_init: Vec<String>,
    doctypes: HashMap<String, DirEntry>,
}

fn str_vec(v: Option<&Json>) -> Vec<String> {
    v.and_then(Json::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Json::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

fn kind_map(v: Option<&Json>) -> Result<BTreeMap<String, Kind>, String> {
    let Some(m) = v else {
        return Ok(BTreeMap::new());
    };
    let m = m.as_object().ok_or("delta bukan objek")?;
    m.iter()
        .map(|(k, c)| {
            c.as_str()
                .map(|c| (k.clone(), kind_of(c)))
                .ok_or_else(|| format!("{k}: klasifikasi bukan string"))
        })
        .collect()
}

fn parse_dir_manifest(raw: &str) -> Result<DirManifest, String> {
    let root: Json = serde_json::from_str(raw).map_err(|e| e.to_string())?;
    let base = root
        .pointer("/dir_base/Document")
        .ok_or("manifest tanpa dir_base.Document")?;
    let mut out = DirManifest::default();
    for (key, kind) in [
        ("properties", Kind::Property),
        ("callables", Kind::Callable),
        ("unknown", Kind::Unknown),
    ] {
        for name in str_vec(base.get(key)) {
            out.base.insert(name, kind);
        }
    }
    out.nested_delta = kind_map(root.pointer("/dir_base/NestedSet/delta"))?;
    out.nested_init = str_vec(root.pointer("/dir_base/NestedSet/init_attrs"));
    let dts = root
        .get("doctypes")
        .and_then(Json::as_object)
        .ok_or("manifest tanpa doctypes")?;
    for (name, e) in dts {
        let entry = DirEntry {
            delta: kind_map(e.get("dir_delta")).map_err(|m| format!("{name}: {m}"))?,
            init_attrs: str_vec(e.get("dir_init_attrs")),
            error: e.get("dir_error").and_then(Json::as_str).map(str::to_owned),
            class_attrs: e
                .get("class_attrs")
                .and_then(Json::as_object)
                .map(|m| m.keys().cloned().collect())
                .unwrap_or_default(),
        };
        out.doctypes.insert(name.clone(), entry);
    }
    Ok(out)
}

fn dir_manifest() -> Result<&'static DirManifest, FrappeError> {
    static M: OnceLock<Result<DirManifest, String>> = OnceLock::new();
    M.get_or_init(|| parse_dir_manifest(crate::controller::CORE_MANIFEST_JSON))
        .as_ref()
        .map_err(|e| FrappeError::internal(format!("manifest dir() controller rusak: {e}")))
}

/// Kelas controller `get_controller(dt)` sebagai delta terhadap `Document` beserta atribut instans
/// `__init__`/`__setup__`.
struct ControllerDir<'m> {
    delta: Option<&'m BTreeMap<String, Kind>>,
    init_attrs: &'m [String],
}

/// `frappe.model.base_document.import_controller(dt)`: DocType inti dari manifest; DocType kustom `Document` atau
/// `NestedSet` (`is_tree`); DocType app fixture (`Karat Fixtures`, `V4`, `V5`: kelas `pass`, sama dengan aturan
/// `Plain` [`crate::controller::ControllerRegistry::status`]) `Document`. Selain itu (modul gagal di-import saat
/// manifest dibangkitkan, atau app lain) tidak dikenal: error internal, bukan tebakan.
fn controller_dir<'m>(
    meta: &DocMeta,
    m: &'m DirManifest,
) -> Result<ControllerDir<'m>, FrappeError> {
    static NONE: Vec<String> = Vec::new();
    if let Some(e) = m.doctypes.get(&meta.name) {
        if let Some(err) = &e.error {
            return Err(FrappeError::internal(format!(
                "atribut kelas controller {} tidak ada di manifest dir() ({err})",
                meta.name
            )));
        }
        return Ok(ControllerDir {
            delta: Some(&e.delta),
            init_attrs: &e.init_attrs,
        });
    }
    if meta.custom() {
        return Ok(if meta.truthy("is_tree") {
            ControllerDir {
                delta: Some(&m.nested_delta),
                init_attrs: &m.nested_init,
            }
        } else {
            ControllerDir {
                delta: None,
                init_attrs: &NONE,
            }
        });
    }
    if matches!(
        meta.module(),
        Some("Karat Fixtures" | "Karat Fixtures V4" | "Karat Fixtures V5")
    ) {
        return Ok(ControllerDir {
            delta: None,
            init_attrs: &NONE,
        });
    }
    Err(FrappeError::internal(format!(
        "kelas controller {} (modul {}) tidak dikenal manifest dir()",
        meta.name,
        meta.module().unwrap_or("None")
    )))
}

/// Inti `check_fieldname_conflicts`: `fieldname` ada di `property_list` (property kelas, termasuk property field
/// Table virtual dari `_update_computed_ct_props`) atau `method_list` (callable kelas yang tidak tertutup atribut
/// instans `frappe.get_doc({"doctype": dt})`: `doctype`, `name`, `flags`, `dont_update_if_missing`, `docstatus`,
/// `idx`, kolom valid bernilai `None`, field Table non-computed `[]`, atribut `__init__`/`__setup__`).
fn fieldname_conflicts(
    meta: &DocMeta,
    m: &DirManifest,
    fieldname: &str,
) -> Result<bool, FrappeError> {
    let cls = controller_dir(meta, m)?;
    let kind = match cls.delta.and_then(|d| d.get(fieldname)) {
        Some(k) => *k,
        None => m.base.get(fieldname).copied().unwrap_or(Kind::Neither),
    };
    if kind == Kind::Unknown {
        return Err(FrappeError::internal(format!(
            "klasifikasi atribut {fieldname} kelas controller {} tidak diketahui manifest dir()",
            meta.name
        )));
    }
    let virtual_table_prop = !DOCTYPES_FOR_DOCTYPE.contains(&meta.name.as_str())
        && meta
            .table_fields(true)
            .iter()
            .any(|df| df.truthy("is_virtual") && df.fieldname() == Some(fieldname));
    if kind == Kind::Property || virtual_table_prop {
        return Ok(true);
    }
    if kind != Kind::Callable {
        return Ok(false);
    }
    let shadowed = [
        "doctype",
        "name",
        "flags",
        "dont_update_if_missing",
        "docstatus",
        "idx",
    ]
    .contains(&fieldname)
        || meta.valid_columns().iter().any(|c| c == fieldname)
        || meta.table_doctypes(false).contains_key(fieldname)
        || cls.init_attrs.iter().any(|a| a == fieldname);
    Ok(!shadowed)
}

/// `doctype.py:check_fieldname_conflicts(docfield)`: fieldname yang bentrok dengan method/property objek controller
/// `docfield.dt` -> "Fieldname {0} conflicting with meta object" (`msgprint` dengan `raise_exception` kecuali field
/// virtual).
pub async fn check_fieldname_conflicts(
    ctx: &mut Ctx,
    dt: &str,
    fieldname: Option<&str>,
    is_virtual: bool,
) -> FrappeResult<()> {
    let meta = karat_meta::get_meta(ctx, dt).await?;
    let Some(fieldname) = fieldname else {
        return Ok(());
    };
    if !fieldname_conflicts(&meta, dir_manifest()?, fieldname)? {
        return Ok(());
    }
    let m = MsgPrint::new(format!(
        "Fieldname {fieldname} conflicting with meta object"
    ));
    if is_virtual {
        ctx.msgprint(m)
    } else {
        Err(ctx.throw_with(m.raise(ExcType::ValidationError)))
    }
}

// --- json.loads Python (bentuk saja) ---

/// `json.loads` CPython (`json/decoder.py`, scanner C `_json.c`) sebatas bentuk yang dibaca
/// `validate_link_filters`: list, teks, atau nilai lain. Menerima `NaN`, `Infinity`, `-Infinity`, surrogate tunggal
/// di escape, dan angka di luar jangkauan f64 seperti CPython; menolak karakter kontrol di string (`strict=True`).
mod py_json {
    use super::{ExcType, Fail};

    /// Bentuk nilai hasil parse.
    #[derive(Debug, Clone, PartialEq)]
    pub enum Shape {
        List(Vec<Shape>),
        Str(String),
        Other,
    }

    /// Batas kedalaman sebelum `RecursionError` (CPython 3.14 memeriksa batas stack C; ambang persisnya bergantung
    /// stack proses, jadi hanya didekati).
    const MAX_DEPTH: usize = 1000;

    /// `Ok(Some(shape))` valid; `Ok(None)` `JSONDecodeError` (`ValueError`); `Err` `RecursionError` (tidak ditangkap
    /// `except (TypeError, ValueError)`).
    pub fn shape(s: &str) -> Result<Option<Shape>, Fail> {
        let mut p = Parser {
            b: s.as_bytes(),
            s,
            i: 0,
        };
        p.ws();
        let v = match p.value(0) {
            Ok(v) => v,
            Err(Stop::Invalid) => return Ok(None),
            Err(Stop::TooDeep(arr)) => {
                let what = if arr { "array" } else { "object" };
                return Err(Fail::raise(
                    ExcType::RecursionError,
                    format!(
                        "maximum recursion depth exceeded while decoding a JSON {what} from a unicode string"
                    ),
                ));
            }
        };
        p.ws();
        Ok((p.i == p.b.len()).then_some(v))
    }

    enum Stop {
        Invalid,
        /// `true` = array.
        TooDeep(bool),
    }

    struct Parser<'a> {
        b: &'a [u8],
        s: &'a str,
        i: usize,
    }

    impl Parser<'_> {
        fn ws(&mut self) {
            while matches!(self.b.get(self.i), Some(b' ' | b'\t' | b'\n' | b'\r')) {
                self.i += 1;
            }
        }

        fn eat(&mut self, lit: &str) -> bool {
            if self.s[self.i..].starts_with(lit) {
                self.i += lit.len();
                true
            } else {
                false
            }
        }

        fn value(&mut self, depth: usize) -> Result<Shape, Stop> {
            match self.b.get(self.i) {
                Some(b'[') => {
                    if depth >= MAX_DEPTH {
                        return Err(Stop::TooDeep(true));
                    }
                    self.i += 1;
                    self.ws();
                    let mut items = Vec::new();
                    if self.b.get(self.i) == Some(&b']') {
                        self.i += 1;
                        return Ok(Shape::List(items));
                    }
                    loop {
                        items.push(self.value(depth + 1)?);
                        self.ws();
                        match self.b.get(self.i) {
                            Some(b',') => {
                                self.i += 1;
                                self.ws();
                            }
                            Some(b']') => {
                                self.i += 1;
                                return Ok(Shape::List(items));
                            }
                            _ => return Err(Stop::Invalid),
                        }
                    }
                }
                Some(b'{') => {
                    if depth >= MAX_DEPTH {
                        return Err(Stop::TooDeep(false));
                    }
                    self.i += 1;
                    self.ws();
                    if self.b.get(self.i) == Some(&b'}') {
                        self.i += 1;
                        return Ok(Shape::Other);
                    }
                    loop {
                        if self.b.get(self.i) != Some(&b'"') {
                            return Err(Stop::Invalid);
                        }
                        self.string()?;
                        self.ws();
                        if self.b.get(self.i) != Some(&b':') {
                            return Err(Stop::Invalid);
                        }
                        self.i += 1;
                        self.ws();
                        self.value(depth + 1)?;
                        self.ws();
                        match self.b.get(self.i) {
                            Some(b',') => {
                                self.i += 1;
                                self.ws();
                            }
                            Some(b'}') => {
                                self.i += 1;
                                return Ok(Shape::Other);
                            }
                            _ => return Err(Stop::Invalid),
                        }
                    }
                }
                Some(b'"') => self.string().map(Shape::Str),
                Some(_) => {
                    if self.eat("null")
                        || self.eat("true")
                        || self.eat("false")
                        || self.eat("NaN")
                        || self.eat("Infinity")
                        || self.eat("-Infinity")
                        || self.number()
                    {
                        Ok(Shape::Other)
                    } else {
                        Err(Stop::Invalid)
                    }
                }
                None => Err(Stop::Invalid),
            }
        }

        /// `-?(0|[1-9][0-9]*)(\.[0-9]+)?([eE][-+]?[0-9]+)?` (digit ASCII); pecahan/eksponen tanpa digit tidak
        /// dikonsumsi (sisa teks lalu gagal di pemanggil, seperti CPython).
        fn number(&mut self) -> bool {
            let start = self.i;
            let mut j = self.i;
            if self.b.get(j) == Some(&b'-') {
                j += 1;
            }
            match self.b.get(j) {
                Some(b'0') => j += 1,
                Some(b'1'..=b'9') => {
                    while self.b.get(j).is_some_and(u8::is_ascii_digit) {
                        j += 1;
                    }
                }
                _ => {
                    self.i = start;
                    return false;
                }
            }
            if self.b.get(j) == Some(&b'.') && self.b.get(j + 1).is_some_and(u8::is_ascii_digit) {
                j += 1;
                while self.b.get(j).is_some_and(u8::is_ascii_digit) {
                    j += 1;
                }
            }
            if matches!(self.b.get(j), Some(b'e' | b'E')) {
                let mut k = j + 1;
                if matches!(self.b.get(k), Some(b'+' | b'-')) {
                    k += 1;
                }
                if self.b.get(k).is_some_and(u8::is_ascii_digit) {
                    while self.b.get(k).is_some_and(u8::is_ascii_digit) {
                        k += 1;
                    }
                    j = k;
                }
            }
            self.i = j;
            true
        }

        /// String JSON (posisi di `"`): escape `\" \\ \/ \b \f \n \r \t \uXXXX`; karakter < U+0020 ditolak.
        fn string(&mut self) -> Result<String, Stop> {
            self.i += 1;
            let mut out = String::new();
            loop {
                let Some(c) = self.s[self.i..].chars().next() else {
                    return Err(Stop::Invalid);
                };
                self.i += c.len_utf8();
                match c {
                    '"' => return Ok(out),
                    '\\' => {
                        let Some(e) = self.b.get(self.i).copied() else {
                            return Err(Stop::Invalid);
                        };
                        self.i += 1;
                        match e {
                            b'"' => out.push('"'),
                            b'\\' => out.push('\\'),
                            b'/' => out.push('/'),
                            b'b' => out.push('\u{8}'),
                            b'f' => out.push('\u{c}'),
                            b'n' => out.push('\n'),
                            b'r' => out.push('\r'),
                            b't' => out.push('\t'),
                            b'u' => {
                                let hex = self.s.get(self.i..self.i + 4).ok_or(Stop::Invalid)?;
                                if !hex.bytes().all(|h| h.is_ascii_hexdigit()) {
                                    return Err(Stop::Invalid);
                                }
                                let cp = u32::from_str_radix(hex, 16).map_err(|_| Stop::Invalid)?;
                                self.i += 4;
                                // Surrogate (berpasangan atau tunggal) diterima CPython; bentuk teksnya tidak
                                // dipakai pemanggil selain perbandingan dengan "File".
                                out.push(char::from_u32(cp).unwrap_or('\u{fffd}'));
                            }
                            _ => return Err(Stop::Invalid),
                        }
                    }
                    c if u32::from(c) < 0x20 => return Err(Stop::Invalid),
                    c => out.push(c),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    fn row(pairs: &[(&str, Value)]) -> Row {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), v.clone()))
            .collect()
    }

    fn st(x: &str) -> Value {
        Value::Str(x.to_owned())
    }

    fn int(i: i64) -> Value {
        Value::Int(i)
    }

    fn field(fieldname: &str, fieldtype: &str, idx: i64, extra: &[(&str, Value)]) -> MetaRow {
        let mut values = row(&[
            ("fieldname", st(fieldname)),
            ("fieldtype", st(fieldtype)),
            (
                "label",
                st(&crate::doctype_validate::tests::label_of(fieldname)),
            ),
            ("idx", int(idx)),
            ("parent", st("KT Uji")),
        ]);
        for (k, v) in extra {
            values.insert((*k).to_owned(), v.clone());
        }
        MetaRow::new("DocField", values)
    }

    fn label_of(fieldname: &str) -> String {
        let mut c = fieldname.chars();
        match c.next() {
            Some(f) => f.to_uppercase().chain(c).collect(),
            None => String::new(),
        }
    }

    fn meta(fields: Vec<MetaRow>, attrs: &[(&str, Value)]) -> DocMeta {
        let mut m = DocMeta::new("KT Uji");
        m.fields = fields;
        for (k, v) in attrs {
            m.attrs.insert((*k).to_owned(), v.clone());
        }
        m
    }

    fn thrown(exc: ExcType, message: &str) -> Fail {
        Fail::Throw {
            exc,
            message: message.to_owned(),
            title: None,
        }
    }

    fn v(message: &str) -> Fail {
        thrown(ExcType::ValidationError, message)
    }

    fn titled(message: &str, title: &'static str) -> Fail {
        Fail::Throw {
            exc: ExcType::ValidationError,
            message: message.to_owned(),
            title: Some(title),
        }
    }

    /// Pemeriksaan 1: `check_illegal_characters` = `validate_column_name` S12 (`InvalidColumnName`, karakter `[\W]` berurutan
    /// dengan duplikat) dan `TypeError` untuk fieldname bukan teks.
    #[test]
    fn p01_check_illegal_characters() {
        assert_eq!(
            check_illegal_characters(Some(&st("kode_1"))).unwrap(),
            "kode_1"
        );
        assert_eq!(
            check_illegal_characters(Some(&st("a-b c-"))).unwrap_err(),
            thrown(
                ExcType::InvalidColumnName,
                "Fieldname <strong>a-b c-</strong> cannot have special characters like \"-\", \" \", \"-\""
            )
        );
        assert_eq!(
            check_illegal_characters(None).unwrap_err(),
            Fail::raise(
                ExcType::TypeError,
                "expected string or bytes-like object, got 'NoneType'"
            )
        );
        assert_eq!(
            check_illegal_characters(Some(&int(5))).unwrap_err(),
            Fail::raise(
                ExcType::TypeError,
                "expected string or bytes-like object, got 'int'"
            )
        );
    }

    /// Pemeriksaan 2: `check_invalid_fieldnames`: `RESERVED_KEYWORDS` (judul "Invalid Fieldname") dan `autoname` di luar DocType/
    /// Customize Form.
    #[test]
    fn p02_check_invalid_fieldnames() {
        assert_eq!(
            check_invalid_fieldnames(Some("KT Uji"), "flags").unwrap_err(),
            titled(
                "<strong>KT Uji</strong>: fieldname cannot be set to reserved keyword <strong>flags</strong>",
                "Invalid Fieldname"
            )
        );
        assert_eq!(
            check_invalid_fieldnames(Some("KT Uji"), "autoname").unwrap_err(),
            titled(
                "<strong>KT Uji</strong>: fieldname cannot be set to reserved field <strong>autoname</strong> in DocType",
                "Invalid Fieldname"
            )
        );
        assert!(check_invalid_fieldnames(Some("DocType"), "autoname").is_ok());
        assert!(check_invalid_fieldnames(Some("Customize Form"), "autoname").is_ok());
        assert!(check_invalid_fieldnames(Some("KT Uji"), "meta_x").is_ok());
        // `meta` termasuk RESERVED_KEYWORDS (CACHED_PROPERTIES).
        assert!(
            check_invalid_fieldnames(None, "meta")
                .unwrap_err()
                .message()
                .starts_with("<strong>None</strong>")
        );
    }

    /// Pemeriksaan 3: `check_fieldname_length`: 64 code point lolos, 65 ditolak.
    #[test]
    fn p03_check_fieldname_length() {
        let ok = "é".repeat(64);
        assert!(check_fieldname_length(&ok).is_ok());
        let long = "a".repeat(65);
        assert_eq!(
            check_fieldname_length(&long).unwrap_err(),
            v(&format!("Fieldname is limited to 64 characters ({long})"))
        );
    }

    /// Pemeriksaan 4: `check_hidden_and_mandatory` (`HiddenAndMandatoryWithoutDefaultError`, label `None` -> "None").
    #[test]
    fn p04_check_hidden_and_mandatory() {
        let d = row(&[
            ("hidden", int(1)),
            ("reqd", int(1)),
            ("label", Value::Null),
            ("idx", int(3)),
        ]);
        assert_eq!(
            check_hidden_and_mandatory("KT Uji", &d).unwrap_err(),
            thrown(
                ExcType::HiddenAndMandatoryWithoutDefaultError,
                "KT Uji: Field None in row 3 cannot be hidden and mandatory without default"
            )
        );
        let with_default = row(&[("hidden", int(1)), ("reqd", int(1)), ("default", st("x"))]);
        assert!(check_hidden_and_mandatory("KT Uji", &with_default).is_ok());
    }

    /// Pemeriksaan 5: `check_unique_and_text`: fieldtype yang tidak boleh unik, Single mereset `unique`/`search_index`, virtual
    /// dilewati, teks ber-index ditolak (tanpa spasi sesudah titik dua, seperti upstream).
    #[test]
    fn p05_check_unique_and_text() {
        let mut d = row(&[
            ("fieldtype", st("Text")),
            ("label", st("Catatan")),
            ("unique", int(1)),
        ]);
        assert_eq!(
            unique_and_text_pre("KT Uji", &mut d, false, false).unwrap_err(),
            thrown(
                ExcType::NonUniqueError,
                "KT Uji: Fieldtype Text for Catatan cannot be unique"
            )
        );
        let mut single = d.clone();
        assert!(!unique_and_text_pre("KT Uji", &mut single, false, true).unwrap());
        assert_eq!(single.get("unique"), Some(&int(0)));
        assert_eq!(single.get("search_index"), Some(&int(0)));
        assert!(!unique_and_text_pre("KT Uji", &mut d.clone(), true, false).unwrap());
        let mut data = row(&[("fieldtype", st("Data")), ("unique", int(1))]);
        assert!(unique_and_text_pre("KT Uji", &mut data, false, false).unwrap());
        let mut local = row(&[
            ("fieldtype", st("Int")),
            ("unique", int(1)),
            ("__islocal", int(1)),
        ]);
        assert!(!unique_and_text_pre("KT Uji", &mut local, false, false).unwrap());
        let idx = row(&[
            ("fieldtype", st("Code")),
            ("label", st("Kode")),
            ("search_index", int(1)),
        ]);
        assert_eq!(
            unique_and_text_post("KT Uji", &idx, false).unwrap_err(),
            thrown(
                ExcType::CannotIndexedError,
                "KT Uji:Fieldtype Code for Kode cannot be indexed"
            )
        );
        assert!(unique_and_text_post("KT Uji", &idx, true).is_ok());
    }

    /// Pemeriksaan 7: `scrub_options_in_select`: baris dipangkas, kosong dibuang kecuali baris pertama; bukan Select tidak
    /// diubah.
    #[test]
    fn p07_scrub_options_in_select() {
        let mut d = row(&[
            ("fieldtype", st("Select")),
            ("options", st("\n  A \n\n B\u{1c}\n ")),
        ]);
        scrub_options_in_select(&mut d);
        assert_eq!(d.get("options"), Some(&st("\nA\nB")));
        let mut data = row(&[("fieldtype", st("Data")), ("options", st(" Email "))]);
        scrub_options_in_select(&mut data);
        assert_eq!(data.get("options"), Some(&st(" Email ")));
    }

    /// Pemeriksaan 8: `validate_fetch_from`: dipangkas, rujukan diri ditolak (judul "Recursive Fetch From").
    #[test]
    fn p08_validate_fetch_from() {
        let mut d = row(&[
            ("fieldname", st("kode")),
            ("label", st("Kode")),
            ("fetch_from", st("  link.x ")),
        ]);
        validate_fetch_from(&mut d).unwrap();
        assert_eq!(d.get("fetch_from"), Some(&st("link.x")));
        let mut own = row(&[
            ("fieldname", st("kode")),
            ("label", st("Kode")),
            ("fetch_from", st("kode.nama")),
        ]);
        assert_eq!(
            validate_fetch_from(&mut own).unwrap_err(),
            titled(
                "Kode contains an invalid Fetch From expression, Fetch From can't be self-referential.",
                "Recursive Fetch From"
            )
        );
        let mut nodot = row(&[("fieldname", st("kode")), ("fetch_from", st(" kode "))]);
        assert!(validate_fetch_from(&mut nodot).is_ok());
        assert_eq!(nodot.get("fetch_from"), Some(&st("kode")));
    }

    /// Pemeriksaan 9: `validate_data_field_type`: hanya alert (tanpa exception), teks HTML persis.
    #[test]
    fn p09_validate_data_field_type() {
        let d = row(&[
            ("fieldtype", st("Data")),
            ("label", st("Surel")),
            ("options", st("Mail")),
        ]);
        let mp = validate_data_field_type(&d).unwrap();
        // Teks argumen `msgprint` persis upstream (`<li>` terakhir tanpa penutup) ...
        assert_eq!(
            mp.message_text(),
            "<strong>Surel</strong> is an invalid Data field.<br><br>Only Options allowed for Data field are:<br>\
             <ul><li>Email</li><li>Name</li><li>Phone</li><li>URL</li><li>Barcode</li><li>IBAN</ul>"
        );
        // ... lalu `clean_html` `msgprint` (nh3/ammonia) menutup `<li>` di entri `message_log`.
        let m = mp.build();
        assert_eq!(
            m.message,
            Json::String(
                "<strong>Surel</strong> is an invalid Data field.<br><br>Only Options allowed for Data field are:<br>\
                 <ul><li>Email</li><li>Name</li><li>Phone</li><li>URL</li><li>Barcode</li><li>IBAN</li></ul>"
                    .into()
            )
        );
        assert_eq!(m.title, "Invalid Data Field");
        assert!(m.alert && !m.raise_exception && m.indicator.is_none());
        for ok in [
            row(&[("fieldtype", st("Data")), ("options", st("Email"))]),
            row(&[
                ("fieldtype", st("Data")),
                ("options", st("Mail")),
                ("is_virtual", int(1)),
            ]),
            row(&[
                ("fieldtype", st("Data")),
                ("options", st("Mail")),
                ("oldfieldtype", st("Select")),
            ]),
            row(&[("fieldtype", st("Link")), ("options", st("Mail"))]),
        ] {
            assert!(validate_data_field_type(&ok).is_none(), "{ok:?}");
        }
        let old_data = row(&[
            ("fieldtype", st("Data")),
            ("options", st("Mail")),
            ("oldfieldtype", st("Data")),
        ]);
        assert!(validate_data_field_type(&old_data).is_some());
    }

    /// Pemeriksaan 10: `check_decimal_config`: presisi > length.
    #[test]
    fn p10_check_decimal_config() {
        let d = row(&[
            ("fieldtype", st("Float")),
            ("label", st("Nilai")),
            ("length", int(5)),
            ("precision", st("6")),
        ]);
        assert_eq!(
            check_decimal_config(&d).unwrap_err(),
            v("Precision (6) for <strong>Nilai</strong> cannot be greater than its length (5).")
        );
        let ok = row(&[
            ("fieldtype", st("Float")),
            ("length", int(5)),
            ("precision", st("5")),
        ]);
        assert!(check_decimal_config(&ok).is_ok());
        let int_field = row(&[
            ("fieldtype", st("Int")),
            ("length", int(1)),
            ("precision", st("6")),
        ]);
        assert!(check_decimal_config(&int_field).is_ok());
    }

    /// Pemeriksaan 11: `validate_link_filters`: JSON tidak valid, bentuk bukan list empat elemen, Attachment Gallery bukan File;
    /// `NaN`/`Infinity` diterima seperti `json.loads`.
    #[test]
    fn p11_validate_link_filters() {
        let f = |lf: Value, ft: &str| {
            validate_link_filters(&row(&[
                ("fieldtype", st(ft)),
                ("label", Value::Null),
                ("fieldname", st("pelanggan")),
                ("link_filters", lf),
            ]))
        };
        assert_eq!(
            f(st("[["), "Link").unwrap_err(),
            v("Invalid Filters for field <strong>pelanggan</strong>. Filters must be valid JSON.")
        );
        assert_eq!(
            f(int(3), "Link").unwrap_err(),
            v("Invalid Filters for field <strong>pelanggan</strong>. Filters must be valid JSON.")
        );
        let shape = "Invalid Filters for field <strong>pelanggan</strong>. Filters must be a list of filters, where each \
                     filter is a list with four values: doctype, fieldname, operator, and value.";
        assert_eq!(f(st("{}"), "Link").unwrap_err(), v(shape));
        assert_eq!(f(st("[[1, 2, 3]]"), "Link").unwrap_err(), v(shape));
        assert!(f(st(r#"[["KT", "a", "=", NaN]]"#), "Link").is_ok());
        assert!(
            f(
                st(r#" [["KT", "a", "=", -Infinity], ["KT","b","in",[1e999]]] "#),
                "Link"
            )
            .is_ok()
        );
        assert!(f(st(""), "Link").is_ok());
        assert_eq!(
            f(
                st(r#"[["File", "a", "=", 1], ["User", "b", "=", 2]]"#),
                "Attachment Gallery"
            )
            .unwrap_err(),
            v("Attachment Gallery filters must target File.")
        );
        assert!(f(st(r#"[["File", "a", "=", 1]]"#), "Attachment Gallery").is_ok());
        assert_eq!(
            f(st("[01]"), "Link").unwrap_err().message(),
            v("Invalid Filters for field <strong>pelanggan</strong>. Filters must be valid JSON.")
                .message()
        );
        let deep = format!("{}{}", "[".repeat(1001), "]".repeat(1001));
        assert_eq!(
            f(st(&deep), "Link").unwrap_err().exc_type(),
            ExcType::RecursionError
        );
    }

    /// Pemeriksaan 12: `check_unique_fieldname` (`UniqueFieldnameError`, `str(idx)` semua baris).
    #[test]
    fn p12_check_unique_fieldname() {
        let rows = vec![
            field("kode", "Data", 1, &[]),
            field("nama", "Data", 2, &[]),
            field("kode", "Int", 7, &[]),
        ];
        assert_eq!(
            check_unique_fieldname("KT Uji", "kode", &rows).unwrap_err(),
            thrown(
                ExcType::UniqueFieldnameError,
                "KT Uji: Fieldname kode appears multiple times in rows 1, 7"
            )
        );
        assert!(check_unique_fieldname("KT Uji", "nama", &rows).is_ok());
    }

    /// Pemeriksaan 13: `check_link_table_options`: opsi wajib, `[Select]`/DocType induk dilewati, tidak ada, beda huruf.
    #[test]
    fn p13_check_link_table_options() {
        let no_opt = row(&[
            ("fieldtype", st("Table")),
            ("label", st("Baris")),
            ("idx", int(4)),
        ]);
        assert_eq!(
            link_table_options_pre("KT Uji", &no_opt).unwrap_err(),
            thrown(
                ExcType::DoctypeLinkError,
                "KT Uji: Options required for Link or Table type field Baris in row 4"
            )
        );
        let select = row(&[("fieldtype", st("Link")), ("options", st("[Select]"))]);
        assert_eq!(link_table_options_pre("KT Uji", &select).unwrap(), None);
        let own = row(&[
            ("fieldtype", st("Link")),
            ("options", st("KT Uji")),
            ("parent", st("KT Uji")),
        ]);
        assert_eq!(link_table_options_pre("KT Uji", &own).unwrap(), None);
        let d = row(&[
            ("fieldtype", st("Link")),
            ("options", st("kt simple")),
            ("label", st("Rujukan")),
            ("idx", int(2)),
        ]);
        assert_eq!(
            link_table_options_pre("KT Uji", &d).unwrap().as_deref(),
            Some("kt simple")
        );
        assert_eq!(
            link_table_options_post("KT Uji", &d, "kt simple", None).unwrap_err(),
            thrown(
                ExcType::WrongOptionsDoctypeLinkError,
                "KT Uji: Options must be a valid DocType for field Rujukan in row 2"
            )
        );
        assert_eq!(
            link_table_options_post("KT Uji", &d, "kt simple", Some("KT Simple")).unwrap_err(),
            thrown(
                ExcType::DoctypeLinkError,
                "KT Uji: Options kt simple must be the same as doctype name KT Simple for the field Rujukan"
            )
        );
        assert!(link_table_options_post("KT Uji", &d, "KT Simple", Some("KT Simple")).is_ok());
        assert!(
            link_table_options_pre("KT Uji", &row(&[("fieldtype", st("Data"))]))
                .unwrap()
                .is_none()
        );
    }

    /// Pemeriksaan 14: `check_illegal_mandatory`: no-value bukan Table yang `reqd`.
    #[test]
    fn p14_check_illegal_mandatory() {
        let d = row(&[
            ("fieldtype", st("Section Break")),
            ("label", st("Bagian")),
            ("reqd", int(1)),
        ]);
        assert_eq!(
            check_illegal_mandatory("KT Uji", &d).unwrap_err(),
            thrown(
                ExcType::IllegalMandatoryError,
                "KT Uji: Field Bagian of type Section Break cannot be mandatory"
            )
        );
        let table = row(&[("fieldtype", st("Table")), ("reqd", int(1))]);
        assert!(check_illegal_mandatory("KT Uji", &table).is_ok());
    }

    /// Pemeriksaan 15: `check_dynamic_link_options`.
    #[test]
    fn p15_check_dynamic_link_options() {
        let rows = vec![
            field("ref_type", "Link", 1, &[("options", st("DocType"))]),
            field("ref_sel", "Select", 2, &[]),
            field("ref_bad", "Link", 3, &[("options", st("User"))]),
        ];
        let msg = "Options 'Dynamic Link' type of field must point to another Link Field with options as 'DocType'";
        for (opt, ok) in [
            ("ref_type", true),
            ("ref_sel", true),
            ("ref_bad", false),
            ("tidak_ada", false),
        ] {
            let d = row(&[("fieldtype", st("Dynamic Link")), ("options", st(opt))]);
            assert_eq!(check_dynamic_link_options(&d, &rows).is_ok(), ok, "{opt}");
            if !ok {
                assert_eq!(check_dynamic_link_options(&d, &rows).unwrap_err(), v(msg));
            }
        }
    }

    /// Pemeriksaan 16: `check_in_list_view` (child table: "In Grid View", Button/HTML boleh) dan 17. `check_in_global_search`.
    #[test]
    fn p16_p17_list_view_dan_global_search() {
        let d = row(&[
            ("fieldtype", st("HTML")),
            ("in_list_view", int(1)),
            ("in_global_search", int(1)),
            ("idx", int(5)),
        ]);
        assert_eq!(
            check_in_list_view(false, &d, &not_allowed_in_list_view(false)).unwrap_err(),
            v("'In List View' not allowed for type HTML in row 5")
        );
        assert!(check_in_list_view(true, &d, &not_allowed_in_list_view(true)).is_ok());
        let sb = row(&[
            ("fieldtype", st("Section Break")),
            ("in_list_view", int(1)),
            ("idx", int(2)),
        ]);
        assert_eq!(
            check_in_list_view(true, &sb, &not_allowed_in_list_view(true)).unwrap_err(),
            v("'In Grid View' not allowed for type Section Break in row 2")
        );
        assert_eq!(
            check_in_global_search(&d).unwrap_err(),
            v("'In Global Search' not allowed for type HTML in row 5")
        );
        assert_eq!(not_allowed_in_list_view(false).len(), 12);
        assert_eq!(not_allowed_in_list_view(true).len(), 10);
        assert_eq!(
            get_fields_not_allowed_in_list_view(&meta(vec![], &[("istable", int(1))])),
            not_allowed_in_list_view(true)
        );
    }

    /// Pemeriksaan 18: `check_illegal_depends_on_conditions`: pola `DEPENDS_ON_PATTERN.match` (`\w` Unicode Python).
    #[test]
    fn p18_check_illegal_depends_on_conditions() {
        for (s, m) in [
            ("doc.status=Open", true),
            ("status = 'Open'", true),
            ("名前=x", true),
            ("a:b.c_d =\t@x", true),
            ("eval:doc.a==1", false),
            ("eval:doc.a == 1", false),
            ("a == b", false),
            (" a=b", false),
            ("a=", false),
            ("a= -1", false),
        ] {
            assert_eq!(depends_on_matches(s), m, "{s}");
        }
        let d = row(&[
            ("depends_on", st("eval:1")),
            ("mandatory_depends_on", st("status=Open")),
        ]);
        assert_eq!(
            check_illegal_depends_on_conditions(&d).unwrap_err(),
            v("Invalid Mandatory Depends On condition")
        );
        let d = row(&[("read_only_depends_on", st("x = y"))]);
        assert_eq!(
            check_illegal_depends_on_conditions(&d).unwrap_err(),
            v("Invalid Read Only Depends On condition")
        );
        let d = row(&[("collapsible_depends_on", st("x=y"))]);
        assert_eq!(
            check_illegal_depends_on_conditions(&d).unwrap_err(),
            v("Invalid Collapsible Depends On condition")
        );
        let d = row(&[("depends_on", st("eval:doc.a"))]);
        assert!(check_illegal_depends_on_conditions(&d).is_ok());
    }

    /// Pemeriksaan 19: `check_illegal_default`: default Check, Select tanpa opsi, default di luar opsi.
    #[test]
    fn p19_check_illegal_default() {
        let mut d = row(&[("fieldtype", st("Check"))]);
        check_illegal_default(&mut d).unwrap();
        assert_eq!(d.get("default"), Some(&st("0")));
        let mut d = row(&[("fieldtype", st("Check")), ("default", st(" 1 "))]);
        check_illegal_default(&mut d).unwrap();
        assert_eq!(d.get("default"), Some(&st("1")));
        let mut d = row(&[
            ("fieldtype", st("Check")),
            ("fieldname", st("aktif")),
            ("default", st("2")),
        ]);
        assert_eq!(
            check_illegal_default(&mut d).unwrap_err(),
            v(
                "The default value for the Check field <strong>aktif</strong> must be either '0' or '1'"
            )
        );
        assert_eq!(d.get("default"), Some(&st("2")));
        let mut d = row(&[
            ("fieldtype", st("Select")),
            ("fieldname", st("status")),
            ("default", st("A")),
        ]);
        assert_eq!(
            check_illegal_default(&mut d).unwrap_err(),
            v("Options for <strong>status</strong> must be set before setting the default value.")
        );
        let mut d = row(&[
            ("fieldtype", st("Select")),
            ("fieldname", st("status")),
            ("default", st("C")),
            ("options", st("A\nB")),
        ]);
        assert_eq!(
            check_illegal_default(&mut d).unwrap_err(),
            v("Default value for <strong>status</strong> must be in the list of options.")
        );
        let mut d = row(&[
            ("fieldtype", st("Select")),
            ("default", st("B")),
            ("options", st("A\nB")),
        ]);
        assert!(check_illegal_default(&mut d).is_ok());
    }

    /// Pemeriksaan 21: `check_max_height` dan 22. `check_no_of_ratings`.
    #[test]
    fn p21_p22_max_height_dan_rating() {
        for (h, ok) in [
            ("200px", true),
            ("3em", true),
            ("3rem", true),
            ("200", false),
            ("x", false),
        ] {
            let d = row(&[("fieldname", st("isi")), ("max_height", st(h))]);
            assert_eq!(check_max_height(&d).is_ok(), ok, "{h}");
        }
        let d = row(&[("fieldname", st("isi")), ("max_height", st("10"))]);
        assert_eq!(
            check_max_height(&d).unwrap_err(),
            v("Max for <strong>isi</strong> height must be in px, em, rem")
        );
        let r =
            |o: &str| check_no_of_ratings(&row(&[("fieldtype", st("Rating")), ("options", st(o))]));
        assert!(r("5").is_ok() && r(" 10 ").is_ok() && r("3").is_ok() && r("1_0").is_ok());
        assert_eq!(
            r("11").unwrap_err(),
            v("Options for Rating field can range from 3 to 10")
        );
        assert_eq!(
            r("2").unwrap_err(),
            v("Options for Rating field can range from 3 to 10")
        );
        assert_eq!(
            r("99999999999999999999999").unwrap_err(),
            v("Options for Rating field can range from 3 to 10")
        );
        assert_eq!(
            r("lima").unwrap_err(),
            Fail::raise(
                ExcType::ValueError,
                "invalid literal for int() with base 10: 'lima'"
            )
        );
    }

    /// Pemeriksaan 23: `check_vue_component_options`.
    #[test]
    fn p23_check_vue_component_options() {
        let d = row(&[("fieldtype", st("Vue Component")), ("label", st("Grafik"))]);
        assert_eq!(
            vue_component_pre(&d).unwrap_err(),
            titled(
                "Options required for Vue Component field <strong>Grafik</strong>",
                "Missing Island"
            )
        );
        let d = row(&[
            ("fieldtype", st("Vue Component")),
            ("options", st("frappe.chart")),
        ]);
        assert_eq!(
            vue_component_pre(&d).unwrap().as_deref(),
            Some("frappe.chart")
        );
        let set: HashSet<String> = ["frappe.chart".to_owned()].into();
        assert!(vue_component_post("frappe.chart", &set).is_ok());
        assert_eq!(
            vue_component_post("x.y", &set).unwrap_err(),
            titled("Island \"x.y\" is not on this site.", "Missing Island")
        );
    }

    /// Pemeriksaan 24: `check_fold`.
    #[test]
    fn p24_check_fold() {
        let ok = vec![
            field("a", "Data", 1, &[]),
            field("f", "Fold", 2, &[]),
            field("s", "Section Break", 3, &[]),
        ];
        assert!(check_fold(&ok).is_ok());
        let end = vec![field("a", "Data", 1, &[]), field("f", "Fold", 2, &[])];
        assert_eq!(
            check_fold(&end).unwrap_err(),
            v("Fold can not be at the end of the form")
        );
        let before = vec![field("f", "Fold", 1, &[]), field("a", "Data", 2, &[])];
        assert_eq!(
            check_fold(&before).unwrap_err(),
            v("Fold must come before a Section Break")
        );
        let two = vec![
            field("f", "Fold", 1, &[]),
            field("s", "Section Break", 2, &[]),
            field("g", "Fold", 3, &[]),
        ];
        assert_eq!(
            check_fold(&two).unwrap_err(),
            v("There can be only one Fold in a form")
        );
    }

    /// Pemeriksaan 25-31: Pemeriksaan tingkat meta.
    #[test]
    fn p25_p31_pemeriksaan_meta() {
        let fields = vec![
            field("title", "Data", 1, &[("options", st("{kode} - {{x}}"))]),
            field("kode", "Data", 2, &[]),
            field("ref", "Link", 3, &[("options", st("User"))]),
            field("bagian", "Section Break", 4, &[]),
            field("gambar", "Attach", 5, &[]),
            field("foto", "Attach Image", 6, &[]),
        ];
        let m = |attrs: &[(&str, Value)]| meta(fields.clone(), attrs);
        let names = fieldname_list(&m(&[]));
        // 25 search_fields
        assert!(check_search_fields(&m(&[("search_fields", st("kode, ref"))]), &names).is_ok());
        assert_eq!(
            check_search_fields(&m(&[("search_fields", st("kode,bagian"))]), &names).unwrap_err(),
            v("Search field bagian is not valid")
        );
        assert_eq!(
            check_search_fields(&m(&[("search_fields", st("kode,"))]), &names).unwrap_err(),
            v("Search field  is not valid")
        );
        // 26 title_field dan pola
        assert!(check_title_field(&m(&[("title_field", st("title"))]), &names).is_ok());
        assert_eq!(
            check_title_field(&m(&[("title_field", st("judul"))]), &names).unwrap_err(),
            thrown(
                ExcType::InvalidFieldNameError,
                "Title field must be a valid fieldname"
            )
        );
        let mut bad = fields.clone();
        bad[0].set("default", st("{nama}"));
        assert_eq!(
            check_title_field(&meta(bad, &[("title_field", st("title"))]), &names).unwrap_err(),
            thrown(
                ExcType::InvalidFieldNameError,
                "{nama} is not a valid fieldname pattern. It should be {field_name}."
            )
        );
        assert_eq!(field_pattern_findall("{a}{b\n}{{c}} {d"), vec!["a", "{c"]);
        // 27 timeline_field
        assert!(check_timeline_field(&m(&[("timeline_field", st("ref"))]), &names).is_ok());
        assert_eq!(
            check_timeline_field(&m(&[("timeline_field", st("x"))]), &names).unwrap_err(),
            thrown(
                ExcType::InvalidFieldNameError,
                "Timeline field must be a valid fieldname"
            )
        );
        assert_eq!(
            check_timeline_field(&m(&[("timeline_field", st("kode"))]), &names).unwrap_err(),
            thrown(
                ExcType::InvalidFieldNameError,
                "Timeline field must be a Link or Dynamic Link"
            )
        );
        // 28 is_published_field
        assert_eq!(
            check_is_published_field(&m(&[("is_published_field", st("terbit"))]), &names)
                .unwrap_err(),
            thrown(
                ExcType::InvalidFieldNameError,
                "Is Published Field must be a valid fieldname"
            )
        );
        // 29 website_search_field
        assert!(
            check_website_search_field(&m(&[("website_search_field", st("kode"))]), &names).is_ok()
        );
        assert_eq!(
            check_website_search_field(&m(&[("website_search_field", st("x"))]), &names)
                .unwrap_err(),
            thrown(
                ExcType::InvalidFieldNameError,
                "Website Search Field must be a valid fieldname"
            )
        );
        let tanpa_title = vec![field("kode", "Data", 1, &[])];
        let n2 = fieldname_list(&meta(tanpa_title.clone(), &[]));
        assert_eq!(
            check_website_search_field(
                &meta(tanpa_title, &[("website_search_field", st("kode"))]),
                &n2
            )
            .unwrap_err(),
            titled(
                "Field \"title\" is mandatory if \"Website Search Field\" is set.",
                "Missing Field"
            )
        );
        // 30 sort_field
        assert!(check_sort_field(&m(&[("sort_field", st("modified"))]), &names).is_ok());
        assert!(
            check_sort_field(&m(&[("sort_field", st("kode desc, parent asc"))]), &names).is_ok()
        );
        assert_eq!(
            check_sort_field(&m(&[("sort_field", st("modified desc"))]), &names).unwrap_err(),
            thrown(
                ExcType::InvalidFieldNameError,
                "Sort field modified desc must be a valid fieldname"
            )
        );
        assert_eq!(
            check_sort_field(&m(&[("sort_field", st("kode, ,x"))]), &names).unwrap_err(),
            Fail::raise(ExcType::IndexError, "list index out of range")
        );
        // 31 image_field (filter `^` = startswith, `_filter`)
        assert!(check_image_field(&m(&[("image_field", st("foto"))])).is_ok());
        assert_eq!(
            check_image_field(&m(&[("image_field", st("gambar"))])).unwrap_err(),
            thrown(
                ExcType::InvalidFieldNameError,
                "Image field must be of type Attach Image"
            )
        );
        assert_eq!(
            check_image_field(&m(&[("image_field", st("x"))])).unwrap_err(),
            thrown(
                ExcType::InvalidFieldNameError,
                "Image field must be a valid fieldname"
            )
        );
        assert!(check_image_field(&m(&[("image_field", st("^fo"))])).is_ok());
    }

    /// Document Links: link internal tanpa `parent_doctype`, tanpa `table_fieldname`, atau field tidak ada.
    #[test]
    fn links_table_baris_internal() {
        let l = row(&[("is_child_table", int(1))]);
        assert_eq!(
            link_row_check(2, &l, None).unwrap_err(),
            titled(
                "Document Links Row #2: Parent DocType is mandatory for internal links",
                "Parent Missing"
            )
        );
        let l = row(&[
            ("is_child_table", int(1)),
            ("parent_doctype", st("KT Parent")),
        ]);
        assert_eq!(
            link_row_check(1, &l, None).unwrap_err(),
            titled(
                "Document Links Row #1: Table Fieldname is mandatory for internal links",
                "Table Fieldname Missing"
            )
        );
        let l = row(&[
            ("is_child_table", int(1)),
            ("parent_doctype", st("KT Parent")),
            ("table_fieldname", st("baris")),
        ]);
        assert_eq!(
            link_row_check(3, &l, Some(false)).unwrap_err(),
            titled(
                "Document Links Row #3: Could not find field <strong>baris</strong> in <strong>KT Parent</strong> DocType",
                "Invalid Table Fieldname"
            )
        );
        assert!(link_row_check(3, &l, Some(true)).is_ok());
        assert!(link_row_check(1, &row(&[]), None).is_ok());
    }

    /// `validate_decimal_length`: hanya tipe decimal yang bisa dikonfigurasi, `length` berubah, 21..65.
    #[test]
    fn validate_decimal_length_batas() {
        let df = row(&[
            ("fieldtype", st("Currency")),
            ("label", st("Harga")),
            ("length", int(20)),
        ]);
        assert_eq!(
            validate_decimal_length(&df, None).unwrap_err(),
            titled(
                "Length of <strong>Harga</strong> must be between 21 and 65",
                "Invalid Length"
            )
        );
        assert!(validate_decimal_length(&df, Some(&df)).is_ok());
        let old = row(&[("fieldtype", st("Float")), ("length", int(20))]);
        assert!(validate_decimal_length(&df, Some(&old)).is_err());
        for (ft, len, ok) in [
            ("Float", 21, true),
            ("Percent", 65, true),
            ("Percent", 66, false),
            ("Int", 5, true),
            ("Float", 0, true),
        ] {
            let d = row(&[
                ("fieldtype", st(ft)),
                ("fieldname", st("x")),
                ("length", int(len)),
            ]);
            assert_eq!(validate_decimal_length(&d, None).is_ok(), ok, "{ft} {len}");
        }
    }

    fn form_field(fieldname: Option<&str>, fieldtype: &str, options: Option<&str>) -> Document {
        let mut d = Document::new("Customize Form Field");
        d.set("fieldname", fieldname.map_or(Value::Null, st));
        d.set("fieldtype", fieldtype);
        d.set("options", options.map_or(Value::Null, st));
        d
    }

    fn form(fields: Vec<Document>, attrs: &[(&str, Value)]) -> Document {
        let mut d = Document::new("Customize Form");
        for (k, v) in attrs {
            d.set(*k, v.clone());
        }
        d.children.insert("fields".into(), fields);
        d
    }

    /// `check_email_append_to`: pangkas, Subject/Sender tidak ada atau salah tipe, Sender kosong -> AttributeError.
    #[test]
    fn check_email_append_to_kasus() {
        let fields = || {
            vec![
                form_field(Some("judul"), "Data", None),
                form_field(Some("surel"), "Data", Some("Email")),
                form_field(Some("angka"), "Int", None),
            ]
        };
        let mut ok = form(
            fields(),
            &[
                ("email_append_to", int(1)),
                ("subject_field", st(" judul ")),
                ("sender_field", st("surel ")),
            ],
        );
        check_email_append_to(&mut ok).unwrap();
        assert_eq!(ok.get("subject_field"), Some(&st("judul")));
        assert_eq!(ok.get("sender_field"), Some(&st("surel")));
        let cases: [(&[(&str, Value)], Fail); 5] = [
            (
                &[("subject_field", st("x"))],
                v("Select a valid Subject field for creating documents from Email"),
            ),
            (
                &[("subject_field", st("angka"))],
                v("Subject Field type should be Data, Text, Long Text, Small Text, Text Editor"),
            ),
            (
                &[("sender_field", st("x"))],
                v("Select a valid Sender Field for creating documents from Email"),
            ),
            (
                &[("sender_field", st("judul"))],
                v("Sender Field should have Email in options"),
            ),
            (
                &[],
                Fail::raise(
                    ExcType::AttributeError,
                    "'NoneType' object has no attribute 'options'",
                ),
            ),
        ];
        for (attrs, want) in cases {
            let mut all = vec![("email_append_to", int(1))];
            all.extend(attrs.iter().cloned());
            let mut d = form(fields(), &all);
            assert_eq!(check_email_append_to(&mut d).unwrap_err(), want);
        }
        let mut off = form(fields(), &[("subject_field", st("x"))]);
        assert!(check_email_append_to(&mut off).is_ok());
    }

    /// Bagian murni `validate_series`: `naming_series:` otomatis, field `naming_series` wajib, `field:` menandai
    /// unik, prefix seri.
    #[test]
    fn validate_series_murni() {
        let mut d = form(vec![form_field(Some("naming_series"), "Select", None)], &[]);
        d.doctype = "DocType".into();
        assert_eq!(series_pre(&mut d, None).unwrap(), None);
        assert_eq!(d.get("autoname"), Some(&st("naming_series:")));
        let mut d = form(
            vec![form_field(Some("kode"), "Data", None)],
            &[("autoname", st("naming_series:"))],
        );
        assert_eq!(
            series_pre(&mut d, None).unwrap_err(),
            titled(
                "Fieldname called <strong>naming_series</strong> must exist to enable autonaming",
                "Field Missing"
            )
        );
        let mut d = form(
            vec![form_field(Some("kode"), "Data", None)],
            &[("autoname", st("field:kode"))],
        );
        assert_eq!(series_pre(&mut d, None).unwrap(), None);
        assert_eq!(d.children["fields"][0].get("unique"), Some(&int(1)));
        let mut d = form(vec![form_field(Some("kode"), "Data", None)], &[]);
        assert_eq!(
            series_pre(&mut d, Some("field:nama")).unwrap_err(),
            v("Invalid fieldname 'nama' in autoname")
        );
        assert_eq!(
            series_pre(&mut d, Some("field:")).unwrap_err(),
            v("Invalid fieldname '' in autoname")
        );
        for (a, want) in [
            ("KT-.####", Some("KT-")),
            ("Hash", None),
            ("Prompt", None),
            ("format:X-{##}", None),
            ("eval:x", None),
            ("autoincrement", Some("autoincrement")),
        ] {
            let mut d = form(vec![], &[]);
            assert_eq!(series_pre(&mut d, Some(a)).unwrap().as_deref(), want, "{a}");
        }
    }

    /// `check_fieldname_conflicts`: property dan callable kelas dari manifest, ditutup atribut instans.
    #[test]
    fn fieldname_conflicts_manifest() {
        let m = dir_manifest().unwrap();
        let mut custom = meta(vec![field("kode", "Data", 1, &[])], &[("custom", int(1))]);
        custom.name = "KT Kustom".into();
        // Callable `Document`: bentrok kecuali tertutup kolom valid.
        assert!(fieldname_conflicts(&custom, m, "save").unwrap());
        assert!(fieldname_conflicts(&custom, m, "meta").unwrap());
        assert!(fieldname_conflicts(&custom, m, "is_locked").unwrap());
        assert!(!fieldname_conflicts(&custom, m, "kode_baru").unwrap());
        assert!(!fieldname_conflicts(&custom, m, "name").unwrap());
        custom.fields.push(field("submit", "Data", 2, &[]));
        assert!(!fieldname_conflicts(&custom, m, "submit").unwrap());
        // Tree kustom: delta NestedSet.
        let mut tree = custom.clone();
        tree.attrs.insert("is_tree".into(), int(1));
        assert!(fieldname_conflicts(&tree, m, "get_children").unwrap());
        assert!(!fieldname_conflicts(&custom, m, "get_children").unwrap());
        // Field Table virtual menjadi property.
        let mut vt = custom.clone();
        vt.fields.push(field(
            "baris_virtual",
            "Table",
            3,
            &[("is_virtual", int(1)), ("options", st("KT Child"))],
        ));
        assert!(fieldname_conflicts(&vt, m, "baris_virtual").unwrap());
        // DocType inti: delta User.
        let mut user = DocMeta::new("User");
        user.attrs.insert("module".into(), st("Core"));
        assert!(fieldname_conflicts(&user, m, "add_roles").unwrap());
        assert!(fieldname_conflicts(&user, m, "active_sessions").unwrap());
        assert!(!fieldname_conflicts(&custom, m, "add_roles").unwrap());
        // Fixture `pass` dan DocType tak dikenal.
        let mut fx = DocMeta::new("KT Simple");
        fx.attrs.insert("module".into(), st("Karat Fixtures"));
        assert!(fieldname_conflicts(&fx, m, "save").unwrap());
        let mut lain = DocMeta::new("App Lain");
        lain.attrs.insert("module".into(), st("Lain"));
        assert!(fieldname_conflicts(&lain, m, "save").is_err());
    }

    /// Manifest `dir()`: `Document` punya property `docstatus`/`meta` dan callable `save`, tanpa `autoname`.
    #[test]
    fn manifest_dir_dasar() {
        let m = dir_manifest().unwrap();
        assert_eq!(m.base.get("docstatus"), Some(&Kind::Property));
        assert_eq!(m.base.get("save"), Some(&Kind::Callable));
        assert!(!m.base.contains_key("autoname"));
        assert!(m.doctypes["User"].delta.contains_key("autoname"));
        assert!(!m.nested_delta.is_empty());
    }

    /// `validate_fields` atas meta sintetis lewat `Ctx` tanpa DB tidak dibutuhkan: urutan dan mutasi bagian murni
    /// diuji lewat fungsi gabungan bagian pertama.
    #[test]
    fn mutasi_bagian_pertama() {
        let mut d = row(&[
            ("fieldtype", st("Select")),
            ("options", st(" A\n\nB ")),
            ("fetch_from", st(" x.y ")),
            ("fieldname", st("pilih")),
        ]);
        assert!(row_part_one_tail(&mut d).unwrap().is_none());
        assert_eq!(d.get("options"), Some(&st("A\nB")));
        assert_eq!(d.get("fetch_from"), Some(&st("x.y")));
    }

    // --- Uji DB: kasus yang sama dengan verifikasi oracle (handoff-s13 bagian 2) ---

    /// Kasus verifikasi: DocType fixture v5, mutasi atribut meta (`attrs`), atribut field per fieldname (`fields`),
    /// dan baris Document Links tambahan (`links`), lalu `validate_links_table_fieldnames` + `validate_fields`.
    /// Skrip oracle (handoff-s13 bagian 2) membaca blok di antara penanda di bawah.
    // CASES-BEGIN
    const CASES: &str = r#"[
 {"id": "customize_utuh", "dt": "KT Customize"},
 {"id": "types_utuh", "dt": "KT Types"},
 {"id": "user_utuh", "dt": "User"},
 {"id": "customized_custom_field", "dt": "KT Customized"},
 {"id": "single_unique_direset", "dt": "KT Single", "fields": {"company_name": {"unique": 1, "search_index": 1}}},
 {"id": "unique_nilai_ganda", "dt": "KT Customize", "fields": {"code": {"unique": 1}}},
 {"id": "unique_tanpa_ganda", "dt": "KT Customize", "fields": {"title": {"unique": 1}}},
 {"id": "unique_fieldtype", "dt": "KT Types", "fields": {"summary": {"unique": 1}}},
 {"id": "unique_islocal", "dt": "KT Customize", "fields": {"code": {"unique": 1, "__islocal": 1}}},
 {"id": "search_index_teks", "dt": "KT Types", "fields": {"text": {"search_index": 1}}},
 {"id": "link_beda_huruf", "dt": "KT Customize", "fields": {"simple": {"options": "kt simple"}}},
 {"id": "link_spasi_akhir", "dt": "KT Customize", "fields": {"simple": {"options": "KT Simple "}}},
 {"id": "link_tidak_ada", "dt": "KT Customize", "fields": {"simple": {"options": "KT Tidak Ada"}}},
 {"id": "link_tanpa_opsi", "dt": "KT Customize", "fields": {"simple": {"options": null}}},
 {"id": "table_bukan_child", "dt": "KT Customize", "fields": {"rows": {"options": "KT Simple"}}},
 {"id": "child_punya_table", "dt": "KT Customize Row", "fields": {"item": {"fieldtype": "Table", "options": "KT Customize Row"}}},
 {"id": "multiselect_tanpa_link", "dt": "KT Types", "fields": {"tags": {"options": "KT Child"}}},
 {"id": "multiselect_tidak_ada", "dt": "KT Types", "fields": {"tags": {"options": "KT Tidak Ada"}}},
 {"id": "vue_island_tidak_ada", "dt": "KT Types", "fields": {"vue": {"options": "karat.tidak.ada"}}},
 {"id": "vue_tanpa_opsi", "dt": "KT Types", "fields": {"vue": {"options": null}}},
 {"id": "fold_ganda", "dt": "KT Types", "fields": {"masked_note": {"fieldtype": "Fold"}}},
 {"id": "fold_bukan_sebelum_section", "dt": "KT Types", "fields": {"section_tags": {"fieldtype": "Column Break"}}},
 {"id": "search_field_no_value", "dt": "KT Types", "attrs": {"search_fields": "title, html_block"}},
 {"id": "search_field_koma_akhir", "dt": "KT Types", "attrs": {"search_fields": "title,"}},
 {"id": "title_field_tidak_ada", "dt": "KT Types", "attrs": {"title_field": "judul"}},
 {"id": "title_pola_salah", "dt": "KT Types", "fields": {"title": {"default": "{kind} {nama} {{x}}"}}},
 {"id": "title_pola_benar", "dt": "KT Types", "fields": {"title": {"options": "{kind} - {count}"}}},
 {"id": "timeline_bukan_link", "dt": "KT Types", "attrs": {"timeline_field": "title"}},
 {"id": "timeline_link", "dt": "KT Types", "attrs": {"timeline_field": "ref_simple"}},
 {"id": "image_bukan_attach_image", "dt": "KT Types", "attrs": {"image_field": "attach"}},
 {"id": "image_caret", "dt": "KT Types", "attrs": {"image_field": "^attach_im"}},
 {"id": "image_tidak_ada", "dt": "KT Types", "attrs": {"image_field": "foto"}},
 {"id": "sort_field_dengan_urutan", "dt": "KT Types", "attrs": {"sort_field": "posting_dt desc"}},
 {"id": "sort_field_koma", "dt": "KT Types", "attrs": {"sort_field": "posting_dt desc, parent"}},
 {"id": "sort_field_koma_kosong", "dt": "KT Types", "attrs": {"sort_field": "posting_dt desc, "}},
 {"id": "website_search_tanpa_title", "dt": "KT Customize Row", "attrs": {"website_search_field": "item"}},
 {"id": "website_search_tidak_ada", "dt": "KT Types", "attrs": {"website_search_field": "x"}},
 {"id": "is_published_tidak_ada", "dt": "KT Types", "attrs": {"is_published_field": "terbit"}},
 {"id": "dynamic_link_salah", "dt": "KT Types", "fields": {"ref_name": {"options": "title"}}},
 {"id": "rating_di_luar", "dt": "KT Types", "fields": {"rating": {"options": "11"}}},
 {"id": "rating_bukan_angka", "dt": "KT Types", "fields": {"rating": {"options": "lima"}}},
 {"id": "data_opsi_alert", "dt": "KT Types", "fields": {"email": {"options": "Mail"}}},
 {"id": "select_default_luar", "dt": "KT Types", "fields": {"kind": {"default": "Delta"}}},
 {"id": "select_opsi_dirapikan", "dt": "KT Types", "fields": {"kind": {"options": "\n Alpha \n\nBeta", "default": "Beta"}}},
 {"id": "check_default_salah", "dt": "KT Types", "fields": {"flag": {"default": "2"}}},
 {"id": "check_default_spasi", "dt": "KT Types", "fields": {"flag": {"default": " 1 "}}},
 {"id": "list_view_html", "dt": "KT Types", "fields": {"html_block": {"in_list_view": 1}}},
 {"id": "global_search_heading", "dt": "KT Types", "fields": {"heading": {"in_global_search": 1}}},
 {"id": "mandatory_section", "dt": "KT Types", "fields": {"section_links": {"reqd": 1}}},
 {"id": "hidden_mandatory", "dt": "KT Types", "fields": {"title": {"hidden": 1, "reqd": 1}}},
 {"id": "presisi_lebih_dari_length", "dt": "KT Types", "fields": {"amount": {"length": 5, "precision": "6"}}},
 {"id": "link_filters_bukan_json", "dt": "KT Types", "fields": {"ref_simple": {"link_filters": "[["}}},
 {"id": "link_filters_bentuk", "dt": "KT Types", "fields": {"ref_simple": {"link_filters": "[[\"KT Simple\", \"status\", \"=\"]]"}}},
 {"id": "link_filters_nan", "dt": "KT Types", "fields": {"ref_simple": {"link_filters": "[[\"KT Simple\", \"qty\", \">\", NaN]]"}}},
 {"id": "gallery_bukan_file", "dt": "KT Types", "fields": {"gallery": {"link_filters": "[[\"User\", \"name\", \"=\", \"x\"]]"}}},
 {"id": "depends_on_penugasan", "dt": "KT Types", "fields": {"title": {"depends_on": "kind=Alpha"}}},
 {"id": "depends_on_eval", "dt": "KT Types", "fields": {"title": {"depends_on": "eval:doc.kind=='Alpha'"}}},
 {"id": "max_height_salah", "dt": "KT Types", "fields": {"body": {"max_height": "100"}}},
 {"id": "fetch_from_diri", "dt": "KT Types", "fields": {"count": {"fetch_from": " count.qty "}}},
 {"id": "fieldname_ganda", "dt": "KT Types", "fields": {"masked_note": {"fieldname": "title"}}},
 {"id": "fieldname_reserved_keyword", "dt": "KT Types", "fields": {"masked_note": {"fieldname": "flags"}}},
 {"id": "fieldname_autoname", "dt": "KT Types", "fields": {"masked_note": {"fieldname": "autoname"}}},
 {"id": "fieldname_karakter", "dt": "KT Types", "fields": {"masked_note": {"fieldname": "catatan-rahasia x"}}},
 {"id": "fieldname_panjang", "dt": "KT Types", "fields": {"masked_note": {"fieldname": "abcdefghijabcdefghijabcdefghijabcdefghijabcdefghijabcdefghijabcde"}}},
 {"id": "fieldname_none", "dt": "KT Types", "fields": {"masked_note": {"fieldname": null}}},
 {"id": "links_kolom_salah", "dt": "KT Simple", "links": [{"link_doctype": "KT Child", "link_fieldname": "kolom_tidak_ada"}]},
 {"id": "links_doctype_salah", "dt": "KT Simple", "links": [{"link_doctype": "KT Tidak Ada", "link_fieldname": "parent"}]},
 {"id": "links_internal_tanpa_parent", "dt": "KT Simple", "links": [{"link_doctype": "KT Child", "link_fieldname": "parent", "is_child_table": 1}]},
 {"id": "links_internal_tanpa_table", "dt": "KT Simple", "links": [{"link_doctype": "KT Child", "link_fieldname": "parent", "is_child_table": 1, "parent_doctype": "KT Parent"}]},
 {"id": "links_internal_field_salah", "dt": "KT Simple", "links": [{"link_doctype": "KT Child", "link_fieldname": "parent", "is_child_table": 1, "parent_doctype": "KT Parent", "table_fieldname": "baris"}]},
 {"id": "links_internal_benar", "dt": "KT Simple", "links": [{"link_doctype": "KT Child", "link_fieldname": "parent", "is_child_table": 1, "parent_doctype": "KT Parent", "table_fieldname": "items"}]},
 {"id": "links_filter_notifikasi", "dt": "KT Simple", "links": [{"link_doctype": "Communication", "link_fieldname": "reference_name"}]},
 {"id": "series_dipakai", "kind": "series", "dt": "KT Simple", "set": {"autoname": "KTS-.####"}},
 {"id": "series_hash", "kind": "series", "dt": "KT Simple", "set": {"autoname": "hash"}},
 {"id": "series_naming_series_otomatis", "kind": "series", "dt": "KT Series", "set": {"autoname": ""}},
 {"id": "series_field_tidak_ada", "kind": "series", "dt": "KT Simple", "set": {"autoname": "field:nope"}},
 {"id": "series_field_ada", "kind": "series", "dt": "KT Simple", "set": {"autoname": "field:title"}},
 {"id": "series_tanpa_field_naming_series", "kind": "series", "dt": "KT Simple", "set": {"autoname": "naming_series:"}},
 {"id": "series_kosong_toast", "kind": "series", "dt": "KT Simple", "set": {"autoname": ""}},
 {"id": "series_kosong_user", "kind": "series", "dt": "User", "set": {"autoname": ""}},
 {"id": "series_kosong_single", "kind": "series", "dt": "KT Single", "set": {"autoname": ""}},
 {"id": "series_format", "kind": "series", "dt": "KT Simple", "set": {"autoname": "format:KTS-{####}"}},
 {"id": "autoinc_ada_data", "kind": "autoinc", "dt": "KT Simple", "set": {"autoname": "autoincrement"}},
 {"id": "autoinc_dari_autoinc", "kind": "autoinc", "dt": "KT AutoInc", "set": {"autoname": "hash"}},
 {"id": "autoinc_single", "kind": "autoinc", "dt": "KT Single", "set": {"autoname": "autoincrement"}},
 {"id": "autoinc_tanpa_data", "kind": "autoinc", "dt": "KT Rule Col", "set": {"autoname": "autoincrement"}},
 {"id": "autoinc_tidak_berubah", "kind": "autoinc", "dt": "KT Simple", "set": {"autoname": "hash"}},
 {"id": "autoinc_customize_form", "kind": "autoinc_cf", "doc": {"doc_type": "KT Simple", "autoname": "autoincrement"}},
 {"id": "autoinc_customize_form_sama", "kind": "autoinc_cf", "doc": {"doc_type": "KT AutoInc", "autoname": "autoincrement"}},
 {"id": "conflict_save", "kind": "conflict", "dt": "KT Simple", "fieldname": "save"},
 {"id": "conflict_title", "kind": "conflict", "dt": "KT Simple", "fieldname": "title"},
 {"id": "conflict_meta", "kind": "conflict", "dt": "KT Simple", "fieldname": "meta"},
 {"id": "conflict_docstatus", "kind": "conflict", "dt": "KT Simple", "fieldname": "docstatus"},
 {"id": "conflict_name", "kind": "conflict", "dt": "KT Simple", "fieldname": "name"},
 {"id": "conflict_dunder_init", "kind": "conflict", "dt": "KT Simple", "fieldname": "__init__"},
 {"id": "conflict_virtual", "kind": "conflict", "dt": "KT Simple", "fieldname": "as_dict", "is_virtual": 1},
 {"id": "conflict_user_method", "kind": "conflict", "dt": "User", "fieldname": "add_roles"},
 {"id": "conflict_user_property", "kind": "conflict", "dt": "User", "fieldname": "active_sessions"},
 {"id": "conflict_user_field", "kind": "conflict", "dt": "User", "fieldname": "full_name"},
 {"id": "conflict_file_init_attr", "kind": "conflict", "dt": "File", "fieldname": "decode"},
 {"id": "conflict_file_content", "kind": "conflict", "dt": "File", "fieldname": "content"},
 {"id": "conflict_tree_fixture", "kind": "conflict", "dt": "KT Tree", "fieldname": "get_children"},
 {"id": "conflict_todo_hook", "kind": "conflict", "dt": "ToDo", "fieldname": "on_update"},
 {"id": "conflict_custom_field_ada", "kind": "conflict", "dt": "KT Customized", "fieldname": "custom_note"},
 {"id": "conflict_submit_kolom", "kind": "conflict", "dt": "KT Customize", "fieldname": "submit"},
 {"id": "conflict_table_field", "kind": "conflict", "dt": "KT Customize", "fieldname": "rows"},
 {"id": "conflict_connected_app_method", "kind": "conflict", "dt": "Connected App", "fieldname": "get_scopes"},
 {"id": "conflict_connected_app_field", "kind": "conflict", "dt": "Connected App", "fieldname": "client_id"},
 {"id": "decimal_pendek", "kind": "decimal", "df": {"fieldtype": "Currency", "label": "Harga", "length": 10}},
 {"id": "decimal_tidak_berubah", "kind": "decimal", "df": {"fieldtype": "Float", "fieldname": "x", "length": 10}, "old": {"fieldtype": "Float", "length": 10}},
 {"id": "decimal_maks", "kind": "decimal", "df": {"fieldtype": "Percent", "fieldname": "x", "length": 66}},
 {"id": "email_benar", "kind": "email", "doc": {"email_append_to": 1, "subject_field": " judul ", "sender_field": "surel"}},
 {"id": "email_subject_salah_tipe", "kind": "email", "doc": {"email_append_to": 1, "subject_field": "angka", "sender_field": "surel"}},
 {"id": "email_sender_kosong", "kind": "email", "doc": {"email_append_to": 1, "subject_field": "judul"}},
 {"id": "email_sender_bukan_email", "kind": "email", "doc": {"email_append_to": 1, "sender_field": "judul"}},
 {"id": "email_mati", "kind": "email", "doc": {"subject_field": "x"}}
]"#;
    // CASES-END

    /// Ctx Administrator atas DB pribadi (`KARAT_TEST_SITES`) dengan `ServerPaths` (`var/assets` untuk
    /// `get_ui_islands`); None = dilewati.
    async fn db_ctx() -> Option<Ctx> {
        let sites = std::env::var("KARAT_TEST_SITES").ok()?;
        let sites = karat_db::Sites::new(std::path::PathBuf::from(sites));
        let site = sites.get("karat.localhost").await.ok()?;
        let ss = karat_db::singles::get_detached(&site, "System Settings")
            .await
            .ok()?;
        let mut ctx = Ctx::new(
            site,
            karat_core::RequestHead::for_test("POST", "/api/method/x", &[]),
            std::sync::Arc::new(karat_core::SystemClock),
            ss,
        );
        ctx.set_user("Administrator", Some("System User".into()));
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../var");
        ctx.ext.insert(std::sync::Arc::new(karat_http::ServerPaths {
            apps: karat_core::AppFiles::new(root.join("apps")),
            assets: root.join("assets"),
            sites: std::path::PathBuf::new(),
        }));
        Some(ctx)
    }

    fn apply_case(meta: &mut DocMeta, case: &Json) {
        if let Some(attrs) = case.get("attrs").and_then(Json::as_object) {
            for (k, v) in attrs {
                meta.set_attr(k, pyval::from_json(v));
            }
        }
        if let Some(fields) = case.get("fields").and_then(Json::as_object) {
            for (fieldname, changes) in fields {
                let df = meta
                    .fields
                    .iter_mut()
                    .find(|f| f.fieldname() == Some(fieldname.as_str()))
                    .expect("field kasus");
                for (k, v) in changes.as_object().expect("objek") {
                    df.set(k.clone(), pyval::from_json(v));
                }
            }
        }
        if let Some(links) = case.get("links").and_then(Json::as_array) {
            for l in links {
                let mut values: Row = l
                    .as_object()
                    .expect("objek")
                    .iter()
                    .map(|(k, v)| (k.clone(), pyval::from_json(v)))
                    .collect();
                values.insert("parent".into(), Value::Str(meta.name.clone()));
                values.insert("parentfield".into(), st("links"));
                values.insert("parenttype".into(), st("DocType"));
                meta.links.push(MetaRow::new("DocType Link", values));
            }
        }
    }

    /// Hasil satu pemanggilan seperti skrip oracle: `{"ok": true}` atau kelas dan `str(e)`, ditambah entri
    /// `message_log` (tanpa `__frappe_exc_id`).
    fn outcome(ctx: &mut Ctx, r: FrappeResult<Option<bool>>) -> Json {
        let mut pending = None;
        let mut out = match r {
            Ok(None) => json!({"ok": true}),
            Ok(Some(ret)) => json!({"ok": true, "ret": ret}),
            Err(e) => {
                // Pesan `FrappeError::throw` yang masih ditahan error masuk `message_log` di lapisan HTTP (sesudah
                // pesan yang sudah ada), seperti `frappe.throw` upstream.
                pending = e.pending_message;
                json!({"exc": e.exc.name(), "message": e.message})
            }
        };
        let log: Vec<Json> = ctx
            .message_log
            .drain(..)
            .chain(pending.map(|m| *m))
            .map(|m| {
                let mut j = m.to_json();
                if let Some(o) = j.as_object_mut() {
                    o.shift_remove("__frappe_exc_id");
                }
                j
            })
            .collect();
        out["log"] = Json::Array(log);
        out
    }

    /// `frappe.get_doc("DocType", dt)` sebatas yang dibaca pendamping: kolom `name`, `autoname`, `issingle`,
    /// `istable` dan child `fields` (fieldname, fieldtype, options).
    async fn doctype_doc(ctx: &mut Ctx, dt: &str) -> Document {
        let mut doc = Document::new("DocType");
        let rows = karat_db::sql(
            &mut ctx.db,
            "SELECT `name`, `autoname`, `issingle`, `istable` FROM `tabDocType` WHERE `name` = ?",
            &[Value::from(dt)],
        )
        .await
        .unwrap();
        for (k, v) in rows.into_iter().next().expect("DocType") {
            doc.set(k, v);
        }
        let fields = karat_db::sql(
            &mut ctx.db,
            "SELECT `fieldname`, `fieldtype`, `options` FROM `tabDocField` WHERE `parent` = ? \
             AND `parentfield` = 'fields' ORDER BY `idx`",
            &[Value::from(dt)],
        )
        .await
        .unwrap();
        let children = fields
            .into_iter()
            .map(|r| {
                let mut d = Document::new("DocField");
                d.fields = r;
                d
            })
            .collect();
        doc.children.insert("fields".into(), children);
        doc
    }

    fn json_doc(doctype: &str, v: &Json) -> Document {
        let mut doc = Document::new(doctype);
        for (k, x) in v.as_object().expect("objek") {
            doc.set(k.clone(), pyval::from_json(x));
        }
        doc
    }

    async fn run_kind(ctx: &mut Ctx, case: &Json) -> FrappeResult<Option<bool>> {
        let kind = case.get("kind").and_then(Json::as_str).unwrap_or("fields");
        let dt = case.get("dt").and_then(Json::as_str).unwrap_or_default();
        match kind {
            "fields" => {
                let mut meta = DocMeta::clone(&karat_meta::get_meta(ctx, dt).await.expect("meta"));
                apply_case(&mut meta, case);
                validate_links_table_fieldnames(ctx, &meta).await?;
                validate_fields(ctx, &mut meta).await.map(|()| None)
            }
            "series" | "autoinc" => {
                let before = doctype_doc(ctx, dt).await;
                let mut doc = before.clone();
                for (k, v) in case["set"].as_object().expect("set") {
                    doc.set(k.clone(), pyval::from_json(v));
                }
                if kind == "series" {
                    validate_series(ctx, &mut doc, None, None)
                        .await
                        .map(|()| None)
                } else {
                    validate_autoincrement_autoname(ctx, &doc, Some(&before))
                        .await
                        .map(Some)
                }
            }
            "autoinc_cf" => {
                let doc = json_doc("Customize Form", &case["doc"]);
                validate_autoincrement_autoname(ctx, &doc, None)
                    .await
                    .map(Some)
            }
            "conflict" => check_fieldname_conflicts(
                ctx,
                dt,
                case["fieldname"].as_str(),
                case.get("is_virtual").is_some_and(|v| v == &json!(1)),
            )
            .await
            .map(|()| None),
            "decimal" => {
                let df = json_doc("DocField", &case["df"]);
                let old = case.get("old").map(|o| json_doc("DocField", o));
                validate_decimal_length(&df.fields, old.as_ref().map(|o| &o.fields))
                    .map(|()| None)
                    .map_err(|f| f.into_error(ctx))
            }
            "email" => {
                let mut doc = json_doc("Customize Form", &case["doc"]);
                let fields = json!([
                    {"fieldname": "judul", "fieldtype": "Data"},
                    {"fieldname": "surel", "fieldtype": "Data", "options": "Email"},
                    {"fieldname": "angka", "fieldtype": "Int"}
                ]);
                let rows = fields
                    .as_array()
                    .expect("list")
                    .iter()
                    .map(|f| json_doc("Customize Form Field", f))
                    .collect();
                doc.children.insert("fields".into(), rows);
                check_email_append_to(&mut doc)
                    .map(|()| None)
                    .map_err(|f| f.into_error(ctx))
            }
            other => panic!("jenis kasus {other}"),
        }
    }

    async fn run_case(ctx: &mut Ctx, case: &Json) -> Json {
        let r = run_kind(ctx, case).await;
        let out = outcome(ctx, r);
        ctx.db.rollback_and_chain().await.expect("rollback");
        out
    }

    /// Semua kasus terhadap DB pribadi: hasil (kelas, `str(e)`, `message_log`) sama dengan oracle. Hanya baca; meta
    /// yang dimutasi adalah salinan (tidak masuk cache, aturan A9).
    #[tokio::test]
    async fn kasus_sama_dengan_oracle_db() {
        let Some(mut ctx) = db_ctx().await else {
            eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
            return;
        };
        let cases: Vec<Json> = serde_json::from_str(CASES).unwrap();
        let oracle: Json = serde_json::from_str(ORACLE).unwrap();
        let mut beda = Vec::new();
        let mut got = Map::new();
        for case in &cases {
            let id = case["id"].as_str().unwrap();
            let out = run_case(&mut ctx, case).await;
            if oracle["cases"].get(id) != Some(&out) {
                beda.push(format!(
                    "{id}:\n  karat  {out}\n  oracle {}",
                    oracle["cases"].get(id).unwrap_or(&Json::Null)
                ));
            }
            got.insert(id.to_owned(), out);
        }
        if std::env::var("S13_DUMP").is_ok() {
            println!("{}", serde_json::to_string_pretty(&got).unwrap());
        }
        assert!(
            beda.is_empty(),
            "{} kasus beda:\n{}",
            beda.len(),
            beda.join("\n")
        );
    }

    /// `validate_fields_for_doctype` atas semua DocType di snapshot: DocType yang gagal atau memberi pesan sama dengan
    /// oracle (kelas, `str(e)`, `message_log`).
    #[tokio::test]
    async fn semua_doctype_sama_dengan_oracle_db() {
        let Some(mut ctx) = db_ctx().await else {
            eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
            return;
        };
        let oracle: Json = serde_json::from_str(ORACLE).unwrap();
        let rows = karat_db::sql(
            &mut ctx.db,
            "select name from tabDocType order by name",
            &[],
        )
        .await
        .unwrap();
        let names: Vec<String> = rows
            .iter()
            .filter_map(|r| r.values().next().and_then(pyval::as_str).map(str::to_owned))
            .collect();
        assert!(names.len() > 300);
        let mut got = Map::new();
        for dt in &names {
            let r = validate_fields_for_doctype(&mut ctx, dt)
                .await
                .map(|()| None);
            let out = outcome(&mut ctx, r);
            ctx.db.rollback_and_chain().await.unwrap();
            if out != json!({"ok": true, "log": []}) {
                got.insert(dt.clone(), out);
            }
        }
        if std::env::var("S13_DUMP").is_ok() {
            println!("{}", serde_json::to_string_pretty(&got).unwrap());
        }
        assert_eq!(Json::Object(got), oracle["all_doctypes"]);
    }

    /// Keluaran skrip oracle (OE, handoff-s13 bagian 2) untuk [`CASES`] dan semua DocType.
    const ORACLE: &str = r#"{"cases": {
 "customize_utuh": {"ok": true, "log": []},
 "types_utuh": {"ok": true, "log": []},
 "user_utuh": {"ok": true, "log": []},
 "customized_custom_field": {"ok": true, "log": []},
 "single_unique_direset": {"ok": true, "log": []},
 "unique_nilai_ganda": {"exc": "NonUniqueError", "message": "KT Customize: Field 'Code' cannot be set as Unique as it has non-unique values", "log": [{"message": "KT Customize: Field 'Code' cannot be set as Unique as it has non-unique values", "as_table": false, "title": "Message", "indicator": "red", "raise_exception": 1}]},
 "unique_tanpa_ganda": {"ok": true, "log": []},
 "unique_fieldtype": {"exc": "NonUniqueError", "message": "KT Types: Fieldtype Small Text for Summary cannot be unique", "log": [{"message": "KT Types: Fieldtype Small Text for Summary cannot be unique", "as_table": false, "title": "Message", "indicator": "red", "raise_exception": 1}]},
 "unique_islocal": {"ok": true, "log": []},
 "search_index_teks": {"exc": "CannotIndexedError", "message": "KT Types:Fieldtype Text for Text cannot be indexed", "log": [{"message": "KT Types:Fieldtype Text for Text cannot be indexed", "as_table": false, "title": "Message", "indicator": "red", "raise_exception": 1}]},
 "link_beda_huruf": {"exc": "DoctypeLinkError", "message": "KT Customize: Options kt simple must be the same as doctype name KT Simple for the field Simple", "log": [{"message": "KT Customize: Options kt simple must be the same as doctype name KT Simple for the field Simple", "as_table": false, "title": "Message", "indicator": "red", "raise_exception": 1}]},
 "link_spasi_akhir": {"exc": "DoctypeLinkError", "message": "KT Customize: Options KT Simple  must be the same as doctype name KT Simple for the field Simple", "log": [{"message": "KT Customize: Options KT Simple  must be the same as doctype name KT Simple for the field Simple", "as_table": false, "title": "Message", "indicator": "red", "raise_exception": 1}]},
 "link_tidak_ada": {"exc": "WrongOptionsDoctypeLinkError", "message": "KT Customize: Options must be a valid DocType for field Simple in row 7", "log": [{"message": "KT Customize: Options must be a valid DocType for field Simple in row 7", "as_table": false, "title": "Message", "indicator": "red", "raise_exception": 1}]},
 "link_tanpa_opsi": {"exc": "DoctypeLinkError", "message": "KT Customize: Options required for Link or Table type field Simple in row 7", "log": [{"message": "KT Customize: Options required for Link or Table type field Simple in row 7", "as_table": false, "title": "Message", "indicator": "red", "raise_exception": 1}]},
 "table_bukan_child": {"exc": "ValidationError", "message": "Option <strong>KT Simple</strong> for field <strong>rows</strong> is not a child table", "log": [{"message": "Option <strong>KT Simple</strong> for field <strong>rows</strong> is not a child table", "as_table": false, "title": "Invalid Option", "indicator": "red", "raise_exception": 1}]},
 "child_punya_table": {"exc": "ValidationError", "message": "'In Grid View' not allowed for type Table in row 1", "log": [{"message": "'In Grid View' not allowed for type Table in row 1", "as_table": false, "title": "Message", "indicator": "red", "raise_exception": 1}]},
 "multiselect_tanpa_link": {"exc": "ValidationError", "message": "DocType <b>KT Child</b> provided for the field <b>tags</b> must have atleast one Link field", "log": [{"message": "DocType <b>KT Child</b> provided for the field <b>tags</b> must have atleast one Link field", "as_table": false, "title": "Message", "indicator": "red", "raise_exception": 1}]},
 "multiselect_tidak_ada": {"exc": "DoesNotExistError", "message": "DocType KT Tidak Ada not found", "log": [{"message": "DocType KT Tidak Ada not found", "as_table": false, "title": "Message", "indicator": "red", "raise_exception": 1}]},
 "vue_island_tidak_ada": {"exc": "ValidationError", "message": "Island \"karat.tidak.ada\" is not on this site.", "log": [{"message": "Island \"karat.tidak.ada\" is not on this site.", "as_table": false, "title": "Missing Island", "indicator": "red", "raise_exception": 1}]},
 "vue_tanpa_opsi": {"exc": "ValidationError", "message": "Options required for Vue Component field <strong>Vue</strong>", "log": [{"message": "Options required for Vue Component field <strong>Vue</strong>", "as_table": false, "title": "Missing Island", "indicator": "red", "raise_exception": 1}]},
 "fold_ganda": {"exc": "ValidationError", "message": "There can be only one Fold in a form", "log": [{"message": "There can be only one Fold in a form", "as_table": false, "title": "Message", "indicator": "red", "raise_exception": 1}]},
 "fold_bukan_sebelum_section": {"exc": "ValidationError", "message": "Fold must come before a Section Break", "log": [{"message": "Fold must come before a Section Break", "as_table": false, "title": "Message", "indicator": "red", "raise_exception": 1}]},
 "search_field_no_value": {"exc": "ValidationError", "message": "Search field html_block is not valid", "log": [{"message": "Search field html_block is not valid", "as_table": false, "title": "Message", "indicator": "red", "raise_exception": 1}]},
 "search_field_koma_akhir": {"exc": "ValidationError", "message": "Search field  is not valid", "log": [{"message": "Search field  is not valid", "as_table": false, "title": "Message", "indicator": "red", "raise_exception": 1}]},
 "title_field_tidak_ada": {"exc": "InvalidFieldNameError", "message": "Title field must be a valid fieldname", "log": [{"message": "Title field must be a valid fieldname", "as_table": false, "title": "Message", "indicator": "red", "raise_exception": 1}]},
 "title_pola_salah": {"exc": "InvalidFieldNameError", "message": "{nama} is not a valid fieldname pattern. It should be {field_name}.", "log": [{"message": "{nama} is not a valid fieldname pattern. It should be {field_name}.", "as_table": false, "title": "Message", "indicator": "red", "raise_exception": 1}]},
 "title_pola_benar": {"ok": true, "log": [{"message": "<strong>Title</strong> is an invalid Data field.<br><br>Only Options allowed for Data field are:<br><ul><li>Email</li><li>Name</li><li>Phone</li><li>URL</li><li>Barcode</li><li>IBAN</li></ul>", "as_table": false, "title": "Invalid Data Field", "alert": 1}]},
 "timeline_bukan_link": {"exc": "InvalidFieldNameError", "message": "Timeline field must be a Link or Dynamic Link", "log": [{"message": "Timeline field must be a Link or Dynamic Link", "as_table": false, "title": "Message", "indicator": "red", "raise_exception": 1}]},
 "timeline_link": {"ok": true, "log": []},
 "image_bukan_attach_image": {"exc": "InvalidFieldNameError", "message": "Image field must be of type Attach Image", "log": [{"message": "Image field must be of type Attach Image", "as_table": false, "title": "Message", "indicator": "red", "raise_exception": 1}]},
 "image_caret": {"ok": true, "log": []},
 "image_tidak_ada": {"exc": "InvalidFieldNameError", "message": "Image field must be a valid fieldname", "log": [{"message": "Image field must be a valid fieldname", "as_table": false, "title": "Message", "indicator": "red", "raise_exception": 1}]},
 "sort_field_dengan_urutan": {"exc": "InvalidFieldNameError", "message": "Sort field posting_dt desc must be a valid fieldname", "log": [{"message": "Sort field posting_dt desc must be a valid fieldname", "as_table": false, "title": "Message", "indicator": "red", "raise_exception": 1}]},
 "sort_field_koma": {"ok": true, "log": []},
 "sort_field_koma_kosong": {"exc": "IndexError", "message": "list index out of range", "log": []},
 "website_search_tanpa_title": {"exc": "ValidationError", "message": "Field \"title\" is mandatory if \"Website Search Field\" is set.", "log": [{"message": "Field \"title\" is mandatory if \"Website Search Field\" is set.", "as_table": false, "title": "Missing Field", "indicator": "red", "raise_exception": 1}]},
 "website_search_tidak_ada": {"exc": "InvalidFieldNameError", "message": "Website Search Field must be a valid fieldname", "log": [{"message": "Website Search Field must be a valid fieldname", "as_table": false, "title": "Message", "indicator": "red", "raise_exception": 1}]},
 "is_published_tidak_ada": {"exc": "InvalidFieldNameError", "message": "Is Published Field must be a valid fieldname", "log": [{"message": "Is Published Field must be a valid fieldname", "as_table": false, "title": "Message", "indicator": "red", "raise_exception": 1}]},
 "dynamic_link_salah": {"exc": "ValidationError", "message": "Options 'Dynamic Link' type of field must point to another Link Field with options as 'DocType'", "log": [{"message": "Options 'Dynamic Link' type of field must point to another Link Field with options as 'DocType'", "as_table": false, "title": "Message", "indicator": "red", "raise_exception": 1}]},
 "rating_di_luar": {"exc": "ValidationError", "message": "Options for Rating field can range from 3 to 10", "log": [{"message": "Options for Rating field can range from 3 to 10", "as_table": false, "title": "Message", "indicator": "red", "raise_exception": 1}]},
 "rating_bukan_angka": {"exc": "ValueError", "message": "invalid literal for int() with base 10: 'lima'", "log": []},
 "data_opsi_alert": {"ok": true, "log": [{"message": "<strong>Email</strong> is an invalid Data field.<br><br>Only Options allowed for Data field are:<br><ul><li>Email</li><li>Name</li><li>Phone</li><li>URL</li><li>Barcode</li><li>IBAN</li></ul>", "as_table": false, "title": "Invalid Data Field", "alert": 1}]},
 "select_default_luar": {"exc": "ValidationError", "message": "Default value for <strong>kind</strong> must be in the list of options.", "log": [{"message": "Default value for <strong>kind</strong> must be in the list of options.", "as_table": false, "title": "Message", "indicator": "red", "raise_exception": 1}]},
 "select_opsi_dirapikan": {"ok": true, "log": []},
 "check_default_salah": {"exc": "ValidationError", "message": "The default value for the Check field <strong>Flag</strong> must be either '0' or '1'", "log": [{"message": "The default value for the Check field <strong>Flag</strong> must be either '0' or '1'", "as_table": false, "title": "Message", "indicator": "red", "raise_exception": 1}]},
 "check_default_spasi": {"ok": true, "log": []},
 "list_view_html": {"exc": "ValidationError", "message": "'In List View' not allowed for type HTML in row 46", "log": [{"message": "'In List View' not allowed for type HTML in row 46", "as_table": false, "title": "Message", "indicator": "red", "raise_exception": 1}]},
 "global_search_heading": {"exc": "ValidationError", "message": "'In Global Search' not allowed for type Heading in row 45", "log": [{"message": "'In Global Search' not allowed for type Heading in row 45", "as_table": false, "title": "Message", "indicator": "red", "raise_exception": 1}]},
 "mandatory_section": {"exc": "IllegalMandatoryError", "message": "KT Types: Field Links of type Section Break cannot be mandatory", "log": [{"message": "KT Types: Field Links of type Section Break cannot be mandatory", "as_table": false, "title": "Message", "indicator": "red", "raise_exception": 1}]},
 "hidden_mandatory": {"exc": "HiddenAndMandatoryWithoutDefaultError", "message": "KT Types: Field Title in row 1 cannot be hidden and mandatory without default", "log": [{"message": "KT Types: Field Title in row 1 cannot be hidden and mandatory without default", "as_table": false, "title": "Message", "indicator": "red", "raise_exception": 1}]},
 "presisi_lebih_dari_length": {"exc": "ValidationError", "message": "Precision (6) for <strong>Amount</strong> cannot be greater than its length (5).", "log": [{"message": "Precision (6) for <strong>Amount</strong> cannot be greater than its length (5).", "as_table": false, "title": "Message", "indicator": "red", "raise_exception": 1}]},
 "link_filters_bukan_json": {"exc": "ValidationError", "message": "Invalid Filters for field <strong>Ref Simple</strong>. Filters must be valid JSON.", "log": [{"message": "Invalid Filters for field <strong>Ref Simple</strong>. Filters must be valid JSON.", "as_table": false, "title": "Message", "indicator": "red", "raise_exception": 1}]},
 "link_filters_bentuk": {"exc": "ValidationError", "message": "Invalid Filters for field <strong>Ref Simple</strong>. Filters must be a list of filters, where each filter is a list with four values: doctype, fieldname, operator, and value.", "log": [{"message": "Invalid Filters for field <strong>Ref Simple</strong>. Filters must be a list of filters, where each filter is a list with four values: doctype, fieldname, operator, and value.", "as_table": false, "title": "Message", "indicator": "red", "raise_exception": 1}]},
 "link_filters_nan": {"ok": true, "log": []},
 "gallery_bukan_file": {"exc": "ValidationError", "message": "Attachment Gallery filters must target File.", "log": [{"message": "Attachment Gallery filters must target File.", "as_table": false, "title": "Message", "indicator": "red", "raise_exception": 1}]},
 "depends_on_penugasan": {"exc": "ValidationError", "message": "Invalid Depends On condition", "log": [{"message": "Invalid Depends On condition", "as_table": false, "title": "Message", "indicator": "red", "raise_exception": 1}]},
 "depends_on_eval": {"ok": true, "log": []},
 "max_height_salah": {"exc": "ValidationError", "message": "Max for <strong>body</strong> height must be in px, em, rem", "log": [{"message": "Max for <strong>body</strong> height must be in px, em, rem", "as_table": false, "title": "Message", "indicator": "red", "raise_exception": 1}]},
 "fetch_from_diri": {"exc": "ValidationError", "message": "Count contains an invalid Fetch From expression, Fetch From can't be self-referential.", "log": [{"message": "Count contains an invalid Fetch From expression, Fetch From can't be self-referential.", "as_table": false, "title": "Recursive Fetch From", "indicator": "red", "raise_exception": 1}]},
 "fieldname_ganda": {"exc": "UniqueFieldnameError", "message": "KT Types: Fieldname title appears multiple times in rows 1, 54", "log": [{"message": "KT Types: Fieldname title appears multiple times in rows 1, 54", "as_table": false, "title": "Message", "indicator": "red", "raise_exception": 1}]},
 "fieldname_reserved_keyword": {"exc": "ValidationError", "message": "<strong>KT Types</strong>: fieldname cannot be set to reserved keyword <strong>flags</strong>", "log": [{"message": "<strong>KT Types</strong>: fieldname cannot be set to reserved keyword <strong>flags</strong>", "as_table": false, "title": "Invalid Fieldname", "indicator": "red", "raise_exception": 1}]},
 "fieldname_autoname": {"exc": "ValidationError", "message": "<strong>KT Types</strong>: fieldname cannot be set to reserved field <strong>autoname</strong> in DocType", "log": [{"message": "<strong>KT Types</strong>: fieldname cannot be set to reserved field <strong>autoname</strong> in DocType", "as_table": false, "title": "Invalid Fieldname", "indicator": "red", "raise_exception": 1}]},
 "fieldname_karakter": {"exc": "InvalidColumnName", "message": "Fieldname <strong>catatan-rahasia x</strong> cannot have special characters like \"-\", \" \"", "log": [{"message": "Fieldname <strong>catatan-rahasia x</strong> cannot have special characters like \"-\", \" \"", "as_table": false, "title": "Message", "indicator": "red", "raise_exception": 1}]},
 "fieldname_panjang": {"exc": "ValidationError", "message": "Fieldname is limited to 64 characters (abcdefghijabcdefghijabcdefghijabcdefghijabcdefghijabcdefghijabcde)", "log": [{"message": "Fieldname is limited to 64 characters (abcdefghijabcdefghijabcdefghijabcdefghijabcdefghijabcdefghijabcde)", "as_table": false, "title": "Message", "indicator": "red", "raise_exception": 1}]},
 "fieldname_none": {"exc": "TypeError", "message": "expected string or bytes-like object, got 'NoneType'", "log": []},
 "links_kolom_salah": {"exc": "InvalidFieldNameError", "message": "Document Links Row #1: Invalid doctype or fieldname.<br>(1054, \"Unknown column 'kolom_tidak_ada' in 'WHERE'\")", "log": [{"message": "Document Links Row #1: Invalid doctype or fieldname.<br>(1054, \"Unknown column 'kolom_tidak_ada' in 'WHERE'\")", "as_table": false, "title": "Message", "indicator": "red", "raise_exception": 1}]},
 "links_doctype_salah": {"exc": "InvalidFieldNameError", "message": "Document Links Row #1: Invalid doctype or fieldname.<br>DocType KT Tidak Ada not found", "log": [{"message": "Document Links Row #1: Invalid doctype or fieldname.<br>DocType KT Tidak Ada not found", "as_table": false, "title": "Message", "indicator": "red", "raise_exception": 1}]},
 "links_internal_tanpa_parent": {"exc": "ValidationError", "message": "Document Links Row #1: Parent DocType is mandatory for internal links", "log": [{"message": "Document Links Row #1: Parent DocType is mandatory for internal links", "as_table": false, "title": "Parent Missing", "indicator": "red", "raise_exception": 1}]},
 "links_internal_tanpa_table": {"exc": "ValidationError", "message": "Document Links Row #1: Table Fieldname is mandatory for internal links", "log": [{"message": "Document Links Row #1: Table Fieldname is mandatory for internal links", "as_table": false, "title": "Table Fieldname Missing", "indicator": "red", "raise_exception": 1}]},
 "links_internal_field_salah": {"exc": "ValidationError", "message": "Document Links Row #1: Could not find field <strong>baris</strong> in <strong>KT Parent</strong> DocType", "log": [{"message": "Document Links Row #1: Could not find field <strong>baris</strong> in <strong>KT Parent</strong> DocType", "as_table": false, "title": "Invalid Table Fieldname", "indicator": "red", "raise_exception": 1}]},
 "links_internal_benar": {"ok": true, "log": []},
 "links_filter_notifikasi": {"ok": true, "log": []},
 "series_dipakai": {"exc": "ValidationError", "message": "Series KTS- already used in KT Submittable", "log": [{"message": "Series KTS- already used in KT Submittable", "as_table": false, "title": "Message", "indicator": "red", "raise_exception": 1}]},
 "series_hash": {"ok": true, "log": []},
 "series_naming_series_otomatis": {"ok": true, "log": [{"message": "Warning: Naming is not set", "as_table": false, "title": "Message", "indicator": "yellow", "alert": 1}]},
 "series_field_tidak_ada": {"exc": "ValidationError", "message": "Invalid fieldname 'nope' in autoname", "log": [{"message": "Invalid fieldname 'nope' in autoname", "as_table": false, "title": "Message", "indicator": "red", "raise_exception": 1}]},
 "series_field_ada": {"ok": true, "log": []},
 "series_tanpa_field_naming_series": {"exc": "ValidationError", "message": "Fieldname called <strong>naming_series</strong> must exist to enable autonaming", "log": [{"message": "Fieldname called <strong>naming_series</strong> must exist to enable autonaming", "as_table": false, "title": "Field Missing", "indicator": "red", "raise_exception": 1}]},
 "series_kosong_toast": {"ok": true, "log": [{"message": "Warning: Naming is not set", "as_table": false, "title": "Message", "indicator": "yellow", "alert": 1}]},
 "series_kosong_user": {"ok": true, "log": []},
 "series_kosong_single": {"ok": true, "log": []},
 "series_format": {"ok": true, "log": []},
 "autoinc_ada_data": {"exc": "ValidationError", "message": "Can only change to/from Autoincrement naming rule when there is no data in the doctype", "log": [{"message": "Can only change to/from Autoincrement naming rule when there is no data in the doctype", "as_table": false, "title": "Message", "indicator": "red", "raise_exception": 1}]},
 "autoinc_dari_autoinc": {"exc": "ValidationError", "message": "Can only change to/from Autoincrement naming rule when there is no data in the doctype", "log": [{"message": "Can only change to/from Autoincrement naming rule when there is no data in the doctype", "as_table": false, "title": "Message", "indicator": "red", "raise_exception": 1}]},
 "autoinc_single": {"ok": true, "ret": false, "log": []},
 "autoinc_tanpa_data": {"ok": true, "ret": true, "log": []},
 "autoinc_tidak_berubah": {"ok": true, "ret": false, "log": []},
 "autoinc_customize_form": {"exc": "ValidationError", "message": "Cannot change to/from autoincrement autoname in Customize Form", "log": [{"message": "Cannot change to/from autoincrement autoname in Customize Form", "as_table": false, "title": "Message", "indicator": "red", "raise_exception": 1}]},
 "autoinc_customize_form_sama": {"ok": true, "ret": false, "log": []},
 "conflict_save": {"exc": "ValidationError", "message": "Fieldname save conflicting with meta object", "log": [{"message": "Fieldname save conflicting with meta object", "as_table": false, "title": "Message", "indicator": "red", "raise_exception": 1}]},
 "conflict_title": {"ok": true, "log": []},
 "conflict_meta": {"exc": "ValidationError", "message": "Fieldname meta conflicting with meta object", "log": [{"message": "Fieldname meta conflicting with meta object", "as_table": false, "title": "Message", "indicator": "red", "raise_exception": 1}]},
 "conflict_docstatus": {"exc": "ValidationError", "message": "Fieldname docstatus conflicting with meta object", "log": [{"message": "Fieldname docstatus conflicting with meta object", "as_table": false, "title": "Message", "indicator": "red", "raise_exception": 1}]},
 "conflict_name": {"ok": true, "log": []},
 "conflict_dunder_init": {"exc": "ValidationError", "message": "Fieldname __init__ conflicting with meta object", "log": [{"message": "Fieldname __init__ conflicting with meta object", "as_table": false, "title": "Message", "indicator": "red", "raise_exception": 1}]},
 "conflict_virtual": {"ok": true, "log": [{"message": "Fieldname as_dict conflicting with meta object", "as_table": false, "title": "Message"}]},
 "conflict_user_method": {"exc": "ValidationError", "message": "Fieldname add_roles conflicting with meta object", "log": [{"message": "Fieldname add_roles conflicting with meta object", "as_table": false, "title": "Message", "indicator": "red", "raise_exception": 1}]},
 "conflict_user_property": {"exc": "ValidationError", "message": "Fieldname active_sessions conflicting with meta object", "log": [{"message": "Fieldname active_sessions conflicting with meta object", "as_table": false, "title": "Message", "indicator": "red", "raise_exception": 1}]},
 "conflict_user_field": {"ok": true, "log": []},
 "conflict_file_init_attr": {"ok": true, "log": []},
 "conflict_file_content": {"ok": true, "log": []},
 "conflict_tree_fixture": {"ok": true, "log": []},
 "conflict_todo_hook": {"exc": "ValidationError", "message": "Fieldname on_update conflicting with meta object", "log": [{"message": "Fieldname on_update conflicting with meta object", "as_table": false, "title": "Message", "indicator": "red", "raise_exception": 1}]},
 "conflict_custom_field_ada": {"ok": true, "log": []},
 "conflict_submit_kolom": {"exc": "ValidationError", "message": "Fieldname submit conflicting with meta object", "log": [{"message": "Fieldname submit conflicting with meta object", "as_table": false, "title": "Message", "indicator": "red", "raise_exception": 1}]},
 "conflict_table_field": {"ok": true, "log": []},
 "conflict_connected_app_method": {"exc": "ValidationError", "message": "Fieldname get_scopes conflicting with meta object", "log": [{"message": "Fieldname get_scopes conflicting with meta object", "as_table": false, "title": "Message", "indicator": "red", "raise_exception": 1}]},
 "conflict_connected_app_field": {"ok": true, "log": []},
 "decimal_pendek": {"exc": "ValidationError", "message": "Length of <strong>Harga</strong> must be between 21 and 65", "log": [{"message": "Length of <strong>Harga</strong> must be between 21 and 65", "as_table": false, "title": "Invalid Length", "indicator": "red", "raise_exception": 1}]},
 "decimal_tidak_berubah": {"ok": true, "log": []},
 "decimal_maks": {"exc": "ValidationError", "message": "Length of <strong>x</strong> must be between 21 and 65", "log": [{"message": "Length of <strong>x</strong> must be between 21 and 65", "as_table": false, "title": "Invalid Length", "indicator": "red", "raise_exception": 1}]},
 "email_benar": {"ok": true, "log": []},
 "email_subject_salah_tipe": {"exc": "ValidationError", "message": "Subject Field type should be Data, Text, Long Text, Small Text, Text Editor", "log": [{"message": "Subject Field type should be Data, Text, Long Text, Small Text, Text Editor", "as_table": false, "title": "Message", "indicator": "red", "raise_exception": 1}]},
 "email_sender_kosong": {"exc": "AttributeError", "message": "'NoneType' object has no attribute 'options'", "log": []},
 "email_sender_bukan_email": {"exc": "ValidationError", "message": "Sender Field should have Email in options", "log": [{"message": "Sender Field should have Email in options", "as_table": false, "title": "Message", "indicator": "red", "raise_exception": 1}]},
 "email_mati": {"ok": true, "log": []}
}, "all_doctypes": {
 "Automation Action": {"ok": true, "log": [{"message": "<strong>Step Type</strong> is an invalid Data field.<br><br>Only Options allowed for Data field are:<br><ul><li>Email</li><li>Name</li><li>Phone</li><li>URL</li><li>Barcode</li><li>IBAN</li></ul>", "as_table": false, "title": "Invalid Data Field", "alert": 1}]},
 "Data Import Value Mapping": {"exc": "HiddenAndMandatoryWithoutDefaultError", "message": "Data Import Value Mapping: Field Column in row 8 cannot be hidden and mandatory without default", "log": [{"message": "Data Import Value Mapping: Field Column in row 8 cannot be hidden and mandatory without default", "as_table": false, "title": "Message", "indicator": "red", "raise_exception": 1}]},
 "Flow Provider": {"exc": "NonUniqueError", "message": "Flow Provider: Fieldtype Autocomplete for Provider cannot be unique", "log": [{"message": "Flow Provider: Fieldtype Autocomplete for Provider cannot be unique", "as_table": false, "title": "Message", "indicator": "red", "raise_exception": 1}]}
}}"#;
}
