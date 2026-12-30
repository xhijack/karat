//! `frappe.local.form_dict` from the request. Port of `frappe/app.py:make_form_dict` on top of the Werkzeug 3.1 parsers
//! (`Request.args`, `formparser._parse_urlencoded`, both `urllib.parse.parse_qsl(keep_blank_values=True,
//! errors="werkzeug.url_quote")`).
//!
//! ```text
//! data = request.get_data(as_text=True)
//! if data and request.is_json: args = orjson.loads(data)   # fails -> DataError "Invalid request body"
//! else: args = {}; args.update(request.args); args.update(request.form)
//! dict -> form_dict = args, pop("_");  list -> form_dict["data"] = args;  others -> "Invalid request arguments"
//! ```
//!
//! `dict.update(MultiDict)` uses the **first** value of each key, and a key that already exists keeps its position
//! (insertion order of a Python dict), same as `IndexMap::insert`. A `multipart/form-data` body is parsed by
//! [`crate::multipart`] (M4 S10, FR-API-7); parts with a `filename` become [`RequestFiles`].

use crate::multipart::{self, FilePart, MAX_FORM_PARTS, MultipartError, parse_options_header};
use axum::body::Bytes;
use karat_core::json::DeepError;
use karat_core::limits::FORM_PAIRS;
use karat_core::{Ctx, ExcType, FrappeError};
use serde_json::{Map, Value as Json};
use std::collections::HashSet;

/// The mimetype from `Content-Type`: before `;`, trimmed, lowercase.
pub fn mimetype(content_type: Option<&str>) -> String {
    content_type
        .unwrap_or("")
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase()
}

/// `Request.is_json`: `application/json` or `application/*+json`.
pub fn is_json_mimetype(mt: &str) -> bool {
    mt == "application/json" || (mt.starts_with("application/") && mt.ends_with("+json"))
}

/// `request.files` (multipart parts with a `filename`, in the order sent), stored by the pipeline in `ctx.ext`
/// (FR-API-7).
#[derive(Debug, Clone, Default)]
pub struct RequestFiles(pub Vec<FilePart>);

impl RequestFiles {
    /// `frappe.request.files[name]` (the first value).
    pub fn get(&self, name: &str) -> Option<&FilePart> {
        self.0.iter().find(|f| f.field.as_deref() == Some(name))
    }
}

/// Marker in `ctx.ext`: `request.form` contains a multipart part without the parameter `name`, so the Python
/// `form_dict` has the key `None` (Werkzeug's `MultipartDecoder` gives `Field.name = None`, `dict.update` accepts it).
/// That key does not go into Karat's `ctx.form_dict` (JSON keys are always strings); the pipeline replicates its
/// consequences: every `frappe.call(..., **frappe.form_dict)` fails with `TypeError: keywords must be strings`, and any
/// 5xx exception escapes to gunicorn because `log_error_snapshot` → `SiteContextFilter` → `sanitized_dict` fails again
/// (`secret_kw in None`).
#[derive(Debug, Clone, Copy, Default)]
pub struct FormNoneKey;

/// `frappe.call(fn, **frappe.form_dict)` and `doc.run_method(method, **frappe.form_dict)`: Python rejects the key
/// `None` ([`FormNoneKey`]) with `TypeError: keywords must be strings` before the function is called; that status 500
/// then escapes to gunicorn (`pipeline.rs:respond`). Called exactly at the upstream splat points.
pub fn splat_form_dict(ctx: &Ctx) -> Result<(), FrappeError> {
    if ctx.ext.get::<FormNoneKey>().is_some() {
        return Err(keywords_must_be_strings());
    }
    Ok(())
}

/// `TypeError: keywords must be strings` (CPython `**kwargs` with a key that is not a string).
pub fn keywords_must_be_strings() -> FrappeError {
    FrappeError::new(ExcType::TypeError, "keywords must be strings")
}

