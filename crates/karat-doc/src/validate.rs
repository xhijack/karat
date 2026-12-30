//! Validation before a save: port of `model/document.py:Document._validate` (1072–1102) and its helpers
//! (`_get_missing_mandatory_fields`, `_validate_data_fields`, `_validate_selects`, `_validate_non_negative`,
//! `_fix_rating_value`, `_validate_code_fields`, `_sync_autoname_field`, `_extract_images_from_text_editor`,
//! `_sanitize_content`, `_save_passwords`, `_validate_length`, `validate_set_only_once`, `is_child_table_same`)
//! (FR-DOC-3, FR-DOC-6, FR-DOC-7, FR-DOC-10; docs/m3/validation.md 2.1–2.8).
//!
//! Upstream order: mandatory of the parent and all children, then the data steps of the parent up to
//! `_validate_length`, then every child row (`get_all_children()`: non-computed Table fields in meta order) with the
//! same steps without mandatory, then `optional_fields` (new document) or `validate_set_only_once`. The validators for
//! Data values are in [`validators`].

use crate::flags::IgnoreSavePasswords;
use crate::serialize::{ValidDict, get_valid_dict};
use crate::validators::{self, py_cstr, py_str};
use crate::{Action, DocState, num, pyval, shadow};
use karat_core::dateutil::{ParseEnv, Parsed, TzInfo, data};
use karat_core::html::{has_html_tags, sanitize_html, strip_html};
use karat_core::meta::{NO_VALUE_FIELDS, is_table_fieldtype};
use karat_core::pystr::{PyInt, cint_str_big, py_strip};
use karat_core::{Ctx, DocMeta, Document, ExcType, FrappeError, FrappeResult, MsgPrint, Value};
use serde_json::Value as Json;
use time::PrimitiveDateTime;

/// `frappe.bold(text)`.
pub fn bold(text: &str) -> String {
    format!("<strong>{text}</strong>")
}

/// `_(df.label)` for message text: a NULL label becomes `"None"` (`frappe.utils.translations._` returns
/// `None` as is, then `str.format`/`frappe.bold` print `None`); an empty label stays `""` (review finding
/// L1b-03).
pub fn df_label(df: &karat_core::MetaRow) -> &str {
    df.get_str("label").unwrap_or("None")
}

/// Field label (`_(meta.get_label(f))`: `df.get("label")`, NULL -> `"None"`), or the default label
/// (`DEFAULT_FIELD_LABELS`) for standard columns, or `"No Label"` (`Meta.get_label`).
pub fn get_label(meta: &karat_core::DocMeta, fieldname: &str) -> String {
    if let Some(df) = meta.get_field(fieldname) {
        return df_label(df).to_owned();
    }
    match fieldname {
        "name" => "ID",
        "creation" => "Created On",
        "docstatus" => "Document Status",
        "idx" => "Index",
        "modified" => "Last Updated On",
        "modified_by" => "Last Updated By",
        "owner" => "Created By",
        "_user_tags" => "Tags",
        "_liked_by" => "Liked By",
        "_assign" => "Assigned To",
        _ => "No Label",
    }
    .to_owned()
}

/// `self.get("parentfield")` is truthy: the document is a child row (messages use the form `Row #idx`).
fn is_child_row(doc: &Document) -> bool {
    doc.get("parentfield").is_some_and(pyval::truthy)
}

/// `str(self.idx)` for messages.
fn idx_str(doc: &Document) -> String {
    py_str(doc.get("idx").unwrap_or(&Value::Null))
}

/// `self.is_new()`.
fn doc_is_new(doc: &Document) -> bool {
    doc.get("__islocal").is_some_and(pyval::truthy)
}

/// Child rows of `get_all_children()`: non-computed Table fields in meta order, rows in list order.
fn child_rows(st: &DocState) -> Vec<(String, usize)> {
    let mut out = Vec::new();
    for df in st.meta().table_fields(false) {
        let Some(fieldname) = df.fieldname() else {
            continue;
        };
        let n = st.doc.children.get(fieldname).map_or(0, Vec::len);
        for i in 0..n {
            out.push((fieldname.to_owned(), i));
        }
    }
    out
}

/// `_get_missing_mandatory_fields()` of one document: `(fieldname, message)`.
fn missing_mandatory_fields(doc: &Document, meta: &DocMeta) -> Vec<(String, String)> {
    let row_msg = |label: &str| {
        format!(
            "Error: {} Row #{}: Value missing for: {label}",
            bold(&doc.doctype),
            idx_str(doc)
        )
    };
    let mut missing: Vec<(String, String)> = Vec::new();
    for df in meta.fields.iter().filter(|f| f.get_int("reqd") == 1) {
        let Some(fieldname) = df.fieldname() else {
            continue;
        };
        let fieldtype = df.fieldtype();
        let label = df_label(df);
        let is_missing = if is_table_fieldtype(fieldtype) {
            // `self.get(table)` is a list of rows (`doc.children`).
            doc.children.get(fieldname).is_none_or(Vec::is_empty)
        } else {
            let value = doc.get(fieldname).cloned().unwrap_or(Value::Null);
            let empty_list = matches!(&value, Value::Json(Json::Array(a)) if a.is_empty());
            let text = py_cstr(&value);
            // `strip_html(value).strip()`: Python `str.strip()` also trims `\x1c`-`\x1f` (DOC-4).
            let has_text = !py_strip(&strip_html(&text)).is_empty();
            let has_text_or_img = has_text || text.contains("<img");
            let has_content = match fieldtype {
                "Text Editor" => has_text_or_img,
                "Code" if df.options() == Some("HTML") => has_text_or_img,
                "Check" => true,
                _ => has_text,
            };
            matches!(value, Value::Null | Value::Json(Json::Null)) || empty_list || !has_content
        };
        if is_missing {
            let msg = if is_table_fieldtype(fieldtype) {
                format!("Error: Data missing in table {label}")
            } else if is_child_row(doc) {
                row_msg(label)
            } else {
                format!(
                    "Error: Value missing for {}: {label}",
                    df.get_str("parent").unwrap_or(&meta.name)
                )
            };
            missing.push((fieldname.to_owned(), msg));
        }
    }
    // `if self.meta.istable`: `parent` and `parenttype` are required (label = fieldname).
    if meta.istable() {
        for fieldname in ["parent", "parenttype"] {
            if !doc.get(fieldname).is_some_and(pyval::truthy) {
                let msg = if is_child_row(doc) {
                    row_msg(fieldname)
                } else {
                    format!("Error: Value missing for None: {fieldname}")
                };
                missing.push((fieldname.to_owned(), msg));
            }
        }
    }
    missing
}

/// `_validate_mandatory()`: empty `reqd` fields in the parent and then in every child row -> `msgprint(msg)` per field,
/// then `MandatoryError("[doctype, name]: fieldnames")` without an extra message.
pub fn validate_mandatory(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    if st.flags.ignore_mandatory {
        return Ok(());
    }
    let mut missing = missing_mandatory_fields(&st.doc, st.meta());
    for (fieldname, i) in child_rows(st) {
        let Some(row) = st.doc.children.get(&fieldname).and_then(|r| r.get(i)) else {
            continue;
        };
        let meta = st.metas.meta_of(&row.doctype)?;
        missing.extend(missing_mandatory_fields(row, meta));
    }
    if missing.is_empty() {
        return Ok(());
    }
    for (_, msg) in &missing {
        ctx.msgprint(MsgPrint::new(msg.clone()))?;
    }
    let fields: Vec<&str> = missing.iter().map(|(f, _)| f.as_str()).collect();
    Err(FrappeError::new(
        ExcType::MandatoryError,
        format!(
            "[{}, {}]: {}",
            st.doc.doctype,
            py_str(st.doc.get("name").unwrap_or(&Value::Null)),
            fields.join(", ")
        ),
    ))
}

/// `_validate_data_fields()` for the parent [`DocState`].
pub fn validate_data_fields(st: &DocState) -> FrappeResult<()> {
    validate_data_fields_doc(&st.doc, st.meta(), st.email_frames)
}

/// `_validate_data_fields()` of one document: the fieldtype Phone first (`validate_phone_number_with_country_code`),
/// then Data fields with the option Email/Name/Phone/URL/IBAN ([`validators`]).
pub fn validate_data_fields_doc(
    doc: &Document,
    meta: &DocMeta,
    email_frames: validators::EmailFrames,
) -> FrappeResult<()> {
    for df in meta.fields.iter().filter(|f| f.fieldtype() == "Phone") {
        let Some(fieldname) = df.fieldname() else {
            continue;
        };
        if doc.get(fieldname).is_some_and(pyval::truthy) {
            // STUB S-DOC-13: `validate_phone_number_with_country_code` (`phonenumbers` library).
            return Err(FrappeError::not_implemented(format!(
                "validation of fieldtype Phone {fieldname} (phonenumbers)"
            )));
        }
    }
    for df in meta.fields.iter().filter(|f| f.fieldtype() == "Data") {
        let Some(fieldname) = df.fieldname() else {
            continue;
        };
        let value = doc.get(fieldname).cloned().unwrap_or(Value::Null);
        if !pyval::truthy(&value) {
            continue;
        }
        if let Some(old) = df.get_str("oldfieldtype")
            && !old.is_empty()
            && old != "Data"
        {
            continue;
        }
        match df.options() {
            Some("Email") => {
                let standard = |v: Option<&Value>| {
                    matches!(v.and_then(pyval::as_str), Some("Guest" | "Administrator"))
                };
                if standard(doc.get("owner")) && standard(Some(&value)) {
                    continue;
                }
                for email in validators::split_emails(&py_cstr(&value)) {
                    validators::validate_email_address_with(&email, email_frames.max_frames())?;
                }
            }
            Some("Name") => {
                validators::validate_name(&value)?;
            }
            Some("Phone") => {
                validators::validate_phone_number(&value)?;
            }
            Some("URL") => {
                validators::validate_url(&value)?;
            }
            Some("IBAN") => {
                validators::validate_iban(&value)?;
            }
            _ => {}
        }
    }
    Ok(())
}

