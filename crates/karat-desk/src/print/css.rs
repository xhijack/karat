//! The CSS part that the print page reads: `utils/pdf.py:get_print_format_styles` and `www/printview.py:
//! get_page_rule_properties`. Upstream uses cssutils; here it is a small tokenizer that replicates the rules
//! visible through those two functions (test `cssutils_corpus`):
//!
//! - a statement ends at `;` or `}` outside a block, and its first token is never the end;
//! - a declaration with an unknown token is dropped entirely, up to `;`;
//! - selectors are compared as they are, including their comments;
//! - numbers are rewritten (`05mm` -> `5mm`, `.5in` -> `0.5in`, `0mm` -> `0`), units become lower case.

use std::collections::HashMap;

/// One declaration in effect (`cssutils.css.Property`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Prop {
    pub name: String,
    /// `Property.value`, without comments.
    pub value: String,
    /// The values of `propertyValue` without separators.
    pub parts: Vec<String>,
    /// `bool(Property.priority)`.
    pub important: bool,
}

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Space,
    Comment,
    Ident(String),
    At(String),
    /// A number with its unit (`""` without a unit, `"%"` percent), already rewritten.
    Number(String),
    /// `#` followed by a name.
    Hash(String),
    Str(String),
    /// A complete function up to its closing `)`, including `url(...)`.
    Func(String),
    /// `<!--` or `-->`.
    Cd,
    Char(char),
}

/// A token with its source text.
struct Lexed<'a> {
    tok: Tok,
    raw: &'a str,
}

/// `@media` nested deeper than this is ignored.
const MAX_MEDIA_DEPTH: usize = 16;

const ZERO_UNITS: [&str; 8] = ["cm", "mm", "in", "px", "pc", "pt", "em", "ex"];

/// Top-level `.print-format { ... }` rules (also inside a selector list), document order.
pub(super) fn print_format_styles(sheet: &str) -> Vec<Prop> {
    let toks = lex(sheet);
    let mut out = Vec::new();
    for rule in rules(&toks) {
        let Some((prelude, block)) = split_block(rule) else {
            continue;
        };
        if matches!(rule[0].tok, Tok::At(_)) || !selector_list(prelude) {
            continue;
        }
        let selector = raw_text(prelude);
        if selector.split(',').any(|s| s.trim() == ".print-format") {
            out.extend(declarations(block, false));
        }
    }
    out
}

/// The declarations of all `@page` rules without a selector, at the top level and inside `@media` that contains
/// `all` or `print`.
pub(super) fn page_rule_properties(css: &str) -> Vec<Prop> {
    fn walk(toks: &[Lexed<'_>], depth: usize, out: &mut Vec<Prop>) {
        for rule in rules(toks) {
            let (Tok::At(name), Some((prelude, block))) = (&rule[0].tok, split_block(rule)) else {
                continue;
            };
            let prelude = raw_text(&prelude[1..]);
            match name.as_str() {
                "page" if prelude.trim().is_empty() => out.extend(declarations(block, true)),
                "media" if depth < MAX_MEDIA_DEPTH => {
                    let applies = prelude
                        .split(',')
                        .any(|m| matches!(m.trim().to_lowercase().as_str(), "all" | "print"));
                    if applies {
                        walk(block, depth + 1, out);
                    }
                }
                _ => {}
            }
        }
    }
    let toks = lex(css);
    let mut out = Vec::new();
    walk(&toks, 0, &mut out);
    out
}

fn raw_text(toks: &[Lexed<'_>]) -> String {
    toks.iter().map(|t| t.raw).collect()
}

/// The length of the statement that starts at the first token of `toks`: up to `;` (if `semicolon`) or `}` outside
/// brackets, or the end of the text. The first token is not checked as an end.
fn statement_len(toks: &[Lexed<'_>], close_ends: bool) -> usize {
    let mut nest = 0usize;
    for (i, t) in toks.iter().enumerate() {
        match t.tok {
            Tok::Char('{' | '[' | '(') => nest += 1,
            Tok::Char(']' | ')') => nest = nest.saturating_sub(1),
            Tok::Char('}') => {
                nest = nest.saturating_sub(1);
                if close_ends && nest == 0 && i > 0 {
                    return i + 1;
                }
            }
            Tok::Char(';') if nest == 0 && i > 0 => return i + 1,
            _ => {}
        }
    }
    toks.len()
}

/// The statements at this level (rules and at-rules), without the spaces, comments, and `<!--`/`-->` between them.
fn rules<'t, 'a>(mut toks: &'t [Lexed<'a>]) -> Vec<&'t [Lexed<'a>]> {
    let mut out = Vec::new();
    while let Some(first) = toks.first() {
        if matches!(first.tok, Tok::Space | Tok::Comment | Tok::Cd) {
            toks = &toks[1..];
            continue;
        }
        let (rule, rest) = toks.split_at(statement_len(toks, true));
        out.push(rule);
        toks = rest;
    }
    out
}

/// The part before `{` and the block content (without the closing `}`).
fn split_block<'t, 'a>(rule: &'t [Lexed<'a>]) -> Option<(&'t [Lexed<'a>], &'t [Lexed<'a>])> {
    let open = rule.iter().position(|t| t.tok == Tok::Char('{'))?;
    let mut block = &rule[open + 1..];
    if let Some((last, rest)) = block.split_last()
        && last.tok == Tok::Char('}')
    {
        block = rest;
    }
    Some((&rule[..open], block))
}

