//! Value formatting for the Version diff (FR-DOC-9): a port of `utils/formatters.py:format_value`,
//! `model/document.py:get_formatted`, `model/meta.py:{get_field_currency, get_field_precision,
//! get_precision_from_currency_format}`, `utils/data.py:{fmt_money, format_date, format_time, format_datetime,
//! format_duration, getdate, get_time, flt}`, `utils/number_format.py:NumberFormat`, `locale.py:get_number_format`,
//! and the date patterns of Babel 2.18 (`babel/dates.py:{format_date, format_time, format_datetime, parse_pattern,
//! tokenize_pattern, DateTimeFormat, get_timezone_gmt}`).
//!
//! DB access (`tabCurrency`, meta, `get_cached_value`, Link titles) goes through [`FormatEnv`]: the request path
//! uses [`CtxEnv`], the golden corpus test (`tests/format_oracle.rs`, gaps G6) uses the data of the oracle corpus.
//! The cache `frappe.local.field_currency` lives for the whole request ([`FieldCurrency`] in `Ctx::ext`).

use crate::num::{self, RoundingMethod};
use crate::{defaults, pyval, serialize, validate};
use indexmap::IndexMap;
use karat_core::dateutil::{ParseEnv, data, iso};
use karat_core::json::py_float_repr;
use karat_core::{
    BoxFuture, Ctx, DocMeta, Document, ExcType, FrappeError, FrappeResult, MetaRow, Value,
};
use serde_json::Value as Json;
use std::collections::HashMap;
use std::sync::Arc;
use time::{Date, PrimitiveDateTime, UtcOffset};

/// `NumberFormat` (`utils/number_format.py:NUMBER_FORMAT_MAP`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NumberFormat {
    pub precision: i64,
    pub decimal_separator: &'static str,
    pub thousands_separator: &'static str,
    pub string: String,
}

impl NumberFormat {
    /// `NumberFormat.from_string(number_format)`: a format outside the map = `KeyError` (`NUMBER_FORMAT_MAP[s]`).
    pub fn from_string(s: &str) -> FrappeResult<Self> {
        let (decimal_separator, thousands_separator, precision) = match s {
            "#,###.##" => (".", ",", 2),
            "#.###,##" => (",", ".", 2),
            "# ###.##" => (".", " ", 2),
            "# ###,##" => (",", " ", 2),
            "#'###.##" => (".", "'", 2),
            "#, ###.##" => (".", ", ", 2),
            "#,##,###.##" => (".", ",", 2),
            "#,###.###" => (".", ",", 3),
            "#.###" => ("", ".", 0),
            "#,###" => ("", ",", 0),
            "#.########" => (".", "", 8),
            other => {
                return Err(FrappeError::new(
                    ExcType::KeyError,
                    karat_core::pystr::repr_str(other),
                ));
            }
        };
        Ok(Self {
            precision,
            decimal_separator,
            thousands_separator,
            string: s.to_owned(),
        })
    }
}

/// `tabCurrency` row read by `fmt_money`, `get_formatted`, and `get_precision_from_currency_format`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CurrencyRow {
    /// Canonical name (`frappe.db.get_value("Currency", x)`; MariaDB compares case-insensitively).
    pub name: String,
    pub symbol: Option<String>,
    pub symbol_on_right: bool,
    pub fraction_units: Option<i64>,
    pub number_format: Option<String>,
}

karat_core::wire_struct!(CurrencyRow {
    name,
    symbol,
    symbol_on_right,
    fraction_units,
    number_format,
});

/// Site/user settings read by `format_value` (loaded once per use through [`FormatSettings::load`]).
#[derive(Debug, Clone, PartialEq)]
pub struct FormatSettings {
    /// `frappe.local.lang` (locale Babel: `lang.replace("-", "_")`).
    pub lang: String,
    /// `get_locale_value("number_format")`; parsed when used (unknown format = `KeyError`).
    pub number_format: String,
    /// `get_user_date_format()`: Language, then the default `date_format`, then `yyyy-mm-dd`.
    pub date_format: String,
    /// `get_user_time_format()`: Language, then the default `time_format`, then `HH:mm:ss`.
    pub time_format: String,
    /// `get_currency_precision()`.
    pub currency_precision: Option<i64>,
    /// `cint(frappe.db.get_default("float_precision")) or 3`.
    pub float_precision: i64,
    /// System Settings `use_number_format_from_currency`.
    pub use_number_format_from_currency: bool,
    /// `get_global_default("hide_currency_symbol") in ("1", "Yes")`.
    pub hide_currency_symbol: bool,
    /// `frappe.db.get_default("currency")`.
    pub default_currency: Option<String>,
    /// System Settings `rounding_method` (checked when `flt` rounds).
    pub rounding_method: Option<String>,
    /// Naive `datetime.now(UTC)`: the Babel instant for dates whose `getdate`/`get_datetime` is None (the oracle
    /// process runs in UTC, so `date.today()` = the UTC date).
    pub now_utc: PrimitiveDateTime,
}

karat_core::wire_struct!(FormatSettings {
    lang,
    number_format,
    date_format,
    time_format,
    currency_precision,
    float_precision,
    use_number_format_from_currency,
    hide_currency_symbol,
    default_currency,
    rounding_method,
    now_utc,
});

impl FormatSettings {
    pub async fn load(ctx: &mut Ctx) -> FrappeResult<Self> {
        let lang = ctx.lang.clone();
        let rows = karat_db::sql(
            &mut ctx.db,
            "SELECT `number_format`, `date_format`, `time_format` FROM `tabLanguage` WHERE `name` = ?",
            &[Value::from(lang.as_str())],
        )
        .await?;
        let lang_value = |key: &str| {
            rows.first()
                .and_then(|r| r.get(key))
                .and_then(pyval::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
        };
        let (lang_number, lang_date, lang_time) = (
            lang_value("number_format"),
            lang_value("date_format"),
            lang_value("time_format"),
        );
        let number_format = match lang_number {
            Some(s) => s,
            None => text_default(ctx, "number_format")
                .await?
                .unwrap_or_else(|| "#,###.##".to_owned()),
        };
        let date_format = match lang_date {
            Some(s) => s,
            None => text_default(ctx, "date_format")
                .await?
                .unwrap_or_else(|| "yyyy-mm-dd".to_owned()),
        };
        let time_format = match lang_time {
            Some(s) => s,
            None => text_default(ctx, "time_format")
                .await?
                .unwrap_or_else(|| "HH:mm:ss".to_owned()),
        };
        let currency_precision = match defaults::get_default(ctx, "currency_precision").await? {
            None => None,
            Some(Json::String(s)) if s.is_empty() => None,
            Some(v) => Some(num::cint(&pyval::from_json(&v))),
        };
        let float_precision = match defaults::get_default(ctx, "float_precision").await? {
            Some(v) => num::cint(&pyval::from_json(&v)),
            None => 0,
        };
        let hide = defaults::as_text(
            defaults::get_global_default(ctx, "hide_currency_symbol")
                .await?
                .as_ref(),
        );
        let default_currency = text_default(ctx, "currency").await?;
        let now = ctx.clock.now_utc().to_offset(UtcOffset::UTC);
        Ok(Self {
            lang,
            number_format,
            date_format,
            time_format,
            currency_precision,
            float_precision: if float_precision == 0 {
                3
            } else {
                float_precision
            },
            use_number_format_from_currency: ctx
                .system_settings
                .truthy("use_number_format_from_currency"),
            hide_currency_symbol: matches!(hide.as_deref(), Some("1" | "Yes")),
            default_currency,
            rounding_method: ctx
                .system_settings
                .get_str("rounding_method")
                .map(str::to_owned),
            now_utc: PrimitiveDateTime::new(now.date(), now.time()),
        })
    }

    /// `get_number_format()`.
    pub fn number_format(&self) -> FrappeResult<NumberFormat> {
        NumberFormat::from_string(&self.number_format)
    }

    /// `rounding_method or get_system_settings("rounding_method")` in `rounded`.
    pub fn rounding(&self) -> FrappeResult<RoundingMethod> {
        RoundingMethod::from_setting(self.rounding_method.as_deref())
    }

    fn today(&self) -> Date {
        self.now_utc.date()
    }
}

async fn text_default(ctx: &mut Ctx, key: &str) -> FrappeResult<Option<String>> {
    Ok(
        defaults::as_text(defaults::get_default(ctx, key).await?.as_ref())
            .filter(|s| !s.is_empty()),
    )
}

/// `frappe.local.field_currency`: `{(doctype, name): {fieldname: currency}}`, filled by `get_field_currency` and
/// alive for the whole request (the old document, which `get_diff` formats first, decides the currency of the new
/// document).
#[derive(Debug, Clone, Default)]
pub struct FieldCurrency {
    map: HashMap<(String, String), IndexMap<String, Value>>,
}

impl FieldCurrency {
    fn key(doctype: &str, name: &Value) -> (String, String) {
        (
            doctype.to_owned(),
            karat_core::json::as_json_compact(&name.to_json()),
        )
    }

    /// `field_currency.get((doctype, name), {}).get(fieldname)` when truthy.
    pub fn get(&self, doctype: &str, name: &Value, fieldname: &str) -> Option<&Value> {
        self.map
            .get(&Self::key(doctype, name))
            .and_then(|m| m.get(fieldname))
            .filter(|v| pyval::truthy(v))
    }

