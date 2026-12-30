//! The part of `cssutils` that Premailer uses: reads `<style>` and `style` attributes, then writes the values back in
//! normal form. Written from the behaviour observed in the oracle (`tests/data/email.oracle.json`), not from its code.
//! A value that is not recognised drops its property, same as cssutils; the remaining differences are in DEV-69.

use karat_core::html::SanitizeError;
use std::collections::HashMap;

/// Element visits while matching selectors, and per eight bytes compared or copied, per document (DEV-69).
const WORK: usize = 20_000_000;
/// CSS bytes that may be written to the document, on top of eight times the length of the source (DEV-69).
const GROWTH: usize = 4 * 1024 * 1024;

/// The cost allowance of one document. A small stylesheet can touch all elements, or copy one block to thousands of
/// selectors.
#[derive(Debug)]
pub(crate) struct Budget {
    work: usize,
    output: usize,
}

impl Budget {
    /// For a document of `len` bytes.
    pub const fn new(len: usize) -> Self {
        Self {
            work: WORK,
            output: GROWTH.saturating_add(len.saturating_mul(8)),
        }
    }

    pub fn spend(&mut self, units: usize) -> Result<(), SanitizeError> {
        let left = self.work.checked_sub(units);
        self.work = left.ok_or(SanitizeError::TooComplex)?;
        Ok(())
    }

    pub fn read(&mut self, bytes: usize) -> Result<(), SanitizeError> {
        self.spend(bytes / 8 + 1)
    }

