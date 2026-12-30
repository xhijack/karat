//! Desk CSV export (FR-DESK-4, stage S9): a CSV writer in the style of CPython 3.14's `csv` module (`Modules/_csv.c`:
//! `csv_writerow`, `join_append_data`) and `frappe/utils/csvutils.py` (`escape_formula_injection`, `UnicodeWriter`,
//! `to_csv`, `build_csv_response`), used by `handler.py:run_doc_method` `as_csv` (the `as_csv` part of S-HTTP-21), and
//! the CSV part of `frappe/desk/reportview.py:export_query`/`_export_query` (W7) with `frappe/desk/utils.py`
//! (`pop_csv_params`, `get_csv_bytes`, `apply_csv_decimal_sep`, `provide_binary_file`), `_restrict_to_names` on
//! `frappe/types/filter.py:Filters`, and the Access Log `core/doctype/access_log/access_log.py:make_access_log`.

use crate::search::translate::Translator;
use crate::xlsx;
use karat_core::busy::{MANY_ROWS, in_place};
use karat_core::pyrepr::{PyArg, py_repr};
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, Value};
use karat_db::query::{DatabaseQuery, ExecuteArgs, QueryOutput, py};
use karat_doc::DocState;
use karat_doc::serialize::{ValidDict, get_valid_dict};
use karat_http::{Args, MethodResult, MethodSpec, Registry};
use karat_perm::PermEnv;
use serde_json::{Map, Value as Json, json};
use time::{Date, Duration, PrimitiveDateTime};

/// The `csv.QUOTE_*` constants.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quoting {
    Minimal,
    All,
    NonNumeric,
    None,
    Strings,
    NotNull,
}

impl Quoting {
    /// `csv.writer(quoting=n)`: 0..5, otherwise `TypeError: bad "quoting" value`.
    pub fn from_int(n: i64) -> FrappeResult<Self> {
        Ok(match n {
            0 => Quoting::Minimal,
            1 => Quoting::All,
            2 => Quoting::NonNumeric,
            3 => Quoting::None,
            4 => Quoting::Strings,
            5 => Quoting::NotNull,
            _ => {
                return Err(FrappeError::new(
                    ExcType::TypeError,
                    "bad \"quoting\" value",
                ));
            }
        })
    }
}

/// One `writerow` cell by the kind of Python object.
#[derive(Debug, Clone, PartialEq)]
pub enum Field {
    /// `None`.
    None,
    /// A `PyNumber_Check` object (int, float, bool, Decimal) with the text `str(x)`.
    Num(String),
    /// `str`.
    Str(String),
    /// Another object (date, time, ...) with the text `str(x)`.
    Other(String),
}

/// `FORMULA_TRIGGER_CHARS` (`utils/csvutils.py`).
const FORMULA_TRIGGER_CHARS: [char; 6] = ['=', '+', '-', '@', '\t', '\r'];

/// `escape_formula_injection(value)`: a str that starts with a formula trigger character gets the prefix `'`.
pub fn escape_formula_injection(f: Field) -> Field {
    match f {
        Field::Str(s) if s.starts_with(FORMULA_TRIGGER_CHARS) => Field::Str(format!("'{s}")),
        other => other,
    }
}

/// CPython's `_csv.Error`. `ExcType` has no `_csv.Error` class yet (karat-core, request in handoff-s09), so
/// this path is fail-closed.
fn csv_error(msg: &str) -> FrappeError {
    // STUB S-DESK-03 (2, M7): `_csv.Error` (QUOTE_NONE that needs an escape, a record with one empty cell, a row that
    // is not iterable).
    FrappeError::not_implemented(format!("_csv.Error: {msg}"))
}

/// `csv.writer(StringIO(), delimiter=..., quoting=...)` with `quotechar='"'`, `doublequote=True`, without
/// `escapechar`, `lineterminator="\r\n"`.
#[derive(Debug)]
pub struct CsvWriter {
    delimiter: char,
    quoting: Quoting,
    out: String,
}

impl CsvWriter {
    pub fn new(delimiter: char, quoting: Quoting) -> Self {
        Self {
            delimiter,
            quoting,
            out: String::new(),
        }
    }

    /// `join_append_data`: copy the text, double `"`, mark for quoting if there is a delimiter/quote/CR/LF.
    fn append(&self, rec: &mut String, text: &str, mut quoted: bool) -> FrappeResult<()> {
        let mut body = String::with_capacity(text.len());
        for c in text.chars() {
            if c == self.delimiter || c == '"' || c == '\n' || c == '\r' {
                if self.quoting == Quoting::None {
                    return Err(csv_error("need to escape, but no escapechar set"));
                }
                if c == '"' {
                    body.push('"');
                }
                quoted = true;
            }
            body.push(c);
        }
        if quoted {
            rec.push('"');
            rec.push_str(&body);
            rec.push('"');
        } else {
            rec.push_str(&body);
        }
        Ok(())
    }

    /// `writer.writerow(row)`.
    pub fn writerow(&mut self, row: &[Field]) -> FrappeResult<()> {
        let mut rec = String::new();
        let mut null_field = false;
        for (i, field) in row.iter().enumerate() {
            if i > 0 {
                rec.push(self.delimiter);
            }
            let quoted = match self.quoting {
                Quoting::NonNumeric => !matches!(field, Field::Num(_)),
                Quoting::All => true,
                Quoting::Strings => matches!(field, Field::Str(_)),
                Quoting::NotNull => !matches!(field, Field::None),
                Quoting::Minimal | Quoting::None => false,
            };
            null_field = matches!(field, Field::None);
            let text = match field {
                Field::None => "",
                Field::Num(s) | Field::Str(s) | Field::Other(s) => s.as_str(),
            };
            self.append(&mut rec, text, quoted)?;
        }
        // A record with one empty unquoted cell is written `""` (or rejected for QUOTE_NONE/STRINGS/NOTNULL).
        if !row.is_empty() && rec.is_empty() {
            if self.quoting == Quoting::None
                || (null_field && matches!(self.quoting, Quoting::Strings | Quoting::NotNull))
            {
                return Err(csv_error("single empty field record must be quoted"));
            }
            rec.push_str("\"\"");
        }
        self.out.push_str(&rec);
        self.out.push_str("\r\n");
        Ok(())
    }

    pub fn into_string(self) -> String {
        self.out
    }
}

/// Python type name of a JSON value (error messages).
fn py_type(v: &Json) -> &'static str {
    karat_db::query::py::type_name(v)
}