    /// `field_currency.setdefault((doctype, name), {}).setdefault(fieldname, currency)`.
    pub fn set_default(&mut self, doctype: &str, name: &Value, fieldname: &str, currency: Value) {
        self.map
            .entry(Self::key(doctype, name))
            .or_default()
            .entry(fieldname.to_owned())
            .or_insert(currency);
    }
}

/// Data source of `format_value` and `get_diff`. All methods follow the upstream calls one by one.
pub trait FormatEnv: Send {
    fn settings(&self) -> &FormatSettings;
    /// `frappe.local.field_currency`.
    fn field_currency(&mut self) -> &mut FieldCurrency;
    /// The `tabCurrency` row named `name` (`frappe.db.get_value("Currency", name, ..., cache=True)`).
    fn currency<'a>(
        &'a mut self,
        name: &'a str,
    ) -> BoxFuture<'a, FrappeResult<Option<CurrencyRow>>>;
    /// `frappe.get_meta(doctype)`.
    fn meta<'a>(&'a mut self, doctype: &'a str) -> BoxFuture<'a, FrappeResult<Arc<DocMeta>>>;
    /// `frappe.get_cached_value(doctype, name, fieldname)` (None when the document does not exist).
    fn cached_value<'a>(
        &'a mut self,
        doctype: &'a str,
        name: &'a Value,
        fieldname: &'a str,
    ) -> BoxFuture<'a, FrappeResult<Value>>;
    /// `frappe.db.get_values(doctype, {"name": ("in", names)}, ["name", field])`.
    fn name_and_field<'a>(
        &'a mut self,
        doctype: &'a str,
        field: &'a str,
        names: &'a [Value],
    ) -> BoxFuture<'a, FrappeResult<Vec<(Value, Value)>>>;
}

/// [`FormatEnv`] of the request path on top of `Ctx`. [`FieldCurrency`] is taken from `Ctx::ext` and returned on
/// drop.
pub struct CtxEnv<'c> {
    ctx: &'c mut Ctx,
    settings: FormatSettings,
    field_currency: FieldCurrency,
    currencies: HashMap<String, Option<CurrencyRow>>,
}

impl<'c> CtxEnv<'c> {
    pub async fn new(ctx: &'c mut Ctx) -> FrappeResult<Self> {
        let settings = FormatSettings::load(ctx).await?;
        let field_currency = ctx.ext.remove::<FieldCurrency>().unwrap_or_default();
        Ok(Self {
            ctx,
            settings,
            field_currency,
            currencies: HashMap::new(),
        })
    }
}

impl Drop for CtxEnv<'_> {
    fn drop(&mut self) {
        let fc = std::mem::take(&mut self.field_currency);
        self.ctx.ext.insert(fc);
    }
}

impl FormatEnv for CtxEnv<'_> {
    fn settings(&self) -> &FormatSettings {
        &self.settings
    }

    fn field_currency(&mut self) -> &mut FieldCurrency {
        &mut self.field_currency
    }

    fn currency<'a>(
        &'a mut self,
        name: &'a str,
    ) -> BoxFuture<'a, FrappeResult<Option<CurrencyRow>>> {
        Box::pin(async move {
            if let Some(hit) = self.currencies.get(name) {
                return Ok(hit.clone());
            }
            let rows = karat_db::sql(
                &mut self.ctx.db,
                "SELECT `name`, `symbol`, `symbol_on_right`, `fraction_units`, `number_format` FROM `tabCurrency` \
                 WHERE `name` = ? ORDER BY `creation` DESC LIMIT 1",
                &[Value::from(name)],
            )
            .await?;
            let row = rows.first().map(|r| {
                let get = |k: &str| r.get(k).cloned().unwrap_or(Value::Null);
                let text = |k: &str| {
                    pyval::as_str(&get(k))
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned)
                };
                CurrencyRow {
                    name: pyval::cstr(&get("name")),
                    symbol: text("symbol"),
                    symbol_on_right: pyval::truthy(&get("symbol_on_right")),
                    fraction_units: Some(num::cint(&get("fraction_units"))).filter(|n| *n != 0),
                    number_format: text("number_format"),
                }
            });
            self.currencies.insert(name.to_owned(), row.clone());
            Ok(row)
        })
    }

    fn meta<'a>(&'a mut self, doctype: &'a str) -> BoxFuture<'a, FrappeResult<Arc<DocMeta>>> {
        Box::pin(async move { Ok(karat_meta::get_meta(self.ctx, doctype).await?) })
    }

    fn cached_value<'a>(
        &'a mut self,
        doctype: &'a str,
        name: &'a Value,
        fieldname: &'a str,
    ) -> BoxFuture<'a, FrappeResult<Value>> {
        Box::pin(async move {
            Ok(
                match crate::load::get_doc_by(self.ctx, doctype, name, false).await? {
                    Some(loaded) => loaded.doc.get(fieldname).cloned().unwrap_or(Value::Null),
                    None => Value::Null,
                },
            )
        })
    }

    fn name_and_field<'a>(
        &'a mut self,
        doctype: &'a str,
        field: &'a str,
        names: &'a [Value],
    ) -> BoxFuture<'a, FrappeResult<Vec<(Value, Value)>>> {
        Box::pin(async move {
            if names.is_empty() {
                return Ok(Vec::new());
            }
            let sql = format!(
                "SELECT `name`, {} FROM {} WHERE `name` IN ({}) ORDER BY `creation` DESC",
                karat_db::quote_ident(field),
                karat_db::quote_ident(&karat_db::table_name(doctype)),
                vec!["?"; names.len()].join(", ")
            );
            let rows = karat_db::sql(&mut self.ctx.db, &sql, names).await?;
            Ok(rows
                .into_iter()
                .map(|r| {
                    let name = r.get("name").cloned().unwrap_or(Value::Null);
                    let value = r.get(field).cloned().unwrap_or(Value::Null);
                    (name, value)
                })
                .collect())
        })
    }
}

/// `frappe.db.get_value("Currency", currency, ...)` for a currency value from the document (`cstr` for non-text:
/// Link values are already validated as `str | int` before `save_version`).
async fn currency_row(
    env: &mut dyn FormatEnv,
    currency: &Value,
) -> FrappeResult<Option<CurrencyRow>> {
    let name = pyval::cstr(currency);
    env.currency(&name).await
}

/// `flt(value, precision)`: `float(s)` fails -> 0.0 without reading the rounding method; otherwise `rounded` with
/// the System Settings method (`InvalidRoundingMethod` is passed on by `flt`).
fn flt_prec(settings: &FormatSettings, v: &Value, precision: i64) -> FrappeResult<f64> {
    let parses = match v {
        Value::Null => false,
        Value::Int(_) | Value::Float(_) | Value::Json(Json::Bool(_) | Json::Number(_)) => true,
        other => match pyval::as_str(other) {
            Some(s) => karat_core::pystr::py_float_str(&s.replace(',', "")).is_some(),
            None => false,
        },
    };
    if !parses {
        return Ok(0.0);
    }
    Ok(num::flt_prec(v, precision, settings.rounding()?))
}

/// `fmt_money(amount, precision, currency)` with the user's `number_format`.
pub async fn fmt_money(
    env: &mut dyn FormatEnv,
    amount: &Value,
    precision: i64,
    currency: Option<&Value>,
) -> FrappeResult<String> {
    let nf = env.settings().number_format()?;
    let mut precision = precision;
    let amount = match amount {
        Value::Null => Value::Int(0),
        v if pyval::as_str(v).is_some() => Value::Float(flt_prec(env.settings(), v, precision)?),
        other => other.clone(),
    };
    if !nf.decimal_separator.is_empty() {
        // `str(round(amount % 1, precision))`.
        let decimals_after = match &amount {
            Value::Int(_) | Value::Json(Json::Bool(_)) => "0".to_owned(),
            Value::Float(f) => py_float_repr(num::py_round(f.rem_euclid(1.0), precision)),
            other => {
                return Err(FrappeError::new(
                    ExcType::TypeError,
                    format!(
                        "unsupported operand type(s) for %: '{}' and 'int'",
                        pyval::py_type_name(other)
                    ),
                ));
            }
        };
        let decimals = decimals_after
            .split_once('.')
            .map_or(decimals_after.as_str(), |(_, d)| d);
        if precision > 2 {
            let len = decimals.chars().count() as i64;
            if len < 3 {
                precision = match currency {
                    Some(c) => {
                        let fraction = currency_row(env, c)
                            .await?
                            .and_then(|r| r.fraction_units)
                            .unwrap_or(100);
                        fraction.to_string().len() as i64 - 1
                    }
                    None => nf.precision,
                };
            } else if len < precision {
                precision = len;
            }
        }
    }
    let prec = usize::try_from(precision.max(0)).unwrap_or(0);
    let formatted = format!("{:.prec$}", num::py_round(num::flt(&amount), precision));
    let decimals = formatted
        .split_once('.')
        .map(|(_, d)| d.to_owned())
        .unwrap_or_default();
    let as_float = karat_core::pystr::py_float_str(&formatted).unwrap_or(0.0);
    let minus = if as_float < 0.0 { "-" } else { "" };
    let mut int_part = py_float_repr(as_float.abs())
        .split('.')
        .next()
        .unwrap_or_default()
        .to_owned();
    let mut parts: Vec<String> = Vec::new();
    if int_part.chars().count() > 3 {
        let split = int_part.len() - 3;
        parts.push(int_part[split..].to_owned());
        int_part.truncate(split);
        let group = if nf.string == "#,##,###.##" { 2 } else { 3 };
        while int_part.len() > group {
            let split = int_part.len() - group;
            parts.push(int_part[split..].to_owned());
            int_part.truncate(split);
        }
    }
    parts.push(int_part);
    parts.reverse();
    let mut out = parts.join(nf.thousands_separator);
    if precision != 0 && !nf.decimal_separator.is_empty() {
        out.push_str(nf.decimal_separator);
        out.push_str(&decimals);
    }
    if out != "0" {
        out = format!("{minus}{out}");
    }
    if let Some(c) = currency
        && !env.settings().hide_currency_symbol
    {
        let row = currency_row(env, c).await?;
        let symbol = row
            .as_ref()
            .and_then(|r| r.symbol.clone())
            .unwrap_or_else(|| pyval::cstr(c));
        // STUB S-MISC-05: `frappe._(symbol)` = identity (the translation catalogue is not read yet).
        out = if row.is_some_and(|r| r.symbol_on_right) {
            format!("{out} {symbol}")
        } else {
            format!("{symbol} {out}")
        };
    }
    Ok(out)
}

