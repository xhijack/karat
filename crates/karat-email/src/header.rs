//! Header folding of `policy.SMTP` (`email/_header_value_parser.py`, `headerregistry.py`, Python 3.14): the value is
//! parsed into a token tree, then written with RFC 2047 encoded words in lines of limited length ([`MAX_LINE`]) or not.

use crate::mime::q_encode;
use base64::Engine;
use base64::alphabet;
use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig, general_purpose};
use karat_core::pystr::{is_py_space, splitlines};

/// `policy.SMTP.max_line_length`.
pub(crate) const MAX_LINE: usize = 78;
/// The length of an empty encoded word.
const CHROME: usize = "=?utf-8?q??=".len();
/// The nested comments that are accepted; Python stops with a `RecursionError`.
const MAX_COMMENT_DEPTH: usize = 100;
/// The length of encoded words and obsolete local-parts that is read, so that a repeated malformed shape does not walk
/// the whole value each time.
const WINDOW: usize = 4096;

/// A value that cannot become a header; its text is Python's `ValueError` message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct InvalidHeader(pub &'static str);

/// The `token_type` values that make a difference to folding or parsing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    List,
    /// The list with `as_ew_allowed = False`.
    Fixed,
    MessageId,
    Atom,
    Cfws,
    EncodedWord,
    Mailbox,
    QuotedString,
    Comment,
    Text,
    Vtext,
    Ptext,
    Space,
    /// A space between two encoded words (`EWWhiteSpaceTerminal`): not written.
    HiddenSpace,
    Separator,
}

#[derive(Debug, Clone)]
struct Token {
    kind: Kind,
    /// The content of a terminal.
    text: String,
    parts: Vec<Token>,
}

type Parsed<'a> = Option<(Token, &'a str)>;

impl Token {
    fn leaf(kind: Kind, text: &str) -> Self {
        Self {
            kind,
            text: text.to_owned(),
            parts: Vec::new(),
        }
    }

    fn list(kind: Kind, parts: Vec<Token>) -> Self {
        Self {
            kind,
            text: String::new(),
            parts,
        }
    }

    fn is_leaf(&self) -> bool {
        use Kind::*;
        matches!(
            self.kind,
            Text | Vtext | Ptext | Space | HiddenSpace | Separator
        )
    }

    fn write(&self, out: &mut String) {
        match self.kind {
            Kind::HiddenSpace => {}
            Kind::QuotedString => {
                let mut text = String::new();
                self.parts.iter().for_each(|p| p.write(&mut text));
                out.push('"');
                out.push_str(&escape(&text, &['\\', '"']));
                out.push('"');
            }
            Kind::Comment => {
                out.push('(');
                for part in &self.parts {
                    match part.kind {
                        Kind::Comment => part.write(out),
                        _ => out.push_str(&escape(&part.to_text(), &['\\', '(', ')'])),
                    }
                }
                out.push(')');
            }
            _ => {
                out.push_str(&self.text);
                self.parts.iter().for_each(|p| p.write(out));
            }
        }
    }

    fn to_text(&self) -> String {
        let mut out = String::new();
        self.write(&mut out);
        out
    }

    /// `as_ew_allowed`.
    fn may_encode(&self) -> bool {
        match self.kind {
            Kind::Fixed | Kind::MessageId | Kind::Separator => false,
            _ => self.parts.iter().all(Token::may_encode),
        }
    }

    fn starts_with_space(&self) -> bool {
        match self.kind {
            Kind::Space | Kind::HiddenSpace => self.text.starts_with(is_wsp),
            _ => self.parts.first().is_some_and(Token::starts_with_space),
        }
    }

    fn has(&self, test: &impl Fn(&Token) -> bool) -> bool {
        test(self) || self.parts.iter().any(|p| p.has(test))
    }

    fn with_leader(mut self, leader: Option<Token>) -> Self {
        self.parts.splice(0..0, leader);
        self
    }
}

fn escape(text: &str, special: &[char]) -> String {
    text.chars().fold(String::new(), |mut out, c| {
        if special.contains(&c) {
            out.push('\\');
        }
        out.push(c);
        out
    })
}

fn is_wsp(c: char) -> bool {
    matches!(c, ' ' | '\t')
}

fn is_cfws(c: char) -> bool {
    is_wsp(c) || c == '('
}

fn is_special(c: char) -> bool {
    "()<>@,:;.\\\"[]".contains(c)
}

fn ends_atom(c: char) -> bool {
    is_special(c) || is_wsp(c)
}

fn ends_phrase(c: char) -> bool {
    is_special(c) && !matches!(c, '.' | '"' | '(')
}

