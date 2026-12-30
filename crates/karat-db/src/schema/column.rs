//! Columns of a DocType table (FR-DB-8): port of `frappe/database/schema.py` (`get_definition` 417-465, `DbColumn`
//! 179-389, `validate_column_name` 400-410) and `frappe.db.escape` of the mysqlclient connector
//! (`frappe/database/mariadb/mysqlclient.py:MariaDBDatabase.escape` 273-289).

use super::describe::CurrentColumn;
use super::type_map::{
    DEFAULT_DECIMAL_LENGTH, DEFAULT_DECIMAL_PRECISION, DEFAULT_SHORTCUTS, NotNullDefault,
    base_type, get_not_null_defaults, is_configurable_decimal, is_not_null_type, type_of,
};
use karat_core::pyrepr::py_float_repr;
use karat_core::pystr::{PyInt, cint_str, cint_str_big, py_float_str, repr_str};
use karat_core::{ExcType, FrappeError};

/// One column that the meta wants (`DbColumn.__init__`): a field with a value, an optional column (`_comments`, ...),
/// or `_seen`. Values follow the DocField attributes as they are; `None` = the attribute does not exist
/// (`field.get(...)` -> None, e.g. the optional column `{"fieldname": ..., "fieldtype": "Text"}`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ColumnSpec {
    pub fieldname: String,
    pub fieldtype: String,
    /// DocField `length` (`Int`); None/0 = not set.
    pub length: Option<i64>,
    /// DocField `default` (text).
    pub default: Option<String>,
    /// `search_index` (`set_index`).
    pub search_index: bool,
    pub options: Option<String>,
    pub unique: bool,
    /// DocField `precision` (Select, text).
    pub precision: Option<String>,
    /// DocField `not_nullable`; None for a column without that attribute (optional columns).
    pub not_nullable: Option<bool>,
    /// Result of `frappe.db.exists("DocType", options) and frappe.get_meta(options).autoname == "UUID"` for a Link
    /// field (`get_definition` 427-436), filled in by the caller that has the meta (`karat_meta::schema::table_spec`).
    pub link_is_uuid: bool,
}

/// Upstream name `DbColumn` (`database/schema.py`).
pub type DbColumn = ColumnSpec;

/// `cint(length)` for a column: None = 0.
fn len_of(length: Option<i64>) -> i64 {
    length.unwrap_or(0)
}

/// `database/schema.py:get_definition(fieldtype, precision, length, options=options)` without Link UUID resolution:
/// `frappe.db.exists("DocType", options) and frappe.get_meta(options).autoname == "UUID"` needs meta, which `karat-db`
/// does not have (M5-D10 a). So `options` does not change the result here; the schema path uses
/// [`get_definition_resolved`] through [`ColumnSpec::column_type`] with the `link_is_uuid` that
/// `karat_meta::schema::table_spec` has already resolved.
pub fn get_definition(
    fieldtype: &str,
    precision: Option<&str>,
    length: Option<i64>,
    options: Option<&str>,
) -> Option<String> {
    let _ = options;
    get_definition_resolved(fieldtype, precision, length, false)
}

