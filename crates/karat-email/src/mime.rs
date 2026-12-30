//! The MIME shape of `frappe/email/email_body.py:EMail` and `email_queue.py:SendMailContext.build_message` on top of
//! Python's `email` package (`policy.SMTP`).

use crate::header::{self, MAX_LINE};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use karat_core::pystr::splitlines;
use karat_doc::file::mime::guess_type;
use karat_doc::validators::parseaddr;
pub(crate) use karat_doc::validators::{first_address, parse_addr};
use std::borrow::Cow;
use std::fmt::Write;

pub use karat_auth::hooks::{formataddr, q_encode};

const REDACTED_MESSAGE: &str = "[THE FOLLOWING CONTENT HAS BEEN REDACTED FOR SECURITY REASONS]";

/// An attachment or inline image (`email_body.py:add_attachment`).
#[derive(Debug, Clone, Default)]
pub struct Attachment {
    pub name: String,
    pub content: Vec<u8>,
    /// An inline image (`Content-ID`, `Content-Disposition: inline`).
    pub content_id: Option<String>,
}

// --- Writing ---

/// `MIMEText(text, subtype, get_utf8_charset())`.
pub(crate) fn text_part(subtype: &str, text: &str) -> String {
    format!(
        "{}\r\n{}",
        text_headers(&format!("text/{subtype}")),
        qp_body(text)
    )
}

fn text_headers(content_type: &str) -> String {
    format!(
        "Content-Type: {content_type}; charset=\"utf-8\"\r\nMIME-Version: 1.0\r\n\
         Content-Transfer-Encoding: quoted-printable\r\n"
    )
}

/// `MIMEMultipart(subtype)` with `headers` after `MIME-Version`.
pub(crate) fn multipart(
    subtype: &str,
    boundary: &str,
    headers: &str,
    parts: &[impl AsRef<str>],
) -> String {
    let mut out = format!(
        "Content-Type: multipart/{subtype}; boundary=\"{boundary}\"\r\nMIME-Version: 1.0\r\n{headers}\r\n"
    );
    write_parts(&mut out, boundary, parts.iter().map(AsRef::as_ref));
    out
}

fn write_parts<'a>(out: &mut String, boundary: &str, parts: impl Iterator<Item = &'a str>) {
    for part in parts {
        // Every part ends with the CRLF that belongs to the next boundary line.
        let _ = write!(out, "--{boundary}\r\n{part}\r\n");
    }
    let _ = write!(out, "--{boundary}--\r\n");
}

/// `email_body.py:add_attachment`. A text attachment that is not UTF-8 (upstream: `UnicodeDecodeError`) and a type that
/// cannot be guessed are sent as base64.
pub(crate) fn attachment_part(file: &Attachment) -> String {
    let guessed = guess_type(&file.name).ok().and_then(|(kind, _)| kind);
    let kind = guessed.unwrap_or_else(|| "application/octet-stream".to_owned());
    let text = match kind.starts_with("text/") {
        true => std::str::from_utf8(&file.content).ok(),
        false => None,
    };
    let mut out = match text {
        Some(_) => text_headers(&kind),
        None => format!(
            "Content-Type: {kind}\r\nMIME-Version: 1.0\r\nContent-Transfer-Encoding: base64\r\n"
        ),
    };
    // Python only drops CR and LF; other line separators stay in the name (DEV-69).
    let name = splitlines(&file.name).concat();
    if !name.is_empty() {
        let disposition = match file.content_id {
            Some(_) => "inline",
            None => "attachment",
        };
        let _ = write!(
            out,
            "Content-Disposition: {disposition}; {}\r\n",
            filename(&name)
        );
    }
    if let Some(id) = &file.content_id {
        let _ = write!(out, "Content-ID: <{id}>\r\n");
    }
    out.push_str("\r\n");
    match text {
        Some(text) => out.push_str(&qp_body(text)),
        None => {
            let encoded = STANDARD.encode(&file.content);
            let mut rest = encoded.as_str();
            while !rest.is_empty() {
                let (line, after) = rest.split_at(rest.len().min(76));
                out.push_str(line);
                out.push_str("\r\n");
                rest = after;
            }
        }
    }
    out
}

