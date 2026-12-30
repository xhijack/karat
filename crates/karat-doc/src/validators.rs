//! Validators for Data field values (FR-DOC-3; docs/m3/validation.md 2.3): port of `frappe/utils/__init__.py`
//! (`split_emails`, `validate_email_address`, `validate_name`, `validate_phone_number`, `validate_url`,
//! `validate_iban`, `is_valid_iban`), `frappe/utils/data.py` (`escape_html`, `strip`), and the Python 3.14 standard
//! library that they use: `email.utils.getaddresses(strict=True)` (`email._parseaddr.AddrlistClass`),
//! `urllib.parse.urlparse` (`_urlsplit`, `_splitparams`, `_checknetloc`, `_check_bracketed_netloc`,
//! `_check_bracketed_host`), and `ipaddress.ip_address`.
//!
//! The character tables (Python `\w`, NFKC) and the golden corpus are generated from the oracle's interpreter
//! (`tests/data/validators_gen.py` → `tests/data/validators.oracle.json`, tested by `tests/validators.rs`).
//!
//! The `validate_*` functions return a `frappe.throw` error ([`FrappeError::throw`], the message goes into
//! `_server_messages`) or a plain Python exception ([`FrappeError::new`]: `AttributeError` for a value that is not a
//! `str`, `ValueError` from `urlparse`, `RecursionError` from the address parser) exactly at the point where upstream
//! raises it.

use crate::pyval;
use karat_core::pyrepr::{PyArg, py_repr, py_repr_str};
use karat_core::pystr::{py_strip, to_ascii_decimal};
use karat_core::{ExcType, FrappeError, FrappeResult, Value};
use serde_json::Value as Json;
use std::cmp::Ordering;

/// `frappe.bold(text)`.
fn bold(text: &str) -> String {
    format!("<strong>{text}</strong>")
}

/// `frappe.utils.escape_html(text)` (`utils/data.py`): `&"'><` become named entities.
pub fn escape_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            '>' => out.push_str("&gt;"),
            '<' => out.push_str("&lt;"),
            _ => out.push(c),
        }
    }
    out
}

/// Python `str(x)` for a document value: list/dict through the Python `repr` ([`py_repr`]), otherwise like
/// [`pyval::cstr`] except that `None` -> `"None"` and a timedelta uses `str(timedelta)`.
pub fn py_str(v: &Value) -> String {
    match v {
        Value::Null | Value::Json(Json::Null) => "None".to_owned(),
        Value::Json(j @ (Json::Array(_) | Json::Object(_))) => py_repr(&PyArg::from_json(j)),
        Value::Time(td) => crate::serialize::py_str_timedelta(*td),
        other => pyval::cstr(other),
    }
}

/// `cstr(x)` (`frappe.as_unicode`): `None` -> `""`, otherwise [`py_str`].
pub fn py_cstr(v: &Value) -> String {
    match v {
        Value::Null | Value::Json(Json::Null) => String::new(),
        other => py_str(other),
    }
}

/// `AttributeError: '<type>' object has no attribute '<attr>'` (a `str` method called on a value that is not a `str`).
pub fn attribute_error(v: &Value, attr: &str) -> FrappeError {
    FrappeError::new(
        ExcType::AttributeError,
        format!(
            "'{}' object has no attribute '{attr}'",
            pyval::py_type_name(v)
        ),
    )
}

/// `frappe.utils.strip(val)` (`utils/data.py`): drop `﻿` and `​`, then `str.strip()`.
pub fn frappe_strip(val: &str) -> String {
    let removed: String = val
        .chars()
        .filter(|c| !matches!(c, '\u{feff}' | '\u{200b}'))
        .collect();
    py_strip(&removed).to_owned()
}

/// `split_emails(txt)`: `WHITESPACE_PATTERN` (`[\t\n\r]`) becomes a space, then the text is split by
/// `MULTI_EMAIL_STRING_PATTERN` (`[,\n](?=(?:[^"]|"[^"]*")*$)`: a comma whose remaining text has an even number of
/// quotes), every part goes through [`frappe_strip`], empty parts are dropped. `txt` has already been through `cstr`.
pub fn split_emails(txt: &str) -> Vec<String> {
    let chars: Vec<char> = txt
        .chars()
        .map(|c| {
            if matches!(c, '\t' | '\n' | '\r') {
                ' '
            } else {
                c
            }
        })
        .collect();
    let mut quotes_after = vec![0usize; chars.len() + 1];
    for i in (0..chars.len()).rev() {
        quotes_after[i] = quotes_after[i + 1] + usize::from(chars[i] == '"');
    }
    let mut pieces: Vec<String> = Vec::new();
    let mut start = 0;
    for (i, &c) in chars.iter().enumerate() {
        if c == ',' && quotes_after[i + 1].is_multiple_of(2) {
            pieces.push(chars[start..i].iter().collect());
            start = i + 1;
        }
    }
    pieces.push(chars[start..].iter().collect());
    pieces
        .iter()
        .map(|p| frappe_strip(p))
        .filter(|p| !p.is_empty())
        .collect()
}

/// Limit of Python frames inside the address parser (`getaddrlist` and its callees) before `RecursionError`, for the
/// reference path `savedocs`/`frappe.client.save` of an existing document (`save` -> `_save` -> `_validate` ->
/// `_validate_data_fields` -> `validate_email_address`). CPython 3.14 counts Python frames from the start of the
/// request (limit 1000), so the limit in the parser = 1000 minus the depth of the caller; other paths use
/// [`EmailFrames`] (review finding L1b-31).
///
/// Measured on 11 Dec 2026 on the oracle (KT Validate `email`, Data field 140: text that passes the parser falls
/// through to `CharacterLengthExceededError` 417, nothing written), the first `n` that gives `RecursionError` for
/// `'a' + '(' * n + ')' * n + '@b.co'` / `'(' * n + ')' * n + 'a@b.co'`: savedocs Save existing 486/486, Save new
/// 485/486, Submit existing 484/485, Submit new 484/484, `frappe.client.insert`/`insert_many`/`save`/`set_value`
/// 486/486, `frappe.client.submit` 484/485, REST v1/v2 create 489/489, update 488/489. Karat's parser uses 4 + 2n
/// and 3 + 2n frames for the two forms (`getaddrlist`, `getaddress`, `getaddrspec`/`gotonext`, then `getcomment` +
/// `getdelimited` per level), so the limits are 974 (reference), 973, 971, 970, and 980/979.
///
/// Calibration of the rest of review L1b-1 (K32, stage S15 M4; measured on 12 Dec 2026 on the live oracle, KT Validate
/// hash, the requests fail without writes): `run_doc_method` v1 `docs` + `submit` 483/483 (= 968,
/// [`EmailFrames::RunDocMethod`]), `/api/v2/method/run_doc_method` `document` + `submit` 484/484 (= 970,
/// [`EmailFrames::RunDocMethodV2`]), UAS REST v1 PUT and v2 PATCH of a submitted document 488/489 (= `RestUpdate`:
/// `_validate` runs before `validate_update_after_submit`), savedocs `Update` 484/485 (= `Submit`). Desk cancel
/// (`frappe.desk.form.save.cancel`, savedocs `Cancel`, `run_doc_method` `cancel`) and `run_doc_method` dt/dn load the
/// document from the DB, and `Document._save` skips `_validate` for `_action == "cancel"` (`model/document.py` 835), so
/// the client cannot reach the email parser on those paths: there is no threshold. The old number "948" in the M4 plan
/// (`docs/m4/acceptance.md` 5.6) was an estimate from before L1b-31 and has been replaced by these constants.
pub const EMAIL_PARSER_MAX_FRAMES: usize = 974;

/// Depth of the caller of `_validate` per entry path, as the frame limit of the email address parser
/// ([`EMAIL_PARSER_MAX_FRAMES`] for the reference path). Upstream: `frappe/desk/form/save.py:savedocs` (`doc.save()` /
/// `doc.submit()` -> `_submit` -> `save`), `Document.save` -> `_save` -> `insert` for a new document,
/// `frappe/client.py:insert_doc` -> `Document.insert`, `frappe/api/v1.py`/`v2.py` `create_doc` (`insert`) and
/// `update_doc` (`save`), which are called at a shallower depth than the `/api/method` handler.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmailFrames {
    /// `doc.save()` of an existing document from `/api/method` (savedocs, `frappe.client.save`/`set_value`), or a
    /// direct `Document.insert()` (`frappe.client.insert`/`insert_many`).
    Save,
    /// `doc.save()` of a new document (`_save` -> `insert`).
    SaveNew,
    /// `doc.submit()` (`_submit` -> `save` -> `_save`) of an existing document; savedocs `Submit`/`Update`,
    /// `frappe.client.submit`.
    Submit,
    /// `doc.submit()` of a new document.
    SubmitNew,
    /// REST v1/v2 `create_doc` (`new_doc(...).insert()`).
    RestCreate,
    /// REST v1/v2 `update_doc` (`doc.save()`), including submitted documents (UAS).
    RestUpdate,
    /// `frappe/handler.py:run_doc_method` with the client's `docs` and method `submit`: `doc.run_method` ->
    /// `Document.hook` -> `fn` -> `submit` -> `_submit` -> `save` -> `_save` (L1b-1).
    RunDocMethod,
    /// `frappe/api/v2.py:run_doc_method` with the client's `document` and method `submit` (L1b-1).
    RunDocMethodV2,
}

