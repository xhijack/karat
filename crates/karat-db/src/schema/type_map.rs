//! MariaDB schema constants of Frappe v16 (FR-DB-8, M5-D10 a).
//!
//! - `frappe/database/mariadb/mysqlclient.py:MariaDBDatabase.setup_type_map` (209-246): `type_map` of the default v16
//!   connector (`use_mysqlclient` defaults to 1, `database/__init__.py:78-94`), and `MAX_ROW_SIZE_LIMIT` (207).
//! - `frappe/database/database.py:Database` (92-99): `VARCHAR_LEN`, `MAX_COLUMN_LENGTH`, `OPTIONAL_COLUMNS`,
//!   `DEFAULT_SHORTCUTS`, `STANDARD_VARCHAR_COLUMNS`, `DEFAULT_COLUMNS`, `CHILD_TABLE_COLUMNS`.
//! - `frappe/database/schema.py` (11-14, 179): `CONFIGURABLE_DECIMAL_TYPES`, `DEFAULT_DECIMAL_LENGTH`,
//!   `DEFAULT_DECIMAL_PRECISION`, `MAX_DECIMAL_LENGTH`, `NOT_NULL_TYPES`.
//! - `frappe/utils/defaults.py:get_not_null_defaults`.

/// `Database.VARCHAR_LEN`.
pub const VARCHAR_LEN: i64 = 140;
/// `Database.MAX_COLUMN_LENGTH`.
pub const MAX_COLUMN_LENGTH: usize = 64;
/// `Database.OPTIONAL_COLUMNS`.
pub const OPTIONAL_COLUMNS: [&str; 4] = ["_user_tags", "_comments", "_assign", "_liked_by"];
/// `Database.DEFAULT_SHORTCUTS`.
pub const DEFAULT_SHORTCUTS: [&str; 7] = [
    "_Login",
    "__user",
    "_Full Name",
    "Today",
    "__today",
    "now",
    "Now",
];
/// `Database.STANDARD_VARCHAR_COLUMNS`.
pub const STANDARD_VARCHAR_COLUMNS: [&str; 3] = ["name", "owner", "modified_by"];
/// `Database.DEFAULT_COLUMNS`.
pub const DEFAULT_COLUMNS: [&str; 7] = [
    "name",
    "creation",
    "modified",
    "modified_by",
    "owner",
    "docstatus",
    "idx",
];
/// `Database.CHILD_TABLE_COLUMNS`.
pub const CHILD_TABLE_COLUMNS: [&str; 3] = ["parent", "parenttype", "parentfield"];
/// `schema.py:CONFIGURABLE_DECIMAL_TYPES` (not Duration and Rating).
pub const CONFIGURABLE_DECIMAL_TYPES: [&str; 3] = ["Currency", "Float", "Percent"];
/// `schema.py:DEFAULT_DECIMAL_LENGTH`.
pub const DEFAULT_DECIMAL_LENGTH: i64 = 21;
/// `schema.py:DEFAULT_DECIMAL_PRECISION`.
pub const DEFAULT_DECIMAL_PRECISION: i64 = 9;
/// `schema.py:MAX_DECIMAL_LENGTH` (used by `validate_decimal_length`, S13).
pub const MAX_DECIMAL_LENGTH: i64 = 65;
/// `schema.py:NOT_NULL_TYPES`.
pub const NOT_NULL_TYPES: [&str; 5] = ["Check", "Int", "Currency", "Float", "Percent"];
/// `MariaDBDatabase.MAX_ROW_SIZE_LIMIT` (byte).
pub const MAX_ROW_SIZE_LIMIT: i64 = 65_535;

/// MariaDB `frappe.db.type_map`: fieldtype -> (base type, size; `""` = no size). Other fieldtypes (breaks,
/// Table, Button, HTML, Image, Fold, Heading, unknown) have no column.
pub const TYPE_MAP: [(&str, (&str, &str)); 34] = [
    ("Currency", ("decimal", "21,9")),
    ("Int", ("int", "11")),
    ("Long Int", ("bigint", "20")),
    ("Float", ("decimal", "21,9")),
    ("Percent", ("decimal", "21,9")),
    ("Check", ("tinyint", "4")),
    ("Small Text", ("text", "")),
    ("Long Text", ("longtext", "")),
    ("Code", ("longtext", "")),
    ("Text Editor", ("longtext", "")),
    ("Markdown Editor", ("longtext", "")),
    ("HTML Editor", ("longtext", "")),
    ("Date", ("date", "")),
    ("Datetime", ("datetime", "6")),
    ("Time", ("time", "6")),
    ("Text", ("text", "")),
    ("Data", ("varchar", "140")),
    ("Link", ("varchar", "140")),
    ("Dynamic Link", ("varchar", "140")),
    ("Password", ("text", "")),
    ("Select", ("varchar", "140")),
    ("Rating", ("decimal", "3,2")),
    ("Read Only", ("varchar", "140")),
    ("Attach", ("text", "")),
    ("Attach Image", ("text", "")),
    ("Signature", ("longtext", "")),
    ("Color", ("varchar", "140")),
    ("Barcode", ("longtext", "")),
    ("Geolocation", ("longtext", "")),
    ("Duration", ("decimal", "21,9")),
    ("Icon", ("varchar", "140")),
    ("Phone", ("varchar", "140")),
    ("Autocomplete", ("varchar", "140")),
    ("JSON", ("json", "")),
];

/// `frappe.db.type_map.get(fieldtype)`: (base type, size) or None.
pub fn type_of(fieldtype: &str) -> Option<(&'static str, &'static str)> {
    TYPE_MAP
        .iter()
        .find(|(ft, _)| *ft == fieldtype)
        .map(|(_, t)| *t)
}

/// The `type_map` base type (first tuple element), if any.
pub fn base_type(fieldtype: &str) -> Option<&'static str> {
    type_of(fieldtype).map(|(t, _)| t)
}

/// `fieldtype in NOT_NULL_TYPES`.
pub fn is_not_null_type(fieldtype: &str) -> bool {
    NOT_NULL_TYPES.contains(&fieldtype)
}

/// `fieldtype in CONFIGURABLE_DECIMAL_TYPES`.
pub fn is_configurable_decimal(fieldtype: &str) -> bool {
    CONFIGURABLE_DECIMAL_TYPES.contains(&fieldtype)
}

/// Result of `utils/defaults.py:get_not_null_defaults(column_type)`: `""` (type `str`), `0` (`int`/`float`), or `None`
/// (`list`: Table, Table MultiSelect).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotNullDefault {
    EmptyStr,
    Zero,
    None,
}

/// `get_not_null_defaults(column_type)`: a map of `column_type.replace(" ", "")`, an unknown type counts as `str`.
pub fn get_not_null_defaults(column_type: &str) -> NotNullDefault {
    let key: String = column_type.chars().filter(|c| *c != ' ').collect();
    match key.as_str() {
        "Check" | "Currency" | "Duration" | "Float" | "Int" | "Percent" | "Rating" => {
            NotNullDefault::Zero
        }
        "Table" | "TableMultiSelect" => NotNullDefault::None,
        _ => NotNullDefault::EmptyStr,
    }
}
