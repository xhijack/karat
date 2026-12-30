//! Runs the queries that the engine builds (FR-DB-1): `query_builder/utils.py:execute_query` -> `database/database.py:
//! Database.sql` (`as_dict`, `pluck`, `update`, `debug`), `mask_fields`, and removal of the injected `name`
//! (`_name_field_injected`).
//!
//! - The FR-DB-4 column allowlist is checked before the SQL is sent ([`SelectQuery::check_columns`]).
//! - `debug` (M2-D12, DEV-19): `_debug_messages` holds Karat's own SQL text with the values inserted like
//!   `cursor.mogrify`, then `Execution time: <ms> ms`. A MariaDB syntax error (1064) logs `Syntax error in
//!   query:\n<SQL> <values>` like `Database.sql` (Karat's SQL text, DEV-19).
//! - Messages go to the caller's `log` (the counterpart of `frappe.local.debug_log`), because the query environment
//!   does not hold a `Ctx`.

use super::engine::SelectQuery;
use super::env::QueryEnv;
use super::plan::MaskedField;
use super::py;
use super::{QueryError, QueryResult};
use crate::Row;
use karat_core::{ExcType, Value};
use serde_json::Value as Json;
use std::time::Instant;

/// Arguments of `query.run(...)` / `frappe.db.sql(...)`.
#[derive(Debug, Clone, Copy)]
pub struct RunOpts<'a> {
    /// `as_dict` (default `True`); False = tuple (list JSON).
    pub as_dict: bool,
    /// `pluck`: the first column value of each row (`[r[0] for r in result]`), not a named column.
    pub pluck: bool,
    /// `update`: merged into each dict row (`r.update(update)`), only if truthy.
    pub update: Option<&'a Json>,
    /// `debug`: Python truth value (the string `"0"` is truthy too).
    pub debug: bool,
}

impl Default for RunOpts<'_> {
    fn default() -> Self {
        Self {
            as_dict: true,
            pluck: false,
            update: None,
            debug: false,
        }
    }
}

/// Result of `frappe.db.sql`.
#[derive(Debug, Clone, PartialEq)]
pub enum QueryOutput {
    /// `as_dict=True`: `_dict(zip(description, row))`.
    Dicts(Vec<Row>),
    /// `as_dict=False`: a tuple per row.
    Lists(Vec<Vec<Value>>),
    /// `pluck`.
    Pluck(Vec<Value>),
}

impl QueryOutput {
    pub fn is_empty(&self) -> bool {
        match self {
            QueryOutput::Dicts(r) => r.is_empty(),
            QueryOutput::Lists(r) => r.is_empty(),
            QueryOutput::Pluck(r) => r.is_empty(),
        }
    }

    /// JSON value for the response (list of dicts, list of lists, or list of scalars).
    pub fn to_json(&self) -> Json {
        match self {
            QueryOutput::Dicts(rows) => Json::Array(
                rows.iter()
                    .map(|r| {
                        Json::Object(r.iter().map(|(k, v)| (k.clone(), v.to_json())).collect())
                    })
                    .collect(),
            ),
            QueryOutput::Lists(rows) => Json::Array(
                rows.iter()
                    .map(|r| Json::Array(r.iter().map(Value::to_json).collect()))
                    .collect(),
            ),
            QueryOutput::Pluck(vals) => Json::Array(vals.iter().map(Value::to_json).collect()),
        }
    }

    /// [`Self::to_json`] that consumes the result: column keys and text values are moved, not copied (B11, K-G1-1).
    /// Its result is exactly that of `to_json` (test `into_json_matches_to_json`).
    pub fn into_json(self) -> Json {
        match self {
            QueryOutput::Dicts(rows) => Json::Array(
                rows.into_iter()
                    .map(|r| {
                        Json::Object(
                            r.into_iter()
                                .map(|(k, v)| (k, value_into_json(v)))
                                .collect(),
                        )
                    })
                    .collect(),
            ),
            QueryOutput::Lists(rows) => Json::Array(
                rows.into_iter()
                    .map(|r| Json::Array(r.into_iter().map(value_into_json).collect()))
                    .collect(),
            ),
            QueryOutput::Pluck(vals) => {
                Json::Array(vals.into_iter().map(value_into_json).collect())
            }
        }
    }
}

/// [`Value::to_json`] without a copy for variants that own data (`Str`, `Json`).
fn value_into_json(v: Value) -> Json {
    match v {
        Value::Str(s) => Json::String(s),
        Value::Json(j) => j,
        other => other.to_json(),
    }
}

