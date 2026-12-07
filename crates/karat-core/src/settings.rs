//! Nilai Single DocType (`tabSingles`) yang dibaca di jalur request, mis. System Settings
//! (`frappe.get_system_settings`) dan OAuth Settings (`get_cached_value`). Dimuat dan di-cache per site oleh
//! `karat-db::singles`.

use indexmap::IndexMap;

/// Isi mentah satu Single DocType: `field -> value` (kolom `value` bertipe text, bisa NULL).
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

    /// Nilai teks; None bila tidak ada atau NULL.
    pub fn get_str(&self, field: &str) -> Option<&str> {
        self.values.get(field).and_then(Option::as_deref)
    }

    /// `cint(value)`: 0 bila kosong atau bukan angka.
    pub fn get_int(&self, field: &str) -> i64 {
        self.get_str(field).map_or(0, crate::pystr::cint_str)
    }

    /// Nilai Check/Int sebagai bool.
    pub fn truthy(&self, field: &str) -> bool {
        self.get_int(field) != 0
    }

    /// `get_system_timezone()`: `time_zone` atau `"Asia/Kolkata"`.
    pub fn time_zone(&self) -> &str {
        self.get_str("time_zone")
            .filter(|s| !s.is_empty())
            .unwrap_or(crate::clock::DEFAULT_TIME_ZONE)
    }
}