/// Python iteration over a JSON value (`for x in v`): list -> elements, dict -> keys, str -> characters.
fn py_iter(v: &Json) -> Option<Vec<Json>> {
    match v {
        Json::Array(items) => Some(items.clone()),
        Json::Object(m) => Some(m.keys().map(|k| Json::String(k.clone())).collect()),
        Json::String(s) => Some(s.chars().map(|c| Json::String(c.to_string())).collect()),
        _ => None,
    }
}

/// `writerow` cell from the JSON value of a method result (`None`, number, bool, str). A list/dict inside a cell
/// (`str(x)` = Python repr) is not replicated.
fn json_field(v: &Json) -> FrappeResult<Field> {
    Ok(match v {
        Json::Null => Field::None,
        Json::Bool(b) => Field::Num(if *b { "True" } else { "False" }.to_owned()),
        Json::Number(n) => Field::Num(match n.as_f64() {
            Some(f) if n.is_f64() => karat_core::pyrepr::py_float_repr(f),
            _ => n.to_string(),
        }),
        Json::String(s) => Field::Str(s.clone()),
        Json::Array(_) | Json::Object(_) => {
            // STUB S-DESK-03 (2, M7): `str(list/dict)` (Python repr) as an `as_csv` CSV cell.
            return Err(FrappeError::not_implemented(
                "csvutils.to_csv list/dict cell",
            ));
        }
    })
}

/// `csvutils.to_csv(data)`: `UnicodeWriter` (QUOTE_NONNUMERIC) per row `for row in data`, every cell through
/// `escape_formula_injection`. Data/a row that is not iterable: `TypeError`/`_csv.Error` like CPython.
pub fn to_csv(data: &Json) -> FrappeResult<String> {
    let Some(rows) = py_iter(data) else {
        return Err(FrappeError::new(
            ExcType::TypeError,
            format!("'{}' object is not iterable", py_type(data)),
        ));
    };
    let mut w = CsvWriter::new(',', Quoting::NonNumeric);
    for row in rows {
        let Some(cells) = py_iter(&row) else {
            return Err(csv_error(&format!(
                "iterable expected, not {}",
                py_type(&row)
            )));
        };
        let fields = cells
            .iter()
            .map(|c| json_field(c).map(escape_formula_injection))
            .collect::<FrappeResult<Vec<_>>>()?;
        w.writerow(&fields)?;
    }
    Ok(w.into_string())
}

// ---------------------------------------------------------------------------------------------------------------
// export_query (W7).

/// `cstr(x)` of a JSON form value (`None` -> `""`, str as it is, otherwise Python's `str(x)`).
fn cstr_json(v: &Json) -> String {
    match v {
        Json::Null => String::new(),
        other => py::str_of(other),
    }
}

/// Python's `int(x)` of a form value (`int(form_params.pop("export_in_background", 0))`).
pub(crate) fn py_int(v: &Json) -> FrappeResult<i64> {
    match v {
        Json::Bool(b) => Ok(i64::from(*b)),
        Json::Number(n) => Ok(n
            .as_i64()
            .or_else(|| n.as_f64().map(|f| f.trunc() as i64))
            .unwrap_or(0)),
        Json::String(s) => karat_core::pystr::py_int_str(s).ok_or_else(|| {
            FrappeError::new(
                ExcType::ValueError,
                format!(
                    "invalid literal for int() with base 10: {}",
                    karat_core::pyrepr::py_repr_str(s)
                ),
            )
        }),
        other => Err(FrappeError::new(
            ExcType::TypeError,
            format!(
                "int() argument must be a string, a bytes-like object or a real number, not '{}'",
                py::type_name(other)
            ),
        )),
    }
}

/// `pop_csv_params(form_dict)` and the validation of `csv.writer(delimiter=..., quoting=...)`.
struct CsvParams {
    delimiter: char,
    quoting: Quoting,
    decimal_sep: String,
}

pub(crate) fn pop_csv_params(form: &mut Map<String, Json>) -> FrappeResult<(char, i64, String)> {
    let d = form
        .shift_remove("csv_delimiter")
        .unwrap_or_else(|| json!(","));
    // `cstr(...)[0]`.
    let delimiter = cstr_json(&d)
        .chars()
        .next()
        .ok_or_else(|| FrappeError::new(ExcType::IndexError, "string index out of range"))?;
    let q = form.shift_remove("csv_quoting").unwrap_or_else(|| json!(2));
    let quoting = karat_core::pystr::cint(&q);
    let sep = form
        .shift_remove("csv_decimal_sep")
        .unwrap_or_else(|| json!("."));
    Ok((delimiter, quoting, cstr_json(&sep)))
}

/// Normalised `FilterTuple` value: `(doctype, fieldname, operator, value)`.
#[derive(Debug, Clone, PartialEq)]
struct FilterTuple {
    doctype: String,
    fieldname: String,
    operator: String,
    value: Json,
    /// `value` is a tuple (`tuple(_type_narrow(v) for v in value)`).
    is_tuple: bool,
}

/// Error of the `Filters`/`FilterTuple` path (a `ValueError` with a long message that holds the repr of the input):
/// fail-closed.
fn filters_error(what: &str) -> FrappeError {
    // STUB S-DESK-03 (2, M7): the `ValueError` message of `Filters`/`FilterTuple` (`types/filter.py`) for invalid
    // input.
    FrappeError::not_implemented(format!("export_query Filters: {what}"))
}

/// `_type_narrow(v)`: bool -> int; str/int/float/None stay; otherwise `ValueError`.
fn type_narrow(v: &Json) -> FrappeResult<Json> {
    match v {
        Json::Bool(b) => Ok(json!(i64::from(*b))),
        Json::Array(_) | Json::Object(_) => Err(filters_error("value is not an _InputValue")),
        other => Ok(other.clone()),
    }
}

impl FilterTuple {
    /// `FilterTuple.__new__(doctype=..., fieldname=..., operator=..., value=...)`.
    fn new(doctype: &Json, fieldname: &Json, operator: &Json, value: &Json) -> FrappeResult<Self> {
        let (Json::String(dt), Json::String(f), Json::String(op)) = (doctype, fieldname, operator)
        else {
            return Err(filters_error("doctype/fieldname/operator is not a str"));
        };
        let mut value = value.clone();
        if (op == "in" || op == "not in")
            && let Json::String(s) = &value
        {
            // Only a list is used: other JSON text (`3`, `NaN`, numbers outside 64 bits) is split on commas as it is.
            let is_list = s
                .trim_start_matches([' ', '\t', '\n', '\r'])
                .starts_with('[');
            let parsed = is_list.then(|| karat_meta::user_settings::json_loads_if_json(s));
            value = match parsed.transpose()?.flatten() {
                Some(Json::Array(items)) => Json::Array(items),
                _ => Json::Array(s.split(',').map(|p| json!(p)).collect()),
            };
        }
        let (value, is_tuple) = match &value {
            Json::Array(items) => (
                Json::Array(items.iter().map(type_narrow).collect::<FrappeResult<_>>()?),
                true,
            ),
            // `tuple(... for v in dict)`: key dict.
            Json::Object(m) => (Json::Array(m.keys().map(|k| json!(k)).collect()), true),
            other => (type_narrow(other)?, false),
        };
        Ok(Self {
            doctype: dt.clone(),
            fieldname: f.clone(),
            operator: op.clone(),
            value,
            is_tuple,
        })
    }

