//! Akses source app di runtime (D-3). Root = `KARAT_APPS` (default `var/apps`), berisi checkout app dengan tata
//! letak bench: `<root>/<app>/` (repo) dan `<root>/<app>/<app>/` (paket Python, `frappe.get_app_path(app)`).
//! `reference/` tidak pernah dibaca di runtime. Semua path ditolak bila keluar dari root, termasuk lewat symlink.

use std::path::{Component, Path, PathBuf};

#[derive(Debug, thiserror::Error)]
pub enum AppFilesError {
    #[error("nama app tidak valid: {0:?}")]
    InvalidApp(String),
    #[error("path tidak valid atau keluar dari root app: {0:?}")]
    Escape(String),
    #[error("gagal membaca {path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
}

#[derive(Debug, Clone)]
pub struct AppFiles {
    root: PathBuf,
}

impl AppFiles {
    /// Root boleh belum ada (mis. uji tanpa `make karat-env`); pembacaan lalu menjawab "tidak ada".
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// `frappe.get_app_path(app, *rel)`: path di dalam paket Python app (`<root>/<app>/<app>/<rel>`).
    pub fn app_path(&self, app: &str, rel: &str) -> Result<PathBuf, AppFilesError> {
        check_app(app)?;
        let mut p = self.root.join(app).join(app);
        push_relative(&mut p, rel)?;
        Ok(p)
    }

    /// Path relatif ke checkout app (`<root>/<app>/<rel>`), mis. `pyproject.toml`.
    pub fn repo_path(&self, app: &str, rel: &str) -> Result<PathBuf, AppFilesError> {
        check_app(app)?;
        let mut p = self.root.join(app);
        push_relative(&mut p, rel)?;
        Ok(p)
    }

    /// Baca file teks di paket app. `Ok(None)` bila tidak ada.
    pub fn read_to_string(&self, app: &str, rel: &str) -> Result<Option<String>, AppFilesError> {
        let path = self.app_path(app, rel)?;
        self.read_checked(&path)
            .map(|o| o.map(|b| String::from_utf8_lossy(&b).into_owned()))
    }

    /// Baca file biner di paket app. `Ok(None)` bila tidak ada.
    pub fn read(&self, app: &str, rel: &str) -> Result<Option<Vec<u8>>, AppFilesError> {
        let path = self.app_path(app, rel)?;
        self.read_checked(&path)
    }

    /// File atau direktori ada di paket app (setelah pemeriksaan root).
    pub fn exists(&self, app: &str, rel: &str) -> bool {
        self.app_path(app, rel)
            .ok()
            .and_then(|p| self.inside_root(&p).ok().flatten())
            .is_some()
    }

    /// Direktori `rel` di paket app ada.
    pub fn is_dir(&self, app: &str, rel: &str) -> bool {
        self.app_path(app, rel)
            .ok()
            .and_then(|p| self.inside_root(&p).ok().flatten())
            .is_some_and(|p| p.is_dir())
    }

    /// `os.listdir(frappe.get_app_path(app, rel))`: nama entri dalam urutan direktori (tidak diurutkan, seperti
    /// `os.listdir`). `Ok(None)` bila direktori tidak ada.
    pub fn list_dir(&self, app: &str, rel: &str) -> Result<Option<Vec<String>>, AppFilesError> {
        let path = self.app_path(app, rel)?;
        let Some(canon) = self.inside_root(&path)? else {
            return Ok(None);
        };
        if !canon.is_dir() {
            return Ok(None);
        }
        let rd = std::fs::read_dir(&canon).map_err(|source| AppFilesError::Io {
            path: canon.clone(),
            source,
        })?;
        let mut out = Vec::new();
        for entry in rd {
            let entry = entry.map_err(|source| AppFilesError::Io {
                path: canon.clone(),
                source,
            })?;
            if let Ok(name) = entry.file_name().into_string() {
                out.push(name);
            }
        }
        Ok(Some(out))
    }