/// `_validate_selects()` for the parent [`DocState`].
pub fn validate_selects(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let meta = st.metas.parent.clone();
    validate_selects_doc(ctx, &mut st.doc, &meta)
}

/// `_validate_selects()` of one document: a truthy value goes through `cstr().strip()` and must then be in the options.
/// Upstream's `if not filter(None, options)` is never true (a `filter` object is always truthy), so options that are
/// all empty are still checked.
pub fn validate_selects_doc(ctx: &mut Ctx, doc: &mut Document, meta: &DocMeta) -> FrappeResult<()> {
    for df in meta.fields.iter().filter(|f| f.fieldtype() == "Select") {
        let (Some(fieldname), Some(options)) = (df.fieldname(), df.options()) else {
            continue;
        };
        if matches!(options, "[Select]" | "Loading...") || fieldname == "naming_series" {
            continue;
        }
        let value = doc.get(fieldname).cloned().unwrap_or(Value::Null);
        if !pyval::truthy(&value) || options.is_empty() {
            continue;
        }
        let opts: Vec<&str> = options.split('\n').collect();
        let stripped = py_strip(&py_cstr(&value)).to_owned();
        doc.set(fieldname, Value::Str(stripped.clone()));
        if !opts.contains(&stripped.as_str()) {
            let prefix = if is_child_row(doc) {
                format!("Row #{}:", idx_str(doc))
            } else {
                String::new()
            };
            let label = get_label(meta, fieldname);
            return Err(ctx.throw(
                ExcType::ValidationError,
                format!(
                    "{prefix} {label} cannot be \"{stripped}\". It should be one of \"{}\"",
                    opts.join("\", \"")
                ),
            ));
        }
    }
    Ok(())
}

/// `_validate_non_negative()` of one document.
fn validate_non_negative_doc(ctx: &mut Ctx, doc: &Document, meta: &DocMeta) -> FrappeResult<()> {
    for df in &meta.fields {
        if df.get_int("non_negative") != 1
            || !matches!(df.fieldtype(), "Int" | "Float" | "Currency" | "Percent")
        {
            continue;
        }
        let Some(fieldname) = df.fieldname() else {
            continue;
        };
        if num::flt(doc.get(fieldname).unwrap_or(&Value::Null)) < 0.0 {
            let label = df_label(df);
            let msg = if is_child_row(doc) {
                format!(
                    "{} Row #{}: Value cannot be negative for {}",
                    bold(&doc.doctype),
                    idx_str(doc),
                    bold(label)
                )
            } else {
                format!(
                    "Value cannot be negative for {}: {}",
                    df.get_str("parent").unwrap_or(&meta.name),
                    bold(label)
                )
            };
            return Err(ctx.throw_with(
                MsgPrint::new(msg)
                    .raise(ExcType::NonNegativeError)
                    .title("Negative Value"),
            ));
        }
    }
    Ok(())
}

/// `_validate_non_negative()` of the parent.
pub fn validate_non_negative(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    validate_non_negative_doc(ctx, &st.doc, st.meta())
}

/// `_fix_rating_value()` of one document: a Rating goes through `flt` and is then clamped to 0..1.
fn fix_rating_value_doc(doc: &mut Document, meta: &DocMeta) {
    for df in meta.fields.iter().filter(|f| f.fieldtype() == "Rating") {
        let Some(fieldname) = df.fieldname() else {
            continue;
        };
        let f = num::flt(&doc.get(fieldname).cloned().unwrap_or(Value::Null));
        // `max(0, min(value, 1))`: the result is int 0/1 when the limit wins (including 0.0 and NaN, because
        // `max` returns its first argument when nothing is greater).
        let clamped = if f > 1.0 {
            Value::Int(1)
        } else if f > 0.0 {
            Value::Float(f)
        } else {
            Value::Int(0)
        };
        doc.set(fieldname, clamped);
    }
}

/// `_fix_rating_value()` of the parent.
pub fn fix_rating_value(st: &mut DocState) {
    let meta = st.metas.parent.clone();
    fix_rating_value_doc(&mut st.doc, &meta);
}

/// `_validate_code_fields()` of one document: a non-empty Code field in Python needs `validate_python_code` (D-4).
fn validate_code_fields_doc(doc: &Document, meta: &DocMeta) -> FrappeResult<()> {
    for df in meta.fields.iter().filter(|f| f.fieldtype() == "Code") {
        let Some(fieldname) = df.fieldname() else {
            continue;
        };
        if matches!(df.options(), Some("Python" | "PythonExpression"))
            && doc.get(fieldname).is_some_and(pyval::truthy)
        {
            // STUB S-DOC-14: `validate_python_code` (CPython compile, error position). Not a Server Script: upstream
            // validates it without looking at `server_script_enabled`, so it is never 403 (gaps V11).
            return Err(FrappeError::not_implemented(format!(
                "validation of Python code {fieldname}"
            )));
        }
    }
    Ok(())
}

/// `_validate_code_fields()` of the parent.
pub fn validate_code_fields(st: &DocState) -> FrappeResult<()> {
    validate_code_fields_doc(&st.doc, st.meta())
}

/// Environment of `dateutil.parser.parse` from the clock of `Ctx` (today in the UTC of the oracle process, not the
/// System Settings time zone).
fn parse_env(ctx: &Ctx) -> ParseEnv {
    ParseEnv::from_clock(ctx.clock.as_ref())
}

/// `getdate(value)` (`utils/data.py`) for `cast_fieldtype`: falsy -> today, date/datetime -> date, not text
/// -> None (`is_invalid_date_string`), text through `date.fromisoformat` and then `dateutil.parser.parse(dayfirst)`
/// ([`crate::format::getdate`]; malformed text `ValidationError` "... is not a valid date string.", review finding
/// L1b-42).
fn getdate(ctx: &Ctx, value: &Value) -> FrappeResult<Value> {
    if !pyval::truthy(value) {
        return Ok(Value::Date(ctx.now()?.date()));
    }
    Ok(match crate::format::getdate(value, &parse_env(ctx))? {
        None => Value::Null,
        Some(d) => Value::Date(d),
    })
}

/// `to_timedelta(value)`: text through `dateutil.parser.parse(value)`, then the hours/minutes/seconds/microseconds of
/// the result ([`data::to_timedelta`]; `ParserError`, `OverflowError`, `InvalidOperation` escape), any other value
/// (timedelta, None, number) as is.
pub(crate) fn to_timedelta(ctx: &Ctx, value: &Value) -> FrappeResult<Value> {
    let Some(s) = pyval::as_str(value) else {
        return Ok(value.clone());
    };
    Ok(Value::Time(data::to_timedelta(s, &parse_env(ctx))?))
}

/// `cast_fieldtype(fieldtype, value)` (`utils/data.py`). Used by `_sync_autoname_field` and update after submit
/// (`Document.get_value` -> `Document.cast`, [`crate::docstatus`]). Int/Check = `cint(value)`, Python's unbounded
/// `int`: a result outside i64 is D-4 S-DOC-20 through [`num::cint_checked`] (K-M5-82 d), not a silently saturated
/// value.
pub fn cast_fieldtype(ctx: &Ctx, fieldtype: &str, value: &Value) -> FrappeResult<Value> {
    Ok(match fieldtype {
        "Currency" | "Float" | "Percent" => Value::Float(num::flt(value)),
        "Int" | "Check" => Value::Int(num::cint_checked(value)?),
        "Data" | "Text" | "Small Text" | "Long Text" | "Text Editor" | "Select" | "Link"
        | "Dynamic Link" => Value::Str(py_cstr(value)),
        "Date" => getdate(ctx, value)?,
        "Datetime" => match cast_datetime(ctx, value)? {
            Some(v) => v,
            None => Value::Datetime(ctx.now()?),
        },
        "Time" => to_timedelta(ctx, value)?,
        _ => value.clone(),
    })
}

