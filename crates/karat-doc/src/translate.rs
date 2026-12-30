//! The `_()` dictionary (`frappe/translate.py`): [`dictionary`] = `get_all_translations(lang)`, i.e. the Translations
//! created on the site for the parent language (`pt` for `pt-BR`), then the language itself, then for `en` the country
//! names of `geo/country_info.py:get_translated_countries()` (the Babel CLDR `en` territory names that differ from the
//! keys of `country_info.json`).
//!
//! STUB S-DESK-07 (M7, `SPEC.md:80`): the app catalogues (`translations/<lang>.csv`, `.mo`) and country names in
//! languages other than `en` are not read, so text without a Translation stays English (K-M6-116).

use karat_core::{Ctx, FrappeResult, Value};
use karat_db::query::ExecuteArgs;
use karat_meta::query_env::CtxEnv;
use serde_json::{Map, Value as Json, json};

/// `get_translated_countries()` for `frappe.local.lang = "en"`: `Locale.parse("en").territories[code.upper()]` (Babel
/// 2.18.0 of the oracle) for each country in `frappe/geo/country_info.json` whose name differs (43 pairs). The same as
/// the keys in `__messages` of the oracle boot recorded in `data/boot-administrator.json` (test
/// `countries_match_boot_recording`).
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

/// `translate.py:get_all_translations(lang)` without the app catalogues (S-DESK-07), in the insertion order of
/// upstream's dict: the content of `bootinfo.__messages`. Translations that cannot be read (`None` from
/// [`user_translations`]) end the rest of the `with suppress(Exception)` block, including the country names.
pub async fn dictionary(ctx: &mut Ctx, lang: &str) -> FrappeResult<Map<String, Json>> {
    let mut out = Map::new();
    let parent = karat_auth::lang::get_parent_language(lang);
    for lang in parent.into_iter().chain([lang]) {
        match user_translations(ctx, lang).await? {
            Some(user) => out.extend(user),
            None => return Ok(out),
        }
    }
    if lang == "en" {
        out.extend(
            COUNTRIES_EN
                .iter()
                .map(|(k, v)| ((*k).to_owned(), json!(v))),
        );
    }
    Ok(out)
}

/// `_(msg)` for one text in the request language: key `msg.strip()`, a result only when truthy.
pub async fn translate(ctx: &mut Ctx, msg: &str) -> FrappeResult<String> {
    let lang = ctx.lang.clone();
    let map = dictionary(ctx, &lang).await?;
    let found = map.get(karat_core::pystr::py_strip(msg));
    let found = found.and_then(Json::as_str).filter(|t| !t.is_empty());
    Ok(found.unwrap_or(msg).to_owned())
}

/// `translate.py:get_user_translations(lang)`: `frappe.get_all("Translation", fields=["source_text",
/// "translated_text", "context"], filters={"language": lang})`, key `source_text` (`+ ":" + context` when
/// set), a later row overwrites. `None` = the `TypeError` (`source_text` None with a `context`) that the caller's
/// `suppress(Exception)` swallows.
async fn user_translations(ctx: &mut Ctx, lang: &str) -> FrappeResult<Option<Map<String, Json>>> {
    let args = ExecuteArgs::new()
        .set(
            "fields",
            json!(["source_text", "translated_text", "context"]),
        )
        .set("filters", json!({ "language": lang }));
    let rows = karat_db::query::run_list(&mut CtxEnv::new(ctx), "Translation", args).await?;
    let text = |r: &karat_db::Row, k: &str| match r.get(k) {
        None | Some(Value::Null) => None,
        Some(v) => Some(crate::pyval::cstr(v)),
    };
    let mut out = Map::new();
    for r in &rows {
        let context = text(r, "context").filter(|c| !c.is_empty());
        let Some(source) = text(r, "source_text") else {
            if context.is_some() {
                return Ok(None);
            }
            // A None key never matches a text key.
            continue;
        };
        let key = match context {
            Some(c) => format!("{source}:{c}"),
            None => source,
        };
        out.insert(key, text(r, "translated_text").into());
    }
    Ok(Some(out))
}