/// `query.run(**opts)`: column allowlist, execution, result shape, masking, drop the injected `name`.
pub async fn run(
    q: &SelectQuery,
    env: &mut dyn QueryEnv,
    opts: &RunOpts<'_>,
    log: &mut Vec<String>,
) -> QueryResult<QueryOutput> {
    q.check_columns()?;
    let (sql, params) = q.sql()?;
    let started = Instant::now();
    let table = match crate::decode::sql_table(env.tx(), &sql, &params).await {
        Ok(t) => t,
        Err(e) => {
            log_syntax_error(&e, &sql, &params, log);
            return Err(e.into());
        }
    };
    if opts.debug {
        // `log_query(..., debug)`, then `Execution time: {ms:.3f} ms`.
        log.push(mogrify(&sql, &params));
        log.push(format!(
            "Execution time: {:.3} ms",
            started.elapsed().as_secs_f64() * 1000.0
        ));
    }

    // SQL column labels for the source column masker (DEV-45); only copied if there is a masked field.
    let labels = if !opts.pluck && q.mask_doctype.is_some() && !q.masked.is_empty() {
        table.columns.clone()
    } else {
        Vec::new()
    };
    let mut out = if opts.pluck {
        QueryOutput::Pluck(
            table
                .rows
                .into_iter()
                .filter_map(|r| r.into_iter().next())
                .collect(),
        )
    } else if opts.as_dict {
        let mut rows = table.into_dicts();
        if let Some(u) = opts.update.filter(|u| py::truthy(u)) {
            for r in &mut rows {
                dict_update(r, u)?;
            }
        }
        QueryOutput::Dicts(rows)
    } else {
        QueryOutput::Lists(table.rows)
    };
    if !q.child_queries.is_empty() && !out.is_empty() {
        // `execute_child_queries` + `mask_child_query_fields` before `mask_fields` (stage S6).
        super::child_query::execute(q, env, &mut out, log).await?;
    }
    if !out.is_empty() {
        mask(q, &mut out, &labels);
    }
    if q.name_field_injected && !opts.pluck {
        match &mut out {
            QueryOutput::Dicts(rows) => rows.iter_mut().for_each(|r| {
                r.shift_remove("name");
            }),
            QueryOutput::Lists(rows) => rows.iter_mut().for_each(|r| {
                r.pop();
            }),
            QueryOutput::Pluck(_) => {}
        }
    }
    Ok(out)
}

/// `Database.sql`: `is_syntax_error(e)` (1064) -> `frappe.log(f"Syntax error in query:\n{query} {values or ''}")`
/// (Karat's SQL text, DEV-19). `dbutil::sql` (`frappe.db.sql`) uses it too.
pub(crate) fn log_syntax_error(
    e: &crate::DbError,
    sql: &str,
    params: &[Value],
    log: &mut Vec<String>,
) {
    if errno(e) == Some(1064) {
        let values = if params.is_empty() {
            String::new()
        } else {
            params_repr(params)
        };
        log.push(format!("Syntax error in query:\n{sql} {values}"));
    }
}

/// MariaDB server error number.
fn errno(e: &crate::DbError) -> Option<u16> {
    match e {
        crate::DbError::Sqlx(sqlx::Error::Database(d)) => d
            .try_downcast_ref::<sqlx::mysql::MySqlDatabaseError>()
            .map(|m| m.number()),
        _ => None,
    }
}

/// `json.loads` -> row value (`update`).
pub(crate) fn json_value(v: &Json) -> Value {
    match v {
        Json::Null => Value::Null,
        Json::String(s) => Value::Str(s.clone()),
        Json::Number(n) if n.is_i64() => n.as_i64().map_or(Value::Json(v.clone()), Value::Int),
        Json::Number(n) if n.is_f64() => n.as_f64().map_or(Value::Json(v.clone()), Value::Float),
        other => Value::Json(other.clone()),
    }
}

fn py_err(exc: ExcType, message: String) -> QueryError {
    QueryError::raise(exc, message)
}