/// Datetime branch of [`cast_fieldtype`] = `get_datetime(value)`: `None` gives the current time (returned as `None`
/// here, the caller reads the clock of `Ctx`); `""` and values that are not text (`0`, `False`, dict) become None
/// through `is_invalid_date_string` (review findings L1b-21/L1d-01); a timedelta is returned as is. This differs from
/// `getdate`, which gives today for every falsy value. A zoned Datetime becomes the text `str(dt)`: both of its users
/// (`Document.get_value` in update after submit: `!=` with a naive DB value is always true and the message then uses
/// `str`; `_sync_autoname_field`: a document value written through `get_valid_dict(convert_dates_to_str=True)` and
/// `json_handler`) only read `str(dt)`; a `tzoffset` offset beyond 24 hours becomes the `ValueError` of `utcoffset` at
/// that point, as upstream.
fn cast_datetime(ctx: &Ctx, value: &Value) -> FrappeResult<Option<Value>> {
    cast_datetime_env(value, &parse_env(ctx))
}

/// [`cast_datetime`] with an explicit [`ParseEnv`] (the default date of `dateutil` from the clock of `Ctx`).
fn cast_datetime_env(value: &Value, env: &ParseEnv) -> FrappeResult<Option<Value>> {
    if matches!(value, Value::Null | Value::Json(Json::Null)) {
        return Ok(None);
    }
    if let Value::Time(td) = value {
        return Ok(Some(Value::Time(*td)));
    }
    Ok(Some(match get_datetime_parsed(value, env)? {
        None => Value::Null,
        Some(p) if !p.tz.is_aware() => Value::Datetime(p.naive),
        Some(p) => Value::Str(p.py_str()?),
    }))
}

/// `_sync_autoname_field()`: autoname `field:<f>` and `name` is set -> `<f>` = `cast(name, df)` when it differs.
fn sync_autoname_field_doc(ctx: &Ctx, doc: &mut Document, meta: &DocMeta) -> FrappeResult<()> {
    let autoname = meta
        .attrs
        .get("autoname")
        .and_then(pyval::as_str)
        .unwrap_or_default();
    let Some((_, fieldname)) = autoname.split_once("field:") else {
        return Ok(());
    };
    let name = doc.get("name").cloned().unwrap_or(Value::Null);
    if fieldname.is_empty() || !pyval::truthy(&name) {
        return Ok(());
    }
    let casted = match meta.get_field(fieldname) {
        Some(df) => cast_fieldtype(ctx, df.fieldtype(), &name)?,
        None => name,
    };
    if !pyval::py_eq(&casted, doc.get(fieldname).unwrap_or(&Value::Null)) {
        doc.set(fieldname, casted);
    }
    Ok(())
}

/// `_extract_images_from_text_editor()` (document.py 3665–3670) -> `extract_images_from_doc` (utils.py 246–252): every
/// Text Editor field goes through [`crate::file::attach::extract_images_from_html`] (private unless the meta of the
/// document/row has `make_attachments_public`; child rows are attached to `parenttype`/`parent`), and the value is
/// `set` when there is a data URL.
async fn extract_images_from_text_editor_doc(
    ctx: &mut Ctx,
    doc: &mut Document,
    meta: &DocMeta,
) -> FrappeResult<()> {
    if doc.doctype == "DocType" {
        return Ok(());
    }
    let is_private = !meta.truthy("make_attachments_public");
    let attach_to = if meta.istable() {
        (
            doc.get("parenttype").cloned().unwrap_or(Value::Null),
            doc.get("parent").cloned().unwrap_or(Value::Null),
        )
    } else {
        (
            Value::from(doc.doctype.as_str()),
            doc.get("name").cloned().unwrap_or(Value::Null),
        )
    };
    for df in meta
        .fields
        .iter()
        .filter(|f| f.fieldtype() == "Text Editor")
    {
        let Some(fieldname) = df.fieldname() else {
            continue;
        };
        let Some(content) = doc
            .get(fieldname)
            .and_then(pyval::as_str)
            .map(str::to_owned)
        else {
            continue;
        };
        if content.is_empty() {
            continue;
        }
        if let Some(new) = crate::file::attach::extract_images_from_html(
            ctx,
            &content,
            (&attach_to.0, &attach_to.1),
            is_private,
        )
        .await?
        {
            doc.set(fieldname, Value::Str(new));
        }
    }
    Ok(())
}

/// `_sanitize_content(action)` of one document: every `str` value of the valid dict (without virtual fields) that
/// contains `<` or `>` goes through `sanitize_html` and is then `set`, except for a markdown marker without tags and
/// for excluded fields (`ignore_xss_filter`, Data/Small Text/Text with the option Email, Attach/Attach
/// Image/Barcode/Code/JSON, a cancelled document, or `update_after_submit` for a field without `allow_on_submit` in an
/// existing document). Standard columns without a DocField are still sanitised. `linkify` has no effect since upstream
/// uses nh3.
fn sanitize_content_doc(
    doc: &mut Document,
    meta: &DocMeta,
    action: Option<Action>,
) -> FrappeResult<()> {
    let cancelled = num::cint(doc.get("docstatus").unwrap_or(&Value::Null)) == 2;
    let is_new = doc_is_new(doc);
    let values = get_valid_dict(
        doc,
        meta,
        ValidDict {
            ignore_virtual: true,
            ..ValidDict::default()
        },
    )?;
    for (fieldname, value) in values {
        let Some(text) = pyval::as_str(&value) else {
            continue;
        };
        if text.is_empty() || (!text.contains('<') && !text.contains('>')) {
            continue;
        }
        if text.contains("<!-- markdown -->") && !has_html_tags(text) {
            continue;
        }
        if let Some(df) = meta.get_field(&fieldname) {
            let ft = df.fieldtype();
            let skip = df.truthy("ignore_xss_filter")
                || (matches!(ft, "Data" | "Small Text" | "Text") && df.options() == Some("Email"))
                || matches!(ft, "Attach" | "Attach Image" | "Barcode" | "Code" | "JSON")
                || cancelled
                || (action == Some(Action::UpdateAfterSubmit)
                    && !df.truthy("allow_on_submit")
                    && !is_new);
            if skip {
                continue;
            }
        }
        let sanitized = sanitize_html(text)?;
        doc.set(fieldname, Value::Str(sanitized));
    }
    Ok(())
}

/// `_sanitize_content()` of the parent (`action` = `self._action`).
pub fn sanitize_content(st: &mut DocState) -> FrappeResult<()> {
    let meta = st.metas.parent.clone();
    sanitize_content_doc(&mut st.doc, &meta, st.action)
}

/// MariaDB server error number of a DB error.
fn server_errno(e: &karat_db::DbError) -> Option<u16> {
    match e {
        karat_db::DbError::Sqlx(sqlx::Error::Database(d)) => d
            .try_downcast_ref::<sqlx::mysql::MySqlDatabaseError>()
            .map(sqlx::mysql::MySqlDatabaseError::number),
        _ => None,
    }
}

/// The `TypeError` raised by `is_dummy_password(pwd)` (`"".join(set(pwd))`) or `encrypt(pwd)` for a
/// Password value that is not a `str`; `Ok(true)` when the value is a dummy (`set(pwd) == {"*"}`, e.g. `["*"]`).
fn non_str_password(value: &Value) -> FrappeResult<bool> {
    let type_error = |m: String| FrappeError::new(ExcType::TypeError, m);
    let items: Vec<Json> = match value {
        Value::Json(Json::Array(a)) => a.clone(),
        Value::Json(Json::Object(o)) => o.keys().map(|k| Json::String(k.clone())).collect(),
        other => {
            return Err(type_error(format!(
                "'{}' object is not iterable",
                pyval::py_type_name(other)
            )));
        }
    };
    let mut set: Vec<Json> = Vec::new();
    for item in items {
        if let Json::Array(_) | Json::Object(_) = item {
            let t = pyval::py_type_name(&pyval::from_json(&item));
            return Err(type_error(format!(
                "cannot use '{t}' as a set element (unhashable type: '{t}')"
            )));
        }
        if !set.contains(&item) {
            set.push(item);
        }
    }
    if let Some((i, bad)) = set.iter().enumerate().find(|(_, j)| !j.is_string()) {
        return Err(type_error(format!(
            "sequence item {i}: expected str instance, {} found",
            pyval::py_type_name(&pyval::from_json(bad))
        )));
    }
    if set.len() == 1 && set[0] == Json::String("*".into()) {
        return Ok(true);
    }
    // `encrypt(pwd)`: `Fernet.encrypt(list)`.
    Err(type_error("data must be bytes".to_owned()))
}