    pub fn copy(&mut self, bytes: usize) -> Result<(), SanitizeError> {
        let left = self.output.checked_sub(bytes);
        self.output = left.ok_or(SanitizeError::TooComplex)?;
        self.read(bytes)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Declaration {
    pub name: String,
    pub value: String,
    pub important: bool,
}

impl Declaration {
    /// The value with ` !important`.
    pub fn text(&self) -> String {
        match self.important {
            true => format!("{} !important", self.value),
            false => self.value.clone(),
        }
    }
}

/// The stylesheet content that Premailer uses; at-rules other than `@media` are ignored.
#[derive(Debug)]
pub(crate) enum Rule {
    Style {
        selectors: Vec<String>,
        declarations: Vec<Declaration>,
    },
    /// The normalised `@media` text with all its properties `!important`.
    Media(String),
}

/// The length of one unit at the start of `css`: a comment, quoted text, `\x`, or one character.
fn unit(css: &str) -> usize {
    if let Some(comment) = css.strip_prefix("/*") {
        return comment.find("*/").map_or(css.len(), |n| n + 4);
    }
    let mut chars = css.chars();
    match chars.next() {
        Some(quote @ ('"' | '\'')) => {
            let mut escaped = false;
            for (i, c) in css.char_indices().skip(1) {
                match c {
                    _ if escaped => escaped = false,
                    '\\' => escaped = true,
                    c if c == quote => return i + 1,
                    _ => {}
                }
            }
            css.len()
        }
        Some('\\') => 1 + chars.next().map_or(0, char::len_utf8),
        Some(c) => c.len_utf8(),
        None => 0,
    }
}

/// The first position outside brackets whose character `stop` recognises, or the end of the text.
fn find_top(css: &str, stop: impl Fn(char) -> bool) -> usize {
    let (mut at, mut depth) = (0, 0usize);
    while let Some(c) = css[at..].chars().next() {
        if depth == 0 && stop(c) {
            return at;
        }
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth = depth.saturating_sub(1),
            _ => {}
        }
        at += unit(&css[at..]);
    }
    css.len()
}

fn is_blank(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0c')
}

/// The text after leading spaces and comments.
fn skip_blank(css: &str) -> &str {
    let mut rest = css.trim_start_matches(is_blank);
    while rest.starts_with("/*") {
        rest = rest[unit(rest)..].trim_start_matches(is_blank);
    }
    rest
}

/// `cssutils.parseString(css)`.
pub(crate) fn stylesheet(css: &str, budget: &mut Budget) -> Result<Vec<Rule>, SanitizeError> {
    let mut rules = Vec::new();
    let mut rest = css;
    loop {
        rest = skip_blank(rest);
        if let Some(after) = rest
            .strip_prefix("<!--")
            .or_else(|| rest.strip_prefix("-->"))
        {
            rest = after;
            continue;
        }
        let is_at = rest.starts_with('@');
        let open = find_top(rest, |c| c == '{' || (is_at && c == ';'));
        if open == rest.len() {
            return Ok(rules);
        }
        let (prelude, block) = rest.split_at(open);
        if let Some(after) = block.strip_prefix(';') {
            rest = after;
            continue;
        }
        let close = 1 + find_top(&block[1..], |c| c == '}');
        let body = &block[1..close];
        rest = block.get(close + 1..).unwrap_or_default();
        if is_at {
            if let Some(query) = media_query(prelude) {
                rules.push(Rule::Media(media(&query, body, budget)?));
            }
        } else if let Some(selectors) = selector_list(prelude) {
            rules.push(Rule::Style {
                selectors: selectors.split(',').map(|s| s.trim().to_owned()).collect(),
                declarations: declarations(body),
            });
        }
    }
}

/// The normalised `@media` condition, or `None` for another at-rule.
fn media_query(prelude: &str) -> Option<String> {
    let name = prelude
        .get(..6)
        .filter(|n| n.eq_ignore_ascii_case("@media"))?;
    let mut out = String::new();
    for c in prelude[name.len()..].chars() {
        match c {
            ',' | ':' => {
                out.truncate(out.trim_end().len());
                out.push(c);
                out.push(' ');
            }
            c if is_blank(c) => {
                if !out.is_empty() && !out.ends_with([' ', '(']) {
                    out.push(' ');
                }
            }
            ')' => {
                out.truncate(out.trim_end().len());
                out.push(')');
            }
            c => out.push(c),
        }
    }
    out.truncate(out.trim_end().len());
    Some(out)
}

/// `CSSMediaRule.cssText` after Premailer has marked all its properties `!important`; empty if it has no content.
fn media(query: &str, body: &str, budget: &mut Budget) -> Result<String, SanitizeError> {
    let mut out = String::new();
    let mut rest = body;
    loop {
        rest = rest.trim_start_matches(is_blank);
        if rest.starts_with("/*") {
            let (comment, after) = rest.split_at(unit(rest));
            out.push_str(&format!("    {comment}\n"));
            rest = after;
            continue;
        }
        let open = find_top(rest, |c| c == '{');
        if open == rest.len() {
            break;
        }
        let (prelude, block) = rest.split_at(open);
        let close = 1 + find_top(&block[1..], |c| c == '}');
        let declarations = declarations(&block[1..close]);
        rest = block.get(close + 1..).unwrap_or_default();
        let selectors = selector_list(prelude).filter(|_| !prelude.starts_with('@'));
        if let Some(selectors) = selectors.filter(|_| !declarations.is_empty()) {
            let lines: Vec<String> = declarations
                .iter()
                .map(|d| format!("        {}: {} !important", d.name, d.value))
                .collect();
            out.push_str(&format!(
                "    {selectors} {{\n{}\n        }}\n",
                lines.join(";\n")
            ));
        }
        budget.copy(open + close)?;
    }
    Ok(match out.is_empty() {
        true => String::new(),
        false => format!("@media {query} {{\n{out}    }}"),
    })
}

/// Selectors in normal form (`a > b, c[d~=e]`), or `None` if any one is invalid: the whole rule is dropped.
/// Comments are kept. The caller splits them at every comma like Premailer, also a comma inside a comment.
fn selector_list(text: &str) -> Option<String> {
    let mut out = String::new();
    let mut rest = text.trim_matches(is_blank);
    // Since the last comma or combinator: a simple selector was seen, a space after it, and a pseudo-element.
    let (mut is_open, mut blank, mut closed) = (false, false, false);
    while let Some(c) = rest.chars().next() {
        let len = match c {
            _ if is_blank(c) => {
                blank = true;
                if is_open && !out.ends_with(' ') {
                    out.push(' ');
                }
                c.len_utf8()
            }
            _ if rest.starts_with("/*") => {
                let len = unit(rest);
                out.push_str(&rest[..len]);
                len
            }
            '>' | '+' | '~' | ',' => {
                if !is_open {
                    return None;
                }
                out.truncate(out.trim_end_matches(' ').len());
                match c {
                    ',' => out.push_str(", "),
                    _ => out.extend([' ', c, ' ']),
                }
                (is_open, blank, closed) = (false, false, false);
                1
            }
            _ => {
                let is_first = !is_open || blank;
                if closed && !is_first {
                    return None;
                }
                let (simple, len) = simple_selector(rest, is_first, false)?;
                closed = simple.starts_with("::");
                out.push_str(&simple);
                (is_open, blank) = (true, false);
                len
            }
        };
        rest = &rest[len..];
    }
    is_open.then_some(out)
}

/// One simple selector at the start of `text`: its normal form, and its source length. `is_first`: the start of
/// `a.b:c`, the only place for an element name and `*`. `is_nested`: inside `:not(...)`, which accepts no other
/// functions.
fn simple_selector(text: &str, is_first: bool, is_nested: bool) -> Option<(String, usize)> {
    let named = |skip: usize| {
        let len = skip + ident_len(&text[skip..], true)?;
        Some((
            text[..skip].to_owned() + &unescape(&text[skip..len], false)?,
            len,
        ))
    };
    match text.chars().next()? {
        '*' if is_first => Some(("*".to_owned(), 1)),
        '|' if is_first => named(1),
        '.' => named(1),
        '#' => {
            let len = 1 + name_len(&text[1..]);
            (len > 1).then_some(())?;
            Some((unescape(&text[..len], false)?, len))
        }
        '[' => {
            let end = 1 + find_top(&text[1..], |c| c == ']');
            text.get(end..).filter(|t| !t.is_empty())?;
            Some((attribute_selector(&text[1..end])?, end + 1))
        }
        ':' => {
            let colons = if text.starts_with("::") { 2 } else { 1 };
            let len = colons + ident_len(&text[colons..], true)?;
            let name = unescape(&text[colons..len], true)?.to_lowercase();
            let mut out = text[..colons].to_owned() + &name;
            let Some(after) = text[len..].strip_prefix('(').filter(|_| !is_nested) else {
                return (!text[len..].starts_with('(')).then_some((out, len));
            };
            let end = find_top(after, |c| c == ')');
            after.get(end..).filter(|t| !t.is_empty())?;
            let arguments = match &text[..len] {
                ":not" => negated(&after[..end])?,
                _ => arguments(&after[..end])?,
            };
            out.extend(["(", &arguments, ")"]);
            Some((out, len + 1 + end + 1))
        }
        _ if is_first => named(0),
        _ => None,
    }
}

/// The content of `:not(...)`: one simple selector. cssutils accepts an element name after it and joins it on (`b c` →
/// `bc`).
fn negated(text: &str) -> Option<String> {
    let mut out = String::new();
    let mut found = false;
    let mut rest = text.trim_matches(is_blank);
    while !rest.is_empty() {
        let len = if rest.starts_with("/*") {
            out.push_str(&rest[..unit(rest)]);
            unit(rest)
        } else {
            let is_allowed = !found || ident_len(rest, true).is_some();
            let (simple, len) = simple_selector(rest, true, true).filter(|_| is_allowed)?;
            out.push_str(&simple);
            found = true;
            len
        };
        rest = rest[len..].trim_start_matches(is_blank);
    }
    found.then_some(out)
}

/// The content of other functions (`:nth-child(2n + 1)`, `:lang(id)`): names, numbers, signs, and quoted text.
fn arguments(text: &str) -> Option<String> {
    let mut out = String::new();
    let mut rest = text.trim_end_matches(is_blank);
    while let Some(c) = rest.chars().next() {
        let len = match c {
            _ if is_blank(c) => {
                if !out.ends_with(' ') {
                    out.push(' ');
                }
                rest = &rest[c.len_utf8()..];
                continue;
            }
            _ if rest.starts_with("/*") => unit(rest),
            '"' | '\'' => unit(rest),
            '+' => 1,
            '.' if rest[1..].starts_with(|c: char| c.is_ascii_digit()) => 1,
            _ => Some(name_len(rest)).filter(|len| *len > 0)?,
        };
        out.push_str(&rest[..len]);
        rest = &rest[len..];
    }
    (!out.is_empty()).then_some(out)
}

fn is_name_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '-' | '_') || !c.is_ascii()
}