/// The text up to the first space.
fn word_len(value: &str) -> usize {
    value.find(is_wsp).unwrap_or(value.len())
}

// --- Encoded word ---

/// `_encoded_words.encode(text)`: `q`, unless base64 is at least five characters shorter.
fn encode_word(text: &str) -> String {
    let quoted = q_encode(text);
    if quoted.len() < text.len().div_ceil(3) * 4 + 5 {
        format!("=?utf-8?q?{quoted}?=")
    } else {
        format!("=?utf-8?b?{}?=", general_purpose::STANDARD.encode(text))
    }
}

/// `_encoded_words.decode` for `charset?cte?text`. Bytes that cannot be decoded become U+FFFD. Charsets other than
/// UTF-8 and Latin-1 are answered with `None` (DEV-69).
fn decode_word(word: &str) -> Option<String> {
    let mut parts = word.split('?');
    let (charset, cte, text) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() || !text.is_ascii() {
        return None;
    }
    let bytes = match cte {
        "q" | "Q" => decode_q(text),
        "b" | "B" => decode_b(text),
        _ => return None,
    };
    let charset = charset.split('*').next().unwrap_or_default();
    Some(match charset.to_ascii_lowercase().as_str() {
        "iso-8859-1" | "latin-1" | "latin1" => bytes.iter().map(|b| *b as char).collect(),
        "utf-8" | "utf8" | "us-ascii" | "ascii" => String::from_utf8_lossy(&bytes).into_owned(),
        _ => return None,
    })
}

fn decode_q(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    let mut rest = text;
    while let Some(b) = rest.bytes().next() {
        let hex = rest.strip_prefix('=').and_then(|r| r.get(..2));
        let hex = hex.filter(|h| h.bytes().all(|b| b.is_ascii_hexdigit()));
        let byte = hex.and_then(|h| u8::from_str_radix(h, 16).ok());
        rest = rest
            .get(if byte.is_some() { 3 } else { 1 }..)
            .unwrap_or_default();
        out.push(byte.unwrap_or(if b == b'_' { b' ' } else { b }));
    }
    out
}

fn decode_b(text: &str) -> Vec<u8> {
    let lenient = GeneralPurpose::new(
        &alphabet::STANDARD,
        GeneralPurposeConfig::new()
            .with_decode_allow_trailing_bits(true)
            .with_decode_padding_mode(DecodePaddingMode::Indifferent),
    );
    let is_code = |c: &char| c.is_ascii_alphanumeric() || matches!(c, '+' | '/');
    lenient
        .decode(text)
        .or_else(|_| lenient.decode(text.chars().filter(is_code).collect::<String>()))
        .unwrap_or_else(|_| text.as_bytes().to_vec())
}

enum NoWord {
    /// Not of the form `=?...?=`.
    Missing,
    /// Has the form of an encoded word, but cannot be decoded.
    Invalid,
}

/// `get_encoded_word`; the words in it are of type `kind`.
fn encoded_word(value: &str, kind: Kind) -> Result<(Token, &str), NoWord> {
    let find_end = |text: &str| {
        let window = &text.as_bytes()[..text.len().min(WINDOW)];
        window.windows(2).position(|w| w == b"?=")
    };
    let body = value.strip_prefix("=?").ok_or(NoWord::Missing)?;
    let mut end = find_end(body).ok_or(NoWord::Missing)?;
    let rest = &body[end + 2..];
    let starts_with_hex = rest.len() > 1 && rest.bytes().take(2).all(|b| b.is_ascii_hexdigit());
    if starts_with_hex && body[..end].matches('?').count() < 2 {
        // The first `?=` turns out to be `?` after `q` and an `=XX` escape.
        end += 2 + find_end(rest).unwrap_or(rest.len());
    }
    let text = decode_word(&body[..end]).ok_or(NoWord::Invalid)?;
    let mut text = text.as_str();
    let mut parts = Vec::new();
    while !text.is_empty() {
        let (part, rest) = if text.starts_with(is_wsp) {
            fws(text)
        } else {
            let (word, rest) = text.split_at(word_len(text));
            (Token::leaf(kind, word), rest)
        };
        parts.push(part);
        text = rest;
    }
    let rest = body.get(end + 2..).unwrap_or_default();
    Ok((Token::list(Kind::EncodedWord, parts), rest))
}

