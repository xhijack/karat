//! Tables and algorithm of the Python 3.14 module `mimetypes` in the oracle image
//! (`mimetypes.MimeTypes.guess_type`, `guess_file_type`, `_guess_file_type`, `guess_all_extensions`,
//! `guess_extension`, `genericpath._splitext`, `urllib.parse.urlparse`), used by the File controller
//! (`file.py:File.set_file_type`, `save_file`), `upload_file` (`ALLOWED_MIMETYPES`), and the server of private
//! files (S11, through `karat_doc::file::mime`).
//!
//! The table contents depend on the container (`/etc/mime.types`, files.md J17): `py_mimetypes.json` is generated
//! by `gen_py_mimetypes.py` in the Python of the oracle backend container (read only). A new image means generating
//! it again. `types_map_inv` is used as is because the order of extensions per type decides `guess_extension`
//! (`.exe` -> `application/x-msdos-program` -> `.com`) and its keys are not lowercased (`guess_all_extensions`
//! lowercases the query, so a type with capitals such as `chemical/x-molconn-Z` never has an extension).

use karat_core::{ExcType, FrappeError, FrappeResult};
use serde_json::{Map, Value as Json};
use std::collections::HashMap;
use std::sync::LazyLock;

/// The `mimetypes._db` data (strict) from the oracle container.
const DATA: &str = include_str!("py_mimetypes.json");

#[derive(Debug, Default)]
struct Tables {
    suffix_map: HashMap<String, String>,
    encodings_map: HashMap<String, String>,
    types_map: HashMap<String, String>,
    types_map_inv: HashMap<String, Vec<String>>,
}

fn str_map(root: &Map<String, Json>, key: &str) -> Result<HashMap<String, String>, String> {
    let Some(Json::Object(m)) = root.get(key) else {
        return Err(format!("{key}: not an object"));
    };
    m.iter()
        .map(|(k, v)| match v {
            Json::String(s) => Ok((k.clone(), s.clone())),
            other => Err(format!("{key}.{k}: not a string: {other}")),
        })
        .collect()
}