    /// Daftar app yang ada di root (nama direktori), terurut.
    pub fn apps(&self) -> Vec<String> {
        let Ok(rd) = std::fs::read_dir(&self.root) else {
            return Vec::new();
        };
        let mut out: Vec<String> = rd
            .filter_map(Result::ok)
            .filter(|e| e.path().is_dir())
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|n| check_app(n).is_ok())
            .collect();
        out.sort();
        out
    }

    /// Kanonikalisasi `path` dan pastikan tetap di bawah root (menolak symlink keluar).
    /// `Ok(None)` bila path tidak ada.
    fn inside_root(&self, path: &Path) -> Result<Option<PathBuf>, AppFilesError> {
        let canon = match path.canonicalize() {
            Ok(c) => c,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(source) => {
                return Err(AppFilesError::Io {
                    path: path.to_owned(),
                    source,
                });
            }
        };
        let root = match self.root.canonicalize() {
            Ok(r) => r,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(source) => {
                return Err(AppFilesError::Io {
                    path: self.root.clone(),
                    source,
                });
            }
        };
        if canon.starts_with(&root) {
            Ok(Some(canon))
        } else {
            Err(AppFilesError::Escape(path.display().to_string()))
        }
    }

    fn read_checked(&self, path: &Path) -> Result<Option<Vec<u8>>, AppFilesError> {
        let Some(canon) = self.inside_root(path)? else {
            return Ok(None);
        };
        if !canon.is_file() {
            return Ok(None);
        }
        std::fs::read(&canon)
            .map(Some)
            .map_err(|source| AppFilesError::Io {
                path: canon,
                source,
            })
    }
}

/// Nama app = nama modul Python: huruf, angka, garis bawah.
fn check_app(app: &str) -> Result<(), AppFilesError> {
    if !app.is_empty()
        && app.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        && !app.starts_with(|c: char| c.is_ascii_digit())
    {
        Ok(())
    } else {
        Err(AppFilesError::InvalidApp(app.to_owned()))
    }
}

/// Tambahkan path relatif: hanya komponen normal (tanpa `..`, absolut, atau prefix Windows).
fn push_relative(base: &mut PathBuf, rel: &str) -> Result<(), AppFilesError> {
    for comp in Path::new(rel).components() {
        match comp {
            Component::Normal(c) => base.push(c),
            Component::CurDir => {}
            _ => return Err(AppFilesError::Escape(rel.to_owned())),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn tmp_root(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("karat-apps-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("frappe/frappe/www")).unwrap();
        std::fs::write(dir.join("frappe/frappe/www/login.html"), "hi").unwrap();
        std::fs::write(dir.join("secret.txt"), "x").unwrap();
        dir
    }

    #[test]
    fn baca_dan_tolak_keluar_root() {
        let root = tmp_root("baca");
        let apps = AppFiles::new(&root);
        assert_eq!(
            apps.read_to_string("frappe", "www/login.html")
                .unwrap()
                .as_deref(),
            Some("hi")
        );
        assert_eq!(
            apps.read_to_string("frappe", "www/nope.html").unwrap(),
            None
        );
        assert!(matches!(
            apps.read_to_string("frappe", "../../secret.txt"),
            Err(AppFilesError::Escape(_))
        ));
        assert!(matches!(
            apps.read_to_string("frappe", "/etc/passwd"),
            Err(AppFilesError::Escape(_))
        ));
        assert!(matches!(
            apps.read_to_string("../x", "a"),
            Err(AppFilesError::InvalidApp(_))
        ));
        assert!(apps.exists("frappe", "www"));
        assert!(apps.is_dir("frappe", "www"));
        assert_eq!(apps.apps(), ["frappe"]);
    }

    #[cfg(unix)]
    #[test]
    fn symlink_keluar_root_ditolak() {
        let root = tmp_root("symlink");
        let outside = std::env::temp_dir().join(format!("karat-apps-out-{}", std::process::id()));
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("x.txt"), "bocor").unwrap();
        let link = root.join("frappe/frappe/link");
        let _ = std::fs::remove_file(&link);
        std::os::unix::fs::symlink(&outside, &link).unwrap();
        let apps = AppFiles::new(&root);
        assert!(matches!(
            apps.read_to_string("frappe", "link/x.txt"),
            Err(AppFilesError::Escape(_))
        ));
    }
}
