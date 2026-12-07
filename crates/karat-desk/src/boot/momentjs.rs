//! `frappe/utils/momentjs.py`: data zona waktu moment-timezone untuk `boot.timezone_info` (`boot.py:
//! add_timezone_info`). Stub S-BOOT-15 dihapus di M2: nilai dihitung dari tabel `data` upstream, bukan rekaman.
//!
//! Tabel `data` upstream adalah salinan statis moment-timezone (`zones` dalam format terkemas
//! `"<offset> <rule> <format> [<until>]"`, `rules`, `links`), bukan tzdb sistem. Karat memakai salinan tabel yang
//! sama di `data/momentjs.json`, dibangkitkan `data/gen_momentjs.py` dari `var/apps/frappe/frappe/utils/momentjs.py`;
//! uji drift memastikan sha256 source masih sama.

use karat_core::{ExcType, FrappeError, FrappeResult};
use serde_json::{Map, Value as Json, json};
use std::sync::LazyLock;

const MOMENTJS_JSON: &str = include_str!("../../data/momentjs.json");

/// Isi `data/momentjs.json`.
struct MomentData {
    source_sha256: String,
    zones: Map<String, Json>,
    rules: Map<String, Json>,
    links: Map<String, Json>,
}

fn parse(text: &str) -> Result<MomentData, String> {
    let v: Json = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let obj = |k: &str| -> Result<Map<String, Json>, String> {
        match v.get("data").and_then(|d| d.get(k)) {
            Some(Json::Object(m)) => Ok(m.clone()),
            _ => Err(format!("data.{k} tidak ada")),
        }
    };
    Ok(MomentData {
        source_sha256: v
            .get("source_sha256")
            .and_then(Json::as_str)
            .ok_or("source_sha256 tidak ada")?
            .to_owned(),
        zones: obj("zones")?,
        rules: obj("rules")?,
        links: obj("links")?,
    })
}

static DATA: LazyLock<Result<MomentData, String>> = LazyLock::new(|| parse(MOMENTJS_JSON));

fn data() -> FrappeResult<&'static MomentData> {
    DATA.as_ref()
        .map_err(|e| FrappeError::internal(format!("data/momentjs.json rusak: {e}")))
}

/// `boot.py:add_timezone_info`: `{"zones": {}, "rules": {}, "links": {}}` lalu `momentjs.update(tz, out)` dengan
/// `tz = bootinfo.sysdefaults.get("time_zone")`:
///
/// ```python
/// ltz = data["links"].get(tz, tz); zone = data["zones"].get(ltz)
/// if not zone: return
/// out["zones"][ltz] = zone; out["links"][tz] = ltz
/// for z in zone: parts = z.split(" "); if parts[1] in data["rules"]: out["rules"][parts[1]] = data["rules"][parts[1]]
/// ```
///
/// Zona tidak dikenal, `None`, atau nilai bukan teks (dict lookup Python tidak menemukan apa pun): ketiga dict
/// kosong. List/dict sebagai `time_zone` (default ganda): `TypeError: unhashable type` seperti `dict.get`.
pub fn timezone_info(tz: Option<&Json>) -> FrappeResult<Json> {
    let mut zones = Map::new();
    let mut rules = Map::new();
    let mut links = Map::new();
    match tz {
        Some(Json::String(tz)) => update(data()?, tz, &mut zones, &mut rules, &mut links)?,
        Some(v @ (Json::Array(_) | Json::Object(_))) => {
            let t = if v.is_array() { "list" } else { "dict" };
            return Err(FrappeError::new(
                ExcType::TypeError,
                format!("unhashable type: '{t}'"),
            ));
        }
        _ => {}
    }
    Ok(json!({"zones": zones, "rules": rules, "links": links}))
}

fn update(
    data: &MomentData,
    tz: &str,
    zones: &mut Map<String, Json>,
    rules: &mut Map<String, Json>,
    links: &mut Map<String, Json>,
) -> FrappeResult<()> {
    let ltz = match data.links.get(tz) {
        Some(Json::String(l)) => l.as_str(),
        _ => tz,
    };
    let Some(zone) = data.zones.get(ltz).filter(|z| karat_core::pystr::truthy(z)) else {
        return Ok(());
    };
    zones.insert(ltz.to_owned(), zone.clone());
    links.insert(tz.to_owned(), Json::String(ltz.to_owned()));
    for z in zone.as_array().map(Vec::as_slice).unwrap_or_default() {
        let text = z.as_str().unwrap_or_default();
        let Some(rule) = text.split(' ').nth(1) else {
            return Err(FrappeError::new(
                ExcType::IndexError,
                "list index out of range",
            ));
        };
        if let Some(r) = data.rules.get(rule) {
            rules.insert(rule.to_owned(), r.clone());
        }
    }
    Ok(())
}