    /// `FilterTuple(seq, doctype=doctype)`: 2, 3, 4, or 5 elements.
    fn from_seq(items: &[Json], doctype: &str) -> FrappeResult<Self> {
        let dt = json!(doctype);
        let eq = json!("=");
        match items {
            [f, v] => Self::new(&dt, f, &eq, v),
            [f, op, v] => Self::new(&dt, f, op, v),
            [d, f, op, v] | [d, f, op, v, _] => Self::new(d, f, op, v),
            _ => Err(filters_error("filter tuple length")),
        }
    }

    /// `str(FilterTuple)`: `<doctype>.fieldname op 'value'` (repr for anything other than str).
    fn py_str(&self) -> String {
        let value = match &self.value {
            Json::String(s) if !self.is_tuple => format!("'{s}'"),
            Json::Array(items) if self.is_tuple => {
                py_repr(&PyArg::Tuple(items.iter().map(PyArg::from_json).collect()))
            }
            other => py_repr(&PyArg::from_json(other)),
        };
        format!(
            "<{}>.{} {} {value}",
            self.doctype, self.fieldname, self.operator
        )
    }

    fn to_json(&self) -> Json {
        json!([self.doctype, self.fieldname, self.operator, self.value])
    }
}

/// `frappe.types.filter.Filters`: a list of `FilterTuple`.
#[derive(Debug, Clone, Default, PartialEq)]
struct Filters(Vec<FilterTuple>);

impl Filters {
    /// `Filters.append(value, doctype)`.
    fn append(&mut self, value: &Json, doctype: &str) -> FrappeResult<()> {
        match value {
            Json::Object(m) => {
                for (k, v) in m {
                    let k = json!(k);
                    let ft = match v {
                        Json::Array(items) => {
                            let (Some(op), Some(val)) = (items.first(), items.get(1)) else {
                                return Err(filters_error("short (operator, value) tuple"));
                            };
                            FilterTuple::new(&json!(doctype), &k, op, val)?
                        }
                        Json::Object(_) => return Err(filters_error("dict mapping value")),
                        other => FilterTuple::new(&json!(doctype), &k, &json!("="), other)?,
                    };
                    self.0.push(ft);
                }
                Ok(())
            }
            Json::Array(items) => {
                self.0.push(FilterTuple::from_seq(items, doctype)?);
                Ok(())
            }
            _ => Err(filters_error("filter element is not a list/dict")),
        }
    }

    /// `Filters(s, doctype=doctype)` (one positional argument), then `optimize()`.
    fn build(s: &Json, doctype: &str) -> FrappeResult<Self> {
        let mut out = Self::default();
        match s {
            Json::Object(m) if m.is_empty() => return Ok(out),
            Json::Object(_) => out.append(s, doctype)?,
            Json::Array(items) if items.is_empty() => return Ok(out),
            Json::Array(items) => {
                if matches!(items.first(), Some(Json::Array(_) | Json::Object(_))) {
                    for item in items {
                        out.append(item, doctype)?;
                    }
                } else {
                    out.append(s, doctype)?;
                }
            }
            _ => return Err(filters_error("filters is not a list/dict")),
        }
        if !out.0.is_empty() {
            out.optimize();
        }
        Ok(out)
    }

    /// `Filters(<Filters>, doctype)`: the FilterTuples are copied, then `optimize()`.
    fn rebuild(&self) -> Self {
        let mut out = self.clone();
        if !out.0.is_empty() {
            out.optimize();
        }
        out
    }

    /// `optimize()`: a stable sort by `(doctype, fieldname, operator == "=")`, then a run of consecutive `=` is merged
    /// into one `=` (one value) or `in` (a tuple of values).
    fn optimize(&mut self) {
        let mut items = std::mem::take(&mut self.0);
        items.sort_by(|a, b| {
            (&a.doctype, &a.fieldname, a.operator == "=").cmp(&(
                &b.doctype,
                &b.fieldname,
                b.operator == "=",
            ))
        });
        let mut out: Vec<FilterTuple> = Vec::with_capacity(items.len());
        let mut i = 0;
        while i < items.len() {
            let key = (
                &items[i].doctype,
                &items[i].fieldname,
                items[i].operator == "=",
            );
            let mut j = i + 1;
            while j < items.len()
                && (
                    &items[j].doctype,
                    &items[j].fieldname,
                    items[j].operator == "=",
                ) == key
            {
                j += 1;
            }
            if !key.2 {
                out.extend(items[i..j].iter().cloned());
            } else {
                let values: Vec<Json> = items[i..j].iter().map(|f| f.value.clone()).collect();
                let mut ft = items[i].clone();
                if values.len() > 1 {
                    ft.operator = "in".into();
                    ft.value = Json::Array(values);
                    ft.is_tuple = true;
                }
                out.push(ft);
            }
            i = j;
        }
        self.0 = out;
    }

    /// `str(Filters)`.
    fn py_str(&self) -> String {
        if self.0.is_empty() {
            return "Filters()".into();
        }
        let body: Vec<String> = self.0.iter().map(|f| format!("  {}", f.py_str())).collect();
        format!("Filters(\n{}\n)", body.join("\n"))
    }

    fn to_json(&self) -> Json {
        Json::Array(self.0.iter().map(FilterTuple::to_json).collect())
    }
}

/// `form_params["filters"]`: an ordinary JSON value or the `Filters` object from `_restrict_to_names`.
enum FormFilters {
    Plain(Json),
    Typed(Filters),
}

/// `_restrict_to_names(form_params, doctype, names)`.
fn restrict_to_names(
    current: &FormFilters,
    doctype: &str,
    names: &Json,
) -> FrappeResult<FormFilters> {
    let mut filters = match current {
        FormFilters::Plain(j) if !py::truthy(j) => Filters::default(),
        FormFilters::Plain(j) => Filters::build(j, doctype)?,
        FormFilters::Typed(f) => f.rebuild(),
    };
    filters.append(&json!(["name", "in", names]), doctype)?;
    Ok(FormFilters::Typed(filters))
}

