//! Path berkas site: `utils/__init__.py:get_site_path`/`get_files_path`, `utils/file_manager.py:is_safe_path`,
//! `core/doctype/file/utils.py` (`delete_file`, `generate_file_name`, `get_file_name`, `get_safe_file_name`), dan
//! `os.path` POSIX yang dipakai di sana. Path Python relatif terhadap direktori `sites` (cwd proses Frappe,
//! `local.site_path = "./<site>"`), jadi path tampilan (pesan galat) berbentuk `./<site>/public/files/<nama>`;
//! [`SiteFiles::real`] memetakannya ke path nyata di bawah direktori sites Karat.

use karat_core::{Ctx, ExcType, FrappeError, FrappeResult};
use std::io::Write;
use std::path::{Path, PathBuf};

/// Direktori site request ini.
#[derive(Debug, Clone)]
pub struct SiteFiles {
    sites: PathBuf,
    site: String,
}

impl SiteFiles {
    pub fn new(sites: impl Into<PathBuf>, site: impl Into<String>) -> Self {
        Self {
            sites: sites.into(),
            site: site.into(),
        }
    }

    /// Dari `ServerPaths` request (dipasang pipeline dan runner after-commit).
    pub fn of(ctx: &Ctx) -> FrappeResult<Self> {
        let paths = karat_http::ServerPaths::of(ctx).ok_or_else(|| {
            FrappeError::internal("ServerPaths tidak terpasang (berkas site File)")
        })?;
        Ok(Self::new(paths.sites.clone(), ctx.site.name.clone()))
    }

    /// `frappe.get_site_path(*parts)` = `os.path.join("./<site>", *parts)`.
    pub fn site_path(&self, parts: &[&str]) -> String {
        let root = format!("./{}", self.site);
        let mut all: Vec<&str> = vec![&root];
        all.extend_from_slice(parts);
        py_join(&all)
    }

    /// `get_files_path(*parts, is_private=...)`.
    pub fn files_path(&self, parts: &[&str], is_private: bool) -> String {
        let mut all = vec![if is_private { "private" } else { "public" }, "files"];
        all.extend_from_slice(parts);
        self.site_path(&all)
    }

    /// Path nyata untuk path Python (relatif terhadap cwd `sites`).
    pub fn real(&self, p: &str) -> PathBuf {
        if p.starts_with('/') {
            PathBuf::from(p)
        } else {
            self.sites.join(p)
        }
    }

    /// `os.path.abspath(p)` dengan cwd = direktori sites.
    pub fn abspath(&self, p: &str) -> String {
        if p.starts_with('/') {
            normpath(p)
        } else {
            normpath(&format!("{}/{p}", self.sites.display()))
        }
    }

    /// `os.path.realpath(p)` (tidak ketat): symlink bagian yang ada diselesaikan, sisanya ditempel.
    pub fn realpath(&self, p: &str) -> PathBuf {
        let abs = PathBuf::from(self.abspath(p));
        let mut rest: Vec<std::ffi::OsString> = Vec::new();
        let mut cur: &Path = &abs;
        loop {
            if let Ok(c) = std::fs::canonicalize(cur) {
                let mut out = c;
                for part in rest.iter().rev() {
                    out.push(part);
                }
                return out;
            }
            match (cur.parent(), cur.file_name()) {
                (Some(parent), Some(name)) => {
                    rest.push(name.to_owned());
                    cur = parent;
                }
                _ => return abs,
            }
        }
    }

    /// `utils/file_manager.py:is_safe_path(path)`.
    pub fn is_safe_path(&self, path: &str) -> bool {
        if path.starts_with("http://")
            || path.starts_with("https://")
            || path.starts_with("/api/method/")
        {
            return true;
        }
        let basedir = self.abspath(&self.site_path(&[]));
        let matchpath = self.abspath(path);
        commonpath_is(&basedir, &matchpath)
    }

    /// `os.path.exists(path)`.
    pub fn exists(&self, p: &str) -> bool {
        self.real(p).exists()
    }

    /// `core/doctype/file/utils.py:generate_file_name(name, suffix, is_private)`.
    pub fn generate_file_name(
        &self,
        name: &str,
        suffix: Option<&str>,
        is_private: bool,
    ) -> FrappeResult<String> {
        let exists = |n: &str| self.exists(&self.files_path(&[n], is_private));
        if !exists(name) {
            return Ok(name.to_owned());
        }
        let candidate = get_file_name(name, suffix)?;
        if exists(&candidate) {
            return self.generate_file_name(name, None, is_private);
        }
        Ok(candidate)
    }