impl EmailFrames {
    pub fn max_frames(self) -> usize {
        match self {
            EmailFrames::Save => EMAIL_PARSER_MAX_FRAMES,
            EmailFrames::SaveNew => EMAIL_PARSER_MAX_FRAMES - 1,
            EmailFrames::Submit => EMAIL_PARSER_MAX_FRAMES - 3,
            EmailFrames::SubmitNew => EMAIL_PARSER_MAX_FRAMES - 4,
            EmailFrames::RestCreate => EMAIL_PARSER_MAX_FRAMES + 6,
            EmailFrames::RestUpdate => EMAIL_PARSER_MAX_FRAMES + 5,
            EmailFrames::RunDocMethod => EMAIL_PARSER_MAX_FRAMES - 6,
            EmailFrames::RunDocMethodV2 => EMAIL_PARSER_MAX_FRAMES - 4,
        }
    }
}

/// The parser runs out of frames (`RecursionError: maximum recursion depth exceeded`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecursionLimit;

impl From<RecursionLimit> for FrappeError {
    fn from(_: RecursionLimit) -> Self {
        FrappeError::new(ExcType::RecursionError, "maximum recursion depth exceeded")
    }
}

type ParseResult<T> = Result<T, RecursionLimit>;

const SPECIALS: [char; 12] = ['(', ')', '<', '>', '@', ',', ':', ';', '.', '"', '[', ']'];

/// `self.atomends` = specials + LWS + CR.
fn is_atomend(c: char) -> bool {
    SPECIALS.contains(&c) || matches!(c, ' ' | '\t' | '\r' | '\n')
}

/// `self.phraseends` = atomends without `.`.
fn is_phraseend(c: char) -> bool {
    c != '.' && is_atomend(c)
}

/// `email._parseaddr.quote(str)`.
fn quote(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

/// `email._parseaddr.AddrlistClass` (Python 3.14). Indexes per code point like Python `str`. `frames` replicates the
/// Python frame depth for `RecursionError` ([`EMAIL_PARSER_MAX_FRAMES`]).
struct AddrlistClass<'a> {
    field: &'a [char],
    pos: usize,
    commentlist: Vec<String>,
    frames: usize,
    max_frames: usize,
}

impl AddrlistClass<'_> {
    fn cur(&self) -> Option<char> {
        self.field.get(self.pos).copied()
    }

    fn enter(&mut self) -> ParseResult<()> {
        self.frames += 1;
        if self.frames > self.max_frames {
            return Err(RecursionLimit);
        }
        Ok(())
    }

    fn leave(&mut self) {
        self.frames -= 1;
    }

    /// `gotonext()`: skip whitespace, collect comments; returns the spaces/tabs that were skipped.
    fn gotonext(&mut self) -> ParseResult<String> {
        self.enter()?;
        let mut ws = String::new();
        while let Some(c) = self.cur() {
            if matches!(c, ' ' | '\t' | '\n' | '\r') {
                if !matches!(c, '\n' | '\r') {
                    ws.push(c);
                }
                self.pos += 1;
            } else if c == '(' {
                let comment = self.getcomment()?;
                self.commentlist.push(comment);
            } else {
                break;
            }
        }
        self.leave();
        Ok(ws)
    }

    /// `getaddrlist()`.
    fn getaddrlist(&mut self) -> ParseResult<Vec<(String, String)>> {
        self.enter()?;
        let mut result = Vec::new();
        while self.pos < self.field.len() {
            let ad = self.getaddress()?;
            if ad.is_empty() {
                result.push((String::new(), String::new()));
            } else {
                result.extend(ad);
            }
        }
        self.leave();
        Ok(result)
    }

    /// `getaddress()`. Upstream's `oldcl = self.commentlist` is an alias of the same object, so the "restore"
    /// `self.commentlist = oldcl` does not drop the comments collected by `getphraselist`.
    fn getaddress(&mut self) -> ParseResult<Vec<(String, String)>> {
        self.enter()?;
        self.commentlist = Vec::new();
        self.gotonext()?;
        let oldpos = self.pos;
        let plist = self.getphraselist()?;
        self.gotonext()?;
        let mut returnlist: Vec<(String, String)> = Vec::new();
        match self.cur() {
            None => {
                if let Some(first) = plist.first() {
                    returnlist = vec![(self.commentlist.join(" "), first.clone())];
                }
            }
            Some('.' | '@') => {
                self.pos = oldpos;
                let addrspec = self.getaddrspec()?;
                returnlist = vec![(self.commentlist.join(" "), addrspec)];
            }
            Some(':') => {
                self.pos += 1;
                while self.pos < self.field.len() {
                    self.gotonext()?;
                    if self.cur() == Some(';') {
                        self.pos += 1;
                        break;
                    }
                    let more = self.getaddress()?;
                    returnlist.extend(more);
                }
            }
            Some('<') => {
                let routeaddr = self.getrouteaddr()?;
                let name = if self.commentlist.is_empty() {
                    plist.join(" ")
                } else {
                    format!("{} ({})", plist.join(" "), self.commentlist.join(" "))
                };
                returnlist = vec![(name, routeaddr)];
            }
            Some(c) => {
                if let Some(first) = plist.first() {
                    returnlist = vec![(self.commentlist.join(" "), first.clone())];
                } else if SPECIALS.contains(&c) {
                    self.pos += 1;
                }
            }
        }
        self.gotonext()?;
        if self.cur() == Some(',') {
            self.pos += 1;
        }
        self.leave();
        Ok(returnlist)
    }

    /// `getrouteaddr()` (only called at `<`).
    fn getrouteaddr(&mut self) -> ParseResult<String> {
        self.enter()?;
        let mut expectroute = false;
        self.pos += 1;
        self.gotonext()?;
        let mut adlist = String::new();
        while let Some(c) = self.cur() {
            if expectroute {
                self.getdomain()?;
                expectroute = false;
            } else if c == '>' {
                self.pos += 1;
                break;
            } else if c == '@' {
                self.pos += 1;
                expectroute = true;
            } else if c == ':' {
                self.pos += 1;
            } else {
                adlist = self.getaddrspec()?;
                self.pos += 1;
                break;
            }
            self.gotonext()?;
        }
        self.leave();
        Ok(adlist)
    }

    /// `getaddrspec()`.
    fn getaddrspec(&mut self) -> ParseResult<String> {
        self.enter()?;
        let mut aslist: Vec<String> = Vec::new();
        self.gotonext()?;
        while let Some(c) = self.cur() {
            let mut preserve_ws = true;
            if c == '.' {
                if aslist.last().is_some_and(|l| py_strip(l).is_empty()) {
                    aslist.pop();
                }
                aslist.push(".".to_owned());
                self.pos += 1;
                preserve_ws = false;
            } else if c == '"' {
                let q = self.getquote()?;
                // `quote()` is a Python function (one frame).
                self.enter()?;
                aslist.push(format!("\"{}\"", quote(&q)));
                self.leave();
            } else if is_atomend(c) {
                if aslist.last().is_some_and(|l| py_strip(l).is_empty()) {
                    aslist.pop();
                }
                break;
            } else {
                let atom = self.getatom(false)?;
                aslist.push(atom);
            }
            let ws = self.gotonext()?;
            if preserve_ws && !ws.is_empty() {
                aslist.push(ws);
            }
        }
        if self.cur() != Some('@') {
            self.leave();
            return Ok(aslist.concat());
        }
        aslist.push("@".to_owned());
        self.pos += 1;
        self.gotonext()?;
        let domain = self.getdomain()?;
        self.leave();
        if domain.is_empty() {
            return Ok(String::new());
        }
        Ok(aslist.concat() + &domain)
    }

    /// `getdomain()`: a second `@` makes the domain empty (bpo-34155).
    fn getdomain(&mut self) -> ParseResult<String> {
        self.enter()?;
        let mut sdlist: Vec<String> = Vec::new();
        while let Some(c) = self.cur() {
            if matches!(c, ' ' | '\t') {
                self.pos += 1;
            } else if c == '(' {
                let comment = self.getcomment()?;
                self.commentlist.push(comment);
            } else if c == '[' {
                let lit = self.getdomainliteral()?;
                sdlist.push(lit);
            } else if c == '.' {
                self.pos += 1;
                sdlist.push(".".to_owned());
            } else if c == '@' {
                self.leave();
                return Ok(String::new());
            } else if is_atomend(c) {
                break;
            } else {
                let atom = self.getatom(false)?;
                sdlist.push(atom);
            }
        }
        self.leave();
        Ok(sdlist.concat())
    }

    /// `getdelimited(beginchar, endchars, allowcomments)`.
    fn getdelimited(
        &mut self,
        beginchar: char,
        endchars: &[char],
        allowcomments: bool,
    ) -> ParseResult<String> {
        self.enter()?;
        if self.cur() != Some(beginchar) {
            self.leave();
            return Ok(String::new());
        }
        let mut s = String::new();
        let mut quoted = false;
        self.pos += 1;
        while let Some(c) = self.cur() {
            if quoted {
                s.push(c);
                quoted = false;
            } else if endchars.contains(&c) {
                self.pos += 1;
                break;
            } else if allowcomments && c == '(' {
                let comment = self.getcomment()?;
                s.push_str(&comment);
                continue;
            } else if c == '\\' {
                quoted = true;
            } else {
                s.push(c);
            }
            self.pos += 1;
        }
        self.leave();
        Ok(s)
    }

    fn getquote(&mut self) -> ParseResult<String> {
        self.enter()?;
        let s = self.getdelimited('"', &['"', '\r'], false)?;
        self.leave();
        Ok(s)
    }

    fn getcomment(&mut self) -> ParseResult<String> {
        self.enter()?;
        let s = self.getdelimited('(', &[')', '\r'], true)?;
        self.leave();
        Ok(s)
    }

    fn getdomainliteral(&mut self) -> ParseResult<String> {
        self.enter()?;
        let s = self.getdelimited('[', &[']', '\r'], false)?;
        self.leave();
        Ok(format!("[{s}]"))
    }

    /// `getatom(atomends)`: `phrase` uses `self.phraseends`.
    fn getatom(&mut self, phrase: bool) -> ParseResult<String> {
        self.enter()?;
        let mut s = String::new();
        while let Some(c) = self.cur() {
            let end = if phrase {
                is_phraseend(c)
            } else {
                is_atomend(c)
            };
            if end {
                break;
            }
            s.push(c);
            self.pos += 1;
        }
        self.leave();
        Ok(s)
    }

    /// `getphraselist()`.
    fn getphraselist(&mut self) -> ParseResult<Vec<String>> {
        self.enter()?;
        let mut plist = Vec::new();
        while let Some(c) = self.cur() {
            if matches!(c, ' ' | '\t' | '\r' | '\n') {
                self.pos += 1;
            } else if c == '"' {
                let q = self.getquote()?;
                plist.push(q);
            } else if c == '(' {
                let comment = self.getcomment()?;
                self.commentlist.push(comment);
            } else if is_phraseend(c) {
                break;
            } else {
                let atom = self.getatom(true)?;
                plist.push(atom);
            }
        }
        self.leave();
        Ok(plist)
    }
}