/// `make_access_log(doctype=..., document=..., file_type=..., report_name=..., filters=...)`: Access Log through
/// `Document.deferred_insert` (`filters`: `cstr(filters) or None`).
pub(crate) async fn make_access_log(
    ctx: &mut Ctx,
    doctype: &str,
    document: Option<&str>,
    file_type: &Json,
    report_name: &Json,
    filters: Option<String>,
) -> FrappeResult<()> {
    let mut values = indexmap::IndexMap::new();
    values.insert("doctype".into(), Value::from("Access Log"));
    values.insert("user".into(), Value::from(ctx.user.as_str()));
    values.insert("export_from".into(), Value::from(doctype));
    let document = document.map_or(Value::Null, Value::from);
    values.insert("reference_document".into(), document);
    values.insert("file_type".into(), karat_doc::pyval::from_json(file_type));
    values.insert(
        "report_name".into(),
        karat_doc::pyval::from_json(report_name),
    );
    values.insert("page".into(), Value::Null);
    values.insert("method".into(), Value::Null);
    values.insert(
        "filters".into(),
        filters
            .filter(|f| !f.is_empty())
            .map_or(Value::Null, Value::Str),
    );
    values.insert("columns".into(), Value::Null);
    let mut st = DocState::from_values(ctx, "Access Log", values).await?;
    let now = karat_doc::defaults::now_str(ctx)?;
    st.doc.set("modified", Value::Str(now.clone()));
    st.doc.set("modified_by", Value::from(ctx.user.as_str()));
    st.doc.set("creation", Value::Str(now));
    st.doc.set("owner", Value::from(ctx.user.as_str()));
    let dict = get_valid_dict(
        &st.doc,
        st.meta(),
        ValidDict {
            convert_dates_to_str: true,
            ignore_virtual: true,
            ..ValidDict::default()
        },
    )?;
    let record: Map<String, Json> = dict.into_iter().map(|(k, v)| (k, v.to_json())).collect();
    crate::deferred_insert::deferred_insert(ctx, "Access Log", &Json::Object(record)).await
}

/// `frappe.permissions.can_export(doctype, is_owner=...)` for the session user.
pub(crate) async fn can_export(ctx: &mut Ctx, doctype: &str, is_owner: bool) -> FrappeResult<bool> {
    let user = ctx.user.clone();
    let roles = karat_perm::roles::get_roles(ctx, &user).await?;
    if roles.iter().any(|r| r == "System Manager") {
        return Ok(true);
    }
    let perms = karat_perm::role::get_role_permissions_for(ctx, doctype, &user, is_owner).await?;
    let if_owner = perms
        .if_owner
        .as_ref()
        .and_then(|m| m.get("export").copied())
        .unwrap_or(0);
    Ok(perms.has("export") || if_owner != 0)
}

/// One `get_field_info` column for the export.
#[derive(Default)]
struct ExportField {
    fieldname: String,
    label: String,
    fieldtype: String,
    options: String,
    /// Its values go through `_()` if `translate_values`.
    translatable: bool,
    hide_days: bool,
}

/// `get_field_info(fields, parent_doctype)` (labels) and `df` for `handle_duration_fieldtype_values`.
async fn export_field_info(
    ctx: &mut Ctx,
    tr: &Translator,
    fields: &[Json],
    parent: &str,
) -> FrappeResult<Vec<ExportField>> {
    let mut out = Vec::with_capacity(fields.len());
    for field in fields {
        let parsed = match field {
            Json::String(f) => crate::reportview::parse_field(f),
            Json::Object(_) => None,
            other => {
                return Err(FrappeError::new(
                    ExcType::AttributeError,
                    format!("'{}' object has no attribute 'split'", py::type_name(other)),
                ));
            }
        };
        let (doctype, fieldname) = match parsed {
            Some((dt, f)) => (dt.filter(|d| !d.is_empty()), f),
            None => {
                let f = match field {
                    Json::Object(m) => m
                        .keys()
                        .find(|k| *k != "as")
                        .cloned()
                        .ok_or_else(|| FrappeError::new(ExcType::Exception, "StopIteration"))?,
                    Json::String(f) => f.split('(').next().unwrap_or_default().to_owned(),
                    _ => String::new(),
                };
                (None, py_capitalize(&f))
            }
        };
        let doctype = doctype.unwrap_or_else(|| parent.to_owned());
        if doctype == parent && fieldname == "name" {
            out.push(ExportField {
                label: tr.tr_context("ID", "Label of name column in report"),
                fieldname,
                fieldtype: "Data".into(),
                translatable: true,
                ..ExportField::default()
            });
            continue;
        }
        let meta = karat_meta::get_meta(ctx, &doctype).await?;
        let mut info = if let Some(df) = meta.get_field(&fieldname) {
            let label = match df.get("label") {
                Some(Value::Str(l)) if !l.is_empty() => tr.tr(l),
                _ => default_label(df.fieldname().unwrap_or_default()),
            };
            let options = df.options().map(str::to_owned);
            let mut translatable = df.truthy("translatable");
            if df.fieldtype() == "Link"
                && let Some(o) = options.as_deref().filter(|o| !o.is_empty())
            {
                translatable |= karat_meta::get_meta(ctx, o)
                    .await?
                    .truthy("translated_doctype");
            }
            ExportField {
                fieldname,
                label,
                fieldtype: df.fieldtype().to_owned(),
                options: options.unwrap_or_default(),
                translatable,
                hide_days: df.truthy("hide_days"),
            }
        } else if let Some(df) = karat_core::model::get_default_df(&fieldname) {
            // Empty `df.label`: `meta.get_label(fieldname)` (DEFAULT_FIELD_LABELS or "No Label").
            let mut translatable = false;
            if df.fieldtype == "Link"
                && let Some(o) = df.options.filter(|o| !o.is_empty())
            {
                translatable = karat_meta::get_meta(ctx, o)
                    .await?
                    .truthy("translated_doctype");
            }
            ExportField {
                label: default_label(&df.fieldname),
                fieldname,
                fieldtype: df.fieldtype.to_owned(),
                options: df.options.unwrap_or_default().to_owned(),
                translatable,
                ..ExportField::default()
            }
        } else {
            ExportField {
                label: tr.tr(&karat_perm::user_perm::unscrub(&fieldname)),
                fieldname,
                fieldtype: "Data".into(),
                ..ExportField::default()
            }
        };
        if doctype != parent {
            info.label = format!("{} ({})", info.label, tr.tr(&doctype));
        }
        out.push(info);
    }
    Ok(out)
}

/// `Meta.get_label(fieldname)` for a field without a df: `DEFAULT_FIELD_LABELS` or `"No Label"`.
fn default_label(fieldname: &str) -> String {
    karat_core::model::DEFAULT_FIELD_LABELS
        .iter()
        .find(|(f, _)| *f == fieldname)
        .map_or_else(|| "No Label".to_owned(), |(_, l)| (*l).to_owned())
}

