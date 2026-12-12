//! Ekspor CSV Desk (FR-DESK-4, tahap S9): penulis CSV gaya modul `csv` CPython 3.14 (`Modules/_csv.c`:
//! `csv_writerow`, `join_append_data`) dan `frappe/utils/csvutils.py` (`escape_formula_injection`, `UnicodeWriter`,
//! `to_csv`, `build_csv_response`), dipakai `handler.py:run_doc_method` `as_csv` (S-HTTP-21 bagian `as_csv`), serta
//! `frappe/desk/reportview.py:export_query`/`_export_query` CSV (W7) dengan `frappe/desk/utils.py`
//! (`pop_csv_params`, `get_csv_bytes`, `apply_csv_decimal_sep`, `provide_binary_file`), `_restrict_to_names` atas
//! `frappe/types/filter.py:Filters`, dan Access Log `core/doctype/access_log/access_log.py:make_access_log`.

use crate::search::translate::Translator;
use karat_core::pyrepr::{PyArg, py_repr};
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, Value};
use karat_db::query::{DatabaseQuery, ExecuteArgs, QueryOutput, py};
use karat_doc::DocState;
use karat_doc::serialize::{ValidDict, get_valid_dict};
use karat_http::{Args, MethodResult, MethodSpec, Registry};
use karat_perm::PermEnv;
use serde_json::{Map, Value as Json, json};

/// Konstanta `csv.QUOTE_*`.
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
    /// `csv.writer(quoting=n)`: 0..5, selain itu `TypeError: bad "quoting" value`.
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

/// Satu sel `writerow` menurut jenis objek Python.
#[derive(Debug, Clone, PartialEq)]
pub enum Field {
    /// `None`.
    None,
    /// Objek `PyNumber_Check` (int, float, bool, Decimal) dengan teks `str(x)`.
    Num(String),
    /// `str`.
    Str(String),
    /// Objek lain (tanggal, waktu, ...) dengan teks `str(x)`.
    Other(String),
}

/// `FORMULA_TRIGGER_CHARS` (`utils/csvutils.py`).
const FORMULA_TRIGGER_CHARS: [char; 6] = ['=', '+', '-', '@', '\t', '\r'];

/// `escape_formula_injection(value)`: str berawalan karakter pemicu formula diberi awalan `'`.
pub fn escape_formula_injection(f: Field) -> Field {
    match f {
        Field::Str(s) if s.starts_with(FORMULA_TRIGGER_CHARS) => Field::Str(format!("'{s}")),
        other => other,
    }
}

/// `_csv.Error` CPython. `ExcType` belum punya kelas `_csv.Error` (karat-core, permintaan di handoff-s09), jadi
/// jalur ini fail-closed.
fn csv_error(msg: &str) -> FrappeError {
    // STUB S-DESK-03 (2, M7): `_csv.Error` (QUOTE_NONE yang butuh escape, rekaman satu sel kosong, baris bukan
    // iterable).
    FrappeError::not_implemented(format!("_csv.Error: {msg}"))
}

/// `csv.writer(StringIO(), delimiter=..., quoting=...)` dengan `quotechar='"'`, `doublequote=True`, tanpa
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

    /// `join_append_data`: salin teks, gandakan `"`, tandai kutip bila ada pemisah/kutip/CR/LF.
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
        // Rekaman satu sel kosong tanpa kutip ditulis `""` (atau ditolak untuk QUOTE_NONE/STRINGS/NOTNULL).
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

/// Nama tipe Python nilai JSON (pesan error).
fn py_type(v: &Json) -> &'static str {
    karat_db::query::py::type_name(v)
}

/// Iterasi Python atas nilai JSON (`for x in v`): list -> elemen, dict -> key, str -> karakter.
fn py_iter(v: &Json) -> Option<Vec<Json>> {
    match v {
        Json::Array(items) => Some(items.clone()),
        Json::Object(m) => Some(m.keys().map(|k| Json::String(k.clone())).collect()),
        Json::String(s) => Some(s.chars().map(|c| Json::String(c.to_string())).collect()),
        _ => None,
    }
}

/// Sel `writerow` dari nilai JSON hasil method (`None`, bilangan, bool, str). List/dict di dalam sel (`str(x)` =
/// repr Python) tidak ditiru.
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
            // STUB S-DESK-03 (2, M7): `str(list/dict)` (repr Python) sebagai sel CSV `as_csv`.
            return Err(FrappeError::not_implemented(
                "csvutils.to_csv sel list/dict",
            ));
        }
    })
}

