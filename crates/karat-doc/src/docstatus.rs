//! `docstatus` and its transitions (FR-DOC-1, FR-DOC-3, M3-D6): `frappe/model/docstatus.py:DocStatus`, the property
//! `Document.docstatus` (`model/document.py` 2736–2751: `DocStatus(value or 0)`), and
//! `Document.check_docstatus_transition` (1394–1432).
//!
//! `DocStatus` is a subclass of `int`, so its coercion is Python's `int()`, not `cint`: `"abc"`/`"1.0"` 500
//! `ValueError`, surrounding spaces, a sign, and `_` between digits are accepted, a float is truncated, bool 0/1,
//! list/dict `TypeError`.
//!
//! Also `Document.validate_update_after_submit` (`document.py` 1451–1464, `_validate_update_after_submit`
//! 3396–3431) for the action `update_after_submit` (plan S6; interfaces.md names `validate::`, S10 may
//! move it without changing behaviour).

use crate::flags::Action;
use crate::validate;
use crate::{DocState, Metas, pyval};
use karat_core::messages::MsgPrint;
use karat_core::pyrepr::{PyArg, py_repr_str, py_str_exc_args};
use karat_core::{Ctx, DocMeta, Document, ExcType, FrappeError, FrappeResult, Value};
use serde_json::Value as Json;

/// `DocStatus(value or 0)` with Python `int()` semantics (M3-D6). An int outside i64 (`DocStatus` is a subclass of
/// the unbounded `int`) becomes `ValidationError(("Invalid docstatus", n))`, the same final result as
/// `check_docstatus_transition`; the save path uses [`docstatus_value`] so that the error appears at the upstream
/// place.
pub fn docstatus_from_value(v: &Value) -> FrappeResult<i64> {
    docstatus_value(v)?.map_err(|digits| invalid_docstatus_big(&digits))
}

/// `DocStatus(value or 0)`: `Ok(Ok(n))` for an int within i64, `Ok(Err(digit))` for a Python int outside i64
/// (signed decimal text, e.g. `int("99999999999999999999")` or `int(1e20)`), `Err` for a coercion
/// `TypeError`/`ValueError` (review finding L1a-22: `DocStatus(10**20)` passes `set_docstatus`; `Invalid docstatus`
/// is raised only by `check_docstatus_transition`).
pub fn docstatus_value(v: &Value) -> FrappeResult<Result<i64, String>> {
    if !crate::pyval::truthy(v) {
        // `value or 0`.
        return Ok(Ok(0));
    }
    match v {
        Value::Int(i) => Ok(Ok(*i)),
        Value::Float(f) => float_to_int(*f),
        Value::Str(s) | Value::Json(Json::String(s)) => int_from_str(s),
        Value::Json(Json::Bool(b)) => Ok(Ok(i64::from(*b))),
        Value::Json(Json::Number(n)) => match (n.as_i64(), n.as_u64()) {
            (Some(i), _) => Ok(Ok(i)),
            (None, Some(u)) => Ok(Err(u.to_string())),
            (None, None) => float_to_int(n.as_f64().unwrap_or(0.0)),
        },
        Value::Json(Json::Array(_)) => Err(type_error("list")),
        Value::Json(Json::Object(_)) => Err(type_error("dict")),
        Value::Json(Json::Null) | Value::Null => Ok(Ok(0)),
        Value::Date(_) => Err(type_error("datetime.date")),
        Value::Datetime(_) => Err(type_error("datetime.datetime")),
        Value::Time(_) => Err(type_error("datetime.timedelta")),
    }
}

fn type_error(tp: &str) -> FrappeError {
    FrappeError::new(
        ExcType::TypeError,
        format!(
            "int() argument must be a string, a bytes-like object or a real number, not '{tp}'"
        ),
    )
}

/// `int(float)`: truncated toward zero; outside i64 it becomes Python int digit text (`{:.0}` = the exact double
/// value).
fn float_to_int(f: f64) -> FrappeResult<Result<i64, String>> {
    if f.is_nan() {
        return Err(FrappeError::new(
            ExcType::ValueError,
            "cannot convert float NaN to integer",
        ));
    }
    if f.is_infinite() {
        return Err(FrappeError::new(
            ExcType::OverflowError,
            "cannot convert float infinity to integer",
        ));
    }
    let t = f.trunc();
    if t.abs() >= 9.223_372_036_854_776e18 {
        return Ok(Err(format!("{t:.0}")));
    }
    // The range was already checked above.
    #[allow(clippy::cast_possible_truncation)]
    Ok(Ok(t as i64))
}

