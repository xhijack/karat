//! A raw email becomes JSON that can be compared between two sides: the root `mail` of a step with `expect_mail`
//! (docs/difftest.md) and the column `message` of Email Queue.
//!
//! [`parse`] decodes the headers (RFC 2047) and the content; [`mask`] covers the values that always differ per
//! send. `capture` reads the result of `parse`, before `mask`.

use crate::path::{ExpectPath, Seg};
use crate::timeutil::{now_unix, parse_http_date};
use regex::{Captures, Regex};
use serde_json::{Map, Value, json};
use std::sync::LazyLock;

/// Limit on nested multiparts; below it a part is read as text.
const MAX_DEPTH: usize = 20;
/// Largest difference (seconds) between the `Date` header and the harness clock; anything further away is not
/// masked.
const DATE_SLACK: f64 = 3600.0;
/// Number of lines without CRLF; only present when needed.
const BARE_NEWLINES: &str = "bare_newlines";
/// Fields of one email in the root `mail`; `envelope` is added by the reader of the sink's record.
pub const FIELDS: [&str; 7] = [
    "envelope",
    "headers",
    "structure",
    "text",
    "html",
    "attachments",
    BARE_NEWLINES,
];

/// `mail[i].bare_newlines`: the only `mail` path that may be empty on both sides, so it does not count as content.
pub fn is_bare_newlines(path: &ExpectPath) -> bool {
    matches!(path.segs.as_slice(), [_, Seg::Key(field)] if field == BARE_NEWLINES)
}

/// One message: `headers` (name → value, original order), `structure` (type and headers of every part), `text` and
/// `html` (the first part of that type), and `attachments` (the other parts, with their content).
pub fn parse(raw: &str) -> Value {
    let unix = raw.replace("\r\n", "\n");
    let mut leaves = Vec::new();
    let (headers, mut structure) = part(&unix, 0, &mut leaves);
    if let Some(root) = structure.as_object_mut() {
        root.shift_remove("headers");
    }
    let mut out = json!({
        "headers": headers, "structure": structure, "text": null, "html": null, "attachments": [],
    });
    for leaf in leaves {
        let slot = match leaf.kind.as_str() {
            "text/plain" => "text",
            "text/html" => "html",
            _ => "",
        };
        if !slot.is_empty() && !leaf.attached && out[slot].is_null() {
            out[slot] = Value::String(leaf.content);
        } else if let Some(list) = out["attachments"].as_array_mut() {
            list.push(
                json!({"filename": leaf.filename, "type": leaf.kind, "content": leaf.content}),
            );
        }
    }
    // SMTP requires CRLF; a line that ends in only LF (or CR) is a mistake of the sender.
    let bare =
        unix.matches('\n').count() - raw.matches("\r\n").count() + unix.matches('\r').count();
    if bare > 0 && raw.contains("\r\n") {
        out[BARE_NEWLINES] = json!(bare);
    }
    out
}

struct Leaf {
    kind: String,
    filename: Option<String>,
    attached: bool,
    content: String,
}

/// Headers and structure of one part; its leaves are added to `leaves`.
fn part(raw: &str, depth: usize, leaves: &mut Vec<Leaf>) -> (Map<String, Value>, Value) {
    let (headers, body) = head(raw);
    let get = |name: &str| {
        let found = headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name));
        found.and_then(|(_, v)| v.as_str()).unwrap_or_default()
    };
    let (kind, params) = parameters(get("Content-Type"));
    let kind = if kind.is_empty() {
        "text/plain".to_owned()
    } else {
        kind
    };
    let mut node = json!({"type": kind, "headers": headers});
    let boundary = params.get("boundary").filter(|b| !b.is_empty());
    if let Some(boundary) = boundary.filter(|_| kind.starts_with("multipart/") && depth < MAX_DEPTH)
    {
        let (parts, closed) = split(body, boundary);
        let parts = parts.into_iter().map(|p| part(p, depth + 1, leaves).1);
        node["parts"] = parts.collect();
        if !closed {
            node["closed"] = json!(false);
        }
        return (headers, node);
    }
    let (disposition, attrs) = parameters(get("Content-Disposition"));
    leaves.push(Leaf {
        filename: attrs.get("filename").or(params.get("name")).cloned(),
        attached: disposition == "attachment",
        content: decode(
            body,
            get("Content-Transfer-Encoding"),
            params.get("charset"),
        ),
        kind,
    });
    (headers, node)
}

