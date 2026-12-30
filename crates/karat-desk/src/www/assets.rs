//! The map of hashed bundles and `build_version` (www §2.9).
//!
//! - `frappe/utils/__init__.py:get_assets_json`: `assets/assets.json`, then `.update(assets/assets-rtl.json)`
//!   (key order: all `assets.json` keys, then the new `rtl_*` keys). Upstream keeps it in
//!   `client_cache` (the shared key `assets_json`) until `bench build`/`clear_cache` deletes it; Karat loads it
//!   together with the www environment and reloads it if the mtime of one of the files changes
//!   ([`AssetManifest::is_fresh`]).
//! - `get_build_version`: `str(os.path.getmtime("sites/assets/assets.json"))`, read on every call.
//! - `jinja_globals.bundled_asset` + `website/utils.py:abs_url`.

use karat_core::json::py_float_repr;
use karat_http::{AssetSource, AssetStat};
use serde_json::{Map, Value as Json};
use std::path::PathBuf;

/// `jinja_globals.is_rtl`: right-to-left languages.
pub const RTL_LANGUAGES: [&str; 4] = ["ar", "he", "fa", "ps"];

#[derive(Debug, Clone)]
pub struct AssetManifest {
    source: AssetSource,
    map: Map<String, Json>,
    /// mtime and size of `assets.json` and `assets-rtl.json` when loaded (None = missing).
    stats: [Option<AssetStat>; 2],
}

/// The bundle map files, in the order of [`AssetManifest::stats`].
const MANIFEST_FILES: [&str; 2] = ["assets.json", "assets-rtl.json"];

#[derive(Debug, thiserror::Error)]
pub enum AssetsError {
    #[error("failed to read {path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("{path} is not a JSON object: {reason}")]
    Parse { path: PathBuf, reason: String },
}

impl AssetManifest {
    /// Loads `assets.json` and `assets-rtl.json` from the asset source (both may be missing).
    pub fn load(source: &AssetSource) -> Result<Self, AssetsError> {
        // The mtime is taken before reading: a file that changes between the two makes the map load once more.
        let stats = stats(source);
        let mut map = Map::new();
        for f in MANIFEST_FILES {
            map.extend(read_map(source, f)?.unwrap_or_default());
        }
        Ok(Self {
            source: source.clone(),
            map,
            stats,
        })
    }

    /// For tests: a ready-made map.
    pub fn from_map(source: AssetSource, map: Map<String, Json>) -> Self {
        Self {
            stats: stats(&source),
            source,
            map,
        }
    }

    /// `assets.json` and `assets-rtl.json` still have the same mtime as when they were loaded (a file that appears or
    /// disappears also counts as changed).
    pub fn is_fresh(&self) -> bool {
        stats(&self.source) == self.stats
    }

    /// `frappe.boot.assets_json`.
    pub fn as_map(&self) -> &Map<String, Json> {
        &self.map
    }

    /// `jinja_globals.bundled_asset(path, rtl)`: a `*.bundle.*` bundle outside `/assets` is replaced by its
    /// hashed name (`rtl_` for CSS if RTL), then `abs_url`.
    pub fn bundled_asset(&self, path: &str, rtl: bool) -> String {
        let mut path = path.to_owned();
        if path.contains(".bundle.") && !path.starts_with("/assets") {
            if path.ends_with(".css") && rtl {
                path = format!("rtl_{path}");
            }
            if let Some(Json::String(found)) = self.map.get(&path)
                && !found.is_empty()
            {
                path = found.clone();
            }
        }
        abs_url(&path)
    }

    /// `frappe.utils.get_build_version()`: the Python float repr of the mtime of `assets.json`. On failure upstream
    /// uses `random_string(8)`.
    pub fn build_version(&self) -> String {
        match self.source.stat(MANIFEST_FILES[0]) {
            // os.stat: st_mtime = sec + nsec * 1e-9 (computed as a double, the same as CPython).
            Ok(Some(s)) => py_float_repr(s.mtime as f64 + f64::from(s.mtime_nanos) * 1e-9),
            _ => random_string(8),
        }
    }
}

/// A file that cannot be read counts as missing (`load` reports the read error).
fn stats(source: &AssetSource) -> [Option<AssetStat>; 2] {
    MANIFEST_FILES.map(|f| source.stat(f).ok().flatten())
}

fn read_map(assets: &AssetSource, rel: &str) -> Result<Option<Map<String, Json>>, AssetsError> {
    let bytes = assets.read(rel).map_err(|source| AssetsError::Io {
        path: assets.locate(rel),
        source,
    })?;
    let Some(bytes) = bytes else {
        return Ok(None);
    };
    let parse = |reason: String| AssetsError::Parse {
        path: assets.locate(rel),
        reason,
    };
    match serde_json::from_slice::<Json>(&bytes) {
        Ok(Json::Object(m)) => Ok(Some(m)),
        Ok(_) => Err(parse("not an object".into())),
        Err(e) => Err(parse(e.to_string())),
    }
}

