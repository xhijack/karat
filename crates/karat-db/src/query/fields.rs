//! Parsing field `SELECT`, `ORDER BY`, dan `GROUP BY` (`database/query.py`: `parse_fields`,
//! `_validate_select_field`, `_parse_single_field_item`, `parse_string_field`, `DynamicTableField.parse`,
//! `_validate_and_parse_field_for_clause`, `_validate_order_by`, `_validate_group_by`).
//!
//! Pola regex upstream di-port ke crate `regex`; backreference (`(`?)(\w+)\2`) ditulis sebagai alternasi
//! yang setara karena kedua ujung pola berjangkar.

use super::py::{self, is_alnum};
use super::{QueryError, QueryResult};
use karat_core::meta::is_table_fieldtype;
use karat_core::{DocMeta, ExcType};
use regex::Regex;
use serde_json::Value as Json;
use std::sync::LazyLock;

/// `ALLOWED_FIELD_PATTERN`.
static ALLOWED_FIELD: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(
        r"(?i)^(?:(`[\w\s-]+`|\w+)\.)?(`\w+`|\w+)(?:\s+as\s+(?:`[\w\s-]+`|'[\w\s:-]+'|\w+))?$",
    )
    .ok()
});

/// `FIELD_PARSE_REGEX` = `^(?:(`?)(tab[\w\s-]+)\1\.)?(`?)(\w+)\3$`.
static FIELD_PARSE: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(r"^(?:(?:`(tab[\w\s-]+)`|(tab[\w\s-]+))\.)?(?:`(\w+)`|(\w+))$").ok()
});

/// `BACKTICK_FIELD_PARSE_REGEX` = ``^`tab([\w\s-]+)`\.(`?)(\w+)\2$``.
static BACKTICK_FIELD: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^`tab([\w\s-]+)`\.(?:`(\w+)`|(\w+))$").ok());

/// `CHILD_TABLE_FIELD_PATTERN` = `^[`"]?tab([\w\s]+)[`"]?\.([`"]?)(\w+)\2$`.
static CHILD_TABLE_FIELD: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r#"^[`"]?tab([\w\s]+)[`"]?\.(?:`(\w+)`|"(\w+)"|(\w+))$"#).ok());

/// `FUNCTION_CALL_PATTERN` (ASCII).
static FUNCTION_CALL: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"(?-u)^\s*[a-zA-Z_][a-zA-Z0-9_]*\s*\(").ok());

/// `SIMPLE_FIELD_PATTERN`.
static SIMPLE_FIELD: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^\w+$").ok());

/// `re.split(r"\s+as\s+", field, flags=re.IGNORECASE)`.
static AS_SPLIT: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"(?i)\s+as\s+").ok());

fn re(r: &'static LazyLock<Option<Regex>>) -> QueryResult<&'static Regex> {
    r.as_ref()
        .ok_or_else(|| QueryError::unsupported("pola regex mesin query gagal dikompilasi"))
}

/// `SIMPLE_FIELD_PATTERN.match(s)`.
pub(crate) fn is_simple_field(s: &str) -> QueryResult<bool> {
    Ok(re(&SIMPLE_FIELD)?.is_match(s))
}

/// Satu item `SELECT`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SelectItem {
    /// `*` (`table.star`).
    Star,
    /// Kolom tabel utama, dengan alias opsional.
    Column { name: String, alias: Option<String> },
}

/// `COMMA_PATTERN.split(s)` (`,\s*(?![^()]*\))`): koma di luar kurung, beserta spasi sesudahnya.
pub(crate) fn split_commas(s: &str) -> Vec<String> {
    let chars: Vec<char> = s.chars().collect();
    let mut parts = Vec::new();
    let mut cur = String::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == ',' {
            let mut j = i + 1;
            while j < chars.len() && chars[j].is_whitespace() {
                j += 1;
            }
            // Lookahead `[^()]*\)`: karakter kurung pertama di depan adalah `)`.
            let inside = chars[j..]
                .iter()
                .find(|c| **c == '(' || **c == ')')
                .is_some_and(|c| *c == ')');
            if !inside {
                parts.push(std::mem::take(&mut cur));
                i = j;
                continue;
            }
        }
        cur.push(c);
        i += 1;
    }
    parts.push(cur);
    parts
}