/// An escape at the start of `text`: `\` and one to six hexadecimal digits with one closing space, or `\` and one
/// other character. Zero if it is not an escape.
fn escape_len(text: &str) -> usize {
    let Some(after) = text.strip_prefix('\\') else {
        return 0;
    };
    match hex_len(after) {
        0 => match after.chars().next() {
            Some(c) if !matches!(c, '\n' | '\r' | '\x0c') => 1 + c.len_utf8(),
            _ => 0,
        },
        n if after[n..].starts_with("\r\n") => n + 3,
        n => 1 + n + usize::from(after[n..].starts_with(is_blank)),
    }
}

/// The length of name characters and escapes at the start of `text`.
pub(crate) fn name_len(text: &str) -> usize {
    let mut at = 0;
    loop {
        let rest = &text[at..];
        at += match rest.find(|c| !is_name_char(c)).unwrap_or(rest.len()) {
            0 => match escape_len(rest) {
                0 => return at,
                n => n,
            },
            n => n,
        };
    }
}

/// The length of the ident at the start of `text`: a name that does not start with a digit. `--x` only when `custom`.
pub(crate) fn ident_len(text: &str, custom: bool) -> Option<usize> {
    let after = text.strip_prefix('-').unwrap_or(text);
    let is_start = |c: char| c.is_ascii_alphabetic() || c == '_' || !c.is_ascii();
    let is_ident = after.starts_with(is_start) || escape_len(after) > 0;
    let len = name_len(text);
    (is_ident || (custom && text.starts_with("--") && len > 2)).then_some(len)
}

