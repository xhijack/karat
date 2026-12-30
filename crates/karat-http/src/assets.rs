//! Source of the Desk assets (the bench's `sites/assets`): the output directory of `bench build` or the embedded bundle
//! (FR-CLI-15, M6-D8; contract docs/m6/interfaces.md section 1). All paths are relative to `sites/assets`, separator
//! `/`.

use crate::brand;
use karat_upstream::Pack;
use serde_json::Value as Json;
use std::borrow::Cow;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::time::UNIX_EPOCH;

/// Where this process gets its assets. A file that is missing in the chosen source is not looked up in another source.
#[derive(Debug, Clone)]
pub enum AssetSource {
    Dir(PathBuf),
    Pack(&'static Pack),
}

/// Input for the nginx ETag (`mtime` seconds, `size`) and `build_version` (`os.path.getmtime`, including nanoseconds).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AssetStat {
    pub size: u64,
    /// Unix seconds.
    pub mtime: i64,
    /// The fraction of a second of mtime; always 0 for the bundle.
    pub mtime_nanos: u32,
}

/// The content of one asset. Range, HEAD, 304, and 416 are handled by the caller.
#[derive(Debug, Clone)]
pub enum AssetBody {
    File(PathBuf),
    Bytes(Cow<'static, [u8]>),
}

impl From<PathBuf> for AssetSource {
    fn from(dir: PathBuf) -> Self {
        AssetSource::Dir(dir)
    }
}

/// Text for the startup log: `embedded` or `dir:<path>`.
impl std::fmt::Display for AssetSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AssetSource::Dir(dir) => write!(f, "dir:{}", dir.display()),
            AssetSource::Pack(_) => f.write_str("embedded"),
        }
    }
}

/// The Desk bundle of this binary (feature `desk-bundle`).
fn bundle() -> Option<&'static Pack> {
    #[cfg(feature = "desk-bundle")]
    return Some(karat_upstream::desk_bundle());
    #[cfg(not(feature = "desk-bundle"))]
    None
}

fn not_found(e: &io::Error) -> bool {
    matches!(
        e.kind(),
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
    )
}

impl AssetSource {
    /// `Dir` if `<assets>/assets.json` exists; otherwise the embedded bundle; a binary without a bundle stays `Dir`
    /// (the Desk page then fails like a bench without `bench build`).
    pub fn select(assets: PathBuf) -> AssetSource {
        if assets.join("assets.json").is_file() {
            return AssetSource::Dir(assets);
        }
        bundle().map_or(AssetSource::Dir(assets), AssetSource::Pack)
    }

    /// The location of `rel` for error messages.
    pub fn locate(&self, rel: &str) -> PathBuf {
        match self {
            AssetSource::Dir(dir) => dir.join(rel),
            AssetSource::Pack(_) => Path::new("bundle:").join(rel),
        }
    }

    /// A path under `dir`; None for `..`, absolute paths, and NUL (the answer is "does not exist").
    fn file(dir: &Path, rel: &str) -> Option<PathBuf> {
        let plain = Path::new(rel)
            .components()
            .all(|c| matches!(c, Component::Normal(_) | Component::CurDir));
        (plain && !rel.is_empty() && !rel.contains('\0')).then(|| dir.join(rel))
    }

    /// The regular file `rel` (symlinks are followed, like nginx `disable_symlinks off`). `Ok(None)` if it does not
    /// exist.
    pub fn stat(&self, rel: &str) -> io::Result<Option<AssetStat>> {
        if let Some(bytes) = brand::asset(rel) {
            return Ok(Some(AssetStat {
                size: bytes.len() as u64,
                mtime: brand::MTIME,
                mtime_nanos: 0,
            }));
        }
        let dir = match self {
            AssetSource::Dir(dir) => dir,
            AssetSource::Pack(pack) => {
                return Ok(pack.stat(rel).map(|e| AssetStat {
                    size: e.size,
                    mtime: e.mtime,
                    mtime_nanos: 0,
                }));
            }
        };
        let Some(path) = Self::file(dir, rel) else {
            return Ok(None);
        };
        let meta = match std::fs::metadata(path) {
            Ok(m) if m.is_file() => m,
            Ok(_) => return Ok(None),
            Err(e) if not_found(&e) => return Ok(None),
            Err(e) => return Err(e),
        };
        let since = meta
            .modified()?
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        Ok(Some(AssetStat {
            size: meta.len(),
            mtime: i64::try_from(since.as_secs()).unwrap_or(i64::MAX),
            mtime_nanos: since.subsec_nanos(),
        }))
    }

