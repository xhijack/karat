//! Format nilai untuk tampilan (dipakai diff Version): port `utils/formatters.py:format_value`,
//! `utils/data.py:fmt_money`, `format_date`, `utils/number_format.py:NumberFormat`, `locale.py:get_number_format`,
//! `model/meta.py:get_field_precision`, dan `Document.get_formatted` (FR-DOC-10).
//!
//! Setelan site/user (`number_format`, `date_format`, mata uang default, presisi) dimuat sekali per pemakaian
//! lewat [`FormatSettings::load`]; fungsi format sendiri murni dan diuji tanpa DB.

use crate::num::{self, RoundingMethod};
use crate::{defaults, pyval};
use karat_core::json::py_float_repr;
use karat_core::{Ctx, Document, FrappeError, FrappeResult, MetaRow, Value};
use serde_json::Value as Json;
use time::Date;

/// `NumberFormat` (`utils/number_format.py:NUMBER_FORMAT_MAP`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NumberFormat {
    pub precision: i64,
    pub decimal_separator: &'static str,
    pub thousands_separator: &'static str,
    pub string: String,
}

impl NumberFormat {
    /// `NumberFormat.from_string(number_format)`; format di luar peta upstream `KeyError` (500), di sini D-4.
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
                // STUB S-DOC-06: number_format di luar NUMBER_FORMAT_MAP (upstream KeyError).
                return Err(FrappeError::not_implemented(format!(
                    "number_format {other:?}"
                )));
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

/// Data mata uang (`tabCurrency`) yang dibaca `fmt_money`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CurrencyInfo {
    pub name: String,
    pub symbol: Option<String>,
    pub symbol_on_right: bool,
    pub fraction_units: Option<i64>,
}

/// Setelan format yang dibaca `format_value` untuk user sesi.
#[derive(Debug, Clone, PartialEq)]
pub struct FormatSettings {
    /// `get_number_format()`: Language user, lalu default `number_format`, lalu `#,###.##`.
    pub number_format: NumberFormat,
    /// `get_user_date_format()`: Language user, lalu default `date_format`, lalu `yyyy-mm-dd`.
    pub date_format: String,
    /// `get_currency_precision()`.
    pub currency_precision: Option<i64>,
    /// `cint(frappe.db.get_default("float_precision")) or 3`.
    pub float_precision: i64,
    /// System Settings `use_number_format_from_currency`.
    pub use_number_format_from_currency: bool,
    /// `get_global_default("hide_currency_symbol") in ("1", "Yes")`.
    pub hide_currency_symbol: bool,
    /// Mata uang default (`frappe.db.get_default("currency")`) beserta datanya.
    pub default_currency: Option<CurrencyInfo>,
    /// `number_format` mata uang default (hanya dipakai bila `use_number_format_from_currency`).
    pub default_currency_number_format: Option<NumberFormat>,
    pub rounding: RoundingMethod,
}