/// Hexadecimal escapes in a name become their character; `simple`: `\` in front of another character is dropped too.
/// `None` if the character may not exist in a document.
pub(crate) fn unescape(name: &str, simple: bool) -> Option<String> {
    let mut out = String::with_capacity(name.len());
    let mut rest = name;
    while let Some(at) = rest.find('\\') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let len = escape_len(rest).max(1);
        let hex = hex_len(&rest[1..]);
        if hex > 0 {
            out.push(char_of(&rest[1..=hex])?);
        } else {
            out.push_str(&rest[usize::from(simple)..len]);
        }
        rest = &rest[len..];
    }
    Some(out + rest)
}

fn hex_len(text: &str) -> usize {
    let digits = text.bytes().take(6);
    digits.take_while(u8::is_ascii_hexdigit).count()
}

/// The character of a hexadecimal escape, if it may exist in an XML document.
fn char_of(hex: &str) -> Option<char> {
    let c = u32::from_str_radix(hex, 16).ok().and_then(char::from_u32);
    c.filter(|c| !c.is_control() || matches!(c, '\t' | '\n' | '\r' | '\x7f'..='\u{9f}'))
}

/// The content of `[...]`: name, operator, and value with normalised quotes.
fn attribute_selector(text: &str) -> Option<String> {
    let text = text.trim_matches(is_blank);
    let text = text.strip_prefix('|').unwrap_or(text);
    let (name, rest) = text.split_at(ident_len(text, true)?);
    let name = unescape(name, false)?;
    let rest = rest.trim_start_matches(is_blank);
    if rest.is_empty() {
        return Some(format!("[{name}]"));
    }
    let operators = ["=", "~=", "|=", "^=", "$="];
    let operator = operators.into_iter().find(|o| rest.starts_with(o))?;
    let value = rest[operator.len()..].trim_start_matches(is_blank);
    if value.starts_with(['"', '\'']) {
        let is_whole =
            value.len() > 1 && unit(value) == value.len() && value.ends_with(&value[..1]);
        return is_whole.then(|| format!("[{name}{operator}{}]", quoted(value)));
    }
    let is_ident = ident_len(value, true) == Some(value.len());
    let value = unescape(value, false).filter(|_| is_ident)?;
    Some(format!("[{name}{operator}{value}]"))
}