/// Headers up to the first empty line, then the content. Continuation lines are joined, duplicate names are
/// numbered.
fn head(raw: &str) -> (Map<String, Value>, &str) {
    let mut fields: Vec<(String, String)> = Vec::new();
    let mut rest = raw;
    while !rest.is_empty() {
        let (line, next) = rest.split_once('\n').unwrap_or((rest, ""));
        rest = next;
        if line.is_empty() {
            break;
        }
        match (line.starts_with([' ', '\t']), fields.last_mut()) {
            (true, Some((_, value))) => value.push_str(line),
            _ => {
                let (name, value) = line.split_once(':').unwrap_or((line, ""));
                fields.push((name.to_owned(), value.trim_start().to_owned()));
            }
        }
    }
    let mut out = Map::new();
    for (name, value) in fields {
        let mut key = name.clone();
        let mut n = 1;
        while out.contains_key(&key) {
            n += 1;
            key = format!("{name} ({n})");
        }
        out.insert(key, Value::String(decode_words(&value)));
    }
    (out, rest)
}

/// The parts of a multipart, and whether its closing boundary is present.
fn split<'a>(body: &'a str, boundary: &str) -> (Vec<&'a str>, bool) {
    let delimiter = format!("--{boundary}");
    let mut parts = Vec::new();
    let mut start = None;
    let mut at = 0;
    for line in body.split_inclusive('\n') {
        let tail = line.trim_end().strip_prefix(&delimiter);
        if let Some(tail) = tail.filter(|t| t.is_empty() || *t == "--") {
            if let Some(start) = start {
                // The newline before a boundary belongs to that boundary (RFC 2046 5.1.1).
                parts.push(body[start..at].strip_suffix('\n').unwrap_or_default());
            }
            if tail == "--" {
                return (parts, true);
            }
            start = Some(at + line.len());
        }
        at += line.len();
    }
    parts.extend(start.map(|s| &body[s..]));
    (parts, false)
}

/// `value; name=content; name*=utf-8''content` becomes the value in lower case and its parameters (RFC 2231 is
/// joined and decoded).
fn parameters(value: &str) -> (String, indexmap::IndexMap<String, String>) {
    static PARAM: LazyLock<Option<Regex>> = LazyLock::new(|| {
        Regex::new(r#";\s*([^=;\s]+)\s*=\s*(?:"((?:[^"\\]|\\.)*)"|([^;]*))"#).ok()
    });
    let kind = value.split(';').next().unwrap_or_default();
    let mut out = indexmap::IndexMap::new();
    for found in PARAM.iter().flat_map(|re| re.captures_iter(value)) {
        let text = match (found.get(2), found.get(3)) {
            (Some(quoted), _) => quoted.as_str().replace("\\\"", "\"").replace("\\\\", "\\"),
            (_, Some(plain)) => plain.as_str().trim().to_owned(),
            _ => String::new(),
        };
        let name = found[1].to_ascii_lowercase();
        let (base, section) = name.split_once('*').unwrap_or((&name, "-"));
        let text = if name.ends_with('*') {
            let encoded = text.splitn(3, '\'').last().unwrap_or_default();
            quoted_printable(encoded, b'%')
        } else {
            text.into_bytes()
        };
        let text = String::from_utf8_lossy(&text).into_owned();
        let slot: &mut String = out.entry(base.to_owned()).or_default();
        if section == "-" {
            *slot = text;
        } else {
            slot.push_str(&text);
        }
    }
    (kind.trim().to_ascii_lowercase(), out)
}

/// Content of a part as text; content that is not text becomes its base64 without spaces.
fn decode(body: &str, encoding: &str, charset: Option<&String>) -> String {
    let compact = || body.split_whitespace().collect::<String>();
    let bytes = match encoding.trim().to_ascii_lowercase().as_str() {
        "base64" => match karat_auth::b64::py_b64decode(compact().as_bytes()) {
            Ok(bytes) => bytes,
            Err(_) => return format!("invalid base64: {body}"),
        },
        "quoted-printable" => quoted_printable(&body.replace("=\n", ""), b'='),
        _ => return body.to_owned(),
    };
    text_of(bytes, charset.map_or("utf-8", String::as_str)).unwrap_or_else(compact)
}

fn text_of(bytes: Vec<u8>, charset: &str) -> Option<String> {
    match charset.to_ascii_lowercase().as_str() {
        "utf-8" | "us-ascii" => String::from_utf8(bytes).ok(),
        "iso-8859-1" => Some(bytes.into_iter().map(char::from).collect()),
        _ => None,
    }
}

/// `<mark>XX` becomes a byte; what is not hexadecimal is left alone.
fn quoted_printable(text: &str, mark: u8) -> Vec<u8> {
    let bytes = text.as_bytes();
    let hex = |i: usize| bytes.get(i).and_then(|b| char::from(*b).to_digit(16));
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match (bytes[i] == mark, hex(i + 1), hex(i + 2)) {
            (true, Some(high), Some(low)) => {
                out.push((high * 16 + low) as u8);
                i += 3;
            }
            _ => {
                out.push(bytes[i]);
                i += 1;
            }
        }
    }
    out
}