/// A match of `rfc2047_matcher`: `=?charset?q?...?=`.
fn has_encoded_word(text: &str) -> bool {
    let last = text.rfind("?=");
    text.match_indices("=?").any(|(at, _)| {
        let Some(cte) = text[at + 2..].find('?').map(|n| at + 2 + n + 1) else {
            return false;
        };
        let mut chars = text[cte..].chars();
        let is_cte = matches!(chars.next(), Some('q' | 'Q' | 'b' | 'B'));
        is_cte && chars.next() == Some('?') && last.is_some_and(|last| last >= cte + 2)
    })
}

fn hide_space_between_words(parts: &mut [Token]) {
    if let [.., word, space] = parts
        && word.kind == Kind::EncodedWord
        && space.kind == Kind::Space
    {
        space.kind = Kind::HiddenSpace;
    }
}

/// `get_unstructured`.
fn unstructured(mut value: &str) -> Token {
    let mut parts = Vec::new();
    while !value.is_empty() {
        let (token, rest) = if value.starts_with(is_wsp) {
            fws(value)
        } else {
            match encoded_word(value, Kind::Text) {
                Ok(word) => {
                    hide_space_between_words(&mut parts);
                    word
                }
                Err(reason) => {
                    let mut len = word_len(value);
                    if matches!(reason, NoWord::Missing) && has_encoded_word(&value[..len]) {
                        len = value.find("=?").filter(|n| *n > 0).unwrap_or(len);
                    }
                    (Token::leaf(Kind::Text, &value[..len]), &value[len..])
                }
            }
        };
        parts.push(token);
        value = rest;
    }
    Token::list(Kind::List, parts)
}

// --- Addresses ---

fn fws(value: &str) -> (Token, &str) {
    let rest = value.trim_start_matches(is_py_space);
    let space = &value[..value.len() - rest.len()];
    (Token::leaf(Kind::Space, space), rest)
}

/// `_get_ptext_to_endchars`: text without escapes up to a space or one of `ends`.
fn ptext<'a>(value: &'a str, ends: &[char]) -> (Token, &'a str) {
    let mut out = String::new();
    let mut escaped = false;
    let mut len = word_len(value);
    for (at, c) in value[..len].char_indices() {
        if c == '\\' && !escaped {
            escaped = true;
            continue;
        }
        if !escaped && ends.contains(&c) {
            len = at;
            break;
        }
        escaped = false;
        out.push(c);
    }
    (Token::leaf(Kind::Ptext, &out), &value[len..])
}

/// `get_comment`; its depth is already limited by [`address_list`].
fn comment(value: &str) -> (Token, &str) {
    let mut parts = Vec::new();
    let mut rest = &value[1..];
    while let Some(c) = rest.chars().next().filter(|c| *c != ')') {
        let (token, after) = match c {
            '(' => comment(rest),
            c if is_wsp(c) => fws(rest),
            _ => ptext(rest, &['(', ')']),
        };
        parts.push(token);
        rest = after;
    }
    let rest = rest.get(1..).unwrap_or_default();
    (Token::list(Kind::Comment, parts), rest)
}

/// `get_cfws` if present: spaces and comments.
fn cfws(mut value: &str) -> (Option<Token>, &str) {
    let mut parts = Vec::new();
    while value.starts_with(is_cfws) {
        let (token, rest) = match value.starts_with('(') {
            true => comment(value),
            false => fws(value),
        };
        parts.push(token);
        value = rest;
    }
    let token = (!parts.is_empty()).then(|| Token::list(Kind::Cfws, parts));
    (token, value)
}

/// A token between two [`cfws`].
fn padded<'a>(value: &'a str, kind: Kind, core: impl Fn(&'a str) -> Parsed<'a>) -> Parsed<'a> {
    let (before, value) = cfws(value);
    let (token, value) = core(value)?;
    let (after, value) = cfws(value);
    let parts = before.into_iter().chain([token]).chain(after).collect();
    Some((Token::list(kind, parts), value))
}

fn bare_quoted_string(value: &str) -> Parsed<'_> {
    let mut rest = value.strip_prefix('"')?;
    let mut parts = Vec::new();
    while !rest.is_empty() && !rest.starts_with('"') {
        let (token, after) = if rest.starts_with(is_wsp) {
            fws(rest)
        } else if let Ok(word) = encoded_word(rest, Kind::Vtext) {
            hide_space_between_words(&mut parts);
            word
        } else {
            ptext(rest, &['"'])
        };
        parts.push(token);
        rest = after;
    }
    let rest = rest.get(1..).unwrap_or_default();
    Some((Token::list(Kind::QuotedString, parts), rest))
}

fn atext(value: &str) -> Parsed<'_> {
    let len = value.find(ends_atom).unwrap_or(value.len());
    (len > 0).then(|| (Token::leaf(Kind::Text, &value[..len]), &value[len..]))
}