/// `cssutils.parseStyle(text)`: the properties in effect, in order of last appearance. One with `!important` is not
/// overridden by a normal one.
pub(crate) fn declarations(text: &str) -> Vec<Declaration> {
    let mut all: Vec<Declaration> = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let end = find_top(rest, |c| c == ';');
        all.extend(declaration(&rest[..end]));
        rest = rest.get(end + 1..).unwrap_or_default();
    }
    // Name → (last appearance, declaration in effect).
    let mut last: HashMap<&str, (usize, usize)> = HashMap::new();
    for (i, d) in all.iter().enumerate() {
        let (at, value) = last.entry(&d.name).or_insert((i, i));
        *at = i;
        if d.important || !all[*value].important {
            *value = i;
        }
    }
    let mut order: Vec<(usize, usize)> = last.into_values().collect();
    order.sort_unstable();
    order
        .into_iter()
        .map(|(_, value)| all[value].clone())
        .collect()
}

fn declaration(text: &str) -> Option<Declaration> {
    let (name, value) = skip_blank(text).split_once(':')?;
    let name = name.trim_matches(is_blank);
    let start = name.trim_start_matches('-').chars().next()?;
    if start.is_ascii_digit() || !name.chars().all(is_name_char) {
        return None;
    }
    let (value, important) = value_text(value)?;
    Some(Declaration {
        name: name.to_ascii_lowercase(),
        value,
        important,
    })
}

/// The quoted text `text` with double quotes. Hexadecimal escapes become their character, except control characters.
fn quoted(text: &str) -> String {
    let quote = text.chars().next().unwrap_or('"');
    let mut out = String::from("\"");
    let mut rest = text.get(1..text.len() - 1).unwrap_or_default();
    while let Some(c) = rest.chars().next() {
        if c != '\\' {
            if c == '"' {
                out.push('\\');
            }
            out.push(c);
            rest = &rest[c.len_utf8()..];
            continue;
        }
        let len = escape_len(rest).max(unit(rest));
        match char_of(&rest[1..=hex_len(&rest[1..])]) {
            Some('\n') => out.push_str("\\a "),
            Some('\r') => out.push_str("\\d "),
            Some('"') => out.push_str("\\\""),
            Some(c) if c != '\\' => out.push(c),
            None if quote != '"' && rest[1..len].starts_with(quote) => out.push(quote),
            _ => out.push_str(&rest[..len]),
        }
        rest = &rest[len..];
    }
    out.push('"');
    out
}

/// Value writer: one space between parts, except after `(`, `,`, and `/`.
#[derive(Default)]
struct Writer {
    out: String,
    glued: bool,
}

impl Writer {
    fn part(&mut self, text: &str) {
        if !self.glued && !self.out.is_empty() {
            self.out.push(' ');
        }
        self.out.push_str(text);
        self.glued = false;
    }

    fn joiner(&mut self, text: &str) {
        self.out.push_str(text);
        self.glued = true;
    }
}

/// The functions open in [`value_text`].
#[derive(Clone, Copy, PartialEq, Eq)]
enum Open {
    /// `calc(`: whether a number or function must follow, not an operator.
    Calc {
        wants_operand: bool,
    },
    Other,
}

/// The next number or function inside `calc(` is only valid at the start or after an operator.
fn operand(functions: &mut [Open]) -> Option<()> {
    match functions.last_mut() {
        Some(Open::Calc { wants_operand }) => std::mem::take(wants_operand).then_some(()),
        _ => Some(()),
    }
}