/// Encoded words of RFC 2047; the space between two encoded words is dropped.
fn decode_words(value: &str) -> String {
    static WORDS: LazyLock<Option<Regex>> = LazyLock::new(|| {
        Regex::new(r"=\?[^?\s]+\?[bBqQ]\?[^?\s]*\?=(?:\s+=\?[^?\s]+\?[bBqQ]\?[^?\s]*\?=)*").ok()
    });
    let word = |word: &str| -> Option<String> {
        let mut fields = word.trim_start_matches("=?").split('?');
        let (charset, encoding, text) = (fields.next()?, fields.next()?, fields.next()?);
        let bytes = if encoding.eq_ignore_ascii_case("b") {
            karat_auth::b64::py_b64decode(text.as_bytes()).ok()?
        } else {
            quoted_printable(&text.replace('_', " "), b'=')
        };
        text_of(bytes, charset)
    };
    let run = |found: &Captures<'_>| {
        let words = found[0].split_whitespace();
        let decoded: Option<String> = words.map(word).collect();
        decoded.unwrap_or_else(|| found[0].to_owned())
    };
    match &*WORDS {
        Some(re) => re.replace_all(value, run).into_owned(),
        None => value.to_owned(),
    }
}

/// Cover the values that differ in every send: `Date`, the local part of `Message-Id` (also in `In-Reply-To` and
/// `References`), boundaries, the size in `MAIL FROM`, and link tokens (`_signature`, `key`, `login_token`,
/// `token`). The zone of `Date`, the domain of `Message-Id`, and the length and character kind of a token are still
/// compared, so an empty or truncated token is visible.
pub fn mask(mail: &mut Value) {
    mask_at(mail, now_unix());
}

fn mask_at(mail: &mut Value, now: f64) {
    static RULES: LazyLock<Vec<Regex>> = LazyLock::new(|| {
        [
            r#"(?i)(boundary=)("[^"]*"|[^;\s]+)"#,
            r"^(SIZE=)(\d+)$",
            r#"([?&;](?:_signature|key|login_token|token)=)([^&\s"'<>)]*)"#,
        ]
        .into_iter()
        .filter_map(|re| Regex::new(re).ok())
        .collect()
    });
    match mail {
        Value::String(s) => {
            for re in &*RULES {
                let masked = re.replace_all(s, |found: &Captures<'_>| {
                    let ph = match found[1].to_ascii_uppercase().as_str() {
                        "BOUNDARY=" => "<BOUNDARY>".to_owned(),
                        "SIZE=" => "<SIZE>".to_owned(),
                        _ => token(&found[2]),
                    };
                    format!("{}{ph}", &found[1])
                });
                *s = masked.into_owned();
            }
        }
        Value::Array(items) => items.iter_mut().for_each(|item| mask_at(item, now)),
        Value::Object(fields) => {
            for (name, value) in fields {
                match (name.to_ascii_lowercase().as_str(), &mut *value) {
                    ("date", Value::String(s)) => {
                        if let Some(masked) = date(s, now) {
                            *s = masked;
                        }
                    }
                    ("message-id", Value::String(s)) => {
                        *s = match s.rsplit_once('@') {
                            Some((_, domain)) => format!("<ID>@{domain}"),
                            None => "<ID>".to_owned(),
                        };
                    }
                    // Refers to other Message-Ids; their number and domains are still compared.
                    ("in-reply-to" | "references", Value::String(s)) => {
                        let ids = s.split(' ').map(|id| match id.rsplit_once('@') {
                            Some((_, domain)) => format!("<ID>@{domain}"),
                            None => id.to_owned(),
                        });
                        *s = ids.collect::<Vec<_>>().join(" ");
                    }
                    _ => mask_at(value, now),
                }
            }
        }
        _ => {}
    }
}