    /// `core/doctype/file/utils.py:delete_file(path)`: hanya berkas di `public/files` atau `private/files` dengan
    /// nama dasar `path`; berkas yang tidak ada bukan galat.
    pub fn delete_file(&self, ctx: &mut Ctx, path: &str) -> FrappeResult<()> {
        if path.is_empty() {
            return Ok(());
        }
        if path.split('/').any(|p| p == "..") {
            return Err(ctx.throw(
                ExcType::ValidationError,
                format!(
                    "It is risky to delete this file: {path}. Please contact your System Manager."
                ),
            ));
        }
        let (head, tail) = split(path.trim_matches('/'));
        let target = if head == "files" {
            self.site_path(&["public", "files", tail])
        } else {
            self.site_path(&["private", "files", tail])
        };
        let real = self.real(&target);
        if real.exists() {
            std::fs::remove_file(&real).map_err(|e| io_error(&target, &e))?;
        }
        Ok(())
    }

    /// `open(path, "wb+")`, `write`, `os.fsync`.
    pub fn write(&self, p: &str, bytes: &[u8]) -> FrappeResult<()> {
        let real = self.real(p);
        let mut f = std::fs::File::create(&real).map_err(|e| io_error(p, &e))?;
        f.write_all(bytes).map_err(|e| io_error(p, &e))?;
        f.sync_all().map_err(|e| io_error(p, &e))?;
        Ok(())
    }

    /// `open(path, "rb").read()`.
    pub fn read(&self, p: &str) -> std::io::Result<Vec<u8>> {
        std::fs::read(self.real(p))
    }
}

/// Galat IO Python (`FileNotFoundError: [Errno 2] No such file or directory: '<path>'`, dst.).
///
/// Path ber-NUL: CPython menolaknya sebelum syscall dengan `ValueError: embedded null byte` tanpa path (`open()`,
/// `os.unlink`, `Path.read_bytes`; mis. frappe/handler.py:upload_file `temp_path.open("wb")` dengan filename
/// multipart ber-NUL yang diloloskan Werkzeug dan `get_safe_file_name`; review G2 C-7).
pub fn io_error(path: &str, e: &std::io::Error) -> FrappeError {
    if path.contains('\0') {
        return FrappeError::new(ExcType::ValueError, "embedded null byte");
    }
    let exc = match e.kind() {
        std::io::ErrorKind::NotFound => ExcType::FileNotFoundError,
        std::io::ErrorKind::AlreadyExists => ExcType::FileExistsError,
        _ => ExcType::OSError,
    };
    let errno = e.raw_os_error().unwrap_or(0);
    let text = match e.kind() {
        std::io::ErrorKind::NotFound => "No such file or directory".to_owned(),
        std::io::ErrorKind::PermissionDenied => "Permission denied".to_owned(),
        std::io::ErrorKind::IsADirectory => "Is a directory".to_owned(),
        _ => e.to_string(),
    };
    FrappeError::new(exc, format!("[Errno {errno}] {text}: '{path}'"))
}

/// `os.path.join(*parts)` POSIX.
pub fn py_join(parts: &[&str]) -> String {
    let mut out = String::new();
    for (i, p) in parts.iter().enumerate() {
        if i == 0 || p.starts_with('/') {
            out = (*p).to_owned();
        } else if out.is_empty() || out.ends_with('/') {
            out.push_str(p);
        } else {
            out.push('/');
            out.push_str(p);
        }
    }
    out
}

/// `os.path.split(p)` POSIX: `(head, tail)`; garis miring di akhir `head` dibuang kecuali seluruhnya garis miring.
pub fn split(p: &str) -> (&str, &str) {
    let i = p.rfind('/').map_or(0, |i| i + 1);
    let (head, tail) = p.split_at(i);
    let trimmed = head.trim_end_matches('/');
    (if trimmed.is_empty() { head } else { trimmed }, tail)
}

/// `posixpath.normpath(p)`.
pub fn normpath(p: &str) -> String {
    if p.is_empty() {
        return ".".to_owned();
    }
    let initial = if p.starts_with("//") && !p.starts_with("///") {
        2
    } else if p.starts_with('/') {
        1
    } else {
        0
    };
    let mut comps: Vec<&str> = Vec::new();
    for c in p.split('/') {
        if c.is_empty() || c == "." {
            continue;
        }
        if c != ".." || (initial == 0 && comps.is_empty()) || comps.last() == Some(&"..") {
            comps.push(c);
        } else if !comps.is_empty() {
            comps.pop();
        }
    }
    let body = comps.join("/");
    let out = format!("{}{body}", "/".repeat(initial));
    if out.is_empty() { ".".to_owned() } else { out }
}

/// `os.path.commonpath((base, path)) == base` untuk dua path absolut yang sudah dinormalkan.
pub fn commonpath_is(base: &str, path: &str) -> bool {
    let comps = |s: &str| -> Vec<String> {
        s.split('/')
            .filter(|c| !c.is_empty() && *c != ".")
            .map(str::to_owned)
            .collect()
    };
    let b = comps(base);
    let p = comps(path);
    p.len() >= b.len() && p[..b.len()] == b[..]
}

/// `os.path.splitext(p)` POSIX.
pub fn splitext(p: &str) -> (&str, &str) {
    crate::file::mime::splitext(p)
}