fn atom(value: &str) -> Parsed<'_> {
    padded(value, Kind::Atom, |v| {
        encoded_word(v, Kind::Vtext).ok().or_else(|| atext(v))
    })
}

fn dot_atom_text(value: &str) -> Parsed<'_> {
    let (first, mut rest) = atext(value)?;
    let mut parts = vec![first];
    while let Some(after) = rest.strip_prefix('.') {
        let (token, after) = atext(after)?;
        parts.push(Token::leaf(Kind::Text, "."));
        parts.push(token);
        rest = after;
    }
    Some((Token::list(Kind::List, parts), rest))
}

fn dot_atom(value: &str) -> Parsed<'_> {
    padded(value, Kind::List, |v| {
        let word = encoded_word(v, Kind::Vtext).ok();
        word.or_else(|| dot_atom_text(v))
    })
}

fn word(value: &str) -> Parsed<'_> {
    let (leader, value) = cfws(value);
    let (token, value) = match value.chars().next()? {
        '"' => padded(value, Kind::List, bare_quoted_string)?,
        c if is_special(c) => return None,
        _ => atom(value)?,
    };
    Some((token.with_leader(leader), value))
}

/// `get_phrase`, also the content of `get_display_name`.
fn phrase(value: &str) -> Parsed<'_> {
    let mut parts: Vec<Token> = Vec::new();
    let mut value = match word(value) {
        Some((token, rest)) => {
            parts.push(token);
            rest
        }
        None => value,
    };
    while !value.is_empty() && !value.starts_with(ends_phrase) {
        let (token, rest) = if let Some(rest) = value.strip_prefix('.') {
            (Token::leaf(Kind::Text, "."), rest)
        } else if let Some((token, rest)) = word(value) {
            let is_word = |t: Option<&Token>| t.is_some_and(|t| t.kind == Kind::EncodedWord);
            if is_word(token.parts.first())
                && let Some(last) = parts.last_mut().filter(|t| t.kind == Kind::Atom)
            {
                hide_atom_space(last);
            }
            (token, rest)
        } else {
            let (space, rest) = cfws(value);
            (space?, rest)
        };
        parts.push(token);
        value = rest;
    }
    Some((Token::list(Kind::List, parts), value))
}

/// The space at the end of an atom that contains an encoded word, in front of the next encoded word.
fn hide_atom_space(atom: &mut Token) {
    let text = atom.to_text();
    if let [.., word, space] = atom.parts.as_mut_slice()
        && word.kind == Kind::EncodedWord
        && space.kind == Kind::Cfws
        && !space.has(&|t| t.kind == Kind::Comment)
    {
        *space = Token::leaf(Kind::HiddenSpace, &text);
    }
}

fn local_part(value: &str) -> Parsed<'_> {
    let (leader, value) = cfws(value);
    let first = value.chars().next()?;
    let (token, rest) = match dot_atom(value).or_else(|| word(value)) {
        Some(found) => found,
        None if first != '\\' && ends_phrase(first) => return None,
        None => (Token::list(Kind::List, Vec::new()), value),
    };
    let token = token.with_leader(leader);
    let has_more = |v: &str| v.starts_with('\\') || !(v.is_empty() || v.starts_with(ends_phrase));
    if !has_more(rest) {
        return Some((Token::list(Kind::Fixed, vec![token]), rest));
    }
    // `get_obs_local_part` parses again from the start.
    let window = rest.char_indices().map(|(i, _)| i).find(|i| *i >= WINDOW);
    let (head, tail) = rest.split_at(window.unwrap_or(rest.len()));
    let whole = token.to_text() + head;
    let mut parts = Vec::new();
    let mut left = whole.as_str();
    while has_more(left) {
        let (token, after) = match left.chars().next() {
            Some('.') => (Token::leaf(Kind::Text, "."), &left[1..]),
            Some('\\') => (Token::leaf(Kind::Text, "\\"), &left[1..]),
            _ => match word(left) {
                Some(found) => found,
                None => {
                    let (space, after) = cfws(left);
                    (space?, after)
                }
            },
        };
        parts.push(token);
        left = after;
    }
    if left.len() > head.len() || (left.is_empty() && !tail.is_empty()) {
        return None;
    }
    let rest = &rest[head.len() - left.len()..];
    let token = Token::list(Kind::Fixed, vec![Token::list(Kind::Fixed, parts)]);
    Some((token, rest))
}