/// A value outside i64 is never 0/1/2, so `check_docstatus_transition` ends in
/// `ValidationError(("Invalid docstatus", n))` (tuple repr, `n` the Python int digits).
pub fn invalid_docstatus_big(digits: &str) -> FrappeError {
    FrappeError::new(
        ExcType::ValidationError,
        format!("('Invalid docstatus', {digits})"),
    )
}

/// `int(str)` in base 10 (`Objects/longobject.c:PyLong_FromUnicodeObject`, review finding L6-07): the text is first
/// normalised by `_PyUnicode_TransformDecimalAndSpaceToASCII` ([`karat_core::pystr::to_ascii_decimal`]: Unicode
/// decimal digits of category Nd become ASCII digits, non-ASCII Unicode spaces become `' '`, other non-ASCII
/// characters are invalid), then `PyLong_FromString`: surrounding ASCII spaces `\t\n\v\f\r ` are dropped, one
/// optional sign, digits with a single `_` between digits. The `ValueError` message uses the repr of the
/// **original** text cut to 200 characters (`%.200R`).
fn int_from_str(s: &str) -> FrappeResult<Result<i64, String>> {
    let invalid = || {
        FrappeError::new(
            ExcType::ValueError,
            format!(
                "invalid literal for int() with base 10: {}",
                py_repr_str(s).chars().take(200).collect::<String>()
            ),
        )
    };
    let Some(ascii) = karat_core::pystr::to_ascii_decimal(s) else {
        return Err(invalid());
    };
    // After normalisation only ASCII is left: `char::is_whitespace` = `Py_ISSPACE` (`\t\n\v\f\r `).
    let t = ascii.trim_matches(|c: char| c.is_whitespace());
    let (neg, digits) = match t.as_bytes().first() {
        Some(b'-') => (true, &t[1..]),
        Some(b'+') => (false, &t[1..]),
        _ => (false, t),
    };
    if digits.is_empty()
        || digits.starts_with('_')
        || digits.ends_with('_')
        || digits.contains("__")
    {
        return Err(invalid());
    }
    let clean: String = digits.chars().filter(|c| *c != '_').collect();
    if !clean.bytes().all(|b| b.is_ascii_digit()) {
        return Err(invalid());
    }
    let trimmed = clean.trim_start_matches('0');
    let text = if trimmed.is_empty() { "0" } else { trimmed };
    let signed = if neg && text != "0" {
        format!("-{text}")
    } else {
        text.to_owned()
    };
    Ok(match signed.parse::<i64>() {
        Ok(n) => Ok(n),
        Err(_) => Err(signed),
    })
}

/// `frappe.ValidationError(_("Invalid docstatus"), self.docstatus)`: two arguments, so `str(exc)` is a tuple repr
/// and there is no `_server_messages`.
pub fn invalid_docstatus(n: i64) -> FrappeError {
    FrappeError::new(
        ExcType::ValidationError,
        py_str_exc_args(&[PyArg::from("Invalid docstatus"), PyArg::from(n)]),
    )
}

/// Result of the transition table (`check_docstatus_transition(to_docstatus)` with `self.docstatus` = `current`):
/// the action and the kind of transition permission to check (`_check_transition_permission`).
pub fn transition(to: i64, current: i64) -> FrappeResult<(Action, Option<&'static str>)> {
    match to {
        0 => match current {
            0 => Ok((Action::Save, None)),
            1 => Ok((Action::Submit, Some("submit"))),
            2 => Err(FrappeError::new(
                ExcType::DocstatusTransitionError,
                "Cannot change docstatus from 0 (Draft) to 2 (Cancelled)",
            )),
            n => Err(invalid_docstatus(n)),
        },
        1 => match current {
            1 => Ok((Action::UpdateAfterSubmit, Some("submit"))),
            2 => Ok((Action::Cancel, Some("cancel"))),
            0 => Err(FrappeError::new(
                ExcType::DocstatusTransitionError,
                "Cannot change docstatus from 1 (Submitted) to 0 (Draft)",
            )),
            n => Err(invalid_docstatus(n)),
        },
        2 => Err(FrappeError::new(
            ExcType::ValidationError,
            "Cannot edit cancelled document",
        )),
        // An old docstatus outside 0..2 matches no branch: no new action (`_action` stays).
        _ => Ok((Action::Save, None)),
    }
}