/// `<class 'int'>` untuk pesan `Invalid field type`.
fn py_class(v: &Json) -> String {
    format!("<class '{}'>", py::type_name(v))
}

/// `Engine.parse_fields(fields)`.
pub(crate) fn parse_fields(
    fields: &Json,
    doctype: &str,
    meta: &DocMeta,
) -> QueryResult<Vec<SelectItem>> {
    if !py::truthy(fields) {
        return Ok(Vec::new());
    }
    let mut initial: Vec<Json> = Vec::new();
    match fields {
        Json::String(s) => {
            initial.extend(
                split_commas(s)
                    .into_iter()
                    .map(|f| f.trim().to_owned())
                    .filter(|f| !f.is_empty())
                    .map(Json::String),
            );
        }
        Json::Array(items) => {
            for item in items {
                match item {
                    Json::Null => {}
                    Json::String(s) if s.contains(',') => initial.extend(
                        split_commas(s)
                            .into_iter()
                            .map(|f| f.trim().to_owned())
                            .filter(|f| !f.is_empty())
                            .map(Json::String),
                    ),
                    other => initial.push(other.clone()),
                }
            }
        }
        _ => {
            return Err(QueryError::throw(
                ExcType::ValidationError,
                "Fields must be a string, list, tuple, pypika Field, or pypika Function",
            ));
        }
    }

    let mut out = Vec::new();
    for item in &initial {
        match item {
            Json::String(s) => {
                let sanitized = validate_select_field(s.trim())?;
                if !sanitized.is_empty() {
                    out.push(parse_single_field_item(sanitized, doctype, meta)?);
                }
            }
            // STUB S-QUERY-02: field dict (fungsi SQL `{"COUNT": "*"}`, operator, child query).
            Json::Object(_) => {
                return Err(QueryError::unsupported(
                    "field dict (fungsi SQL, operator, child query) di mesin query",
                ));
            }
            other => {
                return Err(QueryError::throw(
                    ExcType::ValidationError,
                    format!("Invalid field type: {}", py_class(other)),
                ));
            }
        }
    }
    Ok(out)
}

/// `_validate_select_field(field)`.
pub(crate) fn validate_select_field(field: &str) -> QueryResult<&str> {
    if field == "*" || py::is_digit(field) {
        return Ok(field);
    }
    if re(&FUNCTION_CALL)?.is_match(field) {
        return Err(QueryError::throw(
            ExcType::ValidationError,
            format!(
                "SQL functions are not allowed as strings in SELECT: {field}. Use dict syntax like {{'COUNT': '*'}} instead."
            ),
        ));
    }
    if re(&ALLOWED_FIELD)?.is_match(field) {
        return Ok(field);
    }
    Err(QueryError::throw(
        ExcType::PermissionError,
        format!(
            "Invalid field format for SELECT: {field}. Field names must be simple, backticked, table-qualified, aliased, or '*'."
        ),
    ))
}

/// Hasil `DynamicTableField.parse`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Dynamic {
    /// Bukan akses link/child: diproses parser standar.
    None,
    /// `ChildTableField` (`tabChild.field` atau `table_field.field`).
    Child,
    /// `LinkTableField` (`link_field.field`).
    Link,
}

