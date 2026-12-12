//! `_()` (`utils/translations.py:_`) atas nilai data pencarian Link (FR-DESK-5, S8 W1): label/description
//! `build_for_autosuggest`, teks pembanding `filter_translated`, kunci `relevance_sorter`, dan `txt`
//! `validate_link_and_fetch` untuk DocType `translated_doctype`.
//!
//! Kamus `translate.py:get_all_translations(lang)` untuk `en`: katalog app (`get_translations_from_apps`; `en` tidak
//! punya `.mo`), lalu di dalam satu `with suppress(Exception)`: `get_user_translations("en")` (Translation bahasa
//! `en`) dan `geo/country_info.py:get_translated_countries()` (nama wilayah CLDR `en` Babel yang berbeda dari kunci
//! `country_info.json`). Bahasa selain `en` butuh katalog `.mo` app: D-4 STUB S-DESK-07 (terjemahan M7).

use super::pyfn::Cell;
use karat_core::{Ctx, FrappeResult, Value};
use karat_db::query::ExecuteArgs;
use karat_meta::query_env::CtxEnv;
use serde_json::json;
use std::collections::HashMap;

/// `get_translated_countries()` untuk `frappe.local.lang = "en"`: `Locale.parse("en").territories[code.upper()]`
/// (Babel 2.18.0 oracle) per negara `frappe/geo/country_info.json` yang namanya berbeda (43 pasang). Sama dengan
/// kunci `__messages` rekaman boot `data/boot-administrator.json` (uji `negara_sama_dengan_rekaman_boot`).
pub const COUNTRIES_EN: &[(&str, &str)] = &[
    ("Antigua and Barbuda", "Antigua & Barbuda"),
    ("Bolivia, Plurinational State of", "Bolivia"),
    ("Bonaire, Sint Eustatius and Saba", "Caribbean Netherlands"),
    ("Bosnia and Herzegovina", "Bosnia & Herzegovina"),
    ("Brunei Darussalam", "Brunei"),
    ("Congo", "Congo - Brazzaville"),
    ("Congo, The Democratic Republic of the", "Congo - Kinshasa"),
    ("Czech Republic", "Czechia"),
    ("Falkland Islands (Malvinas)", "Falkland Islands"),
    (
        "Heard Island and McDonald Islands",
        "Heard & McDonald Islands",
    ),
    ("Holy See (Vatican City State)", "Vatican City"),
    ("Hong Kong", "Hong Kong SAR China"),
    ("Ivory Coast", "Côte d’Ivoire"),
    ("Korea, Democratic Peoples Republic of", "North Korea"),
    ("Korea, Republic of", "South Korea"),
    ("Lao Peoples Democratic Republic", "Laos"),
    ("Macao", "Macao SAR China"),
    ("Macedonia", "North Macedonia"),
    ("Micronesia, Federated States of", "Micronesia"),
    ("Moldova, Republic of", "Moldova"),
    ("Myanmar", "Myanmar (Burma)"),
    ("Palestinian Territory, Occupied", "Palestinian Territories"),
    ("Pitcairn", "Pitcairn Islands"),
    ("Russian Federation", "Russia"),
    ("Saint Barthélemy", "St. Barthélemy"),
    ("Saint Helena, Ascension and Tristan da Cunha", "St. Helena"),
    ("Saint Kitts and Nevis", "St. Kitts & Nevis"),
    ("Saint Lucia", "St. Lucia"),
    ("Saint Martin (French part)", "St. Martin"),
    ("Saint Pierre and Miquelon", "St. Pierre & Miquelon"),
    (
        "Saint Vincent and the Grenadines",
        "St. Vincent & Grenadines",
    ),
    ("Sao Tome and Principe", "São Tomé & Príncipe"),
    ("Sint Maarten (Dutch part)", "Sint Maarten"),
    (
        "South Georgia and the South Sandwich Islands",
        "South Georgia & South Sandwich Islands",
    ),
    ("Svalbard and Jan Mayen", "Svalbard & Jan Mayen"),
    ("Swaziland", "Eswatini"),
    ("Trinidad and Tobago", "Trinidad & Tobago"),
    ("Turks and Caicos Islands", "Turks & Caicos Islands"),
    (
        "United States Minor Outlying Islands",
        "U.S. Outlying Islands",
    ),
    ("Venezuela, Bolivarian Republic of", "Venezuela"),
    ("Virgin Islands, British", "British Virgin Islands"),
    ("Virgin Islands, U.S.", "U.S. Virgin Islands"),
    ("Wallis and Futuna", "Wallis & Futuna"),
];

/// Kamus `_()` bahasa `en`.
#[derive(Debug, Clone, Default)]
pub struct Translator {
    map: HashMap<String, String>,
}

