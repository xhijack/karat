//! Path `expect_same`/`capture`: `status`, `headers.<nama>`, `cookies[.<nama>]`, `raw`,
//! `body[.<path JSON>]`, `error_shape[.<path>]` (bentuk error ADR 0002, `normalize::error_shape`),
//! serta untuk HTML `/desk`: `boot[.<path JSON>]` (objek `frappe.boot` ternormalisasi) dan
//! `shell` (HTML dengan boot diganti `<BOOT>`), lihat `normalize::desk_boot`. Langkah ber-`realtime` (H4, M4-D1)
//! menambah akar `realtime[.<path JSON>]`: daftar event socket yang dikumpulkan (`runner::RealtimeOutput`).
//!
//! Segmen JSON: `.key`, `[0]`, `["key.dengan.titik"]`, plus `$keys` (daftar key berurutan)
//! dan `$len` (panjang array/objek/string). `[*]` (semua elemen array atau nilai objek) hanya
//! untuk `unordered`/`unordered_keys`, lihat [`ExpectPath::get_all_mut`].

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
    ErrorShape,
    Realtime,
}

impl Root {
    /// Key dokumen respons (lihat `normalize::build_doc`).
    pub fn key(self) -> &'static str {
        match self {
            Root::Status => "status",
            Root::Headers => "headers",
            Root::Cookies => "cookies",
            Root::Body => "body",
            Root::Raw => "raw",
            Root::Boot => "boot",
            Root::Shell => "shell",
            Root::ErrorShape => "error_shape",
            Root::Realtime => "realtime",
        }
    }

    /// Akar yang isinya berasal dari body respons (tidak ada pada langkah `HEAD`).
    pub fn is_body(self) -> bool {
        matches!(self, Root::Body | Root::Raw | Root::Boot | Root::Shell)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Seg {
    Key(String),
    Index(usize),
    /// `[*]`: semua elemen array atau semua nilai objek.
    All,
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
    #[error(
        "akar tidak dikenal `{0}` (status, headers, cookies, body, raw, error_shape, boot, shell, realtime)"
    )]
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
            "error_shape" => Root::ErrorShape,
            "realtime" => Root::Realtime,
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

    /// Path memuat `[*]`.
    pub fn has_wildcard(&self) -> bool {
        self.segs.contains(&Seg::All)
    }

    /// Path memuat `$keys`/`$len` (nilai turunan, bukan lokasi di dokumen).
    pub fn is_derived(&self) -> bool {
        self.segs.iter().any(|s| matches!(s, Seg::Keys | Seg::Len))
    }

    /// `other` berada di dalam path ini (atau sama), dengan `[*]` cocok untuk indeks atau key
    /// apa pun. Dipakai untuk melewati cek pergeseran timestamp di bawah path `unordered`.
    pub fn covers(&self, other: &ExpectPath) -> bool {
        self.root == other.root
            && self.segs.len() <= other.segs.len()
            && self.segs.iter().zip(&other.segs).all(|(s, o)| {
                s == o || (*s == Seg::All && matches!(o, Seg::Index(_) | Seg::Key(_)))
            })
    }

    /// Ambil nilai dari dokumen respons; `None` bila path tidak ada. `[*]` tidak didukung di sini
    /// (ditolak validasi untuk `expect_same`/`capture`).
    pub fn extract(&self, doc: &Value) -> Option<Value> {
        let mut cur = doc.get(self.root.key())?;
        let mut segs = self.segs.iter().peekable();
        while let Some(seg) = segs.next() {
            match seg {
                Seg::Key(k) => cur = cur.get(k.as_str())?,
                Seg::Index(i) => cur = cur.get(*i)?,
                Seg::All => return None,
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

    /// Semua nilai mutable yang cocok dengan path (untuk `unordered`/`unordered_keys`); `[*]`
    /// bercabang ke setiap elemen array atau nilai objek. Kosong bila path tidak ada.
    /// `$keys`/`$len` tidak berlaku.
    pub fn get_all_mut<'a>(&self, doc: &'a mut Value) -> Vec<&'a mut Value> {
        let mut out = Vec::new();
        if let Some(root) = doc.get_mut(self.root.key()) {
            collect_mut(root, &self.segs, &mut out);
        }
        out
    }
}