fn domain_literal(value: &str) -> Parsed<'_> {
    let mut parts = vec![Token::leaf(Kind::Text, "[")];
    let mut rest = value.strip_prefix('[')?;
    let space = |rest: &mut &str, parts: &mut Vec<Token>| {
        if rest.starts_with(is_wsp) {
            let (space, after) = fws(rest);
            parts.push(space);
            *rest = after;
        }
    };
    space(&mut rest, &mut parts);
    if !rest.is_empty() {
        let (text, after) = ptext(rest, &['[', ']']);
        parts.push(text);
        rest = after;
    }
    space(&mut rest, &mut parts);
    parts.push(Token::leaf(Kind::Text, "]"));
    if !rest.is_empty() {
        rest = rest.strip_prefix(']')?;
    }
    let (after, rest) = cfws(rest);
    parts.extend(after);
    Some((Token::list(Kind::Fixed, parts), rest))
}

fn domain(value: &str) -> Parsed<'_> {
    let (leader, value) = cfws(value);
    if value.starts_with('[') {
        let (token, rest) = domain_literal(value)?;
        let token = Token::list(Kind::Fixed, vec![token.with_leader(leader)]);
        return Some((token, rest));
    }
    let (token, mut rest) = dot_atom(value).or_else(|| atom(value))?;
    if rest.starts_with('@') {
        return None;
    }
    let mut parts = vec![token.with_leader(leader)];
    while let Some(after) = rest.strip_prefix('.') {
        let (token, after) = atom(after)?;
        parts.push(Token::leaf(Kind::Text, "."));
        parts.push(token);
        rest = after;
    }
    Some((Token::list(Kind::Fixed, parts), rest))
}

fn addr_spec(value: &str) -> Parsed<'_> {
    let (local, rest) = local_part(value)?;
    let Some(after) = rest.strip_prefix('@') else {
        return Some((Token::list(Kind::Fixed, vec![local]), rest));
    };
    let (domain, rest) = domain(after)?;
    let parts = vec![local, Token::leaf(Kind::Text, "@"), domain];
    Some((Token::list(Kind::Fixed, parts), rest))
}

/// `get_obs_route`: `@domain,@domain:`.
fn obs_route(mut value: &str) -> Parsed<'_> {
    let mut parts = Vec::new();
    let mut has_domain = false;
    loop {
        if let Some(rest) = value.strip_prefix(',') {
            parts.push(Token::leaf(Kind::Separator, ","));
            value = rest;
        } else if value.starts_with(is_cfws) {
            let (space, rest) = cfws(value);
            parts.extend(space);
            value = rest;
        } else if let Some(rest) = value.strip_prefix('@') {
            let (domain, rest) = domain(rest)?;
            parts.push(Token::leaf(Kind::Text, "@"));
            parts.push(domain);
            has_domain = true;
            value = rest;
        } else {
            let rest = value.strip_prefix(':').filter(|_| has_domain)?;
            parts.push(Token::leaf(Kind::Text, ":"));
            return Some((Token::list(Kind::List, parts), rest));
        }
    }
}

fn angle_addr(value: &str) -> Parsed<'_> {
    let (before, value) = cfws(value);
    let mut parts: Vec<Token> = before.into_iter().collect();
    let mut value = value.strip_prefix('<')?;
    parts.push(Token::leaf(Kind::Text, "<"));
    if !value.starts_with('>') {
        let (address, rest) = match addr_spec(value) {
            Some(found) => found,
            None => {
                let (route, rest) = obs_route(value)?;
                parts.push(route);
                addr_spec(rest)?
            }
        };
        parts.push(address);
        value = rest;
    }
    parts.push(Token::leaf(Kind::Text, ">"));
    let (after, value) = cfws(value.strip_prefix('>').unwrap_or(value));
    parts.extend(after);
    Some((Token::list(Kind::List, parts), value))
}

fn name_addr(value: &str) -> Parsed<'_> {
    let (mut leader, mut value) = cfws(value);
    let mut parts = Vec::new();
    match value.chars().next()? {
        '<' => {}
        c if ends_phrase(c) => return None,
        _ => {
            let (mut name, rest) = phrase(value)?;
            match name.parts.first_mut().filter(|t| !t.is_leaf()) {
                Some(first) => drop(first.parts.splice(0..0, leader.take())),
                None => name = name.with_leader(leader.take()),
            }
            parts.push(name);
            value = rest;
        }
    }
    let (address, value) = angle_addr(value)?;
    parts.push(address.with_leader(leader));
    Some((Token::list(Kind::List, parts), value))
}

fn mailbox(value: &str) -> Parsed<'_> {
    let (token, rest) = name_addr(value).or_else(|| addr_spec(value))?;
    Some((Token::list(Kind::Mailbox, vec![token]), rest))
}