/// `email.utils._iter_escaped_chars(addr)`: `(pos, ch)`; `ch` has two characters (`\x`) for an escape pair, a single
/// `\` at the end of the text.
fn iter_escaped_chars(addr: &[char]) -> Vec<(usize, String)> {
    let mut out = Vec::with_capacity(addr.len());
    let mut escape = false;
    let mut pos = 0;
    for (i, &ch) in addr.iter().enumerate() {
        pos = i;
        if escape {
            out.push((i, format!("\\{ch}")));
            escape = false;
        } else if ch == '\\' {
            escape = true;
        } else {
            out.push((i, ch.to_string()));
        }
    }
    if escape {
        out.push((pos, "\\".to_owned()));
    }
    out
}

/// `email.utils._strip_quoted_realnames(addr)`.
fn strip_quoted_realnames(addr: &[char]) -> Vec<char> {
    if !addr.contains(&'"') {
        return addr.to_vec();
    }
    let mut start = 0;
    let mut open_pos: Option<usize> = None;
    let mut result: Vec<char> = Vec::new();
    for (pos, ch) in iter_escaped_chars(addr) {
        if ch == "\"" {
            match open_pos {
                None => open_pos = Some(pos),
                Some(open) => {
                    if start != open {
                        result.extend_from_slice(addr.get(start..open).unwrap_or_default());
                    }
                    start = pos + 1;
                    open_pos = None;
                }
            }
        }
    }
    if start < addr.len() {
        result.extend_from_slice(&addr[start..]);
    }
    result
}

/// `email.utils._check_parenthesis(addr)`.
fn check_parenthesis(addr: &[char]) -> bool {
    let stripped = strip_quoted_realnames(addr);
    let mut opens: i64 = 0;
    for (_, ch) in iter_escaped_chars(&stripped) {
        if ch == "(" {
            opens += 1;
        } else if ch == ")" {
            opens -= 1;
            if opens < 0 {
                return false;
            }
        }
    }
    opens == 0
}

/// `email.utils.getaddresses([field], strict=True)` for one header value (Python 3.14): parenthesis validation,
/// `_AddressList(addr).addresslist`, an address that contains `[` becomes `('', '')`, then the number of addresses must
/// be `1 + number of commas` (commas in a quoted name do not count) or the result is `[('', '')]`.
pub fn getaddresses(field: &str) -> Result<Vec<(String, String)>, RecursionLimit> {
    getaddresses_with_limit(field, EMAIL_PARSER_MAX_FRAMES)
}

/// [`getaddresses`] with an explicit frame limit (tests).
pub fn getaddresses_with_limit(
    field: &str,
    max_frames: usize,
) -> Result<Vec<(String, String)>, RecursionLimit> {
    let v = pre_parse_validation(field);
    let result = addresslist(&v, max_frames)?;
    let n = 1 + strip_quoted_realnames(&v)
        .iter()
        .filter(|c| **c == ',')
        .count();
    if result.len() != n {
        return Ok(vec![(String::new(), String::new())]);
    }
    Ok(result)
}

/// `email.utils.parseaddr(field, strict=True)` (Python 3.14): like [`getaddresses`], but the number of commas is not
/// checked and the result is `('', '')` when there is not exactly one address.
pub fn parseaddr(field: &str) -> Result<(String, String), RecursionLimit> {
    let mut found = addresslist(&pre_parse_validation(field), EMAIL_PARSER_MAX_FRAMES)?;
    Ok(match found.len() {
        1 => found.remove(0),
        _ => Default::default(),
    })
}

/// `frappe.utils.parse_addr`: the name (`None` when there is no valid address) and the address. The address comes from
/// `parseaddr`, or is the first address visible in the text. Parentheses nested too deeply (`RecursionError`) give an
/// empty address.
pub fn parse_addr(text: &str) -> (Option<String>, String) {
    let (_, email) = parseaddr(text).unwrap_or_default();
    let found = if is_address(&email) {
        email
    } else {
        match first_address(text).filter(|a| is_address(a)) {
            Some(address) => address.to_owned(),
            None => return (None, email),
        }
    };
    // `get_name_from_email_string`: the rest of the text without the characters outside `EMAIL_NAME_PATTERN`.
    let name: String = text
        .replace(&found, "")
        .chars()
        .filter(|c| {
            c.is_ascii_alphanumeric() || "/_' ".contains(*c) || ('\u{c0}'..='\u{24f}').contains(c)
        })
        .collect();
    let name = py_strip(&name);
    let name = if name.is_empty() { &found } else { name };
    (Some(name.to_owned()), found)
}

/// `check_format`: there is a `.` after the last `@`, and at least four characters after that `@`.
fn is_address(email: &str) -> bool {
    email.rsplit_once('@').is_some_and(|(local, domain)| {
        !local.is_empty() && domain.contains('.') && domain.chars().count() > 3
    })
}

/// First match of `EMAIL_STRING_PATTERN`: `[a-zA-Z0-9_.+-]+@[a-zA-Z0-9-]+\.[a-zA-Z0-9-.]+`.
pub fn first_address(text: &str) -> Option<&str> {
    let is_label = |c: char| c.is_ascii_alphanumeric() || c == '-';
    text.match_indices('@').find_map(|(at, _)| {
        let is_local = |c: char| c.is_ascii_alphanumeric() || "_.+-".contains(c);
        let start = text[..at].trim_end_matches(is_local).len();
        let domain = &text[at + 1..];
        let label = domain.len() - domain.trim_start_matches(is_label).len();
        let rest = domain[label..].strip_prefix('.')?;
        let tail = rest.len() - rest.trim_start_matches(|c| is_label(c) || c == '.').len();
        (start < at && label > 0 && tail > 0).then(|| &text[start..at + 1 + label + 1 + tail])
    })
}

/// `email.utils._pre_parse_validation([field])[0]`.
fn pre_parse_validation(field: &str) -> Vec<char> {
    let v: Vec<char> = field.chars().collect();
    if check_parenthesis(&v) {
        v
    } else {
        "('', '')".chars().collect()
    }
}

/// `_post_parse_validation(_AddressList(field).addresslist)`.
fn addresslist(field: &[char], max_frames: usize) -> Result<Vec<(String, String)>, RecursionLimit> {
    if field.is_empty() {
        return Ok(Vec::new());
    }
    let mut parser = AddrlistClass {
        field,
        pos: 0,
        commentlist: Vec::new(),
        frames: 0,
        max_frames,
    };
    let mut found = parser.getaddrlist()?;
    for pair in &mut found {
        if pair.1.contains('[') {
            *pair = Default::default();
        }
    }
    Ok(found)
}

/// Non-ASCII characters that match `[a-z]` under `re.IGNORECASE` (Python `str` pattern): `İ`, `ı`, `ſ`, `K`
/// (table `email_alnum_non_ascii` of the oracle corpus).
pub const IGNORECASE_EXTRA: [char; 4] = ['\u{130}', '\u{131}', '\u{17f}', '\u{212a}'];

/// `[a-z0-9]` with `re.IGNORECASE`.
fn email_alnum(c: char) -> bool {
    c.is_ascii_alphanumeric() || IGNORECASE_EXTRA.contains(&c)
}

/// ``[a-z0-9!#$%&'*+/=?^_`{|}~-]`` with `re.IGNORECASE`.
fn email_atom(c: char) -> bool {
    email_alnum(c) || "!#$%&'*+/=?^_`{|}~-".contains(c)
}

/// A whole domain label `[a-z0-9](?:[a-z0-9-]*[a-z0-9])?`.
fn email_label(s: &str) -> bool {
    let (Some(first), Some(last)) = (s.chars().next(), s.chars().last()) else {
        return false;
    };
    email_alnum(first) && email_alnum(last) && s.chars().all(|c| email_alnum(c) || c == '-')
}

