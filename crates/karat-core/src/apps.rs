//! Access to app source at runtime (D-3, M6-D8). One app is served by one source ([`AppSource`]):
//!
//! - `Dir`: a checkout under the root `KARAT_APPS` (default `var/apps`) with the bench layout: `<root>/<app>/` (repo)
//!   and `<root>/<app>/<app>/` (Python package, `frappe.get_app_path(app)`). A path that leaves the root is rejected,
//!   also through a symlink;
//! - `Pack`: a tree embedded in the binary (`karat_upstream`), used if `<root>/<app>/<app>/` does not exist.
//!
//! `reference/` is never read at runtime. Every read is logged with `tracing` at TRACE level, target
//! `karat::app_files` (inventory of vendor data, `scripts/vendor-upstream.sh`).

use karat_upstream::Pack;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::UNIX_EPOCH;

#[derive(Debug, thiserror::Error)]
pub enum AppFilesError {
    #[error("invalid app name: {0:?}")]
    InvalidApp(String),
    #[error("invalid path or path outside the app root: {0:?}")]
    Escape(String),
    #[error("failed to read {path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
}

/// File source of one app.
#[derive(Debug, Clone)]
pub enum AppSource {
    /// Python package directory of the app (`<root>/<app>/<app>`).
    Dir(PathBuf),
    Pack(&'static Pack),
}

/// Start-up log text: `embedded` or `dir:<path>`.
impl std::fmt::Display for AppSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AppSource::Dir(path) => write!(f, "dir:{}", path.display()),
            AppSource::Pack(_) => f.write_str("embedded"),
        }
    }
}

