//! Path `expect_same`/`capture`: `status`, `headers.<nama>`, `cookies[.<nama>]`, `raw`,
//! `body[.<path JSON>]`, serta untuk HTML `/desk`: `boot[.<path JSON>]` (objek `frappe.boot`
//! ternormalisasi) dan `shell` (HTML dengan boot diganti `<BOOT>`), lihat `normalize::desk_boot`.
//!
//! Segmen JSON: `.key`, `[0]`, `["key.dengan.titik"]`, plus `$keys` (daftar key berurutan)
//! dan `$len` (panjang array/objek/string).

use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Root {
    Status,
    Headers,
    Cookies,
    Body,
    Raw,
    Boot,
    Shell,
}

impl Root {
    /// Key dokumen respons (lihat `normalize::Doc`).
    pub fn key(self) -> &'static str {
        match self {
            Root::Status => "status",
            Root::Headers => "headers",
            Root::Cookies => "cookies",
            Root::Body => "body",
            Root::Raw => "raw",
            Root::Boot => "boot",
            Root::Shell => "shell",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Seg {
    Key(String),
    Index(usize),
    Keys,
    Len,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExpectPath {
    pub text: String,
    pub root: Root,
    pub segs: Vec<Seg>,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum PathError {
    #[error("akar tidak dikenal `{0}` (status, headers, cookies, body, raw, boot, shell)")]
    Root(String),
    #[error("segmen kosong")]
    Empty,
    #[error("indeks tidak valid `{0}`")]
    Index(String),
    #[error("kurung tidak ditutup")]
    Unclosed,
    #[error("`{0}` tidak punya sub-path")]
    NoChildren(&'static str),
    #[error("headers butuh nama header, mis. headers.content-type")]
    HeaderName,
}

impl ExpectPath {
    pub fn parse(text: &str) -> Result<Self, PathError> {
        let end = text.find(['.', '[']).unwrap_or(text.len());
        let root = match &text[..end] {
            "status" => Root::Status,
            "headers" => Root::Headers,
            "cookies" => Root::Cookies,
            "body" => Root::Body,
            "raw" => Root::Raw,
            "boot" => Root::Boot,
            "shell" => Root::Shell,
            other => return Err(PathError::Root(other.to_owned())),
        };
        let segs = parse_segs(&text[end..])?;
        match root {
            Root::Status | Root::Raw | Root::Shell if !segs.is_empty() => {
                return Err(PathError::NoChildren(root.key()));
            }
            Root::Headers if !matches!(segs.first(), Some(Seg::Key(_))) => {
                return Err(PathError::HeaderName);
            }
            _ => {}
        }
        let segs = if root == Root::Headers {
            segs.into_iter()
                .enumerate()
                .map(|(i, s)| match s {
                    Seg::Key(k) if i == 0 => Seg::Key(k.to_ascii_lowercase()),
                    other => other,
                })
                .collect()
        } else {
            segs
        };
        Ok(Self {
            text: text.to_owned(),
            root,
            segs,
        })
    }

    /// Ambil nilai dari dokumen respons; `None` bila path tidak ada.
    pub fn extract(&self, doc: &Value) -> Option<Value> {
        let mut cur = doc.get(self.root.key())?;
        let mut segs = self.segs.iter().peekable();
        while let Some(seg) = segs.next() {
            match seg {
                Seg::Key(k) => cur = cur.get(k.as_str())?,
                Seg::Index(i) => cur = cur.get(*i)?,
                Seg::Keys => {
                    let keys = cur.as_object()?.keys().cloned().map(Value::String);
                    return if segs.peek().is_none() {
                        Some(Value::Array(keys.collect()))
                    } else {
                        None
                    };
                }
                Seg::Len => {
                    let n = match cur {
                        Value::Array(a) => a.len(),
                        Value::Object(o) => o.len(),
                        Value::String(s) => s.chars().count(),
                        _ => return None,
                    };
                    return if segs.peek().is_none() {
                        Some(Value::from(n))
                    } else {
                        None
                    };
                }
            }
        }
        Some(cur.clone())
    }

    /// Nilai mutable di path (untuk mengurutkan array `unordered`). `$keys`/`$len` tidak berlaku.
    pub fn get_mut<'a>(&self, doc: &'a mut Value) -> Option<&'a mut Value> {
        let mut cur = doc.get_mut(self.root.key())?;
        for seg in &self.segs {
            cur = match seg {
                Seg::Key(k) => cur.get_mut(k.as_str())?,
                Seg::Index(i) => cur.get_mut(*i)?,
                Seg::Keys | Seg::Len => return None,
            };
        }
        Some(cur)
    }
}

fn parse_segs(mut s: &str) -> Result<Vec<Seg>, PathError> {
    let mut segs = Vec::new();
    while !s.is_empty() {
        if let Some(rest) = s.strip_prefix('.') {
            let end = rest.find(['.', '[']).unwrap_or(rest.len());
            let key = &rest[..end];
            segs.push(match key {
                "" => return Err(PathError::Empty),
                "$keys" => Seg::Keys,
                "$len" => Seg::Len,
                k => Seg::Key(k.to_owned()),
            });
            s = &rest[end..];
        } else if let Some(rest) = s.strip_prefix("[\"") {
            let end = rest.find("\"]").ok_or(PathError::Unclosed)?;
            segs.push(Seg::Key(rest[..end].to_owned()));
            s = &rest[end + 2..];
        } else if let Some(rest) = s.strip_prefix('[') {
            let end = rest.find(']').ok_or(PathError::Unclosed)?;
            let idx = rest[..end]
                .parse()
                .map_err(|_| PathError::Index(rest[..end].to_owned()))?;
            segs.push(Seg::Index(idx));
            s = &rest[end + 1..];
        } else {
            return Err(PathError::Empty);
        }
    }
    Ok(segs)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use serde_json::json;

    fn doc() -> Value {
        json!({
            "status": 200,
            "headers": {"set-cookie": ["a=1", "b=2"], "content-type": ["application/json"]},
            "body": {"docs": [{"name": "x", "qty": 3}], "a.b": {"c": 1}, "message": "[]"},
            "raw": "{}",
            "cookies": {"sid": "<SID>"}
        })
    }

    #[test]
    fn parse_and_extract() {
        let d = doc();
        let p = |t: &str| ExpectPath::parse(t).unwrap().extract(&d);
        assert_eq!(p("status"), Some(json!(200)));
        assert_eq!(p("headers.Content-Type"), Some(json!(["application/json"])));
        assert_eq!(p("body.docs[0].qty"), Some(json!(3)));
        assert_eq!(p("body[\"a.b\"].c"), Some(json!(1)));
        assert_eq!(p("body.docs[0].$keys"), Some(json!(["name", "qty"])));
        assert_eq!(p("body.docs.$len"), Some(json!(1)));
        assert_eq!(p("cookies.sid"), Some(json!("<SID>")));
        assert_eq!(p("body.docs[1]"), None);
        assert_eq!(p("body.nope"), None);
    }

    #[test]
    fn parse_errors() {
        assert_eq!(
            ExpectPath::parse("bodyx"),
            Err(PathError::Root("bodyx".into()))
        );
        assert_eq!(ExpectPath::parse("body..a"), Err(PathError::Empty));
        assert_eq!(
            ExpectPath::parse("body[x]"),
            Err(PathError::Index("x".into()))
        );
        assert_eq!(ExpectPath::parse("body[1"), Err(PathError::Unclosed));
        assert_eq!(
            ExpectPath::parse("status.x"),
            Err(PathError::NoChildren("status"))
        );
        assert_eq!(ExpectPath::parse("headers"), Err(PathError::HeaderName));
        assert_eq!(
            ExpectPath::parse("shell.x"),
            Err(PathError::NoChildren("shell"))
        );
        assert_eq!(
            ExpectPath::parse("boot.user.can_read").unwrap().root,
            Root::Boot
        );
    }

    #[test]
    fn get_mut_reaches_array() {
        let mut d = doc();
        let p = ExpectPath::parse("headers.set-cookie").unwrap();
        let arr = p.get_mut(&mut d).unwrap().as_array_mut().unwrap();
        arr.reverse();
        assert_eq!(p.extract(&d), Some(json!(["b=2", "a=1"])));
    }
}