/// `csvutils.to_csv(data)`: `UnicodeWriter` (QUOTE_NONNUMERIC) per baris `for row in data`, setiap sel lewat
/// `escape_formula_injection`. Data/baris bukan iterable: `TypeError`/`_csv.Error` seperti CPython.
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

/// `cstr(x)` atas nilai form JSON (`None` -> `""`, str apa adanya, selain itu `str(x)` Python).
fn cstr_json(v: &Json) -> String {
    match v {
        Json::Null => String::new(),
        other => py::str_of(other),
    }
}

/// `int(x)` Python atas nilai form (`int(form_params.pop("export_in_background", 0))`).
fn py_int(v: &Json) -> FrappeResult<i64> {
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

/// `pop_csv_params(form_dict)` dan validasi `csv.writer(delimiter=..., quoting=...)`.
struct CsvParams {
    delimiter: char,
    quoting: Quoting,
    decimal_sep: String,
}

fn pop_csv_params(form: &mut Map<String, Json>) -> FrappeResult<(char, i64, String)> {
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

/// Nilai `FilterTuple` yang sudah dinormalkan: `(doctype, fieldname, operator, value)`.
#[derive(Debug, Clone, PartialEq)]
struct FilterTuple {
    doctype: String,
    fieldname: String,
    operator: String,
    value: Json,
    /// `value` berupa tuple (`tuple(_type_narrow(v) for v in value)`).
    is_tuple: bool,
}

/// Galat jalur `Filters`/`FilterTuple` (`ValueError` berpesan panjang dengan repr masukan): fail-closed.
fn filters_error(what: &str) -> FrappeError {
    // STUB S-DESK-03 (2, M7): pesan `ValueError` `Filters`/`FilterTuple` (`types/filter.py`) untuk masukan tidak sah.
    FrappeError::not_implemented(format!("export_query Filters: {what}"))
}

/// `_type_narrow(v)`: bool -> int; str/int/float/None tetap; selain itu `ValueError`.
fn type_narrow(v: &Json) -> FrappeResult<Json> {
    match v {
        Json::Bool(b) => Ok(json!(i64::from(*b))),
        Json::Array(_) | Json::Object(_) => Err(filters_error("nilai bukan _InputValue")),
        other => Ok(other.clone()),
    }
}

impl FilterTuple {
    /// `FilterTuple.__new__(doctype=..., fieldname=..., operator=..., value=...)`.
    fn new(doctype: &Json, fieldname: &Json, operator: &Json, value: &Json) -> FrappeResult<Self> {
        let (Json::String(dt), Json::String(f), Json::String(op)) = (doctype, fieldname, operator)
        else {
            return Err(filters_error("doctype/fieldname/operator bukan str"));
        };
        let mut value = value.clone();
        if (op == "in" || op == "not in")
            && let Json::String(s) = &value
        {
            value = match karat_meta::user_settings::json_loads_stdlib(s) {
                Ok(Json::Array(items)) => Json::Array(items),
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

    /// `FilterTuple(seq, doctype=doctype)`: 2, 3, 4, atau 5 elemen.
    fn from_seq(items: &[Json], doctype: &str) -> FrappeResult<Self> {
        let dt = json!(doctype);
        let eq = json!("=");
        match items {
            [f, v] => Self::new(&dt, f, &eq, v),
            [f, op, v] => Self::new(&dt, f, op, v),
            [d, f, op, v] | [d, f, op, v, _] => Self::new(d, f, op, v),
            _ => Err(filters_error("panjang tuple filter")),
        }
    }

    /// `str(FilterTuple)`: `<doctype>.fieldname op 'value'` (repr untuk selain str).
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

/// `frappe.types.filter.Filters`: daftar `FilterTuple`.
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
                                return Err(filters_error("tuple (operator, value) pendek"));
                            };
                            FilterTuple::new(&json!(doctype), &k, op, val)?
                        }
                        Json::Object(_) => return Err(filters_error("nilai mapping dict")),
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
            _ => Err(filters_error("elemen filter bukan list/dict")),
        }
    }

    /// `Filters(s, doctype=doctype)` (satu argumen posisional) lalu `optimize()`.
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
            _ => return Err(filters_error("filters bukan list/dict")),
        }
        if !out.0.is_empty() {
            out.optimize();
        }
        Ok(out)
    }

    /// `Filters(<Filters>, doctype)`: FilterTuple disalin lalu `optimize()`.
    fn rebuild(&self) -> Self {
        let mut out = self.clone();
        if !out.0.is_empty() {
            out.optimize();
        }
        out
    }

    /// `optimize()`: urut stabil menurut `(doctype, fieldname, operator == "=")`, lalu grup `=` beruntun digabung
    /// menjadi satu `=` (satu nilai) atau `in` (tuple nilai).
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