/// sha256 `frappe/utils/momentjs.py` tempat tabel dibangkitkan (uji drift terhadap source app).
pub fn source_sha256() -> FrappeResult<&'static str> {
    Ok(data()?.source_sha256.as_str())
}

/// `momentjs.get_all_timezones()`: `sorted(list(data["zones"]))`.
pub fn get_all_timezones() -> FrappeResult<Vec<String>> {
    let mut all: Vec<String> = data()?.zones.keys().cloned().collect();
    all.sort();
    Ok(all)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;
    use sha2::{Digest, Sha256};

    #[test]
    fn data_lengkap_dan_semua_zona_punya_rule() {
        let d = data().unwrap();
        assert_eq!(
            (d.zones.len(), d.rules.len(), d.links.len()),
            (438, 139, 130)
        );
        for (name, zone) in &d.zones {
            for z in zone.as_array().unwrap() {
                assert!(z.as_str().unwrap().split(' ').nth(1).is_some(), "{name}");
            }
        }
    }

    /// Rekaman boot oracle (`data/boot-administrator.json`, `scripts/record-boot.sh`) untuk `Asia/Jakarta`.
    #[test]
    fn asia_jakarta_sama_dengan_rekaman_oracle() {
        let snap = super::super::snapshot::snapshot().unwrap();
        let recorded = snap
            .keys
            .get("timezone_info")
            .expect("rekaman memuat timezone_info");
        assert_eq!(snap.time_zone, Json::String("Asia/Jakarta".into()));
        let got = timezone_info(Some(&snap.time_zone)).unwrap();
        assert_eq!(&got, recorded);
        // Urutan key juga sama (orjson menulis urutan sisip).
        assert_eq!(
            serde_json::to_string(&got).unwrap(),
            serde_json::to_string(recorded).unwrap()
        );
    }

    #[test]
    fn link_dan_rule_seperti_update() {
        // Link: zona disimpan dengan nama tujuan, links memetakan nama asli -> tujuan; rule ikut bila disebut zona.
        let got = timezone_info(Some(&json!("US/Eastern"))).unwrap();
        let d = data().unwrap();
        let target = d.links["US/Eastern"].as_str().unwrap();
        assert_eq!(got["links"], json!({"US/Eastern": target}));
        assert_eq!(got["zones"][target], d.zones[target]);
        let rules = got["rules"].as_object().unwrap();
        assert!(!rules.is_empty());
        for (k, v) in rules {
            assert_eq!(v, &d.rules[k]);
        }
        // Zona bukan link: links[tz] = tz.
        let got = timezone_info(Some(&json!("Asia/Kolkata"))).unwrap();
        assert_eq!(got["links"], json!({"Asia/Kolkata": "Asia/Kolkata"}));
    }

    #[test]
    fn zona_tidak_dikenal_none_dan_bukan_teks() {
        let empty = json!({"zones": {}, "rules": {}, "links": {}});
        assert_eq!(timezone_info(None).unwrap(), empty);
        assert_eq!(timezone_info(Some(&Json::Null)).unwrap(), empty);
        assert_eq!(timezone_info(Some(&json!("Mars/Olympus"))).unwrap(), empty);
        assert_eq!(timezone_info(Some(&json!(""))).unwrap(), empty);
        assert_eq!(timezone_info(Some(&json!(7))).unwrap(), empty);
        let err = timezone_info(Some(&json!(["Asia/Jakarta"]))).unwrap_err();
        assert_eq!(err.exc, ExcType::TypeError);
        assert_eq!(err.message, "unhashable type: 'list'");
    }

    #[test]
    fn semua_zona_terurut() {
        let all = get_all_timezones().unwrap();
        assert_eq!(all.len(), 438);
        assert!(all.windows(2).all(|w| w[0] < w[1]));
    }

    /// Uji drift: tabel dibangkitkan dari source app oracle yang sama dengan `var/apps` (`make karat-env`).
    #[test]
    fn data_cocok_dengan_source_var_apps() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../var/apps/frappe/frappe/utils/momentjs.py");
        let Ok(bytes) = std::fs::read(&path) else {
            return;
        };
        let hash: String = Sha256::digest(&bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        assert_eq!(
            hash,
            source_sha256().unwrap(),
            "bangkitkan ulang data/momentjs.json dengan data/gen_momentjs.py"
        );
    }
}