/// `propertyValue.cssText` and its priority, or `None` if the value is invalid.
fn value_text(text: &str) -> Option<(String, bool)> {
    let mut w = Writer::default();
    let mut functions: Vec<Open> = Vec::new();
    let mut important = false;
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        let len = unit(rest);
        let next = rest[len..].chars().next();
        let is_number = |c: Option<char>| c.is_some_and(|c| c.is_ascii_digit() || c == '.');
        let in_calc = matches!(functions.last(), Some(Open::Calc { .. }));
        match c {
            _ if is_blank(c) => {}
            '/' if rest.starts_with("/*") && !in_calc => w.part(&rest[..len]),
            '!' => {
                let word = skip_blank(&rest[1..]);
                let (word, after) = word.split_at(name_len(word));
                important = word.eq_ignore_ascii_case("important") && skip_blank(after).is_empty();
                break;
            }
            '/' | '*' | '+' | '-'
                if in_calc && !is_number(next.filter(|_| matches!(c, '+' | '-'))) =>
            {
                let before = &text[..text.len() - rest.len()];
                let is_spaced = before.ends_with(is_blank) && next.is_some_and(is_blank);
                if operand(&mut functions).is_some() || !(is_spaced || matches!(c, '/' | '*')) {
                    return None;
                }
                *functions.last_mut()? = Open::Calc {
                    wants_operand: true,
                };
                w.part(&rest[..1]);
            }
            '/' if functions.is_empty() && !w.glued && !w.out.is_empty() => w.joiner("/"),
            ')' => {
                if functions.pop()?
                    == (Open::Calc {
                        wants_operand: true,
                    })
                {
                    return None;
                }
                if w.glued && !w.out.ends_with('(') {
                    return None;
                }
                w.out.push(')');
                w.glued = false;
            }
            _ if is_number(Some(c)) || (matches!(c, '+' | '-') && is_number(next)) => {
                let (number, len) = number(rest)?;
                operand(&mut functions)?;
                w.part(&number);
                rest = &rest[len..];
                continue;
            }
            'u' | 'U' if unicode_range(rest) > 0 && !in_calc => {
                let (range, after) = rest.split_at(unicode_range(rest));
                w.part(&range.to_ascii_lowercase());
                rest = after;
                continue;
            }
            _ if name_len(rest) > 0 => {
                let (name, after) = rest.split_at(name_len(rest));
                if !name.chars().any(char::is_alphanumeric) {
                    return None;
                }
                let name = unescape(name, false)?;
                let Some(after) = after.strip_prefix('(') else {
                    if in_calc {
                        return None;
                    }
                    w.part(&name);
                    rest = after;
                    continue;
                };
                operand(&mut functions)?;
                if name.eq_ignore_ascii_case("url") {
                    let (url, len) = url(after)?;
                    w.part(&url);
                    rest = &after[len..];
                    continue;
                }
                let lower = name.to_ascii_lowercase();
                if lower != name && matches!(lower.as_str(), "rgb" | "rgba" | "hsl" | "hsla") {
                    return None;
                }
                w.part(&name);
                w.joiner("(");
                functions.push(match lower.as_str() {
                    "calc" => Open::Calc {
                        wants_operand: true,
                    },
                    _ => Open::Other,
                });
                rest = after;
                continue;
            }
            _ if in_calc => return None,
            '"' | '\'' if len > 1 && rest[..len].ends_with(c) => w.part(&quoted(&rest[..len])),
            ',' if !w.glued && !w.out.is_empty() => w.joiner(", "),
            '=' if !functions.is_empty() && !w.glued => w.joiner("="),
            '#' => {
                let end = 1 + name_len(&rest[1..]);
                w.part(&color(&rest[1..end])?);
                rest = &rest[end..];
                continue;
            }
            _ => return None,
        }
        rest = &rest[len..];
    }
    let complete = functions.is_empty() && !w.glued && !w.out.is_empty();
    complete.then_some((w.out, important))
}

