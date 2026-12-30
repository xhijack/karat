//! DocType meta validation (prerequisite of FR-DESK-8, reused in M6 FR-DESK-10; plan M5 section 3.2 S13, M5-D10 d).
//!
//! Port of `frappe/core/doctype/doctype/doctype.py` (v16.63.1):
//!
//! - [`validate_fields_for_doctype`] (1349-1352): fresh meta, then [`validate_links_table_fieldnames`] and
//!   [`validate_fields`].
//! - [`validate_fields`] (1375-1938): the 31 nested checks that are called (`check_width` and `check_precision`
//!   are defined upstream but never called, so they are not ported), same order and mutations: `permlevel`
//!   0, `allow_bulk_edit` 0, Select options tidied, `fetch_from` stripped, Check default `"0"`, `unique` and
//!   `search_index` 0 for Single. Pure checks return [`Fail`] (exact message, tested per check);
//!   those that need DB/meta use `Ctx`.
//! - Companions: [`validate_series`] (1172-1220, `validate_empty_name` 1223-1234),
//!   [`validate_autoincrement_autoname`] (1237-1275), [`validate_decimal_length`] (1355-1371),
//!   [`get_fields_not_allowed_in_list_view`] (1941-1946), [`check_fieldname_conflicts`] (2140-2149, manifest of
//!   class attributes `dir()` in `data/core_controllers.v16.63.1.json`), [`check_email_append_to`] (2156-2184).
//!
//! - Other `DocType.validate` steps (215-260, 307-1130, FR-DESK-10 M6 S9): [`validate_doctype_head`] and
//!   [`validate_doctype_tail`] assemble them in upstream order; every step also stands alone so that its message
//!   can be tested. `before_insert` = [`default_permission_row`].
//!
//! Users: S16 (Custom Field, Property Setter, Customize Form; `docs/m5/interfaces.md` section 10) and M6 (the
//! DocType controller). `frappe.flags.in_patch`, `in_fixtures`, `in_install`, and `in_migrate` are read from
//! `ctx.flags` (`RequestFlags`) with the complete upstream conditions. `in_ci` (`os.environ["CI"]`, Frappe CI only:
//! the checks still run during `in_migrate`) is not read.
//!
//! Deliberate difference from Python objects: `validate_fields_for_doctype` mutates a copy of the meta, not the
//! object that is also kept in the process's `client_cache` (upstream: the mutations above are visible to the next
//! `get_meta` in the same process until the cache is dropped; all upstream callers drop the cache of that DocType
//! afterwards).

use crate::controller::{ControllerRegistry, DocController, Status, registry};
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
use std::sync::{Arc, OnceLock};

/// One document/row attribute (`__dict__`).
pub type Row = IndexMap<String, Value>;

// --- Failures ---

/// Failure of a check before it is raised through `Ctx` (pure tests compare the exact class, message, and title).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fail {
    /// `frappe.throw(message, exc, title=title)`: a red message in `message_log`, then the exception.
    Throw {
        exc: ExcType,
        message: String,
        title: Option<&'static str>,
    },
    /// A normal Python exception without `msgprint` (`TypeError`, `ValueError`, `IndexError`, `AttributeError`,
    /// mysqlclient's `ProgrammingError`).
    Raise { exc: ExcType, message: String },
}

impl Fail {
    /// `frappe.throw(message)` (`ValidationError`, without a title).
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

    /// A typed `FrappeError` from another validator (e.g. `validate_column_name` S12) created with
    /// `FrappeError::throw`.
    fn from_thrown(e: FrappeError) -> Self {
        Self::Throw {
            exc: e.exc,
            message: e.message,
            title: None,
        }
    }

    /// Exception class.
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

    /// Raise through `Ctx`: `Throw` writes the red message to `message_log` like `frappe.throw`; `Raise` has no
    /// message.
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

/// `Result<T, Fail>` -> `FrappeResult<T>` through `Ctx`.
fn lift<T>(ctx: &mut Ctx, r: Result<T, Fail>) -> FrappeResult<T> {
    r.map_err(|f| f.into_error(ctx))
}

// --- Validated objects ---

/// A field or link row (`DocField`/`DocType Link` in meta, or a child document in a DocType/Customize Form
/// document).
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

/// The `meta` object that `validate_fields(meta)` accepts: the `Meta` of `validate_fields_for_doctype`
/// ([`DocMeta`]) or the DocType document itself (`DocType.validate` calls `validate_fields(self)`, M6; a
/// [`Document`] with children `fields`/`links`).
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

// --- Python value semantics ---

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
        Some(v @ Value::Json(j @ (Json::Array(_) | Json::Object(_)))) => {
            pyval::py_repr_json(j).unwrap_or_else(|| pyval::cstr(v))
        }
        Some(v) => pyval::cstr(v),
    }
}

/// `str(d.<key>)`.
fn s(r: &Row, key: &str) -> String {
    py_str(r.get(key))
}

/// `a or b`, then `str()`: `docfield.label or docfield.fieldname`.
fn label_or_fieldname(r: &Row) -> String {
    if truthy(r, "label") {
        s(r, "label")
    } else {
        s(r, "fieldname")
    }
}

/// Python's `a == b` for attributes that may not exist (`None`).
fn py_eq_opt(a: Option<&Value>, b: Option<&Value>) -> bool {
    pyval::py_eq(a.unwrap_or(&Value::Null), b.unwrap_or(&Value::Null))
}

/// `v.<attr>` that the type of `v` does not have: Python `AttributeError`.
fn no_attr(v: &Value, attr: &str) -> Fail {
    Fail::raise(
        ExcType::AttributeError,
        format!("'{}' object has no attribute '{attr}'", py_type_name(v)),
    )
}

/// `v` as a `str` for a call of the `str` method `<attr>` (`split`, `strip`, `startswith`); other JSON values do
/// not have that method ([`no_attr`]).
fn str_of<'a>(v: &'a Value, attr: &str) -> Result<&'a str, Fail> {
    pyval::as_str(v).ok_or_else(|| no_attr(v, attr))
}

/// An `re` function on a value that is not a `str`: Python `TypeError`.
fn not_string(v: &Value) -> Fail {
    Fail::raise(
        ExcType::TypeError,
        format!(
            "expected string or bytes-like object, got '{}'",
            py_type_name(v)
        ),
    )
}

/// `needle in v`: part of a `str`, member of a list, key of a dict; other types -> `TypeError` (Python 3.14 text).
fn py_contains(v: &Value, needle: &str) -> Result<bool, Fail> {
    match v {
        Value::Json(Json::Array(items)) => Ok(items.iter().any(|i| i.as_str() == Some(needle))),
        Value::Json(Json::Object(map)) => Ok(map.contains_key(needle)),
        _ => match pyval::as_str(v) {
            Some(s) => Ok(s.contains(needle)),
            None => Err(Fail::raise(
                ExcType::TypeError,
                format!(
                    "argument of type '{}' is not a container or iterable",
                    py_type_name(v)
                ),
            )),
        },
    }
}

/// `d.<key>` when truthy.
fn truthy_value<'a>(r: &'a Row, key: &str) -> Option<&'a Value> {
    r.get(key).filter(|v| value_truthy(Some(v)))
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

/// `meta.<key>` as a Python value.
fn attr_truthy<H: FieldsHost + ?Sized>(h: &H, key: &str) -> bool {
    value_truthy(h.attr(key))
}

/// `meta.get(key)` when truthy, as `str()`.
fn attr_text<H: FieldsHost + ?Sized>(h: &H, key: &str) -> Option<String> {
    let v = h.attr(key)?;
    value_truthy(Some(v)).then(|| pyval::cstr(v))
}

/// `meta.<key>` when truthy.
fn attr_value<'a, H: FieldsHost + ?Sized>(h: &'a H, key: &str) -> Option<&'a Value> {
    h.attr(key).filter(|v| value_truthy(Some(v)))
}

/// `value` when it is in `fieldname_list`. A value that is not a `str` is never in it: a fieldname is always a
/// `str` after `check_illegal_characters`.
fn known_field<'a>(names: &[Option<String>], value: &'a Value) -> Option<&'a str> {
    pyval::as_str(value).filter(|f| in_list(names, f))
}

/// `[d.fieldname for d in fields]` (non-str values are recorded as `None`: never equal to text).
fn fieldname_list<H: FieldsHost + ?Sized>(h: &H) -> Vec<Option<String>> {
    h.rows()
        .iter()
        .map(|r| text(r.values(), "fieldname").map(str::to_owned))
        .collect()
}

fn in_list(list: &[Option<String>], x: &str) -> bool {
    list.iter().any(|f| f.as_deref() == Some(x))
}

/// `meta.get("fields", {"fieldname": value})` (`model/document.py:_filter`): text that starts with `^` is matched
/// with `startswith`, otherwise `==`.
fn filter_by_fieldname<'a, R: FieldRow>(rows: &'a [R], value: &str) -> Vec<&'a Row> {
    rows.iter()
        .map(FieldRow::values)
        .filter(|r| match value.strip_prefix('^') {
            Some(prefix) => text(r, "fieldname").unwrap_or_default().starts_with(prefix),
            None => text(r, "fieldname") == Some(value),
        })
        .collect()
}

// --- Upstream constants ---

/// `check_invalid_fieldnames.RESERVED_DOCFIELD_NAMES`.
const RESERVED_DOCFIELD_NAMES: [&str; 1] = ["autoname"];
/// `check_unique_and_text`: fieldtypes that may be `unique`.
const UNIQUE_FIELDTYPES: [&str; 4] = ["Data", "Link", "Read Only", "Int"];
/// `check_unique_and_text`: text fieldtypes that may not have `search_index`.
const UNINDEXABLE_FIELDTYPES: [&str; 5] =
    ["Text", "Long Text", "Small Text", "Code", "Text Editor"];
/// `check_illegal_depends_on_conditions.depends_on_fields` and `frappe.unscrub(field)`.
const DEPENDS_ON_FIELDS: [(&str, &str); 4] = [
    ("depends_on", "Depends On"),
    ("collapsible_depends_on", "Collapsible Depends On"),
    ("mandatory_depends_on", "Mandatory Depends On"),
    ("read_only_depends_on", "Read Only Depends On"),
];
/// `check_email_append_to`: fieldtype Subject Field.
const SUBJECT_FIELDTYPES: [&str; 5] = ["Data", "Text", "Long Text", "Small Text", "Text Editor"];

// --- Checks per field (validate_fields, first part) ---