/// `EMAIL_MATCH_PATTERN.match(addr)` (only the start of the text is anchored): the local part `atom+(\.atom+)*` up to
/// the first `@`, then at least one label followed by `.` and one starting character of the next label.
pub fn email_match(addr: &str) -> bool {
    let Some((local, domain)) = addr.split_once('@') else {
        return false;
    };
    if !local
        .split('.')
        .all(|part| !part.is_empty() && part.chars().all(email_atom))
    {
        return false;
    }
    let segs: Vec<&str> = domain.split('.').collect();
    for k in 1..segs.len() {
        if !email_label(segs[k - 1]) {
            return false;
        }
        if segs[k].chars().next().is_some_and(email_alnum) {
            return true;
        }
    }
    false
}

/// `validate_email_address(email_str, throw=True)` for `str`: the result is the valid addresses joined with `", "`.
pub fn validate_email_address(email_str: &str) -> FrappeResult<String> {
    validate_email_address_with(email_str, EMAIL_PARSER_MAX_FRAMES)
}

/// [`validate_email_address`] with the parser frame limit of the calling path ([`EmailFrames::max_frames`]).
pub fn validate_email_address_with(email_str: &str, max_frames: usize) -> FrappeResult<String> {
    let email_str = py_strip(email_str).replace(['\n', '\r'], ",");
    let mut out: Vec<String> = Vec::new();
    for (name, addr) in getaddresses_with_limit(&email_str, max_frames)? {
        if addr.is_empty() {
            let shown = if name.is_empty() { &email_str } else { &name };
            return Err(FrappeError::throw(
                ExcType::InvalidEmailAddressError,
                format!("{} is not a valid Email Address", escape_html(shown)),
            ));
        }
        if addr.contains("undisclosed-recipient") {
            continue;
        }
        if !email_match(&addr) {
            return Err(FrappeError::throw(
                ExcType::InvalidEmailAddressError,
                format!("{} is not a valid Email Address", escape_html(&addr)),
            ));
        }
        out.push(addr);
    }
    Ok(out.join(", "))
}

/// `validate_email_address(email_str)` without `throw`: invalid addresses are skipped.
pub fn valid_email_addresses(email_str: &str) -> FrappeResult<String> {
    let email_str = py_strip(email_str).replace(['\n', '\r'], ",");
    let mut out = Vec::new();
    for (_, addr) in getaddresses_with_limit(&email_str, EMAIL_PARSER_MAX_FRAMES)? {
        if !addr.contains("undisclosed-recipient") && email_match(&addr) {
            out.push(addr);
        }
    }
    Ok(out.join(", "))
}

/// Python `\w` (`str` pattern).
pub fn is_py_word(c: char) -> bool {
    in_ranges(PY_WORD_RANGES, c)
}

fn in_ranges(ranges: &[(u32, u32)], c: char) -> bool {
    let cp = u32::from(c);
    ranges
        .binary_search_by(|&(a, b)| {
            if cp < a {
                Ordering::Greater
            } else if cp > b {
                Ordering::Less
            } else {
                Ordering::Equal
            }
        })
        .is_ok()
}

/// `PERSON_NAME_PATTERN.match(name)` (`^[\w][\w\'\-]*( \w[\w\'\-]*)*$`): words separated by exactly one space, each
/// word starts with `\w` and continues with `\w`, `'`, or `-`.
pub fn person_name_match(name: &str) -> bool {
    name.split(' ').all(|word| {
        let mut chars = word.chars();
        chars.next().is_some_and(is_py_word)
            && chars.all(|c| is_py_word(c) || c == '\'' || c == '-')
    })
}

/// `validate_name(name, throw=True)`.
pub fn validate_name(value: &Value) -> FrappeResult<bool> {
    if !pyval::truthy(value) {
        return Ok(false);
    }
    let Some(s) = pyval::as_str(value) else {
        return Err(attribute_error(value, "strip"));
    };
    let name = py_strip(s);
    if !person_name_match(name) {
        return Err(FrappeError::throw(
            ExcType::InvalidNameError,
            format!("{name} is not a valid Name"),
        ));
    }
    Ok(true)
}

/// `PHONE_NUMBER_PATTERN.match(phone)` (`([0-9\ \+\_\-\,\.\*\#\(\)]){1,20}$`).
pub fn phone_match(phone: &str) -> bool {
    let n = phone.chars().count();
    (1..=20).contains(&n)
        && phone
            .chars()
            .all(|c| c.is_ascii_digit() || " +_-,.*#()".contains(c))
}

/// `validate_phone_number(phone_number, throw=True)` (Data option `Phone`): a value that is not a `str` goes through
/// `str()`.
pub fn validate_phone_number(value: &Value) -> FrappeResult<bool> {
    if !pyval::truthy(value) {
        return Ok(false);
    }
    let text = match pyval::as_str(value) {
        Some(s) => s.to_owned(),
        None => py_str(value),
    };
    let phone = py_strip(&text);
    if !phone_match(phone) {
        return Err(FrappeError::throw(
            ExcType::InvalidPhoneNumberError,
            format!("{phone} is not a valid Phone Number"),
        ));
    }
    Ok(true)
}

/// The parts of `urllib.parse.urlparse(url)` that `validate_url` reads.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UrlParts {
    pub scheme: String,
    pub netloc: String,
    pub path: String,
    pub params: String,
}

/// `urllib.parse.uses_params`.
const USES_PARAMS: [&str; 16] = [
    "", "ftp", "hdl", "prospero", "http", "imap", "https", "shttp", "rtsp", "rtsps", "rtspu",
    "sip", "sips", "mms", "sftp", "tel",
];

fn is_scheme_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.')
}

/// `urllib.parse.urlparse(url)` for `str` (Python 3.14). `Err` = the `ValueError` message.
pub fn urlparse(url: &str) -> Result<UrlParts, String> {
    // `_urlsplit`: lstrip C0 control/space, drop `\t\r\n`.
    let trimmed = url.trim_start_matches(|c: char| c <= ' ');
    let mut url: String = trimmed
        .chars()
        .filter(|c| !matches!(c, '\t' | '\r' | '\n'))
        .collect();
    let mut scheme = String::new();
    if let Some(i) = url.find(':')
        && i > 0
        && url.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
        && url[..i].chars().all(is_scheme_char)
    {
        scheme = url[..i].to_ascii_lowercase();
        url = url[i + 1..].to_owned();
    }
    let mut netloc = String::new();
    if let Some(rest) = url.strip_prefix("//") {
        let delim = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        netloc = rest[..delim].to_owned();
        url = rest[delim..].to_owned();
        let open = netloc.contains('[');
        let close = netloc.contains(']');
        if open != close {
            return Err("Invalid IPv6 URL".to_owned());
        }
        if open && close {
            check_bracketed_netloc(&netloc)?;
        }
    }
    if let Some((u, _fragment)) = url.split_once('#') {
        url = u.to_owned();
    }
    if let Some((u, _query)) = url.split_once('?') {
        url = u.to_owned();
    }
    check_netloc(&netloc)?;
    let mut params = String::new();
    if USES_PARAMS.contains(&scheme.as_str()) && url.contains(';') {
        let (u, p) = split_params(&url);
        params = p;
        url = u;
    }
    Ok(UrlParts {
        scheme,
        netloc,
        path: url,
        params,
    })
}

/// `_splitparams(url, allow_none=True)` (params `None` become `""` in `ParseResult`).
fn split_params(url: &str) -> (String, String) {
    let i = if let Some(slash) = url.rfind('/') {
        match url[slash..].find(';') {
            Some(j) => slash + j,
            None => return (url.to_owned(), String::new()),
        }
    } else {
        match url.find(';') {
            Some(j) => j,
            None => return (url.to_owned(), String::new()),
        }
    };
    (url[..i].to_owned(), url[i + 1..].to_owned())
}

/// `_checknetloc(netloc)`: a non-ASCII netloc whose NFKC form produces `/?#@:` is rejected. Canonical composition
/// never swallows those characters (the corpus `nfkc_compose_danger` is empty), so a check per character is enough.
fn check_netloc(netloc: &str) -> Result<(), String> {
    if netloc.is_ascii() {
        return Ok(());
    }
    if netloc.chars().any(|c| in_ranges(NFKC_NETLOC_DANGER, c)) {
        return Err(format!(
            "netloc '{netloc}' contains invalid characters under NFKC normalization"
        ));
    }
    Ok(())
}

/// `_check_bracketed_netloc(netloc)`.
fn check_bracketed_netloc(netloc: &str) -> Result<(), String> {
    let hostname_and_port = netloc.rsplit_once('@').map_or(netloc, |(_, h)| h);
    let hostname = match hostname_and_port.split_once('[') {
        Some((before, bracketed)) => {
            if !before.is_empty() {
                return Err("Invalid IPv6 URL".to_owned());
            }
            let (hostname, port) = bracketed.split_once(']').unwrap_or((bracketed, ""));
            if !port.is_empty() && !port.starts_with(':') {
                return Err("Invalid IPv6 URL".to_owned());
            }
            hostname
        }
        None => hostname_and_port
            .split_once(':')
            .map_or(hostname_and_port, |(h, _)| h),
    };
    check_bracketed_host(hostname)
}