/// `get_definition` with the Link UUID resolution from the caller (`link_is_uuid`, `schema.py:427-436`).
///
/// - Link to a UUID DocType -> `uuid`;
/// - Int with `length > 11` -> `type_map["Long Int"]` (`bigint(20)`);
/// - Currency/Float/Percent: `decimal(<length or 21>,<precision or 9>)`, precision is limited to `<= width`;
/// - `length` is set: varchar at least 64, `int` with `length < 11` -> `int(<length>)`.
pub fn get_definition_resolved(
    fieldtype: &str,
    precision: Option<&str>,
    length: Option<i64>,
    link_is_uuid: bool,
) -> Option<String> {
    let mut d = type_of(fieldtype);
    if fieldtype == "Link" && link_is_uuid {
        d = Some(("uuid", ""));
    }
    let (mut coltype, mut size_raw) = d?;
    let length = len_of(length);
    if fieldtype == "Int" && length != 0 && length > 11 {
        // `d = frappe.db.type_map.get("Long Int")`.
        (coltype, size_raw) = type_of("Long Int")?;
    }
    let mut size: Option<String> = (!size_raw.is_empty()).then(|| size_raw.to_owned());
    if size.is_some() {
        if is_configurable_decimal(fieldtype) {
            let width = if length != 0 {
                length
            } else {
                DEFAULT_DECIMAL_LENGTH
            };
            // `precision not in (None, "")`.
            let prec = match precision {
                Some(p) if !p.is_empty() => cint_str(p),
                _ => DEFAULT_DECIMAL_PRECISION,
            };
            let prec = if prec > width { width } else { prec };
            size = Some(format!("{width},{prec}"));
        }
        if length != 0 {
            if coltype == "varchar" {
                size = Some(if length < 64 { 64 } else { length }.to_string());
            } else if coltype == "int" && length < 11 {
                size = Some(length.to_string());
            }
        }
    }
    Some(match size {
        Some(s) => format!("{coltype}({s})"),
        None => coltype.to_owned(),
    })
}

/// `frappe.db.escape(s, percent=True)` of MariaDB mysqlclient (`mysqlclient.py:273-289`): MySQLdb's `escape_string`
/// (`mysql_escape_string`: `\0`, `\n`, `\r`, `\\`, `'`, `"`, `\x1a` get a leading backslash), a backtick becomes ``
/// \` ``, `%` becomes `%%`, wrapped in single quotes. Empty text (falsy) -> `''`. Because DDL runs without parameters
/// (`database.py:sql`: `values` empty -> None), `%%` is stored literally in the column DEFAULT (M5-D10 b).
pub fn escape_default(s: &str) -> String {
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
            '`' => out.push_str("\\`"),
            '%' => out.push_str("%%"),
            c => out.push(c),
        }
    }
    out.push('\'');
    out
}

/// `frappe.bold(text)`.
pub(crate) fn bold(text: &str) -> String {
    format!("<strong>{text}</strong>")
}

/// `database/schema.py:validate_column_name(n)` (400-410): every character that matches `[\W]` is collected (order and
/// duplicates as they are, `re.findall`), then `frappe.throw(_("Fieldname {0} cannot have special characters like
/// {1}").format(frappe.bold(cstr(n)), ...), frappe.db.InvalidColumnName)`. `SPECIAL_CHAR_PATTERN` =
/// `re.compile(r"[\W]", flags=re.UNICODE)`: word character = [`karat_core::pystr::py_word_char`] (CPython table S13,
/// K-M5-27; G2 replaced the ASCII predicate of S12 at the request of S12/S13).
pub fn validate_column_name(n: &str) -> Result<&str, FrappeError> {
    let special: Vec<String> = n
        .chars()
        .filter(|c| !karat_core::pystr::py_word_char(*c))
        .map(|c| format!("\"{c}\""))
        .collect();
    if special.is_empty() {
        return Ok(n);
    }
    Err(FrappeError::throw(
        ExcType::InvalidColumnName,
        format!(
            "Fieldname {} cannot have special characters like {}",
            bold(n),
            special.join(", ")
        ),
    ))
}

/// `cint(x)` for optional text (`cint(None)` = 0) as an unbounded Python int (`utils/data.py:cint` 1166-1192:
/// `int(s)`, then `int(float(s))`). An Int/Check default outside i64 is not clamped (G2B-1, K-M5-34): `get_definition`
/// writes its decimal text as it is, so MariaDB rejects the DDL with 1067 like upstream, and `default_changed`
/// compares the full value (`9223372036854775808` != `9223372036854775807`).
fn cint_opt(s: Option<&str>) -> PyInt {
    s.map_or(PyInt::Small(0), cint_str_big)
}