/// `get_field_currency(df, doc)`: the currency from `options` (another `fieldname` in the document, or
/// `doctype:link:field`), through the [`FieldCurrency`] cache. Only truthy values are returned.
pub async fn get_field_currency(
    env: &mut dyn FormatEnv,
    df: &MetaRow,
    doc: Option<&Document>,
) -> FrappeResult<Option<Value>> {
    let Some(options) = df.options().filter(|o| !o.is_empty()) else {
        return Ok(None);
    };
    let Some(doc) = doc else {
        return Ok(None);
    };
    let fieldname = df.fieldname().unwrap_or_default();
    let doctype = doc.doctype.as_str();
    let name = doc.get("name").cloned().unwrap_or(Value::Null);
    let parent = doc.get("parent").filter(|p| pyval::truthy(p)).cloned();
    let cached = env
        .field_currency()
        .get(doctype, &name, fieldname)
        .is_some()
        || parent
            .as_ref()
            .is_some_and(|p| env.field_currency().get(doctype, p, fieldname).is_some());
    if !cached {
        let mut ref_docname = parent.clone().unwrap_or_else(|| name.clone());
        let mut currency = Value::Null;
        if options.contains(':') {
            let split: Vec<&str> = options.split(':').collect();
            if let [link_doctype, link_field, value_field] = split.as_slice()
                && let Some(link_value) = doc.get(link_field).filter(|v| pyval::truthy(v))
            {
                currency = env
                    .cached_value(link_doctype, link_value, value_field)
                    .await?;
            }
        } else {
            currency = doc.get(options).cloned().unwrap_or(Value::Null);
            if let Some(parenttype) = doc.get("parenttype").filter(|p| pyval::truthy(p)) {
                if pyval::truthy(&currency) {
                    ref_docname = name.clone();
                } else {
                    // A child row without `parent_doc` (Karat always passes the parent through `get_formatted`, so
                    // this branch is only for other callers): the value of the parent field from the DB.
                    let parenttype = pyval::cstr(parenttype);
                    if env.meta(&parenttype).await?.has_field(options)
                        && let Some(p) = &parent
                    {
                        currency = env.cached_value(&parenttype, p, options).await?;
                    }
                }
            }
        }
        if pyval::truthy(&currency) {
            env.field_currency()
                .set_default(doctype, &ref_docname, fieldname, currency);
        }
    }
    let fc = env.field_currency();
    Ok(fc
        .get(doctype, &name, fieldname)
        .or_else(|| parent.as_ref().and_then(|p| fc.get(doctype, p, fieldname)))
        .cloned())
}

/// `get_precision_from_currency_format(currency)`.
async fn precision_from_currency_format(
    env: &mut dyn FormatEnv,
    currency: Option<&Value>,
) -> FrappeResult<i64> {
    let number_format = env.settings().number_format()?;
    if env.settings().use_number_format_from_currency {
        let currency_format = match currency {
            Some(c) => currency_row(env, c).await?.and_then(|r| r.number_format),
            None => None,
        };
        if let Some(cf) = currency_format {
            return Ok(NumberFormat::from_string(&cf)?.precision);
        }
    }
    Ok(number_format.precision)
}

/// `get_field_precision(df, doc)`.
pub async fn get_field_precision(
    env: &mut dyn FormatEnv,
    df: &MetaRow,
    doc: Option<&Document>,
) -> FrappeResult<i64> {
    if let Some(p) = df.get("precision").filter(|p| pyval::truthy(p)) {
        return Ok(num::cint(p));
    }
    if df.fieldtype() == "Currency" {
        if let Some(cp) = env.settings().currency_precision {
            return Ok(cp);
        }
        let currency = get_field_currency(env, df, doc).await?;
        return precision_from_currency_format(env, currency.as_ref()).await;
    }
    Ok(env.settings().float_precision)
}

/// `BLOCK_TAGS_PATTERN = (<br|<div|<p)`.
fn has_block_tags(s: &str) -> bool {
    s.contains("<br") || s.contains("<div") || s.contains("<p")
}

/// Python's `str(value)` (f-string) for a document value.
fn py_str(v: &Value) -> FrappeResult<String> {
    Ok(match v {
        Value::Time(td) => serialize::py_str_timedelta(*td),
        Value::Json(j @ (Json::Array(_) | Json::Object(_))) => {
            pyval::py_repr_json(j).ok_or_else(|| {
                // Only Text Editor (blacklisted by get_diff) and the `__link_titles` key for Link values (validated as
                // `str | int` before save_version) use str() on a list/dict.
                FrappeError::internal("str() of a list/dict with non-ASCII text in format_value")
            })?
        }
        other => pyval::cstr(other),
    })
}

fn attribute_error(type_name: &str, attr: &str) -> FrappeError {
    FrappeError::new(
        ExcType::AttributeError,
        format!("'{type_name}' object has no attribute '{attr}'"),
    )
}

/// `Document.get_formatted(fieldname)` for field `df` of `doc`; `parent` = `doc.parent_doc` (child row).
pub async fn get_formatted(
    env: &mut dyn FormatEnv,
    doc: &Document,
    parent: Option<&Document>,
    df: &MetaRow,
) -> FrappeResult<Value> {
    let fieldname = df.fieldname().unwrap_or_default();
    let mut currency: Option<String> = None;
    if df.fieldtype() == "Currency"
        && let Some(currency_field) = df.options().filter(|o| !o.is_empty())
        && let Some(currency_value) = doc.get(currency_field).filter(|v| pyval::truthy(v))
    {
        // `frappe.db.get_value("Currency", currency_value, cache=True)`: canonical name or None.
        currency = currency_row(env, currency_value).await?.map(|r| r.name);
    }
    let mut value = doc.get(fieldname).cloned().unwrap_or(Value::Null);
    let fmt_doc = parent.unwrap_or(doc);
    if fmt_doc.get("absolute_value").is_some_and(pyval::truthy) {
        value = match value {
            Value::Int(i) => Value::Int(i.saturating_abs()),
            Value::Float(f) => Value::Float(f.abs()),
            Value::Json(Json::Bool(b)) => Value::Int(i64::from(b)),
            other => other,
        };
    }
    format_value(env, &value, df, Some(fmt_doc), currency.as_deref()).await
}

/// `format_value(value, df, doc, currency)` (`translated=False`, `format=None`).
///
/// `Markdown Editor` and `Table MultiSelect` are not reachable from `get_diff` (a blacklisted fieldtype and a table
/// field that is never formatted); both are internal errors, not replicated behaviour.
pub async fn format_value(
    env: &mut dyn FormatEnv,
    value: &Value,
    df: &MetaRow,
    doc: Option<&Document>,
    currency: Option<&str>,
) -> FrappeResult<Value> {
    let value = if value.is_null() {
        Value::Str(String::new())
    } else {
        value.clone()
    };
    let fieldtype = df.fieldtype();
    match fieldtype {
        "Date" => return Ok(Value::Str(format_date(env.settings(), &value)?)),
        "Datetime" => {
            return Ok(format_datetime(env.settings(), &value)?.map_or(Value::Null, Value::Str));
        }
        // `try: format_time(value) except ParserError: format_timedelta(value)`.
        "Time" => {
            return match format_time(env.settings(), &value) {
                Err(e) if e.exc == ExcType::ParserError => Ok(Value::Str(format_timedelta_str(
                    pyval::as_str(&value).unwrap_or_default(),
                ))),
                other => other.map(Value::Str),
            };
        }
        _ => {}
    }
    if matches!(fieldtype, "Int" | "Float" | "Currency" | "Percent")
        && pyval::py_eq(&value, &Value::Int(0))
        && df.truthy("print_hide_if_no_value")
    {
        return Ok(Value::Str(String::new()));
    }
    let currency = currency.filter(|c| !c.is_empty()).map(Value::from);
    match fieldtype {
        "Currency" => {
            let default_currency = env.settings().default_currency.clone();
            let currency = match currency {
                Some(c) => Some(c),
                None => match get_field_currency(env, df, doc).await? {
                    Some(c) => Some(c),
                    None => default_currency.map(Value::Str),
                },
            };
            let precision = get_field_precision(env, df, doc).await?;
            Ok(Value::Str(
                fmt_money(env, &value, precision, currency.as_ref()).await?,
            ))
        }
        "Float" => {
            let mut precision = get_field_precision(env, df, doc).await?;
            let currency = match currency {
                Some(c) => Some(c),
                None => get_field_currency(env, df, doc).await?,
            };
            if df.options().is_none_or(str::is_empty) {
                // Show 1.000000 as 1.
                let text = pyval::cstr(&value);
                let mut parts = text.split('.');
                parts.next();
                match parts.next() {
                    None => precision = 0,
                    Some(frac) if num::cint(&Value::from(frac)) == 0 => precision = 0,
                    Some(_) => {}
                }
            }
            Ok(Value::Str(
                fmt_money(env, &value, precision, currency.as_ref()).await?,
            ))
        }
        "Int" => Ok(Value::Str(if pyval::as_str(&value) == Some("") {
            String::new()
        } else {
            num::cint(&value).to_string()
        })),
        "Percent" => Ok(Value::Str(format!(
            "{}%",
            py_float_repr(flt_prec(env.settings(), &value, 2)?)
        ))),
        "Text" | "Small Text" | "Long Text" => {
            let Some(s) = pyval::as_str(&value) else {
                return Err(FrappeError::new(
                    ExcType::TypeError,
                    format!(
                        "expected string or bytes-like object, got '{}'",
                        pyval::py_type_name(&value)
                    ),
                ));
            };
            if !has_block_tags(s) {
                return Ok(Value::Str(s.replace('\n', "<br>")));
            }
            Ok(value)
        }
        "Markdown Editor" | "Table MultiSelect" => Err(FrappeError::internal(format!(
            "format_value {fieldtype} is not reachable from the Version diff"
        ))),
        "Duration" => Ok(Value::Str(format_duration(
            num::cint(&value),
            df.truthy("hide_days"),
        ))),
        "Text Editor" => Ok(Value::Str(format!(
            "<div class='ql-snow'>{}</div>",
            py_str(&value)?
        ))),
        "Link" | "Dynamic Link" => format_link(env, value, df, doc).await,
        // STUB S-MISC-05: `frappe._(value, context=df.parent)` for Select = identity.
        _ => Ok(value),
    }
}