/// `DynamicTableField.parse(field, doctype, allow_tab_notation)`: hanya jenisnya, karena join link/child
/// dijawab D-4 di M1.
pub(crate) fn dynamic_parse(
    field: &str,
    doctype: &str,
    meta: &DocMeta,
    allow_tab_notation: bool,
) -> QueryResult<Dynamic> {
    if !field.contains('.') {
        return Ok(Dynamic::None);
    }
    let mut field = field.to_owned();
    if field.to_lowercase().contains(" as ") {
        let parts: Vec<&str> = re(&AS_SPLIT)?.split(&field).collect();
        if parts.len() > 1 {
            field = parts[0].trim().to_owned();
        }
    }
    if allow_tab_notation && let Some(caps) = re(&CHILD_TABLE_FIELD)?.captures(&field) {
        let child = caps.get(1).map_or("", |m| m.as_str());
        return Ok(if child == doctype {
            Dynamic::None
        } else {
            Dynamic::Child
        });
    }
    let Some((parent_field, target)) = field.split_once('.') else {
        return Ok(Dynamic::None);
    };
    if !is_alnum(&parent_field.replace('_', "")) || !is_alnum(&target.replace('_', "")) {
        return Ok(Dynamic::None);
    }
    let Some(linked) = meta.get_field(parent_field) else {
        return Ok(Dynamic::None);
    };
    let ft = linked.fieldtype();
    Ok(if ft == "Link" {
        Dynamic::Link
    } else if is_table_fieldtype(ft) {
        Dynamic::Child
    } else {
        Dynamic::None
    })
}

/// `_parse_single_field_item(field)` untuk string yang sudah divalidasi.
fn parse_single_field_item(field: &str, doctype: &str, meta: &DocMeta) -> QueryResult<SelectItem> {
    match dynamic_parse(field, doctype, meta, true)? {
        Dynamic::None => parse_string_field(field, doctype),
        // STUB S-QUERY-02: join child table / link di SELECT.
        Dynamic::Child => Err(QueryError::unsupported(format!(
            "field child table di SELECT ({field})"
        ))),
        Dynamic::Link => Err(QueryError::unsupported(format!(
            "field link_field.field di SELECT ({field})"
        ))),
    }
}

/// `Engine.parse_string_field(field)`.
pub(crate) fn parse_string_field(field: &str, doctype: &str) -> QueryResult<SelectItem> {
    if field == "*" {
        return Ok(SelectItem::Star);
    }
    let mut alias = None;
    let mut field_part = field.to_owned();
    if field.to_lowercase().contains(" as ") {
        let parts: Vec<&str> = re(&AS_SPLIT)?.split(field).collect();
        if parts.len() > 1 {
            field_part = parts[0].trim().to_owned();
            alias = Some(
                parts[1]
                    .trim()
                    .trim_matches(|c| c == '`' || c == '"' || c == '\'')
                    .to_owned(),
            );
        }
    }
    let Some(caps) = re(&FIELD_PARSE)?.captures(&field_part) else {
        return Err(QueryError::throw(
            ExcType::ValidationError,
            format!("Could not parse field: {field}"),
        ));
    };
    let table = caps.get(1).or_else(|| caps.get(2)).map(|m| m.as_str());
    let name = caps
        .get(3)
        .or_else(|| caps.get(4))
        .map_or("", |m| m.as_str())
        .to_owned();
    if let Some(table) = table {
        let table_doctype = table.strip_prefix("tab").unwrap_or(table);
        if table_doctype != doctype {
            // STUB S-QUERY-02: pypika menulis kolom tabel lain tanpa namespace (query satu tabel).
            return Err(QueryError::unsupported(format!(
                "field tabel lain di SELECT ({field})"
            )));
        }
    }
    Ok(SelectItem::Column { name, alias })
}

/// `_parse_backtick_field_notation(field)`: `` `tabDocType`.`field` `` -> (doctype, field).
pub(crate) fn parse_backtick_field(field: &str) -> QueryResult<Option<(String, String)>> {
    Ok(re(&BACKTICK_FIELD)?.captures(field.trim()).map(|caps| {
        (
            caps.get(1).map_or("", |m| m.as_str()).to_owned(),
            caps.get(2)
                .or_else(|| caps.get(3))
                .map_or("", |m| m.as_str())
                .to_owned(),
        )
    }))
}