/// `email.message._formatparam("filename", name)`.
fn filename(name: &str) -> String {
    if name.is_ascii() {
        let name = name.replace('\\', "\\\\").replace('"', "\\\"");
        return format!("filename=\"{name}\"");
    }
    name.bytes()
        .fold("filename*=utf-8''".to_owned(), |mut out, b| {
            match b.is_ascii_alphanumeric() || b"_.-~".contains(&b) {
                true => out.push(b as char),
                false => {
                    let _ = write!(out, "%{b:02X}");
                }
            }
            out
        })
}

fn is_qp_safe(b: u8) -> bool {
    matches!(b, b'\t' | b' '..=b'~') && b != b'='
}

/// `quoprimime.body_encode(text)` with lines ending in CRLF.
fn qp_body(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + text.len() / 8);
    let mut line = String::new();
    let mut bytes = text.bytes().peekable();
    while let Some(b) = bytes.next() {
        match b {
            b'\r' | b'\n' => {
                if b == b'\r' {
                    bytes.next_if_eq(&b'\n');
                }
                qp_line(&line, &mut out);
                out.push_str("\r\n");
                line.clear();
            }
            b if is_qp_safe(b) => line.push(b as char),
            b => {
                let _ = write!(line, "={b:02X}");
            }
        }
    }
    qp_line(&line, &mut out);
    out
}

/// One line that is already escaped (ASCII), split so that it is not longer than 76 characters.
fn qp_line(line: &str, out: &mut String) {
    let bytes = line.as_bytes();
    let mut start = 0;
    while start + 77 <= line.len() {
        let stop = start + 75;
        // The `=` of an escape that was cut doubles as the continuation sign; the escape is written again on the next
        // line.
        let (end, next) = match (bytes[stop - 2], bytes[stop - 1]) {
            (b'=', _) => (stop - 1, stop - 2),
            (_, b'=') => (stop, stop - 1),
            _ => (stop, stop),
        };
        out.push_str(&line[start..end]);
        out.push_str(if next == stop { "=\r\n" } else { "\r\n" });
        start = next;
    }
    let rest = &line[start..];
    let Some(space @ (' ' | '\t')) = rest.chars().next_back() else {
        out.push_str(rest);
        return;
    };
    out.push_str(&rest[..rest.len() - 1]);
    let quoted = if space == ' ' { "=20" } else { "=09" };
    match start + 77 - line.len() {
        1 => {
            out.push_str("=\r\n");
            out.push_str(quoted);
        }
        2 => {
            out.push(space);
            out.push_str("=\r\n");
        }
        _ => out.push_str(quoted),
    }
}

/// `quopri.encodestring(text)` for single line text (a URL); CR and LF are escaped too.
fn qp_inline(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = String::new();
    let mut len = 0;
    for (i, &b) in bytes.iter().enumerate() {
        let is_last = i + 1 == bytes.len();
        let is_lost = is_last && (matches!(b, b' ' | b'\t') || (b == b'.' && len == 0));
        let is_safe = is_qp_safe(b) && !is_lost;
        if (!is_safe && len + 3 >= 76) || (is_safe && !is_last && len + 1 >= 76) {
            out.push_str("=\r\n");
            len = 0;
        }
        if is_safe {
            out.push(b as char);
            len += 1;
        } else {
            let _ = write!(out, "={b:02X}");
            len += 3;
        }
    }
    out
}

// --- Reading a stored message ---

/// One raw header with its continuation lines.
struct Header<'a> {
    name: &'a str,
    raw: &'a str,
}

impl Header<'_> {
    fn is(&self, name: &str) -> bool {
        self.name.eq_ignore_ascii_case(name)
    }

    /// The value without folding, not decoded yet.
    fn value(&self) -> String {
        let value = &self.raw[self.name.len() + 1..];
        value.trim_start().replace("\r\n", "")
    }
}

/// The headers and body of one message or part with CRLF lines. A line that is not a header ends the headers
/// (`feedparser`).
fn split_message(text: &str) -> (Vec<Header<'_>>, &str) {
    let mut headers: Vec<Header<'_>> = Vec::new();
    let mut start = 0;
    let mut at = 0;
    for line in text.split_inclusive("\r\n") {
        if line == "\r\n" {
            return (headers, &text[at + line.len()..]);
        }
        if line.starts_with([' ', '\t']) && !headers.is_empty() {
            at += line.len();
            if let Some(last) = headers.last_mut() {
                last.raw = &text[start..at];
            }
            continue;
        }
        let Some((name, _)) = line.split_once(':') else {
            return (headers, &text[at..]);
        };
        start = at;
        at += line.len();
        headers.push(Header {
            name,
            raw: &text[start..at],
        });
    }
    (headers, "")
}