/// `str.capitalize()`.
fn py_capitalize(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(first) => first
            .to_uppercase()
            .chain(chars.as_str().to_lowercase().chars())
            .collect(),
        None => String::new(),
    }
}

/// Export data cell (the Python value in `data`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Cell {
    Int(i64),
    Float(f64),
    Str(String),
    None,
    Date(Date),
    Datetime(PrimitiveDateTime),
    /// `timedelta`.
    Time(Duration),
}

impl Cell {
    pub(crate) fn from_value(v: &Value) -> FrappeResult<Self> {
        Ok(match v {
            Value::Null | Value::Json(Json::Null) => Cell::None,
            Value::Int(i) => Cell::Int(*i),
            Value::Float(f) => Cell::Float(*f),
            Value::Str(s) | Value::Json(Json::String(s)) => Cell::Str(s.clone()),
            Value::Json(Json::Bool(b)) => Cell::Int(i64::from(*b)),
            Value::Date(d) => Cell::Date(*d),
            Value::Datetime(dt) => Cell::Datetime(*dt),
            Value::Time(t) => Cell::Time(*t),
            Value::Json(_) => {
                // STUB S-DESK-03 (2, M7): a JSON number/list/dict cell from a DB column (not an ordinary MariaDB column
                // value).
                return Err(FrappeError::not_implemented(
                    "export_query JSON cell is not text",
                ));
            }
        })
    }

    fn truthy(&self) -> bool {
        match self {
            Cell::Int(i) => *i != 0,
            Cell::Float(f) => *f != 0.0,
            Cell::Str(s) => !s.is_empty(),
            Cell::Time(t) => !t.is_zero(),
            Cell::Date(_) | Cell::Datetime(_) => true,
            Cell::None => false,
        }
    }

    /// `str(x)`; None becomes empty text.
    pub(crate) fn into_text(self) -> String {
        match self {
            Cell::None => String::new(),
            Cell::Int(i) => i.to_string(),
            Cell::Float(f) => karat_core::pyrepr::py_float_repr(f),
            Cell::Str(s) => s,
            Cell::Date(d) => karat_doc::pyval::cstr(&Value::Date(d)),
            Cell::Datetime(dt) => karat_doc::pyval::cstr(&Value::Datetime(dt)),
            // `str(timedelta)`, not its JSON form (`format_timedelta`).
            Cell::Time(t) => karat_doc::serialize::py_str_timedelta(t),
        }
    }
}

/// `append_totals_row(data)`: the sum per number column, the first column is `"Total"` if it is not a number.
fn append_totals_row(data: &mut Vec<Vec<Cell>>) {
    let Some(width) = data.first().map(Vec::len) else {
        return;
    };
    let mut totals = vec![Cell::Str(String::new()); width];
    for row in data.iter() {
        for (i, c) in row.iter().enumerate().take(width) {
            let acc = &mut totals[i];
            *acc = match (&*acc, c) {
                (Cell::Int(a), Cell::Int(b)) => Cell::Int(a.saturating_add(*b)),
                (Cell::Int(a), Cell::Float(b)) => Cell::Float(*a as f64 + b),
                (Cell::Float(a), Cell::Int(b)) => Cell::Float(a + *b as f64),
                (Cell::Float(a), Cell::Float(b)) => Cell::Float(a + b),
                // `(totals[i] or 0) + row[i]` with `totals[i] == ""`.
                (_, Cell::Int(b)) => Cell::Int(*b),
                (_, Cell::Float(b)) => Cell::Float(*b),
                (other, _) => other.clone(),
            };
        }
    }
    if !matches!(totals.first(), Some(Cell::Int(_) | Cell::Float(_))) {
        totals[0] = Cell::Str("Total".into());
    }
    data.push(totals);
}

/// `xlsxutils.handle_html`: an HTML cell becomes one line of markdown text, or stays its original text if it is
/// unreadable.
pub(crate) fn handle_html(s: String) -> FrappeResult<String> {
    if !s.contains('<') || !s.contains('>') {
        return Ok(s);
    }
    let text = karat_core::html::html_to_markdown(&karat_core::html::unescape_html(&s))?;
    Ok(text.map_or(s, |text| {
        text.replace("  \n", ", ")
            .replace('\n', " ")
            .replace("# ", ", ")
    }))
}

/// `writerow` cell (`escape_formula_injection`, then `apply_csv_decimal_sep`).
pub(crate) fn csv_field(c: Cell, decimal_sep: &str) -> Field {
    let f = match c {
        Cell::None => Field::None,
        Cell::Float(_) => {
            let s = c.into_text();
            // `get_csv_bytes`: `if decimal_sep:` (an empty string is falsy, so a no-op), then
            // `apply_csv_decimal_sep`: `if decimal_sep == ".": return data` (review G3 A-1).
            if !decimal_sep.is_empty() && decimal_sep != "." {
                // `str(value).replace(".", decimal_sep, 1)`: becomes str.
                return Field::Str(s.replacen('.', decimal_sep, 1));
            }
            Field::Num(s)
        }
        Cell::Int(_) => Field::Num(c.into_text()),
        Cell::Str(s) => Field::Str(s),
        other => Field::Other(other.into_text()),
    };
    escape_formula_injection(f)
}

/// `_reorder_by_visible_names(ret, fields, doctype, visible_names)`.
fn reorder_by_visible_names(
    ret: Vec<Vec<Value>>,
    fields: &[Json],
    doctype: &str,
    visible: &[Json],
) -> Vec<Vec<Value>> {
    let name_field = format!("`tab{doctype}`.`name`");
    let Some(idx) = fields
        .iter()
        .position(|f| matches!(f, Json::String(s) if *s == name_field || s == "name"))
    else {
        return ret;
    };
    let mut groups: Vec<(Json, std::collections::VecDeque<Vec<Value>>)> = Vec::new();
    for row in ret {
        let key = row.get(idx).map_or(Json::Null, Value::to_json);
        match groups.iter_mut().find(|(k, _)| *k == key) {
            Some((_, g)) => g.push_back(row),
            None => groups.push((key, std::collections::VecDeque::from([row]))),
        }
    }
    let mut out = Vec::new();
    for name in visible {
        if let Some((_, g)) = groups.iter_mut().find(|(k, _)| k == name)
            && let Some(row) = g.pop_front()
        {
            out.push(row);
        }
    }
    out
}

