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
//! (urutan sisip dict Python), sama dengan `IndexMap::insert`.

use karat_core::json::DeepError;
use karat_core::{ExcType, FrappeError};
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

/// Bangun `form_dict`. Error dikembalikan sebagai exception Frappe yang dilempar `frappe.throw` (pesan
/// tertunda, masuk `_server_messages` saat ditangani).
pub fn make_form_dict(
    content_type: Option<&str>,
    query: &str,
    body: &[u8],
) -> Result<Map<String, Json>, FrappeError> {
    let mt = mimetype(content_type);
    // request.get_data(as_text=True): UTF-8 dengan errors="replace".
    let data = String::from_utf8_lossy(body);
    let args: Json = if !data.is_empty() && is_json_mimetype(&mt) {
        // orjson.loads: batas kedalaman yyjson 1024, bukan batas rekursi 128 serde_json (RF2-6).
        match karat_core::json::loads_depth_limited(&data) {
            Ok(v) => v,
            Err(DeepError::Syntax(_) | DeepError::TooDeep { .. }) => {
                return Err(FrappeError::throw(
                    ExcType::DataError,
                    "Invalid request body",
                ));
            }
            Err(DeepError::Thread(e)) => return Err(FrappeError::internal(e)),
        }
    } else {
        let mut args = Map::new();
        update_first_wins(&mut args, parse_qsl(query));
        if mt == "multipart/form-data" && !body.is_empty() {
            // STUB S-HTTP-03: parser multipart belum ada (upload FR-API-7, M4).
            return Err(FrappeError::not_implemented("multipart/form-data"));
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
            Ok(map)
        }
        Json::Array(items) => {
            let mut map = Map::new();
            map.insert("data".into(), Json::Array(items));
            Ok(map)
        }
        _ => Err(FrappeError::throw(
            ExcType::ValidationError,
            "Invalid request arguments",
        )),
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
}