/// `get_invalid_mailbox`: everything up to one of `ends`.
fn invalid_mailbox<'a>(mut value: &'a str, ends: &[char]) -> Parsed<'a> {
    let mut parts = Vec::new();
    while let Some(c) = value.chars().next().filter(|c| !ends.contains(c)) {
        let (token, rest) = match ends_phrase(c) {
            true => (Token::leaf(Kind::Text, &value[..1]), &value[1..]),
            false => phrase(value)?,
        };
        parts.push(token);
        value = rest;
    }
    Some((Token::list(Kind::Mailbox, parts), value))
}

/// The content of a comma separated list: `get_address_list`, or `get_mailbox_list` up to `;`.
fn separated<'a>(
    mut value: &'a str,
    ends: &[char],
    item: impl Fn(&'a str) -> Parsed<'a>,
) -> Option<(Vec<Token>, &'a str)> {
    let mut parts = Vec::new();
    while !value.is_empty() && !(value.starts_with(';') && ends.contains(&';')) {
        if let Some((token, rest)) = item(value) {
            parts.push(token);
            value = rest;
        } else {
            let (leader, rest) = cfws(value);
            value = rest;
            if value.is_empty() || value.starts_with(ends) {
                parts.extend(leader);
            } else {
                let (token, rest) = invalid_mailbox(value, ends)?;
                parts.push(token.with_leader(leader));
                value = rest;
            }
        }
        if !value.is_empty() && !value.starts_with(ends) {
            let (token, rest) = invalid_mailbox(value, ends)?;
            parts.push(token);
            value = rest;
        }
        if let Some(rest) = value.strip_prefix(',') {
            parts.push(Token::leaf(Kind::Separator, ","));
            value = rest;
        }
    }
    Some((parts, value))
}

fn group(value: &str) -> Parsed<'_> {
    let (name, rest) = phrase(value)?;
    let mut rest = rest.strip_prefix(':')?;
    let mut parts = vec![name, Token::leaf(Kind::Text, ":")];
    if !rest.starts_with(';') {
        let (leader, after) = cfws(rest);
        let (members, after) = separated(after, &[',', ';'], mailbox)?;
        let has_mailbox = members.iter().any(|t| t.kind == Kind::Mailbox);
        let members = Token::list(Kind::List, members).with_leader(leader);
        parts.push(match has_mailbox {
            true => Token::list(Kind::List, vec![members]),
            false => members,
        });
        rest = after;
    }
    parts.push(Token::leaf(Kind::Text, ";"));
    let (after, rest) = cfws(rest.get(1..).unwrap_or_default());
    parts.extend(after);
    Some((Token::list(Kind::List, parts), rest))
}

/// Depth limit of [`comment`], which is recursive. An overestimate: a `(` outside a comment is counted too.
fn check_comments(value: &str) -> Result<(), InvalidHeader> {
    let (mut depth, mut last) = (0usize, ' ');
    for c in value.chars() {
        match c {
            '(' => depth += 1,
            ')' if last != '\\' => depth = depth.saturating_sub(1),
            _ => {}
        }
        if depth > MAX_COMMENT_DEPTH {
            return Err(InvalidHeader("comments are nested too deeply"));
        }
        last = c;
    }
    Ok(())
}

fn address_list(value: &str) -> Result<Token, InvalidHeader> {
    check_comments(value)?;
    let address = |v| {
        let (token, rest) = group(v).or_else(|| mailbox(v))?;
        Some((Token::list(Kind::List, vec![token]), rest))
    };
    let parts = separated(value, &[','], address);
    let (parts, _) = parts.ok_or(InvalidHeader("expected address"))?;
    let tree = Token::list(Kind::List, parts);
    // CR/LF can only come from an encoded word (`headerregistry.Address`).
    match tree.has(&|t| t.text.contains(['\r', '\n'])) {
        true => Err(InvalidHeader(
            "invalid arguments; address parts cannot contain CR or LF",
        )),
        false => Ok(tree),
    }
}

/// `parse_message_ids`: `<id>` is never split.
fn message_ids(mut value: &str) -> Result<Token, InvalidHeader> {
    check_comments(value)?;
    let mut parts = Vec::new();
    while !value.is_empty() {
        if let Some(rest) = value.strip_prefix(',') {
            parts.push(Token::leaf(Kind::Space, " "));
            value = rest;
            continue;
        }
        let id_len = value.strip_prefix('<').and_then(|id| {
            let end = id.find(['<', '>', ' ', '\t'])?;
            (id[end..].starts_with('>') && id[..end].contains('@')).then_some(end + 1)
        });
        let Some(len) = id_len else {
            parts.push(Token::list(Kind::MessageId, vec![unstructured(value)]));
            break;
        };
        let (space, rest) = cfws(&value[len + 1..]);
        let id = [&value[..1], &value[1..=len]].map(|t| Token::leaf(Kind::Text, t));
        let id = id.into_iter().chain(space).collect();
        parts.push(Token::list(Kind::MessageId, id));
        value = rest;
    }
    Ok(Token::list(Kind::List, parts))
}