/// An old `to_docstatus` outside 0..2 (`check_docstatus_transition` enters no branch).
pub fn transition_is_noop(to: i64) -> bool {
    !(0..=2).contains(&to)
}

/// Python's `str(x)` for UAS messages (`frappe.bold`): None -> `None`, float repr, timedelta `H:MM:SS`, list/dict
/// full Python repr (non-ASCII is printed when `isprintable`, [`crate::validators::py_str`]; review finding
/// L1b-22).
fn py_str(v: &Value) -> String {
    crate::validators::py_str(v)
}

/// One document (parent or child row) of `_validate_update_after_submit`. `db` = `frappe.get_doc(...)` of this
/// document from the DB (loaded `FOR UPDATE` by `check_if_latest` in the same transaction; a child row of another
/// parent is loaded without a lock, like `frappe.get_doc`).
fn validate_one(
    ctx: &mut Ctx,
    doc: &Document,
    meta: &DocMeta,
    metas: &Metas,
    db: &Document,
) -> FrappeResult<()> {
    let keys = crate::as_dict(doc, metas, crate::AsDict::default())?;
    for key in keys.keys() {
        let Some(df) = meta.get_field(key) else {
            continue;
        };
        if df.truthy("allow_on_submit") || df.truthy("is_virtual") {
            continue;
        }
        let is_table = karat_core::meta::is_table_fieldtype(df.fieldtype());
        let (self_value, db_value) = if is_table {
            let cur = doc.children.get(key).map_or(0, Vec::len);
            let old = db.children.get(key).map_or(0, Vec::len);
            if cur == 0 && old == 0 {
                continue;
            }
            (Value::Int(cur as i64), Value::Int(old as i64))
        } else {
            let cur = doc.get(key).cloned().unwrap_or(Value::Null);
            let old = db.get(key).cloned().unwrap_or(Value::Null);
            if !pyval::truthy(&cur) && !pyval::truthy(&old) {
                continue;
            }
            // `self.get_value(key)` = `Document.cast` = `cast_fieldtype(df.fieldtype, value)` (`model/document.py`
            // 3656–3663, `utils/data.py:cast_fieldtype`): one port shared with `_sync_autoname_field` (review findings
            // L1b-21/L1d-01: Datetime `""`/`0`/`False` -> None; L1b-22: text `cstr(dict)` = Python repr).
            (validate::cast_fieldtype(ctx, df.fieldtype(), &cur)?, old)
        };
        if pyval::py_eq(&self_value, &db_value) {
            continue;
        }
        let row = if doc.get("parent").is_some_and(pyval::truthy) {
            format!(
                "Row #{}:",
                pyval::cstr(doc.get("idx").unwrap_or(&Value::Null))
            )
        } else {
            String::new()
        };
        let label = df
            .get_str("label")
            .map_or_else(|| "None".to_owned(), str::to_owned);
        let msg = format!(
            "{row} Not allowed to change {} after submission from {} to {}",
            validate::bold(&label),
            validate::bold(&py_str(&db_value)),
            validate::bold(&py_str(&self_value))
        );
        return Err(ctx.throw_with(
            MsgPrint::new(msg)
                .raise(ExcType::UpdateAfterSubmitError)
                .title("Cannot Update After Submit")
                .indicator("red"),
        ));
    }
    Ok(())
}