fn load() -> Result<Tables, String> {
    let root: Map<String, Json> = serde_json::from_str(DATA).map_err(|e| e.to_string())?;
    let Some(Json::Object(inv)) = root.get("types_map_inv") else {
        return Err("types_map_inv: not an object".into());
    };
    let mut types_map_inv = HashMap::with_capacity(inv.len());
    for (k, v) in inv {
        let Json::Array(items) = v else {
            return Err(format!("types_map_inv.{k}: not a list"));
        };
        let exts = items
            .iter()
            .map(|i| {
                i.as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| format!("{k}: {i}"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        types_map_inv.insert(k.clone(), exts);
    }
    Ok(Tables {
        suffix_map: str_map(&root, "suffix_map")?,
        encodings_map: str_map(&root, "encodings_map")?,
        types_map: str_map(&root, "types_map")?,
        types_map_inv,
    })
}

static TABLES: LazyLock<Result<Tables, String>> = LazyLock::new(load);

fn tables() -> FrappeResult<&'static Tables> {
    TABLES
        .as_ref()
        .map_err(|e| FrappeError::internal(format!("py_mimetypes.json: {e}")))
}

/// `genericpath._splitext(p, "/", None, ".")` (`posixpath.splitext`): the extension from the last dot after the
/// last `/`, dots at the start of the name are ignored.
pub fn splitext(p: &str) -> (&str, &str) {
    let sep = p.rfind('/').map_or(0, |i| i + 1);
    if let Some(dot) = p.rfind('.')
        && dot >= sep
        && p[sep..dot].bytes().any(|b| b != b'.')
    {
        return (&p[..dot], &p[dot..]);
    }
    (p, "")
}

/// `_guess_file_type(path, strict=True, posixpath.splitext)`.
fn guess_file_type(t: &Tables, path: &str) -> (Option<String>, Option<String>) {
    let (base, ext) = splitext(path);
    let mut base = base.to_owned();
    let mut ext = ext.to_owned();
    while let Some(sub) = t.suffix_map.get(&ext.to_lowercase()) {
        let joined = format!("{base}{sub}");
        let (b, e) = splitext(&joined);
        (base, ext) = (b.to_owned(), e.to_owned());
    }
    // `encodings_map` is case-sensitive.
    let encoding = match t.encodings_map.get(&ext) {
        Some(enc) => {
            let (_, e) = splitext(&base);
            ext = e.to_owned();
            Some(enc.clone())
        }
        None => None,
    };
    (t.types_map.get(&ext.to_lowercase()).cloned(), encoding)
}

/// `_WHATWG_C0_CONTROL_OR_SPACE`.
fn c0_or_space(c: char) -> bool {
    c <= ' '
}

/// `scheme_chars` (`urllib.parse`).
fn scheme_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.')
}

/// `urllib.parse.uses_params`.
const USES_PARAMS: [&str; 16] = [
    "", "ftp", "hdl", "prospero", "http", "imap", "https", "shttp", "rtsp", "rtsps", "rtspu",
    "sip", "sips", "mms", "sftp", "tel",
];

/// `urlparse(url)`: `(scheme, path)`.
fn urlparse(url: &str) -> FrappeResult<(String, String)> {
    let url: String = url
        .trim_start_matches(c0_or_space)
        .chars()
        .filter(|c| !matches!(c, '\t' | '\r' | '\n'))
        .collect();
    let mut scheme = String::new();
    let mut rest: &str = &url;
    if let Some(i) = url.find(':')
        && i > 0
        && url.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
        && url[..i].chars().all(scheme_char)
    {
        scheme = url[..i].to_lowercase();
        rest = &url[i + 1..];
    }
    if let Some(after) = rest.strip_prefix("//") {
        // `_splitnetloc(url, 2)`: the netloc ends at the first `/`, `?`, or `#`.
        let end = after.find(['/', '?', '#']).unwrap_or(after.len());
        let netloc = &after[..end];
        if netloc.contains('[') != netloc.contains(']') {
            return Err(FrappeError::new(ExcType::ValueError, "Invalid IPv6 URL"));
        }
        rest = &after[end..];
    }
    let mut path = rest;
    if let Some(i) = path.find('#') {
        path = &path[..i];
    }
    if let Some(i) = path.find('?') {
        path = &path[..i];
    }
    let mut path = path.to_owned();
    if USES_PARAMS.contains(&scheme.as_str()) && path.contains(';') {
        // `_splitparams`: the `;` after the last `/`, or the first `;` when there is no `/`.
        let cut = match path.rfind('/') {
            Some(slash) => path[slash..].find(';').map(|i| slash + i),
            None => path.find(';'),
        };
        if let Some(i) = cut {
            path.truncate(i);
        }
    }
    Ok((scheme, path))
}

/// `mimetypes.guess_type(url)` (strict): `(type, encoding)`.
pub fn guess_type(url: &str) -> FrappeResult<(Option<String>, Option<String>)> {
    let t = tables()?;
    let (scheme, path) = urlparse(url)?;
    if scheme.chars().count() <= 1 {
        return Ok(guess_file_type(t, url));
    }
    if scheme == "data" {
        let Some(comma) = path.find(',') else {
            return Ok((None, None));
        };
        let head = &path[..comma];
        let typ = match head.find(';') {
            Some(semi) => &head[..semi],
            None => head,
        };
        let typ = if typ.contains('=') || !typ.contains('/') {
            "text/plain"
        } else {
            typ
        };
        return Ok((Some(typ.to_owned()), None));
    }
    Ok(guess_file_type(t, &path))
}

/// `mimetypes.guess_type(url)[0]`.
pub fn guess_mimetype(url: &str) -> FrappeResult<Option<String>> {
    Ok(guess_type(url)?.0)
}

/// `mimetypes.guess_extension(type)` (strict): the first extension of `types_map_inv[type.lower()]`.
pub fn guess_extension(typ: &str) -> FrappeResult<Option<String>> {
    let t = tables()?;
    Ok(t.types_map_inv
        .get(&typ.to_lowercase())
        .and_then(|exts| exts.first())
        .cloned())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    type Golden<'a> = (&'a str, Option<&'a str>, Option<&'a str>, Option<&'a str>);

    /// Golden from Python 3.14.8 in the oracle container (`mimetypes.guess_type`, `guess_extension`).
    #[test]
    fn matches_python_oracle() {
        let cases: &[Golden] = &[
            ("a.txt", Some("text/plain"), None, Some(".txt")),
            ("X.PNG", Some("image/png"), None, Some(".png")),
            (
                "a.tar.gz",
                Some("application/x-tar"),
                Some("gzip"),
                Some(".tar"),
            ),
            ("x.gz", None, Some("gzip"), None),
            ("x.svgz", Some("image/svg+xml"), Some("gzip"), Some(".svg")),
            (
                "x.tgz",
                Some("application/x-tar"),
                Some("gzip"),
                Some(".tar"),
            ),
            (
                "x.TGZ",
                Some("application/x-tar"),
                Some("gzip"),
                Some(".tar"),
            ),
            ("ab:cd.png", Some("image/png"), None, Some(".png")),
            ("c:x.png", Some("image/png"), None, Some(".png")),
            ("x.", None, None, None),
            ("noext", None, None, None),
            (".bashrc", None, None, None),
            ("..png", None, None, None),
            ("a.b/c", None, None, None),
            ("dir.d/file", None, None, None),
            (
                "y.exe",
                Some("application/x-msdos-program"),
                None,
                Some(".com"),
            ),
            (
                "research-m4 sp+\u{e9}%#?.txt",
                Some("text/plain"),
                None,
                Some(".txt"),
            ),
            ("r.pdf", Some("application/pdf"), None, Some(".pdf")),
            ("f.json", Some("application/json"), None, Some(".json")),
            (
                "doc.DOCX",
                Some("application/vnd.openxmlformats-officedocument.wordprocessingml.document"),
                None,
                Some(".docx"),
            ),
            ("a.Z", None, Some("compress"), None),
            ("a.z", None, None, None),
            (
                "a.tar.Z",
                Some("application/x-tar"),
                Some("compress"),
                Some(".tar"),
            ),
            (
                "data:image/png;base64,xx",
                Some("image/png"),
                None,
                Some(".png"),
            ),
            ("data:,x", Some("text/plain"), None, Some(".txt")),
            (
                "data:text/html;charset=x,1",
                Some("text/html"),
                None,
                Some(".html"),
            ),
            ("data:abc", None, None, None),
            (
                "http://x/y.png?q=1.jpg",
                Some("image/png"),
                None,
                Some(".png"),
            ),
            (
                "https://h/p.csv#f.txt",
                Some("text/csv"),
                None,
                Some(".csv"),
            ),
            ("x.htm", Some("text/html"), None, Some(".html")),
            ("a.jpeg", Some("image/jpeg"), None, Some(".jpg")),
            ("a.JPG", Some("image/jpeg"), None, Some(".jpg")),
            ("q.txt?x.png", Some("image/png"), None, Some(".png")),
            ("q.txt#y.png", Some("image/png"), None, Some(".png")),
            ("..x", None, None, None),
            ("a..b", Some("chemical/x-molconn-Z"), None, None),
            ("/files/a b.txt", Some("text/plain"), None, Some(".txt")),
            ("mailto:x@y.png", Some("image/png"), None, Some(".png")),
            ("x.wiz", Some("application/msword"), None, Some(".doc")),
            (
                "x.tar.bz2",
                Some("application/x-tar"),
                Some("bzip2"),
                Some(".tar"),
            ),
            ("x.br", None, Some("br"), None),
            ("x.mjs", Some("text/javascript"), None, Some(".js")),
            (
                "x.svg.gz",
                Some("image/svg+xml"),
                Some("gzip"),
                Some(".svg"),
            ),
            (
                "x.ico",
                Some("image/vnd.microsoft.icon"),
                None,
                Some(".ico"),
            ),
            ("x.zip", Some("application/zip"), None, Some(".zip")),
        ];
        for (name, typ, enc, ext) in cases {
            let (t, e) = guess_type(name).unwrap();
            assert_eq!((t.as_deref(), e.as_deref()), (*typ, *enc), "{name}");
            let got_ext = match &t {
                Some(t) => guess_extension(t).unwrap(),
                None => None,
            };
            assert_eq!(got_ext.as_deref(), *ext, "{name}");
        }
        for (typ, ext) in [
            ("IMAGE/PNG", Some(".png")),
            ("application/octet-stream", Some(".bin")),
            ("nope/none", None),
            ("image/svg+xml", Some(".svg")),
        ] {
            assert_eq!(guess_extension(typ).unwrap().as_deref(), ext, "{typ}");
        }
    }

    #[test]
    fn splitext_posix() {
        assert_eq!(splitext("a.tar.gz"), ("a.tar", ".gz"));
        assert_eq!(splitext(".bashrc"), (".bashrc", ""));
        assert_eq!(splitext("..x.y"), ("..x", ".y"));
        assert_eq!(splitext("a.b/c"), ("a.b/c", ""));
        assert_eq!(splitext("a/.b"), ("a/.b", ""));
        assert_eq!(splitext("x."), ("x", "."));
    }
}