/// The `boundary` in the value of `Content-Type: multipart/...`.
fn boundary(content_type: &str) -> Option<&str> {
    let is_multipart = content_type.get(..10)?.eq_ignore_ascii_case("multipart/");
    let at = content_type.to_ascii_lowercase().find("boundary=")?;
    let value = &content_type[at + "boundary=".len()..];
    let value = match value.strip_prefix('"') {
        Some(quoted) => quoted.split('"').next(),
        None => value.split([';', ' ']).next(),
    };
    value.filter(|v| is_multipart && !v.is_empty())
}

/// The parts of a multipart body, without the CRLF in front of the boundary line.
fn split_parts<'a>(body: &'a str, boundary: &str) -> Vec<&'a str> {
    let delimiter = format!("--{boundary}");
    let mut parts = Vec::new();
    let mut start: Option<usize> = None;
    for (at, _) in body.match_indices(&delimiter) {
        let after = &body[at + delimiter.len()..];
        let is_end = after.starts_with("--");
        if (at > 0 && !body[..at].ends_with("\r\n")) || !(is_end || after.starts_with("\r\n")) {
            continue;
        }
        if let Some(start) = start {
            parts.push(body.get(start..at - 2).unwrap_or_default());
        }
        if is_end {
            return parts;
        }
        start = Some(at + delimiter.len() + 2);
    }
    parts.extend(start.map(|start| &body[start..]));
    parts
}

/// All line endings become CRLF, like Python's `Generator`.
fn crlf(text: &str) -> Cow<'_, str> {
    let bytes = text.as_bytes();
    let is_crlf = |i: usize| match bytes[i] {
        b'\r' => bytes.get(i + 1) == Some(&b'\n'),
        b'\n' => i > 0 && bytes[i - 1] == b'\r',
        _ => true,
    };
    if (0..bytes.len()).all(is_crlf) {
        return Cow::Borrowed(text);
    }
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    Cow::Owned(text.replace('\n', "\r\n"))
}

/// `SendMailContext.build_message` after the placeholders are replaced ([`replace_placeholders`]):
/// `include_attachments`, then a single `multipart/mixed` layer is collapsed. `Reply-To` is dropped if it only contains
/// the address `recipient`. A message that is not multipart (never made by [`crate::builder`]) is sent without
/// attachments and noted in the log.
pub fn outgoing(stored: &str, attachments: &[Attachment], recipient: &str) -> Vec<u8> {
    let stored = crlf(stored);
    let (mut headers, body) = split_message(&stored);
    let recipient = parse_addr(recipient).1.to_lowercase();
    let is_recipient = |header: &Header<'_>| {
        let address = parseaddr(&header.value()).unwrap_or_default().1;
        !address.is_empty() && address.to_lowercase() == recipient
    };
    if headers
        .iter()
        .find(|h| h.is("Reply-To"))
        .is_some_and(is_recipient)
    {
        headers.retain(|h| !h.is("Reply-To"));
    }
    let content_type = headers.iter().find(|h| h.is("Content-Type"));
    let content_type = content_type.map(Header::value).unwrap_or_default();
    let mut root_type = None;
    let mut out = String::with_capacity(stored.len());
    if let Some(boundary) = boundary(&content_type) {
        let parts = split_parts(body, boundary);
        let is_mixed = content_type
            .to_ascii_lowercase()
            .starts_with("multipart/mixed");
        let only = match parts.as_slice() {
            [part] if is_mixed && attachments.is_empty() => Some(split_message(part)),
            _ => None,
        };
        let only = only.and_then(|(headers, body)| {
            let kind = headers.iter().find(|h| h.is("Content-Type"))?.value();
            self::boundary(&kind)?;
            Some((header::fold("Content-Type", &kind, MAX_LINE).ok()?, body))
        });
        if let Some((kind, body)) = only {
            root_type = Some(kind);
            out.push_str(body);
        } else {
            let files: Vec<String> = attachments.iter().map(attachment_part).collect();
            let parts = parts.into_iter().chain(files.iter().map(String::as_str));
            write_parts(&mut out, boundary, parts);
        }
    } else {
        if !attachments.is_empty() {
            tracing::error!("attachments dropped: the Email Queue message is not multipart");
        }
        out.push_str(body);
    }
    let head: String = headers
        .iter()
        .map(|h| match &root_type {
            Some(kind) if h.is("Content-Type") => Cow::Borrowed(kind.as_str()),
            // Only the recipient names, which are inserted at send time.
            _ if !h.raw.is_ascii() => {
                header::fold(h.name, &h.value(), MAX_LINE).map_or(Cow::Borrowed(h.raw), Cow::Owned)
            }
            _ => Cow::Borrowed(h.raw),
        })
        .collect();
    (head + "\r\n" + &out).into_bytes()
}

