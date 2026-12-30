//! `frappe/geo/country_info.py:get_country_timezone_info` (K-M5-19, `docs/m5/decisions.md`; handoff-wave1 section 8
//! items 2 and 7). Called by the Phone control (`frappe/public/js/frappe/form/controls/phone.js`) in forms that
//! have a Phone field (the KT Types form, spec `@M5` `desk-password.spec.ts`) and by the setup wizard; it used to
//! be D-4 S-HTTP-02.
//!
//! ```python
//! @frappe.whitelist(allow_guest=True)
//! def get_country_timezone_info():
//!     return _get_country_timezone_info()
//!
//! @lru_cache(maxsize=2)
//! def _get_country_timezone_info():
//!     return {"country_info": get_all(), "all_timezones": get_all_timezones()}
//! ```
//!
//! - `get_all()`: `json.loads` of `frappe/geo/country_info.json`. Karat uses a byte-identical copy in
//!   `data/country_info.json` (source app of the oracle `var/apps`, MIT, the Frappe section in
//!   `THIRD_PARTY_NOTICES.md`); a drift test compares its sha256 with `var/apps`. The dict key order follows the
//!   file (`serde_json` `preserve_order`).
//! - `get_all_timezones()`: `frappe/utils/momentjs.py` `sorted(list(data["zones"]))`, not `pytz` (see
//!   [`crate::boot::momentjs::get_all_timezones`]).
//! - `lru_cache` is only a process cache; the result stays the same as long as the source app does not change, so
//!   Karat builds it once per process ([`LazyLock`]).

use karat_core::{BoxFuture, Ctx, FrappeError};
use karat_http::{Args, MethodResult, MethodSpec, Registry};
use serde_json::{Map, Value as Json};
use std::sync::LazyLock;

/// Path method.
pub const METHOD: &str = "frappe.geo.country_info.get_country_timezone_info";

/// Copy of `frappe/geo/country_info.json` (same sha256 as `var/apps`, see the drift test).
const COUNTRY_INFO_JSON: &str = include_str!("../../data/country_info.json");

/// `_get_country_timezone_info()`: built once per process (the equivalent of `lru_cache`).
static INFO: LazyLock<Result<Json, String>> = LazyLock::new(build);

fn build() -> Result<Json, String> {
    // `get_all()`: `json.loads(local_info.read())`.
    let country_info: Json = serde_json::from_str(COUNTRY_INFO_JSON)
        .map_err(|e| format!("data/country_info.json is corrupt: {e}"))?;
    let all_timezones = crate::boot::momentjs::get_all_timezones().map_err(|e| e.message)?;
    let mut out = Map::new();
    out.insert("country_info".into(), country_info);
    out.insert(
        "all_timezones".into(),
        Json::Array(all_timezones.into_iter().map(Json::String).collect()),
    );
    Ok(Json::Object(out))
}

/// `country_info.get_all()`: country name to its data.
pub fn all() -> Map<String, Json> {
    serde_json::from_str(COUNTRY_INFO_JSON).unwrap_or_default()
}

/// `@frappe.whitelist(allow_guest=True) def get_country_timezone_info()`.
fn get_country_timezone_info<'a>(_ctx: &'a mut Ctx, _args: Args) -> BoxFuture<'a, MethodResult> {
    Box::pin(async move {
        let info = INFO
            .as_ref()
            .map_err(|e| FrappeError::internal(e.clone()))?;
        Ok(Some(info.clone()))
    })
}

/// Registers the methods of this module.
pub fn register(reg: &mut Registry) {
    // `@frappe.whitelist(allow_guest=True)` without an HTTP method restriction; no parameters (`get_newargs` drops
    // other arguments).
    reg.method(MethodSpec::new(METHOD, get_country_timezone_info).allow_guest());
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use sha2::{Digest, Sha256};

    #[test]
    fn content_and_order_like_upstream() {
        let info = build().unwrap();
        let obj = info.as_object().unwrap();
        assert_eq!(
            obj.keys().collect::<Vec<_>>(),
            vec!["country_info", "all_timezones"]
        );
        let countries = obj["country_info"].as_object().unwrap();
        assert_eq!(countries.len(), 250);
        // File order (the Python dict from `json.loads`), not sorted order.
        assert_eq!(
            countries.keys().next().map(String::as_str),
            Some("Afghanistan")
        );
        assert_eq!(countries["Afghanistan"]["isd"], Json::String("+93".into()));
        let zones = obj["all_timezones"].as_array().unwrap();
        assert_eq!(zones.len(), 438);
        assert_eq!(zones.first(), Some(&Json::String("Africa/Abidjan".into())));
        assert!(zones.windows(2).all(|w| w[0].as_str() < w[1].as_str()));
    }

    #[test]
    fn data_is_byte_identical() {
        let ours = Sha256::digest(COUNTRY_INFO_JSON.as_bytes());
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../var/apps/frappe/frappe/geo/country_info.json");
        let Ok(bytes) = std::fs::read(&path) else {
            return;
        };
        assert_eq!(
            ours.as_slice(),
            Sha256::digest(&bytes).as_slice(),
            "copy var/apps/frappe/frappe/geo/country_info.json to data/country_info.json again"
        );
    }
}
