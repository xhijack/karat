//! Values of a Single DocType (`tabSingles`) that are read on the request path, e.g. System Settings
//! (`frappe.get_system_settings`) and OAuth Settings (`get_cached_value`). Loaded and cached per site by
//! `karat-db::singles`.

use indexmap::IndexMap;

/// Raw content of one Single DocType: `field -> value` (the `value` column has type text and can be NULL).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SingleDoc {
    pub doctype: String,
    pub values: IndexMap<String, Option<String>>,
}

impl SingleDoc {
    pub fn new(doctype: impl Into<String>) -> Self {
        Self {
            doctype: doctype.into(),
            values: IndexMap::new(),
        }
    }

    /// The text value; None if missing or NULL.
    pub fn get_str(&self, field: &str) -> Option<&str> {
        self.values.get(field).and_then(Option::as_deref)
    }

    /// `cint(value)`: 0 if empty or not a number.
    pub fn get_int(&self, field: &str) -> i64 {
        self.get_str(field).map_or(0, crate::pystr::cint_str)
    }

    /// A Check/Int value as bool.
    pub fn truthy(&self, field: &str) -> bool {
        self.get_int(field) != 0
    }

    /// `get_system_timezone()`: `time_zone` or `"Asia/Kolkata"`.
    pub fn time_zone(&self) -> &str {
        self.get_str("time_zone")
            .filter(|s| !s.is_empty())
            .unwrap_or(crate::clock::DEFAULT_TIME_ZONE)
    }
}
