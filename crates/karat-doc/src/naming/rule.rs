//! Document Naming Rule (FR-DOC-7): port `model/naming.py:set_naming_from_document_naming_rule` (236–257) dan
//! `core/doctype/document_naming_rule/document_naming_rule.py:DocumentNamingRule.apply` (90–104), dengan
//! `utils/data.py:evaluate_filters`/`compare` untuk kondisi (`=`, `!=`, `>`, `<`, `>=`, `<=`).
//!
//! Upstream membaca daftar aturan dari `client_cache` kunci `document_naming_rule_map::<doctype>`
//! (`cache_manager.get_doctype_map`) dan isinya dari `document_cache` (`frappe.get_cached_doc`), jadi transaksi
//! request belum membaca DB sebelum `getseries` (M3-D5). Karat menyimpannya di L1 per proses ([`EpochMap`] jenis
//! [`CacheKind::Meta`], M3-D14): miss dibaca lewat koneksi lepas ([`karat_db::detached`]), dikosongkan oleh pesan
//! invalidasi meta/`All` (harness `PUBLISH All`, pemulihan) dan sambung ulang bus. Simpan Document Naming Rule
//! lewat Karat belum ada di M3 (controller `Unported`), jadi tidak ada invalidasi dari jalur tulis. `counter` tidak
//! di-cache: `apply` membacanya `FOR UPDATE` di transaksi request seperti upstream.

use super::series;
use crate::{num, pyval};
use karat_core::cache::{CacheKind, EpochMap};
use karat_core::dateutil::{ParseEnv, Parsed, TzInfo, data};
use karat_core::{Ctx, DocMeta, Document, ExcType, FrappeError, FrappeResult, Value};
use serde_json::Value as Json;
use std::cmp::Ordering;
use std::sync::Arc;

/// Satu kondisi `Document Naming Rule Condition` (`field`, `condition`, `value`).
#[derive(Debug, Clone, PartialEq)]
pub struct Condition {
    pub field: String,
    pub condition: String,
    pub value: Value,
}

/// Isi `frappe.get_cached_doc("Document Naming Rule", name)` yang dipakai `apply`.
#[derive(Debug, Clone, PartialEq)]
pub struct NamingRule {
    pub name: String,
    pub prefix: Option<String>,
    pub prefix_digits: i64,
    pub conditions: Vec<Condition>,
}

/// Cache L1 per site (`site.ext`): DocType -> aturan aktif berurutan `priority desc`.
struct RuleCache(EpochMap<Arc<Vec<NamingRule>>>);

impl Default for RuleCache {
    fn default() -> Self {
        Self(EpochMap::new(CacheKind::Meta))
    }
}

/// `log_types` + `DOCTYPES_FOR_DOCTYPE` + `DefaultValue` + `Patch Log` (`IGNORED_DOCTYPES`).
pub fn is_ignored(doctype: &str) -> bool {
    super::LOG_TYPES.contains(&doctype)
        || karat_core::meta::DOCTYPES_FOR_DOCTYPE.contains(&doctype)
        || matches!(doctype, "DefaultValue" | "Patch Log")
}