/// The Link/Dynamic Link branch of `format_value`: the title from `doc.__link_titles` (`"<doctype>::<value>"`).
async fn format_link(
    env: &mut dyn FormatEnv,
    value: Value,
    df: &MetaRow,
    doc: Option<&Document>,
) -> FrappeResult<Value> {
    let Some(doc) = doc else {
        return Ok(value);
    };
    let titles = doc.get("__link_titles").cloned().unwrap_or(Value::Null);
    if !pyval::truthy(&titles) {
        return Ok(value);
    }
    let Some(options) = df.options().filter(|o| !o.is_empty()) else {
        return Ok(value);
    };
    let mut doctype = options.to_owned();
    if df.fieldtype() == "Dynamic Link" {
        let Some(parent) = df.get_str("parent").filter(|p| !p.is_empty()) else {
            return Ok(value);
        };
        let meta = env.meta(parent).await?;
        let Some(field) = meta.get_field(options) else {
            return Err(attribute_error("NoneType", "options"));
        };
        doctype = match field.get("options") {
            None | Some(Value::Null) => "None".to_owned(),
            Some(v) => py_str(v)?,
        };
    }
    match &titles {
        Value::Json(Json::Object(map)) => {
            let key = format!("{doctype}::{}", py_str(&value)?);
            Ok(map.get(&key).map_or(value, pyval::from_json))
        }
        other => Err(attribute_error(pyval::py_type_name(other), "get")),
    }
}

/// `format_duration(cint(seconds), hide_days)`.
pub fn format_duration(seconds: i64, hide_days: bool) -> String {
    let negative = seconds < 0;
    let seconds = seconds.unsigned_abs();
    let days = if hide_days { 0 } else { seconds / 86_400 };
    let hours = if hide_days {
        seconds / 3600
    } else {
        (seconds % 86_400) / 3600
    };
    let minutes = (seconds % 3600) / 60;
    let secs = seconds % 60;
    let mut parts = Vec::new();
    for (n, unit) in [(days, "d"), (hours, "h"), (minutes, "m"), (secs, "s")] {
        if n != 0 {
            parts.push(format!("{n}{unit}"));
        }
    }
    let out = parts.join(" ");
    if negative && !out.is_empty() {
        format!("-{out}")
    } else {
        out
    }
}

/// `datetime.date.fromisoformat(s)` of CPython 3.14 ([`karat_core::dateutil::iso::date_fromisoformat`]: 7, 8, or
/// 10 bytes, ISO week dates, the rest of the text after the date is not checked).
pub fn parse_iso_date(s: &str) -> Option<Date> {
    iso::date_fromisoformat(s)
}

/// Environment of `dateutil.parser.parse` for the clock [`FormatSettings::now_utc`] (today in UTC of the oracle
/// process).
fn parse_env(settings: &FormatSettings) -> ParseEnv {
    ParseEnv::at(settings.now_utc.assume_utc())
}

/// `getdate(value)` for a truthy value: None for `is_invalid_date_string` (not text, `0001-01-01...`), text through
/// `date.fromisoformat` and then `dateutil.parser.parse(...).date()` ([`karat_core::dateutil::data::getdate`];
/// broken text `ValidationError` "... is not a valid date string.").
pub(crate) fn getdate(value: &Value, env: &ParseEnv) -> FrappeResult<Option<Date>> {
    match value {
        Value::Datetime(dt) => Ok(Some(dt.date())),
        Value::Date(d) => Ok(Some(*d)),
        other => match pyval::as_str(other) {
            None => Ok(None),
            Some(s) => data::getdate(s, env, false),
        },
    }
}

/// `getdate(value)`: falsy value = `today`.
pub fn getdate_or(
    settings: &FormatSettings,
    value: &Value,
    today: Date,
) -> FrappeResult<Option<Date>> {
    match pyval::truthy(value) {
        true => getdate(value, &parse_env(settings)),
        false => Ok(Some(today)),
    }
}

pub use karat_core::dateutil::iso::{PyTime, datetime_fromisoformat, time_fromisoformat};

/// `get_time(value)` for a truthy value: text through `time.fromisoformat`, `dateutil.parser.parse(...).time()`,
/// then `parse_timedelta` ([`karat_core::dateutil::data::get_time`]).
fn get_time(value: &Value, env: &ParseEnv) -> FrappeResult<PyTime> {
    match value {
        Value::Datetime(dt) => Ok(PyTime {
            hour: dt.hour(),
            minute: dt.minute(),
            second: dt.second(),
            micro: dt.microsecond(),
            offset: None,
        }),
        Value::Time(td) => {
            // `(datetime.datetime.min + timedelta).time()`.
            let us = td.whole_microseconds();
            let max_us: i128 = 3_652_059 * 86_400_000_000 - 1;
            if !(0..=max_us).contains(&us) {
                return Err(overflow_error("date value out of range"));
            }
            let day_us = us % 86_400_000_000;
            let secs = day_us / 1_000_000;
            Ok(PyTime {
                hour: u8::try_from(secs / 3600).unwrap_or(0),
                minute: u8::try_from((secs / 60) % 60).unwrap_or(0),
                second: u8::try_from(secs % 60).unwrap_or(0),
                micro: u32::try_from(day_us % 1_000_000).unwrap_or(0),
                offset: None,
            })
        }
        other => match pyval::as_str(other) {
            Some(s) => data::get_time(s, env),
            None => Err(FrappeError::new(
                ExcType::TypeError,
                "fromisoformat: argument must be str",
            )),
        },
    }
}

/// `format_timedelta(o)` for text (`total_seconds = cint(o)`), the `except ParserError` branch of `format_value`
/// for Time.
fn format_timedelta_str(s: &str) -> String {
    let total = karat_core::pystr::cint_str(s);
    let (hours, rest) = (total.div_euclid(3600), total.rem_euclid(3600));
    format!("{hours}:{:02}:{:02}", rest / 60, rest % 60)
}

fn overflow_error(message: &str) -> FrappeError {
    FrappeError::new(ExcType::OverflowError, message)
}

/// `format_date(value)` (`formatdate`) with the user's `date_format`.
pub fn format_date(settings: &FormatSettings, value: &Value) -> FrappeResult<String> {
    format_date_as(settings, value, &settings.date_format)
}

/// `format_date(value, pattern)`.
pub fn format_date_as(
    settings: &FormatSettings,
    value: &Value,
    pattern: &str,
) -> FrappeResult<String> {
    if !pyval::truthy(value) {
        return Ok(String::new());
    }
    let date = getdate(value, &parse_env(settings))?;
    let pattern = pattern.replace("mm", "MM").replace('Y', "y");
    let instant = babel::Instant::date(date.unwrap_or_else(|| settings.today()));
    match babel::format(&settings.lang, &pattern, &instant)? {
        Some(out) => Ok(out),
        None => {
            let Some(date) = date else {
                return Err(attribute_error("NoneType", "strftime"));
            };
            let fallback = pattern
                .replace("MM", "%m")
                .replace("dd", "%d")
                .replace("yyyy", "%Y");
            babel::strftime(&fallback, &babel::Instant::date(date))
        }
    }
}

/// `format_time(value)` with the user's `time_format`. `ParserError` from `dateutil` passes on to [`format_value`]
/// (the `format_timedelta` branch).
pub fn format_time(settings: &FormatSettings, value: &Value) -> FrappeResult<String> {
    if !pyval::truthy(value) {
        return Ok(String::new());
    }
    let t = get_time(value, &parse_env(settings))?;
    let instant = babel::Instant::time(settings.today(), t);
    match babel::format(&settings.lang, &settings.time_format, &instant)? {
        Some(out) => Ok(out),
        None => Ok(format!("{:02}:{:02}:{:02}", t.hour, t.minute, t.second)),
    }
}

