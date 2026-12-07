//! Hooks app sebagai manifest statis (D-12, gaps G3): padanan `frappe.get_hooks()`.
//!
//! Upstream mengimpor `<app>.hooks` setiap app terpasang lalu menggabungkannya (`frappe/__init__.py:
//! _load_app_hooks`, `append_hook`). Karat tidak menjalankan Python, jadi isi `hooks.py` frappe dan
//! karat_fixtures di-port manual ke [`frappe`] dan [`karat_fixtures`] (nilai mentah per app), lalu digabung
//! dengan aturan yang sama:
//!
//! - nama hook per app diurutkan seperti `inspect.getmembers` (urutan nama);
//! - nilai dict digabung rekursif per key, nilai lain dijadikan list lalu di-`extend`;
//! - app diproses sesuai urutan `installed_apps`, key baru dari app berikutnya ditambahkan di akhir.
//!
//! Hasilnya diuji terhadap dump `frappe.get_hooks()` oracle (`tests/data/hooks.v16.63.1.json`). App terpasang
//! yang tidak punya manifest ditolak ([`HooksError::UnknownApp`]), seperti `ImportError` upstream.

mod frappe;
mod karat_fixtures;

use serde_json::{Map, Value as Json};
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

/// App yang punya manifest di Karat.
pub const KNOWN_APPS: [&str; 2] = ["frappe", "karat_fixtures"];

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum HooksError {
    /// `_load_app_hooks`: `get_module(f"{app}.hooks")` gagal (app belum di-port ke manifest Karat).
    #[error("Could not find app \"{0}\": manifest hooks belum di-port (D-12)")]
    UnknownApp(String),
    /// `append_hook` melempar `AttributeError` bila tipe hook berbeda antar app.
    #[error("Hook {hook:?} in app {app:?} has a different type than the same hook in another app")]
    TypeMismatch { hook: String, app: String },
}

/// Nilai mentah hook satu app (`inspect.getmembers(<app>.hooks)`), atau None bila app tidak dikenal.
pub fn raw_app_hooks(app: &str) -> Option<Vec<(&'static str, Json)>> {
    match app {
        "frappe" => Some(frappe::hooks()),
        "karat_fixtures" => Some(karat_fixtures::hooks()),
        _ => None,
    }
}

/// `append_hook` menemukan hook yang sudah ada dengan tipe berbeda (dict vs list).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("tipe hook berbeda dengan nilai yang sudah ada")]
pub struct HookTypeMismatch;

/// `frappe/__init__.py:append_hook`.
pub fn append_hook(
    target: &mut Map<String, Json>,
    key: &str,
    value: &Json,
) -> Result<(), HookTypeMismatch> {
    match value {
        Json::Object(inner) => {
            let slot = target
                .entry(key.to_owned())
                .or_insert_with(|| Json::Object(Map::new()));
            let Json::Object(slot) = slot else {
                return Err(HookTypeMismatch);
            };
            for (k, v) in inner {
                append_hook(slot, k, v)?;
            }
        }
        other => {
            let slot = target
                .entry(key.to_owned())
                .or_insert_with(|| Json::Array(Vec::new()));
            let Json::Array(list) = slot else {
                return Err(HookTypeMismatch);
            };
            match other {
                Json::Array(items) => list.extend(items.iter().cloned()),
                scalar => list.push(scalar.clone()),
            }
        }
    }
    Ok(())
}

/// `frappe/__init__.py:_load_app_hooks(app_name=None)` untuk daftar app terurut.
pub fn load_app_hooks<S: AsRef<str>>(apps: &[S]) -> Result<Map<String, Json>, HooksError> {
    let mut hooks = Map::new();
    for app in apps {
        let app = app.as_ref();
        let mut members = raw_app_hooks(app).ok_or_else(|| HooksError::UnknownApp(app.into()))?;
        // inspect.getmembers mengurutkan menurut nama.
        members.sort_by(|a, b| a.0.cmp(b.0));
        for (key, value) in &members {
            if key.starts_with('_') {
                continue;
            }
            append_hook(&mut hooks, key, value).map_err(|_| HooksError::TypeMismatch {
                hook: (*key).to_owned(),
                app: app.to_owned(),
            })?;
        }
    }
    Ok(hooks)
}

/// Hooks gabungan (`frappe.get_hooks()`), atau hooks satu app (`frappe.get_hooks(app_name=...)`).
#[derive(Debug, Clone, PartialEq)]
pub struct Hooks {
    map: Map<String, Json>,
}

impl Hooks {
    /// Semua hook, urutan seperti `frappe.get_hooks()`.
    pub fn as_map(&self) -> &Map<String, Json> {
        &self.map
    }