/// `form_params["filters"]`: nilai JSON biasa atau objek `Filters` hasil `_restrict_to_names`.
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

/// `make_access_log(doctype=..., file_type=..., report_name=..., filters=...)`: Access Log lewat
/// `Document.deferred_insert` (`filters`: `cstr(filters) or None`).
async fn make_access_log(
    ctx: &mut Ctx,
    doctype: &str,
    file_type: &Json,
    report_name: &Json,
    filters: Option<String>,
) -> FrappeResult<()> {
    let mut values = indexmap::IndexMap::new();
    values.insert("doctype".into(), Value::from("Access Log"));
    values.insert("user".into(), Value::from(ctx.user.as_str()));
    values.insert("export_from".into(), Value::from(doctype));
    values.insert("reference_document".into(), Value::Null);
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

/// `frappe.permissions.can_export(doctype, is_owner=...)` untuk user sesi.
async fn can_export(ctx: &mut Ctx, doctype: &str, is_owner: bool) -> FrappeResult<bool> {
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

/// Satu kolom `get_field_info` untuk ekspor: label dan fieldtype (`translatable` hanya untuk `translate_values`
/// bahasa selain `en`, yang D-4 lewat `Translator::load`).
struct ExportField {
    label: String,
    fieldtype: String,
    hide_days: bool,
}

/// `get_field_info(fields, parent_doctype)` (label) dan `df` untuk `handle_duration_fieldtype_values`.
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
                label: tr.tr("ID"),
                fieldtype: "Data".into(),
                hide_days: false,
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
            if df.fieldtype() == "Link"
                && let Some(o) = options.as_deref().filter(|o| !o.is_empty())
            {
                karat_meta::get_meta(ctx, o).await?;
            }
            ExportField {
                label,
                fieldtype: df.fieldtype().to_owned(),
                hide_days: df.truthy("hide_days"),
            }
        } else if let Some(df) = karat_core::model::get_default_df(&fieldname) {
            // `df.label` kosong: `meta.get_label(fieldname)` (DEFAULT_FIELD_LABELS atau "No Label").
            if df.fieldtype == "Link"
                && let Some(o) = df.options.filter(|o| !o.is_empty())
            {
                karat_meta::get_meta(ctx, o).await?;
            }
            ExportField {
                label: default_label(&df.fieldname),
                fieldtype: df.fieldtype.to_owned(),
                hide_days: false,
            }
        } else {
            ExportField {
                label: tr.tr(&karat_perm::user_perm::unscrub(&fieldname)),
                fieldtype: "Data".into(),
                hide_days: false,
            }
        };
        if doctype != parent {
            info.label = format!("{} ({})", info.label, tr.tr(&doctype));
        }
        out.push(info);
    }
    Ok(out)
}

/// `Meta.get_label(fieldname)` untuk field tanpa df: `DEFAULT_FIELD_LABELS` atau `"No Label"`.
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

/// Sel data ekspor (nilai Python di `data`).
#[derive(Debug, Clone, PartialEq)]
enum Cell {
    Int(i64),
    Float(f64),
    Str(String),
    None,
    /// Tanggal/waktu: `str(x)`.
    Other(String),
}

impl Cell {
    fn from_value(v: &Value) -> FrappeResult<Self> {
        Ok(match v {
            Value::Null | Value::Json(Json::Null) => Cell::None,
            Value::Int(i) => Cell::Int(*i),
            Value::Float(f) => Cell::Float(*f),
            Value::Str(s) | Value::Json(Json::String(s)) => Cell::Str(s.clone()),
            Value::Json(Json::Bool(b)) => Cell::Int(i64::from(*b)),
            Value::Date(_) | Value::Datetime(_) | Value::Time(_) => {
                Cell::Other(karat_doc::pyval::cstr(v))
            }
            Value::Json(_) => {
                // STUB S-DESK-03 (2, M7): sel JSON bilangan/list/dict dari kolom DB (bukan nilai kolom MariaDB biasa).
                return Err(FrappeError::not_implemented(
                    "export_query sel JSON bukan teks",
                ));
            }
        })
    }