/// `format_datetime(value)`: None (JSON `null`) for a falsy value.
pub fn format_datetime(settings: &FormatSettings, value: &Value) -> FrappeResult<Option<String>> {
    if !pyval::truthy(value) {
        return Ok(None);
    }
    if matches!(value, Value::Time(_)) {
        // `get_datetime(timedelta)` returns a timedelta; Babel's `_ensure_datetime_tzinfo` reads `.tzinfo`.
        return Err(attribute_error("datetime.timedelta", "tzinfo"));
    }
    let dt = validate::get_datetime_env(value, &parse_env(settings))?;
    let pattern = format!(
        "{} {}",
        settings.date_format.replace("mm", "MM"),
        settings.time_format
    );
    let (wall, offset) = match dt {
        Some(validate::PyDatetime::Naive(d)) => (d, 0),
        Some(validate::PyDatetime::Aware(d, o)) => (d, o),
        None => (settings.now_utc, 0),
    };
    let instant = babel::Instant::datetime(wall, offset);
    match babel::format(&settings.lang, &pattern, &instant)? {
        Some(out) => Ok(Some(out)),
        None => match dt {
            None => Err(attribute_error("NoneType", "strftime")),
            Some(_) => babel::strftime("%Y-%m-%d %H:%M:%S", &instant).map(Some),
        },
    }
}

/// Babel 2.18 date patterns (`babel/dates.py`) with the CLDR data of `en`.
mod babel {
    use karat_core::{FrappeError, FrappeResult};
    use time::{Date, Month, PrimitiveDateTime};

    /// Base language codes that have locale data in Babel 2.18 (`localedata.locale_identifiers()` without `_`).
    const BASE_LOCALES: &[&str] = &[
        "aa", "ab", "af", "agq", "ak", "am", "an", "ann", "apc", "ar", "arn", "as", "asa", "ast",
        "az", "ba", "bal", "bas", "be", "bem", "bew", "bez", "bg", "bgc", "bgn", "bho", "blo",
        "blt", "bm", "bn", "bo", "br", "brx", "bs", "bss", "byn", "ca", "cad", "cch", "ccp", "ce",
        "ceb", "cgg", "cho", "chr", "cic", "ckb", "co", "cop", "cs", "csw", "cu", "cv", "cy", "da",
        "dav", "de", "dje", "doi", "dsb", "dua", "dv", "dyo", "dz", "ebu", "ee", "el", "en", "eo",
        "es", "et", "eu", "ewo", "fa", "ff", "fi", "fil", "fo", "fr", "frr", "fur", "fy", "ga",
        "gaa", "gd", "gez", "gl", "gn", "gsw", "gu", "guz", "gv", "ha", "haw", "he", "hi", "hnj",
        "hr", "hsb", "ht", "hu", "hy", "ia", "id", "ie", "ig", "ii", "io", "is", "it", "iu", "ja",
        "jbo", "jgo", "jmc", "jv", "ka", "kaa", "kab", "kaj", "kam", "kcg", "kde", "kea", "ken",
        "kgp", "khq", "ki", "kk", "kkj", "kl", "kln", "km", "kn", "ko", "kok", "kpe", "ks", "ksb",
        "ksf", "ksh", "ku", "kw", "kxv", "ky", "la", "lag", "lb", "lg", "lij", "lkt", "lld", "lmo",
        "ln", "lo", "lrc", "lt", "ltg", "lu", "luo", "luy", "lv", "mai", "mas", "mdf", "mer",
        "mfe", "mg", "mgh", "mgo", "mhn", "mi", "mic", "mk", "ml", "mn", "mni", "moh", "mr", "ms",
        "mt", "mua", "mus", "my", "myv", "mzn", "naq", "nb", "nd", "nds", "ne", "nl", "nmg", "nn",
        "nnh", "no", "nqo", "nr", "nso", "nus", "nv", "ny", "nyn", "oc", "om", "or", "os", "osa",
        "pa", "pap", "pcm", "pis", "pl", "prg", "ps", "pt", "qu", "quc", "raj", "rhg", "rif", "rm",
        "rn", "ro", "rof", "ru", "rw", "rwk", "sa", "sah", "saq", "sat", "sbp", "sc", "scn", "sd",
        "sdh", "se", "seh", "ses", "sg", "shi", "shn", "si", "sid", "sk", "skr", "sl", "sma",
        "smj", "smn", "sms", "sn", "so", "sq", "sr", "ss", "ssy", "st", "su", "sv", "sw", "syr",
        "szl", "ta", "te", "teo", "tg", "th", "ti", "tig", "tk", "tn", "to", "tok", "tpi", "tr",
        "trv", "trw", "ts", "tt", "twq", "tyv", "tzm", "ug", "uk", "ur", "uz", "vai", "ve", "vec",
        "vi", "vmw", "vo", "vun", "wa", "wae", "wal", "wbp", "wo", "xh", "xnr", "xog", "yav", "yi",
        "yo", "yrl", "yue", "za", "zgh", "zh", "zu",
    ];

    /// Languages with a territory in the oracle's `tabLanguage` that `Locale.parse` accepts (corpus `languages`).
    const REGIONAL_LOCALES: &[&str] = &[
        "en-gb", "en-us", "es-ar", "es-bo", "es-cl", "es-co", "es-do", "es-ec", "es-gt", "es-mx",
        "es-ni", "es-pe", "pt-br", "sr-cs", "zh-tw",
    ];

    const ERAS: [&str; 3] = ["AD", "Anno Domini", "A"];
    const QUARTERS_WIDE: [&str; 4] = ["1st quarter", "2nd quarter", "3rd quarter", "4th quarter"];
    const MONTHS: [[&str; 12]; 3] = [
        [
            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
        ],
        [
            "January",
            "February",
            "March",
            "April",
            "May",
            "June",
            "July",
            "August",
            "September",
            "October",
            "November",
            "December",
        ],
        ["J", "F", "M", "A", "M", "J", "J", "A", "S", "O", "N", "D"],
    ];
    /// `weekday()` 0 = Monday; widths abbreviated, wide, narrow, short.
    const DAYS: [[&str; 7]; 4] = [
        ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"],
        [
            "Monday",
            "Tuesday",
            "Wednesday",
            "Thursday",
            "Friday",
            "Saturday",
            "Sunday",
        ],
        ["M", "T", "W", "T", "F", "S", "S"],
        ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"],
    ];

    /// Locales accepted by `Locale.parse`: `en` (data ported) or another one (numeric fields only).
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Loc {
        En,
        Other,
    }

    fn locale(lang: &str) -> FrappeResult<Loc> {
        if lang.eq_ignore_ascii_case("en") {
            return Ok(Loc::En);
        }
        let norm = lang.replace('_', "-").to_ascii_lowercase();
        if BASE_LOCALES.contains(&norm.as_str()) || REGIONAL_LOCALES.contains(&norm.as_str()) {
            return Ok(Loc::Other);
        }
        Err(not_ported(format!("Babel locale {lang:?}")))
    }

    /// CLDR data other than `en` and the parts of Babel that are not ported yet.
    fn not_ported(what: String) -> FrappeError {
        // STUB S-MISC-05: localisation of format_value for Version (CLDR data other than `en`, zone names, day periods,
        // standard patterns, other strftime directives) is answered with D-4.
        FrappeError::not_implemented(what)
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Kind {
        Date,
        Time,
        Datetime,
    }

    /// Value formatted by `DateTimeFormat` (`date`, `time` with tzinfo, or `datetime` with tzinfo).
    #[derive(Debug, Clone, Copy)]
    pub(super) struct Instant {
        kind: Kind,
        date: Date,
        hour: u8,
        minute: u8,
        second: u8,
        micro: u32,
        /// Zone offset in seconds (naive = UTC, `_ensure_datetime_tzinfo`).
        offset: i32,
    }

    impl Instant {
        pub(super) fn date(date: Date) -> Self {
            Self {
                kind: Kind::Date,
                date,
                hour: 0,
                minute: 0,
                second: 0,
                micro: 0,
                offset: 0,
            }
        }

        /// `time` (the date `today` is only for `_get_datetime(time)` in zone fields).
        pub(super) fn time(today: Date, t: super::PyTime) -> Self {
            Self {
                kind: Kind::Time,
                date: today,
                hour: t.hour,
                minute: t.minute,
                second: t.second,
                micro: t.micro,
                offset: t
                    .offset
                    .map_or(0, karat_core::dateutil::iso::offset_floor_seconds),
            }
        }

        pub(super) fn datetime(dt: PrimitiveDateTime, offset: i32) -> Self {
            Self {
                kind: Kind::Datetime,
                date: dt.date(),
                hour: dt.hour(),
                minute: dt.minute(),
                second: dt.second(),
                micro: dt.microsecond(),
                offset,
            }
        }

        /// Date attributes (`self.value.year`, ...): `time` does not have them.
        fn d(&self, attr: &str) -> Result<Date, Eval> {
            if self.kind == Kind::Time {
                return Err(Eval::Err(super::attribute_error("datetime.time", attr)));
            }
            Ok(self.date)
        }

        /// Time attributes (`self.value.hour`, ...): `date` does not have them.
        fn t(&self, attr: &str) -> Result<(), Eval> {
            if self.kind == Kind::Date {
                return Err(Eval::Err(super::attribute_error("datetime.date", attr)));
            }
            Ok(())
        }
    }

    /// Result of evaluating a field: `ValueError` (Frappe falls back to strftime) or another exception.
    enum Eval {
        Fallback,
        Err(FrappeError),
    }

    impl From<FrappeError> for Eval {
        fn from(e: FrappeError) -> Self {
            Eval::Err(e)
        }
    }

    enum Tok {
        Chars(String),
        Field(char, usize),
    }

    /// `PATTERN_CHARS`: allowed lengths (None = any).
    fn limits(c: char) -> Option<Option<&'static [usize]>> {
        Some(match c {
            'G' | 'Q' | 'q' | 'M' | 'L' | 'a' | 'b' | 'B' | 'Z' | 'x' | 'X' => {
                Some(&[1, 2, 3, 4, 5])
            }
            'y' | 'Y' | 'u' | 'g' | 'S' | 'A' => None,
            'w' | 'd' | 'h' | 'H' | 'K' | 'k' | 'm' | 's' => Some(&[1, 2]),
            'W' | 'F' => Some(&[1]),
            'D' => Some(&[1, 2, 3]),
            'E' | 'e' => Some(&[1, 2, 3, 4, 5, 6]),
            'c' => Some(&[1, 3, 4, 5, 6]),
            'z' | 'V' => Some(&[1, 2, 3, 4]),
            'O' | 'v' => Some(&[1, 4]),
            _ => return None,
        })
    }