/// `flt(x)` (`utils/data.py:flt` 1123-1163) for optional text: commas are dropped, then `float()`, failure -> 0.0.
pub(crate) fn flt_opt(s: Option<&str>) -> f64 {
    let Some(s) = s else { return 0.0 };
    let cleaned: String = s.chars().filter(|c| *c != ',').collect();
    py_float_str(&cleaned).unwrap_or(0.0)
}

/// Column default in the SQL form of `DbColumn.get_definition`: a number (`cint`/`flt`) or an escaped literal.
fn sql_default(spec: &ColumnSpec) -> Option<String> {
    let ft = spec.fieldtype.as_str();
    if matches!(ft, "Check" | "Int") {
        return Some(cint_opt(spec.default.as_deref()).text());
    }
    if is_configurable_decimal(ft) {
        return Some(py_float_repr(flt_opt(spec.default.as_deref())));
    }
    match spec.default.as_deref() {
        Some(d) if !d.is_empty() && !DEFAULT_SHORTCUTS.contains(&d) && !d.starts_with(':') => {
            Some(escape_default(d))
        }
        _ => None,
    }
}

/// Text base types (`text`, `longtext`): no UNIQUE and no index.
pub(crate) fn is_text_type(column_type: &str) -> bool {
    matches!(column_type, "text" | "longtext")
}

impl ColumnSpec {
    /// `get_definition(self.fieldtype, precision=self.precision, length=self.length, options=self.options)`
    /// with the Link UUID resolution from [`ColumnSpec::link_is_uuid`].
    pub fn column_type(&self) -> Option<String> {
        get_definition_resolved(
            &self.fieldtype,
            self.precision.as_deref(),
            self.length,
            self.link_is_uuid,
        )
    }

    /// `DbColumn.get_definition(for_modification)` (`schema.py:212-259`): column type, `NOT NULL` for `NOT_NULL_TYPES`
    /// and `not_nullable`, `DEFAULT` (always there for Check/Int `cint`, Currency/Float/Percent `flt`; other types if
    /// the default is not empty, not in `DEFAULT_SHORTCUTS`, and does not start with `:`; `not_nullable` without a
    /// default uses `get_not_null_defaults`), `UNIQUE` if `unique`, not `for_modification`, and the type is not text.
    pub fn definition(&self, for_modification: bool) -> Option<String> {
        let mut column_def = self.column_type()?;
        let mut null = !is_not_null_type(&self.fieldtype);
        let mut default = sql_default(self);
        if self.not_nullable == Some(true) && null {
            if default.is_none() {
                default = match get_not_null_defaults(&self.fieldtype) {
                    NotNullDefault::EmptyStr => Some(escape_default("")),
                    NotNullDefault::Zero => Some("0".to_owned()),
                    NotNullDefault::None => None,
                };
            }
            null = false;
        }
        let unique = self.unique && !for_modification && !is_text_type(&column_def);
        if !null {
            column_def.push_str(" NOT NULL");
        }
        if let Some(d) = default {
            column_def.push_str(" DEFAULT ");
            column_def.push_str(&d);
        }
        if unique {
            column_def.push_str(" UNIQUE");
        }
        Some(column_def)
    }

