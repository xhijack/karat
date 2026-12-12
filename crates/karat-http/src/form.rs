//! `frappe.local.form_dict` dari request. Port `frappe/app.py:make_form_dict` di atas parser Werkzeug 3.1
//! (`Request.args`, `formparser._parse_urlencoded`, keduanya `urllib.parse.parse_qsl(keep_blank_values=True,
//! errors="werkzeug.url_quote")`).
//!
//! ```text
//! data = request.get_data(as_text=True)
//! if data and request.is_json: args = orjson.loads(data)   # gagal -> DataError "Invalid request body"
//! else: args = {}; args.update(request.args); args.update(request.form)
//! dict -> form_dict = args, pop("_");  list -> form_dict["data"] = args;  lainnya -> "Invalid request arguments"
//! ```
//!
//! `dict.update(MultiDict)` memakai nilai **pertama** tiap key, dan key yang sudah ada tetap di posisinya
//! (urutan sisip dict Python), sama dengan `IndexMap::insert`. Body `multipart/form-data` di-parse
//! [`crate::multipart`] (M4 S10, FR-API-7); bagian ber-`filename` menjadi [`RequestFiles`].

use crate::multipart::{self, FilePart, MAX_FORM_PARTS, MultipartError, parse_options_header};
use axum::body::Bytes;
use karat_core::json::DeepError;
use karat_core::{Ctx, ExcType, FrappeError};
use serde_json::{Map, Value as Json};
use std::collections::HashSet;

/// Mimetype dari `Content-Type`: sebelum `;`, di-trim, huruf kecil.
pub fn mimetype(content_type: Option<&str>) -> String {
    content_type
        .unwrap_or("")
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase()
}

/// `Request.is_json`: `application/json` atau `application/*+json`.
pub fn is_json_mimetype(mt: &str) -> bool {
    mt == "application/json" || (mt.starts_with("application/") && mt.ends_with("+json"))
}

/// `request.files` (bagian multipart ber-`filename`, urutan kiriman), disimpan pipeline di `ctx.ext` (FR-API-7).
#[derive(Debug, Clone, Default)]
pub struct RequestFiles(pub Vec<FilePart>);

impl RequestFiles {
    /// `frappe.request.files[name]` (nilai pertama).
    pub fn get(&self, name: &str) -> Option<&FilePart> {
        self.0.iter().find(|f| f.field.as_deref() == Some(name))
    }
}

/// Penanda `ctx.ext`: `request.form` memuat bagian multipart tanpa parameter `name`, jadi `form_dict` Python punya
/// key `None` (Werkzeug `MultipartDecoder` memberi `Field.name = None`, `dict.update` menerimanya). Key itu tidak
/// masuk `ctx.form_dict` Karat (key JSON selalu string); akibatnya ditiru pipeline: setiap `frappe.call(...,
/// **frappe.form_dict)` gagal `TypeError: keywords must be strings`, dan exception 5xx apa pun lolos ke gunicorn
/// karena `log_error_snapshot` → `SiteContextFilter` → `sanitized_dict` gagal lagi (`secret_kw in None`).
#[derive(Debug, Clone, Copy, Default)]
pub struct FormNoneKey;

/// `frappe.call(fn, **frappe.form_dict)` dan `doc.run_method(method, **frappe.form_dict)`: Python menolak key `None`
/// ([`FormNoneKey`]) dengan `TypeError: keywords must be strings` sebelum fungsi dipanggil; status 500 itu lalu lolos
/// ke gunicorn (`pipeline.rs:respond`). Dipanggil tepat di titik splat upstream.
pub fn splat_form_dict(ctx: &Ctx) -> Result<(), FrappeError> {
    if ctx.ext.get::<FormNoneKey>().is_some() {
        return Err(keywords_must_be_strings());
    }
    Ok(())
}

/// `TypeError: keywords must be strings` (CPython `**kwargs` ber-key bukan string).
pub fn keywords_must_be_strings() -> FrappeError {
    FrappeError::new(ExcType::TypeError, "keywords must be strings")
}

/// Hasil [`make_form_dict_with_files`].
#[derive(Debug, Default)]
pub struct ParsedForm {
    /// `frappe.local.form_dict`.
    pub form_dict: Map<String, Json>,
    /// `request.files`.
    pub files: Vec<FilePart>,
    /// Ada bagian multipart tanpa `name` ([`FormNoneKey`]).
    pub none_key: bool,
}

/// Kegagalan [`make_form_dict_with_files`].
#[derive(Debug)]
pub enum FormError {
    /// Exception Frappe (`frappe.throw`, pesan tertunda).
    Frappe(FrappeError),
    /// `RequestEntityTooLarge` dari parser multipart (`max_form_parts`): halaman 413 Werkzeug.
    TooLarge,
}