    fn truthy(&self) -> bool {
        match self {
            Cell::Int(i) => *i != 0,
            Cell::Float(f) => *f != 0.0,
            Cell::Str(s) | Cell::Other(s) => !s.is_empty(),
            Cell::None => false,
        }
    }
}

/// `append_totals_row(data)`: jumlah per kolom bilangan, kolom pertama `"Total"` bila bukan bilangan.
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
                // `(totals[i] or 0) + row[i]` dengan `totals[i] == ""`.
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

/// `handle_html(v)` untuk sel str: tanpa `<` dan `>` apa adanya; selain itu `html2text` (tidak di-port).
fn handle_html(s: String) -> FrappeResult<String> {
    if !s.contains('<') || !s.contains('>') {
        return Ok(s);
    }
    // STUB S-DESK-03 (2, M7): `xlsxutils.handle_html` (`html2text(unescape_html(x), strip_links=True, wrap=False)`).
    Err(FrappeError::not_implemented(
        "export_query sel HTML (html2text)",
    ))
}

/// Sel `writerow` (`escape_formula_injection` lalu `apply_csv_decimal_sep`).
fn csv_field(c: Cell, decimal_sep: &str) -> Field {
    let f = match c {
        Cell::None => Field::None,
        Cell::Int(i) => Field::Num(i.to_string()),
        Cell::Float(f) => {
            let s = karat_core::pyrepr::py_float_repr(f);
            // `get_csv_bytes`: `if decimal_sep:` (string kosong falsy, jadi no-op), lalu
            // `apply_csv_decimal_sep`: `if decimal_sep == ".": return data` (review G3 A-1).
            if !decimal_sep.is_empty() && decimal_sep != "." {
                // `str(value).replace(".", decimal_sep, 1)`: menjadi str.
                return Field::Str(s.replacen('.', decimal_sep, 1));
            }
            Field::Num(s)
        }
        Cell::Str(s) => Field::Str(s),
        Cell::Other(s) => Field::Other(s),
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

/// `@frappe.whitelist() @frappe.read_only() def export_query()` (`frappe/desk/reportview.py` 458-492) dan
/// `_export_query` CSV (510-619).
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
        export_csv(ctx, form, delimiter, quoting, decimal_sep).await
    })
}