/// `frappe.utils.random_string(length)`: random letters and digits.
fn random_string(len: usize) -> String {
    karat_core::random::generate_hash(len).unwrap_or_else(|_| "0".repeat(len))
}

/// `website/utils.py:abs_url`. Empty path: upstream returns `None`, which is printed as `"None"` in the f-string of
/// `include_*`.
pub fn abs_url(path: &str) -> String {
    if path.is_empty() {
        return "None".to_owned();
    }
    if path.starts_with("http://")
        || path.starts_with("https://")
        || path.starts_with("tel:")
        || path.starts_with("data:")
        || path.starts_with('/')
    {
        return path.to_owned();
    }
    format!("/{path}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::time::UNIX_EPOCH;

    fn manifest() -> AssetManifest {
        let Json::Object(map) = json!({
            "desk.bundle.js": "/assets/frappe/dist/js/desk.bundle.IXLOD7NR.js",
            "desk.bundle.css": "/assets/frappe/dist/css/desk.bundle.GPRFI6XE.css",
            "rtl_desk.bundle.css": "/assets/frappe/dist/css-rtl/desk.bundle.ABC.css",
        }) else {
            unreachable!()
        };
        AssetManifest::from_map(PathBuf::from("/nonexistent").into(), map)
    }

    #[test]
    fn bundled_asset_like_jinja_globals() {
        let m = manifest();
        assert_eq!(
            m.bundled_asset("desk.bundle.js", false),
            "/assets/frappe/dist/js/desk.bundle.IXLOD7NR.js"
        );
        assert_eq!(
            m.bundled_asset("desk.bundle.css", true),
            "/assets/frappe/dist/css-rtl/desk.bundle.ABC.css"
        );
        // Not in the map: the original path + abs_url.
        assert_eq!(m.bundled_asset("nope.bundle.js", false), "/nope.bundle.js");
        // Not a bundle: only abs_url.
        assert_eq!(
            m.bundled_asset("website_script.js", false),
            "/website_script.js"
        );
        assert_eq!(
            m.bundled_asset("/assets/frappe/icons/lucide/icons.svg", false),
            "/assets/frappe/icons/lucide/icons.svg"
        );
        // An /assets path is not mapped even if it contains .bundle.
        assert_eq!(
            m.bundled_asset("/assets/x.bundle.js", false),
            "/assets/x.bundle.js"
        );
    }

    #[test]
    fn abs_url_like_upstream() {
        assert_eq!(abs_url("https://x/y"), "https://x/y");
        assert_eq!(abs_url("tel:123"), "tel:123");
        assert_eq!(abs_url("a/b"), "/a/b");
        assert_eq!(abs_url(""), "None");
    }

    /// The map is reloaded if the mtime of `assets.json` changes or `assets-rtl.json` appears (S-WWW-13 removed).
    #[test]
    fn fresh_while_mtime_is_unchanged() {
        let dir = std::env::temp_dir().join(format!("karat-assets-fresh-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("assets.json");
        std::fs::write(&f, r#"{"a.bundle.js": "/assets/x/a.bundle.1.js"}"#).unwrap();
        let set_mtime = |secs: u64| {
            std::fs::File::options()
                .write(true)
                .open(&f)
                .unwrap()
                .set_modified(UNIX_EPOCH + std::time::Duration::from_secs(secs))
                .unwrap();
        };
        set_mtime(1_796_609_268);
        let m = AssetManifest::load(&dir.clone().into()).unwrap();
        assert!(m.is_fresh());
        set_mtime(1_796_609_269);
        assert!(!m.is_fresh());
        let m = AssetManifest::load(&dir.clone().into()).unwrap();
        assert!(m.is_fresh());
        std::fs::write(dir.join("assets-rtl.json"), "{}").unwrap();
        assert!(!m.is_fresh(), "new rtl file");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn build_version_repr_float_python() {
        let dir = std::env::temp_dir().join(format!("karat-assets-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("assets.json");
        std::fs::write(&f, "{}").unwrap();
        let t = UNIX_EPOCH + std::time::Duration::from_secs(1_796_609_268);
        std::fs::File::options()
            .write(true)
            .open(&f)
            .unwrap()
            .set_modified(t)
            .unwrap();
        let m = AssetManifest::load(&dir.clone().into()).unwrap();
        assert_eq!(m.build_version(), "1796609268.0");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
