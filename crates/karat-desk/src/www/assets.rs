//! Peta bundle ber-hash dan `build_version` (www §2.9).
//!
//! - `frappe/utils/__init__.py:get_assets_json`: `assets/assets.json` lalu `.update(assets/assets-rtl.json)`
//!   (urutan key: semua key `assets.json`, lalu key `rtl_*` yang baru). Upstream menyimpannya di
//!   `client_cache` (kunci `assets_json` shared) sampai `bench build`/`clear_cache` menghapusnya; Karat memuatnya
//!   bersama lingkungan www dan memuat ulang bila mtime salah satu file berubah ([`AssetManifest::is_fresh`]).
//! - `get_build_version`: `str(os.path.getmtime("sites/assets/assets.json"))`, dibaca setiap panggilan.
//! - `jinja_globals.bundled_asset` + `website/utils.py:abs_url`.

use karat_core::json::py_float_repr;
use serde_json::{Map, Value as Json};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// `jinja_globals.is_rtl`: bahasa kanan-ke-kiri.
pub const RTL_LANGUAGES: [&str; 4] = ["ar", "he", "fa", "ps"];

#[derive(Debug, Clone)]
pub struct AssetManifest {
    dir: PathBuf,
    map: Map<String, Json>,
    /// mtime `assets.json` dan `assets-rtl.json` saat dimuat (None = tidak ada).
    mtimes: [Option<SystemTime>; 2],
}

/// File peta bundle, urutan [`AssetManifest::mtimes`].
const MANIFEST_FILES: [&str; 2] = ["assets.json", "assets-rtl.json"];

#[derive(Debug, thiserror::Error)]
pub enum AssetsError {
    #[error("gagal membaca {path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("{path} bukan objek JSON: {reason}")]
    Parse { path: PathBuf, reason: String },
}

impl AssetManifest {
    /// Muat `<assets>/assets.json` dan `<assets>/assets-rtl.json` (yang kedua boleh tidak ada).
    pub fn load(dir: &Path) -> Result<Self, AssetsError> {
        // mtime diambil sebelum membaca: file yang berubah di antara keduanya membuat peta dimuat ulang lagi.
        let mtimes = MANIFEST_FILES.map(|f| super::env::mtime(&dir.join(f)));
        let main = dir.join("assets.json");
        let mut map = read_map(&main)?.unwrap_or_default();
        let rtl = dir.join("assets-rtl.json");
        if let Some(extra) = read_map(&rtl)? {
            for (k, v) in extra {
                map.insert(k, v);
            }
        }
        Ok(Self {
            dir: dir.to_owned(),
            map,
            mtimes,
        })
    }

    /// Untuk uji: peta yang sudah jadi.
    pub fn from_map(dir: &Path, map: Map<String, Json>) -> Self {
        Self {
            dir: dir.to_owned(),
            map,
            mtimes: MANIFEST_FILES.map(|f| super::env::mtime(&dir.join(f))),
        }
    }

    /// `assets.json` dan `assets-rtl.json` masih ber-mtime sama dengan saat dimuat (file yang muncul atau hilang
    /// juga dihitung berubah).
    pub fn is_fresh(&self) -> bool {
        MANIFEST_FILES
            .iter()
            .zip(&self.mtimes)
            .all(|(f, m)| super::env::mtime(&self.dir.join(f)) == *m)
    }

    /// `frappe.boot.assets_json`.
    pub fn as_map(&self) -> &Map<String, Json> {
        &self.map
    }

    /// `jinja_globals.bundled_asset(path, rtl)`: bundle `*.bundle.*` di luar `/assets` diganti nama
    /// ber-hash (`rtl_` untuk CSS bila RTL), lalu `abs_url`.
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