/// The length of `U+26`, `U+0025-00FF`, or `U+4??` at the start of `text`; zero if it is none of these.
fn unicode_range(text: &str) -> usize {
    let Some(digits) = text.get(1..).and_then(|t| t.strip_prefix('+')) else {
        return 0;
    };
    let count =
        |text: &str, is_digit: fn(&u8) -> bool| text.bytes().take(6).take_while(is_digit).count();
    let first = count(digits, |b| b.is_ascii_hexdigit() || *b == b'?');
    let last = digits[first..].strip_prefix('-');
    match (
        first,
        last.map_or(0, |last| count(last, u8::is_ascii_hexdigit)),
    ) {
        (0, _) => 0,
        (first, 0) => 2 + first,
        (first, last) => 3 + first + last,
    }
}

/// `#rrggbb` is shortened if both digits of every pair are equal. Anything but three or six digits is invalid.
fn color(hex: &str) -> Option<String> {
    if !hex.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    match hex.as_bytes() {
        [a, b, c, d, e, f] if a == b && c == d && e == f => {
            Some(['#', *a as char, *c as char, *e as char].iter().collect())
        }
        [_, _, _] | [_, _, _, _, _, _] => Some(format!("#{hex}")),
        _ => None,
    }
}

/// A number at the start of `text` with its unit: no extra zeros, six decimals, and `0` without a length unit.
fn number(text: &str) -> Option<(String, usize)> {
    let signed = usize::from(text.starts_with(['+', '-']));
    let digits = |s: &str| s.bytes().take_while(u8::is_ascii_digit).count();
    let whole = signed + digits(&text[signed..]);
    let fraction = match text[whole..].strip_prefix('.').map(digits) {
        Some(0) => return None,
        Some(n) => 1 + n,
        None => 0,
    };
    let number = &text[signed..whole + fraction];
    let rest = &text[whole + fraction..];
    let unit = match rest.chars().next() {
        Some('%') => 1,
        Some('-') => 0,
        _ => name_len(rest),
    };
    let dimension = unescape(&rest[..unit], false)?.to_ascii_lowercase();
    let len = whole + fraction + unit;
    if !number.contains(|c| matches!(c, '1'..='9')) {
        let units = ["", "px", "em", "ex", "cm", "mm", "in", "pt", "pc"];
        let dimension = if units.contains(&dimension.as_str()) {
            ""
        } else {
            &dimension
        };
        return Some((format!("0{dimension}"), len));
    }
    let (whole, fraction) = number.split_once('.').unwrap_or((number, ""));
    let number = if fraction.bytes().all(|b| b == b'0') {
        whole.trim_start_matches('0').to_owned()
    } else {
        // `'%f'` without trailing zeros, but a number that rounds to an integer keeps its `.0`.
        let value: f64 = number.parse().ok().filter(|v: &f64| v.is_finite())?;
        let text = format!("{value:.6}");
        let text = text.trim_end_matches('0');
        format!("{text}{}", if text.ends_with('.') { "0" } else { "" })
    };
    Some((format!("{}{number}{dimension}", &text[..signed]), len))
}

/// `url(...)` after its opening bracket: quoted only if the content contains spaces, brackets, quotes, `,`, or `;`.
fn url(text: &str) -> Option<(String, usize)> {
    let start = text.len() - text.trim_start_matches(is_blank).len();
    let body = &text[start..];
    let (inner, len) = if body.starts_with(['"', '\'']) {
        let len = unit(body);
        let quoted = quoted(&body[..len]);
        (quoted.get(1..quoted.len() - 1)?.to_owned(), len)
    } else {
        let len = body.find(')')?;
        (body[..len].trim_end_matches(is_blank).to_owned(), len)
    };
    let close = start + len + body[len..].find(|c| !is_blank(c))?;
    if !text[close..].starts_with(')') {
        return None;
    }
    let forbidden = |c: char| is_blank(c) || matches!(c, '(' | ')' | '"' | '\'' | ',' | ';');
    let url = match inner.contains(forbidden) {
        true => format!("url(\"{inner}\")"),
        false => format!("url({inner})"),
    };
    Some((url, close + 1))
}