/// Hasil `_validate_and_parse_field_for_clause`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ClauseField {
    /// Alias field (`Field(alias)`), tanpa cek permission.
    Alias(String),
    /// Kolom tabel utama yang perlu dicek permission-nya (`check_filter_field_permission`).
    Column(String),
}

/// `_validate_and_parse_field_for_clause(field_name, clause_name)` tanpa cek permission (dilakukan pemanggil
/// untuk [`ClauseField::Column`]).
pub(crate) fn parse_clause_field(
    field_name: &str,
    clause: &str,
    doctype: &str,
    meta: &DocMeta,
    aliases: &[String],
) -> QueryResult<ClauseField> {
    if py::is_digit(field_name) {
        // STUB S-QUERY-02: pypika menulis angka sebagai identifier `1`, bukan posisi kolom.
        return Err(QueryError::unsupported(format!(
            "{clause} dengan nomor kolom ({field_name})"
        )));
    }
    if aliases.iter().any(|a| a == field_name) {
        return Ok(ClauseField::Alias(field_name.to_owned()));
    }
    if field_name.contains('`') {
        if let Some((table_doctype, name)) = parse_backtick_field(field_name)? {
            if table_doctype != doctype {
                // STUB S-QUERY-02: pypika menulis kolom tabel lain tanpa namespace; permission dicek pada
                // DocType tabel itu.
                return Err(QueryError::unsupported(format!(
                    "{clause} dengan kolom tabel lain ({field_name})"
                )));
            }
            return Ok(ClauseField::Column(name));
        }
        return Err(QueryError::throw(
            ExcType::ValidationError,
            format!("{clause} has invalid backtick notation: {field_name}"),
        ));
    }
    match dynamic_parse(field_name, doctype, meta, false)? {
        Dynamic::None => {}
        Dynamic::Child | Dynamic::Link => {
            return Err(QueryError::unsupported(format!(
                "{clause} dengan field link/child table ({field_name})"
            )));
        }
    }
    if !is_simple_field(field_name)? {
        return Err(QueryError::throw(
            ExcType::ValidationError,
            format!(
                "Invalid field format in {clause}: {field_name}. Use 'field', 'link_field.field', or 'child_table.field'."
            ),
        ));
    }
    Ok(ClauseField::Column(field_name.to_owned()))
}