#[derive(Debug, Clone)]
pub struct AppFiles {
    root: PathBuf,
    /// Embedded apps that have no `<root>/<app>/<app>/` at creation time ([`AppFiles::layered`]).
    packs: Arc<[(String, &'static Pack)]>,
}

impl AppFiles {
    /// Only the `Dir` layer. The root may be missing (e.g. tests without `make karat-env`); a read then answers "does
    /// not exist".
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self::layered(root, Vec::new())
    }

    /// Process layers (M6-D8, C3): `Dir` if `<root>/<app>/<app>/` exists, otherwise the embedded package of that app.
    /// The choice is made once, here, so one process does not mix two sources for one app.
    pub fn layered(root: impl Into<PathBuf>, embedded: Vec<(String, &'static Pack)>) -> Self {
        let root = root.into();
        let packs = embedded
            .into_iter()
            .filter(|(app, _)| check_app(app).is_ok() && !root.join(app).join(app).is_dir())
            .collect();
        Self { root, packs }
    }

    /// Root of the `Dir` layer.
    pub fn root(&self) -> &Path {
        &self.root
    }

    fn pack(&self, app: &str) -> Option<&'static Pack> {
        self.packs.iter().find(|(a, _)| a == app).map(|(_, p)| *p)
    }

    /// The source that serves `app`; None if the app is neither in the root nor in the binary.
    pub fn source(&self, app: &str) -> Option<AppSource> {
        if let Some(pack) = self.pack(app) {
            return Some(AppSource::Pack(pack));
        }
        let dir = self.app_path(app, "").ok()?;
        dir.is_dir().then_some(AppSource::Dir(dir))
    }

    /// `frappe.get_app_path(app, *rel)`: path inside the app's Python package (`<root>/<app>/<app>/<rel>`). Only
    /// meaningful for a `Dir` source.
    pub fn app_path(&self, app: &str, rel: &str) -> Result<PathBuf, AppFilesError> {
        check_app(app)?;
        let mut p = self.root.join(app).join(app);
        push_relative(&mut p, rel)?;
        Ok(p)
    }

    /// Path relative to the app checkout (`<root>/<app>/<rel>`), e.g. `pyproject.toml`. Only meaningful for a `Dir`
    /// source.
    pub fn repo_path(&self, app: &str, rel: &str) -> Result<PathBuf, AppFilesError> {
        check_app(app)?;
        let mut p = self.root.join(app);
        push_relative(&mut p, rel)?;
        Ok(p)
    }

    /// Package path that serves `app` if its source is embedded, after the same path checks as `Dir`.
    fn packed(
        &self,
        app: &str,
        rel: &str,
    ) -> Result<Option<(&'static Pack, String)>, AppFilesError> {
        check_app(app)?;
        let Some(pack) = self.pack(app) else {
            return Ok(None);
        };
        let mut path = PathBuf::new();
        push_relative(&mut path, rel)?;
        // The package separator is always `/`; non-UTF-8 components cannot occur because `rel` is already a `&str`.
        let parts: Vec<&str> = path.iter().filter_map(|c| c.to_str()).collect();
        Ok(Some((pack, parts.join("/"))))
    }

    /// Read a text file in the app package. `Ok(None)` if it does not exist.
    pub fn read_to_string(&self, app: &str, rel: &str) -> Result<Option<String>, AppFilesError> {
        self.read(app, rel)
            .map(|o| o.map(|b| String::from_utf8_lossy(&b).into_owned()))
    }

    /// Read a binary file in the app package. `Ok(None)` if it does not exist.
    pub fn read(&self, app: &str, rel: &str) -> Result<Option<Vec<u8>>, AppFilesError> {
        trace("read", app, rel);
        if let Some((pack, path)) = self.packed(app, rel)? {
            if pack.excluded().contains(&path.as_str()) {
                warn_excluded(app, &path);
            }
            return Ok(pack.read(&path).map(std::borrow::Cow::into_owned));
        }
        let path = self.app_path(app, rel)?;
        self.read_checked(&path)
    }

    /// The file exists upstream but the embedded package of `app` does not carry it because of its license marker
    /// (K-M6-11): [`AppFiles::read`] answers "does not exist", and a caller that only needs to know whether the file
    /// exists asks here. Always `false` for a `Dir` source.
    pub fn excluded(&self, app: &str, rel: &str) -> bool {
        self.packed(app, rel)
            .is_ok_and(|p| p.is_some_and(|(pack, path)| pack.excluded().contains(&path.as_str())))
    }

    /// Whether the file or directory exists in the app package (after the root check).
    pub fn exists(&self, app: &str, rel: &str) -> bool {
        trace("exists", app, rel);
        match self.packed(app, rel) {
            Ok(Some((pack, path))) => return pack.stat(&path).is_some() || pack.is_dir(&path),
            Err(_) => return false,
            Ok(None) => {}
        }
        self.app_path(app, rel)
            .ok()
            .and_then(|p| self.inside_root(&p).ok().flatten())
            .is_some()
    }

    /// Whether the directory `rel` exists in the app package.
    pub fn is_dir(&self, app: &str, rel: &str) -> bool {
        trace("is_dir", app, rel);
        match self.packed(app, rel) {
            Ok(Some((pack, path))) => return pack.is_dir(&path),
            Err(_) => return false,
            Ok(None) => {}
        }
        self.app_path(app, rel)
            .ok()
            .and_then(|p| self.inside_root(&p).ok().flatten())
            .is_some_and(|p| p.is_dir())
    }

    /// `os.listdir(frappe.get_app_path(app, rel))`: entry names in directory order (not sorted, like
    /// `os.listdir`; the embedded source is lexicographic, DEV-61). `Ok(None)` if the directory does not exist.
    pub fn list_dir(&self, app: &str, rel: &str) -> Result<Option<Vec<String>>, AppFilesError> {
        trace("list_dir", app, rel);
        if let Some((pack, path)) = self.packed(app, rel)? {
            return Ok(pack
                .list_dir(&path)
                .map(|names| names.into_iter().map(str::to_owned).collect()));
        }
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

    /// `frappe/modules/import_file.py:calculate_hash`: MD5 of the file content, lower-case hex (`migration_hash`).
    /// `Ok(None)` if it does not exist.
    pub fn md5_hex(&self, app: &str, rel: &str) -> Result<Option<String>, AppFilesError> {
        if let Some((pack, path)) = self.packed(app, rel)? {
            trace("read", app, rel);
            return Ok(pack.md5_hex(&path));
        }
        Ok(self
            .read(app, rel)?
            .map(|bytes| karat_upstream::md5_hex(&bytes)))
    }

    /// `os.path.getmtime` in seconds; the embedded source uses the upstream commit time. `Ok(None)` if it does not
    /// exist.
    pub fn mtime(&self, app: &str, rel: &str) -> Result<Option<i64>, AppFilesError> {
        trace("mtime", app, rel);
        if let Some((pack, path)) = self.packed(app, rel)? {
            return Ok(pack.stat(&path).map(|e| e.mtime));
        }
        let path = self.app_path(app, rel)?;
        let Some(canon) = self.inside_root(&path)? else {
            return Ok(None);
        };
        let modified = canon
            .metadata()
            .and_then(|m| m.modified())
            .map_err(|source| AppFilesError::Io {
                path: canon,
                source,
            })?;
        Ok(modified
            .duration_since(UNIX_EPOCH)
            .ok()
            .and_then(|d| i64::try_from(d.as_secs()).ok()))
    }

    /// Embedded apps and apps in the root (directory names), sorted without duplicates.
    pub fn apps(&self) -> Vec<String> {
        let mut out: Vec<String> = self.packs.iter().map(|(a, _)| a.clone()).collect();
        if let Ok(rd) = std::fs::read_dir(&self.root) {
            out.extend(
                rd.filter_map(Result::ok)
                    .filter(|e| e.path().is_dir())
                    .filter_map(|e| e.file_name().into_string().ok())
                    .filter(|n| check_app(n).is_ok()),
            );
        }
        out.sort();
        out.dedup();
        out
    }

    /// Canonicalise `path` and make sure it stays under the root (rejects symlinks that lead out).
    /// `Ok(None)` if the path does not exist.
    fn inside_root(&self, path: &Path) -> Result<Option<PathBuf>, AppFilesError> {
        let canon = match path.canonicalize() {
            Ok(c) => c,
            Err(e) if absent(&e) => return Ok(None),
            Err(source) => {
                return Err(AppFilesError::Io {
                    path: path.to_owned(),
                    source,
                });
            }
        };
        let root = match self.root.canonicalize() {
            Ok(r) => r,
            Err(e) if absent(&e) => return Ok(None),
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

/// `os.path.exists` = False: the path does not exist, or one of its parents is a regular file.
fn absent(e: &std::io::Error) -> bool {
    use std::io::ErrorKind::{NotADirectory, NotFound};
    matches!(e.kind(), NotFound | NotADirectory)
}

/// One `warn` log per file per process: the content of an excluded file was requested, so the answer may differ from
/// upstream.
fn warn_excluded(app: &str, path: &str) {
    static SEEN: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let name = format!("{app}/{path}");
    let mut seen = SEEN.lock().unwrap_or_else(PoisonError::into_inner);
    if !seen.contains(&name) {
        tracing::warn!(
            file = %name,
            "upstream file is not included in the embedded package (license marker, K-M6-11); its content is only available with --apps"
        );
        seen.push(name);
    }
}

/// Read trace for the inventory of vendor data (R0A-10).
fn trace(op: &str, app: &str, rel: &str) {
    tracing::trace!(target: "karat::app_files", op, app, rel);
}

/// App name = Python module name: letters, digits, underscore.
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

/// Append a relative path: only normal components (no `..`, absolute path, or Windows prefix).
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
    fn reads_and_rejects_leaving_root() {
        let root = tmp_root("read");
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

    /// A path under a regular file does not exist (`os.path.exists` = False), it is not an IO error; same for a root
    /// that is a file.
    #[test]
    fn path_below_file_does_not_exist() {
        let root = tmp_root("bawah");
        for apps in [AppFiles::new(&root), AppFiles::new(root.join("secret.txt"))] {
            for rel in ["www/login.html/x", "www/login.html/x/y.json"] {
                assert_eq!(apps.read("frappe", rel).unwrap(), None);
                assert_eq!(apps.list_dir("frappe", rel).unwrap(), None);
                assert_eq!(apps.mtime("frappe", rel).unwrap(), None);
                assert!(!apps.exists("frappe", rel) && !apps.is_dir("frappe", rel));
            }
        }
    }

    /// One app, one source: `Dir` wins if `<root>/<app>/<app>/` exists (a file missing there is not looked up
    /// in the package), otherwise the package with the same path rules.
    #[test]
    fn layered_one_source_per_app() {
        let root = tmp_root("lapis");
        let pack = karat_upstream::frappe_app();
        let embedded = || {
            vec![
                ("frappe".to_owned(), pack),
                ("app_tersemat".to_owned(), pack),
            ]
        };
        let apps = AppFiles::layered(&root, embedded());
        assert!(matches!(apps.source("frappe"), Some(AppSource::Dir(_))));
        assert!(matches!(
            apps.source("app_tersemat"),
            Some(AppSource::Pack(_))
        ));
        assert!(apps.source("tidak_ada").is_none());
        assert_eq!(apps.read("frappe", "hooks.py").unwrap(), None);
        assert_eq!(apps.apps(), ["app_tersemat", "frappe"]);

        let apps = AppFiles::layered(root.join("kosong"), embedded());
        assert_eq!(apps.apps(), ["app_tersemat", "frappe"]);
        assert_eq!(apps.source("frappe").unwrap().to_string(), "embedded");
        let hooks = apps.read("frappe", "./hooks.py").unwrap().unwrap();
        assert_eq!(
            apps.md5_hex("frappe", "hooks.py").unwrap().unwrap(),
            karat_upstream::md5_hex(&hooks)
        );
        assert!(apps.is_dir("frappe", "core/doctype") && apps.exists("frappe", "core/doctype/"));
        assert!(!apps.is_dir("frappe", "hooks.py") && apps.exists("frappe", "hooks.py"));
        assert!(!apps.exists("frappe", "../hooks.py"));
        assert!(
            apps.list_dir("frappe", "core/doctype/user")
                .unwrap()
                .unwrap()
                .contains(&"user.json".to_owned())
        );
        assert_eq!(apps.list_dir("frappe", "tidak/ada").unwrap(), None);
        assert!(apps.mtime("frappe", "hooks.py").unwrap().unwrap() > 1_700_000_000);
        for bad in ["../hooks.py", "/etc/passwd"] {
            assert!(matches!(
                apps.read("frappe", bad),
                Err(AppFilesError::Escape(_))
            ));
        }
        assert!(matches!(
            apps.read("../x", "a"),
            Err(AppFilesError::InvalidApp(_))
        ));
    }

    #[cfg(unix)]
    #[test]
    fn symlink_out_of_root_rejected() {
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
