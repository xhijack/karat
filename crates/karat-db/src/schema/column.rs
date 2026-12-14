//! Kolom tabel DocType (FR-DB-8): port `frappe/database/schema.py` (`get_definition` 417-465, `DbColumn` 179-389,
//! `validate_column_name` 400-410) dan `frappe.db.escape` konektor mysqlclient
//! (`frappe/database/mariadb/mysqlclient.py:MariaDBDatabase.escape` 273-289).

use super::type_map::{
    DEFAULT_DECIMAL_LENGTH, DEFAULT_DECIMAL_PRECISION, DEFAULT_SHORTCUTS, NotNullDefault,
    base_type, get_not_null_defaults, is_configurable_decimal, is_not_null_type, type_of,
};
use karat_core::pyrepr::py_float_repr;
use karat_core::pystr::{cint_str, py_float_str};
use karat_core::{ExcType, FrappeError};

/// Satu kolom yang diinginkan meta (`DbColumn.__init__`): field ber-nilai, kolom opsional (`_comments`, ...), atau
/// `_seen`. Nilai mengikuti atribut DocField apa adanya; `None` = atribut tidak ada (`field.get(...)` -> None,
/// mis. kolom opsional `{"fieldname": ..., "fieldtype": "Text"}`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ColumnSpec {
    pub fieldname: String,
    pub fieldtype: String,
    /// `length` DocField (`Int`); None/0 = tidak diisi.
    pub length: Option<i64>,
    /// `default` DocField (teks).
    pub default: Option<String>,
    /// `search_index` (`set_index`).
    pub search_index: bool,
    pub options: Option<String>,
    pub unique: bool,
    /// `precision` DocField (Select, teks).
    pub precision: Option<String>,
    /// `not_nullable` DocField; None untuk kolom tanpa atribut itu (kolom opsional).
    pub not_nullable: Option<bool>,
    /// Hasil `frappe.db.exists("DocType", options) and frappe.get_meta(options).autoname == "UUID"` untuk field
    /// Link (`get_definition` 427-436), diisi pemanggil yang punya meta (`karat_meta::schema::table_spec`).
    pub link_is_uuid: bool,
}

/// Nama upstream `DbColumn` (`database/schema.py`).
pub type DbColumn = ColumnSpec;

/// `cint(length)` untuk kolom: None = 0.
fn len_of(length: Option<i64>) -> i64 {
    length.unwrap_or(0)
}

/// `database/schema.py:get_definition(fieldtype, precision, length, options=options)` tanpa resolusi Link UUID:
/// `frappe.db.exists("DocType", options) and frappe.get_meta(options).autoname == "UUID"` butuh meta, yang tidak ada di
/// `karat-db` (M5-D10 a). `options` karena itu tidak mengubah hasil di sini; jalur skema memakai
/// [`get_definition_resolved`] lewat [`ColumnSpec::column_type`] dengan `link_is_uuid` yang sudah diresolusi
/// `karat_meta::schema::table_spec`.
pub fn get_definition(
    fieldtype: &str,
    precision: Option<&str>,
    length: Option<i64>,
    options: Option<&str>,
) -> Option<String> {
    let _ = options;
    get_definition_resolved(fieldtype, precision, length, false)
}

/// `get_definition` dengan resolusi Link UUID dari pemanggil (`link_is_uuid`, `schema.py:427-436`).
///
/// - Link ke DocType UUID -> `uuid`;
/// - Int dengan `length > 11` -> `type_map["Long Int"]` (`bigint(20)`);
/// - Currency/Float/Percent: `decimal(<length or 21>,<precision or 9>)`, precision dibatasi `<= width`;
/// - `length` diisi: varchar minimal 64, `int` dengan `length < 11` -> `int(<length>)`.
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

/// `frappe.db.escape(s, percent=True)` MariaDB mysqlclient (`mysqlclient.py:273-289`): `escape_string` MySQLdb
/// (`mysql_escape_string`: `\0`, `\n`, `\r`, `\\`, `'`, `"`, `\x1a` diawali backslash), backtick menjadi `` \` ``,
/// `%` menjadi `%%`, dibungkus kutip tunggal. Teks kosong (falsy) -> `''`. Karena DDL dijalankan tanpa parameter
/// (`database.py:sql`: `values` kosong -> None), `%%` tersimpan literal di DEFAULT kolom (M5-D10 b).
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