    /// The `type_map` base type of this column's fieldtype (`frappe.db.type_map.get(fieldtype)[0]`).
    pub fn base_type(&self) -> Option<&'static str> {
        base_type(&self.fieldtype)
    }

    /// `DbColumn.default_changed(current_def)` (`schema.py:323-347`): `decimal` columns through
    /// [`ColumnSpec::default_changed_for_decimal`]; otherwise the DB default loses its quotes
    /// (`lstrip("'")`/`rstrip("'")`, `\\` -> `\`; `NULL`/None = None) and is compared per fieldtype: Int/Check `cint`,
    /// Currency/Float/Percent `flt`, Time [`default_changed_for_time`], varchar/text/longtext as text (`cstr`; a None
    /// DB default stays None if the column is NOT NULL), other fieldtypes as they are. Errors only come from the
    /// decimal branch (`ValueError`).
    pub fn default_changed(&self, current: &CurrentColumn) -> Result<bool, FrappeError> {
        if current.column_type.contains("decimal") {
            return self.default_changed_for_decimal(current);
        }
        let cur_default: Option<String> = match current.default.as_deref() {
            None | Some("NULL") => None,
            Some(d) => Some(
                d.trim_start_matches('\'')
                    .trim_end_matches('\'')
                    .replace("\\\\", "\\"),
            ),
        };
        let new_default = self.default.as_deref();
        let ft = self.fieldtype.as_str();
        if matches!(ft, "Int" | "Check") {
            return Ok(cint_opt(cur_default.as_deref()) != cint_opt(new_default));
        }
        if is_configurable_decimal(ft) {
            return Ok(flt_opt(cur_default.as_deref()) != flt_opt(new_default));
        }
        if ft == "Time" {
            return Ok(default_changed_for_time(
                cur_default.as_deref(),
                new_default,
            ));
        }
        if matches!(base_type(ft), Some("varchar" | "longtext" | "text")) {
            let new = new_default.unwrap_or_default();
            let cur = if current.not_nullable {
                cur_default
            } else {
                Some(cur_default.unwrap_or_default())
            };
            return Ok(cur.as_deref() != Some(new));
        }
        Ok(cur_default.as_deref() != new_default)
    }

    /// `DbColumn.default_changed_for_decimal(current_def)` (`schema.py:349-378`). A `float()` that fails in the last
    /// branch escapes as `ValueError` (upstream only catches `TypeError`).
    pub fn default_changed_for_decimal(
        &self,
        current: &CurrentColumn,
    ) -> Result<bool, FrappeError> {
        let cur = match current.default.as_deref() {
            Some("NULL") => None,
            d => d,
        };
        let new = self.default.as_deref();
        let empty = |d: Option<&str>| d.is_none_or(str::is_empty);
        if empty(cur) && empty(new) {
            return Ok(false);
        }
        if flt_opt(cur) == 0.0 && flt_opt(new) == 0.0 {
            return Ok(false);
        }
        if empty(cur) {
            // `float(self.default)` succeeds -> True, `ValueError` -> False.
            return Ok(py_float_str(new.unwrap_or_default()).is_some());
        }
        if empty(new) {
            return Ok(true);
        }
        let a = py_float(cur.unwrap_or_default())?;
        let b = py_float(new.unwrap_or_default())?;
        Ok(a != b)
    }
}

/// Python's `float(s)`: `ValueError: could not convert string to float: '<s>'` on failure.
fn py_float(s: &str) -> Result<f64, FrappeError> {
    py_float_str(s).ok_or_else(|| {
        FrappeError::new(
            ExcType::ValueError,
            format!("could not convert string to float: {}", repr_str(s)),
        )
    })
}

/// One `%H`/`%M`/`%S` component of `_strptime`: 1-2 ASCII digits, two digits are limited by `first_max` for the first
/// digit (`%H`: `2[0-3]|[0-1]\d|\d`, `%M`: `[0-5]\d|\d`, `%S`: `6[0-1]|[0-5]\d|\d`).
fn strptime_part(p: &str, kind: char) -> Option<u32> {
    let b = p.as_bytes();
    if b.is_empty() || b.len() > 2 || !b.iter().all(u8::is_ascii_digit) {
        return None;
    }
    let v: u32 = p.parse().ok()?;
    if b.len() == 2 {
        let ok = match kind {
            'H' => b[0] <= b'1' || (b[0] == b'2' && b[1] <= b'3'),
            'M' => b[0] <= b'5',
            _ => b[0] <= b'5' || (b[0] == b'6' && b[1] <= b'1'),
        };
        if !ok {
            return None;
        }
    }
    Some(v)
}

