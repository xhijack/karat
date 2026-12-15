//! `frappe/geo/country_info.py:get_country_timezone_info` (K-M5-19, `docs/m5/decisions.md`; handoff-wave1 bagian 8
//! butir 2 dan 7). Dipanggil kontrol Phone (`frappe/public/js/frappe/form/controls/phone.js`) di form yang punya
//! field Phone (form KT Types, spec `@M5` `desk-password.spec.ts`) dan oleh setup wizard; sebelumnya D-4 S-HTTP-02.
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
//! - `get_all()`: `json.loads` atas `frappe/geo/country_info.json`. Karat memakai salinan byte-identik di
//!   `data/country_info.json` (source app oracle `var/apps`, MIT, bagian Frappe di `THIRD_PARTY_NOTICES.md`); uji drift
//!   membandingkan sha256-nya dengan `var/apps`. Urutan key dict mengikuti berkas (`serde_json` `preserve_order`).
//! - `get_all_timezones()`: `frappe/utils/momentjs.py` `sorted(list(data["zones"]))`, bukan `pytz` (lihat
//!   [`crate::boot::momentjs::get_all_timezones`]).
//! - `lru_cache` hanya cache proses; hasilnya tetap sama selama source app tidak berubah, jadi Karat membangunnya
//!   sekali per proses ([`LazyLock`]).

use karat_core::{BoxFuture, Ctx, FrappeError};
use karat_http::{Args, MethodResult, MethodSpec, Registry};
use serde_json::{Map, Value as Json};
use std::sync::LazyLock;

/// Path method.
pub const METHOD: &str = "frappe.geo.country_info.get_country_timezone_info";

/// Salinan `frappe/geo/country_info.json` (sha256 sama dengan `var/apps`, lihat uji drift).
const COUNTRY_INFO_JSON: &str = include_str!("../../data/country_info.json");

/// `_get_country_timezone_info()`: dibangun sekali per proses (padanan `lru_cache`).
static INFO: LazyLock<Result<Json, String>> = LazyLock::new(build);

fn build() -> Result<Json, String> {
    // `get_all()`: `json.loads(local_info.read())`.
    let country_info: Json = serde_json::from_str(COUNTRY_INFO_JSON)
        .map_err(|e| format!("data/country_info.json rusak: {e}"))?;
    let all_timezones = crate::boot::momentjs::get_all_timezones().map_err(|e| e.message)?;
    let mut out = Map::new();
    out.insert("country_info".into(), country_info);
    out.insert(
        "all_timezones".into(),
        Json::Array(all_timezones.into_iter().map(Json::String).collect()),
    );
    Ok(Json::Object(out))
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

/// Daftarkan method modul ini.
pub fn register(reg: &mut Registry) {
    // `@frappe.whitelist(allow_guest=True)` tanpa batasan method HTTP; tanpa parameter (argumen lain dibuang
    // `get_newargs`).
    reg.method(MethodSpec::new(METHOD, get_country_timezone_info).allow_guest());
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use sha2::{Digest, Sha256};

    #[test]
    fn isi_dan_urutan_seperti_upstream() {
        let info = build().unwrap();
        let obj = info.as_object().unwrap();
        assert_eq!(
            obj.keys().collect::<Vec<_>>(),
            vec!["country_info", "all_timezones"]
        );
        let countries = obj["country_info"].as_object().unwrap();
        assert_eq!(countries.len(), 250);
        // Urutan berkas (dict Python dari `json.loads`), bukan urutan terurut.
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
    fn data_byte_identik() {
        let ours = Sha256::digest(COUNTRY_INFO_JSON.as_bytes());
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../var/apps/frappe/frappe/geo/country_info.json");
        let Ok(bytes) = std::fs::read(&path) else {
            return;
        };
        assert_eq!(
            ours.as_slice(),
            Sha256::digest(&bytes).as_slice(),
            "salin ulang var/apps/frappe/frappe/geo/country_info.json ke data/country_info.json"
        );
    }
}