/// Estimated weight of the JSON values ([`karat_core::limits::JSON_VALUES`]) built from `text`: a request body, with
/// its arguments that hold JSON text and are parsed only by the handler (`doc` in `savedocs`). Punctuation inside
/// strings is counted too, also when written as `%XX` or `\u00XX`, and urlencoded pairs count like an array.
pub fn json_weight(text: &[u8]) -> usize {
    const OBJECT: u8 = karat_core::json::OBJECT_WEIGHT as u8;
    const ARRAY: u8 = karat_core::json::ARRAY_WEIGHT as u8;
    // Every body > 16 KiB goes through here, so the loop has no branches and no overflow checks so that it is
    // vectorised; the total of one chunk (at most 32 * OBJECT) fits in u8.
    const CHUNK: usize = 32;
    let pick = |on: bool, weight: u8| u8::from(on).wrapping_neg() & weight;
    let plain = |b: u8| {
        pick(b == b'{', OBJECT) | pick((b == b'[') | (b == b'&'), ARRAY) | pick(b == b',', 1)
    };
    // `%7B`, `%5B`, `%2C`, and the last three characters of `\u007b`, `\u005b`, `\u002c`. `&` only has a meaning in
    // urlencoded, so only `%26`: `026` is in every date of the year 2026.
    let escaped = |p: u8, h: u8, l: u8| {
        let low = l | 0x20;
        let object = (h == b'7') & (low == b'b');
        let array = (h == b'5') & (low == b'b');
        let comma = (h == b'2') & (low == b'c');
        let weight = pick(object, OBJECT) | pick(array, ARRAY) | pick(comma, 1);
        let pair = (p == b'%') & (h == b'2') & (l == b'6');
        pick((p == b'%') | (p == b'0'), weight) | pick(pair, ARRAY)
    };
    let mut weight = 0;
    for chunk in text.chunks(CHUNK) {
        weight += usize::from(chunk.iter().fold(0u8, |n, &b| n.wrapping_add(plain(b))));
    }
    let (high, low) = (text.get(1..).unwrap_or(&[]), text.get(2..).unwrap_or(&[]));
    let chunks = text
        .chunks(CHUNK)
        .zip(high.chunks(CHUNK))
        .zip(low.chunks(CHUNK));
    for ((p, h), l) in chunks {
        let triples = p.iter().zip(h).zip(l);
        let sum = triples.fold(0u8, |n, ((&p, &h), &l)| n.wrapping_add(escaped(p, h, l)));
        weight += usize::from(sum);
    }
    weight
}

/// The weight of a body that waits for its allowance ([`json_weight`]). A JSON body (`json`) that will certainly be
/// rejected for its size is rejected here, so that it does not join the queue.
pub fn body_weight(body: &[u8], json: bool) -> Result<usize, FormError> {
    let weight = json_weight(body);
    let queues = weight > karat_core::limits::PLAIN_JSON_VALUES;
    if json && queues && karat_core::json::too_large(&String::from_utf8_lossy(body)) {
        return Err(FormError::TooLarge);
    }
    Ok(weight)
}

/// The result of [`make_form_dict_with_files`].
#[derive(Debug, Default)]
pub struct ParsedForm {
    /// `frappe.local.form_dict`.
    pub form_dict: Map<String, Json>,
    /// `request.files`.
    pub files: Vec<FilePart>,
    /// There is a multipart part without `name` ([`FormNoneKey`]).
    pub none_key: bool,
}

/// A failure of [`make_form_dict_with_files`].
#[derive(Debug)]
pub enum FormError {
    /// A Frappe exception (`frappe.throw`, deferred message).
    Frappe(FrappeError),
    /// `RequestEntityTooLarge` from the multipart parser (`max_form_parts`): the Werkzeug 413 page. Also used for a
    /// body that exceeds Karat's size limit (`karat_core::limits`, DEV-82).
    TooLarge,
}