impl From<FrappeError> for FormError {
    fn from(e: FrappeError) -> Self {
        FormError::Frappe(e)
    }
}

/// Bangun `form_dict`. Error dikembalikan sebagai exception Frappe yang dilempar `frappe.throw` (pesan
/// tertunda, masuk `_server_messages` saat ditangani). Body multipart: lihat [`make_form_dict_with_files`]
/// (`RequestEntityTooLarge` di sini menjadi `FrappeError` internal; pipeline memakai fungsi itu).
pub fn make_form_dict(
    content_type: Option<&str>,
    query: &str,
    body: &[u8],
) -> Result<Map<String, Json>, FrappeError> {
    match make_form_dict_with_files(content_type, query, &Bytes::copy_from_slice(body)) {
        Ok(parsed) => Ok(parsed.form_dict),
        Err(FormError::Frappe(e)) => Err(e),
        Err(FormError::TooLarge) => Err(FrappeError::internal(MultipartError::TooManyParts)),
    }
}

/// [`make_form_dict`] beserta `request.files`. `args.update(request.form)` untuk `multipart/form-data` memakai
/// parser [`crate::multipart`] (Werkzeug `FormDataParser`, `Request.max_form_parts`).
pub fn make_form_dict_with_files(
    content_type: Option<&str>,
    query: &str,
    body: &Bytes,
) -> Result<ParsedForm, FormError> {
    let mt = mimetype(content_type);
    let mut files = Vec::new();
    let mut none_key = false;
    // request.get_data(as_text=True): UTF-8 dengan errors="replace".
    let data = String::from_utf8_lossy(body);
    let args: Json = if !data.is_empty() && is_json_mimetype(&mt) {
        // orjson.loads: batas kedalaman yyjson 1024, bukan batas rekursi 128 serde_json (RF2-6).
        match karat_core::json::loads_depth_limited(&data) {
            Ok(v) => v,
            Err(DeepError::Syntax(_) | DeepError::TooDeep { .. }) => {
                return Err(FrappeError::throw(ExcType::DataError, "Invalid request body").into());
            }
            Err(DeepError::Thread(e)) => return Err(FrappeError::internal(e).into()),
        }
    } else {
        let mut args = Map::new();
        update_first_wins(&mut args, parse_qsl(query));
        if mt == "multipart/form-data" {
            // `Request._load_form_data`: `parse(stream, self.mimetype, content_length, self.mimetype_params)`.
            let (_, params) = parse_options_header(content_type.unwrap_or(""));
            let form = multipart::parse(&params, body, MAX_FORM_PARTS)
                .map_err(|MultipartError::TooManyParts| FormError::TooLarge)?;
            let mut pairs = Vec::with_capacity(form.fields.len());
            for (name, value) in form.fields {
                match name {
                    Some(name) => pairs.push((name, value)),
                    None => none_key = true,
                }
            }
            update_first_wins(&mut args, pairs);
            files = form.files;
        }
        // `formparser._parse_urlencoded`: `stream.read().decode()` ketat. UnicodeDecodeError (ValueError) ditelan
        // `FormDataParser.parse` (`silent=True`), jadi `request.form` kosong dan hanya query yang tersisa (RF2-5).
        if mt == "application/x-www-form-urlencoded"
            && let Ok(text) = std::str::from_utf8(body)
        {
            update_first_wins(&mut args, parse_qsl(text));
        }
        Json::Object(args)
    };
    match args {
        Json::Object(mut map) => {
            map.shift_remove("_");
            Ok(ParsedForm {
                form_dict: map,
                files,
                none_key,
            })
        }
        Json::Array(items) => {
            let mut map = Map::new();
            map.insert("data".into(), Json::Array(items));
            Ok(ParsedForm {
                form_dict: map,
                files,
                none_key,
            })
        }
        _ => Err(FrappeError::throw(ExcType::ValidationError, "Invalid request arguments").into()),
    }
}

/// `args.update(multidict)`: nilai pertama tiap key dari `pairs`; key lama tetap di posisinya. Linear terhadap
/// jumlah pasangan seperti `parse_qsl` + `MultiDict` Werkzeug (SEC-1): body form bisa sampai 25 MB (jutaan key)
/// dan diproses sebelum sesi, auth, dan CSRF.
fn update_first_wins(args: &mut Map<String, Json>, pairs: Vec<(String, String)>) {
    let mut seen: HashSet<String> = HashSet::with_capacity(pairs.len());
    for (k, v) in pairs {
        if seen.contains(&k) {
            continue;
        }
        seen.insert(k.clone());
        args.insert(k, Json::String(v));
    }
}