/// `dict.update(other)` for a `json.loads` value: a dict is merged; another iterable must contain pairs.
pub(crate) fn dict_update(row: &mut Row, other: &Json) -> QueryResult<()> {
    let items: Vec<Json> = match other {
        Json::Object(m) => {
            for (k, v) in m {
                py_key_insert(row, &Json::String(k.clone()), json_value(v));
            }
            return Ok(());
        }
        Json::Array(a) => a.clone(),
        Json::String(s) => s.chars().map(|c| Json::String(c.to_string())).collect(),
        other => {
            return Err(py_err(
                ExcType::TypeError,
                format!("'{}' object is not iterable", py::type_name(other)),
            ));
        }
    };
    for (i, item) in items.iter().enumerate() {
        let pair: Vec<Json> = match item {
            Json::Array(p) => p.clone(),
            Json::String(s) => s.chars().map(|c| Json::String(c.to_string())).collect(),
            Json::Object(m) => m.keys().map(|k| Json::String(k.clone())).collect(),
            _ => {
                return Err(py_err(
                    ExcType::TypeError,
                    format!("cannot convert dictionary update sequence element #{i} to a sequence"),
                ));
            }
        };
        if pair.len() != 2 {
            return Err(py_err(
                ExcType::ValueError,
                format!(
                    "dictionary update sequence element #{i} has length {}; 2 is required",
                    pair.len()
                ),
            ));
        }
        match &pair[0] {
            Json::Array(_) | Json::Object(_) => {
                // Python 3.14 message (oracle 12 Dec 2026, `update: [[["a"], 1]]`).
                let t = py::type_name(&pair[0]);
                return Err(py_err(
                    ExcType::TypeError,
                    format!("cannot use '{t}' as a dict key (unhashable type: '{t}')"),
                ));
            }
            key => py_key_insert(row, key, json_value(&pair[1])),
        }
    }
    Ok(())
}

/// Marker of a row key that is not ordinary text (S-QUERY-09 ported, W14; review finding RULE2-3). A Python `dict` key
/// that is not str (int, bool, float, None) is stored as `"\0<class>\0<original JSON>"`; a str key that happens to
/// start with `\0` is stored as `"\0s\0<key>"`, so the encoding is one to one. Class = Python equality
/// (`1 == True == 1.0`: `n:1`; `None`: `z`). Decoded again by [`py_key`] (used by `reportview.py:compress` and
/// `get_list`).
const PY_KEY_MARK: char = '\0';

/// Python key equality class of a JSON value that is not str (`None` for list/dict/str).
fn py_key_class(key: &Json) -> Option<String> {
    match key {
        Json::Null => Some("z".into()),
        Json::Bool(b) => Some(format!("n:{}", u8::from(*b))),
        Json::Number(n) => match (n.as_i64(), n.as_u64(), n.as_f64()) {
            (Some(i), _, _) => Some(format!("n:{i}")),
            (None, Some(u), _) => Some(format!("n:{u}")),
            // A whole float = the same int (`hash(1.0) == hash(1)`).
            (None, None, Some(f)) if f.fract() == 0.0 && f.abs() < 9.0e15 => {
                Some(format!("n:{}", f as i64))
            }
            (None, None, Some(f)) => Some(format!("n:{f:?}")),
            _ => None,
        },
        _ => None,
    }
}

/// `row[key] = value` with the semantics of Python `dict` keys: the same key (by class) keeps the first key object and
/// its position, and its value is replaced.
fn py_key_insert(row: &mut Row, key: &Json, value: Value) {
    let encoded = match (key, py_key_class(key)) {
        (Json::String(k), _) if k.starts_with(PY_KEY_MARK) => {
            format!("{PY_KEY_MARK}s{PY_KEY_MARK}{k}")
        }
        (Json::String(k), _) => k.clone(),
        (_, Some(class)) => {
            let prefix = format!("{PY_KEY_MARK}{class}{PY_KEY_MARK}");
            if let Some(slot) = row
                .iter_mut()
                .find_map(|(k, v)| k.starts_with(&prefix).then_some(v))
            {
                *slot = value;
                return;
            }
            format!("{prefix}{key}")
        }
        // The caller already rejected list/dict (unhashable).
        (_, None) => key.to_string(),
    };
    row.insert(encoded, value);
}

/// Original key of one row key: `Some(JSON value of the Python key)` if [`py_key_insert`] encoded the key (not str, or
/// a str that starts with `\0`), `None` for an ordinary text key.
pub fn py_key(key: &str) -> Option<Json> {
    let rest = key.strip_prefix(PY_KEY_MARK)?;
    let (class, original) = rest.split_once(PY_KEY_MARK)?;
    if class == "s" {
        return Some(Json::String(original.to_owned()));
    }
    serde_json::from_str(original).ok()
}

/// `model/utils/mask.py:mask_field_value(field, val)`.
pub fn mask_field_value(field: &MaskedField, val: &Value) -> Value {
    if !karat_core::meta::value_truthy(Some(val)) {
        return val.clone();
    }
    let options = field.options.as_deref();
    let masked = match (field.fieldtype.as_str(), options, val) {
        ("Data", Some("Phone"), Value::Str(s)) => {
            let n = s.chars().count();
            if n > 3 {
                format!("{}XXXXXX", s.chars().take(3).collect::<String>())
            } else {
                "X".repeat(n)
            }
        }
        ("Data", Some("Email"), Value::Str(s)) => match s.split('@').nth(1) {
            Some(domain) => format!("XXXXXX@{domain}"),
            None => "XXXXXX".into(),
        },
        ("Date", ..) => "XX-XX-XXXX".into(),
        ("Time", ..) => "XX:XX".into(),
        ("Datetime", ..) => "XX-XX-XXXX XX:XX".into(),
        _ => "XXXXXXXX".into(),
    };
    Value::Str(masked)
}