    /// `tokenize_pattern(pattern)`.
    fn tokenize(pattern: &str) -> Vec<Tok> {
        let mut result = Vec::new();
        let mut quotebuf: Option<String> = None;
        let mut charbuf = String::new();
        let mut field: Option<(char, usize)> = None;
        let flush_chars = |charbuf: &mut String, result: &mut Vec<Tok>| {
            result.push(Tok::Chars(charbuf.replace('\0', "'")));
            charbuf.clear();
        };
        for ch in pattern.replace("''", "\0").chars() {
            match quotebuf.as_mut() {
                None => {
                    if ch == '\'' {
                        if let Some((c, n)) = field.take() {
                            result.push(Tok::Field(c, n));
                        } else if !charbuf.is_empty() {
                            flush_chars(&mut charbuf, &mut result);
                        }
                        quotebuf = Some(String::new());
                    } else if limits(ch).is_some() {
                        if !charbuf.is_empty() {
                            flush_chars(&mut charbuf, &mut result);
                        }
                        match field.as_mut() {
                            Some((c, n)) if *c == ch => *n += 1,
                            _ => {
                                if let Some((c, n)) = field.take() {
                                    result.push(Tok::Field(c, n));
                                }
                                field = Some((ch, 1));
                            }
                        }
                    } else {
                        if let Some((c, n)) = field.take() {
                            result.push(Tok::Field(c, n));
                        }
                        charbuf.push(ch);
                    }
                }
                Some(buf) => {
                    if ch == '\'' {
                        charbuf.push_str(buf);
                        quotebuf = None;
                    } else {
                        buf.push(ch);
                    }
                }
            }
        }
        if let Some((c, n)) = field {
            result.push(Tok::Field(c, n));
        } else if !charbuf.is_empty() {
            flush_chars(&mut charbuf, &mut result);
        }
        result
    }

    /// `parse_pattern(pattern)`; None = `ValueError("Invalid length for field")`.
    fn parse_pattern(pattern: &str) -> Option<Vec<Tok>> {
        let toks = tokenize(pattern);
        for t in &toks {
            if let Tok::Field(c, n) = t
                && let Some(Some(allowed)) = limits(*c)
                && !allowed.contains(n)
            {
                return None;
            }
        }
        Some(toks)
    }

    /// `babel.dates.format_{date,time,datetime}(instant, pattern, locale=lang.replace("-", "_"))`. None =
    /// `UnknownLocaleError`/`ValueError` (the caller uses strftime).
    pub(super) fn format(
        lang: &str,
        pattern: &str,
        instant: &Instant,
    ) -> FrappeResult<Option<String>> {
        let loc = locale(lang)?;
        if matches!(pattern, "full" | "long" | "medium" | "short") {
            return Err(not_ported(format!("standard Babel pattern {pattern:?}")));
        }
        let Some(toks) = parse_pattern(pattern) else {
            return Ok(None);
        };
        let mut out = String::new();
        for t in &toks {
            match t {
                Tok::Chars(s) => out.push_str(s),
                Tok::Field(c, n) => match field(*c, *n, instant, loc) {
                    Ok(s) => out.push_str(&s),
                    Err(Eval::Fallback) => return Ok(None),
                    Err(Eval::Err(e)) => return Err(e),
                },
            }
        }
        Ok(Some(out))
    }

    /// `'%0*d' % (length, value)`.
    fn pad(value: i64, length: usize) -> String {
        if value < 0 {
            format!(
                "-{:0>w$}",
                value.unsigned_abs(),
                w = length.saturating_sub(1)
            )
        } else {
            format!("{value:0>length$}")
        }
    }

    fn en(loc: Loc, what: &str) -> Result<(), Eval> {
        match loc {
            Loc::En => Ok(()),
            Loc::Other => Err(Eval::Err(not_ported(format!(
                "Babel field {what} for a locale other than en"
            )))),
        }
    }

    fn weekday(d: Date) -> i64 {
        i64::from(d.weekday().number_days_from_monday())
    }

    /// `(locale.first_week_day, locale.min_week_days)`.
    fn week_data(loc: Loc) -> Result<(i64, i64), Eval> {
        en(loc, "week")?;
        Ok((0, 1))
    }

    /// `get_week_number(day_of_period, day_of_week)`.
    fn week_number(day_of_period: i64, day_of_week: i64, loc: Loc) -> Result<i64, Eval> {
        let (first_week_day, min_week_days) = week_data(loc)?;
        let first_day = (day_of_week - first_week_day - day_of_period + 1).rem_euclid(7);
        let mut week = (day_of_period + first_day - 1).div_euclid(7);
        if 7 - first_day >= min_week_days {
            week += 1;
        }
        Ok(week)
    }

    /// `get_week_of_year()`; `date(year ± 1, ...)` outside 1..9999 = `ValueError`.
    fn week_of_year(d: Date, loc: Loc) -> Result<i64, Eval> {
        let mut week = week_number(i64::from(d.ordinal()), weekday(d), loc)?;
        if week == 0 {
            let year = d.year() - 1;
            let prev = Date::from_calendar_date(year, Month::December, 31)
                .ok()
                .filter(|_| year >= 1)
                .ok_or(Eval::Fallback)?;
            week = week_number(i64::from(prev.ordinal()), weekday(prev), loc)?;
        } else if week > 52 {
            let year = d.year() + 1;
            let next = Date::from_calendar_date(year, Month::January, 1)
                .ok()
                .filter(|_| year <= 9999)
                .ok_or(Eval::Fallback)?;
            let wd = weekday(next);
            let (first_week_day, _) = week_data(loc)?;
            if week_number(1, wd, loc)? == 1
                && 32 - (wd - first_week_day).rem_euclid(7) <= i64::from(d.day())
            {
                week = 1;
            }
        }
        Ok(week)
    }