/// `_check_bracketed_host(hostname)`.
fn check_bracketed_host(hostname: &str) -> Result<(), String> {
    if let Some(rest) = hostname
        .strip_prefix('v')
        .or_else(|| hostname.strip_prefix('V'))
    {
        // `\A[vV][a-fA-F0-9]+\..+\z`
        let hex = rest.bytes().take_while(u8::is_ascii_hexdigit).count();
        let ok = hex > 0
            && rest[hex..]
                .strip_prefix('.')
                .is_some_and(|tail| !tail.is_empty() && !tail.contains('\n'));
        if !ok {
            return Err("IPvFuture address is invalid".to_owned());
        }
        return Ok(());
    }
    if ipv4_ok(hostname) {
        return Err("An IPv4 address cannot be in brackets".to_owned());
    }
    if !ipv6_ok(hostname) {
        return Err(format!(
            "{} does not appear to be an IPv4 or IPv6 address",
            py_repr_str(hostname)
        ));
    }
    Ok(())
}

/// `ipaddress.IPv4Address(s)` succeeds: four ASCII decimal octets, no leading zeros, at most 255.
fn ipv4_ok(s: &str) -> bool {
    let octets: Vec<&str> = s.split('.').collect();
    octets.len() == 4
        && octets.iter().all(|o| {
            !o.is_empty()
                && o.len() <= 3
                && o.bytes().all(|b| b.is_ascii_digit())
                && !(o.len() > 1 && o.starts_with('0'))
                && o.parse::<u16>().is_ok_and(|v| v <= 255)
        })
}

/// `ipaddress.IPv6Address(s)` succeeds (`_split_scope_id`, `_ip_int_from_string`, `_parse_hextet`).
fn ipv6_ok(s: &str) -> bool {
    let addr = match s.split_once('%') {
        None => s,
        Some((a, scope)) => {
            if scope.is_empty() || scope.contains('%') {
                return false;
            }
            a
        }
    };
    if addr.is_empty() || addr.chars().count() > 45 {
        return false;
    }
    let mut parts: Vec<&str> = addr.split(':').collect();
    if parts.len() < 3 {
        return false;
    }
    if parts.last().is_some_and(|p| p.contains('.')) {
        if !parts.pop().is_some_and(ipv4_ok) {
            return false;
        }
        parts.push("0");
        parts.push("0");
    }
    if parts.len() > 9 {
        return false;
    }
    let last = parts.len() - 1;
    let mut skip_index = None;
    for (i, p) in parts.iter().enumerate().take(last).skip(1) {
        if p.is_empty() {
            if skip_index.is_some() {
                return false;
            }
            skip_index = Some(i);
        }
    }
    let (hi, lo) = match skip_index {
        Some(si) => {
            let mut hi = si;
            let mut lo = parts.len() - si - 1;
            if parts[0].is_empty() {
                hi -= 1;
                if hi > 0 {
                    return false;
                }
            }
            if parts[last].is_empty() {
                lo -= 1;
                if lo > 0 {
                    return false;
                }
            }
            if hi + lo >= 8 {
                return false;
            }
            (hi, lo)
        }
        None => {
            if parts.len() != 8 || parts[0].is_empty() || parts[last].is_empty() {
                return false;
            }
            (parts.len(), 0)
        }
    };
    let hextet_ok =
        |h: &&str| !h.is_empty() && h.len() <= 4 && h.bytes().all(|b| b.is_ascii_hexdigit());
    parts[..hi].iter().all(hextet_ok) && parts[parts.len() - lo..].iter().all(hextet_ok)
}

/// `validate_url(txt, throw=True)`: `urlparse` on a value that is not a `str` fails in `_coerce_args` (`x.decode`).
pub fn validate_url(value: &Value) -> FrappeResult<bool> {
    let Some(txt) = pyval::as_str(value) else {
        return Err(attribute_error(value, "decode"));
    };
    let url = urlparse(txt).map_err(|m| FrappeError::new(ExcType::ValueError, m))?;
    let valid = (!url.scheme.is_empty() && (!url.netloc.is_empty() || !url.path.is_empty()))
        || txt.starts_with('/');
    if !valid {
        return Err(FrappeError::throw(
            ExcType::ValidationError,
            format!("'{}' is not a valid URL", bold(txt)),
        ));
    }
    Ok(true)
}