/// `datetime.strptime(val, fmt).time().strftime("%H:%M:%S.%f")` for the three `default_changed_for_time` formats
/// (`%H:%M:%S.%f`, `%H:%M:%S`, `%H:%M`); seconds 60/61 pass the regex but `datetime(...)` rejects them (`ValueError`).
/// Only ASCII digits (Python's regex `\d` also accepts Unicode digits; Time defaults do not use them).
fn strptime_time(val: &str, fmt: usize) -> Option<String> {
    let parts: Vec<&str> = val.split(':').collect();
    let (h, m, s, us) = match (fmt, parts.as_slice()) {
        (0, [h, m, rest]) => {
            let (s, f) = rest.split_once('.')?;
            if f.is_empty() || f.len() > 6 || !f.bytes().all(|c| c.is_ascii_digit()) {
                return None;
            }
            let us: u32 = format!("{f:0<6}").parse().ok()?;
            (h, m, Some(s), us)
        }
        (1, [h, m, s]) => (h, m, Some(*s), 0),
        (2, [h, m]) => (h, m, None, 0),
        _ => return None,
    };
    let h = strptime_part(h, 'H')?;
    let m = strptime_part(m, 'M')?;
    let s = match s {
        Some(s) => strptime_part(s, 'S')?,
        None => 0,
    };
    if s > 59 {
        return None;
    }
    Some(format!("{h:02}:{m:02}:{s:02}.{us:06}"))
}

/// `normalize_time(val)` in `DbColumn.default_changed_for_time`: empty -> None, three formats are tried in order, all
/// fail -> the text as it is.
fn normalize_time(val: Option<&str>) -> Option<String> {
    let v = val.filter(|v| !v.is_empty())?;
    (0..3)
        .find_map(|fmt| strptime_time(v, fmt))
        .or_else(|| Some(v.to_owned()))
}