impl FormatSettings {
    pub async fn load(ctx: &mut Ctx) -> FrappeResult<Self> {
        let lang = ctx.lang.clone();
        let rows = karat_db::sql(
            &mut ctx.db,
            "SELECT `number_format`, `date_format` FROM `tabLanguage` WHERE `name` = ?",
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
        let lang_number = lang_value("number_format");
        let lang_date = lang_value("date_format");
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
        let currency_precision = match defaults::get_default(ctx, "currency_precision").await? {
            None => None,
            Some(Json::String(s)) if s.is_empty() => None,
            Some(v) => Some(num::cint(&pyval::from_json(&v))),
        };
        let float_precision = match defaults::get_default(ctx, "float_precision").await? {
            Some(v) => num::cint(&pyval::from_json(&v)),
            None => 0,
        };
        let float_precision = if float_precision == 0 {
            3
        } else {
            float_precision
        };
        let hide = defaults::as_text(
            defaults::get_global_default(ctx, "hide_currency_symbol")
                .await?
                .as_ref(),
        );
        let currency = text_default(ctx, "currency").await?;
        let use_from_currency = ctx
            .system_settings
            .truthy("use_number_format_from_currency");
        let rounding =
            RoundingMethod::from_setting(ctx.system_settings.get_str("rounding_method"))?;
        let (default_currency, default_currency_number_format) = match currency {
            Some(c) => {
                let rows = karat_db::sql(
                    &mut ctx.db,
                    "SELECT `name`, `symbol`, `symbol_on_right`, `fraction_units`, `number_format` FROM `tabCurrency` WHERE `name` = ?",
                    &[Value::from(c.as_str())],
                )
                .await?;
                let row = rows.first();
                let get = |k: &str| row.and_then(|r| r.get(k)).cloned().unwrap_or(Value::Null);
                let info = CurrencyInfo {
                    name: c.clone(),
                    symbol: pyval::as_str(&get("symbol"))
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned),
                    symbol_on_right: pyval::truthy(&get("symbol_on_right")),
                    fraction_units: Some(num::cint(&get("fraction_units"))).filter(|n| *n != 0),
                };
                let nf = match pyval::as_str(&get("number_format")).filter(|s| !s.is_empty()) {
                    Some(s) if use_from_currency => Some(NumberFormat::from_string(s)?),
                    _ => None,
                };
                (Some(info), nf)
            }
            None => (None, None),
        };
        Ok(Self {
            number_format: NumberFormat::from_string(&number_format)?,
            date_format,
            currency_precision,
            float_precision,
            use_number_format_from_currency: use_from_currency,
            hide_currency_symbol: matches!(hide.as_deref(), Some("1" | "Yes")),
            default_currency,
            default_currency_number_format,
            rounding,
        })
    }
}

async fn text_default(ctx: &mut Ctx, key: &str) -> FrappeResult<Option<String>> {
    Ok(
        defaults::as_text(defaults::get_default(ctx, key).await?.as_ref())
            .filter(|s| !s.is_empty()),
    )
}

/// `fmt_money(amount, precision, currency)` dengan `number_format` user. `currency` = data `tabCurrency` (simbol);
/// None bila tanpa mata uang.
pub fn fmt_money(
    amount: &Value,
    precision: Option<i64>,
    currency: Option<&CurrencyInfo>,
    settings: &FormatSettings,
) -> String {
    let nf = &settings.number_format;
    let mut precision = precision
        .or(settings.currency_precision)
        .unwrap_or(nf.precision);
    let amount_f = match amount {
        Value::Str(_) => num::flt_prec(amount, precision, settings.rounding),
        Value::Null => 0.0,
        other => num::flt(other),
    };
    if !nf.decimal_separator.is_empty() {
        // `str(round(amount % 1, precision))`.
        let frac = amount_f.rem_euclid(1.0);
        let decimals_after = py_float_repr(num::py_round(frac, precision));
        let decimals = decimals_after
            .split_once('.')
            .map_or(decimals_after.as_str(), |(_, d)| d)
            .to_owned();
        if precision > 2 {
            let len = decimals.chars().count() as i64;
            if len < 3 {
                precision = match currency {
                    Some(c) => (c.fraction_units.unwrap_or(100).to_string().len() as i64) - 1,
                    None => nf.precision,
                };
            } else if len < precision {
                precision = len;
            }
        }
    }
    let prec = usize::try_from(precision.max(0)).unwrap_or(0);
    let formatted = format!("{:.prec$}", num::py_round(amount_f, precision));
    let decimals = formatted
        .split_once('.')
        .map(|(_, d)| d.to_owned())
        .unwrap_or_default();
    let as_float = formatted.parse::<f64>().unwrap_or(0.0);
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
        && !settings.hide_currency_symbol
    {
        let symbol = c.symbol.clone().unwrap_or_else(|| c.name.clone());
        out = if c.symbol_on_right {
            format!("{out} {symbol}")
        } else {
            format!("{symbol} {out}")
        };
    }
    out
}