/// `<DATE -0000>` for an RFC 5322 date around `now`. `None` (the value is left alone, so it shows as different) for
/// other forms, a weekday that does not match the date, a zone that does not match the time, and a time far from
/// the run.
fn date(value: &str, now: f64) -> Option<String> {
    static FORM: LazyLock<Option<Regex>> = LazyLock::new(|| {
        Regex::new(
            r"^([A-Z][a-z]{2}), \d{2} [A-Z][a-z]{2} \d{4} \d{2}:\d{2}:\d{2} ([+-])(\d{2})(\d{2})$",
        )
        .ok()
    });
    let found = FORM.as_ref()?.captures(value)?;
    let (local, zone) = value.rsplit_once(' ')?;
    let clock = parse_http_date(&format!("{local} GMT"))?;
    // 1 January 1970 was a Thursday.
    let day = (clock / 86400.0).floor().rem_euclid(7.0) as usize;
    if ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"].get(day) != Some(&&found[1]) {
        return None;
    }
    let offset = found[3].parse::<f64>().ok()? * 3600.0 + found[4].parse::<f64>().ok()? * 60.0;
    let offset = if &found[2] == "-" { -offset } else { offset };
    ((clock - offset - now).abs() <= DATE_SLACK).then(|| format!("<DATE {zone}>"))
}

