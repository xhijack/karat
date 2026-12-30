//! `_()` (`utils/translations.py:_`) on data values of Link search (FR-DESK-5, S8 W1): label/description of
//! `build_for_autosuggest`, the comparison text of `filter_translated`, the key of `relevance_sorter`, and `txt` of
//! `validate_link_and_fetch` for `translated_doctype` DocTypes.
//!
//! The dictionary is [`dictionary`] (`karat_doc::translate`), so text without a Translation stays English
//! (K-M6-116).

use super::pyfn::Cell;
use karat_core::{Ctx, FrappeResult, Value};
pub use karat_doc::translate::{COUNTRIES_EN, dictionary};
use serde_json::Value as Json;
use std::collections::HashMap;

/// The `_()` dictionary of one language.
#[derive(Debug, Clone, Default)]
pub struct Translator {
    map: HashMap<String, String>,
}

karat_core::wire_struct!(Translator { map });

impl Translator {
    /// No translations (tests, or paths that do not call `_()`).
    pub fn identity() -> Self {
        Self::default()
    }

    /// `get_all_translations(frappe.local.lang)` ([`dictionary`]). `what` names the path in the log.
    pub async fn load(ctx: &mut Ctx, what: &str) -> FrappeResult<Self> {
        let lang = ctx.lang.clone();
        if lang != "en" {
            tracing::debug!(%lang, what, "the app translation catalogs are not read yet (S-DESK-07)");
        }
        let map = dictionary(ctx, &lang)
            .await?
            .into_iter()
            .filter_map(|(k, v)| match v {
                Json::String(v) => Some((k, v)),
                _ => None,
            })
            .collect();
        Ok(Translator { map })
    }

    /// The contents of the dictionary, for templates that look up by themselves.
    pub fn into_map(self) -> HashMap<String, String> {
        self.map
    }

    #[cfg(test)]
    pub fn from_pairs(pairs: &[(&str, &str)]) -> Self {
        Translator {
            map: pairs
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect(),
        }
    }

    /// `_(msg)` for text: key `msg.strip()`, a result only if truthy.
    pub fn tr(&self, msg: &str) -> String {
        match self.map.get(karat_core::pystr::py_strip(msg)) {
            Some(t) if !t.is_empty() => t.clone(),
            _ => msg.to_owned(),
        }
    }

    /// `_(msg, context=context)`: key `msg.strip():context` first, then `msg.strip()`.
    pub fn tr_context(&self, msg: &str, context: &str) -> String {
        if !context.is_empty() {
            let key = format!("{}:{context}", karat_core::pystr::py_strip(msg));
            if let Some(t) = self.map.get(&key).filter(|t| !t.is_empty()) {
                return t.clone();
            }
        }
        self.tr(msg)
    }

    /// `_(value)` for a cell value: `frappe.as_unicode(value).strip()` as the key (None -> `""`); without a translation
    /// the original value is returned as it is (not text).
    pub fn tr_cell(&self, cell: &Cell) -> Cell {
        let key = cell.cstr();
        match self.map.get(karat_core::pystr::py_strip(&key)) {
            Some(t) if !t.is_empty() => Cell::plain(Value::from(t.as_str())),
            _ => cell.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn countries_match_boot_recording() {
        let boot: Json =
            serde_json::from_str(include_str!("../../data/boot-administrator.json")).unwrap();
        let recorded = boot["keys"]["__messages"].as_object().expect("__messages");
        // The order is the same too: `__messages` is written in dict insertion order.
        let recorded: Vec<(&str, &str)> = recorded
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str().unwrap()))
            .collect();
        assert_eq!(recorded, COUNTRIES_EN);
    }

    #[test]
    fn underscore_strip_and_falsy() {
        let t = Translator::from_pairs(&[
            ("Virgin Islands, British", "British Virgin Islands"),
            ("Kosong", ""),
        ]);
        assert_eq!(t.tr(" Virgin Islands, British "), "British Virgin Islands");
        assert_eq!(t.tr("Kosong"), "Kosong");
        assert_eq!(t.tr("Lain"), "Lain");
        let c = Translator::from_pairs(&[("ID:Kolom", "Nomor"), ("ID", "Kode"), ("Sr:Kolom", "")]);
        assert_eq!(c.tr_context(" ID ", "Kolom"), "Nomor");
        assert_eq!(c.tr_context("ID", "Lain"), "Kode");
        assert_eq!(c.tr_context("ID", ""), "Kode");
        assert_eq!(c.tr_context("Sr", "Kolom"), "Sr");
        let none = Cell::plain(Value::Null);
        assert_eq!(t.tr_cell(&none), none);
        let n = Cell::plain(Value::Int(5));
        assert_eq!(t.tr_cell(&n), n);
    }
}