// --- Folding ---

/// The result lines, with the length of the last line in characters.
struct Lines {
    lines: Vec<String>,
    len: usize,
    max: usize,
}

impl Lines {
    fn room(&self) -> usize {
        self.max.saturating_sub(self.len)
    }

    fn last(&self) -> &str {
        self.lines.last().map_or("", String::as_str)
    }

    fn push(&mut self, text: &str) {
        self.len += text.chars().count();
        match self.lines.last_mut() {
            Some(line) => line.push_str(text),
            None => self.lines.push(text.to_owned()),
        }
    }

    fn start(&mut self, text: &str) {
        self.lines.push(String::new());
        self.len = 0;
        self.push(text);
    }

    /// Cut the last line from byte `at`; the result is the text that was cut off.
    fn cut(&mut self, at: usize) -> String {
        let Some(line) = self.lines.last_mut().filter(|l| l.is_char_boundary(at)) else {
            return String::new();
        };
        let tail = line.split_off(at);
        self.len = self.len.saturating_sub(tail.chars().count());
        tail
    }

    /// `_steal_trailing_WSP_if_exists`; a line that becomes empty is dropped.
    fn steal_space(&mut self) -> String {
        if !self.last().ends_with(is_wsp) {
            return String::new();
        }
        let space = self.cut(self.last().len() - 1);
        if self.last().is_empty() {
            self.lines.pop();
        }
        space
    }

    /// `_fold_as_ew`: write `text` as encoded words, joined with the one that starts at `last_word` of the last line.
    /// The result is the start of the last encoded word on the last line.
    fn encode(&mut self, text: &str, last_word: Option<usize>, after_word: bool) -> usize {
        let mut text = text.to_owned();
        // A longer encoded word is not joined any more, so that a line without a limit stays linear.
        let last_word = last_word.filter(|at| self.last().len() - at <= WINDOW);
        if let Some(at) = last_word {
            text = unstructured(&(self.cut(at) + &text)).to_text();
        } else if after_word {
            let space = self.cut(self.last().trim_end_matches(is_wsp).len());
            if !space.is_empty() {
                self.push(" ");
            }
            text.insert_str(0, &space);
        } else if text.starts_with(is_wsp) {
            if self.len == self.max {
                let space = self.steal_space();
                self.start(&space);
            }
            let rest = text.split_off(1);
            self.push(&text);
            text = rest;
        }
        let trailing = match text.ends_with(is_wsp) {
            true => text.split_off(text.len() - 1),
            false => String::new(),
        };
        let mut last_word = last_word.unwrap_or(self.last().len());
        let mut rest = text.as_str();
        while !rest.is_empty() {
            let room = self.room();
            if room <= CHROME {
                let space = self.steal_space();
                self.start(if space.is_empty() { " " } else { &space });
                last_word = self.last().len();
                continue;
            }
            let prefix = |chars: usize| {
                let end = rest
                    .char_indices()
                    .nth(chars)
                    .map_or(rest.len(), |(i, _)| i);
                &rest[..end]
            };
            let mut chars = room - CHROME;
            let mut word = encode_word(prefix(chars));
            while word.len() > room {
                chars -= 1;
                word = encode_word(prefix(chars));
            }
            self.push(&word);
            rest = &rest[prefix(chars).len()..];
            if !rest.is_empty() {
                self.start(" ");
                last_word = self.last().len();
            }
        }
        self.push(&trailing);
        last_word
    }
}

/// The content of a part that is split: quotes and brackets become tokens of their own.
fn unpacked(part: Token) -> Vec<Token> {
    let ptext = |text: &str| Token::leaf(Kind::Ptext, text);
    let (open, special, close): (_, &[char], _) = match part.kind {
        Kind::QuotedString => ("\"", &['\\', '"'], "\""),
        Kind::Comment => ("(", &['\\', '(', ')'], ")"),
        _ => return part.parts,
    };
    let is_comment = part.kind == Kind::Comment;
    let parts = part
        .parts
        .into_iter()
        .map(|t| match is_comment && t.kind != Kind::Ptext {
            true => t,
            false => ptext(&escape(&t.to_text(), special)),
        });
    [ptext(open)]
        .into_iter()
        .chain(parts)
        .chain([ptext(close)])
        .collect()
}