/// `@frappe.whitelist() @frappe.read_only() def export_query()` (`frappe/desk/reportview.py` 458-492) and
/// the CSV part of `_export_query` (510-619).
fn export_query<'a>(ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let mut form = crate::reportview::get_form_params(ctx).await?;
        form.insert("limit_page_length".into(), Json::Null);
        form.insert("as_list".into(), Json::Bool(true));
        let (delimiter, quoting, decimal_sep) = pop_csv_params(&mut form)?;
        form.shift_remove("with_link_titles");
        let bg = form
            .shift_remove("export_in_background")
            .map_or(Ok(0), |v| py_int(&v))?;
        if bg != 0 {
            // STUB S-DESK-03 (1, U4b): `export_in_background` (job `run_report_view_export_job`, email + File).
            return Err(ctx.not_implemented("export_query export_in_background"));
        }
        export_list(ctx, form, delimiter, quoting, decimal_sep).await
    })
}

async fn export_list(
    ctx: &mut Ctx,
    mut form: Map<String, Json>,
    delimiter: char,
    quoting: i64,
    decimal_sep: String,
) -> MethodResult {
    let doctype = match form.shift_remove("doctype") {
        Some(Json::String(d)) => d,
        None => return Err(FrappeError::new(ExcType::KeyError, "'doctype'")),
        Some(_) => {
            // STUB S-DESK-03 (2, M7): `export_query` with a `doctype` that is not str.
            return Err(ctx.not_implemented("export_query doctype is not a str"));
        }
    };
    let owner_field = format!("`tab{doctype}`.`owner`");
    // `if isinstance(form_params["fields"], list)`: a missing key → `KeyError` before `make_access_log`
    // (`reportview.py:_export_query`; review G3 A-3). `get_form_params` never adds the key `fields`.
    match form.get_mut("fields") {
        Some(Json::Array(fields)) => fields.push(Json::String(owner_field)),
        None => return Err(FrappeError::new(ExcType::KeyError, "'fields'")),
        Some(_) => {}
    }
    let Some(file_format_type) = form.shift_remove("file_format_type") else {
        return Err(FrappeError::new(ExcType::KeyError, "'file_format_type'"));
    };
    let title = form.shift_remove("title").unwrap_or_else(|| json!(doctype));
    let add_totals_row = form.shift_remove("add_totals_row") == Some(json!("1"));
    let translate_values = form.shift_remove("translate_values") == Some(json!("1"));
    let visible_names = match form.shift_remove("visible_names") {
        Some(Json::String(s)) => Some(karat_core::json::parse_json(&Json::String(s))?),
        other => other,
    };
    let visible_names = match visible_names {
        Some(Json::Array(v)) if !v.is_empty() => Some(v),
        _ => None,
    };
    let mut filters = FormFilters::Plain(form.get("filters").cloned().unwrap_or(Json::Null));
    if let Some(selection) = form.shift_remove("selected_items").filter(py::truthy) {
        let names = karat_core::json::parse_json(&selection)?;
        filters = restrict_to_names(&filters, &doctype, &names)?;
    }
    if let Some(names) = &visible_names {
        filters = restrict_to_names(&filters, &doctype, &Json::Array(names.clone()))?;
        form.insert("order_by".into(), Json::Null);
        form.shift_remove("page_length");
        form.shift_remove("limit_page_length");
        form.shift_remove("start");
    }
    let filters_str = match &filters {
        FormFilters::Plain(Json::Null) => None,
        FormFilters::Plain(j) => Some(cstr_json(j)),
        FormFilters::Typed(f) => Some(f.py_str()),
    };
    if let FormFilters::Typed(f) = &filters {
        form.insert("filters".into(), f.to_json());
    }
    let report_name = form.get("report_name").cloned().unwrap_or(Json::Null);
    make_access_log(
        ctx,
        &doctype,
        None,
        &file_format_type,
        &report_name,
        filters_str,
    )
    .await?;

    // `DatabaseQuery(doctype).execute(**form_params)`; `db_query.fields` = the `fields` argument (or `["name"]`).
    let db_fields: Vec<Json> = match form.get("fields") {
        Some(Json::Array(f)) if !f.is_empty() => f.clone(),
        // `fields: null` (the key exists): `DatabaseQuery.execute(fields=None)` → `["name"]`.
        Some(Json::Array(_)) | None | Some(Json::Null) => vec![json!("name")],
        Some(_) => {
            // STUB S-DESK-03 (2, M7): `fields` that is not a list (str with commas/dict swapped with filters) in
            // `export_query`.
            return Err(ctx.not_implemented("export_query fields is not a list"));
        }
    };
    let args = ExecuteArgs::from_kwargs(form)?;
    let mut log = Vec::new();
    let res = DatabaseQuery { doctype: &doctype }
        .execute(&mut PermEnv::new(ctx, None), &args, &mut log)
        .await;
    ctx.debug_log.extend(log);
    let mut ret = match res? {
        QueryOutput::Lists(rows) => rows,
        QueryOutput::Dicts(rows) => rows
            .into_iter()
            .map(|r| r.into_iter().map(|(_, v)| v).collect())
            .collect(),
        QueryOutput::Pluck(vals) => vals.into_iter().map(|v| vec![v]).collect(),
    };
    if let Some(names) = &visible_names {
        ret = reorder_by_visible_names(ret, &db_fields, &doctype, names);
    }
    // `raise frappe.PermissionError(...)` (without msgprint, so without `_server_messages`).
    if !can_export(ctx, &doctype, false).await? {
        let msg = format!("You are not allowed to export {doctype} doctype");
        if can_export(ctx, &doctype, true).await? {
            let user = Value::from(ctx.user.as_str());
            if ret.iter().any(|row| row.last() != Some(&user)) {
                return Err(FrappeError::new(ExcType::PermissionError, msg));
            }
        } else {
            return Err(FrappeError::new(ExcType::PermissionError, msg));
        }
    }
    let mut rows: Vec<Vec<Cell>> = ret
        .into_iter()
        .map(|r| r.iter().map(Cell::from_value).collect::<FrappeResult<_>>())
        .collect::<FrappeResult<_>>()?;
    if add_totals_row {
        append_totals_row(&mut rows);
    }
    let tr = Translator::load(ctx, "reportview.export_query").await?;
    let infos = export_field_info(ctx, &tr, &db_fields, &doctype).await?;
    if translate_values && ctx.lang != "en" {
        for row in &mut rows {
            for (cell, _) in row.iter_mut().zip(&infos).filter(|(_, i)| i.translatable) {
                if let Cell::Str(text) = cell {
                    *text = tr.tr(text);
                }
            }
        }
    }
    let mut data: Vec<Vec<Cell>> = Vec::with_capacity(rows.len() + 1);
    let mut header = vec![Cell::Str(tr.tr("Sr"))];
    header.extend(infos.iter().map(|i| Cell::Str(i.label.clone())));
    data.push(header);
    for (i, row) in rows.into_iter().enumerate() {
        let mut r = Vec::with_capacity(row.len() + 1);
        r.push(Cell::Int(
            i64::try_from(i).unwrap_or(i64::MAX).saturating_add(1),
        ));
        r.extend(row);
        data.push(r);
    }
    // `handle_duration_fieldtype_values(doctype, data, db_query.fields)`.
    for (k, field) in db_fields.iter().enumerate() {
        let Json::String(f) = field else { continue };
        if crate::reportview::parse_field(f).is_none() {
            continue;
        }
        let Some(info) = infos.get(k) else { continue };
        if info.fieldtype != "Duration" {
            continue;
        }
        // `index = fields.index(field) + 1` (first occurrence).
        let first = db_fields.iter().position(|x| x == field).unwrap_or(k);
        let hide_days = infos.get(first).is_some_and(|i| i.hide_days);
        for row in data.iter_mut().skip(1) {
            if let Some(cell) = row.get_mut(first + 1)
                && cell.truthy()
            {
                let secs = match cell {
                    Cell::Int(i) => *i,
                    Cell::Float(f) => f.trunc() as i64,
                    Cell::Str(s) => karat_core::pystr::cint_str(s),
                    _ => 0,
                };
                *cell = Cell::Str(karat_doc::format::format_duration(secs, hide_days));
            }
        }
    }
    let (extension, content) = match file_format_type.as_str() {
        Some("CSV") => {
            let q = Quoting::from_int(quoting)?;
            if matches!(delimiter, '"' | '\r' | '\n') {
                // STUB S-DESK-03 (2, M7): dialect validation of `csv.writer` (delimiter equal to quotechar or a
                // newline).
                return Err(ctx.not_implemented("export_query invalid csv_delimiter"));
            }
            let params = CsvParams {
                delimiter,
                quoting: q,
                decimal_sep,
            };
            let write = karat_core::html::same_request(move || list_csv(data, &params));
            ("csv", karat_http::tasks::blocking(write).await??)
        }
        Some("Excel") => (
            "xlsx",
            list_xlsx(ctx, doctype, infos, data, add_totals_row).await?,
        ),
        _ => {
            // STUB S-DESK-03 (2, M7): `file_format_type` other than CSV and Excel (`UnboundLocalError`
            // `file_extension`).
            return Err(ctx.not_implemented(format!(
                "export_query file_format_type {}",
                py::str_of(&file_format_type)
            )));
        }
    };
    // `provide_binary_file(_(title), file_extension, content)`: `f"{_(filename)}.{extension}"`.
    let title = tr.tr(&tr.tr(&cstr_json(&title)));
    karat_http::response::set_response_type(
        ctx,
        karat_http::response::ResponseType::Binary(karat_http::response::Binary {
            filename: format!("{title}.{extension}"),
            content: content.into(),
        }),
    );
    Ok(None)
}