    /// `DateTimeFormat.__getitem__(char * num)`.
    fn field(c: char, n: usize, v: &Instant, loc: Loc) -> Result<String, Eval> {
        Ok(match c {
            'G' => {
                v.d("year")?;
                en(loc, "era")?;
                ERAS[n.max(3) - 3].to_owned()
            }
            'y' | 'Y' | 'u' => {
                let d = v.d("year")?;
                let mut value = i64::from(d.year());
                if c == 'Y' {
                    let (month, day) = (u8::from(d.month()), d.day());
                    if month == 1 && day < 7 && week_of_year(d, loc)? >= 52 {
                        value -= 1;
                    } else if month == 12 && day > 25 && week_of_year(d, loc)? <= 2 {
                        value += 1;
                    }
                }
                let year = pad(value, n);
                if n == 2 {
                    let cut = year.len().saturating_sub(2);
                    year[cut..].to_owned()
                } else {
                    year
                }
            }
            'Q' | 'q' => {
                let quarter = (usize::from(u8::from(v.d("month")?.month())) - 1) / 3 + 1;
                if n <= 2 {
                    pad(quarter as i64, n)
                } else {
                    en(loc, "quarter")?;
                    match n {
                        3 => format!("Q{quarter}"),
                        4 => QUARTERS_WIDE[quarter - 1].to_owned(),
                        _ => quarter.to_string(),
                    }
                }
            }
            'M' | 'L' => {
                let month = usize::from(u8::from(v.d("month")?.month()));
                if n <= 2 {
                    pad(month as i64, n)
                } else {
                    en(loc, "month")?;
                    MONTHS[n - 3][month - 1].to_owned()
                }
            }
            'w' => {
                if v.kind == Kind::Time {
                    // `time.replace(month=1, day=1)` in `get_day_of_year`: TypeError with a message that is not checked
                    // yet.
                    return Err(Eval::Err(not_ported(
                        "Babel field w on a Time value".into(),
                    )));
                }
                pad(week_of_year(v.date, loc)?, n)
            }
            'W' => {
                let d = v.d("day")?;
                week_number(i64::from(d.day()), weekday(d), loc)?.to_string()
            }
            'd' => pad(i64::from(v.d("day")?.day()), n),
            'D' => {
                if v.kind == Kind::Time {
                    return Err(Eval::Err(not_ported(
                        "Babel field D on a Time value".into(),
                    )));
                }
                pad(i64::from(v.date.ordinal()), n)
            }
            'F' => ((i64::from(v.d("day")?.day()) - 1) / 7 + 1).to_string(),
            'E' | 'e' | 'c' => {
                if n < 3 && c.is_ascii_lowercase() {
                    let (first_week_day, _) = week_data(loc)?;
                    let value = 7 - first_week_day + weekday(v.d("weekday")?);
                    pad(value % 7 + 1, n)
                } else {
                    let wd = weekday(v.d("weekday")?) as usize;
                    en(loc, "day")?;
                    DAYS[n.max(3) - 3][wd].to_owned()
                }
            }
            'a' => {
                v.t("hour")?;
                en(loc, "period")?;
                let pm = v.hour >= 12;
                match (n.max(3), pm) {
                    (5, false) => "a",
                    (5, true) => "p",
                    (_, false) => "AM",
                    (_, true) => "PM",
                }
                .to_owned()
            }
            'b' | 'B' => return Err(Eval::Err(not_ported(format!("Babel field {c}")))),
            'h' | 'H' | 'K' | 'k' => {
                v.t("hour")?;
                let h = i64::from(v.hour);
                let value = match c {
                    'h' if h % 12 == 0 => 12,
                    'h' | 'K' => h % 12,
                    'k' if h == 0 => 24,
                    _ => h,
                };
                pad(value, n)
            }
            'm' => {
                v.t("minute")?;
                pad(i64::from(v.minute), n)
            }
            's' => {
                v.t("second")?;
                pad(i64::from(v.second), n)
            }
            'S' => {
                v.t("microsecond")?;
                frac_seconds(v.micro, n)?
            }
            'A' => {
                v.t("microsecond")?;
                let msecs = i64::from(v.micro / 1000)
                    + i64::from(v.second) * 1000
                    + i64::from(v.minute) * 60_000
                    + i64::from(v.hour) * 3_600_000;
                pad(msecs, n)
            }
            'z' | 'v' | 'V' => return Err(Eval::Err(not_ported(format!("Babel field {c}")))),
            'Z' | 'x' | 'X' | 'O' => timezone(c, n, v.offset, loc)?,
            _ => {
                return Err(Eval::Err(FrappeError::new(
                    karat_core::ExcType::KeyError,
                    format!("\"Unsupported date/time field '{c}'\""),
                )));
            }
        })
    }

    /// `format_frac_seconds(num)`: `'%0*d' % (num, round(us / 1e6, num) * 10**num)`.
    fn frac_seconds(micro: u32, n: usize) -> Result<String, Eval> {
        let value = f64::from(micro) / 1_000_000.0;
        let scale: f64 = format!("1e{n}").parse().unwrap_or(f64::INFINITY);
        if !scale.is_finite() {
            return Err(Eval::Err(super::overflow_error(
                "int too large to convert to float",
            )));
        }
        let x = (crate::num::py_round(value, i64::try_from(n).unwrap_or(i64::MAX)) * scale).trunc();
        let digits = if x.abs() < 9.0e18 {
            (x as i64).to_string()
        } else {
            format!("{x:.0}")
        };
        Ok(format!("{digits:0>n$}"))
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Width {
        Short,
        Long,
        Iso,
        IsoShort,
    }

    /// `format_timezone` for `Z`, `O`, `x`, `X` (`get_timezone_gmt`).
    fn timezone(c: char, n: usize, offset: i32, loc: Loc) -> Result<String, Eval> {
        let hours = offset.div_euclid(3600);
        let seconds = offset.rem_euclid(3600);
        let gmt = |width: Width, return_z: bool| -> Result<String, Eval> {
            Ok(if return_z && hours == 0 && seconds == 0 {
                "Z".to_owned()
            } else if seconds == 0 && width == Width::IsoShort {
                format!("{hours:+03}")
            } else {
                match width {
                    Width::Short | Width::IsoShort => format!("{hours:+03}{:02}", seconds / 60),
                    Width::Iso => format!("{hours:+03}:{:02}", seconds / 60),
                    Width::Long => {
                        en(loc, "GMT zone")?;
                        format!("GMT{hours:+03}:{:02}", seconds / 60)
                    }
                }
            })
        };
        match c {
            'Z' if n == 5 => gmt(Width::Iso, true),
            'Z' if n == 4 => gmt(Width::Long, false),
            'Z' => gmt(Width::Short, false),
            'O' if n == 4 => gmt(Width::Long, false),
            // `O` of length 1: a branch that Babel has not implemented, `format_timezone` returns None.
            'O' => Ok("None".to_owned()),
            _ => {
                let width = match n {
                    1 => Width::IsoShort,
                    2 | 4 => Width::Short,
                    _ => Width::Iso,
                };
                gmt(width, c == 'X')
            }
        }
    }

    /// `date.strftime` / `datetime.strftime` for numeric directives (`%Y` 4 digits, CPython 3.14).
    pub(super) fn strftime(fmt: &str, v: &Instant) -> FrappeResult<String> {
        let mut out = String::new();
        let mut chars = fmt.chars();
        while let Some(ch) = chars.next() {
            if ch != '%' {
                out.push(ch);
                continue;
            }
            match chars.next() {
                Some('d') => out.push_str(&format!("{:02}", v.date.day())),
                Some('m') => out.push_str(&format!("{:02}", u8::from(v.date.month()))),
                Some('Y') => out.push_str(&format!("{:04}", v.date.year())),
                Some('H') => out.push_str(&format!("{:02}", v.hour)),
                Some('M') => out.push_str(&format!("{:02}", v.minute)),
                Some('S') => out.push_str(&format!("{:02}", v.second)),
                Some('%') => out.push('%'),
                other => {
                    return Err(not_ported(format!(
                        "strftime directive %{}",
                        other.map(String::from).unwrap_or_default()
                    )));
                }
            }
        }
        Ok(out)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn toks(p: &str) -> Vec<String> {
            tokenize(p)
                .into_iter()
                .map(|t| match t {
                    Tok::Chars(s) => format!("c:{s}"),
                    Tok::Field(c, n) => format!("f:{c}{n}"),
                })
                .collect()
        }

        #[test]
        fn tokenize_like_babel() {
            assert_eq!(toks("dd-MM-yyyy"), ["f:d2", "c:-", "f:M2", "c:-", "f:y4"]);
            // A space before a quote becomes a chars token of its own (`append_chars` when the quote opens).
            assert_eq!(toks("dd 'de' MM"), ["f:d2", "c: ", "c:de ", "f:M2"]);
            assert_eq!(toks("dd 'it''s' MM"), ["f:d2", "c: ", "c:it's ", "f:M2"]);
            assert_eq!(toks("HH 'h'"), ["f:H2", "c: ", "c:h"]);
            assert!(parse_pattern("ddd").is_none());
            assert!(parse_pattern("ggg").is_some());
        }

        #[test]
        fn weeks_en() {
            let d =
                |y, m, day| Date::from_calendar_date(y, Month::try_from(m).unwrap(), day).unwrap();
            // 1 Dec 2026 is a Tuesday; the first week of 2026 starts on Monday 29 Dec 2025 (fwd 0, min 1).
            assert_eq!(week_of_year(d(2026, 12, 1), Loc::En).ok(), Some(49));
            assert_eq!(week_of_year(d(2026, 1, 1), Loc::En).ok(), Some(1));
            assert_eq!(week_of_year(d(2026, 12, 31), Loc::En).ok(), Some(1));
            assert!(week_of_year(d(2026, 1, 1), Loc::Other).is_err());
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn oracle_settings() -> FormatSettings {
        FormatSettings {
            lang: "en".into(),
            number_format: "#.###,##".into(),
            date_format: "dd-mm-yyyy".into(),
            time_format: "HH:mm:ss".into(),
            currency_precision: None,
            float_precision: 3,
            use_number_format_from_currency: false,
            hide_currency_symbol: false,
            default_currency: Some("IDR".into()),
            rounding_method: Some("Banker's Rounding".into()),
            now_utc: PrimitiveDateTime::new(
                time::macros::date!(2026 - 12 - 08),
                time::macros::time!(12:00),
            ),
        }
    }

    /// [`FormatEnv`] for tests: fixed currencies and meta, without a DB.
    pub(crate) struct TestEnv {
        pub settings: FormatSettings,
        pub currencies: Vec<CurrencyRow>,
        pub metas: HashMap<String, Arc<DocMeta>>,
        pub field_currency: FieldCurrency,
    }

    impl TestEnv {
        pub(crate) fn new() -> Self {
            let cur = |name: &str, symbol: &str, nf: &str| CurrencyRow {
                name: name.into(),
                symbol: Some(symbol.into()),
                symbol_on_right: false,
                fraction_units: Some(100),
                number_format: Some(nf.into()),
            };
            Self {
                settings: oracle_settings(),
                currencies: vec![
                    cur("IDR", "Rp", "#.###,##"),
                    cur("USD", "$", "#,###.##"),
                    cur("EUR", "€", "#.###,##"),
                ],
                metas: HashMap::new(),
                field_currency: FieldCurrency::default(),
            }
        }
    }

    impl FormatEnv for TestEnv {
        fn settings(&self) -> &FormatSettings {
            &self.settings
        }

        fn field_currency(&mut self) -> &mut FieldCurrency {
            &mut self.field_currency
        }

        fn currency<'a>(
            &'a mut self,
            name: &'a str,
        ) -> BoxFuture<'a, FrappeResult<Option<CurrencyRow>>> {
            Box::pin(async move {
                Ok(self
                    .currencies
                    .iter()
                    .find(|c| c.name.eq_ignore_ascii_case(name))
                    .cloned())
            })
        }

        fn meta<'a>(&'a mut self, doctype: &'a str) -> BoxFuture<'a, FrappeResult<Arc<DocMeta>>> {
            Box::pin(async move {
                Ok(self
                    .metas
                    .get(doctype)
                    .cloned()
                    .unwrap_or_else(|| Arc::new(DocMeta::new(doctype))))
            })
        }

        fn cached_value<'a>(
            &'a mut self,
            _doctype: &'a str,
            _name: &'a Value,
            _fieldname: &'a str,
        ) -> BoxFuture<'a, FrappeResult<Value>> {
            Box::pin(async move { Ok(Value::Null) })
        }