/// `query_builder/utils.py:mask_fields` (only if permissions are applied; `CORE_DOCTYPES` are exempt), plus a
/// masker by **source** column (DEV-45, K-G4-1, review G3 A-6 and review G4 D-1).
///
/// Upstream masks list/dict results by key name: `model/utils/mask.py:mask_dict_results` looks for `field.fieldname` in
/// the row keys, and for `as_list` `mask_fields` builds `field_index_map` from the alias (then the column name). As a
/// result a masked field that is requested through an alias (`masked_note as m`), wrapped in a function
/// (`{"MAX": "masked_note"}`), or aliased to another name (`f"{field} as name"` in
/// `desk/listview.py:get_group_by_count`) is not masked for a user without unmask permission. Karat is fail-safe:
/// upstream's name rule still runs as it is (parity for every case that the oracle already masks, including which field
/// spec is used), then every select field that refers to a masked column (directly, aliased, or inside an expression;
/// like upstream's `mask_pluck_results`, which uses `Term.fields_()`) is masked too if the name rule has not masked its
/// result column yet. For `as_list`, a result column whose label is the name of a masked field (e.g. from the expansion
/// of `*`) is masked too. This single point covers every engine path: `frappe.client.get_list`/`get_value` v1/v2,
/// `/api/resource`, `/api/v2/document`, `frappe.desk.reportview` (`get`, `get_list`, `export_query` including the total
/// row), and `get_group_by_count`.
fn mask(q: &SelectQuery, out: &mut QueryOutput, labels: &[String]) {
    let Some(doctype) = q.mask_doctype.as_deref() else {
        return;
    };
    if super::is_query_core_doctype(doctype) || q.masked.is_empty() {
        return;
    }
    let fields = &q.ast().select;
    let by_name = |n: &str| q.masked.iter().find(|m| m.fieldname == n);
    match out {
        QueryOutput::Pluck(vals) => {
            // `mask_pluck_results`: the first field refers to a masked field (directly or inside an expression).
            let Some(m) = fields.first().and_then(|f| source_masked(q, f)) else {
                return;
            };
            for v in vals.iter_mut() {
                *v = mask_field_value(m, v);
            }
        }
        QueryOutput::Lists(rows) => {
            // 1. `mask_list_results` with upstream's `field_index_map` (alias, then column name; index = field
            //    position).
            let mut index: Vec<(usize, &MaskedField)> = Vec::new();
            for (i, f) in fields.iter().enumerate() {
                let name = match (&f.alias, &f.term) {
                    (Some(a), _) => Some(a.as_str()),
                    (None, super::ast::Term::Col(c)) => Some(c.name.as_str()),
                    _ => None,
                };
                if let Some(m) = name.and_then(by_name) {
                    index.push((i, m));
                }
            }
            // 2. DEV-45: result columns labelled with the name of a masked field (expansion of `*`), then the source
            //    columns of each
            // select field.
            for (k, label) in labels.iter().enumerate() {
                if let Some(m) = by_name(label)
                    && !index.iter().any(|(i, _)| *i == k)
                {
                    index.push((k, m));
                }
            }
            for (i, f) in fields.iter().enumerate() {
                if let Some(m) = source_masked(q, f)
                    && let Some(k) = result_column(fields, labels.len(), i)
                    && !index.iter().any(|(j, _)| *j == k)
                {
                    index.push((k, m));
                }
            }
            for row in rows.iter_mut() {
                for (i, m) in &index {
                    if let Some(v) = row.get_mut(*i) {
                        *v = mask_field_value(m, v);
                    }
                }
            }
        }
        QueryOutput::Dicts(rows) => {
            // DEV-45: the result key (SQL column label) of each select field that refers to a masked column, except a
            // key that is already the name of a masked field (masked by the upstream rule below with that field's
            // spec).
            let mut extra: Vec<(&str, &MaskedField)> = Vec::new();
            for (i, f) in fields.iter().enumerate() {
                let Some(m) = source_masked(q, f) else {
                    continue;
                };
                let key = result_column(fields, labels.len(), i)
                    .and_then(|k| labels.get(k))
                    .map(String::as_str)
                    .or(f.alias.as_deref())
                    .or(match &f.term {
                        super::ast::Term::Col(c) => Some(c.name.as_str()),
                        _ => None,
                    });
                if let Some(key) = key
                    && by_name(key).is_none()
                    && !extra.iter().any(|(k, _)| *k == key)
                {
                    extra.push((key, m));
                }
            }
            for row in rows.iter_mut() {
                // `mask_dict_results`.
                for m in &q.masked {
                    if let Some(v) = row.get_mut(&m.fieldname) {
                        *v = mask_field_value(m, v);
                    }
                }
                for (key, m) in &extra {
                    if let Some(v) = row.get_mut(*key) {
                        *v = mask_field_value(m, v);
                    }
                }
            }
        }
    }
}