/// Karakter `\w` (`re.UNICODE`) versi ASCII: huruf/digit ASCII dan `_`. Karakter non-ASCII selalu dianggap bukan
/// karakter kata sampai predikat Unicode CPython S13 (`karat_core::pystr::py_word_char`, plan bagian 3.2 S12/S13)
/// tersedia: fieldname non-ASCII yang diterima Frappe ditolak (fail-closed, tanpa DDL).
fn is_word_char_ascii(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// `database/schema.py:validate_column_name(n)` (400-410): setiap karakter yang cocok `[\W]` dikumpulkan (urutan dan
/// duplikat apa adanya, `re.findall`), lalu `frappe.throw(_("Fieldname {0} cannot have special characters like
/// {1}").format(frappe.bold(cstr(n)), ...), frappe.db.InvalidColumnName)`. Versi ASCII (lihat
/// [`is_word_char_ascii`]).
pub fn validate_column_name(n: &str) -> Result<&str, FrappeError> {
    let special: Vec<String> = n
        .chars()
        .filter(|c| !is_word_char_ascii(*c))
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

/// `cint(x)` untuk teks opsional (`cint(None)` = 0).
fn cint_opt(s: Option<&str>) -> i64 {
    s.map_or(0, cint_str)
}

/// `flt(x)` (`utils/data.py:flt` 1123-1163) untuk teks opsional: koma dibuang lalu `float()`, gagal -> 0.0.
pub(crate) fn flt_opt(s: Option<&str>) -> f64 {
    let Some(s) = s else { return 0.0 };
    let cleaned: String = s.chars().filter(|c| *c != ',').collect();
    py_float_str(&cleaned).unwrap_or(0.0)
}

/// Default kolom bentuk SQL hasil `DbColumn.get_definition`: angka (`cint`/`flt`) atau literal ter-escape.
fn sql_default(spec: &ColumnSpec) -> Option<String> {
    let ft = spec.fieldtype.as_str();
    if matches!(ft, "Check" | "Int") {
        return Some(cint_opt(spec.default.as_deref()).to_string());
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

/// Tipe dasar teks (`text`, `longtext`): tanpa UNIQUE dan tanpa index.
pub(crate) fn is_text_type(column_type: &str) -> bool {
    matches!(column_type, "text" | "longtext")
}

impl ColumnSpec {
    /// `get_definition(self.fieldtype, precision=self.precision, length=self.length, options=self.options)`
    /// dengan resolusi Link UUID dari [`ColumnSpec::link_is_uuid`].
    pub fn column_type(&self) -> Option<String> {
        get_definition_resolved(
            &self.fieldtype,
            self.precision.as_deref(),
            self.length,
            self.link_is_uuid,
        )
    }

    /// `DbColumn.get_definition(for_modification)` (`schema.py:212-259`): tipe kolom, `NOT NULL` untuk
    /// `NOT_NULL_TYPES` dan `not_nullable`, `DEFAULT` (Check/Int `cint`, Currency/Float/Percent `flt` selalu ada;
    /// tipe lain bila default tidak kosong, bukan `DEFAULT_SHORTCUTS`, tidak diawali `:`; `not_nullable` tanpa default
    /// memakai `get_not_null_defaults`), `UNIQUE` bila `unique`, bukan `for_modification`, dan tipe bukan teks.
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

    /// Tipe dasar `type_map` fieldtype kolom ini (`frappe.db.type_map.get(fieldtype)[0]`).
    pub fn base_type(&self) -> Option<&'static str> {
        base_type(&self.fieldtype)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn get_definition_aturan_dasar() {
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
    fn escape_seperti_mysqlclient() {
        assert_eq!(escape_default(""), "''");
        assert_eq!(escape_default("10%"), "'10%%'");
        assert_eq!(escape_default("10%`x"), "'10%%\\`x'");
        assert_eq!(
            escape_default("it's \"q\"\n\\"),
            "'it\\'s \\\"q\\\"\\n\\\\'"
        );
        assert_eq!(escape_default("a\0b\r\u{1a}é"), "'a\\0b\\r\\Zé'");
    }

    #[test]
    fn validate_column_name_ascii() {
        assert_eq!(validate_column_name("custom_x1").unwrap(), "custom_x1");
        let e = validate_column_name("a-b c-").unwrap_err();
        assert_eq!(e.exc, ExcType::InvalidColumnName);
        assert_eq!(
            e.message,
            "Fieldname <strong>a-b c-</strong> cannot have special characters like \"-\", \" \", \"-\""
        );
        assert!(validate_column_name("câmpo").is_err());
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
