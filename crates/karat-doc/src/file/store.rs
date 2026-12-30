//! Site file paths: `utils/__init__.py:get_site_path`/`get_files_path`, `utils/file_manager.py:is_safe_path`,
//! `core/doctype/file/utils.py` (`delete_file`, `generate_file_name`, `get_file_name`, `get_safe_file_name`), and
//! the POSIX `os.path` used there. Python paths are relative to the `sites` directory (cwd of the Frappe process,
//! `local.site_path = "./<site>"`), so a display path (error message) has the form `./<site>/public/files/<name>`;
//! [`SiteFiles::real`] maps it to the real path under Karat's sites directory.

use karat_core::{Ctx, ExcType, FrappeError, FrappeResult};
use std::io::Write;
use std::path::PathBuf;

/// Site directory of this request.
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

    /// From the request's `ServerPaths` (set by the pipeline and the after-commit runner).
    pub fn of(ctx: &Ctx) -> FrappeResult<Self> {
        let paths = karat_http::ServerPaths::of(ctx).ok_or_else(|| {
            FrappeError::internal("ServerPaths is not installed (File site files)")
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

    /// Real path for a Python path (relative to the cwd `sites`).
    pub fn real(&self, p: &str) -> PathBuf {
        if p.starts_with('/') {
            PathBuf::from(p)
        } else {
            self.sites.join(p)
        }
    }

    /// `os.path.abspath(p)` with cwd = the sites directory.
    pub fn abspath(&self, p: &str) -> String {
        if p.starts_with('/') {
            normpath(p)
        } else {
            normpath(&format!("{}/{p}", self.sites.display()))
        }
    }

    /// `os.path.realpath(p)` (not strict): symlinks of the existing part are resolved, the rest is appended.
    pub fn realpath(&self, p: &str) -> PathBuf {
        let abs = PathBuf::from(self.abspath(p));
        let mut names = abs.iter();
        let mut out = PathBuf::new();
        for name in names.by_ref() {
            out.push(name);
            match out.canonicalize() {
                Ok(real) => out = real,
                // After a component that does not exist, nothing more can be resolved.
                Err(_) => break,
            }
        }
        out.extend(names);
        out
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

    /// `core/doctype/file/utils.py:delete_file(path)`: only files in `public/files` or `private/files` with the
    /// base name of `path`; a file that does not exist is not an error.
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

/// Python IO error (`FileNotFoundError: [Errno 2] No such file or directory: '<path>'`, etc.).
///
/// A path with NUL: CPython rejects it before the syscall with `ValueError: embedded null byte` without a path
/// (`open()`, `os.unlink`, `Path.read_bytes`; e.g. frappe/handler.py:upload_file `temp_path.open("wb")` with a
/// multipart filename that contains NUL, which Werkzeug and `get_safe_file_name` let through; review G2 C-7).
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

/// POSIX `os.path.split(p)`: `(head, tail)`; slashes at the end of `head` are dropped unless it is all slashes.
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

/// `os.path.commonpath((base, path)) == base` for two absolute paths that are already normalised.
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

/// `core/doctype/file/utils.py:get_file_name(fname, optional_suffix)`: `{partial}{suffix}{extn}`, random suffix
/// `frappe.generate_hash(length=6)` when empty.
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

/// `str(pathlib.Path(p))`: `.` components and double slashes are dropped.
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
    fn io_error_nul_path_valueerror_without_path() {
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

    /// `os.path.realpath`: the existing part is resolved, from the first component that does not exist on it is
    /// appended as is.
    #[test]
    fn realpath_from_the_front() {
        let dir = std::env::temp_dir().join(format!("karat-realpath-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("s1/public/files/a")).unwrap();
        let dir = dir.canonicalize().unwrap();
        let files = dir.join("s1/public/files");
        std::fs::write(files.join("a/x.txt"), "x").unwrap();
        std::os::unix::fs::symlink("a", files.join("tautan")).unwrap();
        std::os::unix::fs::symlink("hilang", files.join("putus")).unwrap();
        std::os::unix::fs::symlink("putar", files.join("putar")).unwrap();
        let sf = SiteFiles::new(&dir, "s1");
        for (path, expected) in [
            ("", ""),
            ("a/x.txt", "a/x.txt"),
            ("tautan", "a"),
            ("tautan/x.txt", "a/x.txt"),
            ("tautan/b/c", "a/b/c"),
            ("tautan/../a", "a"),
            ("putus", "putus"),
            ("putus/tautan/x", "putus/tautan/x"),
            ("putar/x", "putar/x"),
            ("a/x.txt/y", "a/x.txt/y"),
            ("b/../tautan/x.txt", "a/x.txt"),
            ("b/tautan/x.txt", "b/tautan/x.txt"),
        ] {
            let found = sf.realpath(&sf.files_path(&[path], false));
            let expected = files.join(expected);
            assert_eq!(found, expected, "{path}");
            assert_eq!(found, from_the_back(&sf, path), "{path}");
        }
        assert_eq!(sf.realpath("/"), PathBuf::from("/"));

        let start = std::time::Instant::now();
        let long = "a/".repeat(1_000_000);
        let found = sf.realpath(&sf.files_path(&[&long], false));
        assert!(found.starts_with(files.join("a/a")));
        assert!(start.elapsed().as_secs() < 5, "{:?}", start.elapsed());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// For comparison: the longest prefix that can be resolved, searched from the end.
    fn from_the_back(sf: &SiteFiles, path: &str) -> PathBuf {
        let abs = PathBuf::from(sf.abspath(&sf.files_path(&[path], false)));
        let found = abs.ancestors().find_map(|prefix| {
            let rest = abs.strip_prefix(prefix).unwrap();
            let real = prefix.canonicalize().ok()?;
            Some(real.components().chain(rest.components()).collect())
        });
        found.unwrap_or(abs)
    }

    #[test]
    fn safe_path_and_conflict_free_name() {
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