/// The first masked field that select field `f` refers to through its source columns (directly, aliased, or inside a
/// function/arithmetic; the counterpart of `Term.fields_()` in `mask_pluck_results`). `*` does not refer to a named
/// column.
fn source_masked<'a>(q: &'a SelectQuery, f: &super::ast::Selected) -> Option<&'a MaskedField> {
    let mut cols = Vec::new();
    f.term.columns(&mut cols);
    cols.iter()
        .find_map(|c| q.masked.iter().find(|m| m.fieldname == c.name))
}

/// SQL result column index of select field number `i` out of `n` result columns: its own position if there is no `*`
/// before it, counted from the end if there is no `*` after it; None between two `*` (their width is unknown)
/// or if the column count does not match.
fn result_column(fields: &[super::ast::Selected], n: usize, i: usize) -> Option<usize> {
    let is_star = |f: &super::ast::Selected| matches!(f.term, super::ast::Term::Star(_));
    if !fields[..i].iter().any(is_star) {
        return (i < n).then_some(i);
    }
    if !fields[i + 1..].iter().any(is_star) {
        let from_end = fields.len() - i;
        return n.checked_sub(from_end);
    }
    None
}

/// mysqlclient's `connection.literal(v)` for the `debug` text.
fn literal(v: &Value) -> String {
    match v {
        Value::Null => "NULL".into(),
        Value::Int(i) => i.to_string(),
        Value::Float(f) => {
            // `converters.py:Float2Str`: `repr(o)`, plus `e0` if there is no exponent.
            let s = karat_core::json::py_float_repr(*f);
            if s.contains('e') { s } else { format!("{s}e0") }
        }
        Value::Str(s) => escape_string(s),
        Value::Json(Json::Number(n)) => n.to_string(),
        other => match other.to_json() {
            Json::String(s) => escape_string(&s),
            j => escape_string(&j.to_string()),
        },
    }
}

/// `_mysql.escape_string`, then single quotes.
fn escape_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('\'');
    for c in s.chars() {
        match c {
            '\0' => out.push_str("\\0"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\\' => out.push_str("\\\\"),
            '\'' => out.push_str("\\'"),
            '"' => out.push_str("\\\""),
            '\u{1a}' => out.push_str("\\Z"),
            c => out.push(c),
        }
    }
    out.push('\'');
    out
}

/// `cursor.mogrify(query, values)` for sea-query's `?` placeholders (outside identifiers in backticks).
pub fn mogrify(sql: &str, params: &[Value]) -> String {
    let mut out = String::with_capacity(sql.len());
    let mut it = params.iter();
    let mut in_ident = false;
    let mut in_str = false;
    for c in sql.chars() {
        match c {
            '`' if !in_str => in_ident = !in_ident,
            '\'' if !in_ident => in_str = !in_str,
            '?' if !in_ident && !in_str => {
                if let Some(v) = it.next() {
                    out.push_str(&literal(v));
                    continue;
                }
            }
            _ => {}
        }
        out.push(c);
    }
    out
}