    /// `frappe.get_hooks(hook, default=None)`.
    pub fn get(&self, hook: &str) -> Option<&Json> {
        self.map.get(hook)
    }

    /// `frappe.get_hooks(hook)` untuk hook berbentuk list (default `[]`). Hook berbentuk dict memberi `[]`.
    pub fn list(&self, hook: &str) -> &[Json] {
        match self.map.get(hook) {
            Some(Json::Array(items)) => items,
            _ => &[],
        }
    }

    /// Item string dari [`Hooks::list`] (item non-string dilewati).
    pub fn strs(&self, hook: &str) -> Vec<&str> {
        self.list(hook).iter().filter_map(Json::as_str).collect()
    }

    /// `frappe.get_hooks(hook, {})` untuk hook berbentuk dict.
    pub fn dict(&self, hook: &str) -> Option<&Map<String, Json>> {
        self.map.get(hook).and_then(Json::as_object)
    }
}

type Cache = Mutex<HashMap<Vec<String>, Arc<Hooks>>>;

/// Hasil penggabungan per daftar app. Isinya diturunkan dari data statis, jadi aman dibagi antar request dan
/// site (upstream: `client_cache` "app_hooks").
static CACHE: LazyLock<Cache> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// `frappe.get_hooks()` untuk app terpasang `apps` (urutan `installed_apps`).
pub fn get_hooks<S: AsRef<str>>(apps: &[S]) -> Result<Arc<Hooks>, HooksError> {
    let key: Vec<String> = apps.iter().map(|a| a.as_ref().to_owned()).collect();
    let mut cache = match CACHE.lock() {
        Ok(c) => c,
        Err(poisoned) => poisoned.into_inner(),
    };
    if let Some(found) = cache.get(&key) {
        return Ok(found.clone());
    }
    let hooks = Arc::new(Hooks {
        map: load_app_hooks(&key)?,
    });
    cache.insert(key, hooks.clone());
    Ok(hooks)
}

/// `frappe.get_hooks(app_name=app)`.
pub fn app_hooks(app: &str) -> Result<Arc<Hooks>, HooksError> {
    get_hooks(&[app])
}

/// Hooks gabungan untuk app terpasang di site (`installed_apps`, cache per site; cache dingin dibaca lewat
/// transaksi request `tx`).
pub async fn site_hooks(
    site: &karat_core::Site,
    tx: &mut karat_core::Tx,
) -> Result<Arc<Hooks>, SiteHooksError> {
    let apps = karat_db::globals::installed_apps(site, tx).await?;
    Ok(get_hooks(apps.as_slice())?)
}

#[derive(Debug, thiserror::Error)]
pub enum SiteHooksError {
    #[error(transparent)]
    Hooks(#[from] HooksError),
    #[error(transparent)]
    Db(#[from] karat_db::DbError),
}

impl From<SiteHooksError> for karat_core::FrappeError {
    fn from(e: SiteHooksError) -> Self {
        match e {
            SiteHooksError::Db(db) => db.into(),
            SiteHooksError::Hooks(h) => karat_core::FrappeError::internal(h),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn append_hook_skalar_list_dan_dict() {
        let mut t = Map::new();
        append_hook(&mut t, "a", &json!("x")).unwrap();
        append_hook(&mut t, "a", &json!(["y", "z"])).unwrap();
        append_hook(&mut t, "d", &json!({"k": "v", "n": {"m": 1}})).unwrap();
        append_hook(&mut t, "d", &json!({"k": ["w"], "n": {"m": [2]}})).unwrap();
        assert_eq!(
            Json::Object(t),
            json!({"a": ["x", "y", "z"], "d": {"k": ["v", "w"], "n": {"m": [1, 2]}}})
        );
    }

    #[test]
    fn append_hook_tipe_beda_ditolak() {
        let mut t = Map::new();
        append_hook(&mut t, "a", &json!("x")).unwrap();
        assert!(append_hook(&mut t, "a", &json!({"k": 1})).is_err());
    }

    #[test]
    fn app_tidak_dikenal() {
        assert_eq!(
            get_hooks(&["frappe", "erpnext"]).unwrap_err(),
            HooksError::UnknownApp("erpnext".into())
        );
    }

    #[test]
    fn urutan_key_mengikuti_nama_lalu_app() {
        let h = get_hooks(&["frappe", "karat_fixtures"]).unwrap();
        let keys: Vec<&String> = h.as_map().keys().collect();
        let mut sorted = keys.clone();
        sorted.sort();
        assert_eq!(keys, sorted);
        assert_eq!(h.strs("app_name"), ["frappe", "karat_fixtures"]);
        assert_eq!(
            h.strs("app_logo_url"),
            ["/assets/frappe/images/frappe-framework-logo.svg"]
        );
    }
}