/// An accepted selector list: no empty parts and no tokens that never occur in a selector.
fn selector_list(prelude: &[Lexed<'_>]) -> bool {
    let mut empty = true;
    let mut nest = 0usize;
    for t in prelude {
        match &t.tok {
            Tok::Space | Tok::Comment => continue,
            Tok::Char(',') if nest == 0 => {
                if empty {
                    return false;
                }
                empty = true;
                continue;
            }
            Tok::Char('[' | '(') => nest += 1,
            Tok::Char(']' | ')') => nest = nest.saturating_sub(1),
            Tok::Char(';' | '{' | '}' | '!' | '%' | '&' | '@' | '$' | '\\') if nest == 0 => {
                return false;
            }
            Tok::At(_) | Tok::Cd | Tok::Number(_) if nest == 0 => return false,
            _ => {}
        }
        empty = false;
    }
    !empty
}

/// `CSSStyleDeclaration.__iter__`: unique names in order of last appearance; the one in effect is the last with
/// `!`, otherwise the last. `margins`: a margin at-rule (`@top-left {...}`) is skipped as one block.
fn declarations(mut toks: &[Lexed<'_>], margins: bool) -> Vec<Prop> {
    let mut all: Vec<Prop> = Vec::new();
    while let Some(first) = toks.first() {
        if matches!(first.tok, Tok::Space | Tok::Comment | Tok::Char(';')) {
            toks = &toks[1..];
            continue;
        }
        let margin = margins && matches!(first.tok, Tok::At(_));
        let (item, rest) = toks.split_at(statement_len(toks, margin));
        toks = rest;
        if !margin {
            all.extend(declaration(item));
        }
    }
    let mut out: Vec<Prop> = Vec::new();
    let mut at: HashMap<String, usize> = HashMap::new();
    for p in all.into_iter().rev() {
        match at.get(&p.name).map(|&i| &mut out[i]) {
            Some(q) if p.important && !q.important => *q = p,
            Some(_) => {}
            None => {
                at.insert(p.name.clone(), out.len());
                out.push(p);
            }
        }
    }
    out.reverse();
    out
}

/// `name : value [! priority]`; `None` if it has a token that makes cssutils drop the declaration.
fn declaration(item: &[Lexed<'_>]) -> Option<Prop> {
    let mut toks = item
        .iter()
        .map(|t| &t.tok)
        .filter(|t| !matches!(t, Tok::Comment))
        .peekable();
    let Tok::Ident(name) = toks.next()? else {
        return None;
    };
    while toks.next_if_eq(&&Tok::Space).is_some() {}
    if toks.next() != Some(&Tok::Char(':')) {
        return None;
    }
    let (mut value, mut parts) = (String::new(), Vec::new());
    let mut important = false;
    let mut space = false;
    while let Some(t) = toks.next() {
        let part = match t {
            Tok::Space => {
                space = true;
                continue;
            }
            Tok::Char(';') => break,
            Tok::Char(',') if !value.is_empty() => {
                value.push_str(", ");
                space = false;
                continue;
            }
            Tok::Char('/') if !value.is_empty() => {
                value.push('/');
                space = false;
                continue;
            }
            Tok::Char('!') => {
                while toks.next_if_eq(&&Tok::Space).is_some() {}
                let Some(Tok::Ident(_)) = toks.next() else {
                    return None;
                };
                while toks.next_if_eq(&&Tok::Space).is_some() {}
                if !matches!(toks.next(), None | Some(Tok::Char(';'))) {
                    return None;
                }
                important = true;
                break;
            }
            Tok::Ident(s) | Tok::Number(s) | Tok::Func(s) => s.clone(),
            Tok::Str(s) => format!("\"{s}\""),
            Tok::Hash(s) if matches!(s.len(), 3 | 6) => format!("#{s}"),
            _ => return None,
        };
        if space && !value.is_empty() && !value.ends_with([' ', '/']) {
            value.push(' ');
        }
        space = false;
        value.push_str(&part);
        parts.push(part);
    }
    (!parts.is_empty()).then(|| Prop {
        name: name.to_lowercase(),
        value,
        parts,
        important,
    })
}

fn is_name(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '-') || !c.is_ascii()
}

struct Lexer<'a> {
    text: &'a str,
    pos: usize,
}

impl Lexer<'_> {
    fn rest(&self) -> &str {
        &self.text[self.pos..]
    }

    fn peek(&self, n: usize) -> Option<char> {
        self.rest().chars().nth(n)
    }

    /// The current position starts a name (`-?[_a-z]`, `--`, non-ASCII, or an escape).
    fn at_name(&self, skip: usize) -> bool {
        let start = |c: Option<char>| {
            c.is_some_and(|c| c.is_ascii_alphabetic() || c == '_' || c == '\\' || !c.is_ascii())
        };
        match self.peek(skip) {
            Some('-') => start(self.peek(skip + 1)) || self.peek(skip + 1) == Some('-'),
            c => start(c),
        }
    }

    /// A name with escapes (`\61 ` -> `a`).
    fn name(&mut self) -> String {
        let mut out = String::new();
        while let Some(c) = self.peek(0) {
            if c == '\\' {
                out.push(self.escape());
            } else if is_name(c) {
                out.push(c);
                self.pos += c.len_utf8();
            } else {
                break;
            }
        }
        out
    }

    /// The character from the escape at position `\`.
    fn escape(&mut self) -> char {
        self.pos += 1;
        let hex: String = self
            .rest()
            .chars()
            .take(6)
            .take_while(char::is_ascii_hexdigit)
            .collect();
        if hex.is_empty() {
            let c = self.peek(0).unwrap_or('\\');
            self.pos += self.peek(0).map_or(0, char::len_utf8);
            return c;
        }
        self.pos += hex.len();
        if let Some(c) = self.peek(0).filter(|c| c.is_ascii_whitespace()) {
            self.pos += c.len_utf8();
        }
        u32::from_str_radix(&hex, 16)
            .ok()
            .and_then(char::from_u32)
            .unwrap_or('\u{fffd}')
    }

    /// String content up to the same quote or the end of the text.
    fn string(&mut self, quote: char) -> String {
        self.pos += 1;
        let mut out = String::new();
        while let Some(c) = self.peek(0) {
            if c == '\\' {
                out.push(self.escape());
                continue;
            }
            self.pos += c.len_utf8();
            if c == quote {
                break;
            }
            out.push(c);
        }
        out
    }

    /// Skips to the closing `)` of a function whose `(` has already been read.
    fn arguments(&mut self) {
        let mut nest = 1usize;
        while let Some(c) = self.peek(0) {
            if matches!(c, '"' | '\'') {
                self.string(c);
                continue;
            }
            self.pos += c.len_utf8();
            match c {
                '(' => nest += 1,
                ')' => nest -= 1,
                _ => {}
            }
            if nest == 0 {
                break;
            }
        }
    }

    /// `[+-]?(\d*\.\d+|\d+)` at the current position.
    fn number(&self) -> Option<usize> {
        let b = self.rest().as_bytes();
        let digits = |mut i: usize| {
            while b.get(i).is_some_and(u8::is_ascii_digit) {
                i += 1;
            }
            i
        };
        let start = usize::from(matches!(b.first(), Some(b'+' | b'-')));
        let int = digits(start);
        if b.get(int) == Some(&b'.') {
            let frac = digits(int + 1);
            if frac > int + 1 {
                return Some(frac);
            }
        }
        (int > start).then_some(int)
    }

    fn next(&mut self) -> Option<Tok> {
        let c = self.peek(0)?;
        if c.is_ascii_whitespace() {
            self.pos += self.rest().len() - self.rest().trim_ascii_start().len();
            return Some(Tok::Space);
        }
        if self.rest().starts_with("/*") {
            let len = self.rest()[2..].find("*/").map(|i| i + 4);
            self.pos += len.unwrap_or(self.rest().len());
            return Some(Tok::Comment);
        }
        for cd in ["<!--", "-->"] {
            if self.rest().starts_with(cd) {
                self.pos += cd.len();
                return Some(Tok::Cd);
            }
        }
        if let Some(len) = self.number() {
            let number = self.rest()[..len].to_owned();
            self.pos += len;
            let unit = if self.peek(0) == Some('%') {
                self.pos += 1;
                "%".to_owned()
            } else if self.at_name(0) {
                self.name().to_lowercase()
            } else {
                String::new()
            };
            return Some(Tok::Number(rewrite_number(&number, &unit)));
        }
        if matches!(c, '"' | '\'') {
            return Some(Tok::Str(self.string(c)));
        }
        if c == '@' && self.at_name(1) {
            self.pos += 1;
            return Some(Tok::At(self.name().to_lowercase()));
        }
        if c == '#' && self.peek(1).is_some_and(is_name) {
            self.pos += 1;
            return Some(Tok::Hash(self.name()));
        }
        if self.at_name(0) {
            let start = self.pos;
            let name = self.name();
            if self.peek(0) != Some('(') {
                return Some(Tok::Ident(name));
            }
            self.pos += 1;
            self.arguments();
            return Some(Tok::Func(self.text[start..self.pos].to_owned()));
        }
        self.pos += c.len_utf8();
        Some(Tok::Char(c))
    }
}