fn list_csv(data: Vec<Vec<Cell>>, params: &CsvParams) -> FrappeResult<Vec<u8>> {
    let mut w = CsvWriter::new(params.delimiter, params.quoting);
    for row in data {
        let fields = row
            .into_iter()
            .map(|c| {
                let c = match c {
                    Cell::Str(s) => Cell::Str(handle_html(s)?),
                    other => other,
                };
                Ok(csv_field(c, &params.decimal_sep))
            })
            .collect::<FrappeResult<Vec<_>>>()?;
        w.writerow(&fields)?;
    }
    Ok(w.into_string().into_bytes())
}

/// `make_xlsx(data, doctype, styles=get_default_xlsx_styles(...))`. `data` starts with the column titles, and its first
/// column is the row number.
async fn list_xlsx(
    ctx: &mut Ctx,
    doctype: String,
    infos: Vec<ExportField>,
    data: Vec<Vec<Cell>>,
    has_total: bool,
) -> FrappeResult<Vec<u8>> {
    let mut columns = vec![xlsx::Column {
        fieldname: "sr".into(),
        fieldtype: "Int".into(),
        ..xlsx::Column::default()
    }];
    columns.extend(infos.into_iter().map(|info| xlsx::Column {
        fieldname: info.fieldname,
        fieldtype: info.fieldtype,
        options: info.options,
        width: 0.0,
    }));
    let count = data.len().saturating_sub(1);
    let rows = xlsx::Rows {
        first: 1,
        count,
        has_total,
        ..xlsx::Rows::default()
    };
    let body = data.iter().skip(1);
    let currencies = in_place(count >= MANY_ROWS, || {
        xlsx::Currencies::find(
            &columns,
            body.take(count.saturating_sub(usize::from(has_total))),
            |row, field| {
                let i = columns.iter().rposition(|c| c.fieldname == field)?;
                let cell = row.get(i).filter(|c| c.truthy())?;
                Some(cell.clone().into_text())
            },
        )
    });
    let book = xlsx::Book::load(ctx, doctype, columns, rows, currencies).await?;
    let write = karat_core::html::same_request(move || {
        let mut data = data.into_iter();
        let head = data.next().into_iter().collect();
        book.write(head, data.map(|cells| Ok((None, cells))))
    });
    karat_http::tasks::blocking(write).await?
}