async fn export_csv(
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
            // STUB S-DESK-03 (2, M7): `export_query` dengan `doctype` bukan str.
            return Err(ctx.not_implemented("export_query doctype bukan str"));
        }
    };
    let owner_field = format!("`tab{doctype}`.`owner`");
    // `if isinstance(form_params["fields"], list)`: key yang tidak ada → `KeyError` sebelum `make_access_log`
    // (`reportview.py:_export_query`; review G3 A-3). `get_form_params` tidak pernah menambah key `fields`.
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
    make_access_log(ctx, &doctype, &file_format_type, &report_name, filters_str).await?;

    // `DatabaseQuery(doctype).execute(**form_params)`; `db_query.fields` = argumen `fields` (atau `["name"]`).
    let db_fields: Vec<Json> = match form.get("fields") {
        Some(Json::Array(f)) if !f.is_empty() => f.clone(),
        // `fields: null` (key ada): `DatabaseQuery.execute(fields=None)` → `["name"]`.
        Some(Json::Array(_)) | None | Some(Json::Null) => vec![json!("name")],
        Some(_) => {
            // STUB S-DESK-03 (2, M7): `fields` bukan list (str berkoma/dict tertukar dengan filters) di `export_query`.
            return Err(ctx.not_implemented("export_query fields bukan list"));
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
    // `raise frappe.PermissionError(...)` (tanpa msgprint, jadi tanpa `_server_messages`).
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
        .iter()
        .map(|r| r.iter().map(Cell::from_value).collect::<FrappeResult<_>>())
        .collect::<FrappeResult<_>>()?;
    if add_totals_row {
        append_totals_row(&mut rows);
    }
    let tr = Translator::load(ctx, "reportview.export_query").await?;
    if translate_values && ctx.lang != "en" {
        // STUB S-DESK-03 (2, M7): `translate_values` bahasa selain `en` (`Translator::load` sudah D-4 S-DESK-07).
        return Err(ctx.not_implemented("export_query translate_values"));
    }
    let infos = export_field_info(ctx, &tr, &db_fields, &doctype).await?;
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
        // `index = fields.index(field) + 1` (kemunculan pertama).
        let first = db_fields.iter().position(|x| x == field).unwrap_or(k);
        let hide_days = infos.get(first).is_some_and(|i| i.hide_days);
        for row in data.iter_mut().skip(1) {
            if let Some(cell) = row.get_mut(first + 1)
                && cell.truthy()
            {
                let secs = match cell {
                    Cell::Int(i) => *i,
                    Cell::Float(f) => f.trunc() as i64,
                    Cell::Str(s) | Cell::Other(s) => karat_core::pystr::cint_str(s),
                    Cell::None => 0,
                };
                *cell = Cell::Str(karat_doc::format::format_duration(secs, hide_days));
            }
        }
    }
    let content = match file_format_type.as_str() {
        Some("CSV") => {
            let q = Quoting::from_int(quoting)?;
            if matches!(delimiter, '"' | '\r' | '\n') {
                // STUB S-DESK-03 (2, M7): validasi dialek `csv.writer` (delimiter sama dengan quotechar atau
                // baris baru).
                return Err(ctx.not_implemented("export_query csv_delimiter tidak sah"));
            }
            let params = CsvParams {
                delimiter,
                quoting: q,
                decimal_sep,
            };
            let mut w = CsvWriter::new(params.delimiter, params.quoting);
            for row in data {
                let fields = row
                    .into_iter()
                    .map(|c| {
                        Ok(match c {
                            Cell::Str(s) => Cell::Str(handle_html(s)?),
                            other => other,
                        })
                    })
                    .map(|c: FrappeResult<Cell>| c.map(|c| csv_field(c, &params.decimal_sep)))
                    .collect::<FrappeResult<Vec<_>>>()?;
                w.writerow(&fields)?;
            }
            w.into_string()
        }
        _ => {
            // STUB S-DESK-03 (1, U4b): `file_format_type` Excel (`make_xlsx` openpyxl) dan nilai lain
            // (`UnboundLocalError` `file_extension`).
            return Err(ctx.not_implemented(format!(
                "export_query file_format_type {}",
                py::str_of(&file_format_type)
            )));
        }
    };
    // `provide_binary_file(_(title), "csv", content)`: `f"{_(filename)}.{extension}"`.
    let title = tr.tr(&tr.tr(&cstr_json(&title)));
    karat_http::response::set_response_type(
        ctx,
        karat_http::response::ResponseType::Binary(karat_http::response::Binary {
            filename: format!("{title}.csv"),
            content: content.into_bytes().into(),
        }),
    );
    Ok(None)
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

    #[test]
    fn quote_nonnumeric_seperti_cpython() {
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

    #[test]
    fn quote_minimal_dan_none() {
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
    fn filters_optimize_dan_restrict() {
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
            panic!("bukan Filters");
        };
        assert_eq!(
            r.py_str(),
            "Filters(\n  <KT Simple>.qty = 3\n  <KT Simple>.title like 'x'\n  <KT Simple>.name in ('b', 'a')\n)"
        );
        let r = restrict_to_names(&FormFilters::Plain(json!([])), "D", &json!("a,b")).ok();
        let Some(FormFilters::Typed(r)) = r else {
            panic!("bukan Filters");
        };
        assert_eq!(r.to_json(), json!([["D", "name", "in", ["a", "b"]]]));
        assert!(Filters::build(&json!([["a", "=", [[1]]]]), "D").is_err());
        assert!(Filters::build(&json!("x"), "D").is_err());
    }

    #[test]
    fn totals_sel_dan_reorder() {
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
        // `csv_decimal_sep` kosong: `if decimal_sep:` falsy, angka tetap angka (review G3 A-1).
        assert_eq!(
            csv_field(Cell::Float(1000.5), ""),
            Field::Num("1000.5".into())
        );
        assert_eq!(csv_field(Cell::Float(-1.0), ""), Field::Num("-1.0".into()));
        assert_eq!(csv_field(Cell::Float(0.5), "ab"), Field::Str("0ab5".into()));
        assert!(handle_html("a < b".into()).is_ok());
        assert!(handle_html("<b>x</b>".into()).is_err());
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
    fn formula_dan_to_csv() {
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