/// `core/doctype/file/utils.py:get_file_name(fname, optional_suffix)`: `{partial}{suffix}{extn}`, suffix acak
/// `frappe.generate_hash(length=6)` bila kosong.
pub fn get_file_name(fname: &str, suffix: Option<&str>) -> FrappeResult<String> {
    let (partial, extn) = splitext(fname);
    let suffix = match suffix.filter(|s| !s.is_empty()) {
        Some(s) => s.to_owned(),
        None => karat_core::random::generate_hash(6).map_err(FrappeError::internal)?,
    };
    Ok(format!("{partial}{suffix}{extn}"))
}

/// `core/doctype/file/utils.py:get_safe_file_name`: `re.sub(r"[/\\%?#]", "_", file_name)`.
pub fn get_safe_file_name(name: &str) -> String {
    name.chars()
        .map(|c| {
            if matches!(c, '/' | '\\' | '%' | '?' | '#') {
                '_'
            } else {
                c
            }
        })
        .collect()
}

/// `str(pathlib.Path(p))`: komponen `.` dan garis miring ganda dibuang.
pub fn pathlib_str(p: &str) -> String {
    let abs = p.starts_with('/');
    let comps: Vec<&str> = p
        .split('/')
        .filter(|c| !c.is_empty() && *c != ".")
        .collect();
    let body = comps.join("/");
    match (abs, body.is_empty()) {
        (true, _) => format!("/{body}"),
        (false, true) => ".".to_owned(),
        (false, false) => body,
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn io_error_path_nul_valueerror_tanpa_path() {
        let nul = std::fs::File::create("./s/public/files/.temp-a\0b.txt").unwrap_err();
        let e = io_error("./s/public/files/.temp-a\0b.txt", &nul);
        assert_eq!(e.exc, ExcType::ValueError);
        assert_eq!(e.message, "embedded null byte");
        let nf = std::io::Error::from(std::io::ErrorKind::NotFound);
        let e = io_error("./s/x.txt", &nf);
        assert_eq!(e.exc, ExcType::FileNotFoundError);
        assert_eq!(
            e.message,
            "[Errno 0] No such file or directory: './s/x.txt'"
        );
    }

    #[test]
    fn os_path_posix() {
        assert_eq!(
            py_join(&["./s", "public", "files", "a.txt"]),
            "./s/public/files/a.txt"
        );
        assert_eq!(
            py_join(&["./s", "public", "files", "", "x"]),
            "./s/public/files/x"
        );
        assert_eq!(py_join(&["./s", "files", "/etc/passwd"]), "/etc/passwd");
        assert_eq!(normpath("/a/./b/../c//d/"), "/a/c/d");
        assert_eq!(normpath("//a/b"), "//a/b");
        assert_eq!(normpath("/../a"), "/a");
        assert_eq!(split("private/files/x.txt"), ("private/files", "x.txt"));
        assert_eq!(split("files/x"), ("files", "x"));
        assert_eq!(split("x"), ("", "x"));
        assert!(commonpath_is("/a/b", "/a/b/c"));
        assert!(commonpath_is("/a/b", "/a/b"));
        assert!(!commonpath_is("/a/b", "/a/bc"));
        assert_eq!(pathlib_str("./s/private/files/x"), "s/private/files/x");
        assert_eq!(get_safe_file_name("a/b\\c%d?e#f.txt"), "a_b_c_d_e_f.txt");
        assert_eq!(
            get_file_name("a.tar.gz", Some("123")).unwrap(),
            "a.tar123.gz"
        );
        assert_eq!(get_file_name(".bashrc", Some("x")).unwrap(), ".bashrcx");
    }

    #[test]
    fn safe_path_dan_nama_bebas_konflik() {
        let dir = std::env::temp_dir().join(format!("karat-s10-store-{}", std::process::id()));
        let site = dir.join("s1/public/files");
        std::fs::create_dir_all(&site).unwrap();
        let sf = SiteFiles::new(&dir, "s1");
        assert!(sf.is_safe_path("./s1/public/files/a.txt"));
        assert!(sf.is_safe_path("./s1/public/files/../../s1/x"));
        assert!(!sf.is_safe_path("./s1/public/files/../../../etc/passwd"));
        assert!(!sf.is_safe_path("/etc/passwd"));
        assert!(sf.is_safe_path("https://x/y"));
        assert_eq!(
            sf.generate_file_name("a.txt", Some("abc"), false).unwrap(),
            "a.txt"
        );
        sf.write(&sf.files_path(&["a.txt"], false), b"x").unwrap();
        assert_eq!(
            sf.generate_file_name("a.txt", Some("abc"), false).unwrap(),
            "aabc.txt"
        );
        sf.write(&sf.files_path(&["aabc.txt"], false), b"x")
            .unwrap();
        let random = sf.generate_file_name("a.txt", Some("abc"), false).unwrap();
        assert!(
            random.len() == "a.txt".len() + 6 && random != "aabc.txt",
            "{random}"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
