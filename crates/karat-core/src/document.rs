//! Dokumen dinamis (D6): map fieldname ke [`Value`], plus child table per fieldname bertipe Table.

use crate::value::Value;
use indexmap::IndexMap;

/// Kolom standar setiap tabel `tab<DocType>` (`frappe.model.default_fields`), urut seperti upstream.
pub const DEFAULT_FIELDS: &[&str] = &[
    "doctype",
    "name",
    "owner",
    "creation",
    "modified",
    "modified_by",
    "docstatus",
    "idx",
];

/// Kolom tambahan child table (`frappe.model.child_table_fields`).
pub const CHILD_TABLE_FIELDS: &[&str] = &["parent", "parentfield", "parenttype"];

#[derive(Debug, Clone, Default, PartialEq)]
pub struct DocFlags {
    pub ignore_permissions: bool,
    pub ignore_validate: bool,
    pub ignore_mandatory: bool,
    pub ignore_links: bool,
    pub is_new: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Document {
    pub doctype: String,
    /// Termasuk `name`, `owner`, `docstatus`, `idx`, dst.
    pub fields: IndexMap<String, Value>,
    /// Key = fieldname bertipe Table.
    pub children: IndexMap<String, Vec<Document>>,
    pub flags: DocFlags,
}

impl Document {
    pub fn new(doctype: impl Into<String>) -> Self {
        Self {
            doctype: doctype.into(),
            ..Self::default()
        }
    }

    pub fn get(&self, field: &str) -> Option<&Value> {
        self.fields.get(field)
    }

    pub fn set(&mut self, field: impl Into<String>, value: impl Into<Value>) {
        self.fields.insert(field.into(), value.into());
    }

    pub fn name(&self) -> Option<&str> {
        self.fields.get("name").and_then(Value::as_str)
    }

    pub fn docstatus(&self) -> i64 {
        self.fields
            .get("docstatus")
            .and_then(Value::as_i64)
            .unwrap_or(0)
    }
}