/// `get_doctype_map("Document Naming Rule", doctype, filters={"document_type": dt, "disabled": 0},
/// order_by="priority desc")` + `get_cached_doc` per aturan, lewat cache L1 (miss: koneksi lepas).
pub async fn rules_for(ctx: &mut Ctx, doctype: &str) -> FrappeResult<Arc<Vec<NamingRule>>> {
    let holder = ctx.site.ext.get_or_default::<RuleCache>();
    let cache = &holder.0;
    if let Some(rules) = cache.get(&ctx.site.epochs, doctype) {
        return Ok(rules);
    }
    let stamp = ctx.site.epochs.stamp(CacheKind::Meta);
    let site = ctx.site.clone();
    let rows = karat_db::detached::sql(
        &site,
        &mut ctx.db,
        "SELECT `name`, `prefix`, `prefix_digits` FROM `tabDocument Naming Rule` WHERE `document_type` = ? AND `disabled` = 0 ORDER BY `priority` DESC",
        &[Value::from(doctype)],
    )
    .await?;
    let mut rules = Vec::with_capacity(rows.len());
    for r in &rows {
        let name = r.get("name").map(pyval::cstr).unwrap_or_default();
        let conds = karat_db::detached::sql(
            &site,
            &mut ctx.db,
            "SELECT `field`, `condition`, `value` FROM `tabDocument Naming Rule Condition` WHERE `parent` = ? AND `parenttype` = 'Document Naming Rule' AND `parentfield` = 'conditions' ORDER BY `idx` ASC",
            &[Value::from(name.as_str())],
        )
        .await?;
        rules.push(NamingRule {
            prefix: match r.get("prefix") {
                None | Some(Value::Null) => None,
                Some(v) => Some(pyval::cstr(v)),
            },
            prefix_digits: num::cint(r.get("prefix_digits").unwrap_or(&Value::Null)),
            conditions: conds
                .iter()
                .map(|c| Condition {
                    field: c.get("field").map(pyval::cstr).unwrap_or_default(),
                    condition: c.get("condition").map(pyval::cstr).unwrap_or_default(),
                    value: c.get("value").cloned().unwrap_or(Value::Null),
                })
                .collect(),
            name,
        });
    }
    let rules = Arc::new(rules);
    cache.insert(&ctx.site.epochs, stamp, doctype.to_owned(), rules.clone());
    Ok(rules)
}

/// `set_naming_from_document_naming_rule(doc)`: aturan pertama yang memberi nama menang.
pub async fn set_naming_from_document_naming_rule(
    ctx: &mut Ctx,
    doc: &mut Document,
    meta: &DocMeta,
) -> FrappeResult<()> {
    if is_ignored(&doc.doctype) {
        return Ok(());
    }
    let doctype = doc.doctype.clone();
    let rules = rules_for(ctx, &doctype).await?;
    for rule in rules.iter() {
        apply(ctx, rule, doc, meta).await?;
        if doc.get("name").is_some_and(pyval::truthy) {
            break;
        }
    }
    Ok(())
}

/// `DocumentNamingRule.apply(doc)`.
pub async fn apply(
    ctx: &mut Ctx,
    rule: &NamingRule,
    doc: &mut Document,
    meta: &DocMeta,
) -> FrappeResult<()> {
    if !rule.conditions.is_empty() && !evaluate_conditions(ctx, doc, meta, &rule.conditions).await?
    {
        return Ok(());
    }
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `counter` FROM `tabDocument Naming Rule` WHERE `name` = ? FOR UPDATE",
        &[Value::from(rule.name.as_str())],
    )
    .await?;
    // `... or 0`
    let counter = rows
        .first()
        .and_then(|r| r.get("counter"))
        .map_or(0, num::cint);
    let Some(prefix) = rule.prefix.as_deref() else {
        // `parse_naming_series(None)`: `for e in None`.
        return Err(FrappeError::new(
            ExcType::TypeError,
            "'NoneType' object is not iterable",
        ));
    };
    let parts: Vec<&str> = prefix.split('.').collect();
    let naming_series = series::parse_naming_series(ctx, &parts, Some(doc)).await?;
    let digits = usize::try_from(rule.prefix_digits).unwrap_or(0);
    doc.set(
        "name",
        Value::Str(format!(
            "{naming_series}{}",
            series::format_counter(counter + 1, digits)
        )),
    );
    // `frappe.db.set_value(self.doctype, self.name, "counter", counter + 1)` (update_modified=True).
    let now = crate::defaults::now_str(ctx)?;
    karat_db::execute(
        &mut ctx.db,
        "UPDATE `tabDocument Naming Rule` SET `counter`=?, `modified`=?, `modified_by`=? WHERE `name`=?",
        &[
            Value::Int(counter + 1),
            Value::Str(now),
            Value::from(ctx.user.as_str()),
            Value::from(rule.name.as_str()),
        ],
    )
    .await?;
    Ok(())
}

/// `default_fields + optional_fields + child_table_fields`.
fn is_standard_field(field: &str) -> bool {
    matches!(
        field,
        "doctype"
            | "name"
            | "owner"
            | "creation"
            | "modified"
            | "modified_by"
            | "docstatus"
            | "idx"
            | "_user_tags"
            | "_assign"
            | "_liked_by"
            | "_seen"
            | "parent"
            | "parentfield"
            | "parenttype"
    )
}