/// The placeholder content per recipient. URLs are inserted QP-encoded, so what is given here is the plain URL.
#[derive(Debug, Clone, Default)]
pub struct Placeholders<'a> {
    /// `<!--recipient-->`; empty if `expose_recipients` is `header`.
    pub recipient: &'a str,
    /// `<!--unsubscribe_url-->`.
    pub unsubscribe_url: &'a str,
    /// `<!--email_open_check-->` and `<!--email_open_check_text-->`.
    pub tracker_url: &'a str,
    /// `<!--cc_message-->` (`get_receivers_str`).
    pub cc_message: &'a str,
}

pub fn replace_placeholders(stored: &str, values: &Placeholders<'_>) -> String {
    let tracker = match values.tracker_url {
        "" => String::new(),
        url => qp_inline(&format!("<img src=\"{url}\"/>")),
    };
    // The address goes into the `To` header.
    let recipient = values.recipient.replace(['\r', '\n'], "");
    stored
        .replace("<!--email_open_check-->", &tracker)
        .replace(
            "<!--email_open_check_text-->",
            &qp_inline(values.tracker_url),
        )
        .replace("<!--unsubscribe_url-->", &qp_inline(values.unsubscribe_url))
        .replace("<!--cc_message-->", values.cc_message)
        .replace("<!--recipient-->", &recipient)
}

/// `EmailQueue.redact_message`: the original headers with a replacement body.
pub fn redacted(stored: &str) -> String {
    let stored = crlf(stored);
    let (headers, _) = split_message(&stored);
    let mut out = String::new();
    for h in &headers {
        if h.name.to_ascii_lowercase().starts_with("content-") {
            continue;
        }
        let is_long = |line: &str| line.chars().count() > MAX_LINE;
        let refold = !h.raw.is_ascii() || h.raw.split("\r\n").any(is_long);
        let folded = refold
            .then(|| header::fold(h.name, &h.value(), MAX_LINE).ok())
            .flatten();
        out.push_str(folded.as_deref().unwrap_or(h.raw));
    }
    out + "Content-Type: text/plain; charset=\"utf-8\"\r\nContent-Transfer-Encoding: 7bit\r\n\r\n"
        + REDACTED_MESSAGE
        + "\r\n"
}

/// The value of the first header named `name` in a stored message, already decoded (`Parser(policy=SMTP)`).
pub fn header(stored: &str, name: &str) -> Option<String> {
    let stored = crlf(stored);
    let (headers, _) = split_message(&stored);
    let found = headers.iter().find(|h| h.is(name))?;
    Some(header::decode(&found.value()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value as Json;

    #[test]
    fn address_golden_oracle() {
        let corpus: Json =
            serde_json::from_str(include_str!("../tests/data/address.oracle.json")).unwrap();
        for case in corpus["formataddr"].as_array().unwrap() {
            let name = case[0].as_str().unwrap();
            assert_eq!(formataddr(name, "a@example.com"), case[1], "{name:?}");
        }
        for case in corpus["parseaddr"].as_array().unwrap() {
            let text = case[0].as_str().unwrap();
            let (name, email) = parseaddr(text).unwrap();
            assert_eq!(serde_json::json!([name, email]), case[1], "{text:?}");
        }
        for case in corpus["parse_addr"].as_array().unwrap() {
            let text = case[0].as_str().unwrap();
            let (name, email) = parse_addr(text);
            assert_eq!(serde_json::json!([name, email]), case[1], "{text:?}");
        }
    }
}