/// `_refold_parse_tree`; `max` characters per line.
fn refold(parts: Vec<Token>, max: usize) -> Vec<String> {
    let mut lines = Lines {
        lines: vec![String::new()],
        len: 0,
        max,
    };
    // `None` closes a part that may not be written as an encoded word.
    let mut stack: Vec<Option<Token>> = parts.into_iter().rev().map(Some).collect();
    let mut blocked = 0usize;
    let mut last_word = None;
    let mut after_word = false;
    let mut encode = false;
    while let Some(part) = stack.pop() {
        let Some(part) = part else {
            blocked -= 1;
            continue;
        };
        let text = part.to_text();
        let has_newline = text.contains(['\r', '\n']);
        let has_special =
            matches!(part.kind, Kind::Ptext | Kind::Vtext) && text.contains(is_special);
        encode |= has_newline || has_special || !text.is_ascii();
        if encode && blocked == 0 {
            let may_encode = part.may_encode();
            if !may_encode {
                encode = false;
                last_word = None;
                let folded = match part.kind {
                    Kind::Separator => Vec::new(),
                    Kind::MessageId => vec![text.clone()],
                    _ => refold(part.parts.clone(), max),
                };
                if let [line] = folded.as_slice() {
                    if line.chars().count() > lines.room() {
                        let space = lines.steal_space();
                        lines.start(&space);
                    }
                    lines.push(line);
                    after_word = false;
                    continue;
                }
            }
            if !part.is_leaf() {
                encode = false;
                stack.extend(part.parts.into_iter().rev().map(Some));
                continue;
            }
            if may_encode {
                encode = false;
                if !text.is_empty() {
                    last_word = Some(lines.encode(&text, last_word, after_word));
                    after_word = true;
                }
                continue;
            }
        }
        let is_blank = text.chars().all(is_wsp);
        let len = text.chars().count();
        if len <= lines.room() {
            lines.push(&text);
            after_word &= is_blank;
            continue;
        }
        if part.kind != Kind::Separator && len < max {
            let space = lines.steal_space();
            if !space.is_empty() || part.starts_with_space() {
                lines.start(&(space + &text));
                after_word &= is_blank;
                last_word = None;
                continue;
            }
        }
        if !part.is_leaf() {
            if !part.may_encode() {
                blocked += 1;
                stack.push(None);
            }
            stack.extend(unpacked(part).into_iter().rev().map(Some));
            continue;
        }
        if blocked == 0 && part.may_encode() {
            encode = true;
            stack.push(Some(part));
            continue;
        }
        let space = lines.steal_space();
        if !space.is_empty() || part.starts_with_space() {
            lines.start(&(space + &text));
        } else {
            lines.push(&text);
        }
        after_word &= is_blank;
    }
    lines.lines
}

/// `policy.SMTP.fold(name, header_store_parse(name, value))` with `max` characters per line, and CRLF at the end.
pub(crate) fn fold(name: &str, value: &str, max: usize) -> Result<String, InvalidHeader> {
    if value.contains(['\r', '\n']) || splitlines(value).len() > 1 {
        return Err(InvalidHeader(
            "Header values may not contain linefeed or carriage return characters",
        ));
    }
    let tree = match name.to_ascii_lowercase().as_str() {
        "content-type" => return Ok(fold_content_type(name, value, max)),
        "from" | "sender" | "to" | "cc" | "bcc" | "reply-to" => address_list(value)?,
        "message-id" | "in-reply-to" | "references" => message_ids(value)?,
        _ => unstructured(value),
    };
    let label = [name, ":"].map(|t| Token::leaf(Kind::Text, t));
    let mut parts = vec![Token::list(Kind::Fixed, label.into())];
    if !tree.parts.is_empty() {
        let space = Token::leaf(Kind::Space, " ");
        parts.push(Token::list(Kind::Cfws, vec![space]));
    }
    parts.push(tree);
    Ok(refold(parts, max).join("\r\n") + "\r\n")
}

/// `_fold_mime_parameters`: the type stays on the first line, parameters that do not fit move to the next line. Only
/// for values `type; name="value"` written by this crate; there is no RFC 2231 splitting.
fn fold_content_type(name: &str, value: &str, max: usize) -> String {
    let line = format!("{name}: {value}\r\n");
    if line.len() - 2 <= max {
        return line;
    }
    line.replace("; ", ";\r\n ")
}

/// The value of an unstructured header with its encoded words decoded.
pub(crate) fn decode(value: &str) -> String {
    unstructured(value).to_text()
}
