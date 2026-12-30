//! The `frappe.model` constants and their relatives in one place (FR-META-2, docs/m2/meta.md 1.1, 5.1 item 1).
//!
//! Upstream sources (tag in UPSTREAM.md):
//!
//! - `model/__init__.py`: `data_fieldtypes`, `float_like_fields`, `datetime_fields`, `attachment_fieldtypes`,
//!   `no_value_fields`, `display_fieldtypes`, `numeric_fieldtypes`, `data_field_options`, `default_fields`,
//!   `child_table_fields`, `optional_fields`, `table_fields`, `core_doctypes_list`, `log_types`, `std_fields`.
//! - `model/meta.py`: `DEFAULT_FIELD_LABELS`, `Meta.default_fields`, `Meta.special_doctypes`, `get_default_df`.
//! - `model/document.py`: `DOCTYPE_TABLE_FIELDS`, `DOCTYPES_FOR_DOCTYPE`, `RESERVED_KEYWORDS`.
//! - `database/query.py`: `CORE_DOCTYPES` ([`QUERY_CORE_DOCTYPES`], a **different** list from `core_doctypes_list`).
//!
//! Content and order are tested against the oracle's output (`tests/model_oracle.rs`, fixture
//! `tests/data/model_constants.oracle.json`, generator `gen_model_constants.py`). Python sets (`set`,
//! `frozenset`) are written in source order; users must not depend on their order.
//!
//! An unknown fieldtype (e.g. from another app) is in none of the lists: not data, not no-value.
//! Loading a meta must not fail because of it (docs/m2/meta.md 2.1).

/// `frappe.model.data_fieldtypes`: fieldtypes that have a DB column.
pub const DATA_FIELDTYPES: [&str; 34] = [
    "Currency",
    "Int",
    "Long Int",
    "Float",
    "Percent",
    "Check",
    "Small Text",
    "Long Text",
    "Code",
    "Text Editor",
    "Markdown Editor",
    "HTML Editor",
    "Date",
    "Datetime",
    "Time",
    "Text",
    "Data",
    "Link",
    "Dynamic Link",
    "Password",
    "Select",
    "Rating",
    "Read Only",
    "Attach",
    "Attach Image",
    "Signature",
    "Color",
    "Barcode",
    "Geolocation",
    "Duration",
    "Icon",
    "Phone",
    "Autocomplete",
    "JSON",
];

/// `frappe.model.float_like_fields` (set).
pub const FLOAT_LIKE_FIELDS: [&str; 3] = ["Float", "Currency", "Percent"];

/// `frappe.model.datetime_fields` (set).
pub const DATETIME_FIELDS: [&str; 3] = ["Datetime", "Date", "Time"];

/// `frappe.model.attachment_fieldtypes`.
pub const ATTACHMENT_FIELDTYPES: [&str; 2] = ["Attach", "Attach Image"];

/// `frappe.model.no_value_fields` / `NO_VALUE_FIELDS`.
pub const NO_VALUE_FIELDS: [&str; 12] = [
    "Section Break",
    "Column Break",
    "Tab Break",
    "Attachment Gallery",
    "HTML",
    "Table",
    "Table MultiSelect",
    "Button",
    "Image",
    "Fold",
    "Heading",
    "Vue Component",
];

/// `frappe.model.display_fieldtypes`: `no_value_fields` without the two Table types.
pub const DISPLAY_FIELDTYPES: [&str; 10] = [
    "Section Break",
    "Column Break",
    "Tab Break",
    "Attachment Gallery",
    "HTML",
    "Button",
    "Image",
    "Fold",
    "Heading",
    "Vue Component",
];

/// `frappe.model.numeric_fieldtypes`.
pub const NUMERIC_FIELDTYPES: [&str; 6] =
    ["Currency", "Int", "Long Int", "Float", "Percent", "Check"];

/// `frappe.model.data_field_options`: options of a Data field.
pub const DATA_FIELD_OPTIONS: [&str; 6] = ["Email", "Name", "Phone", "URL", "Barcode", "IBAN"];

/// `frappe.model.default_fields` / `DEFAULT_FIELDS` (including `doctype`).
pub const DEFAULT_FIELDS: [&str; 8] = [
    "doctype",
    "name",
    "owner",
    "creation",
    "modified",
    "modified_by",
    "docstatus",
    "idx",
];

/// `Meta.default_fields` = `default_fields[1:]` (without `doctype`).
pub const META_DEFAULT_FIELDS: [&str; 7] = [
    "name",
    "owner",
    "creation",
    "modified",
    "modified_by",
    "docstatus",
    "idx",
];

/// `frappe.model.child_table_fields`.
pub const CHILD_TABLE_FIELDS: [&str; 3] = ["parent", "parentfield", "parenttype"];

/// `frappe.model.optional_fields` / `OPTIONAL_FIELDS`.
pub const OPTIONAL_FIELDS: [&str; 4] = ["_user_tags", "_assign", "_liked_by", "_seen"];

/// `frappe.model.table_fields`.
pub const TABLE_FIELDS: [&str; 2] = ["Table", "Table MultiSelect"];