/// `<TOKEN 56 hex>`: length and character kind of the token. A short token is not called hex, because random
/// letters can all happen to be `a`-`f`; `%` because base64 padding in a URL is written as `%3D`.
fn token(value: &str) -> String {
    let hex = |b: u8| b.is_ascii_digit() || (b'a'..=b'f').contains(&b);
    let kind = if value.len() >= 32 && value.bytes().all(hex) {
        "hex"
    } else if value
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b"-_=%".contains(&b))
    {
        "base64"
    } else {
        "other"
    };
    format!("<TOKEN {} {kind}>", value.chars().count())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    const MAIL: &str = "Content-Type: multipart/mixed; boundary=\"==A\"\r\nMIME-Version: 1.0\r\n\
        Subject: =?utf-8?q?Halo_=C3=A9?=\r\n =?utf-8?b?w6k=?= x\r\nTo: b@contoh.id\r\nto: c@contoh.id\r\n\
        To: d@contoh.id\r\nMessage-Id: <123.abc@situs.contoh.id>\r\nDate: Thu, 24 Dec 2026 12:00:00 +0000\r\n\r\n\
        --==A\r\nContent-Type: multipart/alternative; boundary=\"==B\"\r\n\r\n\
        --==B\r\nContent-Type: text/plain; charset=\"utf-8\"\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\n\
        http://a/x?email=3Db&_signature=3Dabc=\r\nd=C3=A9\r\n\r\n\
        --==B\r\nContent-Type: text/html; charset=\"utf-8\"\r\nContent-Transfer-Encoding: base64\r\n\r\n\
        PHA+w6k8L3A+\r\n\r\n--==B--\r\n\r\n\
        --==A\r\nContent-Type: application/octet-stream\r\nContent-Transfer-Encoding: base64\r\n\
        Content-Disposition: attachment; filename*0*=utf-8''%C3%A9; filename*1=\".bin\"\r\n\r\n/wD/\r\n\
        --==A\r\nContent-Type: text/plain; name=\"a;b.txt\"\r\nContent-Disposition: attachment\r\n\r\nisi\r\n--==A--\r\n";

    #[test]
    fn multipart_message_is_decoded() {
        let mail = parse(MAIL);
        assert_eq!(
            mail["headers"]
                .as_object()
                .unwrap()
                .keys()
                .collect::<Vec<_>>(),
            [
                "Content-Type",
                "MIME-Version",
                "Subject",
                "To",
                "to",
                "To (2)",
                "Message-Id",
                "Date"
            ]
        );
        assert_eq!(mail["headers"]["Subject"], "Halo éé x");
        assert_eq!(mail["text"], "http://a/x?email=b&_signature=abcdé\n");
        assert_eq!(mail["html"], "<p>é</p>");
        assert_eq!(
            mail["attachments"],
            json!([
                {"filename": "é.bin", "type": "application/octet-stream", "content": "/wD/"},
                {"filename": "a;b.txt", "type": "text/plain", "content": "isi"},
            ])
        );
        let structure = &mail["structure"];
        assert_eq!(structure["parts"][0]["type"], "multipart/alternative");
        assert_eq!(structure["parts"][0]["parts"][1]["type"], "text/html");
        assert_eq!(structure["parts"].as_array().unwrap().len(), 3);
        assert!(structure.get("headers").is_none() && structure.get("closed").is_none());
        assert!(mail.get("bare_newlines").is_none());
    }

    /// 24 December 2026 12:00:00 UTC, the `Date` of [`MAIL`].
    const NOON: f64 = 1_798_113_600.0;

    #[test]
    fn wrong_date_is_not_masked() {
        for (value, masked) in [
            ("Thu, 24 Dec 2026 12:00:00 -0000", "<DATE -0000>"),
            ("Thu, 24 Dec 2026 12:59:00 +0000", "<DATE +0000>"),
            ("Thu, 24 Dec 2026 19:00:00 +0700", "<DATE +0700>"),
            ("Thu, 24 Dec 2026 06:30:00 -0530", "<DATE -0530>"),
        ] {
            let mut mail = json!({ "Date": value });
            mask_at(&mut mail, NOON);
            assert_eq!(mail["Date"], masked, "{value}");
        }
        for value in [
            "",
            "Thu, 24 Dec 2026 12:00:00",
            "Thu, 24 Dec 2026 12:00:00 GMT",
            "Thu, 24 Dec 2026 12:00:00 +0000 (UTC)",
            "Kam, 24 Des 2026 12:00:00 +0000",
            "2026-12-24 12:00:00 +0000",
            "Thu, 4 Dec 2026 12:00:00 +0000",
            // Wrong weekday, zone, and time.
            "Fri, 24 Dec 2026 12:00:00 +0000",
            "Thu, 24 Dec 2026 12:00:00 +0700",
            "Thu, 24 Dec 2026 13:01:00 +0000",
            "Wed, 24 Dec 2025 12:00:00 +0000",
        ] {
            let mut mail = json!({ "Date": value });
            mask_at(&mut mail, NOON);
            assert_eq!(mail["Date"], value);
        }
    }

    #[test]
    fn only_per_send_values_are_masked() {
        let mut mail = parse(MAIL);
        mail["envelope"] = json!({"params": ["SIZE=20", "BODY=8BITMIME"]});
        mask_at(&mut mail, NOON);
        let headers = &mail["headers"];
        assert_eq!(
            headers["Content-Type"],
            "multipart/mixed; boundary=<BOUNDARY>"
        );
        assert_eq!(headers["Message-Id"], "<ID>@situs.contoh.id>");
        assert_eq!(headers["Date"], "<DATE +0000>");
        assert_eq!(headers["To"], "b@contoh.id");
        assert_eq!(
            mail["text"],
            "http://a/x?email=b&_signature=<TOKEN 5 other>\n"
        );
        assert_eq!(
            mail["envelope"]["params"],
            json!(["SIZE=<SIZE>", "BODY=8BITMIME"])
        );
        let inner = &mail["structure"]["parts"][0]["headers"]["Content-Type"];
        assert_eq!(inner, "multipart/alternative; boundary=<BOUNDARY>");
        assert_eq!(mail["attachments"][1]["content"], "isi");
        for (value, shape) in [
            (String::new(), "0 base64"),
            ("0a".repeat(28), "56 hex"),
            ("0a".repeat(27), "54 hex"),
            ("0g".repeat(28), "56 base64"),
            ("gAAAA_-%3D".into(), "10 base64"),
            ("${key}".into(), "6 other"),
        ] {
            for name in ["key", "token"] {
                let mut link = json!(format!("(http://a/x?{name}={value})"));
                mask(&mut link);
                assert_eq!(link, format!("(http://a/x?{name}=<TOKEN {shape}>)"));
            }
        }
    }

    #[test]
    fn corrupt_message_is_visible() {
        // Missing closing boundary, LF line endings, and invalid base64.
        let raw = "Content-Type: multipart/mixed; boundary=b\r\n\r\n--b\r\nContent-Transfer-Encoding: base64\r\n\r\n*a\r\nx\n";
        let mail = parse(raw);
        assert_eq!(mail["structure"]["closed"], false);
        assert_eq!(mail["bare_newlines"], 1);
        assert_eq!(mail["text"], "invalid base64: *a\nx\n");
        assert_eq!(parse("")["text"], "");
        assert_eq!(
            parse("Subject: =?x-aneh?b?w6k=?=\r\n\r\n")["headers"]["Subject"],
            "=?x-aneh?b?w6k=?="
        );
    }
}