/// Satu deklarasi `ORDER BY` hasil `_validate_order_by`: field dan arah (`None` = tanpa arah).
pub(crate) fn split_order_declarations(order_by: &str) -> Vec<(String, Option<String>)> {
    let mut out = Vec::new();
    for declaration in order_by.split(',') {
        let d = declaration.trim();
        if d.is_empty() {
            continue;
        }
        let parts: Vec<&str> = d.split_whitespace().collect();
        let last = parts.last().map(|p| p.to_lowercase());
        match last {
            Some(dir) if parts.len() > 1 && (dir == "asc" || dir == "desc") => {
                out.push((parts[..parts.len() - 1].join(" "), Some(dir)));
            }
            _ => out.push((d.to_owned(), None)),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use karat_core::{MetaRow, Value};
    use serde_json::json;

    fn meta() -> DocMeta {
        let mut m = DocMeta::new("KT Simple");
        for (f, ft) in [("title", "Data"), ("user", "Link"), ("items", "Table")] {
            let mut v = indexmap::IndexMap::new();
            v.insert("fieldname".to_owned(), Value::from(f));
            v.insert("fieldtype".to_owned(), Value::from(ft));
            m.fields.push(MetaRow::new("DocField", v));
        }
        m
    }

    fn col(name: &str, alias: Option<&str>) -> SelectItem {
        SelectItem::Column {
            name: name.into(),
            alias: alias.map(str::to_owned),
        }
    }

    #[test]
    fn koma_di_luar_kurung() {
        assert_eq!(split_commas("a, b,c"), ["a", "b", "c"]);
        assert_eq!(split_commas("count(a, b), c"), ["count(a, b)", "c"]);
        assert_eq!(split_commas("a,"), ["a", ""]);
    }

    #[test]
    fn field_har_dan_alias() {
        let m = meta();
        let f = json!([
            "`tabKT Simple`.`name`",
            "title",
            "`title` as t",
            "`tabKT Simple`.`title` AS 't x'",
            "`tabKT Simple`.title as y",
            "*"
        ]);
        assert_eq!(
            parse_fields(&f, "KT Simple", &m).unwrap(),
            [
                col("name", None),
                col("title", None),
                col("title", Some("t")),
                col("title", Some("t x")),
                col("title", Some("y")),
                SelectItem::Star,
            ]
        );
        assert_eq!(
            parse_fields(&json!("name, title"), "KT Simple", &m).unwrap(),
            [col("name", None), col("title", None)]
        );
        assert!(
            parse_fields(&json!(null), "KT Simple", &m)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn field_ditolak_seperti_upstream() {
        let m = meta();
        let err = |f: Json| match parse_fields(&f, "KT Simple", &m) {
            Err(QueryError::Throw { exc, message, .. }) => (exc, message),
            other => panic!("{other:?}"),
        };
        assert_eq!(
            err(json!(["count(name)"])),
            (
                ExcType::ValidationError,
                "SQL functions are not allowed as strings in SELECT: count(name). Use dict syntax like {'COUNT': '*'} instead.".into()
            )
        );
        assert_eq!(err(json!(["a b c"])).0, ExcType::PermissionError);
        // Nama tabel berspasi tanpa backtick tidak cocok ALLOWED_FIELD_PATTERN.
        assert_eq!(
            err(json!(["tabKT Simple.title"])).0,
            ExcType::PermissionError
        );
        assert_eq!(err(json!(["title.x"])).1, "Could not parse field: title.x");
        assert_eq!(
            err(json!([5])).1,
            "Invalid field type: <class 'int'>".to_owned()
        );
        assert!(matches!(
            parse_fields(&json!(["`tabUser`.`name`"]), "KT Simple", &m),
            Err(QueryError::Unsupported(_))
        ));
        assert!(matches!(
            parse_fields(&json!(["user.full_name"]), "KT Simple", &m),
            Err(QueryError::Unsupported(_))
        ));
        assert!(matches!(
            parse_fields(&json!([{"COUNT": "*"}]), "KT Simple", &m),
            Err(QueryError::Unsupported(_))
        ));
    }

    #[test]
    fn klausa_order() {
        let m = meta();
        assert_eq!(
            split_order_declarations("`tabKT Simple`.`creation` desc, title,qty ASC"),
            [
                ("`tabKT Simple`.`creation`".into(), Some("desc".into())),
                ("title".into(), None),
                ("qty".into(), Some("asc".into())),
            ]
        );
        let p = |f: &str| parse_clause_field(f, "Order By", "KT Simple", &m, &["t".into()]);
        assert_eq!(
            p("`tabKT Simple`.`creation`").unwrap(),
            ClauseField::Column("creation".into())
        );
        assert_eq!(p("t").unwrap(), ClauseField::Alias("t".into()));
        assert!(matches!(
            p("(select 1)"),
            Err(QueryError::Throw { message, .. })
                if message == "Invalid field format in Order By: (select 1). Use 'field', 'link_field.field', or 'child_table.field'."
        ));
        assert!(matches!(
            p("`tabKT Simple`.`a b`"),
            Err(QueryError::Throw { message, .. }) if message == "Order By has invalid backtick notation: `tabKT Simple`.`a b`"
        ));
    }
}