    /// The content of `rel` to serve. `Ok(None)` if it does not exist.
    pub fn open(&self, rel: &str) -> io::Result<Option<AssetBody>> {
        if let Some(bytes) = brand::asset(rel) {
            return Ok(Some(AssetBody::Bytes(Cow::Borrowed(bytes))));
        }
        match self {
            AssetSource::Dir(dir) => Ok(self
                .stat(rel)?
                .and_then(|_| Self::file(dir, rel))
                .map(AssetBody::File)),
            AssetSource::Pack(pack) => Ok(pack.read(rel).map(AssetBody::Bytes)),
        }
    }

    /// The content of `rel` in memory. `Ok(None)` if it does not exist.
    pub fn read(&self, rel: &str) -> io::Result<Option<Cow<'static, [u8]>>> {
        if let Some(bytes) = brand::asset(rel) {
            return Ok(Some(Cow::Borrowed(bytes)));
        }
        match self {
            AssetSource::Dir(dir) => {
                let Some(path) = Self::file(dir, rel) else {
                    return Ok(None);
                };
                match std::fs::read(path) {
                    Ok(bytes) => Ok(Some(Cow::Owned(bytes))),
                    Err(e) if not_found(&e) => Ok(None),
                    Err(e) => Err(e),
                }
            }
            AssetSource::Pack(pack) => Ok(pack.read(rel)),
        }
    }

    /// A JSON file (`assets.json`, `assets-rtl.json`). Content that is not JSON = `InvalidData`.
    pub fn json(&self, rel: &str) -> io::Result<Option<Json>> {
        self.read(rel)?
            .map(|bytes| serde_json::from_slice(&bytes).map_err(io::Error::from))
            .transpose()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("karat-assetsrc-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("frappe/dist")).unwrap();
        d
    }

    #[test]
    fn dir_read_stat_and_reject_outside() {
        let d = dir("read");
        std::fs::write(d.join("assets.json"), br#"{"a.bundle.js":"/assets/x"}"#).unwrap();
        std::fs::write(d.join("frappe/dist/a.js"), b"isi").unwrap();
        let src = AssetSource::select(d.clone());
        assert!(matches!(&src, AssetSource::Dir(p) if *p == d));
        assert_eq!(
            src.json("assets.json").unwrap().unwrap()["a.bundle.js"],
            "/assets/x"
        );
        assert_eq!(src.json("assets-rtl.json").unwrap(), None);
        assert_eq!(src.stat("frappe/dist/a.js").unwrap().unwrap().size, 3);
        assert_eq!(
            src.stat("frappe/dist").unwrap(),
            None,
            "a directory is not an asset"
        );
        assert!(matches!(
            src.open("frappe/dist/a.js").unwrap(),
            Some(AssetBody::File(p)) if p == d.join("frappe/dist/a.js")
        ));
        assert!(src.open("frappe/dist/b.js").unwrap().is_none());
        for bad in [
            "../x",
            "/etc/passwd",
            "frappe/../../x",
            "",
            "a\0b",
            "assets.json/x",
        ] {
            assert_eq!(src.stat(bad).unwrap(), None, "{bad:?}");
            assert!(src.read(bad).unwrap().is_none(), "{bad:?}");
        }
        std::fs::write(d.join("assets.json"), b"{").unwrap();
        assert_eq!(
            src.json("assets.json").unwrap_err().kind(),
            io::ErrorKind::UnexpectedEof
        );
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// A directory without `assets.json`: the bundle if the binary has one, otherwise still `Dir`.
    #[test]
    fn select_without_assets_json() {
        let d = dir("kosong");
        let src = AssetSource::select(d.clone());
        assert_eq!(
            matches!(src, AssetSource::Pack(_)),
            cfg!(feature = "desk-bundle")
        );
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// The `Pack` source uses the same kind of package as the frappe package.
    #[test]
    fn pack_read_and_stat() {
        let src = AssetSource::Pack(karat_upstream::frappe_app());
        let body = src.read("hooks.py").unwrap().unwrap();
        let stat = src.stat("hooks.py").unwrap().unwrap();
        assert_eq!(stat.size, body.len() as u64);
        assert_eq!(stat.mtime_nanos, 0);
        assert!(matches!(src.open("hooks.py").unwrap(), Some(AssetBody::Bytes(b)) if b == body));
        assert_eq!(src.stat("../hooks.py").unwrap(), None);
        assert_eq!(src.to_string(), "embedded");
    }
}