impl Translator {
    /// Tanpa terjemahan (uji, atau jalur yang tidak memanggil `_()`).
    pub fn identity() -> Self {
        Self::default()
    }

    /// `get_all_translations(frappe.local.lang)`. `what` menamai jalur untuk pesan D-4.
    pub async fn load(ctx: &mut Ctx, what: &str) -> FrappeResult<Self> {
        if ctx.lang != "en" {
            // STUB S-DESK-07: `_()` atas nilai baris pencarian Link dan judul progress `cancel_all_linked_docs` untuk
            // bahasa selain `en` (katalog `.mo` app).
            return Err(ctx.not_implemented(format!("{what}: _() bahasa {}", ctx.lang)));
        }
        let mut map = HashMap::new();
        // `with suppress(Exception)`: kegagalan terjemahan user ikut membuang nama negara.
        if let Some(user) = user_translations(ctx, "en").await? {
            map.extend(user);
            map.extend(
                COUNTRIES_EN
                    .iter()
                    .map(|(k, v)| ((*k).to_owned(), (*v).to_owned())),
            );
        }
        Ok(Translator { map })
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

    /// `_(msg)` untuk teks: kunci `msg.strip()`, hasil hanya bila truthy.
    pub fn tr(&self, msg: &str) -> String {
        match self.map.get(karat_core::pystr::py_strip(msg)) {
            Some(t) if !t.is_empty() => t.clone(),
            _ => msg.to_owned(),
        }
    }

    /// `_(value)` untuk nilai sel: `frappe.as_unicode(value).strip()` sebagai kunci (None -> `""`); tanpa terjemahan
    /// nilai asli dikembalikan apa adanya (bukan teks).
    pub fn tr_cell(&self, cell: &Cell) -> Cell {
        let key = cell.cstr();
        match self.map.get(karat_core::pystr::py_strip(&key)) {
            Some(t) if !t.is_empty() => Cell::plain(Value::from(t.as_str())),
            _ => cell.clone(),
        }
    }
}

/// `translate.py:get_user_translations(lang)`: `frappe.get_all("Translation", fields=["source_text",
/// "translated_text", "context"], filters={"language": lang})`, kunci `source_text` (`+ ":" + context` bila
/// terisi), baris berikutnya menimpa. `None` = `TypeError` (`source_text` None dengan `context`) yang ditelan
/// `suppress(Exception)` pemanggil.
async fn user_translations(
    ctx: &mut Ctx,
    lang: &str,
) -> FrappeResult<Option<HashMap<String, String>>> {
    let args = ExecuteArgs::new()
        .set(
            "fields",
            json!(["source_text", "translated_text", "context"]),
        )
        .set("filters", json!({ "language": lang }));
    let rows = karat_db::query::run_list(&mut CtxEnv::new(ctx), "Translation", args).await?;
    let text = |r: &karat_db::Row, k: &str| match r.get(k) {
        None | Some(Value::Null) => None,
        Some(v) => Some(Cell::plain(v.clone()).cstr()),
    };
    let mut out = HashMap::new();
    for r in &rows {
        let context = text(r, "context").filter(|c| !c.is_empty());
        let Some(source) = text(r, "source_text") else {
            if context.is_some() {
                return Ok(None);
            }
            // Kunci None tidak pernah cocok dengan kunci teks.
            continue;
        };
        let key = match context {
            Some(c) => format!("{source}:{c}"),
            None => source,
        };
        match text(r, "translated_text") {
            Some(t) => out.insert(key, t),
            None => out.remove(&key),
        };
    }
    Ok(Some(out))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value as Json;

    #[test]
    fn negara_sama_dengan_rekaman_boot() {
        let boot =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("data/boot-administrator.json");
        let Ok(text) = std::fs::read_to_string(boot) else {
            return;
        };
        let boot: Json = serde_json::from_str(&text).expect("boot json");
        let recorded = boot["keys"]["__messages"].as_object().expect("__messages");
        assert_eq!(recorded.len(), COUNTRIES_EN.len());
        for (k, v) in COUNTRIES_EN {
            assert_eq!(recorded.get(*k).and_then(Json::as_str), Some(*v), "{k}");
        }
    }

    #[test]
    fn underscore_strip_dan_falsy() {
        let t = Translator::from_pairs(&[
            ("Virgin Islands, British", "British Virgin Islands"),
            ("Kosong", ""),
        ]);
        assert_eq!(t.tr(" Virgin Islands, British "), "British Virgin Islands");
        assert_eq!(t.tr("Kosong"), "Kosong");
        assert_eq!(t.tr("Lain"), "Lain");
        let none = Cell::plain(Value::Null);
        assert_eq!(t.tr_cell(&none), none);
        let n = Cell::plain(Value::Int(5));
        assert_eq!(t.tr_cell(&n), n);
    }
}