/// `evaluate_filters(doc, [(document_type, field, condition, value), ...])`: `get_filter` mencari `fieldtype` di
/// meta DocType (atau child table yang punya field itu), lalu `compare(doc.get(field), op, value, fieldtype)`.
async fn evaluate_conditions(
    ctx: &mut Ctx,
    doc: &Document,
    meta: &DocMeta,
    conditions: &[Condition],
) -> FrappeResult<bool> {
    for c in conditions {
        let field = sanitize_column(&c.field)?;
        let field = field.as_str();
        let mut fieldtype = meta.get_field(field).map(|df| df.fieldtype().to_owned());
        if fieldtype.is_none() && !is_standard_field(field) {
            for df in meta.table_fields(true) {
                let Some(child) = df.options().filter(|o| !o.is_empty()) else {
                    continue;
                };
                let child_meta = karat_meta::get_meta(ctx, child).await?;
                if let Some(cdf) = child_meta.get_field(field) {
                    fieldtype = Some(cdf.fieldtype().to_owned());
                    break;
                }
            }
        }
        let left = left_value(doc, meta, field, fieldtype.as_deref())?;
        if !compare_py(left, &c.condition, &c.value, fieldtype.as_deref())? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// `cast(fieldtype, doc.get(fieldname))` sisi kiri `compare`, dengan `doc.get` = `__dict__.get` induk saat penamaan.
fn left_value(
    doc: &Document,
    meta: &DocMeta,
    field: &str,
    fieldtype: Option<&str>,
) -> FrappeResult<Py> {
    if field == "doctype" {
        return Ok(Py::Str(doc.doctype.clone()));
    }
    if let Some((_, ty)) = INSTANCE_ATTR_TYPES.iter().find(|(k, _)| *k == field) {
        return Ok(Py::Other(ty));
    }
    if let Some(df) = meta
        .get_field(field)
        .filter(|df| karat_core::meta::TABLE_FIELDS.contains(&df.fieldtype()))
    {
        // `doc.get(table)` selalu list (`init_child_tables`), `cast("Table", list)` apa adanya (temuan review
        // L1c-31); baris child Karat ada di `Document.children`, bukan `fields`.
        return cast(df.fieldtype(), &Value::Json(Json::Array(Vec::new())));
    }
    let v = doc.get(field).cloned().unwrap_or(Value::Null);
    Ok(match fieldtype {
        Some(ft) => cast(ft, &v)?,
        // `__dict__["docstatus"]` bertipe `DocStatus` (subkelas `int`, temuan review L1c-43).
        None if field == "docstatus" => match raw(&v) {
            Py::Num(x, "int") => Py::Num(x, "DocStatus"),
            other => other,
        },
        None => raw(&v),
    })
}

/// `utils/data.py:get_filter` -> `sanitize_column(fieldname)` (`_sanitize_column`, temuan review L1c-41):
/// `sqlparse.format(strip_comments=True, keyword_case="lower")`, buang `#...` (MariaDB), lalu nama yang cocok
/// `^.*[,'();\n`].*` (cabang tanpa `ifnull`) ditolak `frappe.throw("Invalid field name {0}", DataError)`.
/// Fieldname meta selalu `[a-z0-9_]` dan tidak diubah sqlparse. Nama huruf kecil ASCII dengan karakter terlarang (tanpa
/// spasi, komentar, atau `ifnull`) juga tidak diubah sqlparse (dicek di oracle 11 Des 2026), jadi `DataError`-nya
/// nyata. Nama lain (huruf besar yang bisa jadi kata kunci, mis. `User` -> `user`, spasi di sekitar `;`, komentar,
/// non-ASCII) butuh lexer dan tabel kata kunci sqlparse: D-4.
fn sanitize_column(field: &str) -> FrappeResult<String> {
    let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_';
    if field.chars().all(plain) {
        return Ok(field.to_owned());
    }
    let bad = |c: char| matches!(c, ',' | '\'' | '(' | ')' | ';' | '`');
    if !field.contains("ifnull") && field.chars().all(|c| plain(c) || bad(c)) {
        return Err(FrappeError::throw(
            ExcType::DataError,
            format!("Invalid field name {field}"),
        ));
    }
    // STUB S-META-09: field kondisi Document Naming Rule di luar `[a-z0-9_]` yang bisa diubah `sqlparse.format`
    // (kata kunci berhuruf besar, komentar, spasi, non-ASCII) atau melewati cabang `ifnull`.
    Err(FrappeError::not_implemented(format!(
        "kondisi Document Naming Rule atas field {field:?} (sanitize_column/sqlparse)"
    )))
}

/// Atribut instance `Document.__dict__` induk saat `set_naming_from_document_naming_rule` yang bukan field dan bukan
/// teks, dengan nama tipe Python-nya (diperiksa 11 Des 2026 di konsol oracle: `frappe.get_doc({...}).insert()`
/// dihentikan di penamaan). `doc.get(field)` kondisi DNR atas key ini memberi objek itu, jadi operator urutan
/// melempar `TypeError` dengan nama tipenya (temuan review L1c-43). `_action`, `_doc_before_save`, dan
/// `_original_modified` sudah dipasang di `doc.fields` selama penamaan (`lifecycle::name_with_instance_attrs`).
const INSTANCE_ATTR_TYPES: [(&str, &str); 5] = [
    ("flags", "_dict"),
    ("meta", "Meta"),
    ("_table_fieldnames", "dict"),
    ("dont_update_if_missing", "list"),
    ("_non_computed_table_fieldnames", "dict"),
];

/// Nilai Python hasil `cast` untuk perbandingan.
#[derive(Debug, Clone, PartialEq)]
enum Py {
    None,
    /// Angka dengan nama tipe Python (`int`, `float`, `bool`) untuk pesan `TypeError`.
    Num(f64, &'static str),
    Str(String),
    Date(time::Date),
    Datetime(time::PrimitiveDateTime),
    /// `datetime.timedelta` (`get_timedelta`, field Time).
    Timedelta(time::Duration),
    /// `datetime.datetime` ber-zona (`get_datetime` atas teks ber-offset).
    Aware(Parsed),
    Other(&'static str),
}

impl Py {
    fn type_name(&self) -> &'static str {
        match self {
            Py::None => "NoneType",
            Py::Num(_, t) => t,
            Py::Str(_) => "str",
            Py::Date(_) => "datetime.date",
            Py::Datetime(_) => "datetime.datetime",
            Py::Timedelta(_) => "datetime.timedelta",
            Py::Aware(_) => "datetime.datetime",
            Py::Other(t) => t,
        }
    }
}

/// Nilai mentah tanpa `cast` (fieldtype tidak dikenal).
fn raw(v: &Value) -> Py {
    match v {
        Value::Null | Value::Json(Json::Null) => Py::None,
        Value::Int(i) => Py::Num(*i as f64, "int"),
        Value::Float(f) => Py::Num(*f, "float"),
        Value::Json(Json::Bool(b)) => Py::Num(f64::from(u8::from(*b)), "bool"),
        Value::Json(Json::Number(n)) => Py::Num(
            n.as_f64().unwrap_or(0.0),
            if n.is_f64() { "float" } else { "int" },
        ),
        Value::Str(s) | Value::Json(Json::String(s)) => Py::Str(s.clone()),
        Value::Date(d) => Py::Date(*d),
        Value::Datetime(dt) => Py::Datetime(*dt),
        Value::Time(td) => Py::Timedelta(*td),
        other => Py::Other(pyval::py_type_name(other)),
    }
}

/// `utils/data.py:get_timedelta(time)` (188–218) untuk `cast("Time", value)` (temuan review L6-04): timedelta apa
/// adanya; nilai falsy menjadi `"0:0:0"` (`timedelta(0)`); teks diurai `dateutil.parser.parse` lalu jam/menit/
/// detik/mikrodetik hasilnya, `ParserError` berjam >= 24 atau ber-`day` lewat `parse_timedelta`, galat lain None
/// ([`data::get_timedelta`]); nilai non-teks truthy membuat `parser.parse` melempar `TypeError` yang ditelan
/// `except Exception` -> `None`.
fn get_timedelta(v: &Value) -> Py {
    match v {
        Value::Time(td) => Py::Timedelta(*td),
        _ if !pyval::truthy(v) => Py::Timedelta(time::Duration::ZERO),
        Value::Str(s) | Value::Json(Json::String(s)) => {
            data::get_timedelta(s, &ParseEnv::process()).map_or(Py::None, Py::Timedelta)
        }
        _ => Py::None,
    }
}

/// `sbool(x)`: string `true`/`1` -> True, `false`/`0` -> False, selain itu apa adanya.
fn sbool(v: &Value) -> Value {
    match v {
        Value::Str(s) | Value::Json(Json::String(s)) => match s.to_lowercase().as_str() {
            "true" | "1" => Value::Json(Json::Bool(true)),
            "false" | "0" => Value::Json(Json::Bool(false)),
            _ => v.clone(),
        },
        _ => v.clone(),
    }
}

/// `utils/data.py:cast(fieldtype, value)`.
fn cast(fieldtype: &str, v: &Value) -> FrappeResult<Py> {
    Ok(match fieldtype {
        "Currency" | "Float" | "Percent" => Py::Num(num::flt(v), "float"),
        "Int" | "Check" => Py::Num(num::cint(&sbool(v)) as f64, "int"),
        // `cstr(v)` = `str(v)`: list/dict dirender `repr` Python, bukan JSON (temuan review L1c-44).
        "Data" | "Text" | "Small Text" | "Long Text" | "Text Editor" | "Select" | "Link"
        | "Dynamic Link" => match v {
            Value::Json(j @ (Json::Array(_) | Json::Object(_))) => Py::Str(
                karat_core::pyrepr::py_repr(&karat_core::pyrepr::PyArg::from_json(j)),
            ),
            _ => Py::Str(pyval::cstr(v)),
        },
        // `getdate(value)` bila truthy (None untuk `is_invalid_date_string`, teks rusak `ValidationError`), selain itu
        // `date(1, 1, 1)`. Lingkungan `dateutil` = jam proses (D-2, [`ParseEnv::process`]).
        "Date" => {
            if pyval::truthy(v) {
                crate::format::getdate(v, &ParseEnv::process())?.map_or(Py::None, Py::Date)
            } else {
                Py::Date(year_one()?.date())
            }
        }
        // `get_datetime(value)` bila truthy (teks rusak `ParserError`), selain itu `datetime(1, 1, 1)`.
        "Datetime" => {
            if !pyval::truthy(v) {
                Py::Datetime(year_one()?)
            } else if let Value::Time(td) = v {
                Py::Timedelta(*td)
            } else {
                match v {
                    Value::Datetime(dt) => Py::Datetime(*dt),
                    Value::Date(d) => Py::Datetime(d.midnight()),
                    other => match pyval::as_str(other) {
                        None if matches!(other, Value::Json(Json::Array(_))) => {
                            return Err(FrappeError::new(
                                ExcType::TypeError,
                                "'list' object cannot be interpreted as an integer",
                            ));
                        }
                        None => Py::None,
                        Some(s) => match data::get_datetime(s, &ParseEnv::process())? {
                            None => Py::None,
                            Some(p) if !p.tz.is_aware() => Py::Datetime(p.naive),
                            Some(p) => Py::Aware(p),
                        },
                    },
                }
            }
        }
        "Time" => get_timedelta(v),
        // Fieldtype lain: nilai apa adanya.
        _ => raw(v),
    })
}

/// `compare(val1, condition, val2, fieldtype)` untuk operator kondisi Document Naming Rule.
#[cfg(test)]
fn compare(
    val1: &Value,
    condition: &str,
    val2: &Value,
    fieldtype: Option<&str>,
) -> FrappeResult<bool> {
    let a = match fieldtype {
        Some(ft) => cast(ft, val1)?,
        None => raw(val1),
    };
    compare_py(a, condition, val2, fieldtype)
}

/// `datetime(1, 1, 1)`.
fn year_one() -> FrappeResult<time::PrimitiveDateTime> {
    time::Date::from_calendar_date(1, time::Month::January, 1)
        .map(|d| d.midnight())
        .map_err(FrappeError::internal)
}

/// Hasil `datetime_richcompare` CPython untuk dua datetime.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DtCmp {
    Ord(Ordering),
    /// Naif vs ber-zona: `==` False, `!=` True, urutan `TypeError`.
    NaiveAware,
}

/// `datetime_richcompare` (CPython 3.14): objek `tzinfo` yang sama (`tz.UTC`, `tzoffset` dateutil ber-cache per
/// nama dan offset) dibandingkan naif tanpa `utcoffset`; selain itu `utcoffset()` kedua sisi (offset di luar 24 jam
/// `ValueError`), offset sama -> banding naif, keduanya ada -> banding instan UTC, salah satu None -> naif vs
/// ber-zona. None bila salah satu bukan datetime.
fn datetime_cmp(a: &Py, b: &Py) -> FrappeResult<Option<DtCmp>> {
    let parts = |p: &Py| match p {
        Py::Datetime(dt) => Some(Parsed {
            naive: *dt,
            tz: TzInfo::Naive,
        }),
        Py::Aware(p) => Some(p.clone()),
        _ => None,
    };
    let (Some(x), Some(y)) = (parts(a), parts(b)) else {
        return Ok(None);
    };
    let same_object = match (&x.tz, &y.tz) {
        (TzInfo::Naive, TzInfo::Naive) | (TzInfo::Utc, TzInfo::Utc) => true,
        (TzInfo::Offset { .. }, TzInfo::Offset { .. }) => x.tz == y.tz,
        _ => false,
    };
    if same_object {
        return Ok(Some(DtCmp::Ord(x.naive.cmp(&y.naive))));
    }
    let (ox, oy) = (x.utcoffset()?, y.utcoffset()?);
    Ok(Some(match (ox, oy) {
        (Some(a), Some(b)) => {
            let instant = |p: &Parsed, off: i64| {
                (p.naive - time::PrimitiveDateTime::MIN).whole_microseconds() - i128::from(off)
            };
            DtCmp::Ord(instant(&x, a).cmp(&instant(&y, b)))
        }
        (None, None) => DtCmp::Ord(x.naive.cmp(&y.naive)),
        _ => DtCmp::NaiveAware,
    }))
}

/// [`compare`] dengan nilai kiri yang sudah di-`cast` (atau objek `__dict__` non-field).
fn compare_py(a: Py, condition: &str, val2: &Value, fieldtype: Option<&str>) -> FrappeResult<bool> {
    let b = match fieldtype {
        Some(ft) => cast(ft, val2)?,
        None => raw(val2),
    };
    let dt = datetime_cmp(&a, &b)?;
    let eq = |a: &Py, b: &Py| match (a, b) {
        _ if dt.is_some() => dt == Some(DtCmp::Ord(Ordering::Equal)),
        (Py::Num(x, _), Py::Num(y, _)) => x == y,
        (Py::Date(x), Py::Date(y)) => x == y,
        (Py::Timedelta(x), Py::Timedelta(y)) => x == y,
        (Py::Str(x), Py::Str(y)) => x == y,
        (Py::None, Py::None) => true,
        _ => false,
    };
    let order = |a: &Py, b: &Py, op: &str| -> FrappeResult<Ordering> {
        let o = match (a, b) {
            _ if dt == Some(DtCmp::NaiveAware) => {
                return Err(FrappeError::new(
                    ExcType::TypeError,
                    "can't compare offset-naive and offset-aware datetimes",
                ));
            }
            _ if dt.is_some() => match dt {
                Some(DtCmp::Ord(o)) => Some(o),
                _ => None,
            },
            (Py::Num(x, _), Py::Num(y, _)) => x.partial_cmp(y),
            (Py::Str(x), Py::Str(y)) => Some(x.cmp(y)),
            (Py::Date(x), Py::Date(y)) => Some(x.cmp(y)),
            (Py::Timedelta(x), Py::Timedelta(y)) => Some(x.cmp(y)),
            _ => None,
        };
        o.ok_or_else(|| {
            FrappeError::new(
                ExcType::TypeError,
                format!(
                    "'{op}' not supported between instances of '{}' and '{}'",
                    a.type_name(),
                    b.type_name()
                ),
            )
        })
    };
    Ok(match condition {
        "=" => eq(&a, &b),
        "!=" => !eq(&a, &b),
        ">" => order(&a, &b, ">")? == Ordering::Greater,
        "<" => order(&a, &b, "<")? == Ordering::Less,
        ">=" => order(&a, &b, ">=")? != Ordering::Less,
        "<=" => order(&a, &b, "<=")? != Ordering::Greater,
        // `condition in operator_map` gagal: False.
        _ => false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kondisi_select_dan_angka() {
        let s = |x: &str| Value::from(x);
        assert!(compare(&s("Rule"), "=", &s("Rule"), Some("Select")).unwrap());
        assert!(!compare(&Value::Null, "=", &s("Rule"), Some("Select")).unwrap());
        assert!(compare(&Value::Null, "!=", &s("Rule"), Some("Select")).unwrap());
        assert!(compare(&Value::Int(5), ">", &s("3"), Some("Int")).unwrap());
        assert!(compare(&s("true"), "=", &s("1"), Some("Check")).unwrap());
        assert!(compare(&s("2.5"), "<=", &s("2.5"), Some("Float")).unwrap());
        assert!(compare(&s("b"), ">", &s("a"), Some("Data")).unwrap());
        assert!(compare(&s("2026-12-08"), ">", &s("2026-01-01"), Some("Date")).unwrap());
        // Tanpa fieldtype: str vs int tidak sama, urutan -> TypeError.
        assert!(!compare(&Value::Int(1), "=", &s("1"), None).unwrap());
        let e = compare(&Value::Int(1), ">", &s("1"), None).unwrap_err();
        assert_eq!(e.exc, ExcType::TypeError);
        assert_eq!(
            e.message,
            "'>' not supported between instances of 'int' and 'str'"
        );
    }

    /// L6-04: `cast("Time", v)` = `get_timedelta(v)` (oracle Python 3.14: `compare("10:00:00", ">", "9:00:00",
    /// "Time")` True, `compare("09:00", "=", "9:00:00", "Time")` True, `compare(None, ">", ...)` False, `compare(5,
    /// "=", ...)` False).
    #[test]
    fn kondisi_time_timedelta() {
        let s = |x: &str| Value::from(x);
        assert!(compare(&s("10:00:00"), ">", &s("9:00:00"), Some("Time")).unwrap());
        assert!(compare(&s("09:00"), "=", &s("9:00:00"), Some("Time")).unwrap());
        assert!(!compare(&s("09:00"), "!=", &s("9:00:00"), Some("Time")).unwrap());
        assert!(!compare(&Value::Null, ">", &s("9:00:00"), Some("Time")).unwrap());
        assert!(compare(&s(""), "<", &s("0:00:01"), Some("Time")).unwrap());
        assert!(!compare(&Value::Int(5), "=", &s("9:00:00"), Some("Time")).unwrap());
        assert!(
            compare(
                &Value::Time(time::Duration::hours(10)),
                ">=",
                &s("2026-12-07 10:00"),
                Some("Time")
            )
            .unwrap()
        );
        // `get_timedelta(5)` -> None: urutan None vs timedelta -> TypeError.
        let e = compare(&Value::Int(5), ">", &s("9:00:00"), Some("Time")).unwrap_err();
        assert_eq!(
            (e.exc, e.message.as_str()),
            (
                ExcType::TypeError,
                "'>' not supported between instances of 'NoneType' and 'datetime.timedelta'"
            )
        );
        // Teks rusak: `get_timedelta` menelan `ParserError` -> None, urutan None vs timedelta -> TypeError.
        let e = compare(&s("abc"), ">", &s("9:00:00"), Some("Time")).unwrap_err();
        assert_eq!(
            e.message,
            "'>' not supported between instances of 'NoneType' and 'datetime.timedelta'"
        );
        // Jam >= 24 lewat `parse_timedelta`.
        assert!(compare(&s("25:00:00"), ">", &s("24:00:00"), Some("Time")).unwrap());
    }

    fn cmp_err(left: Py, op: &str) -> Option<String> {
        compare_py(left, op, &Value::from("a"), None)
            .err()
            .map(|e| e.exception_line())
    }

    /// Temuan review L1c-31/L1c-43: `doc.get(table)` = list, `docstatus` = `DocStatus`, `flags`/`meta`/... objek
    /// `__dict__` (konsol oracle: `'>' not supported between instances of 'list' and 'str'`, dst.).
    #[test]
    fn kondisi_atas_table_dan_atribut_instance() {
        let metas = crate::child::tests::ref_doc_metas();
        let mut doc = Document::new("KT Ref Doc");
        doc.set("docstatus", Value::Int(0));
        let left = |f: &str, ft: Option<&str>| left_value(&doc, &metas.parent, f, ft).unwrap();
        let items = left("items", Some("Table"));
        for op in [">", "<", ">=", "<="] {
            assert_eq!(
                cmp_err(items.clone(), op),
                Some(format!(
                    "TypeError: '{op}' not supported between instances of 'list' and 'str'"
                ))
            );
        }
        assert!(!compare_py(items.clone(), "=", &Value::from("a"), Some("Table")).unwrap());
        assert!(compare_py(items, "!=", &Value::from("a"), Some("Table")).unwrap());
        for (f, ty) in [
            ("docstatus", "DocStatus"),
            ("flags", "_dict"),
            ("meta", "Meta"),
            ("dont_update_if_missing", "list"),
            ("_table_fieldnames", "dict"),
            ("_non_computed_table_fieldnames", "dict"),
        ] {
            assert_eq!(
                cmp_err(left(f, None), ">"),
                Some(format!(
                    "TypeError: '>' not supported between instances of '{ty}' and 'str'"
                )),
                "{f}"
            );
            assert!(!compare_py(left(f, None), "=", &Value::from("0"), None).unwrap());
        }
        // DocStatus tetap int untuk perbandingan angka.
        assert!(compare_py(left("docstatus", None), "<", &Value::Int(1), None).unwrap());
    }

    /// Temuan review L1c-44: `cast("Data", list|dict)` = `str()` Python (repr), bukan JSON.
    #[test]
    fn cast_teks_list_dict_repr() {
        use serde_json::json;
        let list = Value::Json(json!(["a"]));
        assert!(compare(&list, "=", &Value::from("['a']"), Some("Data")).unwrap());
        assert!(!compare(&list, "=", &Value::from("[\"a\"]"), Some("Data")).unwrap());
        let dict = Value::Json(json!({"k": 1}));
        assert!(compare(&dict, "=", &Value::from("{'k': 1}"), Some("Data")).unwrap());
        let mixed = Value::Json(json!([true, null, 1.5]));
        assert!(compare(&mixed, "=", &Value::from("[True, None, 1.5]"), Some("Link")).unwrap());
    }

    /// Temuan review L1c-41: `sanitize_column` pada field kondisi.
    #[test]
    fn sanitize_column_field_kondisi() {
        assert_eq!(
            sanitize_column("category").ok().as_deref(),
            Some("category")
        );
        for (f, want) in [
            ("a,b", "Invalid field name a,b"),
            ("x(y)", "Invalid field name x(y)"),
            ("a;b", "Invalid field name a;b"),
            ("a'b", "Invalid field name a'b"),
            ("a`b", "Invalid field name a`b"),
        ] {
            let e = sanitize_column(f).unwrap_err();
            assert_eq!(
                (e.exc, e.message.as_str()),
                (ExcType::DataError, want),
                "{f}"
            );
        }
        for f in [
            "User",
            "Title",
            "a b,c",
            "x,y--z",
            "a#b",
            "ifnull(a,b)",
            "é",
        ] {
            assert_eq!(
                sanitize_column(f).unwrap_err().exc,
                ExcType::NotImplementedError,
                "{f}"
            );
        }
    }

    #[test]
    fn doctype_diabaikan() {
        assert!(is_ignored("Version"));
        assert!(is_ignored("DocField"));
        assert!(is_ignored("Patch Log"));
        assert!(!is_ignored("KT Rule"));
    }
}