/// Python `int(s) % 97` for the text of an encoded IBAN: Unicode decimal digits and spaces are normalised
/// (`_PyUnicode_TransformDecimalAndSpaceToASCII`), ASCII spaces at the edges, a sign, single `_` between digits, and
/// the limit of 4300 digits (`sys.get_int_max_str_digits()`). `None` = `ValueError`.
fn py_int_mod97(s: &str) -> Option<u32> {
    let ascii = to_ascii_decimal(s)?;
    let t = ascii.trim_matches(|c: char| matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0b' | '\x0c'));
    let (negative, digits) = match t.as_bytes().first() {
        Some(b'-') => (true, &t[1..]),
        Some(b'+') => (false, &t[1..]),
        _ => (false, t),
    };
    let bytes = digits.as_bytes();
    if bytes.is_empty() {
        return None;
    }
    let mut r: u32 = 0;
    let mut count = 0usize;
    for (i, &b) in bytes.iter().enumerate() {
        if b == b'_' {
            let prev = i.checked_sub(1).and_then(|j| bytes.get(j));
            let next = bytes.get(i + 1);
            if !prev.is_some_and(u8::is_ascii_digit) || !next.is_some_and(u8::is_ascii_digit) {
                return None;
            }
            continue;
        }
        if !b.is_ascii_digit() {
            return None;
        }
        count += 1;
        r = (r * 10 + u32::from(b - b'0')) % 97;
    }
    if count > 4300 {
        return None;
    }
    Some(if negative { (97 - r) % 97 } else { r })
}

/// `is_valid_iban(iban)` for `str`.
pub fn is_valid_iban(iban: &str) -> bool {
    if iban.is_empty() {
        return false;
    }
    let upper: Vec<char> = iban.replace(' ', "").to_uppercase().chars().collect();
    let (head, tail) = upper.split_at(upper.len().min(4));
    let mut encoded = String::with_capacity(upper.len() * 2);
    for &c in tail.iter().chain(head) {
        if c.is_ascii_uppercase() {
            encoded.push_str(&(u32::from(c) - 55).to_string());
        } else {
            encoded.push(c);
        }
    }
    py_int_mod97(&encoded) == Some(1)
}

/// `validate_iban(iban, throw=True)`: a value that is not a `str` fails in `iban.replace`.
pub fn validate_iban(value: &Value) -> FrappeResult<bool> {
    let valid = if !pyval::truthy(value) {
        false
    } else {
        match pyval::as_str(value) {
            Some(s) => is_valid_iban(s),
            None => return Err(attribute_error(value, "replace")),
        }
    };
    if !valid {
        return Err(FrappeError::throw(
            ExcType::ValidationError,
            format!("'{}' is not a valid IBAN", bold(&py_str(value))),
        ));
    }
    Ok(true)
}

/// Python `re` `\w` (`str` pattern, Unicode 16.0.0): `str.isalnum()` or `_`. Generated from the oracle's interpreter
/// (`tests/data/validators_gen.py`, key `word_ranges`).
#[rustfmt::skip]
pub const PY_WORD_RANGES: &[(u32, u32)] = &[
    (0x30, 0x39), (0x41, 0x5A), (0x5F, 0x5F), (0x61, 0x7A), (0xAA, 0xAA), (0xB2, 0xB3), (0xB5, 0xB5), (0xB9, 0xBA),
    (0xBC, 0xBE), (0xC0, 0xD6), (0xD8, 0xF6), (0xF8, 0x2C1), (0x2C6, 0x2D1), (0x2E0, 0x2E4), (0x2EC, 0x2EC),
    (0x2EE, 0x2EE), (0x370, 0x374), (0x376, 0x377), (0x37A, 0x37D), (0x37F, 0x37F), (0x386, 0x386), (0x388, 0x38A),
    (0x38C, 0x38C), (0x38E, 0x3A1), (0x3A3, 0x3F5), (0x3F7, 0x481), (0x48A, 0x52F), (0x531, 0x556), (0x559, 0x559),
    (0x560, 0x588), (0x5D0, 0x5EA), (0x5EF, 0x5F2), (0x620, 0x64A), (0x660, 0x669), (0x66E, 0x66F), (0x671, 0x6D3),
    (0x6D5, 0x6D5), (0x6E5, 0x6E6), (0x6EE, 0x6FC), (0x6FF, 0x6FF), (0x710, 0x710), (0x712, 0x72F), (0x74D, 0x7A5),
    (0x7B1, 0x7B1), (0x7C0, 0x7EA), (0x7F4, 0x7F5), (0x7FA, 0x7FA), (0x800, 0x815), (0x81A, 0x81A), (0x824, 0x824),
    (0x828, 0x828), (0x840, 0x858), (0x860, 0x86A), (0x870, 0x887), (0x889, 0x88E), (0x8A0, 0x8C9), (0x904, 0x939),
    (0x93D, 0x93D), (0x950, 0x950), (0x958, 0x961), (0x966, 0x96F), (0x971, 0x980), (0x985, 0x98C), (0x98F, 0x990),
    (0x993, 0x9A8), (0x9AA, 0x9B0), (0x9B2, 0x9B2), (0x9B6, 0x9B9), (0x9BD, 0x9BD), (0x9CE, 0x9CE), (0x9DC, 0x9DD),
    (0x9DF, 0x9E1), (0x9E6, 0x9F1), (0x9F4, 0x9F9), (0x9FC, 0x9FC), (0xA05, 0xA0A), (0xA0F, 0xA10), (0xA13, 0xA28),
    (0xA2A, 0xA30), (0xA32, 0xA33), (0xA35, 0xA36), (0xA38, 0xA39), (0xA59, 0xA5C), (0xA5E, 0xA5E), (0xA66, 0xA6F),
    (0xA72, 0xA74), (0xA85, 0xA8D), (0xA8F, 0xA91), (0xA93, 0xAA8), (0xAAA, 0xAB0), (0xAB2, 0xAB3), (0xAB5, 0xAB9),
    (0xABD, 0xABD), (0xAD0, 0xAD0), (0xAE0, 0xAE1), (0xAE6, 0xAEF), (0xAF9, 0xAF9), (0xB05, 0xB0C), (0xB0F, 0xB10),
    (0xB13, 0xB28), (0xB2A, 0xB30), (0xB32, 0xB33), (0xB35, 0xB39), (0xB3D, 0xB3D), (0xB5C, 0xB5D), (0xB5F, 0xB61),
    (0xB66, 0xB6F), (0xB71, 0xB77), (0xB83, 0xB83), (0xB85, 0xB8A), (0xB8E, 0xB90), (0xB92, 0xB95), (0xB99, 0xB9A),
    (0xB9C, 0xB9C), (0xB9E, 0xB9F), (0xBA3, 0xBA4), (0xBA8, 0xBAA), (0xBAE, 0xBB9), (0xBD0, 0xBD0), (0xBE6, 0xBF2),
    (0xC05, 0xC0C), (0xC0E, 0xC10), (0xC12, 0xC28), (0xC2A, 0xC39), (0xC3D, 0xC3D), (0xC58, 0xC5A), (0xC5D, 0xC5D),
    (0xC60, 0xC61), (0xC66, 0xC6F), (0xC78, 0xC7E), (0xC80, 0xC80), (0xC85, 0xC8C), (0xC8E, 0xC90), (0xC92, 0xCA8),
    (0xCAA, 0xCB3), (0xCB5, 0xCB9), (0xCBD, 0xCBD), (0xCDD, 0xCDE), (0xCE0, 0xCE1), (0xCE6, 0xCEF), (0xCF1, 0xCF2),
    (0xD04, 0xD0C), (0xD0E, 0xD10), (0xD12, 0xD3A), (0xD3D, 0xD3D), (0xD4E, 0xD4E), (0xD54, 0xD56), (0xD58, 0xD61),
    (0xD66, 0xD78), (0xD7A, 0xD7F), (0xD85, 0xD96), (0xD9A, 0xDB1), (0xDB3, 0xDBB), (0xDBD, 0xDBD), (0xDC0, 0xDC6),
    (0xDE6, 0xDEF), (0xE01, 0xE30), (0xE32, 0xE33), (0xE40, 0xE46), (0xE50, 0xE59), (0xE81, 0xE82), (0xE84, 0xE84),
    (0xE86, 0xE8A), (0xE8C, 0xEA3), (0xEA5, 0xEA5), (0xEA7, 0xEB0), (0xEB2, 0xEB3), (0xEBD, 0xEBD), (0xEC0, 0xEC4),
    (0xEC6, 0xEC6), (0xED0, 0xED9), (0xEDC, 0xEDF), (0xF00, 0xF00), (0xF20, 0xF33), (0xF40, 0xF47), (0xF49, 0xF6C),
    (0xF88, 0xF8C), (0x1000, 0x102A), (0x103F, 0x1049), (0x1050, 0x1055), (0x105A, 0x105D), (0x1061, 0x1061),
    (0x1065, 0x1066), (0x106E, 0x1070), (0x1075, 0x1081), (0x108E, 0x108E), (0x1090, 0x1099), (0x10A0, 0x10C5),
    (0x10C7, 0x10C7), (0x10CD, 0x10CD), (0x10D0, 0x10FA), (0x10FC, 0x1248), (0x124A, 0x124D), (0x1250, 0x1256),
    (0x1258, 0x1258), (0x125A, 0x125D), (0x1260, 0x1288), (0x128A, 0x128D), (0x1290, 0x12B0), (0x12B2, 0x12B5),
    (0x12B8, 0x12BE), (0x12C0, 0x12C0), (0x12C2, 0x12C5), (0x12C8, 0x12D6), (0x12D8, 0x1310), (0x1312, 0x1315),
    (0x1318, 0x135A), (0x1369, 0x137C), (0x1380, 0x138F), (0x13A0, 0x13F5), (0x13F8, 0x13FD), (0x1401, 0x166C),
    (0x166F, 0x167F), (0x1681, 0x169A), (0x16A0, 0x16EA), (0x16EE, 0x16F8), (0x1700, 0x1711), (0x171F, 0x1731),
    (0x1740, 0x1751), (0x1760, 0x176C), (0x176E, 0x1770), (0x1780, 0x17B3), (0x17D7, 0x17D7), (0x17DC, 0x17DC),
    (0x17E0, 0x17E9), (0x17F0, 0x17F9), (0x1810, 0x1819), (0x1820, 0x1878), (0x1880, 0x1884), (0x1887, 0x18A8),
    (0x18AA, 0x18AA), (0x18B0, 0x18F5), (0x1900, 0x191E), (0x1946, 0x196D), (0x1970, 0x1974), (0x1980, 0x19AB),
    (0x19B0, 0x19C9), (0x19D0, 0x19DA), (0x1A00, 0x1A16), (0x1A20, 0x1A54), (0x1A80, 0x1A89), (0x1A90, 0x1A99),
    (0x1AA7, 0x1AA7), (0x1B05, 0x1B33), (0x1B45, 0x1B4C), (0x1B50, 0x1B59), (0x1B83, 0x1BA0), (0x1BAE, 0x1BE5),
    (0x1C00, 0x1C23), (0x1C40, 0x1C49), (0x1C4D, 0x1C7D), (0x1C80, 0x1C8A), (0x1C90, 0x1CBA), (0x1CBD, 0x1CBF),
    (0x1CE9, 0x1CEC), (0x1CEE, 0x1CF3), (0x1CF5, 0x1CF6), (0x1CFA, 0x1CFA), (0x1D00, 0x1DBF), (0x1E00, 0x1F15),
    (0x1F18, 0x1F1D), (0x1F20, 0x1F45), (0x1F48, 0x1F4D), (0x1F50, 0x1F57), (0x1F59, 0x1F59), (0x1F5B, 0x1F5B),
    (0x1F5D, 0x1F5D), (0x1F5F, 0x1F7D), (0x1F80, 0x1FB4), (0x1FB6, 0x1FBC), (0x1FBE, 0x1FBE), (0x1FC2, 0x1FC4),
    (0x1FC6, 0x1FCC), (0x1FD0, 0x1FD3), (0x1FD6, 0x1FDB), (0x1FE0, 0x1FEC), (0x1FF2, 0x1FF4), (0x1FF6, 0x1FFC),
    (0x2070, 0x2071), (0x2074, 0x2079), (0x207F, 0x2089), (0x2090, 0x209C), (0x2102, 0x2102), (0x2107, 0x2107),
    (0x210A, 0x2113), (0x2115, 0x2115), (0x2119, 0x211D), (0x2124, 0x2124), (0x2126, 0x2126), (0x2128, 0x2128),
    (0x212A, 0x212D), (0x212F, 0x2139), (0x213C, 0x213F), (0x2145, 0x2149), (0x214E, 0x214E), (0x2150, 0x2189),
    (0x2460, 0x249B), (0x24EA, 0x24FF), (0x2776, 0x2793), (0x2C00, 0x2CE4), (0x2CEB, 0x2CEE), (0x2CF2, 0x2CF3),
    (0x2CFD, 0x2CFD), (0x2D00, 0x2D25), (0x2D27, 0x2D27), (0x2D2D, 0x2D2D), (0x2D30, 0x2D67), (0x2D6F, 0x2D6F),
    (0x2D80, 0x2D96), (0x2DA0, 0x2DA6), (0x2DA8, 0x2DAE), (0x2DB0, 0x2DB6), (0x2DB8, 0x2DBE), (0x2DC0, 0x2DC6),
    (0x2DC8, 0x2DCE), (0x2DD0, 0x2DD6), (0x2DD8, 0x2DDE), (0x2E2F, 0x2E2F), (0x3005, 0x3007), (0x3021, 0x3029),
    (0x3031, 0x3035), (0x3038, 0x303C), (0x3041, 0x3096), (0x309D, 0x309F), (0x30A1, 0x30FA), (0x30FC, 0x30FF),
    (0x3105, 0x312F), (0x3131, 0x318E), (0x3192, 0x3195), (0x31A0, 0x31BF), (0x31F0, 0x31FF), (0x3220, 0x3229),
    (0x3248, 0x324F), (0x3251, 0x325F), (0x3280, 0x3289), (0x32B1, 0x32BF), (0x3400, 0x4DBF), (0x4E00, 0xA48C),
    (0xA4D0, 0xA4FD), (0xA500, 0xA60C), (0xA610, 0xA62B), (0xA640, 0xA66E), (0xA67F, 0xA69D), (0xA6A0, 0xA6EF),
    (0xA717, 0xA71F), (0xA722, 0xA788), (0xA78B, 0xA7CD), (0xA7D0, 0xA7D1), (0xA7D3, 0xA7D3), (0xA7D5, 0xA7DC),
    (0xA7F2, 0xA801), (0xA803, 0xA805), (0xA807, 0xA80A), (0xA80C, 0xA822), (0xA830, 0xA835), (0xA840, 0xA873),
    (0xA882, 0xA8B3), (0xA8D0, 0xA8D9), (0xA8F2, 0xA8F7), (0xA8FB, 0xA8FB), (0xA8FD, 0xA8FE), (0xA900, 0xA925),
    (0xA930, 0xA946), (0xA960, 0xA97C), (0xA984, 0xA9B2), (0xA9CF, 0xA9D9), (0xA9E0, 0xA9E4), (0xA9E6, 0xA9FE),
    (0xAA00, 0xAA28), (0xAA40, 0xAA42), (0xAA44, 0xAA4B), (0xAA50, 0xAA59), (0xAA60, 0xAA76), (0xAA7A, 0xAA7A),
    (0xAA7E, 0xAAAF), (0xAAB1, 0xAAB1), (0xAAB5, 0xAAB6), (0xAAB9, 0xAABD), (0xAAC0, 0xAAC0), (0xAAC2, 0xAAC2),
    (0xAADB, 0xAADD), (0xAAE0, 0xAAEA), (0xAAF2, 0xAAF4), (0xAB01, 0xAB06), (0xAB09, 0xAB0E), (0xAB11, 0xAB16),
    (0xAB20, 0xAB26), (0xAB28, 0xAB2E), (0xAB30, 0xAB5A), (0xAB5C, 0xAB69), (0xAB70, 0xABE2), (0xABF0, 0xABF9),
    (0xAC00, 0xD7A3), (0xD7B0, 0xD7C6), (0xD7CB, 0xD7FB), (0xF900, 0xFA6D), (0xFA70, 0xFAD9), (0xFB00, 0xFB06),
    (0xFB13, 0xFB17), (0xFB1D, 0xFB1D), (0xFB1F, 0xFB28), (0xFB2A, 0xFB36), (0xFB38, 0xFB3C), (0xFB3E, 0xFB3E),
    (0xFB40, 0xFB41), (0xFB43, 0xFB44), (0xFB46, 0xFBB1), (0xFBD3, 0xFD3D), (0xFD50, 0xFD8F), (0xFD92, 0xFDC7),
    (0xFDF0, 0xFDFB), (0xFE70, 0xFE74), (0xFE76, 0xFEFC), (0xFF10, 0xFF19), (0xFF21, 0xFF3A), (0xFF41, 0xFF5A),
    (0xFF66, 0xFFBE), (0xFFC2, 0xFFC7), (0xFFCA, 0xFFCF), (0xFFD2, 0xFFD7), (0xFFDA, 0xFFDC), (0x10000, 0x1000B),
    (0x1000D, 0x10026), (0x10028, 0x1003A), (0x1003C, 0x1003D), (0x1003F, 0x1004D), (0x10050, 0x1005D),
    (0x10080, 0x100FA), (0x10107, 0x10133), (0x10140, 0x10178), (0x1018A, 0x1018B), (0x10280, 0x1029C),
    (0x102A0, 0x102D0), (0x102E1, 0x102FB), (0x10300, 0x10323), (0x1032D, 0x1034A), (0x10350, 0x10375),
    (0x10380, 0x1039D), (0x103A0, 0x103C3), (0x103C8, 0x103CF), (0x103D1, 0x103D5), (0x10400, 0x1049D),
    (0x104A0, 0x104A9), (0x104B0, 0x104D3), (0x104D8, 0x104FB), (0x10500, 0x10527), (0x10530, 0x10563),
    (0x10570, 0x1057A), (0x1057C, 0x1058A), (0x1058C, 0x10592), (0x10594, 0x10595), (0x10597, 0x105A1),
    (0x105A3, 0x105B1), (0x105B3, 0x105B9), (0x105BB, 0x105BC), (0x105C0, 0x105F3), (0x10600, 0x10736),
    (0x10740, 0x10755), (0x10760, 0x10767), (0x10780, 0x10785), (0x10787, 0x107B0), (0x107B2, 0x107BA),
    (0x10800, 0x10805), (0x10808, 0x10808), (0x1080A, 0x10835), (0x10837, 0x10838), (0x1083C, 0x1083C),
    (0x1083F, 0x10855), (0x10858, 0x10876), (0x10879, 0x1089E), (0x108A7, 0x108AF), (0x108E0, 0x108F2),
    (0x108F4, 0x108F5), (0x108FB, 0x1091B), (0x10920, 0x10939), (0x10980, 0x109B7), (0x109BC, 0x109CF),
    (0x109D2, 0x10A00), (0x10A10, 0x10A13), (0x10A15, 0x10A17), (0x10A19, 0x10A35), (0x10A40, 0x10A48),
    (0x10A60, 0x10A7E), (0x10A80, 0x10A9F), (0x10AC0, 0x10AC7), (0x10AC9, 0x10AE4), (0x10AEB, 0x10AEF),
    (0x10B00, 0x10B35), (0x10B40, 0x10B55), (0x10B58, 0x10B72), (0x10B78, 0x10B91), (0x10BA9, 0x10BAF),
    (0x10C00, 0x10C48), (0x10C80, 0x10CB2), (0x10CC0, 0x10CF2), (0x10CFA, 0x10D23), (0x10D30, 0x10D39),
    (0x10D40, 0x10D65), (0x10D6F, 0x10D85), (0x10E60, 0x10E7E), (0x10E80, 0x10EA9), (0x10EB0, 0x10EB1),
    (0x10EC2, 0x10EC4), (0x10F00, 0x10F27), (0x10F30, 0x10F45), (0x10F51, 0x10F54), (0x10F70, 0x10F81),
    (0x10FB0, 0x10FCB), (0x10FE0, 0x10FF6), (0x11003, 0x11037), (0x11052, 0x1106F), (0x11071, 0x11072),
    (0x11075, 0x11075), (0x11083, 0x110AF), (0x110D0, 0x110E8), (0x110F0, 0x110F9), (0x11103, 0x11126),
    (0x11136, 0x1113F), (0x11144, 0x11144), (0x11147, 0x11147), (0x11150, 0x11172), (0x11176, 0x11176),
    (0x11183, 0x111B2), (0x111C1, 0x111C4), (0x111D0, 0x111DA), (0x111DC, 0x111DC), (0x111E1, 0x111F4),
    (0x11200, 0x11211), (0x11213, 0x1122B), (0x1123F, 0x11240), (0x11280, 0x11286), (0x11288, 0x11288),
    (0x1128A, 0x1128D), (0x1128F, 0x1129D), (0x1129F, 0x112A8), (0x112B0, 0x112DE), (0x112F0, 0x112F9),
    (0x11305, 0x1130C), (0x1130F, 0x11310), (0x11313, 0x11328), (0x1132A, 0x11330), (0x11332, 0x11333),
    (0x11335, 0x11339), (0x1133D, 0x1133D), (0x11350, 0x11350), (0x1135D, 0x11361), (0x11380, 0x11389),
    (0x1138B, 0x1138B), (0x1138E, 0x1138E), (0x11390, 0x113B5), (0x113B7, 0x113B7), (0x113D1, 0x113D1),
    (0x113D3, 0x113D3), (0x11400, 0x11434), (0x11447, 0x1144A), (0x11450, 0x11459), (0x1145F, 0x11461),
    (0x11480, 0x114AF), (0x114C4, 0x114C5), (0x114C7, 0x114C7), (0x114D0, 0x114D9), (0x11580, 0x115AE),
    (0x115D8, 0x115DB), (0x11600, 0x1162F), (0x11644, 0x11644), (0x11650, 0x11659), (0x11680, 0x116AA),
    (0x116B8, 0x116B8), (0x116C0, 0x116C9), (0x116D0, 0x116E3), (0x11700, 0x1171A), (0x11730, 0x1173B),
    (0x11740, 0x11746), (0x11800, 0x1182B), (0x118A0, 0x118F2), (0x118FF, 0x11906), (0x11909, 0x11909),
    (0x1190C, 0x11913), (0x11915, 0x11916), (0x11918, 0x1192F), (0x1193F, 0x1193F), (0x11941, 0x11941),
    (0x11950, 0x11959), (0x119A0, 0x119A7), (0x119AA, 0x119D0), (0x119E1, 0x119E1), (0x119E3, 0x119E3),
    (0x11A00, 0x11A00), (0x11A0B, 0x11A32), (0x11A3A, 0x11A3A), (0x11A50, 0x11A50), (0x11A5C, 0x11A89),
    (0x11A9D, 0x11A9D), (0x11AB0, 0x11AF8), (0x11BC0, 0x11BE0), (0x11BF0, 0x11BF9), (0x11C00, 0x11C08),
    (0x11C0A, 0x11C2E), (0x11C40, 0x11C40), (0x11C50, 0x11C6C), (0x11C72, 0x11C8F), (0x11D00, 0x11D06),
    (0x11D08, 0x11D09), (0x11D0B, 0x11D30), (0x11D46, 0x11D46), (0x11D50, 0x11D59), (0x11D60, 0x11D65),
    (0x11D67, 0x11D68), (0x11D6A, 0x11D89), (0x11D98, 0x11D98), (0x11DA0, 0x11DA9), (0x11EE0, 0x11EF2),
    (0x11F02, 0x11F02), (0x11F04, 0x11F10), (0x11F12, 0x11F33), (0x11F50, 0x11F59), (0x11FB0, 0x11FB0),
    (0x11FC0, 0x11FD4), (0x12000, 0x12399), (0x12400, 0x1246E), (0x12480, 0x12543), (0x12F90, 0x12FF0),
    (0x13000, 0x1342F), (0x13441, 0x13446), (0x13460, 0x143FA), (0x14400, 0x14646), (0x16100, 0x1611D),
    (0x16130, 0x16139), (0x16800, 0x16A38), (0x16A40, 0x16A5E), (0x16A60, 0x16A69), (0x16A70, 0x16ABE),
    (0x16AC0, 0x16AC9), (0x16AD0, 0x16AED), (0x16B00, 0x16B2F), (0x16B40, 0x16B43), (0x16B50, 0x16B59),
    (0x16B5B, 0x16B61), (0x16B63, 0x16B77), (0x16B7D, 0x16B8F), (0x16D40, 0x16D6C), (0x16D70, 0x16D79),
    (0x16E40, 0x16E96), (0x16F00, 0x16F4A), (0x16F50, 0x16F50), (0x16F93, 0x16F9F), (0x16FE0, 0x16FE1),
    (0x16FE3, 0x16FE3), (0x17000, 0x187F7), (0x18800, 0x18CD5), (0x18CFF, 0x18D08), (0x1AFF0, 0x1AFF3),
    (0x1AFF5, 0x1AFFB), (0x1AFFD, 0x1AFFE), (0x1B000, 0x1B122), (0x1B132, 0x1B132), (0x1B150, 0x1B152),
    (0x1B155, 0x1B155), (0x1B164, 0x1B167), (0x1B170, 0x1B2FB), (0x1BC00, 0x1BC6A), (0x1BC70, 0x1BC7C),
    (0x1BC80, 0x1BC88), (0x1BC90, 0x1BC99), (0x1CCF0, 0x1CCF9), (0x1D2C0, 0x1D2D3), (0x1D2E0, 0x1D2F3),
    (0x1D360, 0x1D378), (0x1D400, 0x1D454), (0x1D456, 0x1D49C), (0x1D49E, 0x1D49F), (0x1D4A2, 0x1D4A2),
    (0x1D4A5, 0x1D4A6), (0x1D4A9, 0x1D4AC), (0x1D4AE, 0x1D4B9), (0x1D4BB, 0x1D4BB), (0x1D4BD, 0x1D4C3),
    (0x1D4C5, 0x1D505), (0x1D507, 0x1D50A), (0x1D50D, 0x1D514), (0x1D516, 0x1D51C), (0x1D51E, 0x1D539),
    (0x1D53B, 0x1D53E), (0x1D540, 0x1D544), (0x1D546, 0x1D546), (0x1D54A, 0x1D550), (0x1D552, 0x1D6A5),
    (0x1D6A8, 0x1D6C0), (0x1D6C2, 0x1D6DA), (0x1D6DC, 0x1D6FA), (0x1D6FC, 0x1D714), (0x1D716, 0x1D734),
    (0x1D736, 0x1D74E), (0x1D750, 0x1D76E), (0x1D770, 0x1D788), (0x1D78A, 0x1D7A8), (0x1D7AA, 0x1D7C2),
    (0x1D7C4, 0x1D7CB), (0x1D7CE, 0x1D7FF), (0x1DF00, 0x1DF1E), (0x1DF25, 0x1DF2A), (0x1E030, 0x1E06D),
    (0x1E100, 0x1E12C), (0x1E137, 0x1E13D), (0x1E140, 0x1E149), (0x1E14E, 0x1E14E), (0x1E290, 0x1E2AD),
    (0x1E2C0, 0x1E2EB), (0x1E2F0, 0x1E2F9), (0x1E4D0, 0x1E4EB), (0x1E4F0, 0x1E4F9), (0x1E5D0, 0x1E5ED),
    (0x1E5F0, 0x1E5FA), (0x1E7E0, 0x1E7E6), (0x1E7E8, 0x1E7EB), (0x1E7ED, 0x1E7EE), (0x1E7F0, 0x1E7FE),
    (0x1E800, 0x1E8C4), (0x1E8C7, 0x1E8CF), (0x1E900, 0x1E943), (0x1E94B, 0x1E94B), (0x1E950, 0x1E959),
    (0x1EC71, 0x1ECAB), (0x1ECAD, 0x1ECAF), (0x1ECB1, 0x1ECB4), (0x1ED01, 0x1ED2D), (0x1ED2F, 0x1ED3D),
    (0x1EE00, 0x1EE03), (0x1EE05, 0x1EE1F), (0x1EE21, 0x1EE22), (0x1EE24, 0x1EE24), (0x1EE27, 0x1EE27),
    (0x1EE29, 0x1EE32), (0x1EE34, 0x1EE37), (0x1EE39, 0x1EE39), (0x1EE3B, 0x1EE3B), (0x1EE42, 0x1EE42),
    (0x1EE47, 0x1EE47), (0x1EE49, 0x1EE49), (0x1EE4B, 0x1EE4B), (0x1EE4D, 0x1EE4F), (0x1EE51, 0x1EE52),
    (0x1EE54, 0x1EE54), (0x1EE57, 0x1EE57), (0x1EE59, 0x1EE59), (0x1EE5B, 0x1EE5B), (0x1EE5D, 0x1EE5D),
    (0x1EE5F, 0x1EE5F), (0x1EE61, 0x1EE62), (0x1EE64, 0x1EE64), (0x1EE67, 0x1EE6A), (0x1EE6C, 0x1EE72),
    (0x1EE74, 0x1EE77), (0x1EE79, 0x1EE7C), (0x1EE7E, 0x1EE7E), (0x1EE80, 0x1EE89), (0x1EE8B, 0x1EE9B),
    (0x1EEA1, 0x1EEA3), (0x1EEA5, 0x1EEA9), (0x1EEAB, 0x1EEBB), (0x1F100, 0x1F10C), (0x1FBF0, 0x1FBF9),
    (0x20000, 0x2A6DF), (0x2A700, 0x2B739), (0x2B740, 0x2B81D), (0x2B820, 0x2CEA1), (0x2CEB0, 0x2EBE0),
    (0x2EBF0, 0x2EE5D), (0x2F800, 0x2FA1D), (0x30000, 0x3134A), (0x31350, 0x323AF),
];

/// Non-ASCII characters whose NFKC form contains one of `/?#@:` (`urllib.parse._checknetloc`), from the oracle's
/// interpreter (key `nfkc_netloc_danger`).
#[rustfmt::skip]
pub const NFKC_NETLOC_DANGER: &[(u32, u32)] = &[
    (0x2047, 0x2049), (0x2100, 0x2101), (0x2105, 0x2106), (0x2A74, 0x2A74), (0xFE13, 0xFE13), (0xFE16, 0xFE16),
    (0xFE55, 0xFE56), (0xFE5F, 0xFE5F), (0xFE6B, 0xFE6B), (0xFF03, 0xFF03), (0xFF0F, 0xFF0F), (0xFF1A, 0xFF1A),
    (0xFF1F, 0xFF20),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tables_are_sorted() {
        for table in [PY_WORD_RANGES, NFKC_NETLOC_DANGER] {
            assert!(table.windows(2).all(|w| w[0].1 < w[1].0));
            assert!(table.iter().all(|(a, b)| a <= b));
        }
    }

    #[test]
    fn alias_commentlist_getaddress() {
        // `oldcl` alias: the comments from getphraselist stay and are then added again by getaddrspec.
        assert_eq!(
            getaddresses("a(c)@b.co").unwrap(),
            vec![("c c".to_owned(), "a@b.co".to_owned())]
        );
    }

    #[test]
    fn parser_frame_limit() {
        let deep = format!("{}{}a@b.co", "(".repeat(2000), ")".repeat(2000));
        assert_eq!(getaddresses(&deep), Err(RecursionLimit));
        let shallow = format!("{}{}a@b.co", "(".repeat(3), ")".repeat(3));
        assert_eq!(
            getaddresses(&shallow).unwrap(),
            vec![(String::new(), "a@b.co".to_owned())]
        );
    }

    /// Review finding L1b-31: the first `n` that gives `RecursionError` per entry path is the same as on the oracle (11
    /// Dec 2026; two forms of nested comments).
    #[test]
    fn parser_frame_limit_per_path() {
        let first = |frames: EmailFrames, shape: u8| {
            (400..600).find(|&n| {
                let e = if shape == 1 {
                    format!("a{}{}@b.co", "(".repeat(n), ")".repeat(n))
                } else {
                    format!("{}{}a@b.co", "(".repeat(n), ")".repeat(n))
                };
                validate_email_address_with(&e, frames.max_frames())
                    .is_err_and(|e| e.exc == ExcType::RecursionError)
            })
        };
        for (frames, s1, s2) in [
            (EmailFrames::Save, 486, 486),
            (EmailFrames::SaveNew, 485, 486),
            (EmailFrames::Submit, 484, 485),
            (EmailFrames::SubmitNew, 484, 484),
            (EmailFrames::RestCreate, 489, 489),
            (EmailFrames::RestUpdate, 488, 489),
            // L1b-1 (S15 M4, 12 Dec 2026).
            (EmailFrames::RunDocMethod, 483, 483),
            (EmailFrames::RunDocMethodV2, 484, 484),
        ] {
            assert_eq!(
                (first(frames, 1), first(frames, 2)),
                (Some(s1), Some(s2)),
                "{frames:?}"
            );
        }
    }

    #[test]
    fn iban_int_python() {
        assert_eq!(py_int_mod97("1_0"), Some(10));
        assert_eq!(py_int_mod97("1__0"), None);
        assert_eq!(py_int_mod97("_1"), None);
        assert_eq!(py_int_mod97("-1"), Some(96));
        assert_eq!(py_int_mod97(" 98 "), Some(1));
        assert_eq!(py_int_mod97("٩٨"), Some(1));
        assert_eq!(py_int_mod97(""), None);
    }
}