/// `Document.validate_update_after_submit()`: the parent, then every child row (new rows in an `allow_on_submit`
/// table are skipped). `flags.ignore_validate_update_after_submit` skips all of it.
///
/// The row to compare with = `frappe.get_doc(d.doctype, d.name)`
/// (`model/document.py:_validate_update_after_submit`), that is the DB row with that `name` whatever its parent.
/// Rows of this parent are taken from `doc_before_save`; a row that is not there (it belongs to another parent,
/// another Table field, or its `name` matches only through the DB collation) is loaded from the DB (L4-01), and
/// `DoesNotExistError` comes only when it is not in the DB. A foreign row that passes is not moved to this parent
/// (DEV-25).
pub async fn validate_update_after_submit(ctx: &mut Ctx, st: &DocState) -> FrappeResult<()> {
    if st.flags.ignore_validate_update_after_submit {
        return Ok(());
    }
    let Some(before) = st.doc_before_save.as_ref() else {
        return Err(FrappeError::internal(
            "validate_update_after_submit without doc_before_save",
        ));
    };
    let meta = st.metas.parent.clone();
    validate_one(ctx, &st.doc, &meta, &st.metas, before)?;
    for (field, rows) in &st.doc.children {
        let table_df = meta.get_field(field);
        let allow = table_df.is_some_and(|df| df.truthy("allow_on_submit"));
        let child_dt = table_df.and_then(|df| df.options()).unwrap_or_default();
        let child_meta = st.metas.meta_of(child_dt)?.clone();
        for row in rows {
            let new = row.get("__islocal").is_some_and(pyval::truthy);
            if new && allow {
                continue;
            }
            let name_value = row.get("name").cloned().unwrap_or(Value::Null);
            let name = pyval::cstr(&name_value);
            let own = before.children.get(field).and_then(|r| {
                r.iter()
                    .find(|d| d.get("name").map(pyval::cstr) == Some(name.clone()))
            });
            if let Some(old) = own {
                validate_one(ctx, row, &child_meta, &st.metas, old)?;
                continue;
            }
            // `frappe.get_doc(child_dt, name)`: any DB row with that `name` (load_from_db -> not found).
            let Some(loaded) = crate::load::get_doc_by(ctx, child_dt, &name_value, false).await?
            else {
                return Err(crate::load::not_found(ctx, child_dt, &name));
            };
            validate_one(ctx, row, &child_meta, &st.metas, &loaded.doc)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// L1a-22: `DocStatus` is unbounded; a value outside i64 is returned as Python int digits, not an error.
    #[test]
    fn docstatus_outside_i64_is_deferred() {
        let big = |v: Value| docstatus_value(&v).map_err(|e| e.exc);
        assert_eq!(
            big(Value::from("99999999999999999999")),
            Ok(Err("99999999999999999999".into()))
        );
        assert_eq!(
            big(Value::from("-99999999999999999999")),
            Ok(Err("-99999999999999999999".into()))
        );
        assert_eq!(
            big(Value::Float(1e20)),
            Ok(Err("100000000000000000000".into()))
        );
        assert_eq!(
            big(Value::Json(json!(18_446_744_073_709_551_615_u64))),
            Ok(Err("18446744073709551615".into()))
        );
        assert_eq!(big(Value::from("3")), Ok(Ok(3)));
        assert_eq!(
            big(Value::Float(f64::INFINITY)),
            Err(ExcType::OverflowError)
        );
        assert_eq!(
            invalid_docstatus_big("100000000000000000000").message,
            "('Invalid docstatus', 100000000000000000000)"
        );
    }

    /// L1b-22: UAS messages use Python's `str(dict)` (repr), also for non-ASCII text that is `isprintable`.
    #[test]
    fn uas_message_python_repr() {
        assert_eq!(
            py_str(&Value::Json(json!({"a": 1, "b": "x"}))),
            "{'a': 1, 'b': 'x'}"
        );
        assert_eq!(
            py_str(&Value::Json(
                json!({"a": 1, "b": "é", "c": [true, null, 1.5]})
            )),
            "{'a': 1, 'b': 'é', 'c': [True, None, 1.5]}"
        );
        assert_eq!(py_str(&Value::Null), "None");
    }

    fn ds(v: Value) -> Result<i64, (ExcType, String)> {
        docstatus_from_value(&v).map_err(|e| (e.exc, e.message.clone()))
    }

    #[test]
    fn python_int_coercion() {
        assert_eq!(ds(Value::Null), Ok(0));
        assert_eq!(ds(Value::from("")), Ok(0));
        assert_eq!(ds(Value::Int(1)), Ok(1));
        assert_eq!(ds(Value::Float(1.7)), Ok(1));
        assert_eq!(ds(Value::Float(-1.7)), Ok(-1));
        assert_eq!(ds(Value::Json(json!(true))), Ok(1));
        assert_eq!(ds(Value::Json(json!(false))), Ok(0));
        assert_eq!(ds(Value::from(" 1 ")), Ok(1));
        assert_eq!(ds(Value::from("+2")), Ok(2));
        assert_eq!(ds(Value::from("-0")), Ok(0));
        assert_eq!(ds(Value::from("0_1")), Ok(1));
        assert_eq!(ds(Value::from("007")), Ok(7));
        assert_eq!(ds(Value::Json(json!([]))), Ok(0));
        assert_eq!(ds(Value::Json(json!(3))), Ok(3));
        // L6-07: Unicode decimal digits and Unicode spaces (oracle Python 3.14: `DocStatus("１") == 1`).
        assert_eq!(ds(Value::from("１")), Ok(1));
        assert_eq!(ds(Value::from("١")), Ok(1));
        assert_eq!(ds(Value::from(" ١ ")), Ok(1));
        assert_eq!(ds(Value::from("+１_０")), Ok(10));
        assert_eq!(ds(Value::from("\u{a0}\u{661}\u{662}")), Ok(12));
        assert_eq!(ds(Value::from("\u{85}1\u{3000}")), Ok(1));
        assert_eq!(ds(Value::from("\u{b}2\u{c}")), Ok(2));
    }

    #[test]
    fn failed_coercion_message_has_original_text() {
        assert_eq!(
            ds(Value::from("１x")),
            Err((
                ExcType::ValueError,
                "invalid literal for int() with base 10: '１x'".into()
            ))
        );
        assert_eq!(
            ds(Value::from("-\u{3000}１")).map_err(|e| e.1),
            Err("invalid literal for int() with base 10: '-\\u3000１'".into())
        );
        // `%.200R`: the repr is cut to 200 characters.
        let long = format!("{}x", "1".repeat(250));
        let msg = ds(Value::from(long.as_str())).map_err(|e| e.1).unwrap_err();
        let shown = msg
            .strip_prefix("invalid literal for int() with base 10: ")
            .unwrap();
        assert_eq!(shown, format!("'{}", "1".repeat(199)));
    }

    #[test]
    fn failed_coercion() {
        assert_eq!(
            ds(Value::from("abc")),
            Err((
                ExcType::ValueError,
                "invalid literal for int() with base 10: 'abc'".into()
            ))
        );
        assert_eq!(
            ds(Value::from("1.0")).map_err(|e| e.1),
            Err("invalid literal for int() with base 10: '1.0'".into())
        );
        for bad in [
            "_1",
            "1_",
            "1__0",
            "--1",
            " ",
            "1 0",
            "\u{1c}1\u{1c}",
            "\u{7f}1",
            "é1",
            "١x",
            "１\u{3000}\u{3000}2",
            "-\u{3000}１",
        ] {
            assert_eq!(
                ds(Value::from(bad)).map_err(|e| e.0),
                Err(ExcType::ValueError),
                "{bad}"
            );
        }
        assert_eq!(
            ds(Value::Json(json!([1]))),
            Err((
                ExcType::TypeError,
                "int() argument must be a string, a bytes-like object or a real number, not 'list'"
                    .into()
            ))
        );
        assert_eq!(
            ds(Value::from("99999999999999999999")),
            Err((
                ExcType::ValidationError,
                "('Invalid docstatus', 99999999999999999999)".into()
            ))
        );
    }

    #[test]
    fn transition_table() {
        assert_eq!(transition(0, 0).ok(), Some((Action::Save, None)));
        assert_eq!(
            transition(0, 1).ok(),
            Some((Action::Submit, Some("submit")))
        );
        assert_eq!(
            transition(1, 1).ok(),
            Some((Action::UpdateAfterSubmit, Some("submit")))
        );
        assert_eq!(
            transition(1, 2).ok(),
            Some((Action::Cancel, Some("cancel")))
        );
        let err = |to, cur| {
            transition(to, cur)
                .err()
                .map(|e| (e.exc, e.message.clone()))
        };
        assert_eq!(
            err(0, 2),
            Some((
                ExcType::DocstatusTransitionError,
                "Cannot change docstatus from 0 (Draft) to 2 (Cancelled)".into()
            ))
        );
        assert_eq!(
            err(1, 0),
            Some((
                ExcType::DocstatusTransitionError,
                "Cannot change docstatus from 1 (Submitted) to 0 (Draft)".into()
            ))
        );
        for cur in [0, 1, 2, 3] {
            assert_eq!(
                err(2, cur),
                Some((
                    ExcType::ValidationError,
                    "Cannot edit cancelled document".into()
                ))
            );
        }
        assert_eq!(
            err(0, 3),
            Some((ExcType::ValidationError, "('Invalid docstatus', 3)".into()))
        );
        assert_eq!(
            err(1, -1),
            Some((ExcType::ValidationError, "('Invalid docstatus', -1)".into()))
        );
        assert!(transition_is_noop(5) && !transition_is_noop(2));
    }
}