/// `CSSSerializer.do_css_Value`: `%f` without trailing zeros; `+` is kept; zero loses its sign and its length unit.
fn rewrite_number(number: &str, unit: &str) -> String {
    let value: f64 = number.parse().unwrap_or(0.0);
    if value == 0.0 {
        return if ZERO_UNITS.contains(&unit) {
            "0".to_owned()
        } else {
            format!("0{unit}")
        };
    }
    let text = format!("{value:.6}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    let sign = if number.starts_with('+') { "+" } else { "" };
    format!("{sign}{text}{unit}")
}

fn lex(text: &str) -> Vec<Lexed<'_>> {
    let mut lexer = Lexer { text, pos: 0 };
    let mut out = Vec::new();
    let mut start = 0;
    while let Some(tok) = lexer.next() {
        out.push(Lexed {
            tok,
            raw: &text[start..lexer.pos],
        });
        start = lexer.pos;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value as Json, json};

    /// `[css, get_print_format_styles, get_page_rule_properties]` recorded on the oracle.
    const CORPUS: &str = include_str!("../../tests/data/print_css.json");

    #[test]
    fn cssutils_corpus() {
        let corpus: Json = serde_json::from_str(CORPUS).unwrap();
        let corpus = corpus["page"].as_array().unwrap();
        assert!(corpus.len() > 150);
        for c in corpus {
            let css = c["css"].as_str().unwrap();
            let got: Vec<Json> = print_format_styles(css)
                .into_iter()
                .filter(|p| {
                    p.name.starts_with("margin")
                        || p.name.starts_with("page")
                        || p.name == "orientation"
                })
                .map(|p| json!([p.name, p.value, p.important]))
                .collect();
            assert_eq!(Json::Array(got), c["print_format"], "{css:?}");
        }
    }

    /// The cost is proportional to the text length, and nested `@media` does not use up the stack.
    #[test]
    fn large_input() {
        let started = std::time::Instant::now();
        print_format_styles(&".print-format{margin-top:1mm}".repeat(50_000));
        page_rule_properties(&"@media all{".repeat(100_000));
        page_rule_properties(&"{".repeat(200_000));
        print_format_styles(&"/* a \" url( .print-format{".repeat(50_000));
        let names: String = (0..200_000).map(|i| format!("a{i}:1;")).collect();
        assert_eq!(
            print_format_styles(&format!(".print-format{{{names}}}")).len(),
            200_000
        );
        assert!(started.elapsed().as_secs() < 20, "{:?}", started.elapsed());
    }
}