        fn name_and_field<'a>(
            &'a mut self,
            _doctype: &'a str,
            _field: &'a str,
            _names: &'a [Value],
        ) -> BoxFuture<'a, FrappeResult<Vec<(Value, Value)>>> {
            Box::pin(async move { Ok(Vec::new()) })
        }
    }

    fn df(fieldtype: &str, extra: &[(&str, Value)]) -> MetaRow {
        let mut v = IndexMap::new();
        v.insert("fieldname".into(), Value::from("f"));
        v.insert("fieldtype".into(), Value::from(fieldtype));
        for (k, val) in extra {
            v.insert((*k).into(), val.clone());
        }
        MetaRow::new("DocField", v)
    }

    async fn fv(env: &mut TestEnv, ft: &str, v: Value) -> FrappeResult<Value> {
        format_value(env, &v, &df(ft, &[]), None, None).await
    }

    /// Real Version values from the oracle (document.md §2.10, §3.4).
    #[tokio::test]
    async fn fmt_money_like_oracle() {
        let mut env = TestEnv::new();
        let idr = Value::from("IDR");
        for (v, want) in [
            (12.345678, "Rp 12,35"),
            (1000.5, "Rp 1.000,50"),
            (1.1234567891234, "Rp 1,12"),
            (42.0, "Rp 42,00"),
            (-1234567.891, "Rp -1.234.567,89"),
            (0.0, "Rp 0,00"),
        ] {
            let got = fmt_money(&mut env, &Value::Float(v), 2, Some(&idr))
                .await
                .unwrap();
            assert_eq!(got, want);
        }
        assert_eq!(
            fmt_money(&mut env, &Value::Int(1000), 0, None)
                .await
                .unwrap(),
            "1.000"
        );
        env.settings.number_format = "#,##,###.##".into();
        assert_eq!(
            fmt_money(&mut env, &Value::Float(12345678.5), 2, None)
                .await
                .unwrap(),
            "1,23,45,678.50"
        );
        env.settings.number_format = "#,###.##".into();
        // precision > 2 with short decimals: precision from fraction_units (100 -> 2).
        assert_eq!(
            fmt_money(&mut env, &Value::Float(1.5), 4, Some(&idr))
                .await
                .unwrap(),
            "Rp 1.50"
        );
        assert_eq!(
            fmt_money(&mut env, &Value::Float(1.2345), 4, None)
                .await
                .unwrap(),
            "1.2345"
        );
        env.settings.number_format = "#_###.##".into();
        let e = fmt_money(&mut env, &Value::Int(1), 2, None)
            .await
            .unwrap_err();
        assert_eq!(
            (e.exc, e.message.as_str()),
            (ExcType::KeyError, "'#_###.##'")
        );
    }

    #[tokio::test]
    async fn format_value_per_fieldtype() {
        let mut env = TestEnv::new();
        let s = |x: &str| Value::from(x);
        assert_eq!(fv(&mut env, "Int", s("7")).await.unwrap(), s("7"));
        assert_eq!(fv(&mut env, "Int", Value::Int(3)).await.unwrap(), s("3"));
        assert_eq!(
            fv(&mut env, "Currency", Value::Float(1000.5))
                .await
                .unwrap(),
            s("Rp 1.000,50")
        );
        assert_eq!(fv(&mut env, "Data", s("x")).await.unwrap(), s("x"));
        assert_eq!(
            fv(&mut env, "Select", s("Closed")).await.unwrap(),
            s("Closed")
        );
        assert_eq!(
            fv(&mut env, "Float", Value::Float(5.0)).await.unwrap(),
            s("5")
        );
        assert_eq!(
            fv(&mut env, "Float", Value::Float(5.25)).await.unwrap(),
            s("5,25")
        );
        assert_eq!(
            fv(&mut env, "Percent", Value::Float(12.345)).await.unwrap(),
            s("12.34%")
        );
        assert_eq!(
            fv(&mut env, "Small Text", s("a\nb")).await.unwrap(),
            s("a<br>b")
        );
        assert_eq!(
            fv(&mut env, "Check", Value::Int(1)).await.unwrap(),
            Value::Int(1)
        );
        assert_eq!(
            fv(&mut env, "Duration", Value::Int(90061)).await.unwrap(),
            s("1d 1h 1m 1s")
        );
        assert_eq!(
            fv(&mut env, "Date", s("2026-12-07")).await.unwrap(),
            s("07-12-2026")
        );
        assert_eq!(
            fv(&mut env, "Datetime", s("2026-12-02 11:30:15"))
                .await
                .unwrap(),
            s("02-12-2026 11:30:15")
        );
        assert_eq!(fv(&mut env, "Datetime", s("")).await.unwrap(), Value::Null);
        assert_eq!(
            fv(&mut env, "Time", s("11:00")).await.unwrap(),
            s("11:00:00")
        );
        let e = fv(&mut env, "Text", Value::Int(5)).await.unwrap_err();
        assert_eq!(e.message, "expected string or bytes-like object, got 'int'");
    }

    #[tokio::test]
    async fn currency_from_options_and_cache() {
        let mut env = TestEnv::new();
        let price = df("Currency", &[("options", Value::from("currency"))]);
        let mut doc = Document::new("KT Validate");
        doc.set("name", Value::from("x"));
        doc.set("currency", Value::from("usd"));
        doc.set("f", Value::Float(1000.5));
        assert_eq!(
            get_formatted(&mut env, &doc, None, &price).await.unwrap(),
            Value::from("$ 1.000,50")
        );
        // The `field_currency` cache (KT Validate, x) stays `usd` although the field changes.
        doc.set("currency", Value::from("EUR"));
        assert_eq!(
            get_field_currency(&mut env, &price, Some(&doc))
                .await
                .unwrap(),
            Some(Value::from("usd"))
        );
        assert_eq!(
            get_formatted(&mut env, &doc, None, &price).await.unwrap(),
            Value::from("€ 1.000,50")
        );
    }

    #[test]
    fn date_format_babel_patterns() {
        let mut s = oracle_settings();
        let d = Value::Date(time::macros::date!(2026 - 12 - 01));
        for (pattern, want) in [
            ("dd-mm-yyyy", "01-12-2026"),
            ("d-M-yy", "1-12-26"),
            ("MMM d, y", "Dec 1, 2026"),
            ("ddd-MM-yyyy", "01d-12-2026"),
            ("dd 'it''s' MM", "01 it's 12"),
            ("Q/qq yyyy", "4/04 2026"),
            ("u-D", "2026-335"),
            ("yyyyy.MM.dd", "02026.12.01"),
        ] {
            s.date_format = pattern.into();
            assert_eq!(format_date(&s, &d).unwrap(), want, "{pattern}");
        }
        s.date_format = "ggg".into();
        assert_eq!(format_date(&s, &d).unwrap_err().exc, ExcType::KeyError);
        s.date_format = "MMM d".into();
        s.lang = "de".into();
        assert_eq!(
            format_date(&s, &d).unwrap_err().exc,
            ExcType::NotImplementedError
        );
        s.date_format = "dd.MM.yyyy".into();
        assert_eq!(format_date(&s, &d).unwrap(), "01.12.2026");
    }

    #[test]
    fn time_format_babel_patterns() {
        let mut s = oracle_settings();
        let t = Value::Time(time::Duration::microseconds(46_800_123_456));
        for (pattern, want) in [
            ("HH:mm:ss", "13:00:00"),
            ("hh:mm a", "01:00 PM"),
            ("HH:mm:ss.SSS", "13:00:00.123"),
            ("kk:mm", "13:00"),
            ("HH:mm:ss A", "13:00:00 46800123"),
            ("HHH:mm", "13:00:00"),
            ("HH:mm Z", "13:00 +0000"),
        ] {
            s.time_format = pattern.into();
            assert_eq!(format_time(&s, &t).unwrap(), want, "{pattern}");
        }
        let neg = Value::Time(time::Duration::hours(-1));
        assert_eq!(
            format_time(&s, &neg).unwrap_err().exc,
            ExcType::OverflowError
        );
        assert_eq!(
            format_time(&s, &Value::Int(3600)).unwrap_err().message,
            "fromisoformat: argument must be str"
        );
    }

    #[test]
    fn durations() {
        assert_eq!(format_duration(0, false), "");
        assert_eq!(format_duration(-3700, false), "-1h 1m 40s");
        assert_eq!(format_duration(86_400, true), "24h");
    }
}