/// `datetime.date.fromisoformat` (Python 3.11+) untuk `YYYY-MM-DD` dan `YYYYMMDD`.
pub fn parse_iso_date(s: &str) -> Option<Date> {
    let digits: String = match s.len() {
        10 if s.as_bytes().get(4) == Some(&b'-') && s.as_bytes().get(7) == Some(&b'-') => {
            s.replace('-', "")
        }
        8 => s.to_owned(),
        _ => return None,
    };
    if digits.len() != 8 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let y: i32 = digits[..4].parse().ok()?;
    let m: u8 = digits[4..6].parse().ok()?;
    let d: u8 = digits[6..8].parse().ok()?;
    Date::from_calendar_date(y, time::Month::try_from(m).ok()?, d).ok()
}

/// `getdate(value)` untuk nilai yang bukan kosong.
fn getdate(value: &Value) -> FrappeResult<Date> {
    match value {
        Value::Date(d) => Ok(*d),
        Value::Datetime(dt) => Ok(dt.date()),
        other => match pyval::as_str(other).and_then(parse_iso_date) {
            Some(d) => Ok(d),
            // STUB S-DOC-06: `dateutil.parser.parse` untuk teks tanggal non-ISO.
            None => Err(FrappeError::not_implemented(format!(
                "getdate untuk {:?}",
                pyval::cstr(other)
            ))),
        },
    }
}