/// `_save_passwords()` of one document (U4, M3-D17): empty Password -> `remove_encrypted_password`; set and not a
/// dummy (all `*`) -> `set_encrypted_password` (`INSERT ... ON DUPLICATE KEY UPDATE password=VALUES(password)`,
/// random Fernet token, DEV-2), then the field is replaced by `"*" * len(pwd)`.
///
/// `write_auth` false (foreign child row, K2/DEV-25, see [`foreign_child_rows`]): `__Auth` is neither written nor
/// deleted, but the `TypeError`/encryption key errors and the asterisks in memory stay the same as upstream so that the
/// response is identical.
async fn save_passwords_doc(
    ctx: &mut Ctx,
    doc: &mut Document,
    meta: &DocMeta,
    write_auth: bool,
    ignore: &IgnoreSavePasswords,
) -> FrappeResult<()> {
    // `if self.flags.ignore_save_passwords is True: return` (M5 S8, `document.py:_save_passwords` 3479-3484).
    if *ignore == IgnoreSavePasswords::All {
        return Ok(());
    }
    for df in meta.fields.iter().filter(|f| f.fieldtype() == "Password") {
        let Some(fieldname) = df.fieldname() else {
            continue;
        };
        // `if self.flags.ignore_save_passwords and df.fieldname in self.flags.ignore_save_passwords: continue`
        // (`User.__setup__`: `["new_password"]`, because the controller hashes `new_password` through
        // `update_password`).
        if let IgnoreSavePasswords::Fields(skip) = ignore
            && skip.iter().any(|f| f == fieldname)
        {
            continue;
        }
        let value = doc.get(fieldname).cloned().unwrap_or(Value::Null);
        let name = doc.get("name").cloned().unwrap_or(Value::Null);
        if !pyval::truthy(&value) {
            if !write_auth {
                continue;
            }
            // `remove_encrypted_password` = `frappe.db.delete("__Auth", {...})`. DEV-46: a numeric name on a DocType
            // with a text `name` is bound as text (upstream binds the number, MariaDB compares numerically).
            karat_db::execute(
                &mut ctx.db,
                "delete from `__Auth` where `doctype` = ? and `name` = ? and `fieldname` = ?",
                &[
                    Value::from(doc.doctype.as_str()),
                    crate::naming::auth_name(meta, &name),
                    Value::from(fieldname),
                ],
            )
            .await?;
            continue;
        }
        let Some(pwd) = pyval::as_str(&value) else {
            // Not a `str`: a dummy (`set(pwd) == {"*"}`) is skipped, otherwise TypeError.
            non_str_password(&value)?;
            continue;
        };
        if pwd.chars().all(|c| c == '*') {
            // `is_dummy_password`: `"".join(set(pwd)) == "*"`.
            continue;
        }
        let token = encrypt(ctx, pwd).await?;
        if !write_auth {
            let stars = "*".repeat(pyval::py_len(pwd));
            doc.set(fieldname, Value::Str(stars));
            continue;
        }
        let res = karat_db::execute(
            &mut ctx.db,
            "insert into `__Auth` (`doctype`, `name`, `fieldname`, `password`, `encrypted`) \
             values (?, ?, ?, ?, 1) on duplicate key update `password` = values(`password`)",
            &[
                Value::from(doc.doctype.as_str()),
                name,
                Value::from(fieldname),
                Value::Str(token),
            ],
        )
        .await;
        if let Err(e) = res {
            if server_errno(&e) == Some(1406) {
                // `frappe.throw(_("Most probably your password is too long."), exc=e)`: a DataError instance
                // whose `args` are replaced by the message.
                return Err(ctx.throw_with(
                    MsgPrint::new("Most probably your password is too long.")
                        .raise(ExcType::MySqlDataError)
                        .indicator("red"),
                ));
            }
            return Err(e.into());
        }
        let stars = "*".repeat(pyval::py_len(pwd));
        doc.set(fieldname, Value::Str(stars));
    }
    Ok(())
}

/// `utils/password.py:encrypt(pwd)`: `Fernet(get_encryption_key())`, `int(time.time())`. A failure to read or
/// write the key is answered the same way as a malformed key (`except Exception`).
async fn encrypt(ctx: &mut Ctx, pwd: &str) -> FrappeResult<String> {
    let key = match karat_auth::crypto::get_encryption_key(ctx).await {
        Ok(key) => key,
        Err(e) => {
            tracing::error!(error = %e, "cannot read or create the site encryption_key");
            String::new()
        }
    };
    let ts = u64::try_from(ctx.clock.now_utc().unix_timestamp()).unwrap_or_default();
    match karat_auth::crypto::fernet_encrypt(pwd.as_bytes(), &key, ts) {
        Ok(token) => Ok(token),
        Err(karat_auth::crypto::EncryptError::BadKey) => Err(ctx.throw(
            ExcType::ValidationError,
            "Encryption key is in invalid format!",
        )),
        Err(e) => Err(FrappeError::internal(e)),
    }
}

/// `_save_passwords()` of the parent.
pub async fn save_passwords(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let meta = st.metas.parent.clone();
    let ignore = st.flags.ignore_save_passwords.clone();
    save_passwords_doc(ctx, &mut st.doc, &meta, true, &ignore).await
}

/// `name` of a child row as a bind value for [`foreign_child_rows`]: text or int (bound as is, the same as the
/// `__Auth` `DELETE`/`INSERT`); an empty name or any other shape is not checked.
fn guard_name(row: &Document) -> Option<Value> {
    let name = row.get("name")?;
    if !pyval::truthy(name) {
        return None;
    }
    if let Some(s) = pyval::as_str(name) {
        return Some(Value::from(s));
    }
    match name {
        Value::Int(i) => Some(Value::Int(*i)),
        Value::Json(Json::Number(n)) => n.as_i64().map(Value::Int),
        _ => None,
    }
}

/// K2 (U5, DEV-25): child rows `(fieldname, position)` whose `name` in the DB already belongs to another parent or
/// another Table field. `_save_passwords` of such a row (`model/document.py:_save_passwords` 3475–3496, called for
/// children in `_validate` :1095) does not touch `__Auth`: upstream writes/deletes the `__Auth` of the foreign row (an
/// `update_child_table` bug that is not replicated, DEV-25), including `__islocal` rows whose client-sent `name`
/// collides.
///
/// Only non-computed Table fields whose child meta has a Password field; without one there is no query. One query per
/// field:
/// `SELECT FIELD(name, <names..>) FROM tab<child> WHERE name IN (<names..>) AND NOT (parent=? AND parenttype=? AND
/// parentfield=?)`. `FIELD` maps a DB row back to the name of the document row with the column's collation (names that
/// differ in letter case and that MariaDB treats as equal are foreign too). When something is found, the query is
/// repeated without the names already mapped until nothing new is found (two document rows that both collide with one
/// foreign row); a `FIELD` result of 0 (not mapped) makes all remaining names count as foreign (the safe direction).
/// Runs in the request transaction after `set_new_name`/`set_name_in_children` (not a cache read, M3-D5).
async fn foreign_child_rows(
    ctx: &mut Ctx,
    st: &DocState,
) -> FrappeResult<std::collections::HashSet<(String, usize)>> {
    let mut out = std::collections::HashSet::new();
    let parent_name = pyval::cstr(st.doc.get("name").unwrap_or(&Value::Null));
    for df in st.meta().table_fields(false) {
        let (Some(fieldname), Some(child_dt)) =
            (df.fieldname(), df.options().filter(|o| !o.is_empty()))
        else {
            continue;
        };
        let Some(rows) = st.doc.children.get(fieldname) else {
            continue;
        };
        let child_meta = st.metas.meta_of(child_dt)?;
        if rows.is_empty()
            || !child_meta
                .fields
                .iter()
                .any(|f| f.fieldtype() == "Password")
        {
            continue;
        }
        let mut pending: Vec<(usize, Value)> = rows
            .iter()
            .enumerate()
            .filter_map(|(i, r)| guard_name(r).map(|n| (i, n)))
            .collect();
        while !pending.is_empty() {
            let marks = vec!["?"; pending.len()].join(", ");
            let sql = format!(
                "SELECT FIELD(`name`, {marks}) AS `pos` FROM {} WHERE `name` IN ({marks}) \
                 AND NOT (`parent` = ? AND `parenttype` = ? AND `parentfield` = ?)",
                karat_db::quote_ident(&karat_db::table_name(child_dt))
            );
            let mut params: Vec<Value> = pending.iter().map(|(_, n)| n.clone()).collect();
            params.extend(pending.iter().map(|(_, n)| n.clone()));
            params.extend([
                Value::from(parent_name.as_str()),
                Value::from(st.doc.doctype.as_str()),
                Value::from(fieldname),
            ]);
            let found = karat_db::sql(&mut ctx.db, &sql, &params).await?;
            if found.is_empty() {
                break;
            }
            let mut hit = std::collections::BTreeSet::new();
            let mut unmapped = false;
            for r in &found {
                match r.get("pos") {
                    Some(Value::Int(p)) if *p >= 1 => {
                        hit.insert(usize::try_from(*p - 1).unwrap_or(usize::MAX));
                    }
                    _ => unmapped = true,
                }
            }
            if unmapped {
                hit.extend(0..pending.len());
            }
            for pos in hit.into_iter().rev() {
                if pos < pending.len() {
                    let (row, _) = pending.remove(pos);
                    out.insert((fieldname.to_owned(), row));
                }
            }
        }
    }
    Ok(out)
}

/// The column types of `frappe.db.type_map[fieldtype]` (MariaDB) that matter for `_validate_length`.
fn column_type(fieldtype: &str) -> Option<(&'static str, i64)> {
    match fieldtype {
        "Data" | "Link" | "Dynamic Link" | "Select" | "Read Only" | "Color" | "Icon" | "Phone"
        | "Autocomplete" => Some(("varchar", 140)),
        "Int" => Some(("int", 11)),
        "Long Int" => Some(("bigint", 20)),
        _ => None,
    }
}