/// `frappe.model.core_doctypes_list` / `CORE_DOCTYPES` (used by `get_permitted_fields`, `PERMITTED_CORE_DOCTYPES`
/// in `database/query.py`). Do not mix up with [`QUERY_CORE_DOCTYPES`].
pub const CORE_DOCTYPES: [&str; 18] = [
    "DefaultValue",
    "DocType",
    "DocField",
    "DocPerm",
    "DocType Action",
    "DocType Link",
    "User",
    "Role",
    "Has Role",
    "Page",
    "Module Def",
    "Print Format",
    "Report",
    "Customize Form",
    "Customize Form Field",
    "Property Setter",
    "Custom Field",
    "Client Script",
];

/// `frappe.model.log_types`.
pub const LOG_TYPES: [&str; 14] = [
    "Version",
    "Error Log",
    "Scheduled Job Log",
    "Event Sync Log",
    "Event Update Log",
    "Access Log",
    "View Log",
    "Activity Log",
    "Energy Point Log",
    "Notification Log",
    "Email Queue",
    "DocShare",
    "Document Follow",
    "Console Log",
];

/// One entry of `frappe.model.std_fields` (standard field with a label for the UI).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StdField {
    pub fieldname: &'static str,
    pub fieldtype: &'static str,
    pub label: &'static str,
    pub options: Option<&'static str>,
}

const fn std_field(
    fieldname: &'static str,
    fieldtype: &'static str,
    label: &'static str,
    options: Option<&'static str>,
) -> StdField {
    StdField {
        fieldname,
        fieldtype,
        label,
        options,
    }
}

/// `frappe.model.std_fields`.
pub const STD_FIELDS: [StdField; 10] = [
    std_field("name", "Link", "ID", None),
    std_field("owner", "Link", "Created By", Some("User")),
    std_field("idx", "Int", "Index", None),
    std_field("creation", "Datetime", "Created On", None),
    std_field("modified", "Datetime", "Last Updated On", None),
    std_field("modified_by", "Link", "Last Updated By", Some("User")),
    std_field("_user_tags", "Data", "Tags", None),
    std_field("_liked_by", "Data", "Liked By", None),
    std_field("_assign", "Text", "Assigned To", None),
    std_field("docstatus", "Int", "Document Status", None),
];

/// `model/meta.py:DEFAULT_FIELD_LABELS` (`_lt` texts without translation; translations are M7, S-WWW-03).
pub const DEFAULT_FIELD_LABELS: [(&str, &str); 10] = [
    ("name", "ID"),
    ("creation", "Created On"),
    ("docstatus", "Document Status"),
    ("idx", "Index"),
    ("modified", "Last Updated On"),
    ("modified_by", "Last Updated By"),
    ("owner", "Created By"),
    ("_user_tags", "Tags"),
    ("_liked_by", "Liked By"),
    ("_assign", "Assigned To"),
];

/// `model/document.py:DOCTYPE_TABLE_FIELDS`: the child tables of DocType (fieldname, child doctype), in upstream order.
pub const DOCTYPE_TABLE_FIELDS: [(&str, &str); 5] = [
    ("fields", "DocField"),
    ("permissions", "DocPerm"),
    ("actions", "DocType Action"),
    ("links", "DocType Link"),
    ("states", "DocType State"),
];

/// `Meta.special_doctypes` (set): processed minimally (no property setters, sort, Custom DocPerm,
/// `is_large_table`); `get_valid_columns` from the table columns.
pub const SPECIAL_DOCTYPES: [&str; 7] = [
    "DocField",
    "DocPerm",
    "DocType",
    "Module Def",
    "DocType Action",
    "DocType Link",
    "DocType State",
];

/// `model/document.py:DOCTYPES_FOR_DOCTYPE` (set): DocType and its five children.
pub const DOCTYPES_FOR_DOCTYPE: [&str; 6] = [
    "DocType",
    "DocField",
    "DocPerm",
    "DocType Action",
    "DocType Link",
    "DocType State",
];

/// `database/query.py:CORE_DOCTYPES` (set; `DOCTYPES_FOR_DOCTYPE` + an extra list): the default order is always
/// `creation DESC`, the meta is not read for date conversion, the result is not masked. Different from
/// [`CORE_DOCTYPES`] (`frappe.model`).
pub const QUERY_CORE_DOCTYPES: [&str; 14] = [
    "DocType",
    "DocField",
    "DocPerm",
    "DocType Action",
    "DocType Link",
    "DocType State",
    "Custom Field",
    "Property Setter",
    "Module Def",
    "__Auth",
    "__global_search",
    "Singles",
    "Sessions",
    "Series",
];

/// `model/document.py:RESERVED_KEYWORDS` (set): six fixed names + the `CACHED_PROPERTIES` of class `Document`
/// (`meta`, `permitted_fieldnames`, `_weakref`, `_table_fieldnames`, `_non_computed_table_fieldnames`).
/// `Document.set`/`init_from_dict` ignores these keys.
pub const RESERVED_KEYWORDS: [&str; 11] = [
    "doctype",
    "flags",
    "_parent_doc",
    "_doc_before_save",
    "_action",
    "dont_update_if_missing",
    "meta",
    "permitted_fieldnames",
    "_weakref",
    "_table_fieldnames",
    "_non_computed_table_fieldnames",
];