pub fn register(reg: &mut Registry) {
    reg.method(MethodSpec::new(
        "frappe.desk.reportview.export_query",
        export_query,
    ));
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn s(x: &str) -> Field {
        Field::Str(x.to_owned())
    }

    /// An `in` filter as text: a JSON list, otherwise split on commas; JSON above the limit (DEV-82) is an error.
    #[test]
    fn in_filter_from_text() {
        let filter = |v: &str| {
            let f = FilterTuple::new(&json!("ToDo"), &json!("name"), &json!("in"), &json!(v));
            f.map(|f| f.value)
        };
        assert_eq!(filter("[1, \"b\"]").unwrap(), json!([1, "b"]));
        assert_eq!(filter("a,b").unwrap(), json!(["a", "b"]));
        for text in [
            "3",
            "NaN",
            "Infinity",
            "123456789012345678901",
            "1e999",
            "{}",
        ] {
            assert_eq!(filter(text).unwrap(), json!([text]));
        }
        // A list whose values cannot be represented stays D-4.
        for text in ["[NaN]", "\n [123456789012345678901]"] {
            assert_eq!(filter(text).unwrap_err().exc, ExcType::NotImplementedError);
        }
        assert_eq!(filter("[a,b").unwrap(), json!(["[a", "b"]));
        let over = format!("[0{}]", ",0".repeat(karat_core::limits::JSON_VALUES));
        assert_eq!(filter(&over).unwrap_err().exc, ExcType::JSONDecodeError);
    }

    #[test]
    fn quote_nonnumeric_like_cpython() {
        let mut w = CsvWriter::new(',', Quoting::NonNumeric);
        w.writerow(&[s("a"), Field::Num("1".into()), Field::None, s("x\"y")])
            .ok();
        w.writerow(&[
            Field::Num("1.5".into()),
            s("a,b"),
            Field::Other("2026-01-01".into()),
        ])
        .ok();
        assert_eq!(
            w.into_string(),
            "\"a\",1,\"\",\"x\"\"y\"\r\n1.5,\"a,b\",\"2026-01-01\"\r\n"
        );
    }

    /// Six-digit fractions of a second, days split off from 24 hours, and negatives like `str(timedelta)`.
    #[test]
    fn time_cells() {
        let cell = |us: i64| Cell::from_value(&Value::Time(time::Duration::microseconds(us)));
        for (us, text) in [
            (28_800_500_000, "8:00:00.500000"),
            (93_784_000_000, "1 day, 2:03:04"),
            (172_800_000_001, "2 days, 0:00:00.000001"),
            (-3_600_000_000, "-1 day, 23:00:00"),
            (0, "0:00:00"),
        ] {
            let field = cell(us).map(|c| csv_field(c, ".")).ok();
            assert_eq!(field, Some(Field::Other(text.into())), "{us}");
        }
    }

    #[test]
    fn quote_minimal_and_none() {
        let mut w = CsvWriter::new(';', Quoting::Minimal);
        w.writerow(&[s("a;b"), s("c"), s("l\nm")]).ok();
        w.writerow(&[s("")]).ok();
        assert_eq!(w.into_string(), "\"a;b\";c;\"l\nm\"\r\n\"\"\r\n");
        let mut w = CsvWriter::new(',', Quoting::None);
        assert!(w.writerow(&[s("a,b")]).is_err());
        assert!(w.writerow(&[s("")]).is_err());
        assert!(Quoting::from_int(9).is_err());
    }

    #[test]
    fn filters_optimize_and_restrict() {
        let f = Filters::build(
            &json!([
                ["qty", "=", 1],
                ["KT Simple", "qty", "=", 2],
                ["title", "like", "a%"]
            ]),
            "KT Simple",
        )
        .ok();
        let f = f.map(|f| f.to_json());
        assert_eq!(
            f,
            Some(json!([
                ["KT Simple", "qty", "in", [1, 2]],
                ["KT Simple", "title", "like", "a%"]
            ]))
        );
        let r = restrict_to_names(
            &FormFilters::Plain(json!({"qty": 3, "title": ["like", "x"]})),
            "KT Simple",
            &json!(["b", "a"]),
        )
        .ok();
        let Some(FormFilters::Typed(r)) = r else {
            panic!("not Filters");
        };
        assert_eq!(
            r.py_str(),
            "Filters(\n  <KT Simple>.qty = 3\n  <KT Simple>.title like 'x'\n  <KT Simple>.name in ('b', 'a')\n)"
        );
        let r = restrict_to_names(&FormFilters::Plain(json!([])), "D", &json!("a,b")).ok();
        let Some(FormFilters::Typed(r)) = r else {
            panic!("not Filters");
        };
        assert_eq!(r.to_json(), json!([["D", "name", "in", ["a", "b"]]]));
        assert!(Filters::build(&json!([["a", "=", [[1]]]]), "D").is_err());
        assert!(Filters::build(&json!("x"), "D").is_err());
    }

    #[test]
    fn cell_totals_and_reorder() {
        let mut rows = vec![
            vec![Cell::Str("a".into()), Cell::Int(1), Cell::Float(1.5)],
            vec![Cell::Str("b".into()), Cell::Int(2), Cell::None],
        ];
        append_totals_row(&mut rows);
        assert_eq!(
            rows[2],
            vec![Cell::Str("Total".into()), Cell::Int(3), Cell::Float(1.5)]
        );
        assert_eq!(csv_field(Cell::Float(1.5), ","), Field::Str("1,5".into()));
        assert_eq!(csv_field(Cell::Float(-1.5), "."), Field::Num("-1.5".into()));
        assert_eq!(csv_field(Cell::Str("=x".into()), "."), s("'=x"));
        // Empty `csv_decimal_sep`: `if decimal_sep:` is falsy, numbers stay numbers (review G3 A-1).
        assert_eq!(
            csv_field(Cell::Float(1000.5), ""),
            Field::Num("1000.5".into())
        );
        assert_eq!(csv_field(Cell::Float(-1.0), ""), Field::Num("-1.0".into()));
        assert_eq!(csv_field(Cell::Float(0.5), "ab"), Field::Str("0ab5".into()));
        assert!(handle_html("a < b".into()).is_ok());
        assert_eq!(
            handle_html("<h2>a</h2><p><b>x</b>&amp;<br>y</p>1 &lt; 2".into()).unwrap(),
            "#, a  **x**&, y  1 < 2"
        );
        let ret = vec![
            vec![Value::from("a"), Value::Int(1)],
            vec![Value::from("b"), Value::Int(2)],
            vec![Value::from("a"), Value::Int(3)],
        ];
        let out = reorder_by_visible_names(
            ret,
            &[json!("`tabD`.`name`"), json!("qty")],
            "D",
            &[json!("a"), json!("b"), json!("a"), json!("a")],
        );
        let qty: Vec<i64> = out
            .iter()
            .filter_map(|r| match r.get(1) {
                Some(Value::Int(i)) => Some(*i),
                _ => None,
            })
            .collect();
        assert_eq!(qty, vec![1, 2, 3]);
        assert_eq!(py_int(&json!("12")).ok(), Some(12));
        assert!(py_int(&json!("abc")).is_err());
        assert_eq!(default_label("owner"), "Created By");
        assert_eq!(default_label("x"), "No Label");
    }

    #[test]
    fn formulas_and_to_csv() {
        assert_eq!(escape_formula_injection(s("=1+1")), s("'=1+1"));
        assert_eq!(
            escape_formula_injection(Field::Num("-1".into())),
            Field::Num("-1".into())
        );
        let out = to_csv(&json!([["a", 1, 2.0, true, null], "xy"])).ok();
        assert_eq!(
            out.as_deref(),
            Some("\"a\",1,2.0,True,\"\"\r\n\"x\",\"y\"\r\n")
        );
        let e = to_csv(&json!([1])).err().map(|e| e.message);
        assert_eq!(
            e.as_deref(),
            Some("Karat M1: _csv.Error: iterable expected, not int")
        );
        assert!(to_csv(&json!(5)).is_err());
        assert!(to_csv(&json!([[[1]]])).is_err());
    }
}
