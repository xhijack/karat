//! Validasi sebelum simpan: port `model/document.py:_validate` dan pembantunya (`_get_missing_mandatory_fields`,
//! `_validate_selects`, `_validate_non_negative`, `_fix_rating_value`, `_validate_length`, `_sanitize_content`,
//! `validate_set_only_once`, `get_invalid_links`) (FR-DOC-6, FR-DOC-7).

use crate::serialize::{ValidDict, get_valid_dict};
use crate::{DocState, num, pyval};
use karat_core::meta::NO_VALUE_FIELDS;
use karat_core::pystr::py_strip;
use karat_core::{Ctx, ExcType, FrappeError, FrappeResult, MsgPrint, Value};
use regex::Regex;
use serde_json::Value as Json;
use std::sync::LazyLock;
use time::PrimitiveDateTime;

/// `_striptags_re = re.compile(r"(<!--.*?-->|<[^>]*>)")`.
static STRIPTAGS: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"(<!--.*?-->|<[^>]*>)").ok());

/// `HTML_TAG_PATTERN = re.compile(r"<[a-zA-Z][^>]*>")` (`utils/html_utils.py:has_html_tags`).
static HTML_TAG: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"<[a-zA-Z][^>]*>").ok());

/// `strip_html(text)`.
pub fn strip_html(text: &str) -> String {
    match STRIPTAGS.as_ref() {
        Some(re) => re.replace_all(text, "").into_owned(),
        None => text.to_owned(),
    }
}

/// `has_html_tags(html)`.
pub fn has_html_tags(text: &str) -> bool {
    HTML_TAG.as_ref().is_some_and(|re| re.is_match(text))
}

/// `frappe.bold(text)`.
pub fn bold(text: &str) -> String {
    format!("<strong>{text}</strong>")
}

/// Label field (`_(df.label)`), atau label bawaan (`DEFAULT_FIELD_LABELS`) untuk kolom standar, atau
/// `"No Label"` (`Meta.get_label`).
pub fn get_label(meta: &karat_core::DocMeta, fieldname: &str) -> String {
    if let Some(df) = meta.get_field(fieldname) {
        return df.get_str("label").unwrap_or_default().to_owned();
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

/// `_validate_mandatory()`: setiap field `reqd` yang kosong -> `msgprint(msg)`, lalu
/// `MandatoryError("[doctype, name]: fieldnames")` tanpa pesan tambahan.
pub fn validate_mandatory(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    if st.flags.ignore_mandatory {
        return Ok(());
    }
    let meta = st.meta();
    let mut missing: Vec<(String, String)> = Vec::new();
    for df in meta.fields.iter().filter(|f| f.get_int("reqd") == 1) {
        let Some(fieldname) = df.fieldname() else {
            continue;
        };
        let fieldtype = df.fieldtype();
        let label = df.get_str("label").unwrap_or_default();
        let value = st.doc.get(fieldname).cloned().unwrap_or(Value::Null);
        let empty_list = matches!(&value, Value::Json(Json::Array(a)) if a.is_empty());
        let text = pyval::cstr(&value);
        // `strip_html(value).strip()`: `str.strip()` Python juga memangkas `\x1c`-`\x1f` (DOC-4).
        let has_text = !py_strip(&strip_html(&text)).is_empty();
        let has_text_or_img = has_text || text.contains("<img");
        let has_content = match fieldtype {
            "Text Editor" => has_text_or_img,
            "Code" if df.options() == Some("HTML") => has_text_or_img,
            "Check" => true,
            _ => has_text,
        };
        if value.is_null() || empty_list || !has_content {
            let msg = if karat_core::meta::is_table_fieldtype(fieldtype) {
                format!("Error: Data missing in table {label}")
            } else if st.doc.get("parentfield").is_some_and(pyval::truthy) {
                format!(
                    "Error: {} Row #{}: Value missing for: {label}",
                    bold(&st.doc.doctype),
                    pyval::cstr(st.doc.get("idx").unwrap_or(&Value::Null))
                )
            } else {
                format!("Error: Value missing for {}: {label}", meta.name)
            };
            missing.push((fieldname.to_owned(), msg));
        }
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
            pyval::cstr(st.doc.get("name").unwrap_or(&Value::Null)),
            fields.join(", ")
        ),
    ))
}