/// `format_date(value)` dengan `date_format` user: pola babel `dd`, `MM`, `yyyy` dan pemisah literal.
pub fn format_date(value: &Value, date_format: &str) -> FrappeResult<String> {
    if !pyval::truthy(value) {
        return Ok(String::new());
    }
    let date = getdate(value)?;
    let pattern = date_format.replace("mm", "MM").replace('Y', "y");
    let mut out = String::new();
    let mut rest = pattern.as_str();
    while let Some(c) = rest.chars().next() {
        if let Some(r) = rest.strip_prefix("yyyy") {
            out.push_str(&format!("{:04}", date.year()));
            rest = r;
        } else if let Some(r) = rest.strip_prefix("MM") {
            out.push_str(&format!("{:02}", u8::from(date.month())));
            rest = r;
        } else if let Some(r) = rest.strip_prefix("dd") {
            out.push_str(&format!("{:02}", date.day()));
            rest = r;
        } else if c.is_ascii_alphabetic() {
            // STUB S-DOC-06: pola babel lain (`d`, `M`, `yy`, nama bulan, ...).
            return Err(FrappeError::not_implemented(format!(
                "date_format {date_format:?}"
            )));
        } else {
            out.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
    Ok(out)
}

/// `get_field_precision(df, doc)` untuk field tanpa `options` mata uang.
pub fn field_precision(df: &MetaRow, settings: &FormatSettings) -> i64 {
    let p = num::cint(df.get("precision").unwrap_or(&Value::Null));
    if p != 0 || df.get("precision").is_some_and(pyval::truthy) {
        return p;
    }
    if df.fieldtype() == "Currency" {
        if let Some(cp) = settings.currency_precision {
            return cp;
        }
        // get_precision_from_currency_format(None): number_format mata uang None -> number_format user.
        return settings.number_format.precision;
    }
    settings.float_precision
}

/// `frappe.bold` tidak dipakai di sini; `BLOCK_TAGS_PATTERN = (<br|<div|<p)`.
fn has_block_tags(s: &str) -> bool {
    s.contains("<br") || s.contains("<div") || s.contains("<p")
}

/// `Document.get_formatted(fieldname)` = `format_value(doc.get(fieldname), df, doc)` untuk field meta.
pub fn get_formatted(
    doc: &Document,
    df: &MetaRow,
    settings: &FormatSettings,
) -> FrappeResult<Value> {
    let fieldname = df.fieldname().unwrap_or_default();
    let fieldtype = df.fieldtype();
    let options = df.options().unwrap_or_default();
    if matches!(fieldtype, "Currency" | "Float") && !options.is_empty() {
        // STUB S-DOC-06: mata uang dari field lain (`get_field_currency`).
        return Err(FrappeError::not_implemented(format!(
            "format {fieldtype} dengan options mata uang ({fieldname})"
        )));
    }
    let mut value = doc.get(fieldname).cloned().unwrap_or(Value::Null);
    if doc.get("absolute_value").is_some_and(pyval::truthy) {
        value = match value {
            Value::Int(i) => Value::Int(i.abs()),
            Value::Float(f) => Value::Float(f.abs()),
            other => other,
        };
    }
    format_value(&value, df, doc, settings)
}

/// `format_value(value, df, doc)` untuk fieldtype yang dipakai diff Version.
pub fn format_value(
    value: &Value,
    df: &MetaRow,
    doc: &Document,
    settings: &FormatSettings,
) -> FrappeResult<Value> {
    let value = if value.is_null() {
        Value::Str(String::new())
    } else {
        value.clone()
    };
    let fieldtype = df.fieldtype();
    let is_zero = pyval::py_eq(&value, &Value::Int(0));
    match fieldtype {
        "Date" => Ok(Value::Str(format_date(&value, &settings.date_format)?)),
        "Datetime" | "Time" | "Duration" | "Markdown Editor" | "Table MultiSelect" => {
            // STUB S-DOC-06: format_datetime, format_time, format_duration, markdown.
            Err(FrappeError::not_implemented(format!(
                "format_value {fieldtype}"
            )))
        }
        "Int" | "Float" | "Currency" | "Percent"
            if is_zero && df.truthy("print_hide_if_no_value") =>
        {
            Ok(Value::Str(String::new()))
        }
        "Currency" => {
            let precision = field_precision(df, settings);
            Ok(Value::Str(fmt_money(
                &value,
                Some(precision),
                settings.default_currency.as_ref(),
                settings,
            )))
        }
        "Float" => {
            let mut precision = field_precision(df, settings);
            let text = pyval::cstr(&value);
            let mut parts = text.split('.');
            let _ = parts.next();
            match parts.next() {
                None => precision = 0,
                Some(frac) if num::cint(&Value::from(frac)) == 0 => precision = 0,
                Some(_) => {}
            }
            Ok(Value::Str(fmt_money(
                &value,
                Some(precision),
                None,
                settings,
            )))
        }
        "Int" => Ok(Value::Str(if pyval::as_str(&value) == Some("") {
            String::new()
        } else {
            num::cint(&value).to_string()
        })),
        "Percent" => Ok(Value::Str(format!(
            "{}%",
            py_float_repr(num::flt_prec(&value, 2, settings.rounding))
        ))),
        "Text" | "Small Text" | "Long Text" => match pyval::as_str(&value) {
            Some(s) if !has_block_tags(s) => Ok(Value::Str(s.replace('\n', "<br>"))),
            Some(_) => Ok(value),
            // STUB S-DOC-06: BLOCK_TAGS_PATTERN.search pada nilai bukan str (upstream TypeError).
            None => Err(FrappeError::not_implemented(format!(
                "format_value {fieldtype} bukan teks"
            ))),
        },
        "Text Editor" => Ok(Value::Str(format!(
            "<div class='ql-snow'>{}</div>",
            pyval::cstr(&value)
        ))),
        "Link" | "Dynamic Link" => {
            if doc.get("__link_titles").is_some_and(pyval::truthy) {
                // STUB S-DOC-06: judul link dari `__link_titles`.
                return Err(FrappeError::not_implemented(
                    "format_value Link dengan __link_titles",
                ));
            }
            Ok(value)
        }
        // `frappe._(value, context=df.parent)`: terjemahan belum ada (S-WWW-03), identitas untuk `en`.
        _ => Ok(value),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use indexmap::IndexMap;

    pub(crate) fn oracle_settings() -> FormatSettings {
        FormatSettings {
            number_format: NumberFormat::from_string("#.###,##").unwrap(),
            date_format: "dd-mm-yyyy".into(),
            currency_precision: None,
            float_precision: 3,
            use_number_format_from_currency: false,
            hide_currency_symbol: false,
            default_currency: Some(CurrencyInfo {
                name: "IDR".into(),
                symbol: Some("Rp".into()),
                symbol_on_right: false,
                fraction_units: Some(100),
            }),
            default_currency_number_format: None,
            rounding: RoundingMethod::Bankers,
        }
    }

    fn df(fieldtype: &str) -> MetaRow {
        let mut v = IndexMap::new();
        v.insert("fieldname".into(), Value::from("f"));
        v.insert("fieldtype".into(), Value::from(fieldtype));
        MetaRow::new("DocField", v)
    }

    /// Nilai Version nyata dari oracle (document.md §2.10, §3.4).
    #[test]
    fn fmt_money_seperti_oracle() {
        let s = oracle_settings();
        let idr = s.default_currency.clone();
        let m = |v: f64| fmt_money(&Value::Float(v), Some(2), idr.as_ref(), &s);
        assert_eq!(m(12.345678), "Rp 12,35");
        assert_eq!(m(1000.5), "Rp 1.000,50");
        assert_eq!(m(1.1234567891234), "Rp 1,12");
        assert_eq!(m(42.0), "Rp 42,00");
        assert_eq!(m(-1234567.891), "Rp -1.234.567,89");
        assert_eq!(m(0.0), "Rp 0,00");
        assert_eq!(fmt_money(&Value::Int(1000), Some(0), None, &s), "1.000");
    }

    #[test]
    fn fmt_money_format_india_dan_presisi_besar() {
        let mut s = oracle_settings();
        s.number_format = NumberFormat::from_string("#,##,###.##").unwrap();
        assert_eq!(
            fmt_money(&Value::Float(12345678.5), Some(2), None, &s),
            "1,23,45,678.50"
        );
        s.number_format = NumberFormat::from_string("#,###.##").unwrap();
        // precision > 2 dengan desimal pendek: presisi dari fraction_units (100 -> 2).
        let c = s.default_currency.clone();
        assert_eq!(
            fmt_money(&Value::Float(1.5), Some(4), c.as_ref(), &s),
            "Rp 1.50"
        );
        assert_eq!(
            fmt_money(&Value::Float(1.2345), Some(4), None, &s),
            "1.2345"
        );
    }

    #[test]
    fn format_date_dd_mm_yyyy() {
        let d = Value::Date(time::macros::date!(2026 - 12 - 07));
        assert_eq!(format_date(&d, "dd-mm-yyyy").unwrap(), "07-12-2026");
        assert_eq!(
            format_date(&Value::from("2026-12-07"), "mm/dd/yyyy").unwrap(),
            "12/07/2026"
        );
        assert_eq!(format_date(&Value::Null, "dd-mm-yyyy").unwrap(), "");
        assert!(format_date(&Value::from("7 Dec 2026"), "dd-mm-yyyy").is_err());
    }

    #[test]
    fn format_value_per_fieldtype() {
        let s = oracle_settings();
        let doc = Document::new("KT Simple");
        let f = |t: &str, v: Value| format_value(&v, &df(t), &doc, &s).unwrap();
        assert_eq!(f("Int", Value::from("7")), Value::from("7"));
        assert_eq!(f("Int", Value::Int(3)), Value::from("3"));
        assert_eq!(
            f("Currency", Value::Float(1000.5)),
            Value::from("Rp 1.000,50")
        );
        assert_eq!(f("Data", Value::from("x")), Value::from("x"));
        assert_eq!(f("Select", Value::from("Closed")), Value::from("Closed"));
        assert_eq!(
            f("Link", Value::from("Administrator")),
            Value::from("Administrator")
        );
        assert_eq!(f("Float", Value::Float(5.0)), Value::from("5"));
        assert_eq!(f("Float", Value::Float(5.25)), Value::from("5,25"));
        assert_eq!(f("Percent", Value::Float(12.345)), Value::from("12.34%"));
        assert_eq!(f("Small Text", Value::from("a\nb")), Value::from("a<br>b"));
        assert_eq!(f("Check", Value::Int(1)), Value::Int(1));
    }
}