/// `urllib.parse.parse_qsl(qs, keep_blank_values=True, errors="werkzeug.url_quote")`.
pub fn parse_qsl(qs: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    if qs.is_empty() {
        return out;
    }
    for part in qs.split('&') {
        if part.is_empty() {
            continue;
        }
        let (name, value) = part.split_once('=').unwrap_or((part, ""));
        out.push((unquote_plus(name), unquote_plus(value)));
    }
    out
}

/// `unquote(s.replace("+", " "), "utf-8", "werkzeug.url_quote")`: byte UTF-8 rusak dikembalikan sebagai `%XX`.
fn unquote_plus(s: &str) -> String {
    let s = s.replace('+', " ");
    if !s.contains('%') {
        return s;
    }
    let bytes = s.as_bytes();
    let mut raw = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(h), Some(l)) = (hex(bytes[i + 1]), hex(bytes[i + 2]))
        {
            raw.push(h * 16 + l);
            i += 3;
            continue;
        }
        raw.push(bytes[i]);
        i += 1;
    }
    let mut out = String::with_capacity(raw.len());
    for chunk in raw.utf8_chunks() {
        out.push_str(chunk.valid());
        for b in chunk.invalid() {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn hex(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use serde_json::json;

    const FORM: Option<&str> = Some("application/x-www-form-urlencoded; charset=UTF-8");

    #[test]
    fn json_eksklusif() {
        let f = make_form_dict(
            Some("application/json"),
            "doctype=User",
            br#"{"doctype":"KT Simple","_":1}"#,
        )
        .unwrap();
        assert_eq!(Json::Object(f), json!({"doctype": "KT Simple"}));
        let f = make_form_dict(Some("application/json"), "doctype=User", b"{}").unwrap();
        assert!(f.is_empty(), "query string diabaikan bila body JSON");
    }

    #[test]
    fn query_lalu_form_form_menang_nilai_pertama() {
        let f = make_form_dict(FORM, "b=1&a=2&a=9&_=123", b"a=3&c=4&c=5&d").unwrap();
        assert_eq!(
            Json::Object(f).to_string(),
            r#"{"b":"1","a":"3","c":"4","d":""}"#
        );
    }

    /// RF2-5: body form dengan byte UTF-8 rusak diabaikan seluruhnya seperti parser silent Werkzeug; query tetap.
    /// Oracle: `doctype=KT+Simple&x=\xff` ke `getdoctype` -> 500 `TypeError: getdoctype() missing ... 'doctype'`.
    #[test]
    fn form_utf8_rusak_diabaikan() {
        let f = make_form_dict(FORM, "q=1", b"doctype=KT+Simple&x=\xff").unwrap();
        assert_eq!(Json::Object(f), json!({"q": "1"}));
        // %ff (bukan byte mentah) tetap valid.
        let f = make_form_dict(FORM, "", b"doctype=KT+Simple&x=%ff").unwrap();
        assert_eq!(Json::Object(f), json!({"doctype": "KT Simple", "x": "%FF"}));
        // Body JSON memakai get_data(as_text=True) dengan errors="replace".
        let f = make_form_dict(Some("application/json"), "", b"{\"a\":\"\xff\"}").unwrap();
        assert_eq!(Json::Object(f), json!({"a": "\u{fffd}"}));
    }

    /// RF2-6: kedalaman body JSON sampai 1024 diterima seperti `orjson.loads`; 1025 `DataError`.
    #[test]
    fn json_dalam_seperti_orjson() {
        let body = |d: usize| format!("{{\"x\":{}{}}}", "[".repeat(d), "]".repeat(d));
        let f = make_form_dict(Some("application/json"), "", body(127).as_bytes()).unwrap();
        assert!(f.contains_key("x"));
        assert!(make_form_dict(Some("application/json"), "", body(1023).as_bytes()).is_ok());
        let e = make_form_dict(Some("application/json"), "", body(1024).as_bytes()).unwrap_err();
        assert_eq!(e.exc, ExcType::DataError);
        assert_eq!(e.message, "Invalid request body");
    }

    #[test]
    fn json_kosong_dan_mimetype_lain() {
        let f = make_form_dict(Some("application/json"), "x=1", b"").unwrap();
        assert_eq!(Json::Object(f), json!({"x": "1"}));
        let f = make_form_dict(Some("text/plain"), "x=1", br#"{"y":2}"#).unwrap();
        assert_eq!(Json::Object(f), json!({"x": "1"}));
        let f = make_form_dict(Some("application/vnd.api+json"), "", br#"{"y":2}"#).unwrap();
        assert_eq!(Json::Object(f), json!({"y": 2}));
    }

    #[test]
    fn json_list_skalar_rusak() {
        let f = make_form_dict(Some("application/json"), "", b"[1,2]").unwrap();
        assert_eq!(Json::Object(f), json!({"data": [1, 2]}));
        let e = make_form_dict(Some("application/json"), "", b"5").unwrap_err();
        assert_eq!(e.exc, ExcType::ValidationError);
        assert_eq!(e.message, "Invalid request arguments");
        let e = make_form_dict(Some("application/json"), "", b"{bad").unwrap_err();
        assert_eq!(e.exc, ExcType::DataError);
        assert_eq!(e.http_status_code(), 417);
        assert!(e.pending_message.is_some());
    }

    #[test]
    fn banyak_key_linear() {
        // SEC-1: `Vec::contains` per pasangan membuat 40.000 key butuh ~8 detik (debug).
        let n = 200_000;
        let body: String = (0..n)
            .map(|i| format!("k{i}=1"))
            .chain(std::iter::once("k0=2".to_owned()))
            .collect::<Vec<_>>()
            .join("&");
        let started = std::time::Instant::now();
        let f = make_form_dict(FORM, "k1=q", body.as_bytes()).unwrap();
        assert!(started.elapsed() < std::time::Duration::from_secs(5));
        assert_eq!(f.len(), n);
        assert_eq!(f["k0"], "1", "nilai pertama menang");
        assert_eq!(f["k1"], "1", "form menimpa query");
        assert_eq!(
            f.keys().next().map(String::as_str),
            Some("k1"),
            "key query tetap di depan"
        );
    }

    #[test]
    fn unquote_seperti_werkzeug() {
        assert_eq!(
            parse_qsl("a=KT+Simple&b=%E2%9C%93&c=%FF%41&d=%2"),
            [
                ("a".to_owned(), "KT Simple".to_owned()),
                ("b".to_owned(), "\u{2713}".to_owned()),
                ("c".to_owned(), "%FFA".to_owned()),
                ("d".to_owned(), "%2".to_owned()),
            ]
        );
    }

    const MP: Option<&str> = Some("multipart/form-data; boundary=B");

    fn mp(parts: &[(&str, &str)]) -> Bytes {
        let mut body = String::new();
        for (head, value) in parts {
            body.push_str(&format!(
                "--B\r\nContent-Disposition: form-data{head}\r\n\r\n{value}\r\n"
            ));
        }
        body.push_str("--B--\r\n");
        Bytes::from(body)
    }

    #[test]
    fn multipart_form_dan_files() {
        // `args.update(request.form)`: field menimpa query, nilai pertama menang; berkas hanya di `request.files`.
        let body = mp(&[
            ("; name=\"file\"; filename=\"a.txt\"", "isi"),
            ("; name=\"doctype\"", "KT Simple"),
            ("; name=\"doctype\"", "lain"),
            ("; name=\"csrf_token\"", "tok"),
            ("; name=\"_\"", "1"),
        ]);
        let p = make_form_dict_with_files(MP, "doctype=User&x=1", &body).unwrap();
        assert_eq!(
            Json::Object(p.form_dict),
            json!({"doctype": "KT Simple", "x": "1", "csrf_token": "tok"})
        );
        assert!(!p.none_key);
        let files = RequestFiles(p.files);
        let f = files.get("file").unwrap();
        assert_eq!(
            (f.filename.as_str(), f.bytes.as_ref()),
            ("a.txt", &b"isi"[..])
        );
        assert!(files.get("doctype").is_none());
    }

    #[test]
    fn multipart_tanpa_name_dan_terlalu_banyak_bagian() {
        let p =
            make_form_dict_with_files(MP, "", &mp(&[("", "v"), ("; name=\"a\"", "1")])).unwrap();
        assert!(p.none_key);
        assert_eq!(Json::Object(p.form_dict), json!({"a": "1"}));
        let many: Vec<(&str, &str)> = vec![("; name=a", "1"); MAX_FORM_PARTS + 1];
        assert!(matches!(
            make_form_dict_with_files(MP, "", &mp(&many)),
            Err(FormError::TooLarge)
        ));
        // `make_form_dict` (tanpa files) memetakan 413 ke galat internal, bukan form kosong.
        assert!(make_form_dict(MP, "", &mp(&many)).is_err());
        // Body kosong dan tanpa boundary: form kosong, query tetap.
        let p =
            make_form_dict_with_files(Some("multipart/form-data"), "q=1", &Bytes::new()).unwrap();
        assert_eq!(Json::Object(p.form_dict), json!({"q": "1"}));
    }
}