/// `_validate_data_fields()`: opsi Email/Name/Phone/URL/IBAN dan fieldtype Phone belum di-port (D-4 bila terisi).
pub fn validate_data_fields(st: &DocState) -> FrappeResult<()> {
    for df in &st.meta().fields {
        let Some(fieldname) = df.fieldname() else {
            continue;
        };
        let value = st.doc.get(fieldname).cloned().unwrap_or(Value::Null);
        let checked = match df.fieldtype() {
            "Phone" => true,
            "Data" => {
                matches!(
                    df.options(),
                    Some("Email" | "Name" | "Phone" | "URL" | "IBAN")
                ) && df
                    .get_str("oldfieldtype")
                    .is_none_or(|o| o.is_empty() || o == "Data")
            }
            _ => false,
        };
        if checked && pyval::truthy(&value) {
            // STUB S-DOC-04: validate_email_address, validate_name, validate_phone_number, validate_url,
            // validate_iban.
            return Err(FrappeError::not_implemented(format!(
                "validasi {} {fieldname}",
                df.options().unwrap_or(df.fieldtype())
            )));
        }
    }
    Ok(())
}

/// `_validate_selects()`: nilai truthy di-`strip()` lalu harus ada di opsi.
pub fn validate_selects(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    let meta = st.metas.parent.clone();
    for df in meta.fields.iter().filter(|f| f.fieldtype() == "Select") {
        let (Some(fieldname), Some(options)) = (df.fieldname(), df.options()) else {
            continue;
        };
        if matches!(options, "[Select]" | "Loading...") || fieldname == "naming_series" {
            continue;
        }
        let value = st.doc.get(fieldname).cloned().unwrap_or(Value::Null);
        if !pyval::truthy(&value) || options.is_empty() {
            continue;
        }
        let opts: Vec<&str> = options.split('\n').collect();
        if opts.iter().all(|o| o.is_empty()) {
            continue;
        }
        let stripped = py_strip(&pyval::cstr(&value)).to_owned();
        st.doc.set(fieldname, Value::Str(stripped.clone()));
        if !opts.contains(&stripped.as_str()) {
            let prefix = if st.doc.get("parentfield").is_some_and(pyval::truthy) {
                format!(
                    "Row #{}:",
                    pyval::cstr(st.doc.get("idx").unwrap_or(&Value::Null))
                )
            } else {
                String::new()
            };
            let label = get_label(&meta, fieldname);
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

/// `_validate_non_negative()`.
pub fn validate_non_negative(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    let meta = st.meta();
    for df in &meta.fields {
        if df.get_int("non_negative") != 1
            || !matches!(df.fieldtype(), "Int" | "Float" | "Currency" | "Percent")
        {
            continue;
        }
        let Some(fieldname) = df.fieldname() else {
            continue;
        };
        if num::flt(st.doc.get(fieldname).unwrap_or(&Value::Null)) < 0.0 {
            let label = df.get_str("label").unwrap_or_default();
            let msg = if st.doc.get("parentfield").is_some_and(pyval::truthy) {
                format!(
                    "{} Row #{}: Value cannot be negative for {}",
                    bold(&st.doc.doctype),
                    pyval::cstr(st.doc.get("idx").unwrap_or(&Value::Null)),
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

/// `_fix_rating_value()`: Rating di-`flt` lalu dijepit ke 0..1.
pub fn fix_rating_value(st: &mut DocState) {
    let meta = st.metas.parent.clone();
    for df in meta.fields.iter().filter(|f| f.fieldtype() == "Rating") {
        let Some(fieldname) = df.fieldname() else {
            continue;
        };
        let f = num::flt(&st.doc.get(fieldname).cloned().unwrap_or(Value::Null));
        // `max(0, min(value, 1))`: hasil int 0/1 bila batasnya yang menang (termasuk 0.0 dan NaN, karena
        // `max` mengembalikan argumen pertama bila tidak ada yang lebih besar).
        let clamped = if f > 1.0 {
            Value::Int(1)
        } else if f > 0.0 {
            Value::Float(f)
        } else {
            Value::Int(0)
        };
        st.doc.set(fieldname, clamped);
    }
}

/// `_validate_code_fields()`: Code berbahasa Python belum didukung (D-4 bila terisi).
pub fn validate_code_fields(st: &DocState) -> FrappeResult<()> {
    for df in st.meta().fields.iter().filter(|f| f.fieldtype() == "Code") {
        let Some(fieldname) = df.fieldname() else {
            continue;
        };
        if matches!(df.options(), Some("Python" | "PythonExpression"))
            && st.doc.get(fieldname).is_some_and(pyval::truthy)
        {
            // STUB S-DOC-04: `validate_python_code`.
            return Err(FrappeError::not_implemented(format!(
                "validasi kode Python {fieldname}"
            )));
        }
    }
    Ok(())
}

/// `_sanitize_content()` dengan keputusan D-8: nilai yang akan diteruskan upstream ke `sanitize_html` (string berisi
/// `<`/`>`, bukan JSON valid, punya tag HTML, field tidak dikecualikan) dijawab D-4 sampai port ammonia (M3).
pub fn sanitize_content(st: &DocState) -> FrappeResult<()> {
    let meta = st.meta();
    let cancelled = num::cint(st.doc.get("docstatus").unwrap_or(&Value::Null)) == 2;
    let values = get_valid_dict(
        &st.doc,
        meta,
        ValidDict {
            ignore_virtual: true,
            ..ValidDict::default()
        },
    )?;
    for (fieldname, value) in &values {
        let Some(text) = pyval::as_str(value) else {
            continue;
        };
        if text.is_empty() || (!text.contains('<') && !text.contains('>')) {
            continue;
        }
        if text.contains("<!-- markdown -->") && !has_html_tags(text) {
            continue;
        }
        if let Some(df) = meta.get_field(fieldname) {
            let ft = df.fieldtype();
            let skip = df.truthy("ignore_xss_filter")
                || (matches!(ft, "Data" | "Small Text" | "Text") && df.options() == Some("Email"))
                || matches!(ft, "Attach" | "Attach Image" | "Barcode" | "Code" | "JSON")
                || cancelled
                || (st.action == Some(crate::Action::UpdateAfterSubmit)
                    && !df.truthy("allow_on_submit")
                    && !st.is_new());
            if skip {
                continue;
            }
        }
        // sanitize_html: JSON valid dan teks tanpa tag dikembalikan apa adanya.
        if serde_json::from_str::<Json>(text).is_ok() || !has_html_tags(text) {
            continue;
        }
        // STUB S-DOC-05 (D-8): sanitize_html (nh3) belum di-port.
        return Err(FrappeError::not_implemented(format!(
            "sanitasi HTML field {fieldname}"
        )));
    }
    Ok(())
}

/// `_save_passwords()`: field Password yang terisi belum didukung (D-4).
pub fn save_passwords(st: &DocState) -> FrappeResult<()> {
    for df in st
        .meta()
        .fields
        .iter()
        .filter(|f| f.fieldtype() == "Password")
    {
        let Some(fieldname) = df.fieldname() else {
            continue;
        };
        if st.doc.get(fieldname).is_some_and(pyval::truthy) {
            // STUB S-DOC-04: `set_encrypted_password` (__Auth, fernet).
            return Err(FrappeError::not_implemented(format!(
                "simpan Password {fieldname}"
            )));
        }
    }
    Ok(())
}

/// Tipe kolom `frappe.db.type_map[fieldtype]` (MariaDB) yang relevan untuk `_validate_length`.
fn column_type(fieldtype: &str) -> Option<(&'static str, i64)> {
    match fieldtype {
        "Data" | "Link" | "Dynamic Link" | "Select" | "Read Only" | "Color" | "Icon" | "Phone"
        | "Autocomplete" => Some(("varchar", 140)),
        "Int" => Some(("int", 11)),
        "Long Int" => Some(("bigint", 20)),
        _ => None,
    }
}

/// `_validate_length()`: varchar `len(cstr(value)) > (df.length or 140)`, int `abs(cint(value)) > max`.
pub fn validate_length(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    let meta = st.meta();
    if meta.issingle() {
        return Ok(());
    }
    let values = get_valid_dict(
        &st.doc,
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
            if pyval::py_len(&pyval::cstr(value)) as i64 > max {
                Some(max)
            } else {
                None
            }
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
            (num::cint(value).unsigned_abs() > max.unsigned_abs()).then_some(max)
        };
        if let Some(max) = max {
            let reference = if st.doc.get("parentfield").is_some_and(pyval::truthy) {
                format!(
                    "{}, Row {}",
                    st.doc.doctype,
                    pyval::cstr(st.doc.get("idx").unwrap_or(&Value::Null))
                )
            } else {
                format!(
                    "{} {}",
                    st.doc.doctype,
                    pyval::cstr(st.doc.get("name").unwrap_or(&Value::Null))
                )
            };
            let label = df.get_str("label").unwrap_or_default();
            return Err(ctx.throw_with(
                MsgPrint::new(format!(
                    "{reference}: '{}' ({}) will get truncated, as max characters allowed is {max}",
                    bold(label),
                    pyval::cstr(value)
                ))
                .raise(ExcType::CharacterLengthExceededError)
                .title("Value too big"),
            ));
        }
    }
    Ok(())
}

/// Hasil `get_datetime(value)` untuk perbandingan: naive, atau ber-zona (tidak pernah sama dengan naive).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PyDatetime {
    Naive(PrimitiveDateTime),
    Aware(PrimitiveDateTime, i32),
}

/// `get_datetime(value)` (`utils/data.py`) untuk nilai truthy (pemanggil memeriksa `if value`, jadi cabang
/// `None -> now_datetime()` tidak terjangkau): datetime/date dari DB, list -> `datetime.datetime(list)`
/// (`TypeError`), nilai bukan str lain (int, float, bool, dict) -> `is_invalid_date_string` -> None (DOC-6), atau
/// teks `datetime.fromisoformat` (Python 3.11+: `YYYY-MM-DD`, pemisah satu karakter, `HH[:MM[:SS[.f…]]]`, zona
/// `Z`/`±HH:MM`). Teks lain butuh `dateutil.parser` (D-4).
pub fn get_datetime(value: &Value) -> FrappeResult<Option<PyDatetime>> {
    Ok(match value {
        Value::Datetime(dt) => Some(PyDatetime::Naive(*dt)),
        Value::Date(d) => Some(PyDatetime::Naive(d.midnight())),
        Value::Json(Json::Array(_)) => {
            return Err(FrappeError::new(
                ExcType::TypeError,
                "'list' object cannot be interpreted as an integer",
            ));
        }
        Value::Time(_) => {
            // STUB S-DOC-04: timedelta (kolom Time dari DB) dikembalikan apa adanya oleh upstream.
            return Err(FrappeError::not_implemented("get_datetime untuk timedelta"));
        }
        other => match pyval::as_str(other) {
            None => None,
            Some(s)
                if s.is_empty() || s.starts_with("0001-01-01") || s.starts_with("0000-00-00") =>
            {
                None
            }
            Some(s) => match parse_iso_datetime(s) {
                Some(dt) => Some(dt),
                None => {
                    // STUB S-DOC-04: `dateutil.parser.parse` untuk teks non-ISO.
                    return Err(FrappeError::not_implemented(format!(
                        "get_datetime untuk {s:?}"
                    )));
                }
            },
        },
    })
}

/// `datetime.datetime.fromisoformat(s)` (bentuk umum).
pub fn parse_iso_datetime(s: &str) -> Option<PyDatetime> {
    let date = crate::format::parse_iso_date(s.get(..10)?)?;
    let rest = s.get(10..)?;
    if rest.is_empty() {
        return Some(PyDatetime::Naive(date.midnight()));
    }
    let mut chars = rest.chars();
    chars.next()?;
    let mut time_part = chars.as_str();
    let mut offset: Option<i32> = None;
    if let Some(t) = time_part.strip_suffix('Z') {
        time_part = t;
        offset = Some(0);
    } else if let Some(pos) = time_part.rfind(['+', '-']) {
        let (t, off) = time_part.split_at(pos);
        let sign = if off.starts_with('-') { -1 } else { 1 };
        let mut it = off[1..].split(':');
        let h: i32 = it.next()?.parse().ok()?;
        let m: i32 = it.next().unwrap_or("0").parse().ok()?;
        offset = Some(sign * (h * 3600 + m * 60));
        time_part = t;
    }
    let (hms, frac) = match time_part.split_once(['.', ',']) {
        Some((a, b)) => (a, Some(b)),
        None => (time_part, None),
    };
    let mut it = hms.split(':');
    let h: u8 = it.next()?.parse().ok()?;
    let m: u8 = it.next().unwrap_or("0").parse().ok()?;
    let sec: u8 = it.next().unwrap_or("0").parse().ok()?;
    if it.next().is_some() {
        return None;
    }
    let micro = match frac {
        None => 0,
        Some(f) if !f.is_empty() && f.bytes().all(|b| b.is_ascii_digit()) => {
            let mut digits: String = f.chars().take(6).collect();
            while digits.len() < 6 {
                digits.push('0');
            }
            digits.parse().ok()?
        }
        Some(_) => return None,
    };
    let t = time::Time::from_hms_micro(h, m, sec, micro).ok()?;
    let dt = PrimitiveDateTime::new(date, t);
    Some(match offset {
        Some(o) => PyDatetime::Aware(dt, o),
        None => PyDatetime::Naive(dt),
    })
}

/// `validate_set_only_once()`: field `set_only_once` + `creation` (Datetime) dan `owner` (Data).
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
        let value = st.doc.get(&fieldname).cloned().unwrap_or(Value::Null);
        let original = before.get(&fieldname).cloned().unwrap_or(Value::Null);
        let fail = if karat_core::meta::is_table_fieldtype(&fieldtype) {
            // STUB S-DOC-04: is_child_table_same.
            return Err(FrappeError::not_implemented("set_only_once child table"));
        } else if fieldtype == "Datetime" && pyval::truthy(&value) && pyval::truthy(&original) {
            get_datetime(&value)? != get_datetime(&original)?
        } else if matches!(fieldtype.as_str(), "Date" | "Datetime" | "Time") {
            py_str_for_compare(&value) != py_str_for_compare(&original)
        } else {
            !pyval::py_eq(&value, &original)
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

/// `str(value)` untuk perbandingan Date/Datetime/Time (`None` -> `"None"`).
fn py_str_for_compare(v: &Value) -> String {
    match v {
        Value::Null => "None".to_owned(),
        other => pyval::cstr(other),
    }
}

/// Fieldtype yang dilewati `get_diff` dan tidak punya nilai.
pub fn is_no_value(fieldtype: &str) -> bool {
    NO_VALUE_FIELDS.contains(&fieldtype)
}

/// `Document._validate()` (`model/document.py`): validasi data induk. Dipindah dari `save.rs` di tahap S1 M3 tanpa
/// perubahan perilaku; M3 S10 menambah loop tiap baris child, Email/Name/Phone/URL/IBAN, sanitasi nyata, Password,
/// dan `set_only_once` Table (`docs/m3/interfaces.md` bagian 9).
pub async fn run_validate(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<()> {
    use crate::shadow;
    // `shadow::reach` sebelum setiap langkah yang bisa gagal: key klien yang menutupi method dijawab TypeError di
    // posisi panggilan upstream (DOC-9).
    shadow::reach(st, "_get_missing_mandatory_fields")?;
    validate_mandatory(ctx, st)?;
    shadow::reach(st, "_validate_data_fields")?;
    validate_data_fields(st)?;
    shadow::reach(st, "_validate_selects")?;
    validate_selects(ctx, st)?;
    shadow::reach(st, "_validate_non_negative")?;
    validate_non_negative(ctx, st)?;
    fix_rating_value(st);
    shadow::reach(st, "_validate_code_fields")?;
    validate_code_fields(st)?;
    // _sync_autoname_field: autoname `field:` ditolak lebih dulu oleh naming (S-DOC-03).
    // _extract_images_from_text_editor: `<img src="data:...">` punya tag HTML, ditolak sanitasi D-8.
    shadow::reach(st, "_sanitize_content")?;
    sanitize_content(st)?;
    shadow::reach(st, "_save_passwords")?;
    save_passwords(st)?;
    // validate_workflow: Workflow aktif ditolak guard (S-DOC-08).
    shadow::reach(st, "_validate_length")?;
    validate_length(ctx, st)?;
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
    fn strip_dan_tag() {
        assert_eq!(strip_html("<p>halo</p> <!-- x -->dunia"), "halo dunia");
        assert!(has_html_tags("a <b>x</b>"));
        assert!(!has_html_tags("a < b > c"));
    }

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

    /// DOC-6: `is_invalid_date_string` (bukan str -> None) dan `datetime.datetime(list)` (TypeError), seperti
    /// `utils/data.py:get_datetime` di oracle (savedocs `modified=5` -> TimestampMismatchError,
    /// `creation=true` -> CannotChangeConstantError, `modified=[1]` -> TypeError).
    #[test]
    fn get_datetime_nilai_bukan_teks() {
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
}