/// `abs(cint(value)) > max` with Python's unbounded `int`. A float of 2^63 or more cannot be told apart from a
/// JSON integer literal that was parsed as a float (D-4, S-DOC-20).
fn int_abs_exceeds(value: &Value, max: i64) -> FrappeResult<bool> {
    let max = max.unsigned_abs();
    Ok(match value {
        Value::Int(i) => i.unsigned_abs() > max,
        Value::Json(Json::Number(n)) if n.as_i64().is_some() || n.as_u64().is_some() => {
            n.as_i64().map_or_else(
                || n.as_u64().is_some_and(|u| u > max),
                |i| i.unsigned_abs() > max,
            )
        }
        Value::Float(f) if f.is_finite() && f.trunc().abs() >= 9_223_372_036_854_775_808.0 => {
            // STUB S-DOC-20: a number outside i64 (int or float literal cannot be told apart).
            return Err(FrappeError::not_implemented(
                "Int/Long Int value outside i64",
            ));
        }
        Value::Str(s) | Value::Json(Json::String(s)) => match cint_str_big(s) {
            PyInt::Small(i) => i.unsigned_abs() > max,
            // Outside i64: |n| >= 2^63 > any limit.
            PyInt::Big(_) => true,
        },
        other => num::cint(other).unsigned_abs() > max,
    })
}

/// `_validate_length()` of one document (after sanitising): varchar `len(cstr(value)) > (df.length or 140)`, int
/// `abs(cint(value)) > max`.
fn validate_length_doc(ctx: &mut Ctx, doc: &Document, meta: &DocMeta) -> FrappeResult<()> {
    if meta.issingle() {
        return Ok(());
    }
    let values = get_valid_dict(
        doc,
        meta,
        ValidDict {
            ignore_virtual: true,
            ..ValidDict::default()
        },
    )?;
    for (fieldname, value) in &values {
        let Some(df) = meta.get_field(fieldname) else {
            continue;
        };
        if df.fieldtype() == "Check" {
            continue;
        }
        let Some((column, default_len)) = column_type(df.fieldtype()) else {
            continue;
        };
        let max = if column == "varchar" {
            let n = df.get_int("length");
            let max = if n != 0 { n } else { default_len };
            (pyval::py_len(&py_cstr(value)) as i64 > max).then_some(max)
        } else {
            let column = if df.get_int("length") > 11 {
                "bigint"
            } else {
                column
            };
            let max = match column {
                "bigint" => i64::MAX,
                _ => i64::from(i32::MAX),
            };
            int_abs_exceeds(value, max)?.then_some(max)
        };
        if let Some(max) = max {
            let reference = if is_child_row(doc) {
                format!("{}, Row {}", doc.doctype, idx_str(doc))
            } else {
                format!(
                    "{} {}",
                    doc.doctype,
                    py_str(doc.get("name").unwrap_or(&Value::Null))
                )
            };
            let label = df_label(df);
            return Err(ctx.throw_with(
                MsgPrint::new(format!(
                    "{reference}: '{}' ({}) will get truncated, as max characters allowed is {max}",
                    bold(label),
                    py_str(value)
                ))
                .raise(ExcType::CharacterLengthExceededError)
                .title("Value too big"),
            ));
        }
    }
    Ok(())
}

/// `_validate_length()` of the parent.
pub fn validate_length(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    validate_length_doc(ctx, &st.doc, st.meta())
}

/// Result of `get_datetime(value)` for comparison: naive, or zoned (never equal to a naive one).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PyDatetime {
    Naive(PrimitiveDateTime),
    Aware(PrimitiveDateTime, i32),
}

/// `get_datetime(value)` (`utils/data.py`) for a truthy value with the process clock ([`ParseEnv::process`]; callers
/// without a `Ctx`). See [`get_datetime_env`].
pub fn get_datetime(value: &Value) -> FrappeResult<Option<PyDatetime>> {
    get_datetime_env(value, &ParseEnv::process())
}

/// `get_datetime(value)` (`utils/data.py`) for a truthy value (the caller checks `if value`, so the branch
/// `None -> now_datetime()` is not reachable): datetime/date from the DB, list -> `datetime.datetime(list)`
/// (`TypeError`), another value that is not a str (int, float, bool, dict) -> `is_invalid_date_string` -> None (DOC-6),
/// text through `datetime.fromisoformat` and then `dateutil.parser.parse` ([`data::get_datetime`]; the `ParserError`
/// 500 escapes). A zone offset beyond 24 hours (dateutil's `tzoffset`) becomes the `ValueError` of `utcoffset`, like
/// its first use upstream (comparison, `str`, `astimezone`). A timedelta (upstream: returned as is) is not represented
/// by [`PyDatetime`]: the only caller that can receive one, `cast_fieldtype` Datetime, handles it itself;
/// `has_value_changed` treats an error as changed (upstream `datetime != timedelta`).
pub fn get_datetime_env(value: &Value, env: &ParseEnv) -> FrappeResult<Option<PyDatetime>> {
    if let Value::Time(_) = value {
        return Err(FrappeError::internal(
            "PyDatetime does not represent get_datetime(timedelta)",
        ));
    }
    match get_datetime_parsed(value, env)? {
        None => Ok(None),
        Some(p) => py_datetime(&p).map(Some),
    }
}

/// [`Parsed`] -> [`PyDatetime`] (offset in seconds).
fn py_datetime(p: &Parsed) -> FrappeResult<PyDatetime> {
    match p.utcoffset()? {
        None => Ok(PyDatetime::Naive(p.naive)),
        Some(us) if us % 1_000_000 == 0 => Ok(PyDatetime::Aware(
            p.naive,
            karat_core::dateutil::iso::offset_floor_seconds(us),
        )),
        // STUB S-DOC-22: a zone offset with fractional seconds (`datetime.fromisoformat`, e.g. `+05:30:15.5`) is not
        // represented by `PyDatetime` (offset in seconds), which `lifecycle.rs`/`scheduled_job_type.rs` use.
        Some(_) => Err(FrappeError::not_implemented(format!(
            "get_datetime with a fractional-second offset {}",
            p.py_str()?
        ))),
    }
}

/// `get_datetime(value)` as [`Parsed`] for values other than a timedelta.
fn get_datetime_parsed(value: &Value, env: &ParseEnv) -> FrappeResult<Option<Parsed>> {
    let naive = |naive| {
        Some(Parsed {
            naive,
            tz: TzInfo::Naive,
        })
    };
    Ok(match value {
        Value::Datetime(dt) => naive(*dt),
        Value::Date(d) => naive(d.midnight()),
        Value::Json(Json::Array(_)) => {
            return Err(FrappeError::new(
                ExcType::TypeError,
                "'list' object cannot be interpreted as an integer",
            ));
        }
        other => match pyval::as_str(other) {
            None => None,
            Some(s) => data::get_datetime(s, env)?,
        },
    })
}

/// `datetime.datetime.fromisoformat(s)` ([`karat_core::dateutil::iso::datetime_fromisoformat_us`], port of CPython
/// 3.14; review findings L1b-32, L1b-41, L1b-42). None = `ValueError` (upstream then uses `dateutil`).
pub fn parse_iso_datetime(s: &str) -> Option<PyDatetime> {
    let (naive, off) = karat_core::dateutil::iso::datetime_fromisoformat_us(s)?;
    py_datetime(&Parsed {
        naive,
        tz: off.map_or(TzInfo::Naive, TzInfo::Fixed),
    })
    .ok()
}

/// Python `a == b` for `as_dict` values: numbers (int/float/bool) are compared numerically, list/dict
/// recursively, other types must be equal.
fn py_eq_deep(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Json(x), Value::Json(y)) => json_py_eq(x, y),
        (Value::Json(x), other) | (other, Value::Json(x))
            if matches!(x, Json::Number(_) | Json::Bool(_)) =>
        {
            pyval::py_eq(&pyval::from_json(x), other)
        }
        _ => pyval::py_eq(a, b),
    }
}

fn json_py_eq(a: &Json, b: &Json) -> bool {
    match (a, b) {
        (Json::Array(x), Json::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(p, q)| json_py_eq(p, q))
        }
        (Json::Object(x), Json::Object(y)) => {
            x.len() == y.len()
                && x.iter()
                    .all(|(k, v)| y.get(k).is_some_and(|w| json_py_eq(v, w)))
        }
        (Json::Number(_) | Json::Bool(_), Json::Number(_) | Json::Bool(_)) => {
            pyval::py_eq(&pyval::from_json(a), &pyval::from_json(b))
        }
        _ => a == b,
    }
}