/// `check_illegal_characters(fieldname)` = `database/schema.py:validate_column_name` (S12,
/// `karat_db::schema::validate_column_name`); a fieldname that is not text -> `TypeError` of `re.findall`. Returns
/// the fieldname that passed.
fn check_illegal_characters(fieldname: Option<&Value>) -> Result<String, Fail> {
    match fieldname.and_then(pyval::as_str) {
        Some(f) => karat_db::schema::validate_column_name(f)
            .map(str::to_owned)
            .map_err(Fail::from_thrown),
        None => Err(not_string(fieldname.unwrap_or(&Value::Null))),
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

/// `check_hidden_and_mandatory(docname, d)`; `in_migrate` = `frappe.flags.in_migrate`.
fn check_hidden_and_mandatory(docname: &str, d: &Row, in_migrate: bool) -> Result<(), Fail> {
    if truthy(d, "hidden") && truthy(d, "reqd") && !truthy(d, "default") && !in_migrate {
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

/// The pure part of `check_unique_and_text(docname, d)` before the duplicate value query: the Single mutation, then
/// the fieldtypes that may not be unique. Returns `true` when the duplicate value query must run (`unique` and not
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

/// The tail of `check_unique_and_text`: a text fieldtype with `search_index`.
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

/// The duplicate value query of `check_unique_and_text`: `frappe.db.has_column(d.parent, d.fieldname)` (no table ->
/// `TableMissingError("DocType", parent)`), then `select <f>, count(*) from tab<parent> where ifnull(<f>, '') != ''
/// group by <f> having count(*) > 1 limit 1`; a truthy first value -> `NonUniqueError`.
async fn unique_values_check(ctx: &mut Ctx, docname: &str, d: &Row) -> FrappeResult<()> {
    let Some(parent) = text(d, "parent").map(str::to_owned) else {
        // `"tab" + doctype` with `None` in `get_table_columns`.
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

/// `check_table_multiselect_option(docfield)`: the options DocType of a Table MultiSelect must have a Link field
/// (`frappe.get_meta(doctype)`; the DocType does not exist -> `DoesNotExistError` from meta).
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

/// `scrub_options_in_select(field)`: every line of the Select options is stripped (`str.strip`); empty lines are
/// dropped except the first. Only `None` is skipped: other values that are not a `str`, falsy ones included, ->
/// `AttributeError`.
fn scrub_options_in_select(d: &mut Row) -> Result<(), Fail> {
    if !ft_is(d, "Select") {
        return Ok(());
    }
    let Some(options) =
        get(d, "options").filter(|v| !matches!(v, Value::Null | Value::Json(Json::Null)))
    else {
        return Ok(());
    };
    let scrubbed: Vec<&str> = str_of(options, "split")?
        .split('\n')
        .enumerate()
        .filter_map(|(i, o)| {
            let o = py_strip(o);
            (i == 0 || !o.is_empty()).then_some(o)
        })
        .collect();
    let joined = scrubbed.join("\n");
    d.insert("options".into(), Value::Str(joined));
    Ok(())
}

/// `validate_fetch_from(field)`: `fetch_from` is stripped; a source equal to its own fieldname is rejected.
fn validate_fetch_from(d: &mut Row) -> Result<(), Fail> {
    let Some(fetch_from) = truthy_value(d, "fetch_from") else {
        return Ok(());
    };
    let fetch_from = py_strip(str_of(fetch_from, "strip")?).to_owned();
    d.insert("fetch_from".into(), Value::Str(fetch_from.clone()));
    let Some((source, _)) = fetch_from.split_once('.') else {
        return Ok(());
    };
    if text(d, "fieldname") == Some(source) {
        // `_(field.label, context=field.parent)`: without a translation, the label as is (`None` -> "None").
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

/// `validate_data_field_type(docfield)`: Data options outside `data_field_options` only give a `msgprint` alert.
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

/// `check_decimal_config(docfield)`: the precision of Currency/Float/Percent may not exceed `length`.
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

/// `validate_link_filters(docfield)`: `link_filters` must be JSON (`json.loads`) that is a list of four-element
/// filters; Attachment Gallery may filter only on File.
fn validate_link_filters(d: &Row) -> Result<(), Fail> {
    if !truthy(d, "link_filters") {
        return Ok(());
    }
    let who = bold(&label_or_fieldname(d));
    // `json.loads` of a non-str value -> `TypeError`, caught together with `ValueError`.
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

// --- Checks per field (second part, `if not frappe.flags.in_migrate`) ---

/// `check_unique_fieldname(docname, fieldname)`: `str(df.idx)` of all rows with the same fieldname.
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

/// The pure part of `check_link_table_options`: options are mandatory for Link/Table/Table MultiSelect;
/// `Ok(Some(options))` when the options must be looked up in `tabDocType` (not `[Select]` and not the parent
/// DocType).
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

/// The tail of `check_link_table_options`: `frappe.db.get_value("DocType", d.options, "name")` (case-insensitive
/// collation) does not exist -> `WrongOptionsDoctypeLinkError`; different case -> `DoctypeLinkError` (upstream
/// raises before the "fix case" branch gets to change the options).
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

/// `check_dynamic_link_options(d)`: Dynamic Link options point to a Link field with options `DocType` or a Select.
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

/// `DEPENDS_ON_PATTERN.match(s)` with `DEPENDS_ON_PATTERN = r'[\w\.:_]+\s*={1}\s*[\w\.@\'"]+'` (`\w`/`\s` of a
/// Unicode `str` pattern: [`py_word_char`], [`is_py_space`]). The first class contains neither `=` nor spaces, so
/// greedy matching without backtracking is equivalent.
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

/// `check_illegal_depends_on_conditions(docfield)`: an assignment in a `*depends_on` condition is rejected.
fn check_illegal_depends_on_conditions(d: &Row) -> Result<(), Fail> {
    for (field, label) in DEPENDS_ON_FIELDS {
        let Some(v) = truthy_value(d, field) else {
            continue;
        };
        if py_contains(v, "=")?
            && depends_on_matches(pyval::as_str(v).ok_or_else(|| not_string(v))?)
        {
            return Err(Fail::throw(format!("Invalid {label} condition")));
        }
    }
    Ok(())
}

/// `check_illegal_default(d)`: an empty Check default becomes `"0"`, it must be `"0"`/`"1"` after stripping (and is
/// then stored stripped); a Select default must be one of the option lines.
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
    if ft_is(d, "Select")
        && let Some(default) = truthy_value(d, "default")
    {
        let Some(options) = truthy_value(d, "options") else {
            return Err(Fail::throw(format!(
                "Options for {} must be set before setting the default value.",
                bold(&s(d, "fieldname"))
            )));
        };
        let mut options = str_of(options, "split")?.split('\n');
        // A default that is not a `str` never equals an option line.
        if !pyval::as_str(default).is_some_and(|x| options.any(|o| o == x)) {
            return Err(Fail::throw(format!(
                "Default value for {} must be in the list of options.",
                bold(&s(d, "fieldname"))
            )));
        }
    }
    Ok(())
}

/// `check_child_table_option(docfield)`: Table/Table MultiSelect options must be a child table (virtual follows the
/// parent).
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

/// `check_max_height(docfield)`: the last two characters of `max_height` must be `px` or `em` (the untranslated
/// message also names `rem`). `max_height[-2:]` of a value that is not a `str`: a list slice is never equal, a dict
/// looks up the key `slice` (`KeyError`), numbers and bools cannot be sliced (`TypeError`).
fn check_max_height(d: &Row) -> Result<(), Fail> {
    let Some(v) = truthy_value(d, "max_height") else {
        return Ok(());
    };
    let ok = match pyval::as_str(v) {
        Some(h) => {
            let chars: Vec<char> = h.chars().collect();
            let tail: String = chars[chars.len().saturating_sub(2)..].iter().collect();
            tail == "px" || tail == "em"
        }
        None if pyval::is_list(v) => false,
        None if pyval::is_dict(v) => {
            return Err(Fail::raise(ExcType::KeyError, "slice(-2, None, None)"));
        }
        None => {
            return Err(Fail::raise(
                ExcType::TypeError,
                format!("'{}' object is not subscriptable", py_type_name(v)),
            ));
        }
    };
    if !ok {
        return Err(Fail::throw(format!(
            "Max for {} height must be in px, em, rem",
            bold(&s(d, "fieldname"))
        )));
    }
    Ok(())
}

/// Python's `int(s)` (base 10) for comparison: a value outside i64 is saturated by its sign; `None` when it is not
/// an int literal (`ValueError`).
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

/// Python's `int(v)` for a JSON value, saturated to i64: `str` through [`py_int_saturating`] (not an int literal ->
/// `ValueError`), a float loses its fraction, bool 0/1, list and dict `TypeError`.
fn py_int_value(v: &Value) -> Result<i64, Fail> {
    if let Some(raw) = pyval::as_str(v) {
        return py_int_saturating(raw).ok_or_else(|| {
            Fail::raise(
                ExcType::ValueError,
                format!(
                    "invalid literal for int() with base 10: {}",
                    karat_core::pyrepr::py_repr_str(raw)
                ),
            )
        });
    }
    match v {
        Value::Int(i) => Ok(*i),
        // `as` saturates at the i64 limits.
        Value::Float(f) => Ok(*f as i64),
        Value::Json(Json::Bool(b)) => Ok(i64::from(*b)),
        Value::Json(Json::Number(n)) => Ok(n.as_i64().unwrap_or(i64::MAX)),
        _ => Err(Fail::raise(
            ExcType::TypeError,
            format!(
                "int() argument must be a string, a bytes-like object or a real number, not '{}'",
                py_type_name(v)
            ),
        )),
    }
}

/// `check_no_of_ratings(docfield)`: Rating options 3..10 (`int(options)`).
fn check_no_of_ratings(d: &Row) -> Result<(), Fail> {
    if !ft_is(d, "Rating") {
        return Ok(());
    }
    let Some(options) = truthy_value(d, "options") else {
        return Ok(());
    };
    if !(3..=10).contains(&py_int_value(options)?) {
        return Err(Fail::throw(
            "Options for Rating field can range from 3 to 10",
        ));
    }
    Ok(())
}

/// The pure part of `check_vue_component_options(docfield)`: options are mandatory. `Ok(Some(island))` when the
/// island must be checked.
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

/// The tail of `check_vue_component_options`: the island must be in `get_ui_islands()`.
fn vue_component_post(island: &str, islands: &HashSet<String>) -> Result<(), Fail> {
    if !islands.contains(island) {
        return Err(Fail::titled(
            format!("Island \"{island}\" is not on this site."),
            "Missing Island",
        ));
    }
    Ok(())
}

/// `utils/island.py:get_ui_islands()` (`functools.cache` per `validate_fields` call): the `assets.json` (then
/// `assets-rtl.json`) keys that end in `.island.js` and whose app is installed (`<app>.page.<page>` or the URL
/// `/assets/<app>/`). Same logic as `karat_desk::boot::keys::ui_islands` (karat-desk cannot be used from
/// karat-doc).
async fn get_islands_on_site(ctx: &mut Ctx) -> FrappeResult<HashSet<String>> {
    let Some(paths) = karat_http::ServerPaths::of(ctx) else {
        return Err(FrappeError::internal(
            "ServerPaths is missing from ctx.ext (get_ui_islands)",
        ));
    };
    let installed = karat_db::globals::installed_apps(&ctx.site, &mut ctx.db).await?;
    let mut assets: Map<String, Json> = Map::new();
    for f in ["assets.json", "assets-rtl.json"] {
        let raw = paths.assets.read(f).map_err(|e| {
            FrappeError::internal(format!(
                "failed to read {}: {e}",
                paths.assets.locate(f).display()
            ))
        })?;
        if let Some(raw) = raw
            && let Ok(Json::Object(m)) = serde_json::from_slice::<Json>(&raw)
        {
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

// --- Meta-level checks (after the loop) ---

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
    let Some(sf) = attr_value(h, "search_fields") else {
        return Ok(());
    };
    let search_fields: Vec<&str> = str_of(sf, "split")?.split(',').map(py_strip).collect();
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

/// `FIELD_PATTERN.findall(pattern)` with `FIELD_PATTERN = re.compile("{(.*?)}")`: the contents of the nearest curly
/// braces, `.` without `\n`.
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

/// `check_title_field(meta)` and `_validate_title_field_pattern` over `options`/`default` of the title field.
fn check_title_field<H: FieldsHost + ?Sized>(h: &H, names: &[Option<String>]) -> Result<(), Fail> {
    let Some(title_field) = attr_value(h, "title_field") else {
        return Ok(());
    };
    let Some(title_field) = known_field(names, title_field) else {
        return Err(Fail::exc(
            ExcType::InvalidFieldNameError,
            "Title field must be a valid fieldname",
        ));
    };
    let matches = filter_by_fieldname(h.rows(), title_field);
    let Some(df) = matches.first() else {
        return Err(Fail::raise(ExcType::IndexError, "list index out of range"));
    };
    for key in ["options", "default"] {
        let Some(pattern) = truthy_value(df, key) else {
            continue;
        };
        let pattern = pyval::as_str(pattern).ok_or_else(|| not_string(pattern))?;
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
    let Some(tf) = attr_value(h, "timeline_field") else {
        return Ok(());
    };
    let Some(tf) = known_field(names, tf) else {
        return Err(Fail::exc(
            ExcType::InvalidFieldNameError,
            "Timeline field must be a valid fieldname",
        ));
    };
    let matches = filter_by_fieldname(h.rows(), tf);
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
    match attr_value(h, "is_published_field") {
        Some(f) if known_field(names, f).is_none() => Err(Fail::exc(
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
    let Some(f) = attr_value(h, "website_search_field") else {
        return Ok(());
    };
    if known_field(names, f).is_none() {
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

/// `check_sort_field(meta)`: every part of `sort_field` (split on commas, first word) must be a fieldname, in
/// `default_fields`, or in `child_table_fields`; an empty part -> `IndexError` before any check (list
/// comprehension). A value that is not a `str`: `"," in x`, then `.split`; a list and dict without the member `","`
/// fall to the last message.
fn check_sort_field<H: FieldsHost + ?Sized>(h: &H, names: &[Option<String>]) -> Result<(), Fail> {
    let Some(v) = attr_value(h, "sort_field") else {
        return Ok(());
    };
    let unknown = |fieldname: &str| {
        Fail::exc(
            ExcType::InvalidFieldNameError,
            format!("Sort field {fieldname} must be a valid fieldname"),
        )
    };
    let has_comma = py_contains(v, ",")?;
    let sort_field = match pyval::as_str(v) {
        Some(f) => f,
        None if has_comma => return Err(no_attr(v, "split")),
        None => return Err(unknown(&py_str(Some(v)))),
    };
    let sort_fields: Vec<&str> = if has_comma {
        let mut out = Vec::new();
        for part in sort_field.split(',') {
            match part.split(is_py_space).find(|t| !t.is_empty()) {
                Some(first) => out.push(first),
                None => return Err(Fail::raise(ExcType::IndexError, "list index out of range")),
            }
        }
        out
    } else {
        vec![sort_field]
    };
    for fieldname in sort_fields {
        let known = in_list(names, fieldname)
            || DEFAULT_FIELDS.contains(&fieldname)
            || CHILD_TABLE_FIELDS.contains(&fieldname);
        if !known {
            return Err(unknown(fieldname));
        }
    }
    Ok(())
}

/// `check_image_field(meta)`. A value that is not a `str` matches no fieldname (the filter forms `True` and
/// `[operator, value]` of `_filter` are not replicated).
fn check_image_field<H: FieldsHost + ?Sized>(h: &H) -> Result<(), Fail> {
    let Some(image_field) = attr_value(h, "image_field") else {
        return Ok(());
    };
    let matches = pyval::as_str(image_field)
        .map(|f| filter_by_fieldname(h.rows(), f))
        .unwrap_or_default();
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

/// `get_fields_not_allowed_in_list_view(meta)`: `no_value_fields` without `Button` and `HTML` for a child table.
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

/// The part of one iteration of the `validate_fields` loop that needs no DB, between `check_unique_and_text` and
/// `check_unique_fieldname`.
fn row_part_one_tail(d: &mut Row) -> Result<Option<MsgPrint>, Fail> {
    scrub_options_in_select(d)?;
    validate_fetch_from(d)?;
    let msg = validate_data_field_type(d);
    Ok(msg)
}

/// `doctype.py:validate_fields(meta)`: 31 checks in upstream order (see the module documentation). Fields and
/// meta attributes that upstream changes are changed in `meta` too.
pub async fn validate_fields<H: FieldsHost>(ctx: &mut Ctx, meta: &mut H) -> FrappeResult<()> {
    let docname_opt = meta.host_name().map(str::to_owned);
    let docname = docname_opt.clone().unwrap_or_else(|| "None".to_owned());
    let istable = attr_truthy(meta, "istable");
    let issingle = attr_truthy(meta, "issingle");
    let is_virtual = attr_truthy(meta, "is_virtual");
    let names = fieldname_list(meta);
    let not_allowed = not_allowed_in_list_view(istable);
    let mut islands: Option<HashSet<String>> = None;
    let in_migrate = ctx.flags.in_migrate;
    let in_patch = ctx.flags.in_patch;
    let in_fixtures = ctx.flags.in_fixtures;
    let in_install = ctx.flags.in_install.is_some();
    let n = meta.rows().len();
    for i in 0..n {
        // First part (always).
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
            check_hidden_and_mandatory(&docname, d, in_migrate)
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

        // Second part (`if not frappe.flags.in_migrate or in_ci`).
        if in_migrate {
            continue;
        }
        lift(
            ctx,
            check_unique_fieldname(&docname, &fieldname, meta.rows()),
        )?;
        // `check_link_table_options`: `if frappe.flags.in_patch or frappe.flags.in_fixtures: return`.
        let options = if in_patch || in_fixtures {
            None
        } else {
            lift(ctx, link_table_options_pre(&docname, &d))?
        };
        if let Some(options) = options {
            let found = doctype_name(ctx, &options).await?;
            lift(
                ctx,
                link_table_options_post(&docname, &d, &options, found.as_deref()),
            )?;
            // Upstream's "fix case" branch (`d.options = options`) is reached only when the values are exactly equal.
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
        if !in_fixtures {
            check_child_table_option(ctx, &docname, istable, is_virtual, &d).await?;
        }
        lift(ctx, check_max_height(&d))?;
        lift(ctx, check_no_of_ratings(&d))?;
        // `check_vue_component_options`: skipped during patch, fixtures, and install.
        let island = if in_patch || in_fixtures || in_install {
            None
        } else {
            lift(ctx, vue_component_pre(&d))?
        };
        if let Some(island) = island {
            let set = match islands.take() {
                Some(set) => set,
                None => get_islands_on_site(ctx).await?,
            };
            let r = vue_component_post(&island, &set);
            islands = Some(set);
            lift(ctx, r)?;
        }
    }

    if in_migrate {
        return Ok(());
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

/// The pure part of `validate_links_table_fieldnames` after `_test_connection_query` for one link row
/// (`index` starts at 1). `field_exists` = `link.table_fieldname` is in the meta of `parent_doctype`.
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
/// field: ""}, limit=1, distinct=True, ignore_ifnull=True)`; any exception -> `clear_last_message()`, then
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
    // `frappe.clear_last_message()`: the exception message that is already in `message_log` (or the previous message
    // when the exception has no msgprint) is dropped; a message still held by the error (`FrappeError::throw`) never
    // enters.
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

/// `doctype.py:validate_links_table_fieldnames(meta)` (1290-1323): per Document Links row, the connection query,
/// then the check of internal links (`is_child_table`).
pub async fn validate_links_table_fieldnames<H: FieldsHost>(
    ctx: &mut Ctx,
    meta: &H,
) -> FrappeResult<()> {
    if meta.links().is_empty()
        || ctx.flags.in_patch
        || ctx.flags.in_fixtures
        || ctx.flags.in_migrate
    {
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

/// `doctype.py:validate_fields_for_doctype(doctype)`: `frappe.get_meta(doctype, cached=False)`, then
/// [`validate_links_table_fieldnames`] and [`validate_fields`] on a copy of that meta.
pub async fn validate_fields_for_doctype(ctx: &mut Ctx, doctype: &str) -> FrappeResult<()> {
    let meta = karat_meta::get_meta_uncached(ctx, doctype).await?;
    let mut meta = DocMeta::clone(&meta);
    validate_links_table_fieldnames(ctx, &meta).await?;
    validate_fields(ctx, &mut meta).await
}

// --- Companions ---

/// `doctype.py:validate_decimal_length(df, old_df=None)` (1355-1371) for all callers: Custom Field, Property Setter
/// (`frappe._dict(df.as_dict(), length=value)`), Customize Form Field rows, and `DocType.validate_decimal_lengths`.
/// `if frappe.flags.in_install or frappe.flags.in_migrate: return` (1362-1363) is checked here so that a new caller
/// cannot miss it; the check itself is in [`decimal_length`].
pub fn validate_decimal_length(ctx: &mut Ctx, df: &Row, old_df: Option<&Row>) -> FrappeResult<()> {
    if ctx.flags.in_install.is_some() || ctx.flags.in_migrate {
        return Ok(());
    }
    lift(ctx, decimal_length(df, old_df))
}

/// The pure part of [`validate_decimal_length`]: a changed `length` of Currency/Float/Percent must be between
/// `DEFAULT_DECIMAL_LENGTH` (21) and `MAX_DECIMAL_LENGTH` (65).
fn decimal_length(df: &Row, old_df: Option<&Row>) -> Result<(), Fail> {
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

/// `dt.get("fields", {"fieldname": value})` is not empty.
fn doc_has_field(dt: &Document, value: &str) -> bool {
    !filter_by_fieldname(FieldsHost::rows(dt), value).is_empty()
}

/// The pure part of `validate_series` before the series query: the effective `autoname` (argument or
/// `dt.autoname`), the mutations `dt.autoname = "naming_series:"` and `df.unique = 1` for `field:<fieldname>`.
/// Returns the series prefix that must be checked in `tabDocType` (`None` when autoname is not a series pattern). A
/// truthy `dt.autoname` that is not a `str` always reaches `dt.autoname.startswith` (`AttributeError`): callers
/// only pass an `autoname` equal to it.
fn series_pre(dt: &mut Document, autoname: Option<&str>) -> Result<Option<String>, Fail> {
    let dt_autoname = attr_value(dt, "autoname")
        .map(|v| str_of(v, "startswith").map(str::to_owned))
        .transpose()?;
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
        // `dt.autoname.split("naming_series:", 1)[0] or "naming_series"`: the part before the prefix is always empty.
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

/// `doctype.py:validate_series(dt, autoname=None, name=None)`: `dt` is a DocType or Customize Form document (child
/// `fields`). A series prefix that another DocType already uses (`autoname LIKE CONCAT(prefix, '.%')`, without
/// escaping wildcards, like upstream) is rejected; then `validate_empty_name`.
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

/// `doctype.py:validate_empty_name(dt, autoname)`: a DocType without autoname (not Single/child) whose controller
/// has no `autoname` attribute gets the yellow toast "Warning: Naming is not set". The controller class comes from
/// the `dir()` manifest ([`controller_dir`]) or a Rust app controller that claims `autoname`; other DocTypes
/// outside the manifest (custom, a `pass` fixture, or not existing yet) use `Document`/`NestedSet`, which has no
/// `autoname`.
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
    let custom = value_truthy(dt.fields.get("custom"));
    if !dt
        .name()
        .is_some_and(|n| has_autoname(n, custom, registry()))
    {
        ctx.msgprint(
            MsgPrint::new("Warning: Naming is not set")
                .indicator("yellow")
                .alert(),
        )?;
    }
    Ok(())
}

/// `hasattr(controller, "autoname")` for DocType `name`.
fn has_autoname(name: &str, custom: bool, reg: &ControllerRegistry) -> bool {
    if let Some(e) = dir_manifest().ok().and_then(|m| m.doctypes.get(name)) {
        return e.error.is_none()
            && (e.delta.contains_key("autoname") || e.class_attrs.contains("autoname"));
    }
    match reg.status(&DocMeta::new(name)) {
        Status::Ported(c) if !custom => app_method(c.as_ref(), "autoname"),
        _ => false,
    }
}

/// `doctype.py:validate_autoincrement_autoname(dt)`: `dt` is a DocType document (with `doc_before_save`) or
/// Customize Form (the autoname before the save comes from Property Setter `autoname`, then `tabDocType`). A switch
/// to/from `autoincrement` is allowed only for a DocType without data; `Ok(true)` = the type of column `name` must
/// change.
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

/// `frappe.db.get_value(doctype, filters, fieldname)` for one column.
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

/// `doctype.py:get_field(doc, fieldname)`: the first `doc.fields` row with `fieldname == fieldname` (`None` matches
/// the fieldname `None`).
fn get_field<'a>(doc: &'a Document, fieldname: Option<&Value>) -> Option<&'a Row> {
    FieldsHost::rows(doc)
        .iter()
        .map(|r| &r.fields)
        .find(|r| py_eq_opt(get(r, "fieldname"), fieldname))
}

/// `doc.<key> = doc.<key>.strip() if doc.<key> else None`.
fn strip_or_none(doc: &mut Document, key: &str) -> Result<Option<Value>, Fail> {
    let v = truthy_value(&doc.fields, key)
        .map(|v| str_of(v, "strip").map(|s| Value::Str(py_strip(s).to_owned())))
        .transpose()?;
    doc.fields
        .insert(key.to_owned(), v.clone().unwrap_or(Value::Null));
    Ok(v)
}

/// `doctype.py:check_email_append_to(doc)` (DocType or Customize Form): Subject Field and Sender Field are
/// stripped, then must be suitable fields. An empty Sender Field -> `AttributeError` upstream (`None.options`).
pub fn check_email_append_to(doc: &mut Document) -> Result<(), Fail> {
    if !value_truthy(doc.fields.get("email_append_to")) {
        return Ok(());
    }
    let subject = strip_or_none(doc, "subject_field")?;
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
    let sender = strip_or_none(doc, "sender_field")?;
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

// --- check_fieldname_conflicts: manifest of class attributes dir() ---

/// Classification of one `dir(cls)` name (`gen_core_controllers.py:classify`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// `property`/`cached_property`.
    Property,
    /// `callable(getattr(cls, x))`, not a property.
    Callable,
    /// Exists but is neither (delta `"-"`), or does not exist.
    Neither,
    /// `getattr` raised while the manifest was generated (`"?"`): Karat is fail-closed.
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

/// One DocType in the manifest: `dir_delta`, `dir_init_attrs`, `dir_error`, the names of `class_attrs`.
#[derive(Debug, Default)]
struct DirEntry {
    delta: BTreeMap<String, Kind>,
    init_attrs: Vec<String>,
    error: Option<String>,
    class_attrs: HashSet<String>,
}

/// The `dir_*` keys of the core controller manifest (`data/core_controllers.v16.63.1.json`, M5 S13).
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
    let m = m.as_object().ok_or("delta is not an object")?;
    m.iter()
        .map(|(k, c)| {
            c.as_str()
                .map(|c| (k.clone(), kind_of(c)))
                .ok_or_else(|| format!("{k}: classification is not a string"))
        })
        .collect()
}

fn parse_dir_manifest(raw: &str) -> Result<DirManifest, String> {
    let root: Json = serde_json::from_str(raw).map_err(|e| e.to_string())?;
    let base = root
        .pointer("/dir_base/Document")
        .ok_or("manifest without dir_base.Document")?;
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
        .ok_or("manifest without doctypes")?;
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
        .map_err(|e| {
            FrappeError::internal(format!("the controller dir() manifest is corrupt: {e}"))
        })
}

/// Controller class `get_controller(dt)` as a delta against `Document`, with the instance attributes of
/// `__init__`/`__setup__`.
struct ControllerDir<'m> {
    delta: Option<&'m BTreeMap<String, Kind>>,
    init_attrs: &'m [String],
    /// Rust app controller: the methods it registers and the events it claims are the methods of its class, same as
    /// `app_class` in `crates/karat-desk/src/rest/mod.rs`.
    app: Option<Arc<dyn DocController>>,
}

/// Class method named `name` on a Rust app controller.
fn app_method(c: &dyn DocController, name: &str) -> bool {
    c.methods().iter().any(|(n, _)| *n == name) || c.events().iter().any(|ev| ev.as_str() == name)
}

impl ControllerDir<'_> {
    /// Kind of attribute `name` in this class, or in `Document` when the class does not add it.
    fn kind(&self, m: &DirManifest, name: &str) -> Kind {
        if self.app.as_deref().is_some_and(|c| app_method(c, name)) {
            return Kind::Callable;
        }
        self.delta
            .and_then(|delta| delta.get(name))
            .or_else(|| m.base.get(name))
            .copied()
            .unwrap_or(Kind::Neither)
    }
}

/// `frappe.model.base_document.import_controller(dt)`: core DocTypes from the manifest; a custom DocType is
/// `Document` or `NestedSet` (`is_tree`); an app DocType by [`ControllerRegistry::status`] (K-M6-82): `Plain` =
/// `Document`, `Ported` = `Document` or `NestedSet` plus its controller methods. Other methods of the Rust struct
/// are not visible (DEV-100). Otherwise D-4 S-DOC-12; an attribute that could not be read when the manifest was
/// generated stays an internal error.
fn controller_dir<'m>(
    meta: &DocMeta,
    m: &'m DirManifest,
    reg: &ControllerRegistry,
) -> Result<ControllerDir<'m>, FrappeError> {
    static NONE: Vec<String> = Vec::new();
    if let Some(e) = m.doctypes.get(&meta.name) {
        if let Some(err) = &e.error {
            return Err(FrappeError::internal(format!(
                "attributes of controller class {} are not in the dir() manifest ({err})",
                meta.name
            )));
        }
        return Ok(ControllerDir {
            delta: Some(&e.delta),
            init_attrs: &e.init_attrs,
            app: None,
        });
    }
    let is_tree = meta.truthy("is_tree");
    let (app, is_tree) = match reg.status(meta) {
        _ if meta.custom() => (None, is_tree),
        Status::Plain => (None, false),
        Status::Ported(c) => (Some(c), is_tree),
        // STUB S-DOC-12: the controller class of an app that is not ported yet is not known.
        Status::Internal(_) | Status::Unported => {
            return Err(FrappeError::not_implemented(format!(
                "attributes of controller class {} (module {})",
                meta.name,
                meta.module().unwrap_or("None")
            )));
        }
    };
    Ok(if is_tree {
        ControllerDir {
            delta: Some(&m.nested_delta),
            init_attrs: &m.nested_init,
            app,
        }
    } else {
        ControllerDir {
            delta: None,
            init_attrs: &NONE,
            app,
        }
    })
}

/// Core of `check_fieldname_conflicts`: `fieldname` is in `property_list` (class properties, including the
/// properties of virtual Table fields from `_update_computed_ct_props`) or `method_list` (class callables that are
/// not covered by instance attributes of `frappe.get_doc({"doctype": dt})`: `doctype`, `name`, `flags`,
/// `dont_update_if_missing`, `docstatus`, `idx`, valid columns with value `None`, non-computed Table fields `[]`,
/// `__init__`/`__setup__` attributes).
fn fieldname_conflicts(
    meta: &DocMeta,
    m: &DirManifest,
    fieldname: &str,
) -> Result<bool, FrappeError> {
    let cls = controller_dir(meta, m, registry())?;
    let kind = cls.kind(m, fieldname);
    if kind == Kind::Unknown {
        return Err(FrappeError::internal(format!(
            "the dir() manifest does not know the classification of attribute {fieldname} of controller class {}",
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

/// `doctype.py:check_fieldname_conflicts(docfield)`: a fieldname that conflicts with a method/property of the
/// controller object of `docfield.dt` -> "Fieldname {0} conflicting with meta object" (`msgprint` with
/// `raise_exception` except for a virtual field).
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

// --- DocType.validate (FR-DESK-10, M6 S9) ---

/// `validate_field_name_conflicts.core_doctypes`: DocTypes whose fields may have the same name as a class
/// attribute.
const NAME_CONFLICT_SKIP: [&str; 6] = [
    "Custom DocPerm",
    "DocPerm",
    "Custom Field",
    "Customize Form Field",
    "Web Form Field",
    "DocField",
];
/// `scrub_field_names.restricted`.
const RESTRICTED_FIELDNAMES: [&str; 11] = [
    "name",
    "parent",
    "creation",
    "owner",
    "modified",
    "modified_by",
    "parentfield",
    "parenttype",
    "file_list",
    "flags",
    "docstatus",
];
/// `ILLEGAL_FIELDNAME_PATTERN` = `['",./%@()<>{}]`.
const ILLEGAL_FIELDNAME_CHARS: [char; 13] = [
    '\'', '"', ',', '.', '/', '%', '@', '(', ')', '<', '>', '{', '}',
];
/// `frappe.db.MAX_COLUMN_LENGTH - 3`: `len("tab" + name)` at most 64.
const MAX_DOCTYPE_NAME_LENGTH: usize = MAX_COLUMN_LENGTH - 3;

/// A child row that `self.append(<table>, {...})` will add; the caller adds it through
/// [`crate::child::append`] so that `parent`, `idx`, and `__islocal` are the same as from `_init_child`.
pub type NewRow = Map<String, Json>;

fn new_row(v: Json) -> NewRow {
    match v {
        Json::Object(m) => m,
        _ => NewRow::new(),
    }
}

/// `DocType.before_insert`: a non-child DocType without permissions gets one System Manager row.
pub fn default_permission_row(dt: &Document) -> Option<NewRow> {
    let empty = dt.children.get("permissions").is_none_or(Vec::is_empty);
    if attr_truthy(dt, "istable") || !empty {
        return None;
    }
    Some(new_row(json!({
        "role": "System Manager",
        "read": 1,
        "write": 1,
        "create": 1,
        "delete": 1,
        "report": 1,
        "export": 1,
        "share": 1,
        "print": 1,
        "email": 1,
        "submit": i64::from(attr_truthy(dt, "is_submittable")),
    })))
}

/// `DocType.check_developer_mode` (`frappe.in_test` is true only in Python tests). `in_patch` =
/// `frappe.flags.in_patch`, `developer_mode` = `frappe.conf.developer_mode`. An import of app JSON does not get
/// here: `import_doc` sets `flags.ignore_validate`, so `validate` does not run.
pub fn check_developer_mode(
    dt: &Document,
    in_patch: bool,
    developer_mode: bool,
) -> Result<(), Fail> {
    if in_patch {
        return Ok(());
    }
    if !developer_mode && !attr_truthy(dt, "custom") {
        return Err(Fail::exc(
            ExcType::CannotCreateStandardDoctypeError,
            "Not in Developer Mode! Set in site_config.json or make 'Custom' DocType.",
        ));
    }
    if attr_truthy(dt, "is_virtual") && attr_truthy(dt, "custom") {
        return Err(Fail::exc(
            ExcType::CannotCreateStandardDoctypeError,
            "Not allowed to create custom Virtual DocType.",
        ));
    }
    Ok(())
}

/// The pure part of `DocType.validate_name(name)`: length, surrounding spaces (`WHITESPACE_PADDING_PATTERN`), then
/// `START_WITH_LETTERS_PATTERN` (`^(?![\W])[^\d_\s][\w -]+$`, ASCII). Python's `$` also matches before a final
/// `\n`, but such a name is already rejected by the check for surrounding spaces.
pub fn check_doctype_name(name: &str) -> Result<(), Fail> {
    if name.chars().count() > MAX_DOCTYPE_NAME_LENGTH {
        return Err(Fail::exc(
            ExcType::NameError,
            format!("Doctype name is limited to {MAX_DOCTYPE_NAME_LENGTH} characters ({name})"),
        ));
    }
    let padding = [' ', '\t', '\n', '\r'];
    if name.starts_with(padding) || name.ends_with(padding) {
        return Err(Fail::exc(
            ExcType::NameError,
            "DocType's name should not start or end with whitespace",
        ));
    }
    let mut chars = name.chars();
    let first = chars.next().is_some_and(|c| c.is_ascii_alphabetic());
    let rest = chars.as_str();
    let rest_ok = !rest.is_empty()
        && rest
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | ' ' | '-'));
    if !(first && rest_ok) {
        return Err(Fail::Throw {
            exc: ExcType::NameError,
            message: "A DocType's name should start with a letter and can only consist of letters, numbers, \
                      spaces, underscores and hyphens"
                .to_owned(),
            title: Some("Invalid Name"),
        });
    }
    Ok(())
}

/// Core of `desk/utils.py:validate_route_conflict`: `slug(name)` equals the slug of another `(doctype, name)`.
fn route_taken(doctype: &str, name: &str, names: &[(&str, String)]) -> bool {
    let want = karat_core::urls::slug(name);
    names
        .iter()
        .filter(|(dt, n)| !(*dt == doctype && n == name))
        .any(|(_, n)| karat_core::urls::slug(n) == want)
}

/// `desk/utils.py:validate_route_conflict(doctype, name)`: the slug of `name` may not equal that of another Page,
/// Workspace, or DocType. Its message is a plain `msgprint` (without `raise_exception`), then
/// `raise frappe.NameError` without a message. Also used by Workspace (`workspace.py:validate`).
pub async fn validate_route_conflict(ctx: &mut Ctx, doctype: &str, name: &str) -> FrappeResult<()> {
    if ctx.flags.in_migrate {
        return Ok(());
    }
    let mut names: Vec<(&str, String)> = Vec::new();
    for dt in ["Page", "Workspace", "DocType"] {
        let sql = format!(
            "SELECT `name` FROM {}",
            karat_db::quote_ident(&karat_db::table_name(dt))
        );
        let rows = karat_db::sql(&mut ctx.db, &sql, &[]).await?;
        names.extend(
            rows.iter()
                .filter_map(|r| r.get("name").map(|n| (dt, pyval::cstr(n)))),
        );
    }
    if route_taken(doctype, name, &names) {
        ctx.msgprint(MsgPrint::new("Name already taken, please set a new name"))?;
        return Err(FrappeError::new(ExcType::NameError, ""));
    }
    Ok(())
}

/// `DocType.set_defaults_for_single_and_table`.
pub fn set_defaults_for_single_and_table(dt: &mut Document) {
    if attr_truthy(dt, "issingle") {
        for key in ["allow_import", "allow_rename", "is_submittable", "istable"] {
            dt.set(key, Value::Int(0));
        }
    } else if attr_truthy(dt, "istable") {
        dt.set("allow_import", Value::Int(0));
        dt.children.insert("permissions".to_owned(), Vec::new());
    }
}

/// `frappe.utils.random_string(4)` after `ILLEGAL_FIELDNAME_PATTERN.sub` and `.lower()`: four characters `[a-z0-9]`
/// from the OS CSPRNG, with letters twice as likely as digits (original alphabet `ascii_letters + digits`, 62
/// symbols).
fn random_break_suffix() -> FrappeResult<String> {
    const ALPHABET: &[u8; 62] = b"abcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwxyz0123456789";
    let mut out = String::with_capacity(4);
    while out.len() < 4 {
        let hex = karat_core::random::generate_hash(16).map_err(FrappeError::internal)?;
        for pair in hex.as_bytes().as_chunks::<2>().0 {
            let byte = std::str::from_utf8(pair)
                .ok()
                .and_then(|p| usize::from_str_radix(p, 16).ok());
            // 248 = 4 * 62: bytes above that are dropped so that the distribution is even.
            if let Some(b) = byte.filter(|b| *b < 248)
                && out.len() < 4
            {
                out.push(char::from(ALPHABET[b % 62]));
            }
        }
    }
    Ok(out)
}

/// `DocType.scrub_field_names`: fieldname from the label (suffix `_section`/`_column`/`_tab`, a restricted name
/// gets `1`), a random fieldname for a break without a label (`random`), an explicit restricted fieldname is
/// rejected, illegal characters are dropped, lower case, and `unique` switches off `search_index`.
pub fn scrub_field_names<R: FieldRow>(
    rows: &mut [R],
    random: &mut dyn FnMut() -> FrappeResult<String>,
) -> FrappeResult<Result<(), Fail>> {
    for row in rows {
        let d = row.values_mut();
        if truthy(d, "fieldtype") {
            let ft = text(d, "fieldtype").unwrap_or_default().to_owned();
            let fieldname = if truthy(d, "fieldname") {
                let Some(name) = text(d, "fieldname").map(str::to_owned) else {
                    return Ok(Err(not_string(get(d, "fieldname").unwrap_or(&Value::Null))));
                };
                if RESTRICTED_FIELDNAMES.contains(&name.as_str()) {
                    return Ok(Err(Fail::exc(
                        ExcType::InvalidFieldNameError,
                        format!("Fieldname {name} is restricted"),
                    )));
                }
                name
            } else if truthy(d, "label") {
                let Some(label) = text(d, "label") else {
                    return Ok(Err(no_attr(
                        get(d, "label").unwrap_or(&Value::Null),
                        "strip",
                    )));
                };
                let scrubbed = py_strip(label).to_lowercase().replace(' ', "_");
                let mut name = scrubbed.trim_matches('?').to_owned();
                if RESTRICTED_FIELDNAMES.contains(&name.as_str()) {
                    name.push('1');
                }
                name.push_str(match ft.as_str() {
                    "Section Break" => "_section",
                    "Column Break" => "_column",
                    "Tab Break" => "_tab",
                    _ => "",
                });
                name
            } else if matches!(ft.as_str(), "Section Break" | "Column Break" | "Tab Break") {
                format!("{}_{}", ft.to_lowercase().replace(' ', "_"), random()?)
            } else {
                return Ok(Err(Fail::titled(
                    format!("Row #{}: Fieldname is required", s(d, "idx")),
                    "Missing Fieldname",
                )));
            };
            let clean: String = fieldname
                .chars()
                .filter(|c| !ILLEGAL_FIELDNAME_CHARS.contains(c))
                .collect();
            d.insert("fieldname".into(), Value::Str(clean.to_lowercase()));
        }
        if truthy(d, "unique") {
            d.insert("search_index".into(), Value::Int(0));
        }
    }
    Ok(Ok(()))
}

/// `DocType.set_default_in_list_view`: without any `in_list_view`, it is switched on for the first four mandatory
/// fields that are visible and allowed in the list. `self.meta` = the meta of DocType "DocType", so `Button`/`HTML`
/// stay forbidden even when the document is a child table.
pub fn set_default_in_list_view<R: FieldRow>(rows: &mut [R]) {
    if rows.iter().any(|r| truthy(r.values(), "in_list_view")) {
        return;
    }
    let not_allowed = not_allowed_in_list_view(false);
    rows.iter_mut()
        .map(FieldRow::values_mut)
        .filter(|d| {
            truthy(d, "reqd")
                && !truthy(d, "hidden")
                && !text(d, "fieldtype").is_some_and(|ft| not_allowed.contains(&ft))
        })
        .take(4)
        .for_each(|d| {
            d.insert("in_list_view".into(), Value::Int(1));
        });
}

/// `DocType.set_default_translatable`: `translatable` 0 for fieldtypes that cannot be translated.
pub fn set_default_translatable<R: FieldRow>(rows: &mut [R]) {
    for d in rows.iter_mut().map(FieldRow::values_mut) {
        if truthy(d, "translatable")
            && !text(d, "fieldtype").is_some_and(crate::custom::custom_field::supports_translation)
        {
            d.insert("translatable".into(), Value::Int(0));
        }
    }
}

/// `DocType.validate_document_type`: the old values `Transaction`/`Master`.
pub fn validate_document_type(dt: &mut Document) {
    let new = match dt.fields.get("document_type").and_then(pyval::as_str) {
        Some("Transaction") => "Document",
        Some("Master") => "Setup",
        _ => return,
    };
    dt.set("document_type", new);
}

/// `DocType.validate_decimal_lengths`: [`validate_decimal_length`] per field against the field with the same name
/// in `get_doc_before_save()` (the last row wins, like a dict comprehension).
pub fn validate_decimal_lengths<R: FieldRow>(
    ctx: &mut Ctx,
    rows: &[R],
    before: Option<&Document>,
) -> FrappeResult<()> {
    let old: &[Document] = before.map_or(&[], FieldsHost::rows);
    for d in rows.iter().map(FieldRow::values) {
        let previous = old
            .iter()
            .rev()
            .map(|r| &r.fields)
            .find(|r| py_eq_opt(get(r, "fieldname"), get(d, "fieldname")));
        validate_decimal_length(ctx, d, previous)?;
    }
    Ok(())
}

/// Message of `DocType.check_indexing_for_dashboard_links` for one field.
fn dashboard_index_message(d: &Row) -> MsgPrint {
    MsgPrint::new(format!(
        "{} should be indexed because it's referred in dashboard connections",
        s(d, "label")
    ))
    .alert()
    .indicator("orange")
}

/// `DocType.check_indexing_for_dashboard_links`: a Link without `unique`/`search_index` that Document Links of its
/// target DocType point to gets an index suggestion (message only).
async fn check_indexing_for_dashboard_links(ctx: &mut Ctx, dt: &Document) -> FrappeResult<()> {
    let name = dt.fields.get("name").cloned().unwrap_or(Value::Null);
    let rows: Vec<Row> = FieldsHost::rows(dt)
        .iter()
        .map(|r| r.fields.clone())
        .filter(|d| ft_is(d, "Link") && !truthy(d, "unique") && !truthy(d, "search_index"))
        .collect();
    for d in rows {
        let col = |key: &str| d.get(key).cloned().unwrap_or(Value::Null);
        let found = karat_db::sql(
            &mut ctx.db,
            "SELECT `name` FROM `tabDocType Link` WHERE `parent` = ? AND `link_doctype` = ? AND \
             `link_fieldname` = ? LIMIT 1",
            &[col("options"), name.clone(), col("fieldname")],
        )
        .await?;
        if !found.is_empty() {
            ctx.msgprint(dashboard_index_message(&d))?;
        }
    }
    Ok(())
}

/// Failure of [`crate::perm_admin::validate_permissions`]: its msgprint message and title.
type PermissionFail = (String, Option<String>);

/// `validate_permissions(self)` for a DocType document: [`crate::perm_admin::validate_permissions`] over the child
/// rows `permissions`. Returns the messages that appear (also those before a failure: `remove_rights_for_single` of
/// an earlier row has already written its message before the next row raises).
fn doctype_permissions(
    dt: &mut Document,
    env: &crate::perm_admin::ValidateEnv,
) -> (Vec<MsgPrint>, Result<(), PermissionFail>) {
    let header = crate::perm_admin::DocTypeHeader {
        name: py_str(dt.fields.get("name")),
        issingle: value_cint(dt.fields.get("issingle")) != 0,
        is_submittable: value_cint(dt.fields.get("is_submittable")) != 0,
        allow_import: value_cint(dt.fields.get("allow_import")) != 0,
        custom: attr_truthy(dt, "custom"),
    };
    let Some(children) = dt.children.get_mut("permissions") else {
        return (Vec::new(), Ok(()));
    };
    let before: Vec<bool> = children
        .iter()
        .map(|c| truthy(&c.fields, "report"))
        .collect();
    let mut rows: Vec<Row> = children.iter().map(|c| c.fields.clone()).collect();
    let result = crate::perm_admin::validate_permissions(&header, &mut rows, false, false, env);
    let removed = before
        .iter()
        .zip(&rows)
        .filter(|(had, r)| **had && !truthy(r, "report"))
        .count();
    for (child, row) in children.iter_mut().zip(rows) {
        child.fields = row;
    }
    match result {
        Ok(v) => (v.messages, Ok(())),
        Err(e) => (
            vec![MsgPrint::new("Report cannot be set for Single types"); removed],
            Err(e),
        ),
    }
}

/// `if not self.istable: validate_permissions(self)`.
async fn validate_doctype_permissions(ctx: &mut Ctx, dt: &mut Document) -> FrappeResult<()> {
    let is_administrator = ctx.user == "Administrator";
    let has_rows = dt
        .children
        .get("permissions")
        .is_some_and(|p| !p.is_empty());
    let custom_roles = if !is_administrator && attr_truthy(dt, "custom") && has_rows {
        karat_db::sql(
            &mut ctx.db,
            "SELECT `name` FROM `tabRole` WHERE `is_custom` = 1",
            &[],
        )
        .await?
        .iter()
        .filter_map(|r| r.get("name").map(pyval::cstr))
        .collect()
    } else {
        Vec::new()
    };
    let env = crate::perm_admin::ValidateEnv {
        is_administrator,
        custom_roles,
    };
    let (messages, result) = doctype_permissions(dt, &env);
    for m in messages {
        ctx.msgprint(m)?;
    }
    result.map_err(|(message, title)| {
        let mut m = MsgPrint::new(message)
            .raise(ExcType::ValidationError)
            .indicator("red");
        if let Some(t) = title {
            m = m.title(t);
        }
        ctx.throw_with(m)
    })
}

/// `DocType.make_amendable`: a submittable DocType must have `amended_from`. An existing row only gets its
/// `options` corrected; without the row, a new row is returned for the caller to add.
pub fn make_amendable(dt: &mut Document) -> Option<NewRow> {
    if !attr_truthy(dt, "is_submittable") {
        return None;
    }
    let name = dt.fields.get("name").cloned().unwrap_or(Value::Null);
    let existing = FieldsHost::rows_mut(dt)
        .iter_mut()
        .find(|r| text(&r.fields, "fieldname") == Some("amended_from"));
    if let Some(row) = existing {
        row.set("options", name);
        return None;
    }
    Some(new_row(json!({
        "label": "Amended From",
        "fieldtype": "Link",
        "fieldname": "amended_from",
        "options": name.to_json(),
        "read_only": 1,
        "print_hide": 1,
        "no_copy": 1,
        "search_index": 1,
    })))
}

/// `DocType.add_nestedset_fields`: five tree fields when `lft` does not exist yet, and `nsm_parent_field` =
/// `parent_<name>`.
pub fn add_nestedset_fields(dt: &mut Document) -> Vec<NewRow> {
    if in_list(&fieldname_list(dt), "lft") {
        return Vec::new();
    }
    let name = dt.name().unwrap_or("None").to_owned();
    let parent_label = format!("Parent {name}");
    let parent_field = karat_meta::modules::scrub(&parent_label);
    dt.set("nsm_parent_field", parent_field.as_str());
    [
        json!({"label": "Left", "fieldtype": "Int", "fieldname": "lft", "read_only": 1, "hidden": 1, "no_copy": 1}),
        json!({"label": "Right", "fieldtype": "Int", "fieldname": "rgt", "read_only": 1, "hidden": 1, "no_copy": 1}),
        json!({"label": "Is Group", "fieldtype": "Check", "fieldname": "is_group"}),
        json!({"label": "Old Parent", "fieldtype": "Link", "options": name, "fieldname": "old_parent", "hidden": 1}),
        json!({"label": parent_label, "fieldtype": "Link", "options": name, "fieldname": parent_field,
               "ignore_user_permissions": 1}),
    ]
    .into_iter()
    .map(new_row)
    .collect()
}

/// The tail of `DocType.validate_nestedset` after [`add_nestedset_fields`]: `nsm_parent_field` is mandatory and
/// must be an existing fieldname.
pub fn check_nsm_parent_field(dt: &Document) -> Result<(), Fail> {
    let Some(parent_field) = attr_value(dt, "nsm_parent_field") else {
        return Err(Fail::exc(
            ExcType::MandatoryError,
            format!("{} is a mandatory field", bold("Parent Field (Tree)")),
        ));
    };
    if known_field(&fieldname_list(dt), parent_field).is_none() {
        return Err(Fail::exc(
            ExcType::InvalidFieldNameError,
            "Parent Field must be a valid fieldname",
        ));
    }
    Ok(())
}

/// The three DDLs of `DocType.add_child_table_fields` (`database/schema.py:add_column(doctype, column, "Data")`).
fn child_table_ddl(doctype: &str) -> Vec<String> {
    let table = karat_db::quote_ident(&karat_db::table_name(doctype));
    ["parent", "parenttype", "parentfield"]
        .iter()
        .map(|c| format!("alter table {table} add column if not exists {c} varchar(140)")) // ddl: via sql_ddl
        .collect()
}

/// `DocType.validate_child_table`: a DocType that already exists and is (or becomes) a child gets the `parent*`
/// columns. Every `add_column` commits the running transaction and then runs the DDL (doctype.md J7), so a later
/// failure does not take the column back; the D-4 pre-check must be complete before this function.
async fn validate_child_table(ctx: &mut Ctx, dt: &Document) -> FrappeResult<()> {
    if !attr_truthy(dt, "istable") || crate::child::is_new(dt) || attr_truthy(dt, "is_virtual") {
        return Ok(());
    }
    let name = dt.name().unwrap_or("None").to_owned();
    for sql in child_table_ddl(&name) {
        karat_db::schema::sql_ddl(ctx, &sql).await?;
    }
    karat_meta::schema::delete_table_columns(ctx, &name);
    Ok(())
}

/// `DocType.validate_website` without clearing the website cache (`frappe.website.utils.clear_cache`, the caller's
/// job): `route` without surrounding `/`, and a web view must have a `route` field.
pub fn validate_website(dt: &mut Document) -> Result<(), Fail> {
    if let Some(route) = attr_value(dt, "route") {
        let route = str_of(route, "strip")?.trim_matches('/').to_owned();
        dt.set("route", route);
    }
    if attr_truthy(dt, "has_web_view") && !in_list(&fieldname_list(dt), "route") {
        return Err(Fail::titled(
            "Field \"route\" is mandatory for Web Views",
            "Missing Field",
        ));
    }
    Ok(())
}

/// `DocType.ensure_minimum_max_attachment_limit`: a `max_attachments` that is set may not be less than the number
/// of attachment fields. `total > self.max_attachments` compares the value as is: a float is not rounded, `str`,
/// list, and dict -> `TypeError`.
pub fn ensure_minimum_max_attachment_limit(dt: &mut Document) -> Result<Option<MsgPrint>, Fail> {
    let Some(limit) = attr_value(dt, "max_attachments") else {
        return Ok(None);
    };
    let total = FieldsHost::rows(dt)
        .iter()
        .filter(|r| {
            text(&r.fields, "fieldtype")
                .is_some_and(|ft| karat_core::model::ATTACHMENT_FIELDTYPES.contains(&ft))
        })
        .count();
    let total = i64::try_from(total).unwrap_or(i64::MAX);
    let exceeded = match limit {
        Value::Int(n) => total > *n,
        Value::Float(f) => total as f64 > *f,
        Value::Json(Json::Bool(b)) => total > i64::from(*b),
        // Integer outside i64 (positive, `from_json`).
        Value::Json(Json::Number(_)) => false,
        other => {
            return Err(Fail::raise(
                ExcType::TypeError,
                format!(
                    "'>' not supported between instances of 'int' and '{}'",
                    py_type_name(other)
                ),
            ));
        }
    };
    if !exceeded {
        return Ok(None);
    }
    dt.set("max_attachments", Value::Int(total));
    Ok(Some(
        MsgPrint::new(format!(
            "Number of attachment fields are more than {}, limit updated to {total}.",
            bold("Max Attachments")
        ))
        .title("Insufficient attachment limit")
        .alert(),
    ))
}

/// `DocType.patch_old_naming_expressions`: `format:` uses "Expression (old style)" with a toast, otherwise
/// "Expression (old style)" becomes "Expression".
pub fn patch_old_naming_expressions(dt: &mut Document) -> Option<MsgPrint> {
    let autoname = attr_text(dt, "autoname")?;
    if autoname.starts_with("format:") {
        dt.set("naming_rule", "Expression (old style)");
        return Some(
            MsgPrint::new("Warning: Usage of 'format:' is discouraged.")
                .indicator("yellow")
                .alert(),
        );
    }
    if dt.fields.get("naming_rule").and_then(pyval::as_str) == Some("Expression (old style)") {
        dt.set("naming_rule", "Expression");
    }
    None
}

/// `DocType.setup_fields_to_fetch`, MariaDB branch: one `UPDATE ... INNER JOIN` per field that has just got a
/// `fetch_from`. `old`/`new`: the DocType meta in the DB and the meta of the document being saved, both already
/// with Custom Fields and Property Setters. All identifiers are quoted.
pub fn setup_fields_to_fetch(old: &DocMeta, new: &DocMeta) -> Vec<String> {
    let names = |m: &DocMeta| -> Vec<String> {
        m.fields_to_fetch(None)
            .into_iter()
            .map(|d| d.fieldname().unwrap_or_default().to_owned())
            .collect()
    };
    let old_names = names(old);
    let q = karat_db::quote_ident;
    let mut out = Vec::new();
    for df in new.fields_to_fetch(None) {
        let fieldname = df.fieldname().unwrap_or_default();
        if old_names.iter().any(|o| o == fieldname) {
            continue;
        }
        let Some((link, source)) = df.get_str("fetch_from").and_then(|f| f.split_once('.')) else {
            continue;
        };
        if source.is_empty() {
            continue;
        }
        // `fields_to_fetch` holds only `fetch_from` through a Link field; a Link without options is already rejected by
        // `validate_fields`.
        let Some(link_doctype) = new.get_field(link).and_then(|l| l.options()) else {
            continue;
        };
        let target = q(fieldname);
        let guard = if df.get_int("not_nullable") != 0 {
            format!("`target`.{target}=''")
        } else {
            format!("ifnull(`target`.{target}, '')=''")
        };
        out.push(format!(
            "UPDATE {} as target INNER JOIN {} as source ON `target`.{} = `source`.`name` SET `target`.{target} = \
             `source`.{} WHERE {guard}",
            q(&karat_db::table_name(&new.name)),
            q(&karat_db::table_name(link_doctype)),
            q(link),
            q(source),
        ));
    }
    out
}

/// Core of `DocType.validate_field_name_conflicts`: `dir(get_controller(self.name))`. `class` = the DocType row in
/// the DB (`import_controller` reads the stored `module`, `custom`, `is_tree`, not the values being saved).
fn field_name_conflicts<R: FieldRow>(
    class: &DocMeta,
    m: &DirManifest,
    rows: &[R],
) -> Result<Result<(), Fail>, FrappeError> {
    if NAME_CONFLICT_SKIP.contains(&class.name.as_str()) {
        return Ok(Ok(()));
    }
    let cls = controller_dir(class, m, registry())?;
    for d in rows
        .iter()
        .map(FieldRow::values)
        .filter(|d| !ft_no_value(d))
    {
        let Some(field) = text(d, "fieldname") else {
            continue;
        };
        let conflict = match cls.kind(m, field) {
            Kind::Callable => "controller method",
            Kind::Property if !truthy(d, "is_virtual") => "class property",
            Kind::Property | Kind::Neither => continue,
            Kind::Unknown => {
                return Err(FrappeError::internal(format!(
                    "the dir() manifest does not know the classification of attribute {field} of controller class {}",
                    class.name
                )));
            }
        };
        return Ok(Err(Fail::throw(format!(
            "Fieldname '{}' conflicting with a {conflict} of the name {field} in {}",
            label_or_fieldname(d),
            class.name
        ))));
    }
    Ok(Ok(()))
}

/// `if self.default_print_format and not self.custom`.
pub fn check_default_print_format(dt: &Document) -> Result<(), Fail> {
    if attr_truthy(dt, "default_print_format") && !attr_truthy(dt, "custom") {
        return Err(Fail::throw(
            "Standard DocType cannot have default print format, use Customize Form",
        ));
    }
    Ok(())
}

/// `DocType.validate` from the start to `validate_links_table_fieldnames` (`doctype.py` 226-250), in upstream
/// order. `Ok(true)` = `can_change_name_type`. `before` = `get_doc_before_save()`. `append` adds a row to the child
/// `fields` ([`crate::child::append`] with the document's [`crate::Metas`]).
///
/// Not done here because it needs a decision before the first write (the caller's D-4 pre-check): the effects of
/// `developer_mode`, the website cache of `has_web_view`, and `validate_virtual_doctype_methods` (a custom virtual
/// one is already rejected by [`check_developer_mode`], a standard virtual one needs `developer_mode`).
pub async fn validate_doctype_head(
    ctx: &mut Ctx,
    dt: &mut Document,
    before: Option<&Document>,
    append: &mut (dyn FnMut(&mut Document, NewRow) -> FrappeResult<()> + Send),
) -> FrappeResult<bool> {
    let developer_mode = ctx.site.config.truthy("developer_mode");
    let in_patch = ctx.flags.in_patch;
    lift(ctx, check_developer_mode(dt, in_patch, developer_mode))?;
    let name = py_str(dt.fields.get("name"));
    lift(ctx, check_doctype_name(&name))?;
    validate_route_conflict(ctx, "DocType", &name).await?;

    set_defaults_for_single_and_table(dt);
    let scrubbed = scrub_field_names(FieldsHost::rows_mut(dt), &mut random_break_suffix)?;
    lift(ctx, scrubbed)?;
    set_default_in_list_view(FieldsHost::rows_mut(dt));
    set_default_translatable(FieldsHost::rows_mut(dt));
    validate_series(ctx, dt, None, None).await?;
    let can_change_name_type = validate_autoincrement_autoname(ctx, dt, before).await?;
    validate_document_type(dt);
    validate_fields(ctx, dt).await?;
    validate_decimal_lengths(ctx, FieldsHost::rows(dt), before)?;
    check_indexing_for_dashboard_links(ctx, dt).await?;
    if !attr_truthy(dt, "istable") {
        validate_doctype_permissions(ctx, dt).await?;
    }

    if let Some(row) = make_amendable(dt) {
        append(dt, row)?;
    }
    if attr_truthy(dt, "is_tree") {
        for row in add_nestedset_fields(dt) {
            append(dt, row)?;
        }
        lift(ctx, check_nsm_parent_field(dt))?;
    }
    validate_child_table(ctx, dt).await?;
    lift(ctx, validate_website(dt))?;
    let limit = lift(ctx, ensure_minimum_max_attachment_limit(dt))?;
    for m in [limit, patch_old_naming_expressions(dt)]
        .into_iter()
        .flatten()
    {
        ctx.msgprint(m)?;
    }
    validate_links_table_fieldnames(ctx, dt).await?;
    Ok(can_change_name_type)
}

/// The tail of `DocType.validate` (`doctype.py` 252-260). `metas` = (the DocType meta in the DB, the meta of this
/// document) for a DocType that already exists, `None` for `is_new()`. Returns
/// `flags.update_fields_to_fetch_queries`.
pub fn validate_doctype_tail(
    ctx: &mut Ctx,
    dt: &mut Document,
    metas: Option<(&DocMeta, &DocMeta)>,
) -> FrappeResult<Vec<String>> {
    let mut queries = Vec::new();
    if let Some((old, new)) = metas {
        queries = setup_fields_to_fetch(old, new);
        let conflicts = field_name_conflicts(old, dir_manifest()?, FieldsHost::rows(dt))?;
        lift(ctx, conflicts)?;
    }
    lift(ctx, check_email_append_to(dt))?;
    lift(ctx, check_default_print_format(dt))?;
    Ok(queries)
}

// --- Python json.loads (shape only) ---

/// CPython's `json.loads` (`json/decoder.py`, the C scanner `_json.c`), limited to the shapes that
/// `validate_link_filters` reads: list, text, or another value. Accepts `NaN`, `Infinity`, `-Infinity`, a lone
/// surrogate in an escape, and numbers outside the f64 range like CPython; rejects control characters in strings
/// (`strict=True`).
mod py_json {
    use super::{ExcType, Fail};

    /// Shape of the parsed value.
    #[derive(Debug, Clone, PartialEq)]
    pub enum Shape {
        List(Vec<Shape>),
        Str(String),
        Other,
    }

    /// Depth limit before `RecursionError` (CPython 3.14 checks the C stack limit; the exact threshold depends on
    /// the process stack, so it is only approximated).
    const MAX_DEPTH: usize = 1000;

    /// `Ok(Some(shape))` valid; `Ok(None)` `JSONDecodeError` (`ValueError`); `Err` `RecursionError` (not caught by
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

        /// `-?(0|[1-9][0-9]*)(\.[0-9]+)?([eE][-+]?[0-9]+)?` (ASCII digits); a fraction/exponent without digits is not
        /// consumed (the rest of the text then fails in the caller, like CPython).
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

        /// JSON string (position at `"`): escapes `\" \\ \/ \b \f \n \r \t \uXXXX`; characters < U+0020 are rejected.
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
                                // CPython accepts surrogates (paired or lone); callers do not use the text form
                                // except to compare it with "File".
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

    /// Python 3.14 exception text for a JSON value that is not a `str`.
    fn attr_error(type_name: &str, attr: &str) -> Fail {
        Fail::raise(
            ExcType::AttributeError,
            format!("'{type_name}' object has no attribute '{attr}'"),
        )
    }

    fn not_container(type_name: &str) -> Fail {
        Fail::raise(
            ExcType::TypeError,
            format!("argument of type '{type_name}' is not a container or iterable"),
        )
    }

    fn not_subscriptable(type_name: &str) -> Fail {
        Fail::raise(
            ExcType::TypeError,
            format!("'{type_name}' object is not subscriptable"),
        )
    }

    fn not_str(type_name: &str) -> Fail {
        Fail::raise(
            ExcType::TypeError,
            format!("expected string or bytes-like object, got '{type_name}'"),
        )
    }

    /// Check 1: `check_illegal_characters` = `validate_column_name` S12 (`InvalidColumnName`, `[\W]` characters in
    /// order with duplicates) and `TypeError` for a fieldname that is not text.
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

    /// Check 2: `check_invalid_fieldnames`: `RESERVED_KEYWORDS` (title "Invalid Fieldname") and `autoname` outside
    /// DocType/ Customize Form.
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
        // `meta` is in RESERVED_KEYWORDS (CACHED_PROPERTIES).
        assert!(
            check_invalid_fieldnames(None, "meta")
                .unwrap_err()
                .message()
                .starts_with("<strong>None</strong>")
        );
    }

    /// Check 3: `check_fieldname_length`: 64 code points pass, 65 are rejected.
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

    /// Check 4: `check_hidden_and_mandatory` (`HiddenAndMandatoryWithoutDefaultError`, label `None` -> "None").
    #[test]
    fn p04_check_hidden_and_mandatory() {
        let d = row(&[
            ("hidden", int(1)),
            ("reqd", int(1)),
            ("label", Value::Null),
            ("idx", int(3)),
        ]);
        assert_eq!(
            check_hidden_and_mandatory("KT Uji", &d, false).unwrap_err(),
            thrown(
                ExcType::HiddenAndMandatoryWithoutDefaultError,
                "KT Uji: Field None in row 3 cannot be hidden and mandatory without default"
            )
        );
        let with_default = row(&[("hidden", int(1)), ("reqd", int(1)), ("default", st("x"))]);
        assert!(check_hidden_and_mandatory("KT Uji", &with_default, false).is_ok());
    }

    /// Check 5: `check_unique_and_text`: fieldtypes that may not be unique, Single resets `unique`/`search_index`,
    /// virtual is skipped, text with an index is rejected (no space after the colon, like upstream).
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

    /// Check 7: `scrub_options_in_select`: lines are stripped, empty ones dropped except the first line; a field that
    /// is not Select is not changed.
    #[test]
    fn p07_scrub_options_in_select() {
        let mut d = row(&[
            ("fieldtype", st("Select")),
            ("options", st("\n  A \n\n B\u{1c}\n ")),
        ]);
        scrub_options_in_select(&mut d).unwrap();
        assert_eq!(d.get("options"), Some(&st("\nA\nB")));
        let mut data = row(&[("fieldtype", st("Data")), ("options", st(" Email "))]);
        scrub_options_in_select(&mut data).unwrap();
        assert_eq!(data.get("options"), Some(&st(" Email ")));
        // `field.options is not None`: only `None` is skipped, other falsy values still hit `.split`.
        for empty in [Value::Null, Value::Json(Json::Null)] {
            let mut d = row(&[("fieldtype", st("Select")), ("options", empty)]);
            scrub_options_in_select(&mut d).unwrap();
        }
        for (options, type_name) in [
            (json!(5), "int"),
            (json!(0), "int"),
            (json!(1.5), "float"),
            (json!(true), "bool"),
            (json!(["A", "B"]), "list"),
            (json!([]), "list"),
            (json!({"A": 1}), "dict"),
        ] {
            let mut d = row(&[
                ("fieldtype", st("Select")),
                ("options", pyval::from_json(&options)),
            ]);
            assert_eq!(
                scrub_options_in_select(&mut d).unwrap_err(),
                attr_error(type_name, "split"),
                "{options}"
            );
        }
        // Not Select: options that are not text are not touched.
        let mut d = row(&[("fieldtype", st("Data")), ("options", int(5))]);
        scrub_options_in_select(&mut d).unwrap();
        assert_eq!(d.get("options"), Some(&int(5)));
    }

    /// Check 8: `validate_fetch_from`: stripped, a reference to itself is rejected (title "Recursive Fetch From").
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
        for (value, type_name) in [
            (json!(5), "int"),
            (json!(true), "bool"),
            (json!(["kode.nama"]), "list"),
            (json!({"a": 1}), "dict"),
        ] {
            let mut d = row(&[("fetch_from", pyval::from_json(&value))]);
            assert_eq!(
                validate_fetch_from(&mut d).unwrap_err(),
                attr_error(type_name, "strip"),
                "{value}"
            );
        }
        for empty in [json!(0), json!(false), json!([])] {
            let mut d = row(&[("fetch_from", pyval::from_json(&empty))]);
            assert!(validate_fetch_from(&mut d).is_ok(), "{empty}");
        }
    }

    /// Check 9: `validate_data_field_type`: only an alert (no exception), exact HTML text.
    #[test]
    fn p09_validate_data_field_type() {
        let d = row(&[
            ("fieldtype", st("Data")),
            ("label", st("Surel")),
            ("options", st("Mail")),
        ]);
        let mp = validate_data_field_type(&d).unwrap();
        // The `msgprint` argument text is exactly upstream's (the last `<li>` without a closing tag) ...
        assert_eq!(
            mp.message_text(),
            "<strong>Surel</strong> is an invalid Data field.<br><br>Only Options allowed for Data field are:<br>\
             <ul><li>Email</li><li>Name</li><li>Phone</li><li>URL</li><li>Barcode</li><li>IBAN</ul>"
        );
        // ... then `clean_html` in `msgprint` (nh3/ammonia) closes the `<li>` in the `message_log` entry.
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

    /// Check 10: `check_decimal_config`: precision > length.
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

    /// Check 11: `validate_link_filters`: invalid JSON, a shape that is not a list of four elements, Attachment Gallery
    /// not on File; `NaN`/`Infinity` are accepted like `json.loads`.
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

    /// Check 12: `check_unique_fieldname` (`UniqueFieldnameError`, `str(idx)` of all rows).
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

    /// Check 13: `check_link_table_options`: mandatory options, `[Select]`/parent DocType skipped, does not exist,
    /// different case.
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

    /// Check 14: `check_illegal_mandatory`: a no-value field other than Table with `reqd`.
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

    /// Check 15: `check_dynamic_link_options`.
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

    /// Check 16: `check_in_list_view` (child table: "In Grid View", Button/HTML allowed) and 17.
    /// `check_in_global_search`.
    #[test]
    fn p16_p17_list_view_and_global_search() {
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

    /// Check 18: `check_illegal_depends_on_conditions`: the pattern `DEPENDS_ON_PATTERN.match` (Python's Unicode `\w`).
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
        // `"=" in x`, then `DEPENDS_ON_PATTERN.match(x)`.
        for (value, want) in [
            (json!(5), Some(not_container("int"))),
            (json!(1.5), Some(not_container("float"))),
            (json!(true), Some(not_container("bool"))),
            (json!(["a=b"]), None),
            (json!({"a": "="}), None),
            (json!(["="]), Some(not_str("list"))),
            (json!({"=": 1}), Some(not_str("dict"))),
            (json!(0), None),
        ] {
            let d = row(&[("mandatory_depends_on", pyval::from_json(&value))]);
            assert_eq!(
                check_illegal_depends_on_conditions(&d).err(),
                want,
                "{value}"
            );
        }
    }

    /// Check 19: `check_illegal_default`: Check default, Select without options, a default outside the options.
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
        // `5 not in ["5", "6"]`: a default that is not text never equals an option line.
        for value in [json!(5), json!(true), json!(["5"]), json!({"5": 1})] {
            let mut d = row(&[
                ("fieldtype", st("Select")),
                ("fieldname", st("status")),
                ("default", pyval::from_json(&value)),
                ("options", st("5\nTrue")),
            ]);
            assert_eq!(
                check_illegal_default(&mut d).unwrap_err(),
                v("Default value for <strong>status</strong> must be in the list of options."),
                "{value}"
            );
        }
        let mut d = row(&[
            ("fieldtype", st("Select")),
            ("default", st("A")),
            ("options", int(5)),
        ]);
        assert_eq!(
            check_illegal_default(&mut d).unwrap_err(),
            attr_error("int", "split")
        );
    }

    /// Check 21: `check_max_height` and 22. `check_no_of_ratings`.
    #[test]
    fn p21_p22_max_height_and_rating() {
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
        for (value, want) in [
            (json!(200), Some(not_subscriptable("int"))),
            (json!(2.5), Some(not_subscriptable("float"))),
            (json!(true), Some(not_subscriptable("bool"))),
            (
                json!(["px"]),
                Some(v(
                    "Max for <strong>isi</strong> height must be in px, em, rem",
                )),
            ),
            (
                json!({"px": 1}),
                Some(Fail::raise(ExcType::KeyError, "slice(-2, None, None)")),
            ),
            (json!(0), None),
        ] {
            let d = row(&[
                ("fieldname", st("isi")),
                ("max_height", pyval::from_json(&value)),
            ]);
            assert_eq!(check_max_height(&d).err(), want, "{value}");
        }
        let range_error = || v("Options for Rating field can range from 3 to 10");
        for (value, want) in [
            (json!(5), None),
            (json!(10.9), None),
            (json!(0), None),
            (json!(2), Some(range_error())),
            (json!(2.9), Some(range_error())),
            (json!(1e300), Some(range_error())),
            (json!(true), Some(range_error())),
            (json!(u64::MAX), Some(range_error())),
            (
                json!([5]),
                Some(Fail::raise(
                    ExcType::TypeError,
                    "int() argument must be a string, a bytes-like object or a real number, not 'list'",
                )),
            ),
            (
                json!({"a": 1}),
                Some(Fail::raise(
                    ExcType::TypeError,
                    "int() argument must be a string, a bytes-like object or a real number, not 'dict'",
                )),
            ),
        ] {
            let d = row(&[
                ("fieldtype", st("Rating")),
                ("options", pyval::from_json(&value)),
            ]);
            assert_eq!(check_no_of_ratings(&d).err(), want, "{value}");
        }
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

    /// Check 23: `check_vue_component_options`.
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

    /// Check 24: `check_fold`.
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

    /// Checks 25-31: meta-level checks.
    #[test]
    fn p25_p31_meta_checks() {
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
        // 26 title_field and its pattern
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
        let without_title = vec![field("kode", "Data", 1, &[])];
        let n2 = fieldname_list(&meta(without_title.clone(), &[]));
        assert_eq!(
            check_website_search_field(
                &meta(without_title, &[("website_search_field", st("kode"))]),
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

    /// Document Links: an internal link without `parent_doctype`, without `table_fieldname`, or with a field that does
    /// not exist.
    #[test]
    fn links_table_internal_rows() {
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

    /// `validate_decimal_length`: only the configurable decimal types, a changed `length`, 21..65.
    #[test]
    fn validate_decimal_length_limits() {
        let df = row(&[
            ("fieldtype", st("Currency")),
            ("label", st("Harga")),
            ("length", int(20)),
        ]);
        assert_eq!(
            decimal_length(&df, None).unwrap_err(),
            titled(
                "Length of <strong>Harga</strong> must be between 21 and 65",
                "Invalid Length"
            )
        );
        assert!(decimal_length(&df, Some(&df)).is_ok());
        let old = row(&[("fieldtype", st("Float")), ("length", int(20))]);
        assert!(decimal_length(&df, Some(&old)).is_err());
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
            assert_eq!(decimal_length(&d, None).is_ok(), ok, "{ft} {len}");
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

    /// DocType properties that are not text (a document from the client, not meta from the DB): every check uses the
    /// upstream exception or message. A fieldname equal to `str(value)` exists on purpose, so that a coercion to text
    /// is noticed.
    #[test]
    fn non_text_doctype_properties() {
        let fields = || {
            vec![
                form_field(Some("5"), "Attach Image", None),
                form_field(Some("title"), "Data", None),
            ]
        };
        let bad = |key: &'static str, value: &Json| {
            let d = form(fields(), &[(key, pyval::from_json(value))]);
            let names = fieldname_list(&d);
            (d, names)
        };
        let field = |m: &str| thrown(ExcType::InvalidFieldNameError, m);
        for value in [json!(5), json!(true), json!(["5"]), json!({"5": 1})] {
            let (d, names) = bad("title_field", &value);
            assert_eq!(
                check_title_field(&d, &names).unwrap_err(),
                field("Title field must be a valid fieldname"),
                "{value}"
            );
            let (d, names) = bad("timeline_field", &value);
            assert_eq!(
                check_timeline_field(&d, &names).unwrap_err(),
                field("Timeline field must be a valid fieldname"),
                "{value}"
            );
            let (d, names) = bad("is_published_field", &value);
            assert_eq!(
                check_is_published_field(&d, &names).unwrap_err(),
                field("Is Published Field must be a valid fieldname"),
                "{value}"
            );
            let (d, names) = bad("website_search_field", &value);
            assert_eq!(
                check_website_search_field(&d, &names).unwrap_err(),
                field("Website Search Field must be a valid fieldname"),
                "{value}"
            );
            let (d, _) = bad("nsm_parent_field", &value);
            assert_eq!(
                check_nsm_parent_field(&d).unwrap_err(),
                field("Parent Field must be a valid fieldname"),
                "{value}"
            );
        }
        let (d, _) = bad("image_field", &json!(5));
        assert_eq!(
            check_image_field(&d).unwrap_err(),
            field("Image field must be a valid fieldname")
        );
        for (value, type_name) in [(json!(5), "int"), (json!(["5"]), "list")] {
            let (d, names) = bad("search_fields", &value);
            assert_eq!(
                check_search_fields(&d, &names).unwrap_err(),
                attr_error(type_name, "split"),
                "{value}"
            );
        }
        for (value, want) in [
            (json!(5), not_container("int")),
            (json!(true), not_container("bool")),
            (json!(["a", ","]), attr_error("list", "split")),
            (json!({",": 1}), attr_error("dict", "split")),
            (
                json!(["title"]),
                field("Sort field ['title'] must be a valid fieldname"),
            ),
            (
                json!({"title": 1}),
                field("Sort field {'title': 1} must be a valid fieldname"),
            ),
        ] {
            let (d, names) = bad("sort_field", &value);
            assert_eq!(check_sort_field(&d, &names).unwrap_err(), want, "{value}");
        }
        // `_validate_title_field_pattern(df.options)` and `(df.default)`.
        for key in ["options", "default"] {
            let mut d = form(fields(), &[("title_field", st("title"))]);
            d.children.get_mut("fields").unwrap()[1].set(key, int(5));
            let names = fieldname_list(&d);
            assert_eq!(
                check_title_field(&d, &names).unwrap_err(),
                not_str("int"),
                "{key}"
            );
        }
        // A falsy value that is not text is the same as empty.
        for value in [json!(0), json!(false), json!([]), json!({})] {
            for key in ["title_field", "search_fields", "sort_field", "image_field"] {
                let (d, names) = bad(key, &value);
                check_title_field(&d, &names).unwrap();
                check_search_fields(&d, &names).unwrap();
                check_sort_field(&d, &names).unwrap();
                check_image_field(&d).unwrap();
            }
        }
    }

    /// `check_email_append_to`: strip, Subject/Sender missing or of the wrong type, empty Sender -> AttributeError.
    #[test]
    fn check_email_append_to_cases() {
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
        // `doc.subject_field.strip()` on a value that is not text.
        for key in ["subject_field", "sender_field"] {
            for (value, type_name) in [
                (json!(5), "int"),
                (json!(true), "bool"),
                (json!(["surel"]), "list"),
            ] {
                let mut d = form(
                    fields(),
                    &[("email_append_to", int(1)), (key, pyval::from_json(&value))],
                );
                assert_eq!(
                    check_email_append_to(&mut d).unwrap_err(),
                    attr_error(type_name, "strip"),
                    "{key} {value}"
                );
            }
        }
    }

    /// The pure part of `validate_series`: automatic `naming_series:`, mandatory `naming_series` field, `field:` marks
    /// as unique, series prefix.
    #[test]
    fn validate_series_pure() {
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
        // `dt.autoname.startswith` on a value that is not text, also through Customize Form (where `autoname` becomes
        // `None` too).
        for (value, type_name) in [
            (json!(5), "int"),
            (json!(1.5), "float"),
            (json!(true), "bool"),
            (json!(["field:kode"]), "list"),
            (json!({"a": 1}), "dict"),
        ] {
            let mut d = form(
                vec![form_field(Some("naming_series"), "Select", None)],
                &[("autoname", pyval::from_json(&value))],
            );
            assert_eq!(
                series_pre(&mut d, None).unwrap_err(),
                attr_error(type_name, "startswith"),
                "{value}"
            );
        }
        // Falsy but not text is the same as empty.
        let mut d = form(
            vec![form_field(Some("naming_series"), "Select", None)],
            &[("autoname", int(0))],
        );
        assert_eq!(series_pre(&mut d, None).unwrap(), None);
        assert_eq!(d.get("autoname"), Some(&st("naming_series:")));
    }

    /// `check_fieldname_conflicts`: class properties and callables from the manifest, covered by instance attributes.
    #[test]
    fn fieldname_conflicts_manifest() {
        let m = dir_manifest().unwrap();
        let mut custom = meta(vec![field("kode", "Data", 1, &[])], &[("custom", int(1))]);
        custom.name = "KT Kustom".into();
        // `Document` callables: a conflict unless covered by a valid column.
        assert!(fieldname_conflicts(&custom, m, "save").unwrap());
        assert!(fieldname_conflicts(&custom, m, "meta").unwrap());
        assert!(fieldname_conflicts(&custom, m, "is_locked").unwrap());
        assert!(!fieldname_conflicts(&custom, m, "kode_baru").unwrap());
        assert!(!fieldname_conflicts(&custom, m, "name").unwrap());
        custom.fields.push(field("submit", "Data", 2, &[]));
        assert!(!fieldname_conflicts(&custom, m, "submit").unwrap());
        // Custom tree: the NestedSet delta.
        let mut tree = custom.clone();
        tree.attrs.insert("is_tree".into(), int(1));
        assert!(fieldname_conflicts(&tree, m, "get_children").unwrap());
        assert!(!fieldname_conflicts(&custom, m, "get_children").unwrap());
        // A virtual Table field becomes a property.
        let mut vt = custom.clone();
        vt.fields.push(field(
            "baris_virtual",
            "Table",
            3,
            &[("is_virtual", int(1)), ("options", st("KT Child"))],
        ));
        assert!(fieldname_conflicts(&vt, m, "baris_virtual").unwrap());
        // Core DocType: the User delta.
        let mut user = DocMeta::new("User");
        user.attrs.insert("module".into(), st("Core"));
        assert!(fieldname_conflicts(&user, m, "add_roles").unwrap());
        assert!(fieldname_conflicts(&user, m, "active_sessions").unwrap());
        assert!(!fieldname_conflicts(&custom, m, "add_roles").unwrap());
        // A `pass` fixture and an unknown DocType.
        let mut fx = DocMeta::new("KT Simple");
        fx.attrs.insert("module".into(), st("Karat Fixtures"));
        assert!(fieldname_conflicts(&fx, m, "save").unwrap());
        let mut another = DocMeta::new("App Lain");
        another.attrs.insert("module".into(), st("Lain"));
        assert!(fieldname_conflicts(&another, m, "save").is_err());
    }

    struct Fixture;

    fn test_close<'a>(
        _: &'a mut Ctx,
        _: &'a mut crate::DocState,
        _: Map<String, Json>,
    ) -> karat_core::BoxFuture<'a, FrappeResult<Option<Json>>> {
        Box::pin(async { Ok(None) })
    }

    impl DocController for Fixture {
        fn events(&self) -> &'static [crate::controller::Event] {
            &[
                crate::controller::Event::Validate,
                crate::controller::Event::Autoname,
            ]
        }
        fn run<'a>(
            &'a self,
            _: &'a mut Ctx,
            _: &'a mut crate::DocState,
            _: crate::controller::Event,
        ) -> karat_core::BoxFuture<'a, FrappeResult<Option<Json>>> {
            Box::pin(async { Ok(None) })
        }
        fn methods(&self) -> &'static [(&'static str, crate::controller::DocMethod)] {
            &[("tutup", test_close)]
        }
    }

    /// DocType of a Rust app (K-M6-82): class `Document` or `NestedSet` plus the events and methods of its controller;
    /// without a registered controller D-4.
    #[test]
    fn app_controller_attributes() {
        let m = dir_manifest().unwrap();
        let mut reg = ControllerRegistry::builtin();
        reg.port("App Satu", Arc::new(Fixture)).plain("App Dua");
        let app = |name: &str| {
            let mut meta = DocMeta::new(name);
            meta.attrs.insert("module".into(), st("App"));
            meta
        };
        let kind =
            |meta: &DocMeta, name: &str| controller_dir(meta, m, &reg).map(|cls| cls.kind(m, name));
        let (one, two) = (app("App Satu"), app("App Dua"));
        assert_eq!(kind(&one, "validate").unwrap(), Kind::Callable);
        assert_eq!(kind(&one, "tutup").unwrap(), Kind::Callable);
        assert_eq!(kind(&one, "save").unwrap(), Kind::Callable);
        assert_eq!(kind(&one, "docstatus").unwrap(), Kind::Property);
        assert_eq!(kind(&one, "before_insert").unwrap(), Kind::Neither);
        assert_eq!(kind(&one, "workflow_state").unwrap(), Kind::Neither);
        assert_eq!(kind(&two, "validate").unwrap(), Kind::Neither);
        assert_eq!(kind(&two, "tutup").unwrap(), Kind::Neither);
        assert_eq!(kind(&two, "save").unwrap(), Kind::Callable);
        // `is_tree`: `NestedSet` for a registered controller; `Plain` stays `Document` (KT Tree).
        assert_eq!(kind(&one, "get_children").unwrap(), Kind::Neither);
        for (mut meta, want) in [(one.clone(), Kind::Callable), (two, Kind::Neither)] {
            meta.attrs.insert("is_tree".into(), int(1));
            assert_eq!(kind(&meta, "get_children").unwrap(), want);
        }
        // A custom DocType with the same name does not use the app controller (`import_controller`).
        let mut custom = one;
        custom.attrs.insert("custom".into(), int(1));
        assert_eq!(kind(&custom, "tutup").unwrap(), Kind::Neither);
        let err = kind(&app("App Tiga"), "save").unwrap_err();
        assert_eq!(err.http_status_code(), 501, "{err}");
    }

    /// `validate_empty_name`: an app controller that claims `autoname` gets no warning.
    #[test]
    fn autoname_controller_app() {
        let mut reg = ControllerRegistry::builtin();
        reg.port("App Satu", Arc::new(Fixture)).plain("App Dua");
        assert!(has_autoname("App Satu", false, &reg));
        assert!(!has_autoname("App Satu", true, &reg));
        assert!(!has_autoname("App Dua", false, &reg));
        assert!(!has_autoname("App Tiga", false, &reg));
        assert!(has_autoname("User", false, &reg));
        assert!(!has_autoname("Role", false, &reg));
    }

    /// `dir()` manifest: `Document` has the properties `docstatus`/`meta` and the callable `save`, no `autoname`.
    #[test]
    fn base_dir_manifest() {
        let m = dir_manifest().unwrap();
        assert_eq!(m.base.get("docstatus"), Some(&Kind::Property));
        assert_eq!(m.base.get("save"), Some(&Kind::Callable));
        assert!(!m.base.contains_key("autoname"));
        assert!(m.doctypes["User"].delta.contains_key("autoname"));
        assert!(!m.nested_delta.is_empty());
    }

    /// `validate_fields` on synthetic meta through a `Ctx` without a DB is not needed: the order and mutations of the
    /// pure part are tested through the combined function of the first part.
    #[test]
    fn first_part_mutations() {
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

    // --- DB tests: the same cases as the oracle verification (handoff-s13 section 2) ---

    /// Verification case: a v5 fixture DocType, mutations of meta attributes (`attrs`), field attributes per fieldname
    /// (`fields`), and extra Document Links rows (`links`), then `validate_links_table_fieldnames` + `validate_fields`.
    /// The oracle script (handoff-s13 section 2) reads the block between the markers below.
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

    /// Administrator Ctx on a private DB (`KARAT_TEST_SITES`) with `ServerPaths` (`var/assets` for
    /// `get_ui_islands`); None = skipped.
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
            assets: root.join("assets").into(),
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
                    .expect("case field");
                for (k, v) in changes.as_object().expect("an object") {
                    df.set(k.clone(), pyval::from_json(v));
                }
            }
        }
        if let Some(links) = case.get("links").and_then(Json::as_array) {
            for l in links {
                let mut values: Row = l
                    .as_object()
                    .expect("an object")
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

    /// Result of one call, like the oracle script: `{"ok": true}` or the class and `str(e)`, plus the
    /// `message_log` entries (without `__frappe_exc_id`).
    fn outcome(ctx: &mut Ctx, r: FrappeResult<Option<bool>>) -> Json {
        let mut pending = None;
        let mut out = match r {
            Ok(None) => json!({"ok": true}),
            Ok(Some(ret)) => json!({"ok": true, "ret": ret}),
            Err(e) => {
                // `FrappeError::throw` messages still held by the error enter `message_log` in the HTTP layer (after
                // the messages that are already there), like upstream `frappe.throw`.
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

    /// `frappe.get_doc("DocType", dt)`, limited to what the companions read: the columns `name`, `autoname`,
    /// `issingle`, `istable` and the child `fields` (fieldname, fieldtype, options).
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
        for (k, x) in v.as_object().expect("an object") {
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
                validate_decimal_length(ctx, &df.fields, old.as_ref().map(|o| &o.fields))
                    .map(|()| None)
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
            other => panic!("case kind {other}"),
        }
    }

    async fn run_case(ctx: &mut Ctx, case: &Json) -> Json {
        let r = run_kind(ctx, case).await;
        let out = outcome(ctx, r);
        ctx.db.rollback_and_chain().await.expect("rollback");
        out
    }

    /// All cases against a private DB: the results (class, `str(e)`, `message_log`) equal the oracle. Read only; the
    /// mutated meta is a copy (does not enter the cache, rule A9).
    #[tokio::test]
    async fn cases_match_oracle_db() {
        let Some(mut ctx) = db_ctx().await else {
            eprintln!("KARAT_TEST_SITES is not set, skipped");
            return;
        };
        let cases: Vec<Json> = serde_json::from_str(CASES).unwrap();
        let oracle: Json = serde_json::from_str(ORACLE).unwrap();
        let mut diff = Vec::new();
        let mut got = Map::new();
        for case in &cases {
            let id = case["id"].as_str().unwrap();
            let out = run_case(&mut ctx, case).await;
            if oracle["cases"].get(id) != Some(&out) {
                diff.push(format!(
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
            diff.is_empty(),
            "{} cases differ:\n{}",
            diff.len(),
            diff.join("\n")
        );
    }

    /// `validate_fields_for_doctype` on all DocTypes in the snapshot: the DocTypes that fail or give messages equal the
    /// oracle (class, `str(e)`, `message_log`).
    #[tokio::test]
    async fn all_doctypes_match_oracle_db() {
        let Some(mut ctx) = db_ctx().await else {
            eprintln!("KARAT_TEST_SITES is not set, skipped");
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

    /// Output of the oracle script (OE, handoff-s13 section 2) for [`CASES`] and all DocTypes.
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

/// Tests of the `DocType.validate` steps (FR-DESK-10, M6 S9). Messages marked "OE" were measured in the ephemeral
/// oracle of this stage (22 Dec 2026, scenarios `write/doctype/*`, `docs/m6/handoff-s09.md`); the others come from
/// the source.
#[cfg(test)]
mod doctype_validate_tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    fn docs(doctype: &str, rows: Json) -> Vec<Document> {
        rows.as_array()
            .expect("list")
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let mut d = Document::new(doctype);
                d.set("idx", Value::Int(i as i64 + 1));
                d.set("parent", "KT Uji");
                for (k, v) in r.as_object().expect("an object") {
                    d.set(k.clone(), pyval::from_json(v));
                }
                d
            })
            .collect()
    }

    /// DocType document `KT Uji` (`custom` 1); `fields` and `permissions` become children.
    fn dt(v: Json) -> Document {
        let mut doc = Document::new("DocType");
        doc.set("name", "KT Uji");
        doc.set("custom", Value::Int(1));
        doc.children.insert("fields".into(), Vec::new());
        doc.children.insert("permissions".into(), Vec::new());
        for (k, x) in v.as_object().expect("an object") {
            match k.as_str() {
                "fields" => doc.children.insert(k.clone(), docs("DocField", x.clone())),
                "permissions" => doc.children.insert(k.clone(), docs("DocPerm", x.clone())),
                _ => {
                    doc.set(k.clone(), pyval::from_json(x));
                    None
                }
            };
        }
        doc
    }

    fn names(d: &Document) -> Vec<String> {
        d.children["fields"]
            .iter()
            .map(|r| s(&r.fields, "fieldname"))
            .collect()
    }

    fn scrub(d: &mut Document) -> Result<(), Fail> {
        let mut n = 0;
        let mut random = || {
            n += 1;
            Ok(format!("ab{n:02}"))
        };
        scrub_field_names(FieldsHost::rows_mut(d), &mut random).unwrap()
    }

    fn thrown(r: Result<(), Fail>, exc: ExcType, message: &str, title: Option<&'static str>) {
        assert_eq!(
            r.unwrap_err(),
            Fail::Throw {
                exc,
                message: message.to_owned(),
                title
            }
        );
    }

    #[test]
    fn default_permission_rows() {
        let row = default_permission_row(&dt(json!({}))).unwrap();
        assert_eq!(row["role"], json!("System Manager"));
        assert_eq!(row["submit"], json!(0));
        assert_eq!(row.len(), 11);
        assert!(!row.contains_key("import") && !row.contains_key("cancel"));
        let row = default_permission_row(&dt(json!({"is_submittable": 1}))).unwrap();
        assert_eq!(row["submit"], json!(1));
        assert!(default_permission_row(&dt(json!({"istable": 1}))).is_none());
        let present = dt(json!({"permissions": [{"role": "KT User", "read": 1}]}));
        assert!(default_permission_row(&present).is_none());
    }

    /// OE messages. `in_patch` skips both checks (K-M6-18 item 1).
    #[test]
    fn developer_mode() {
        let standard = dt(json!({"custom": 0}));
        thrown(
            check_developer_mode(&standard, false, false),
            ExcType::CannotCreateStandardDoctypeError,
            "Not in Developer Mode! Set in site_config.json or make 'Custom' DocType.",
            None,
        );
        assert!(check_developer_mode(&standard, false, true).is_ok());
        assert!(check_developer_mode(&standard, true, false).is_ok());
        let custom_virtual = dt(json!({"is_virtual": 1}));
        for dev in [false, true] {
            thrown(
                check_developer_mode(&custom_virtual, false, dev),
                ExcType::CannotCreateStandardDoctypeError,
                "Not allowed to create custom Virtual DocType.",
                None,
            );
        }
        assert!(check_developer_mode(&custom_virtual, true, false).is_ok());
        assert!(check_developer_mode(&dt(json!({})), false, false).is_ok());
    }

    /// OE messages; naming strips surrounding spaces before `validate`, so that message comes only from the source.
    #[test]
    fn doctype_names() {
        const PATTERN: &str = "A DocType's name should start with a letter and can only consist of letters, numbers, \
                            spaces, underscores and hyphens";
        for ok in ["KT Uji", "Ab", "a-b_c 9", &"K".repeat(61)] {
            assert!(check_doctype_name(ok).is_ok(), "{ok}");
        }
        for bad in [
            "9 KT", "_KT", "-KT", "KT/Uji", "KT`Uji", "KT\u{e9}", "\u{e9}KT", "K", "",
        ] {
            thrown(
                check_doctype_name(bad),
                ExcType::NameError,
                PATTERN,
                Some("Invalid Name"),
            );
        }
        for bad in [" KT Uji", "KT Uji ", "KT Uji\n", "\tKT Uji"] {
            thrown(
                check_doctype_name(bad),
                ExcType::NameError,
                "DocType's name should not start or end with whitespace",
                None,
            );
        }
        let long = "K".repeat(62);
        thrown(
            check_doctype_name(&long),
            ExcType::NameError,
            &format!("Doctype name is limited to 61 characters ({long})"),
            None,
        );
    }

    /// The same slug is rejected across Page, Workspace, and DocType, except for the document itself.
    #[test]
    fn route_conflict() {
        let n = |v: &[(&'static str, &str)]| -> Vec<(&'static str, String)> {
            v.iter().map(|(a, b)| (*a, (*b).to_owned())).collect()
        };
        let present = n(&[
            ("Page", "print-format-builder"),
            ("Workspace", "KT Meja"),
            ("DocType", "KT Uji"),
        ]);
        assert!(!route_taken("DocType", "KT Uji", &present));
        assert!(route_taken("DocType", "KT uji", &present));
        assert!(route_taken("DocType", "KT-Uji", &present));
        assert!(route_taken("DocType", "KT Meja", &present));
        assert!(route_taken("Workspace", "KT Uji", &present));
        assert!(route_taken("DocType", "Print Format Builder", &present));
        assert!(!route_taken("DocType", "KT Lain", &present));
    }

    #[test]
    fn single_and_child_defaults() {
        let permission = json!([{"role": "KT User", "read": 1}]);
        let all = json!({"issingle": 1, "istable": 1, "allow_import": 1, "allow_rename": 1, "is_submittable": 1,
                           "permissions": permission});
        let mut d = dt(all);
        set_defaults_for_single_and_table(&mut d);
        for k in ["istable", "allow_import", "allow_rename", "is_submittable"] {
            assert!(!attr_truthy(&d, k), "{k}");
        }
        assert_eq!(d.children["permissions"].len(), 1);

        let mut d = dt(
            json!({"istable": 1, "allow_import": 1, "allow_rename": 1, "permissions": permission}),
        );
        set_defaults_for_single_and_table(&mut d);
        assert!(!attr_truthy(&d, "allow_import") && attr_truthy(&d, "allow_rename"));
        assert!(d.children["permissions"].is_empty());

        let mut d = dt(json!({"allow_import": 1, "permissions": permission}));
        set_defaults_for_single_and_table(&mut d);
        assert!(attr_truthy(&d, "allow_import") && d.children["permissions"].len() == 1);
    }

    #[test]
    fn fieldname_from_label() {
        let mut d = dt(json!({"fields": [
            {"label": " Nama Lengkap? ", "fieldtype": "Data", "unique": 1, "search_index": 1},
            {"label": "Alamat", "fieldtype": "Section Break"},
            {"label": "Kanan", "fieldtype": "Column Break"},
            {"label": "Lain", "fieldtype": "Tab Break"},
            {"label": "Name", "fieldtype": "Data"},
            {"fieldtype": "Section Break"},
            {"fieldtype": "Tab Break"},
            {"fieldname": "Harga (Rp)", "fieldtype": "Currency", "search_index": 1},
            {"label": "Tanpa Tipe"},
        ]}));
        scrub(&mut d).unwrap();
        assert_eq!(
            names(&d),
            [
                "nama_lengkap",
                "alamat_section",
                "kanan_column",
                "lain_tab",
                "name1",
                "section_break_ab01",
                "tab_break_ab02",
                "harga rp",
                "None",
            ]
        );
        let f = &d.children["fields"];
        assert!(!truthy(&f[0].fields, "search_index"));
        assert!(truthy(&f[7].fields, "search_index"));
    }

    /// OE messages.
    #[test]
    fn forbidden_and_empty_fieldname() {
        for name in RESTRICTED_FIELDNAMES {
            let mut d = dt(json!({"fields": [{"fieldname": name, "fieldtype": "Data"}]}));
            thrown(
                scrub(&mut d),
                ExcType::InvalidFieldNameError,
                &format!("Fieldname {name} is restricted"),
                None,
            );
        }
        let mut d = dt(json!({"fields": [
            {"fieldname": "a", "fieldtype": "Data"}, {"fieldtype": "Data"},
        ]}));
        thrown(
            scrub(&mut d),
            ExcType::ValidationError,
            "Row #2: Fieldname is required",
            Some("Missing Fieldname"),
        );
    }

    /// `random_string(4)` after `.lower()`: four characters `[a-z0-9]`.
    #[test]
    fn random_suffix() {
        let mut seen = std::collections::HashSet::new();
        for _ in 0..200 {
            let r = random_break_suffix().unwrap();
            assert_eq!(r.len(), 4, "{r}");
            assert!(
                r.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()),
                "{r}"
            );
            seen.insert(r);
        }
        assert!(seen.len() > 190, "{}", seen.len());
    }

    #[test]
    fn in_list_view_first_four_mandatory_fields() {
        let f = |n: &str, extra: Json| {
            let mut v = json!({"fieldname": n, "fieldtype": "Data", "reqd": 1});
            for (k, x) in extra.as_object().unwrap() {
                v[k] = x.clone();
            }
            v
        };
        let fields = json!([
            f("a", json!({})),
            f("sembunyi", json!({"hidden": 1})),
            f("table", json!({"fieldtype": "Table"})),
            f("opsional", json!({"reqd": 0})),
            f("b", json!({})),
            f("c", json!({})),
            f("d", json!({})),
            f("e", json!({})),
        ]);
        let shown = |d: &Document| -> Vec<String> {
            d.children["fields"]
                .iter()
                .filter(|r| truthy(&r.fields, "in_list_view"))
                .map(|r| s(&r.fields, "fieldname"))
                .collect()
        };
        let mut d = dt(json!({"fields": fields}));
        set_default_in_list_view(FieldsHost::rows_mut(&mut d));
        assert_eq!(shown(&d), ["a", "b", "c", "d"]);

        let mut d = dt(json!({"fields": fields}));
        d.children.get_mut("fields").unwrap()[3].set("in_list_view", Value::Int(1));
        set_default_in_list_view(FieldsHost::rows_mut(&mut d));
        assert_eq!(shown(&d), ["opsional"]);
    }

    #[test]
    fn translatable_by_fieldtype() {
        let mut d = dt(json!({"fields": [
            {"fieldname": "a", "fieldtype": "Data", "translatable": 1},
            {"fieldname": "b", "fieldtype": "Int", "translatable": 1},
        ]}));
        set_default_translatable(FieldsHost::rows_mut(&mut d));
        let f = &d.children["fields"];
        assert!(truthy(&f[0].fields, "translatable") && !truthy(&f[1].fields, "translatable"));
    }

    #[test]
    fn old_document_type() {
        for (old, new) in [
            ("Transaction", "Document"),
            ("Master", "Setup"),
            ("Other", "Other"),
        ] {
            let mut d = dt(json!({"document_type": old}));
            validate_document_type(&mut d);
            assert_eq!(attr_text(&d, "document_type").as_deref(), Some(new));
        }
    }

    /// OE messages.
    #[test]
    fn dashboard_index_suggestion() {
        let mut d = Row::new();
        d.insert("label".into(), Value::from("T"));
        assert_eq!(
            dashboard_index_message(&d).message_text(),
            "T should be indexed because it's referred in dashboard connections"
        );
    }

    /// OE messages; order: the `Single` message of an earlier row appears before the failure of the next row.
    #[test]
    fn doctype_permission_checks() {
        let env = |admin: bool| crate::perm_admin::ValidateEnv {
            is_administrator: admin,
            custom_roles: vec!["KT Custom Role".into()],
        };
        let run = |v: Json, admin: bool| {
            let mut d = dt(v);
            let (m, r) = doctype_permissions(&mut d, &env(admin));
            let m: Vec<String> = m.iter().map(MsgPrint::message_text).collect();
            (d, m, r.map_err(|e| e.0))
        };
        let (_, _, r) = run(json!({"permissions": [{"role": "KT User"}]}), true);
        assert_eq!(
            r.unwrap_err(),
            "For KT User at level 0 in KT Uji in row 1: No basic permissions set"
        );
        let sm = json!({"role": "System Manager", "read": 1});
        let (_, _, r) = run(json!({"permissions": [sm, sm]}), true);
        assert_eq!(
            r.unwrap_err(),
            "For System Manager at level 0 in KT Uji in row 1: Only one rule allowed with the same Role, Level and If \
             Owner"
        );
        let (d, m, r) = run(
            json!({"issingle": 1, "permissions": [
                {"role": "System Manager", "read": 1, "report": 1}, {"role": "KT User", "report": 0},
            ]}),
            true,
        );
        assert_eq!(m, ["Report cannot be set for Single types"]);
        assert_eq!(
            r.unwrap_err(),
            "For KT User at level 0 in KT Uji in row 2: No basic permissions set"
        );
        assert!(!truthy(&d.children["permissions"][0].fields, "report"));

        let custom = json!({"permissions": [{"role": "KT Custom Role", "read": 1}]});
        let (_, _, admin) = run(custom.clone(), true);
        let (_, _, sysmgr) = run(custom, false);
        assert!(admin.is_ok(), "{admin:?}");
        assert!(sysmgr.is_err());
        // Without permission rows: not an error.
        assert!(run(json!({}), true).2.is_ok());
    }

    #[test]
    fn amended_from() {
        assert!(make_amendable(&mut dt(json!({}))).is_none());
        let row = make_amendable(&mut dt(json!({"is_submittable": 1}))).unwrap();
        assert_eq!(row["fieldname"], json!("amended_from"));
        assert_eq!(row["options"], json!("KT Uji"));
        assert_eq!(row["search_index"], json!(1));
        let mut present = dt(json!({"is_submittable": 1, "fields": [
            {"fieldname": "amended_from", "fieldtype": "Link", "options": "KT Lama"},
        ]}));
        assert!(make_amendable(&mut present).is_none());
        assert_eq!(
            text(&present.children["fields"][0].fields, "options"),
            Some("KT Uji")
        );
    }

    /// Five tree fields and `nsm_parent_field`; both `check_nsm_parent_field` messages are from OE
    /// (`tree_submittable`).
    #[test]
    fn field_tree() {
        let mut d = dt(json!({"is_tree": 1, "nsm_parent_field": "lama"}));
        let rows = add_nestedset_fields(&mut d);
        let got: Vec<_> = rows
            .iter()
            .map(|r| r["fieldname"].as_str().unwrap())
            .collect();
        assert_eq!(
            got,
            ["lft", "rgt", "is_group", "old_parent", "parent_kt_uji"]
        );
        assert_eq!(
            attr_text(&d, "nsm_parent_field").as_deref(),
            Some("parent_kt_uji")
        );
        thrown(
            check_nsm_parent_field(&d),
            ExcType::InvalidFieldNameError,
            "Parent Field must be a valid fieldname",
            None,
        );
        let mut present = dt(json!({"nsm_parent_field": "induk", "fields": [
            {"fieldname": "lft", "fieldtype": "Int"}, {"fieldname": "induk", "fieldtype": "Link"},
        ]}));
        assert!(add_nestedset_fields(&mut present).is_empty());
        assert!(check_nsm_parent_field(&present).is_ok());
        present.set("nsm_parent_field", "");
        thrown(
            check_nsm_parent_field(&present),
            ExcType::MandatoryError,
            "<strong>Parent Field (Tree)</strong> is a mandatory field",
            None,
        );
    }

    #[test]
    fn child_column_ddl() {
        assert_eq!(
            child_table_ddl("KT Uji"),
            [
                "alter table `tabKT Uji` add column if not exists parent varchar(140)",
                "alter table `tabKT Uji` add column if not exists parenttype varchar(140)",
                "alter table `tabKT Uji` add column if not exists parentfield varchar(140)",
            ]
        );
    }

    /// OE messages.
    #[test]
    fn web_view_needs_route() {
        let mut d = dt(json!({"route": "/a/b/", "has_web_view": 1}));
        thrown(
            validate_website(&mut d),
            ExcType::ValidationError,
            "Field \"route\" is mandatory for Web Views",
            Some("Missing Field"),
        );
        assert_eq!(attr_text(&d, "route").as_deref(), Some("a/b"));
        let mut d =
            dt(json!({"has_web_view": 1, "fields": [{"fieldname": "route", "fieldtype": "Data"}]}));
        assert!(validate_website(&mut d).is_ok());
        for (route, type_name) in [
            (json!(5), "int"),
            (json!(true), "bool"),
            (json!(["/a/"]), "list"),
        ] {
            let mut d = dt(json!({"route": route}));
            assert_eq!(
                validate_website(&mut d).unwrap_err(),
                Fail::raise(
                    ExcType::AttributeError,
                    format!("'{type_name}' object has no attribute 'strip'")
                )
            );
        }
        assert!(validate_website(&mut dt(json!({"route": 0}))).is_ok());
    }

    /// OE messages.
    #[test]
    fn attachment_limit() {
        let fields = json!([
            {"fieldname": "a", "fieldtype": "Attach"},
            {"fieldname": "b", "fieldtype": "Attach Image"},
            {"fieldname": "c", "fieldtype": "Attach"},
            {"fieldname": "d", "fieldtype": "Data"},
        ]);
        let mut d = dt(json!({"max_attachments": 1, "fields": fields}));
        let m = ensure_minimum_max_attachment_limit(&mut d)
            .unwrap()
            .unwrap();
        assert_eq!(
            m.message_text(),
            "Number of attachment fields are more than <strong>Max Attachments</strong>, limit updated to 3."
        );
        assert_eq!(value_cint(d.fields.get("max_attachments")), 3);
        for limit in [0, 3, 9] {
            let mut d = dt(json!({"max_attachments": limit, "fields": fields}));
            assert!(
                ensure_minimum_max_attachment_limit(&mut d)
                    .unwrap()
                    .is_none()
            );
            assert_eq!(value_cint(d.fields.get("max_attachments")), limit);
        }
        // Python comparison as is: `3 > 2.5`, `3 > True`, but not `3 > 3.0`.
        for (limit, raised) in [
            (json!(2.5), true),
            (json!(3.0), false),
            (json!(3.5), false),
            (json!(true), true),
            (json!(-1), true),
            (json!(u64::MAX), false),
            (json!(false), false),
            (json!(""), false),
        ] {
            let mut d = dt(json!({"max_attachments": limit, "fields": fields}));
            let m = ensure_minimum_max_attachment_limit(&mut d).unwrap();
            assert_eq!(m.is_some(), raised, "{limit}");
        }
        for (limit, type_name) in [
            (json!("9"), "str"),
            (json!([9]), "list"),
            (json!({"a": 1}), "dict"),
        ] {
            let mut d = dt(json!({"max_attachments": limit, "fields": fields}));
            assert_eq!(
                ensure_minimum_max_attachment_limit(&mut d).unwrap_err(),
                Fail::raise(
                    ExcType::TypeError,
                    format!("'>' not supported between instances of 'int' and '{type_name}'")
                )
            );
        }
    }

    #[test]
    fn old_naming_expressions() {
        let mut d = dt(json!({"autoname": "format:A-{#}", "naming_rule": "Expression"}));
        let m = patch_old_naming_expressions(&mut d).unwrap();
        assert_eq!(
            m.message_text(),
            "Warning: Usage of 'format:' is discouraged."
        );
        assert_eq!(
            attr_text(&d, "naming_rule").as_deref(),
            Some("Expression (old style)")
        );
        for (autoname, rule, want) in [
            ("A-.#", "Expression (old style)", "Expression"),
            ("hash", "Random", "Random"),
        ] {
            let mut d = dt(json!({"autoname": autoname, "naming_rule": rule}));
            assert!(patch_old_naming_expressions(&mut d).is_none());
            assert_eq!(attr_text(&d, "naming_rule").as_deref(), Some(want));
        }
        let mut d = dt(json!({"naming_rule": "Expression (old style)"}));
        assert!(patch_old_naming_expressions(&mut d).is_none());
        assert_eq!(
            attr_text(&d, "naming_rule").as_deref(),
            Some("Expression (old style)")
        );
    }

    /// OE messages. A `Section Break` named like a method is accepted; a virtual field may override a class property.
    #[test]
    fn field_names_clash_with_class() {
        let m = dir_manifest().unwrap();
        let run = |class: &str, v: Json| {
            let mut meta = DocMeta::new(class);
            meta.attrs.insert("custom".into(), Value::Int(1));
            field_name_conflicts(&meta, m, &docs("DocField", v)).unwrap()
        };
        thrown(
            run(
                "KT Uji",
                json!([{"fieldname": "save", "label": "Save", "fieldtype": "Data"}]),
            ),
            ExcType::ValidationError,
            "Fieldname 'Save' conflicting with a controller method of the name save in KT Uji",
            None,
        );
        thrown(
            run(
                "KT Uji",
                json!([{"fieldname": "is_locked", "fieldtype": "Check"}]),
            ),
            ExcType::ValidationError,
            "Fieldname 'is_locked' conflicting with a class property of the name is_locked in KT Uji",
            None,
        );
        for ok in [
            json!([{"fieldname": "is_locked", "fieldtype": "Check", "is_virtual": 1}]),
            json!([{"fieldname": "save", "fieldtype": "Section Break"}]),
            json!([{"fieldname": "judul", "fieldtype": "Data"}]),
        ] {
            assert!(run("KT Uji", ok.clone()).is_ok(), "{ok}");
        }
        assert!(
            run(
                "DocField",
                json!([{"fieldname": "save", "fieldtype": "Data"}])
            )
            .is_ok()
        );
    }

    /// Message from the source: this branch is reached only with `developer_mode` (standard DocType).
    #[test]
    fn default_print_format() {
        let mut d = dt(json!({"default_print_format": "KT Cetak"}));
        assert!(check_default_print_format(&d).is_ok());
        d.set("custom", Value::Int(0));
        thrown(
            check_default_print_format(&d),
            ExcType::ValidationError,
            "Standard DocType cannot have default print format, use Customize Form",
            None,
        );
    }

    fn meta_of(fields: Json) -> DocMeta {
        let mut m = DocMeta::new("KT Uji");
        m.fields = docs("DocField", fields)
            .into_iter()
            .map(|d| MetaRow::new("DocField", d.fields))
            .collect();
        m
    }

    /// `UPDATE` only for a new `fetch_from`; an identifier with a backtick is quoted.
    #[test]
    fn refill_fetch_from() {
        let link = json!({"fieldname": "ref", "fieldtype": "Link", "options": "KT `Lain"});
        let title = json!({"fieldname": "judul", "fieldtype": "Data", "fetch_from": "ref.title"});
        let mut empty = title.clone();
        empty["fetch_from"] = json!("");
        let new = meta_of(json!([link, title]));
        let sql = setup_fields_to_fetch(&meta_of(json!([link, empty])), &new);
        assert_eq!(
            sql,
            [
                "UPDATE `tabKT Uji` as target INNER JOIN `tabKT ``Lain` as source ON `target`.`ref` = `source`.`name` \
                 SET `target`.`judul` = `source`.`title` WHERE ifnull(`target`.`judul`, '')=''"
            ]
        );
        assert!(setup_fields_to_fetch(&new, &new).is_empty());

        let mut mandatory = title.clone();
        mandatory["not_nullable"] = json!(1);
        let sql =
            setup_fields_to_fetch(&meta_of(json!([link])), &meta_of(json!([link, mandatory])));
        assert!(sql[0].ends_with("WHERE `target`.`judul`=''"), "{}", sql[0]);

        // A `fetch_from` that does not go through a Link field is not refilled (`Meta.get_fields_to_fetch`).
        let orphan = meta_of(json!([title]));
        assert!(setup_fields_to_fetch(&meta_of(json!([])), &orphan).is_empty());
    }

    /// The `in_migrate` condition in `check_hidden_and_mandatory` (`doctype.py:validate_fields`).
    #[test]
    fn hidden_mandatory_check_skipped_during_migrate() {
        let mut d = Row::new();
        for (k, v) in [
            ("fieldname", Value::from("a")),
            ("fieldtype", Value::from("Data")),
            ("hidden", Value::Int(1)),
            ("reqd", Value::Int(1)),
        ] {
            d.insert(k.into(), v);
        }
        assert!(check_hidden_and_mandatory("KT Uji", &d, false).is_err());
        assert!(check_hidden_and_mandatory("KT Uji", &d, true).is_ok());
    }
}