    /// `frappe.utils.get_build_version()`: repr float Python dari mtime `assets.json`. Bila gagal, upstream
    /// memakai `random_string(8)`.
    pub fn build_version(&self) -> String {
        let mtime = std::fs::metadata(self.dir.join("assets.json"))
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok());
        match mtime {
            // os.stat: st_mtime = sec + nsec * 1e-9 (dihitung sebagai double, sama seperti CPython).
            Some(d) => py_float_repr(d.as_secs() as f64 + f64::from(d.subsec_nanos()) * 1e-9),
            None => random_string(8),
        }
    }
}

fn read_map(path: &Path) -> Result<Option<Map<String, Json>>, AssetsError> {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(source) => {
            return Err(AssetsError::Io {
                path: path.to_owned(),
                source,
            });
        }
    };
    match serde_json::from_str::<Json>(&text) {
        Ok(Json::Object(m)) => Ok(Some(m)),
        Ok(_) => Err(AssetsError::Parse {
            path: path.to_owned(),
            reason: "bukan objek".into(),
        }),
        Err(e) => Err(AssetsError::Parse {
            path: path.to_owned(),
            reason: e.to_string(),
        }),
    }
}

/// `frappe.utils.random_string(length)`: huruf dan angka acak.
fn random_string(len: usize) -> String {
    karat_core::random::generate_hash(len).unwrap_or_else(|_| "0".repeat(len))
}

/// `website/utils.py:abs_url`. Path kosong: upstream mengembalikan `None`, yang tercetak `"None"` di f-string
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

    fn manifest() -> AssetManifest {
        let Json::Object(map) = json!({
            "desk.bundle.js": "/assets/frappe/dist/js/desk.bundle.IXLOD7NR.js",
            "desk.bundle.css": "/assets/frappe/dist/css/desk.bundle.GPRFI6XE.css",
            "rtl_desk.bundle.css": "/assets/frappe/dist/css-rtl/desk.bundle.ABC.css",
        }) else {
            unreachable!()
        };
        AssetManifest::from_map(Path::new("/nonexistent"), map)
    }

    #[test]
    fn bundled_asset_seperti_jinja_globals() {
        let m = manifest();
        assert_eq!(
            m.bundled_asset("desk.bundle.js", false),
            "/assets/frappe/dist/js/desk.bundle.IXLOD7NR.js"
        );
        assert_eq!(
            m.bundled_asset("desk.bundle.css", true),
            "/assets/frappe/dist/css-rtl/desk.bundle.ABC.css"
        );
        // Tidak ada di peta: path asli + abs_url.
        assert_eq!(m.bundled_asset("nope.bundle.js", false), "/nope.bundle.js");
        // Bukan bundle: hanya abs_url.
        assert_eq!(
            m.bundled_asset("website_script.js", false),
            "/website_script.js"
        );
        assert_eq!(
            m.bundled_asset("/assets/frappe/icons/lucide/icons.svg", false),
            "/assets/frappe/icons/lucide/icons.svg"
        );
        // Path /assets tidak dipetakan walau memuat .bundle.
        assert_eq!(
            m.bundled_asset("/assets/x.bundle.js", false),
            "/assets/x.bundle.js"
        );
    }

    #[test]
    fn abs_url_seperti_upstream() {
        assert_eq!(abs_url("https://x/y"), "https://x/y");
        assert_eq!(abs_url("tel:123"), "tel:123");
        assert_eq!(abs_url("a/b"), "/a/b");
        assert_eq!(abs_url(""), "None");
    }

    /// Peta dimuat ulang bila mtime `assets.json` berubah atau `assets-rtl.json` muncul (S-WWW-13 dihapus).
    #[test]
    fn segar_selama_mtime_sama() {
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
        let m = AssetManifest::load(&dir).unwrap();
        assert!(m.is_fresh());
        set_mtime(1_796_609_269);
        assert!(!m.is_fresh());
        let m = AssetManifest::load(&dir).unwrap();
        assert!(m.is_fresh());
        std::fs::write(dir.join("assets-rtl.json"), "{}").unwrap();
        assert!(!m.is_fresh(), "file rtl baru");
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
        let m = AssetManifest::load(&dir).unwrap();
        assert_eq!(m.build_version(), "1796609268.0");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