/// `row.as_dict(convert_dates_to_str=True)` without `modified`, `modified_by`, `creation` (`is_child_table_same`).
fn child_compare_dict(
    row: &Document,
    meta: &DocMeta,
) -> FrappeResult<indexmap::IndexMap<String, Value>> {
    let mut d = get_valid_dict(
        row,
        meta,
        ValidDict {
            convert_dates_to_str: true,
            ..ValidDict::default()
        },
    )?;
    d.insert("doctype".to_owned(), Value::from(row.doctype.as_str()));
    for key in crate::serialize::PRIVATE_PROPERTIES {
        if let Some(v) = row.get(key)
            && pyval::truthy(v)
        {
            d.insert(key.to_owned(), v.clone());
        }
    }
    for key in ["modified", "modified_by", "creation"] {
        d.shift_remove(key);
    }
    Ok(d)
}

/// `is_child_table_same(fieldname)`: the number of rows is equal and each pair of rows
/// `as_dict(convert_dates_to_str=True)` is equal except for `modified`, `modified_by`, `creation`.
fn is_child_table_same(st: &DocState, before: &Document, fieldname: &str) -> FrappeResult<bool> {
    let empty: Vec<Document> = Vec::new();
    let value = st.doc.children.get(fieldname).unwrap_or(&empty);
    let original = before.children.get(fieldname).unwrap_or(&empty);
    if value.len() != original.len() {
        return Ok(false);
    }
    for (new_row, old_row) in value.iter().zip(original) {
        let new_child = child_compare_dict(new_row, st.metas.meta_of(&new_row.doctype)?)?;
        let original_child = child_compare_dict(old_row, st.metas.meta_of(&old_row.doctype)?)?;
        let same = new_child.len() == original_child.len()
            && original_child
                .iter()
                .all(|(k, v)| new_child.get(k).is_some_and(|w| py_eq_deep(v, w)));
        if !same {
            return Ok(false);
        }
    }
    Ok(true)
}

/// `validate_set_only_once()`: `set_only_once` fields + `creation` (Datetime) and `owner` (Data); Table through
/// [`is_child_table_same`].
pub fn validate_set_only_once(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    let Some(before) = &st.doc_before_save else {
        return Ok(());
    };
    let meta = st.meta();
    let mut fields: Vec<(String, String)> = meta
        .fields
        .iter()
        .filter(|f| f.get_int("set_only_once") == 1)
        .filter_map(|f| {
            f.fieldname()
                .map(|n| (n.to_owned(), f.fieldtype().to_owned()))
        })
        .collect();
    for (fieldname, fieldtype) in [("creation", "Datetime"), ("owner", "Data")] {
        if !fields.iter().any(|(f, _)| f == fieldname) {
            fields.push((fieldname.to_owned(), fieldtype.to_owned()));
        }
    }
    for (fieldname, fieldtype) in fields {
        let fail = if is_table_fieldtype(&fieldtype) {
            !is_child_table_same(st, before, &fieldname)?
        } else {
            let value = st.doc.get(&fieldname).cloned().unwrap_or(Value::Null);
            let original = before.get(&fieldname).cloned().unwrap_or(Value::Null);
            if fieldtype == "Datetime" && pyval::truthy(&value) && pyval::truthy(&original) {
                get_datetime(&value)? != get_datetime(&original)?
            } else if matches!(fieldtype.as_str(), "Date" | "Datetime" | "Time") {
                py_str(&value) != py_str(&original)
            } else {
                !py_eq_deep(&value, &original)
            }
        };
        if fail {
            return Err(ctx.throw(
                ExcType::CannotChangeConstantError,
                format!(
                    "Value cannot be changed for {}",
                    bold(&get_label(meta, &fieldname))
                ),
            ));
        }
    }
    Ok(())
}

/// Fieldtypes that `get_diff` skips and that have no value.
pub fn is_no_value(fieldtype: &str) -> bool {
    NO_VALUE_FIELDS.contains(&fieldtype)
}

/// Data steps of one child row (`_validate` 1086–1096): data fields, selects, non-negative, rating, code,
/// autoname, Text Editor images, sanitising (the parent's `action`), Password, length.
async fn validate_child_row(
    ctx: &mut Ctx,
    st: &mut DocState,
    fieldname: &str,
    i: usize,
    write_auth: bool,
) -> FrappeResult<()> {
    let action = st.action;
    let Some(doctype) = st
        .doc
        .children
        .get(fieldname)
        .and_then(|rows| rows.get(i))
        .map(|r| r.doctype.clone())
    else {
        return Ok(());
    };
    let meta = st.metas.meta_of(&doctype)?.clone();
    let email_frames = st.email_frames;
    let Some(row) = st
        .doc
        .children
        .get_mut(fieldname)
        .and_then(|rows| rows.get_mut(i))
    else {
        return Ok(());
    };
    validate_data_fields_doc(row, &meta, email_frames)?;
    if !ctx.flags.in_import {
        validate_selects_doc(ctx, row, &meta)?;
    }
    validate_non_negative_doc(ctx, row, &meta)?;
    fix_rating_value_doc(row, &meta);
    validate_code_fields_doc(row, &meta)?;
    sync_autoname_field_doc(ctx, row, &meta)?;
    extract_images_from_text_editor_doc(ctx, row, &meta).await?;
    if ctx.flags.in_install.is_none() {
        sanitize_content_doc(row, &meta, action)?;
    }
    // A child row uses its own `flags` (`d._save_passwords()`), not those of the parent: Karat has no flags per
    // row, so no field is skipped (the upstream default).
    save_passwords_doc(ctx, row, &meta, write_auth, &IgnoreSavePasswords::No).await?;
    if ctx.flags.in_install.is_some() {
        return Ok(());
    }
    validate_length_doc(ctx, row, &meta)
}