impl From<FrappeError> for FormError {
    fn from(e: FrappeError) -> Self {
        FormError::Frappe(e)
    }
}

/// Build `form_dict`. An error is returned as the Frappe exception that `frappe.throw` raises (deferred
/// message, goes into `_server_messages` when handled). Multipart bodies: see [`make_form_dict_with_files`]
/// (`RequestEntityTooLarge` becomes an internal `FrappeError` here; the pipeline uses that function).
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

/// [`make_form_dict`] with `request.files`. `args.update(request.form)` for `multipart/form-data` uses the
/// parser [`crate::multipart`] (Werkzeug `FormDataParser`, `Request.max_form_parts`).
pub fn make_form_dict_with_files(
    content_type: Option<&str>,
    query: &str,
    body: &Bytes,
) -> Result<ParsedForm, FormError> {
    let mt = mimetype(content_type);
    let mut files = Vec::new();
    let mut none_key = false;
    let args: Json = if !body.is_empty() && is_json_mimetype(&mt) {
        // request.get_data(as_text=True): UTF-8 with errors="replace".
        let data = String::from_utf8_lossy(body);
        // orjson.loads: yyjson's depth limit of 1024, not serde_json's recursion limit of 128 (RF2-6).
        match karat_core::json::loads_depth_limited(&data) {
            Ok(v) => v,
            Err(DeepError::TooLarge { .. }) => return Err(FormError::TooLarge),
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
                .map_err(|_: MultipartError| FormError::TooLarge)?;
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
        // `formparser._parse_urlencoded`: strict `stream.read().decode()`. A UnicodeDecodeError (ValueError) is
        // swallowed by `FormDataParser.parse` (`silent=True`), so `request.form` is empty and only the query is left
        // (RF2-5).
        if mt == "application/x-www-form-urlencoded"
            && let Ok(text) = std::str::from_utf8(body)
        {
            if text.split('&').filter(|part| !part.is_empty()).count() > FORM_PAIRS {
                return Err(FormError::TooLarge);
            }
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

/// `args.update(multidict)`: the first value of each key from `pairs`; an old key keeps its position. Linear in the
/// number of pairs like Werkzeug's `parse_qsl` + `MultiDict` (SEC-1): a form body can be up to 25 MB (millions of keys)
/// and is processed before session, auth, and CSRF.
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

/// `unquote(s.replace("+", " "), "utf-8", "werkzeug.url_quote")`: broken UTF-8 bytes are returned as `%XX`.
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
    fn json_is_exclusive() {
        let f = make_form_dict(
            Some("application/json"),
            "doctype=User",
            br#"{"doctype":"KT Simple","_":1}"#,
        )
        .unwrap();
        assert_eq!(Json::Object(f), json!({"doctype": "KT Simple"}));
        let f = make_form_dict(Some("application/json"), "doctype=User", b"{}").unwrap();
        assert!(f.is_empty(), "query string ignored when the body is JSON");
    }

    #[test]
    fn query_then_form_form_wins_first_value() {
        let f = make_form_dict(FORM, "b=1&a=2&a=9&_=123", b"a=3&c=4&c=5&d").unwrap();
        assert_eq!(
            Json::Object(f).to_string(),
            r#"{"b":"1","a":"3","c":"4","d":""}"#
        );
    }

    /// RF2-5: a form body with broken UTF-8 bytes is ignored entirely, like Werkzeug's silent parser; the query stays.
    /// Oracle: `doctype=KT+Simple&x=\xff` to `getdoctype` -> 500 `TypeError: getdoctype() missing ... 'doctype'`.
    #[test]
    fn invalid_utf8_form_ignored() {
        let f = make_form_dict(FORM, "q=1", b"doctype=KT+Simple&x=\xff").unwrap();
        assert_eq!(Json::Object(f), json!({"q": "1"}));
        // %ff (not a raw byte) is still valid.
        let f = make_form_dict(FORM, "", b"doctype=KT+Simple&x=%ff").unwrap();
        assert_eq!(Json::Object(f), json!({"doctype": "KT Simple", "x": "%FF"}));
        // A JSON body uses get_data(as_text=True) with errors="replace".
        let f = make_form_dict(Some("application/json"), "", b"{\"a\":\"\xff\"}").unwrap();
        assert_eq!(Json::Object(f), json!({"a": "\u{fffd}"}));
    }

    /// RF2-6: a JSON body depth of up to 1024 is accepted like `orjson.loads`; 1025 gives `DataError`.
    #[test]
    fn deep_json_matches_orjson() {
        let body = |d: usize| format!("{{\"x\":{}{}}}", "[".repeat(d), "]".repeat(d));
        let f = make_form_dict(Some("application/json"), "", body(127).as_bytes()).unwrap();
        assert!(f.contains_key("x"));
        assert!(make_form_dict(Some("application/json"), "", body(1023).as_bytes()).is_ok());
        let e = make_form_dict(Some("application/json"), "", body(1024).as_bytes()).unwrap_err();
        assert_eq!(e.exc, ExcType::DataError);
        assert_eq!(e.message, "Invalid request body");
    }

    /// The weight estimate covers the body and the JSON text in its arguments, with punctuation written directly, as
    /// `%XX`, or as a JSON escape.
    #[test]
    fn json_weight_estimate() {
        assert_eq!(json_weight(b"a=1"), 0);
        assert_eq!(json_weight(br#"{"a":[1,2,{}]}"#), 6 + 3 + 2 + 6);
        let doc = "doc=%5B%7b%22a%22%3A1%7D%2C2%5D&cmd=x";
        assert_eq!(json_weight(doc.as_bytes()), 3 + 6 + 1 + 3);
        assert_eq!(json_weight(br#"{"doc":"[{\"a\":1},2]"}"#), 6 + 3 + 6 + 1);
        let escaped = br#"{"doc":"\u005B\u007b\"a\":1\u007D\u002C2]"}"#;
        assert_eq!(json_weight(escaped), 6 + 3 + 6 + 1);
        assert_eq!(json_weight(b"%5"), 0);
        let dates = br#"{"a":"2026-12-26","b":"2026-02-26 02:26:00"}"#;
        assert_eq!(json_weight(dates), 6 + 1);
        // At every position relative to the chunk boundary.
        for n in 0..70 {
            let text = format!("{}%7B%5b%2C%26{{[,&007b005B002c2026%7%5", "x".repeat(n));
            assert_eq!(json_weight(text.as_bytes()), 3 * (6 + 3 + 1) + 2 * 3);
        }
        assert_eq!(json_weight("{".repeat(1000).as_bytes()), 6000);
        assert_eq!(json_weight("%7B".repeat(1000).as_bytes()), 6000);
    }

    /// A JSON body that will certainly be rejected does not get to queue for its allowance; other bodies are only
    /// weighed.
    #[test]
    fn too_large_json_rejected_while_weighing() {
        let max = karat_core::limits::JSON_VALUES;
        let list = |n: usize| format!("[0{}]", ",0".repeat(n)).into_bytes();
        assert_eq!(body_weight(&list(max - 3), true).unwrap(), max);
        assert!(matches!(
            body_weight(&list(max - 2), true),
            Err(FormError::TooLarge)
        ));
        assert_eq!(body_weight(&list(max - 2), false).unwrap(), max + 1);
        // Punctuation inside strings is weighed, but is not a value.
        let text = format!("{{\"x\":\"{}\"}}", ",".repeat(max));
        assert_eq!(body_weight(text.as_bytes(), true).unwrap(), max + 6);
        // Indentation limit.
        let deep = format!(
            "{}0{}{}",
            "[".repeat(1000),
            ",0".repeat(60_000),
            "]".repeat(1000)
        );
        assert!(matches!(
            body_weight(deep.as_bytes(), true),
            Err(FormError::TooLarge)
        ));
    }

    /// Body size limit (DEV-82): exactly at the limit is accepted, one more is 413.
    #[test]
    fn body_over_limit_413() {
        let send = |ct: &str, body: String| {
            make_form_dict_with_files(Some(ct), "", &Bytes::from(body)).map(|p| p.form_dict.len())
        };
        let form = "application/x-www-form-urlencoded";
        // An empty part (`&&`) is not a pair.
        let ok = send(form, format!("&&{}", "a=1&".repeat(FORM_PAIRS)));
        assert!(matches!(ok, Ok(1)));
        let over = send(form, "a&".repeat(FORM_PAIRS + 1));
        assert!(matches!(over, Err(FormError::TooLarge)));
        // The outermost object and its list count too; the rest are scalars.
        let max = karat_core::limits::JSON_VALUES;
        let json = |n: usize| format!("{{\"a\":[0{}]}}", ",0".repeat(n));
        assert!(matches!(send("application/json", json(max - 9)), Ok(1)));
        let over = send("application/json", json(max - 8));
        assert!(matches!(over, Err(FormError::TooLarge)));
    }

    #[test]
    fn empty_json_and_other_mimetypes() {
        let f = make_form_dict(Some("application/json"), "x=1", b"").unwrap();
        assert_eq!(Json::Object(f), json!({"x": "1"}));
        let f = make_form_dict(Some("text/plain"), "x=1", br#"{"y":2}"#).unwrap();
        assert_eq!(Json::Object(f), json!({"x": "1"}));
        let f = make_form_dict(Some("application/vnd.api+json"), "", br#"{"y":2}"#).unwrap();
        assert_eq!(Json::Object(f), json!({"y": 2}));
    }

    #[test]
    fn json_list_scalar_malformed() {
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
    fn many_keys_linear() {
        // SEC-1: `Vec::contains` per pair makes 40,000 keys take ~8 seconds (debug). Exactly at the DEV-82 limit.
        let n = FORM_PAIRS - 1;
        let body: String = (0..n)
            .map(|i| format!("k{i}=1"))
            .chain(std::iter::once("k0=2".to_owned()))
            .collect::<Vec<_>>()
            .join("&");
        let started = std::time::Instant::now();
        let f = make_form_dict(FORM, "k1=q", body.as_bytes()).unwrap();
        assert!(started.elapsed() < std::time::Duration::from_secs(5));
        assert_eq!(f.len(), n);
        assert_eq!(f["k0"], "1", "the first value wins");
        assert_eq!(f["k1"], "1", "the form overrides the query");
        assert_eq!(
            f.keys().next().map(String::as_str),
            Some("k1"),
            "query keys stay in front"
        );
    }

    #[test]
    fn unquote_matches_werkzeug() {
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
    fn multipart_form_and_files() {
        // `args.update(request.form)`: a field overrides the query, the first value wins; files are only in
        // `request.files`.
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
    fn multipart_without_name_and_too_many_parts() {
        let p =
            make_form_dict_with_files(MP, "", &mp(&[("", "v"), ("; name=\"a\"", "1")])).unwrap();
        assert!(p.none_key);
        assert_eq!(Json::Object(p.form_dict), json!({"a": "1"}));
        let many: Vec<(&str, &str)> = vec![("; name=a", "1"); MAX_FORM_PARTS + 1];
        assert!(matches!(
            make_form_dict_with_files(MP, "", &mp(&many)),
            Err(FormError::TooLarge)
        ));
        // `make_form_dict` (without files) maps 413 to an internal error, not to an empty form.
        assert!(make_form_dict(MP, "", &mp(&many)).is_err());
        // Empty body and no boundary: empty form, the query stays.
        let p =
            make_form_dict_with_files(Some("multipart/form-data"), "q=1", &Bytes::new()).unwrap();
        assert_eq!(Json::Object(p.form_dict), json!({"q": "1"}));
    }
}