/// `repr(values)` of the parameter list (message `Syntax error in query`, DEV-19).
fn params_repr(params: &[Value]) -> String {
    let parts: Vec<String> = params.iter().map(|v| py::repr(&v.to_json())).collect();
    format!("[{}]", parts.join(", "))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use serde_json::json;

    fn sample_values() -> Vec<Value> {
        vec![
            Value::Null,
            Value::Int(-3),
            Value::Float(1.5),
            Value::Float(f64::NAN),
            Value::from("teks \"x\""),
            Value::Date(time::macros::date!(2026 - 12 - 12)),
            Value::Datetime(time::macros::datetime!(2026-12-12 10:11:12.5)),
            Value::Time(time::Duration::seconds(-90)),
            Value::Json(json!({"a": [1, null]})),
        ]
    }

    #[test]
    fn into_json_matches_to_json() {
        let vals = sample_values();
        let row: Row = vals
            .iter()
            .enumerate()
            .map(|(i, v)| (format!("k{i}"), v.clone()))
            .collect();
        for out in [
            QueryOutput::Dicts(vec![row.clone(), Row::new()]),
            QueryOutput::Lists(vec![vals.clone(), Vec::new()]),
            QueryOutput::Pluck(vals.clone()),
            QueryOutput::Dicts(Vec::new()),
        ] {
            assert_eq!(out.clone().into_json(), out.to_json());
        }
    }

    #[test]
    fn mogrify_like_mysqlclient() {
        assert_eq!(
            mogrify(
                "SELECT `a?` FROM `tabX` WHERE `t` LIKE ? ESCAPE '!' AND `q` = ? AND `r` = ? AND `n` IS ?",
                &[
                    Value::from("it's \"x\"\n"),
                    Value::Int(3),
                    Value::Float(1000.5),
                    Value::Null
                ]
            ),
            "SELECT `a?` FROM `tabX` WHERE `t` LIKE 'it\\'s \\\"x\\\"\\n' ESCAPE '!' AND `q` = 3 AND `r` = 1000.5e0 AND `n` IS NULL"
        );
    }

    #[test]
    fn update_like_dict_update() {
        let mut r = Row::new();
        r.insert("name".into(), Value::from("a"));
        dict_update(&mut r, &json!({"x": 1, "name": "b"})).unwrap();
        assert_eq!(r["name"], Value::from("b"));
        assert_eq!(r["x"], Value::Int(1));
        dict_update(&mut r, &json!([["y", 2.5], "zz"])).unwrap();
        assert_eq!(r["y"], Value::Float(2.5));
        assert_eq!(r["z"], Value::from("z"));
        let msg = |u: Json| match dict_update(&mut Row::new(), &u) {
            Err(QueryError::Raise { exc, message }) => format!("{}: {message}", exc.name()),
            other => format!("{other:?}"),
        };
        assert_eq!(
            msg(json!("{\"x\":1}")),
            "ValueError: dictionary update sequence element #0 has length 1; 2 is required"
        );
        assert_eq!(msg(json!(5)), "TypeError: 'int' object is not iterable");
        assert_eq!(
            msg(json!([5])),
            "TypeError: cannot convert dictionary update sequence element #0 to a sequence"
        );
        assert_eq!(
            msg(json!([["a", 1, 2]])),
            "ValueError: dictionary update sequence element #0 has length 3; 2 is required"
        );
        assert_eq!(
            msg(json!([[["a"], 1]])),
            "TypeError: cannot use 'list' as a dict key (unhashable type: 'list')"
        );
    }

    /// Keys that are not str (S-QUERY-09, W14): `1 == True == 1.0` is one key (the first key object is kept), `None`
    /// and floats that are not whole are separate, str `"1"` differs from int `1`, a str that starts with `\0` stays
    /// one to one.
    #[test]
    fn update_non_str_key_like_python_dict() {
        let mut r = Row::new();
        r.insert("name".into(), Value::from("a"));
        dict_update(
            &mut r,
            &json!([
                [1, "x"],
                [true, "y"],
                [1.0, "z"],
                [null, "n"],
                [1.5, "f"],
                ["1", "s"]
            ]),
        )
        .unwrap();
        let keys: Vec<Json> = r
            .keys()
            .map(|k| py_key(k).unwrap_or_else(|| Json::String(k.clone())))
            .collect();
        assert_eq!(
            keys,
            vec![json!("name"), json!(1), json!(null), json!(1.5), json!("1")]
        );
        let vals: Vec<&Value> = r.values().collect();
        assert_eq!(vals[1], &Value::from("z"));
        dict_update(&mut r, &json!([[false, 0], ["\u{0}x", 1]])).unwrap();
        let last: Vec<Json> = r.keys().rev().take(2).filter_map(|k| py_key(k)).collect();
        assert_eq!(last, vec![json!("\u{0}x"), json!(false)]);
        assert_eq!(py_key("name"), None);
    }

    /// DEV-45 (K-G4-1, review G3 A-6, review G4 D-1): `user_limited` without unmask permission on `title` (Data) and
    /// `posting_date` (Date) of KT Simple. Upstream's name rule (`mask_dict_results`, `field_index_map`) still applies
    /// as it is; a field that refers to a masked column through an alias, a function, or the expansion of `*` (list) is
    /// masked too by its source column; a field without a masked column does not change.
    #[tokio::test]
    async fn source_column_mask_dev45() {
        use super::super::engine::{GetQuery, get_query};
        use super::super::env::FixedPermission;
        use super::super::perm::tests::kt_simple;
        use super::super::plan::{CondPlan, DocPlan, PermPlan, PermTable, PlanType};
        use super::super::testenv::TestEnv;
        use std::collections::HashMap;
        use std::sync::Arc;

        let permitted: Vec<String> = [
            "name",
            "owner",
            "creation",
            "modified",
            "modified_by",
            "docstatus",
            "idx",
            "title",
            "qty",
            "rate",
            "amount",
            "status",
            "posting_date",
            "user",
            "notes",
            "secret_note",
        ]
        .iter()
        .map(|s| (*s).to_owned())
        .collect();
        let masked = vec![
            MaskedField {
                fieldname: "title".into(),
                fieldtype: "Data".into(),
                options: None,
            },
            MaskedField {
                fieldname: "posting_date".into(),
                fieldtype: "Date".into(),
                options: None,
            },
        ];
        let plan = Arc::new(DocPlan {
            doctype: "KT Simple".into(),
            parenttype: None,
            ptype: PlanType::Read,
            has_permissions: true,
            permitted: permitted.clone(),
            filterable: permitted.clone(),
            permlevel_access: vec![Some(0)],
            readable: true,
            masked,
        });
        let mut docs = HashMap::new();
        docs.insert(
            ("KT Simple".to_owned(), None, Some(PlanType::Read)),
            plan.clone(),
        );
        docs.insert(("KT Simple".to_owned(), None, None), plan);
        let mut conds = HashMap::new();
        conds.insert(
            ("KT Simple".to_owned(), "tabKT Simple".to_owned()),
            CondPlan::Unrestricted,
        );
        let user = "user_limited@example.com";
        let fixed = FixedPermission {
            user: user.into(),
            plan: PermPlan {
                user: user.into(),
                doctype: "KT Simple".into(),
                parent_doctype: None,
                has_select: true,
                permission_doctype: "KT Simple".into(),
                permission_table: PermTable::Own,
                ptype: PlanType::Read,
                ignore_user_permissions: false,
                reference_doctype: None,
            },
            docs,
            conds,
        };
        let mut env = TestEnv::new(vec![kt_simple()]).fixed(fixed);
        let value_of = |label: &str| match label {
            "name" => Value::from("kt-simple-seed-1"),
            "qty" => Value::Int(3),
            l if l.contains("posting_date") || l == "d" => Value::from("2026-12-07"),
            _ => Value::from("rahasia"),
        };

        // (fields, SQL result column labels, expectation per label for dict and list)
        let cases: Vec<(Json, Vec<(&str, Value)>)> = vec![
            (
                json!(["name", "title", "qty"]),
                vec![
                    ("name", value_of("name")),
                    ("title", "XXXXXXXX".into()),
                    ("qty", Value::Int(3)),
                ],
            ),
            (
                json!(["name", "title as m"]),
                vec![("name", value_of("name")), ("m", "XXXXXXXX".into())],
            ),
            (json!(["name as title"]), vec![("title", "XXXXXXXX".into())]),
            (
                json!(["title as name", "qty"]),
                vec![("name", "XXXXXXXX".into()), ("qty", Value::Int(3))],
            ),
            (
                json!(["posting_date as d"]),
                vec![("d", "XX-XX-XXXX".into())],
            ),
            // Key = the name of another masked field: upstream's spec (Date), no double masking.
            (
                json!(["title as posting_date"]),
                vec![("posting_date", "XX-XX-XXXX".into())],
            ),
            // A function/operator on a masked column (`{"MAX": "title"}`) is rejected when the query is built since
            // K-M5-6 (`FieldCx::check_function_field`, test
            // `order::tests::masked_field_in_filter_order_group_k_m5_6`).
            (
                json!(["name", "qty"]),
                vec![("name", value_of("name")), ("qty", Value::Int(3))],
            ),
        ];
        for (fields, want) in cases {
            let gq = GetQuery::new("KT Simple", &fields);
            let q = get_query(&gq, &mut env).await.unwrap();
            let labels: Vec<String> = want.iter().map(|(l, _)| (*l).to_owned()).collect();
            let raw: Vec<Value> = labels.iter().map(|l| value_of(l)).collect();
            let expect: Vec<Value> = want.iter().map(|(_, v)| v.clone()).collect();
            // Dict.
            let mut row = crate::Row::default();
            for (l, v) in labels.iter().zip(&raw) {
                row.insert(l.clone(), v.clone());
            }
            let mut out = QueryOutput::Dicts(vec![row]);
            mask(&q, &mut out, &labels);
            let QueryOutput::Dicts(rows) = &out else {
                unreachable!()
            };
            let got: Vec<Value> = labels.iter().map(|l| rows[0][l.as_str()].clone()).collect();
            assert_eq!(got, expect, "dict {fields}");
            // List.
            let mut out = QueryOutput::Lists(vec![raw.clone()]);
            mask(&q, &mut out, &labels);
            let QueryOutput::Lists(rows) = &out else {
                unreachable!()
            };
            assert_eq!(rows[0], expect, "list {fields}");
        }

        // With permissions applied, the engine expands `*` to the permitted columns (`get_permitted_fields`);
        // the expanded columns `title` and `posting_date` are masked by name, an alias after them by its source.
        let fields = json!(["*", "title as m"]);
        let gq = GetQuery::new("KT Simple", &fields);
        let q = get_query(&gq, &mut env).await.unwrap();
        let labels: Vec<String> = q
            .ast()
            .select
            .iter()
            .map(|x| match (&x.alias, &x.term) {
                (Some(a), _) => a.clone(),
                (None, super::super::ast::Term::Col(c)) => c.name.clone(),
                _ => String::new(),
            })
            .collect();
        assert!(labels.iter().any(|l| l == "title") && labels.last().is_some_and(|l| l == "m"));
        let raw: Vec<Value> = labels.iter().map(|l| value_of(l)).collect();
        for dicts in [false, true] {
            let mut out = if dicts {
                let mut row = crate::Row::default();
                for (l, v) in labels.iter().zip(&raw) {
                    row.insert(l.clone(), v.clone());
                }
                QueryOutput::Dicts(vec![row])
            } else {
                QueryOutput::Lists(vec![raw.clone()])
            };
            mask(&q, &mut out, &labels);
            let got: Vec<Value> = match &out {
                QueryOutput::Dicts(rows) => {
                    labels.iter().map(|l| rows[0][l.as_str()].clone()).collect()
                }
                QueryOutput::Lists(rows) => rows[0].clone(),
                QueryOutput::Pluck(_) => unreachable!(),
            };
            for (k, l) in labels.iter().enumerate() {
                let want = match l.as_str() {
                    "title" | "m" => Value::from("XXXXXXXX"),
                    "posting_date" => Value::from("XX-XX-XXXX"),
                    _ => raw[k].clone(),
                };
                assert_eq!(got[k], want, "* column {l} (dict {dicts})");
            }
        }

        // Pluck (`mask_pluck_results`): aliased expression.
        let fields = json!(["title as m"]);
        let gq = GetQuery::new("KT Simple", &fields);
        let q = get_query(&gq, &mut env).await.unwrap();
        let mut out = QueryOutput::Pluck(vec![Value::from("rahasia")]);
        mask(&q, &mut out, &[]);
        let QueryOutput::Pluck(vals) = &out else {
            unreachable!()
        };
        assert_eq!(vals[0], Value::from("XXXXXXXX"));
    }

    #[test]
    fn result_columns_with_star() {
        use super::super::ast::{Column, Selected, Term};
        let col = |n: &str| Selected {
            term: Term::Col(Column {
                table: None,
                name: n.into(),
            }),
            alias: None,
        };
        let star = Selected {
            term: Term::Star(None),
            alias: None,
        };
        let f = vec![col("a"), star.clone(), col("b"), col("c")];
        assert_eq!(result_column(&f, 10, 0), Some(0));
        assert_eq!(result_column(&f, 10, 2), Some(8));
        assert_eq!(result_column(&f, 10, 3), Some(9));
        let f = vec![star.clone(), col("a"), star, col("b")];
        assert_eq!(result_column(&f, 10, 1), None);
        assert_eq!(result_column(&f, 10, 3), Some(9));
        assert_eq!(result_column(&[col("a")], 0, 0), None);
    }

    #[test]
    fn value_mask() {
        let f = |ft: &str, opt: Option<&str>| MaskedField {
            fieldname: "f".into(),
            fieldtype: ft.into(),
            options: opt.map(str::to_owned),
        };
        assert_eq!(
            mask_field_value(&f("Data", Some("Phone")), &Value::from("08123")),
            Value::from("081XXXXXX")
        );
        assert_eq!(
            mask_field_value(&f("Data", Some("Phone")), &Value::from("081")),
            Value::from("XXX")
        );
        assert_eq!(
            mask_field_value(&f("Data", Some("Email")), &Value::from("a@b.c@d")),
            Value::from("XXXXXX@b.c")
        );
        assert_eq!(
            mask_field_value(&f("Data", None), &Value::from("")),
            Value::from("")
        );
        assert_eq!(
            mask_field_value(&f("Int", None), &Value::Int(5)),
            Value::from("XXXXXXXX")
        );
        assert_eq!(
            mask_field_value(&f("Datetime", None), &Value::from("x")),
            Value::from("XX-XX-XXXX XX:XX")
        );
    }
}