/// `Document._validate()` (`model/document.py` 1072–1102): the parent, then every child row (`get_all_children`), then
/// `optional_fields` = None for a new document or `validate_set_only_once` (docs/m3/interfaces.md section 9).
/// `_validate_selects` (3225) is skipped with `in_import`; `_validate_length` (3325) and `_sanitize_content` (3438)
/// with `in_install`.
pub async fn run_validate(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let meta = st.metas.parent.clone();
    // `shadow::reach` before every step that can fail: a client key that shadows a method is answered with TypeError at
    // the position of the upstream call (DOC-9).
    shadow::reach(st, "_get_missing_mandatory_fields")?;
    validate_mandatory(ctx, st)?;
    shadow::reach(st, "_validate_data_fields")?;
    validate_data_fields_doc(&st.doc, &meta, st.email_frames)?;
    shadow::reach(st, "_validate_selects")?;
    if !ctx.flags.in_import {
        validate_selects_doc(ctx, &mut st.doc, &meta)?;
    }
    shadow::reach(st, "_validate_non_negative")?;
    validate_non_negative_doc(ctx, &st.doc, &meta)?;
    shadow::reach(st, "_fix_rating_value")?;
    fix_rating_value_doc(&mut st.doc, &meta);
    shadow::reach(st, "_validate_code_fields")?;
    validate_code_fields_doc(&st.doc, &meta)?;
    shadow::reach(st, "_sync_autoname_field")?;
    sync_autoname_field_doc(ctx, &mut st.doc, &meta)?;
    shadow::reach(st, "_extract_images_from_text_editor")?;
    extract_images_from_text_editor_doc(ctx, &mut st.doc, &meta).await?;
    shadow::reach(st, "_sanitize_content")?;
    if ctx.flags.in_install.is_none() {
        shadow::reach(st, "get_valid_dict")?;
        sanitize_content_doc(&mut st.doc, &meta, st.action)?;
    }
    shadow::reach(st, "_save_passwords")?;
    let ignore = st.flags.ignore_save_passwords.clone();
    save_passwords_doc(ctx, &mut st.doc, &meta, true, &ignore).await?;
    shadow::reach(st, "validate_workflow")?;
    crate::workflow::transition::validate_workflow(ctx, st).await?;
    shadow::reach(st, "_validate_length")?;
    if ctx.flags.in_install.is_none() {
        validate_length_doc(ctx, &st.doc, &meta)?;
    }
    let foreign = foreign_child_rows(ctx, st).await?;
    for (fieldname, i) in child_rows(st) {
        let write_auth = !foreign.contains(&(fieldname.clone(), i));
        validate_child_row(ctx, st, &fieldname, i, write_auth).await?;
    }
    if st.is_new() {
        for f in karat_core::model::OPTIONAL_FIELDS {
            st.doc.set(f, Value::Null);
        }
    } else {
        shadow::reach(st, "validate_set_only_once")?;
        validate_set_only_once(ctx, st)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fromisoformat() {
        use time::macros::datetime;
        assert_eq!(
            parse_iso_datetime("2026-12-07 10:59:03.005858"),
            Some(PyDatetime::Naive(datetime!(2026-12-07 10:59:03.005858)))
        );
        assert_eq!(
            parse_iso_datetime("2026-12-07T10:51:00.85593"),
            Some(PyDatetime::Naive(datetime!(2026-12-07 10:51:00.85593)))
        );
        assert_eq!(
            parse_iso_datetime("2026-12-07"),
            Some(PyDatetime::Naive(datetime!(2026-12-07 00:00)))
        );
        assert_eq!(
            parse_iso_datetime("2026-12-07T05:05:16.831Z"),
            Some(PyDatetime::Aware(datetime!(2026-12-07 05:05:16.831), 0))
        );
        assert_eq!(parse_iso_datetime("07-12-2026"), None);
    }

    /// DOC-6: `is_invalid_date_string` (not a str -> None) and `datetime.datetime(list)` (TypeError), like
    /// `utils/data.py:get_datetime` on the oracle (savedocs `modified=5` -> TimestampMismatchError,
    /// `creation=true` -> CannotChangeConstantError, `modified=[1]` -> TypeError).
    #[test]
    fn get_datetime_non_text_values() {
        use serde_json::json;
        for v in [
            Value::Int(5),
            Value::Float(1.5),
            Value::Json(json!(true)),
            Value::Json(json!({"a": 1})),
            Value::Json(json!(18446744073709551615u64)),
        ] {
            assert_eq!(get_datetime(&v).unwrap(), None, "{v:?}");
        }
        let e = get_datetime(&Value::Json(json!([1]))).unwrap_err();
        assert_eq!(e.exc, ExcType::TypeError);
        assert_eq!(
            e.exception_line(),
            "TypeError: 'list' object cannot be interpreted as an integer"
        );
        assert_eq!(get_datetime(&Value::from("")).unwrap(), None);
    }

    /// L1b-21/L1d-01: `cast_fieldtype("Datetime", v)` = `get_datetime(v)`: only None becomes the current time;
    /// `""`, `0`, `False`, dict -> None (oracle: `cast_fieldtype('Datetime', '')` and `(..., 0)` -> None).
    #[test]
    fn cast_datetime_falsy_not_none() {
        use serde_json::json;
        use time::macros::datetime;
        let env = ParseEnv::at(datetime!(2026-12-07 00:00 UTC));
        let cast_datetime = |v: &Value| cast_datetime_env(v, &env);
        assert_eq!(cast_datetime(&Value::Null).unwrap(), None);
        assert_eq!(cast_datetime(&Value::Json(json!(null))).unwrap(), None);
        for v in [
            Value::from(""),
            Value::Int(0),
            Value::Json(json!(false)),
            Value::Json(json!(true)),
            Value::Int(5),
            Value::Json(json!({"a": 1})),
            Value::from("0001-01-01 00:00:00"),
        ] {
            assert_eq!(cast_datetime(&v).unwrap(), Some(Value::Null), "{v:?}");
        }
        assert_eq!(
            cast_datetime(&Value::from("2026-12-02 09:00:00.000001")).unwrap(),
            Some(Value::Datetime(datetime!(2026-12-02 09:00:00.000001)))
        );
    }

    /// `abs(cint(value)) > max` without i64 saturation.
    #[test]
    fn python_int_limits() {
        use serde_json::json;
        let max = i64::from(i32::MAX);
        assert!(!int_abs_exceeds(&Value::Int(max), max).unwrap());
        assert!(int_abs_exceeds(&Value::Int(-max - 1), max).unwrap());
        assert!(int_abs_exceeds(&Value::Json(json!(18446744073709551615u64)), i64::MAX).unwrap());
        assert!(int_abs_exceeds(&Value::from("99999999999999999999"), i64::MAX).unwrap());
        assert!(int_abs_exceeds(&Value::from("-9223372036854775808"), i64::MAX).unwrap());
        assert!(!int_abs_exceeds(&Value::from("9223372036854775807"), i64::MAX).unwrap());
        assert!(!int_abs_exceeds(&Value::from("abc"), max).unwrap());
        assert_eq!(
            int_abs_exceeds(&Value::Float(1e30), i64::MAX)
                .unwrap_err()
                .exc,
            ExcType::NotImplementedError
        );
    }

    /// `"".join(set(pwd))` and `Fernet.encrypt(list)` for a Password value that is not a `str` (messages verified in
    /// the oracle's interpreter).
    #[test]
    fn password_is_not_str() {
        use serde_json::json;
        let msg = |v: Value| non_str_password(&v).unwrap_err().message;
        assert_eq!(msg(Value::Int(5)), "'int' object is not iterable");
        assert_eq!(msg(Value::Float(1.5)), "'float' object is not iterable");
        assert_eq!(
            msg(Value::Json(json!(true))),
            "'bool' object is not iterable"
        );
        assert_eq!(
            msg(Value::Json(json!([[1]]))),
            "cannot use 'list' as a set element (unhashable type: 'list')"
        );
        assert_eq!(
            msg(Value::Json(json!([1]))),
            "sequence item 0: expected str instance, int found"
        );
        assert_eq!(msg(Value::Json(json!(["a"]))), "data must be bytes");
        assert!(non_str_password(&Value::Json(json!(["*", "*"]))).unwrap());
    }

    /// L1b-03: a NULL label prints as `None` like upstream's `_(df.label)` (oracle: `frappe._(None)` -> None;
    /// `Success Action._validate_length` -> `'<strong>None</strong>'`), an empty label stays empty.
    #[test]
    fn null_label_becomes_none() {
        let mut v = indexmap::IndexMap::new();
        v.insert("fieldname".to_owned(), Value::from("nolabel"));
        v.insert("fieldtype".to_owned(), Value::from("Data"));
        v.insert("reqd".to_owned(), Value::Int(1));
        v.insert("parent".to_owned(), Value::from("KT Uji"));
        let no_label = karat_core::MetaRow::new("DocField", v.clone());
        v.insert("label".to_owned(), Value::from(""));
        v.insert("fieldname".to_owned(), Value::from("kosong"));
        let empty_label = karat_core::MetaRow::new("DocField", v);
        assert_eq!(df_label(&no_label), "None");
        assert_eq!(df_label(&empty_label), "");
        let mut m = DocMeta::new("KT Uji");
        m.fields = vec![no_label.clone(), empty_label];
        assert_eq!(get_label(&m, "nolabel"), "None");
        assert_eq!(get_label(&m, "kosong"), "");
        let doc = Document::new("KT Uji");
        let missing = missing_mandatory_fields(&doc, &m);
        assert_eq!(
            missing[0].1, "Error: Value missing for KT Uji: None",
            "{missing:?}"
        );
        let e = crate::serialize::cast_valid(&no_label, Value::Json(serde_json::json!([1])))
            .unwrap_err();
        assert_eq!(e.message, "Value for None cannot be a list");
    }

    /// Test meta for `_sanitize_content`: one field per upstream exception branch.
    fn sanitize_meta() -> DocMeta {
        let df = |fieldname: &str, fieldtype: &str, extra: &[(&str, Value)]| {
            let mut v = indexmap::IndexMap::new();
            v.insert("fieldname".to_owned(), Value::from(fieldname));
            v.insert("fieldtype".to_owned(), Value::from(fieldtype));
            v.insert("label".to_owned(), Value::from(fieldname));
            for (k, val) in extra {
                v.insert((*k).to_owned(), val.clone());
            }
            karat_core::MetaRow::new("DocField", v)
        };
        let mut m = DocMeta::new("KT Uji");
        m.fields = vec![
            df("title", "Data", &[]),
            df("email", "Data", &[("options", Value::from("Email"))]),
            df(
                "email_text",
                "Small Text",
                &[("options", Value::from("Email"))],
            ),
            df("raw", "Small Text", &[("ignore_xss_filter", Value::Int(1))]),
            df("att", "Attach", &[]),
            df("img", "Attach Image", &[]),
            df("bar", "Barcode", &[]),
            df("code", "Code", &[]),
            df("js", "JSON", &[]),
            df(
                "remarks",
                "Small Text",
                &[("allow_on_submit", Value::Int(1))],
            ),
            df("body", "Text Editor", &[]),
            df("qty", "Int", &[]),
        ];
        m
    }

    const DIRTY: &str = "<script>x</script><b onclick=\"y\">b</b>";
    const CLEAN: &str = "<b>b</b>";

    fn sanitize_doc(extra: &[(&str, Value)]) -> Document {
        let mut d = Document::new("KT Uji");
        for f in [
            "title",
            "email",
            "email_text",
            "raw",
            "att",
            "img",
            "bar",
            "code",
            "js",
            "remarks",
            "body",
        ] {
            d.set(f, Value::from(DIRTY));
        }
        d.set("owner", Value::from(DIRTY));
        d.set("qty", Value::Int(3));
        for (k, v) in extra {
            d.set(*k, v.clone());
        }
        d
    }

    fn field(d: &Document, f: &str) -> String {
        d.get(f).map(py_str).unwrap_or_default()
    }

    /// `_sanitize_content` of a draft: ordinary fields and standard columns without a DocField are sanitised, the
    /// upstream exceptions (`ignore_xss_filter`, the option Email on Data/Small Text, Attach/Attach
    /// Image/Barcode/Code/JSON) are left alone.
    #[test]
    fn sanitize_draft_exceptions() {
        let meta = sanitize_meta();
        let mut d = sanitize_doc(&[("docstatus", Value::Int(0)), ("__islocal", Value::Int(1))]);
        sanitize_content_doc(&mut d, &meta, None).unwrap();
        for f in ["title", "remarks", "body", "owner"] {
            assert_eq!(field(&d, f), CLEAN, "{f}");
        }
        for f in [
            "email",
            "email_text",
            "raw",
            "att",
            "img",
            "bar",
            "code",
            "js",
        ] {
            assert_eq!(field(&d, f), DIRTY, "{f}");
        }
        assert_eq!(d.get("qty"), Some(&Value::Int(3)));
    }

    /// A `<!-- markdown -->` marker without tags is skipped; with tags it is still sanitised. `sanitize_html` returns
    /// valid JSON and text without tags as is.
    #[test]
    fn sanitize_markdown_and_json() {
        let meta = sanitize_meta();
        let mut d = Document::new("KT Uji");
        d.set("title", Value::from("<!-- markdown -->\n**a** > b"));
        d.set(
            "body",
            Value::from("<!-- markdown --><i onclick=\"x\">i</i>"),
        );
        d.set("remarks", Value::from("[\"<script>x</script>\"]"));
        d.set("email_text", Value::from("a@b.co"));
        sanitize_content_doc(&mut d, &meta, None).unwrap();
        assert_eq!(field(&d, "title"), "<!-- markdown -->\n**a** > b");
        assert_eq!(field(&d, "body"), "<!-- markdown --><i>i</i>");
        assert_eq!(field(&d, "remarks"), "[\"<script>x</script>\"]");
        let mut d = Document::new("KT Uji");
        d.set("title", Value::from("1 <2 dan 3> x"));
        sanitize_content_doc(&mut d, &meta, None).unwrap();
        assert_eq!(field(&d, "title"), "1 <2 dan 3> x");
    }

    /// Cancelled document (`docstatus` 2): fields with a DocField are not sanitised; standard columns without a
    /// DocField still are, because upstream's exception conditions are inside `if df and (...)`.
    #[test]
    fn sanitize_cancelled() {
        let meta = sanitize_meta();
        let mut d = sanitize_doc(&[("docstatus", Value::Int(2))]);
        sanitize_content_doc(&mut d, &meta, Some(Action::Cancel)).unwrap();
        for f in ["title", "remarks", "body"] {
            assert_eq!(field(&d, f), DIRTY, "{f}");
        }
        assert_eq!(field(&d, "owner"), CLEAN);
    }

    /// `update_after_submit` on an existing document: only `allow_on_submit` fields are sanitised; standard columns
    /// without a DocField are still sanitised. A new row (`__islocal`) is fully sanitised.
    #[test]
    fn sanitize_update_after_submit() {
        let meta = sanitize_meta();
        let mut d = sanitize_doc(&[("docstatus", Value::Int(1))]);
        sanitize_content_doc(&mut d, &meta, Some(Action::UpdateAfterSubmit)).unwrap();
        assert_eq!(field(&d, "remarks"), CLEAN);
        assert_eq!(field(&d, "owner"), CLEAN);
        for f in ["title", "body", "email", "raw"] {
            assert_eq!(field(&d, f), DIRTY, "{f}");
        }
        let mut d = sanitize_doc(&[("docstatus", Value::Int(1)), ("__islocal", Value::Int(1))]);
        sanitize_content_doc(&mut d, &meta, Some(Action::UpdateAfterSubmit)).unwrap();
        for f in ["title", "remarks", "body"] {
            assert_eq!(field(&d, f), CLEAN, "{f}");
        }
        let mut d = sanitize_doc(&[("docstatus", Value::Int(1))]);
        sanitize_content_doc(&mut d, &meta, Some(Action::Submit)).unwrap();
        assert_eq!(field(&d, "title"), CLEAN);
    }

    /// DB test S15 M4 (K32): an Administrator `Ctx` on a private DB (`KARAT_TEST_SITES`, snapshot v4); None = skipped.
    async fn db_ctx() -> Option<Ctx> {
        let sites = std::env::var("KARAT_TEST_SITES").ok()?;
        let sites = karat_db::Sites::new(std::path::PathBuf::from(sites));
        let site = sites.get("karat.localhost").await.ok()?;
        let ss = karat_db::singles::get_detached(&site, "System Settings")
            .await
            .ok()?;
        let mut ctx = Ctx::new(
            site,
            karat_core::RequestHead::for_test("POST", "/api/method/run_doc_method", &[]),
            std::sync::Arc::new(karat_core::SystemClock),
            ss,
        );
        ctx.set_user("Administrator", Some("System User".into()));
        Some(ctx)
    }

    fn obj(v: Json) -> serde_json::Map<String, Json> {
        match v {
            Json::Object(m) => m,
            _ => panic!("not an object"),
        }
    }

    async fn count(ctx: &mut Ctx, table: &str, title: &str) -> usize {
        karat_db::sql(
            &mut ctx.db,
            &format!("select name from `{table}` where title = ?"),
            &[Value::from(title)],
        )
        .await
        .unwrap()
        .len()
    }

    /// K32 L1b-1 (S15 M4): `frappe/handler.py:run_doc_method` (`docs`) and `frappe/api/v2.py:run_doc_method`
    /// (`document`) with `submit` through Karat's real submit path (`ops::run_method_on` -> `lifecycle::submit` ->
    /// `_validate`): the `RecursionError` threshold of the email parser equals the oracle's (12 Dec 2026: 483/483 and
    /// 484/484), n-1 falls through to `CharacterLengthExceededError`. The call sites of `email_frames` in the
    /// `run_doc_method` handler belong to `karat-desk/src/handler.rs` (request in docs/m4/handoff-s15.md). The
    /// transaction is rolled back.
    #[tokio::test]
    async fn email_recursion_run_doc_method_db() {
        use serde_json::json;
        let Some(mut ctx) = db_ctx().await else {
            eprintln!("KARAT_TEST_SITES is not set, skipped");
            return;
        };
        let base = json!({"doctype": "KT Validate", "title": "e2e-s15-l1b1", "posting_date": "2026-12-01",
            "posting_dt": "2026-12-01 10:00:00", "start_time": "10:00:00"});
        let mut st = DocState::from_dict(&mut ctx, obj(base.clone()))
            .await
            .unwrap();
        crate::lifecycle::insert(&mut ctx, &mut st).await.unwrap();
        let name = st.doc.get("name").map(pyval::cstr).unwrap();
        let modified = st.doc.get("modified").map(pyval::cstr).unwrap();
        let email = |shape: u8, n: usize| {
            if shape == 1 {
                format!("a{}{}@b.co", "(".repeat(n), ")".repeat(n))
            } else {
                format!("{}{}a@b.co", "(".repeat(n), ")".repeat(n))
            }
        };
        for (frames, first) in [
            (validators::EmailFrames::RunDocMethod, 483),
            (validators::EmailFrames::RunDocMethodV2, 484),
        ] {
            for shape in [1u8, 2] {
                for (n, want) in [
                    (first - 1, ExcType::CharacterLengthExceededError),
                    (first, ExcType::RecursionError),
                ] {
                    let mut doc = base.clone();
                    doc["name"] = json!(name);
                    doc["modified"] = json!(modified);
                    doc["docstatus"] = json!(0);
                    doc["email"] = json!(email(shape, n));
                    let mut st = DocState::from_dict(&mut ctx, obj(doc)).await.unwrap();
                    st.email_frames = frames;
                    let err = crate::ops::run_method_on(
                        &mut ctx,
                        &mut st,
                        "submit",
                        serde_json::Map::new(),
                    )
                    .await
                    .err()
                    .unwrap_or_else(|| panic!("{frames:?} shape {shape} n={n} passed"));
                    assert_eq!(err.exc, want, "{frames:?} shape {shape} n={n}");
                }
            }
        }
        ctx.db.rollback_and_chain().await.unwrap();
    }

    /// K32 L1a-4 (S15 M4, item M7: proof of fail-closed): `frappe.client.insert` with a child row that contains a key
    /// named like a `Document` method (`save`) stops at `shadow::reach` (D-4 S-HTTP-21, finding L1a-31) before anything
    /// is written, also on the `ClientInsert` path.
    #[tokio::test]
    async fn client_insert_child_key_method_fail_closed_db() {
        use serde_json::json;
        let Some(mut ctx) = db_ctx().await else {
            eprintln!("KARAT_TEST_SITES is not set, skipped");
            return;
        };
        for key in ["save", "insert", "run_method"] {
            let doc = json!({"doctype": "KT Validate", "title": "e2e-s15-l1a4", "posting_date": "2026-12-01",
                "posting_dt": "2026-12-01 10:00:00", "start_time": "10:00:00",
                "items": [{"item": "a", key: 1}]});
            let err = match DocState::from_dict(&mut ctx, obj(doc)).await {
                Err(e) => e,
                Ok(mut st) => {
                    st.shadow_path = Some(shadow::Path::ClientInsert);
                    st.shadow_tail = shadow::Tail::CopyAsDict;
                    crate::lifecycle::insert(&mut ctx, &mut st)
                        .await
                        .unwrap_err()
                }
            };
            assert_eq!(err.exc, ExcType::NotImplementedError, "{key}");
            assert!(
                err.message.contains("hides a Document method"),
                "{key}: {}",
                err.message
            );
            assert_eq!(
                count(&mut ctx, "tabKT Validate", "e2e-s15-l1a4").await,
                0,
                "{key}"
            );
        }
        ctx.db.rollback_and_chain().await.unwrap();
    }
}