/// `DbColumn.default_changed_for_time(cur_default, new_default)` (`schema.py:380-397`).
pub fn default_changed_for_time(cur: Option<&str>, new: Option<&str>) -> bool {
    normalize_time(cur) != normalize_time(new)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn get_definition_basic_rules() {
        assert_eq!(
            get_definition("Data", None, None, None).unwrap(),
            "varchar(140)"
        );
        assert_eq!(
            get_definition("Data", None, Some(10), None).unwrap(),
            "varchar(64)"
        );
        assert_eq!(
            get_definition("Data", None, Some(1001), None).unwrap(),
            "varchar(1001)"
        );
        assert_eq!(
            get_definition("Int", None, Some(10), None).unwrap(),
            "int(10)"
        );
        assert_eq!(
            get_definition("Int", None, Some(11), None).unwrap(),
            "int(11)"
        );
        assert_eq!(
            get_definition("Int", None, Some(15), None).unwrap(),
            "bigint(20)"
        );
        assert_eq!(
            get_definition("Currency", Some("2"), None, None).unwrap(),
            "decimal(21,2)"
        );
        assert_eq!(
            get_definition("Float", None, Some(10), None).unwrap(),
            "decimal(10,9)"
        );
        assert_eq!(
            get_definition("Float", Some("10"), Some(10), None).unwrap(),
            "decimal(10,10)"
        );
        assert_eq!(
            get_definition("Percent", Some(""), Some(1001), None).unwrap(),
            "decimal(1001,9)"
        );
        assert_eq!(
            get_definition("Duration", Some("2"), Some(10), None).unwrap(),
            "decimal(21,9)"
        );
        assert_eq!(
            get_definition("Rating", None, None, None).unwrap(),
            "decimal(3,2)"
        );
        assert_eq!(
            get_definition("Text", None, Some(10), None).unwrap(),
            "text"
        );
        assert_eq!(get_definition("JSON", None, None, None).unwrap(), "json");
        assert_eq!(get_definition("Section Break", None, None, None), None);
        assert_eq!(
            get_definition_resolved("Link", None, Some(10), true).unwrap(),
            "uuid"
        );
        assert_eq!(
            get_definition("Link", None, None, Some("KT UUID")).unwrap(),
            "varchar(140)"
        );
    }

    #[test]
    fn escape_like_mysqlclient() {
        assert_eq!(escape_default(""), "''");
        assert_eq!(escape_default("10%"), "'10%%'");
        assert_eq!(escape_default("10%`x"), "'10%%\\`x'");
        assert_eq!(
            escape_default("it's \"q\"\n\\"),
            "'it\\'s \\\"q\\\"\\n\\\\'"
        );
        assert_eq!(escape_default("a\0b\r\u{1a}é"), "'a\\0b\\r\\Zé'");
    }

    /// `SPECIAL_CHAR_PATTERN` `[\W]` `re.UNICODE`: Unicode letters/digits pass (golden `câmpo`, `名前`), punctuation and
    /// Unicode spaces do not.
    #[test]
    fn validate_column_name_unicode() {
        assert_eq!(validate_column_name("custom_x1").unwrap(), "custom_x1");
        let e = validate_column_name("a-b c-").unwrap_err();
        assert_eq!(e.exc, ExcType::InvalidColumnName);
        assert_eq!(
            e.message,
            "Fieldname <strong>a-b c-</strong> cannot have special characters like \"-\", \" \", \"-\""
        );
        assert_eq!(validate_column_name("câmpo").unwrap(), "câmpo");
        assert_eq!(validate_column_name("名前_2").unwrap(), "名前_2");
        assert_eq!(validate_column_name("x\u{0663}").unwrap(), "x\u{0663}");
        let e = validate_column_name("a\u{00a0}b\u{2013}").unwrap_err();
        assert_eq!(
            e.message,
            "Fieldname <strong>a\u{00a0}b\u{2013}</strong> cannot have special characters like \"\u{00a0}\", \"\u{2013}\""
        );
    }

    #[test]
    fn definition_not_null_default_unique() {
        let col = |ft: &str| ColumnSpec {
            fieldname: "f".into(),
            fieldtype: ft.into(),
            ..ColumnSpec::default()
        };
        assert_eq!(
            col("Int").definition(false).unwrap(),
            "int(11) NOT NULL DEFAULT 0"
        );
        let mut c = col("Check");
        c.default = Some("1".into());
        assert_eq!(
            c.definition(false).unwrap(),
            "tinyint(4) NOT NULL DEFAULT 1"
        );
        let mut c = col("Currency");
        c.precision = Some("2".into());
        assert_eq!(
            c.definition(false).unwrap(),
            "decimal(21,2) NOT NULL DEFAULT 0.0"
        );
        let mut c = col("Select");
        c.default = Some("A".into());
        assert_eq!(c.definition(false).unwrap(), "varchar(140) DEFAULT 'A'");
        let mut c = col("Data");
        c.unique = true;
        assert_eq!(c.definition(false).unwrap(), "varchar(140) UNIQUE");
        assert_eq!(c.definition(true).unwrap(), "varchar(140)");
        let mut c = col("Text");
        c.unique = true;
        assert_eq!(c.definition(false).unwrap(), "text");
        let mut c = col("Data");
        c.default = Some("Today".into());
        assert_eq!(c.definition(false).unwrap(), "varchar(140)");
        c.default = Some(":x".into());
        assert_eq!(c.definition(false).unwrap(), "varchar(140)");
        c.not_nullable = Some(true);
        assert_eq!(
            c.definition(false).unwrap(),
            "varchar(140) NOT NULL DEFAULT ''"
        );
        let mut c = col("Duration");
        c.not_nullable = Some(true);
        assert_eq!(
            c.definition(false).unwrap(),
            "decimal(21,9) NOT NULL DEFAULT 0"
        );
        let mut c = col("Long Int");
        c.not_nullable = Some(true);
        assert_eq!(
            c.definition(false).unwrap(),
            "bigint(20) NOT NULL DEFAULT ''"
        );
    }
}