fn collect_mut<'a>(v: &'a mut Value, segs: &[Seg], out: &mut Vec<&'a mut Value>) {
    let Some((first, rest)) = segs.split_first() else {
        out.push(v);
        return;
    };
    match first {
        Seg::Key(k) => {
            if let Some(x) = v.get_mut(k.as_str()) {
                collect_mut(x, rest, out);
            }
        }
        Seg::Index(i) => {
            if let Some(x) = v.get_mut(*i) {
                collect_mut(x, rest, out);
            }
        }
        Seg::All => match v {
            Value::Array(a) => a.iter_mut().for_each(|x| collect_mut(x, rest, out)),
            Value::Object(o) => o.values_mut().for_each(|x| collect_mut(x, rest, out)),
            _ => {}
        },
        Seg::Keys | Seg::Len => {}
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
        } else if let Some(rest) = s.strip_prefix("[*]") {
            segs.push(Seg::All);
            s = rest;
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
    fn get_all_mut_reaches_array() {
        let mut d = doc();
        let p = ExpectPath::parse("headers.set-cookie").unwrap();
        let mut all = p.get_all_mut(&mut d);
        assert_eq!(all.len(), 1);
        all[0].as_array_mut().unwrap().reverse();
        assert_eq!(p.extract(&d), Some(json!(["b=2", "a=1"])));
        assert!(
            ExpectPath::parse("body.nope")
                .unwrap()
                .get_all_mut(&mut d)
                .is_empty()
        );
    }

    #[test]
    fn wildcard_branches_over_arrays_and_objects() {
        let mut d = json!({"body": {
            "data": [{"b": 1, "a": 2}, {"d": 3}, 5],
            "m": {"x": {"k": [2, 1]}, "y": {"k": [4, 3]}}
        }});
        let p = ExpectPath::parse("body.data[*]").unwrap();
        assert!(p.has_wildcard() && !p.is_derived());
        assert_eq!(p.segs, [Seg::Key("data".into()), Seg::All]);
        assert_eq!(p.get_all_mut(&mut d).len(), 3);
        let p = ExpectPath::parse("body.m[*].k").unwrap();
        for v in p.get_all_mut(&mut d) {
            v.as_array_mut().unwrap().reverse();
        }
        assert_eq!(
            d["body"]["m"],
            json!({"x": {"k": [1, 2]}, "y": {"k": [3, 4]}})
        );
        // extract tidak mendukung [*] (validasi menolaknya untuk expect_same/capture).
        assert_eq!(p.extract(&d), None);
        assert!(ExpectPath::parse("body.a.$keys").unwrap().is_derived());
    }

    #[test]
    fn covers_uses_segments_not_text() {
        let p = |t: &str| ExpectPath::parse(t).unwrap();
        assert!(p("body.a").covers(&p("body.a[0].x")));
        assert!(p("body.a").covers(&p("body.a")));
        // Prefiks teks bukan prefiks path.
        assert!(!p("body.a").covers(&p("body.ab")));
        assert!(!p("body.a.b").covers(&p("body.a")));
        assert!(p("body.rows[*].t").covers(&p("body.rows[3].t")));
        assert!(!p("body.rows[*].t").covers(&p("body.rows[3].u")));
        assert!(!p("boot.a").covers(&p("body.a")));
    }

    #[test]
    fn error_shape_root_and_body_roots() {
        let d = json!({"error_shape": {"status": 404, "error_keys": ["type"]}});
        let p = ExpectPath::parse("error_shape.error_keys").unwrap();
        assert_eq!(p.root, Root::ErrorShape);
        assert_eq!(p.extract(&d), Some(json!(["type"])));
        assert!(Root::Raw.is_body() && Root::Shell.is_body() && Root::Boot.is_body());
        assert!(!Root::ErrorShape.is_body() && !Root::Headers.is_body());
        // `$keys` untuk errors[0] v2.
        let d = json!({"body": {"errors": [{"type": "X", "exception": "<EXC>"}]}});
        assert_eq!(
            ExpectPath::parse("body.errors[0].$keys")
                .unwrap()
                .extract(&d),
            Some(json!(["type", "exception"]))
        );
    }
}
