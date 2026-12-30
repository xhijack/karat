//! App hooks as static manifests (D-12, gaps G3): the counterpart of `frappe.get_hooks()`.
//!
//! Upstream imports `<app>.hooks` of every installed app and merges them (`frappe/__init__.py:
//! _load_app_hooks`, `append_hook`). Karat does not run Python, so the contents of `hooks.py` of frappe and
//! karat_fixtures are ported by hand to [`frappe`] and [`karat_fixtures`] (raw values per app) and then merged
//! with the same rules:
//!
//! - hook names per app are ordered like `inspect.getmembers` (by name);
//! - dict values are merged recursively per key, other values become lists and go through `extend`;
//! - apps are processed in `installed_apps` order, new keys from a later app are added at the end.
//!
//! The result is tested against a dump of the oracle's `frappe.get_hooks()` (`tests/data/hooks.v16.63.1.json`). Rust
//! apps compiled into the binary carry their own manifest ([`crate::app::apps`], same format). An installed app without
//! a manifest is rejected ([`HooksError::UnknownApp`]), like the upstream `ImportError`.

mod frappe;
mod karat_fixtures;
pub mod keys;

pub use keys::{HookKind, hook_kind};

use serde_json::{Map, Value as Json};
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

/// Apps whose manifest is ported in this crate. Third-party Rust apps are in [`crate::app::apps`].
pub const KNOWN_APPS: [&str; 2] = ["frappe", "karat_fixtures"];

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum HooksError {
    /// `_load_app_hooks`: `get_module(f"{app}.hooks")` fails (the app has no ported Karat manifest).
    #[error("Could not find app \"{0}\": hooks manifest not ported yet (D-12)")]
    UnknownApp(String),
    /// `append_hook` raises `AttributeError` when the hook type differs between apps.
    #[error("Hook {hook:?} in app {app:?} has a different type than the same hook in another app")]
    TypeMismatch { hook: String, app: String },
}

/// Raw hook values of one app (`inspect.getmembers(<app>.hooks)`), or None when the app is unknown.
pub fn raw_app_hooks(app: &str) -> Option<Vec<(&'static str, Json)>> {
    match app {
        "frappe" => Some(frappe::hooks()),
        "karat_fixtures" => Some(karat_fixtures::hooks()),
        _ => crate::app::apps().get(app).map(rust_app_hooks),
    }
}

/// Manifest of a Rust app, with `app_name` and `app_title` from [`crate::app::AppDef`] when `hooks` does not write them
/// (an upstream `hooks.py` always has both, `utils/boilerplate.py:hooks_template`).
fn rust_app_hooks(def: &'static crate::app::AppDef) -> Vec<(&'static str, Json)> {
    let mut out: Vec<(&'static str, Json)> = Vec::new();
    if let Json::Object(hooks) = &def.hooks {
        out.extend(hooks.iter().map(|(k, v)| (k.as_str(), v.clone())));
    }
    for (key, value) in [("app_name", def.name), ("app_title", def.title)] {
        if !out.iter().any(|(k, _)| *k == key) {
            out.push((key, Json::from(value)));
        }
    }
    out
}

/// `append_hook` finds an existing hook of a different type (dict vs list).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the hook type differs from the existing value")]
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

/// `frappe/__init__.py:_load_app_hooks(app_name=None)` for an ordered app list.
pub fn load_app_hooks<S: AsRef<str>>(apps: &[S]) -> Result<Map<String, Json>, HooksError> {
    let mut hooks = Map::new();
    for app in apps {
        let app = app.as_ref();
        let mut members = raw_app_hooks(app).ok_or_else(|| HooksError::UnknownApp(app.into()))?;
        // inspect.getmembers sorts by name.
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

/// Merged hooks (`frappe.get_hooks()`), or the hooks of one app (`frappe.get_hooks(app_name=...)`).
#[derive(Debug, Clone, PartialEq)]
pub struct Hooks {
    map: Map<String, Json>,
}

impl Hooks {
    /// All hooks, in the order of `frappe.get_hooks()`.
    pub fn as_map(&self) -> &Map<String, Json> {
        &self.map
    }

    /// `frappe.get_hooks(hook, default=None)`.
    pub fn get(&self, hook: &str) -> Option<&Json> {
        self.map.get(hook)
    }

    /// `frappe.get_hooks(hook)` for a list hook (default `[]`). A dict hook gives `[]`.
    pub fn list(&self, hook: &str) -> &[Json] {
        match self.map.get(hook) {
            Some(Json::Array(items)) => items,
            _ => &[],
        }
    }

    /// String items of [`Hooks::list`] (non-string items are skipped).
    pub fn strs(&self, hook: &str) -> Vec<&str> {
        self.list(hook).iter().filter_map(Json::as_str).collect()
    }

    /// `frappe.get_hooks(hook, {})` for a dict hook.
    pub fn dict(&self, hook: &str) -> Option<&Map<String, Json>> {
        self.map.get(hook).and_then(Json::as_object)
    }
}

type Cache = Mutex<HashMap<Vec<String>, Arc<Hooks>>>;

/// Merge results per app list. The contents derive from static data, so they are safe to share between requests and
/// sites (upstream: `client_cache` "app_hooks").
static CACHE: LazyLock<Cache> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// `frappe.get_hooks()` for the installed apps `apps` (`installed_apps` order).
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

/// Merged hooks for the apps installed on the site (`installed_apps`, cached per site; a cold cache is read through the
/// request transaction `tx`).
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
    fn append_hook_scalar_list_and_dict() {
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
    fn append_hook_different_type_rejected() {
        let mut t = Map::new();
        append_hook(&mut t, "a", &json!("x")).unwrap();
        assert!(append_hook(&mut t, "a", &json!({"k": 1})).is_err());
    }

    #[test]
    fn unknown_app() {
        assert_eq!(
            get_hooks(&["frappe", "erpnext"]).unwrap_err(),
            HooksError::UnknownApp("erpnext".into())
        );
    }

    #[test]
    fn key_order_follows_name_then_app() {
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