pub fn is_table_fieldtype(fieldtype: &str) -> bool {
    TABLE_FIELDS.contains(&fieldtype)
}

pub fn is_data_fieldtype(fieldtype: &str) -> bool {
    DATA_FIELDTYPES.contains(&fieldtype)
}

pub fn is_no_value_fieldtype(fieldtype: &str) -> bool {
    NO_VALUE_FIELDS.contains(&fieldtype)
}

pub fn is_display_fieldtype(fieldtype: &str) -> bool {
    DISPLAY_FIELDTYPES.contains(&fieldtype)
}

pub fn is_numeric_fieldtype(fieldtype: &str) -> bool {
    NUMERIC_FIELDTYPES.contains(&fieldtype)
}

pub fn is_float_like(fieldtype: &str) -> bool {
    FLOAT_LIKE_FIELDS.contains(&fieldtype)
}

pub fn is_datetime_fieldtype(fieldtype: &str) -> bool {
    DATETIME_FIELDS.contains(&fieldtype)
}

pub fn is_attachment_fieldtype(fieldtype: &str) -> bool {
    ATTACHMENT_FIELDTYPES.contains(&fieldtype)
}

/// `doctype in frappe.model.CORE_DOCTYPES`.
pub fn is_core_doctype(doctype: &str) -> bool {
    CORE_DOCTYPES.contains(&doctype)
}

/// `doctype in database.query.CORE_DOCTYPES`.
pub fn is_query_core_doctype(doctype: &str) -> bool {
    QUERY_CORE_DOCTYPES.contains(&doctype)
}

/// `key in RESERVED_KEYWORDS`.
pub fn is_reserved_keyword(key: &str) -> bool {
    RESERVED_KEYWORDS.contains(&key)
}

/// `str(DEFAULT_FIELD_LABELS[fieldname])` if it exists.
pub fn default_field_label(fieldname: &str) -> Option<&'static str> {
    DEFAULT_FIELD_LABELS
        .iter()
        .find(|(f, _)| *f == fieldname)
        .map(|(_, l)| *l)
}

/// Result of `model/meta.py:get_default_df(fieldname)`: `frappe._dict(fieldname, fieldtype[, options])`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DefaultDf {
    pub fieldname: String,
    pub fieldtype: &'static str,
    pub options: Option<&'static str>,
}

/// `model/meta.py:get_default_df`: only for `default_fields + child_table_fields` (including `doctype`);
/// `creation`/`modified` Datetime, `idx`/`docstatus` Int, `owner`/`modified_by` Link User, the rest Data. Other fields
/// (including `_user_tags`) give None.
pub fn get_default_df(fieldname: &str) -> Option<DefaultDf> {
    if !(DEFAULT_FIELDS.contains(&fieldname) || CHILD_TABLE_FIELDS.contains(&fieldname)) {
        return None;
    }
    let (fieldtype, options) = match fieldname {
        "creation" | "modified" => ("Datetime", None),
        "idx" | "docstatus" => ("Int", None),
        "owner" | "modified_by" => ("Link", Some("User")),
        _ => ("Data", None),
    };
    Some(DefaultDf {
        fieldname: fieldname.to_owned(),
        fieldtype,
        options,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_is_no_value_without_table() {
        let expect: Vec<&str> = NO_VALUE_FIELDS
            .iter()
            .copied()
            .filter(|f| !is_table_fieldtype(f))
            .collect();
        assert_eq!(expect, DISPLAY_FIELDTYPES);
        assert_eq!(&DEFAULT_FIELDS[1..], META_DEFAULT_FIELDS);
    }

    #[test]
    fn default_df_like_upstream() {
        assert_eq!(get_default_df("_user_tags"), None);
        assert_eq!(get_default_df("title"), None);
        let owner = get_default_df("owner");
        assert_eq!(owner.as_ref().map(|d| d.fieldtype), Some("Link"));
        assert_eq!(owner.and_then(|d| d.options), Some("User"));
        assert_eq!(
            get_default_df("parenttype").map(|d| d.fieldtype),
            Some("Data")
        );
        assert_eq!(get_default_df("doctype").map(|d| d.fieldtype), Some("Data"));
        assert_eq!(get_default_df("idx").map(|d| d.fieldtype), Some("Int"));
        assert_eq!(
            get_default_df("modified").map(|d| d.fieldtype),
            Some("Datetime")
        );
    }

    #[test]
    fn label_default() {
        assert_eq!(default_field_label("name"), Some("ID"));
        assert_eq!(default_field_label("_seen"), None);
        assert!(is_reserved_keyword("_weakref"));
        assert!(!is_reserved_keyword("name"));
        assert!(is_query_core_doctype("Series"));
        assert!(!is_core_doctype("Series"));
    }
}
