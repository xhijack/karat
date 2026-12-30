//! Port of BeautifulSoup 4.13.5 `html.parser` (Python 3.14 `html/parser.py:HTMLParser`, `convert_charrefs=False`;
//! `bs4/builder/_htmlparser.py:BeautifulSoupHTMLParser`) and `str(soup)` with the formatter `minimal`. Moved from
//! `karat-desk/src/www/env.rs` (M4, `website/doctype/web_page/web_page.py:extract_script_and_style_tags`) to
//! `karat-core` (M5 S19) so that `karat-doc` can use it for `desk/doctype/notification_log/...` and
//! `desk/notifications.py:extract_mentions` through [`find_all_class`]. Golden: `tests::soup_golden_oracle`
//! (output of the oracle interpreter).

use super::{SanitizeError, guard};
use crate::limits::HTML_NODES;
use indexmap::IndexMap;
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

/// `html.entities.html5` (the shared `karat-core` table, generated from the oracle interpreter).
pub(super) static HTML5: LazyLock<HashMap<&'static str, String>> = LazyLock::new(|| {
    include_str!("entities.tsv")
        .lines()
        .filter_map(|line| {
            let (name, cps) = line.split_once('\t')?;
            let text = cps
                .split(' ')
                .map(|h| u32::from_str_radix(h, 16).ok().and_then(char::from_u32))
                .collect::<Option<String>>()?;
            Some((name, text))
        })
        .collect()
});

/// `HTMLTreeBuilder.empty_element_tags`.
const VOID: [&str; 24] = [
    "area", "base", "basefont", "bgsound", "br", "col", "command", "embed", "frame", "hr", "image",
    "img", "input", "isindex", "keygen", "link", "menuitem", "meta", "nextid", "param", "source",
    "spacer", "track", "wbr",
];
/// `HTMLParser.CDATA_CONTENT_ELEMENTS` and `RCDATA_CONTENT_ELEMENTS`.
const CDATA: [&str; 6] = ["script", "style", "xmp", "iframe", "noembed", "noframes"];
const RCDATA: [&str; 2] = ["textarea", "title"];

/// `HTMLTreeBuilder.DEFAULT_CDATA_LIST_ATTRIBUTES` (multi-valued attributes, split on whitespace).
fn list_attribute(tag: &str, attr: &str) -> bool {
    matches!(attr, "class" | "dropzone" | "accesskey")
        || matches!(
            (tag, attr),
            ("a" | "link", "rel" | "rev")
                | ("td" | "th", "headers")
                | ("form", "accept-charset")
                | ("object", "archive")
                | ("area", "rel")
                | ("icon", "sizes")
                | ("iframe", "sandbox")
                | ("output", "for")
        )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Text,
    /// `<![CDATA[..]]>`: text for `get_text` and markdownify, but `smooth` does not merge it.
    CData,
    Comment,
    Doctype,
    Pi,
}

#[derive(Debug)]
pub(super) enum Node {
    Tag {
        name: String,
        attrs: Vec<(String, String)>,
        children: Vec<usize>,
        parent: Option<usize>,
    },
    Str {
        kind: Kind,
        text: String,
        parent: usize,
    },
}

/// `BeautifulSoup` tree (`[document]` at index 0). Questions about open tags (`preserve_whitespace_tags`,
/// `_popToTag`) and `already_closed_empty_element` are answered from counts per name, not by scanning the stack,
/// so that the parse stays linear in the number of tags.
pub(super) struct Soup {
    pub(super) nodes: Vec<Node>,
    stack: Vec<usize>,
    /// Number of open tags in `stack` per name (without `[document]`).
    open: HashMap<String, usize>,
    data: Option<String>,
    /// Content of `already_closed_empty_element` per name; only the number matters.
    closed_empty: HashMap<String, usize>,
    /// Number of attributes of all tags.
    attrs: usize,
}

/// Lower the count of `name`; false if there is none.
fn take_one(counts: &mut HashMap<String, usize>, name: &str) -> bool {
    match counts.get_mut(name) {
        Some(n) if *n > 0 => {
            *n -= 1;
            true
        }
        _ => false,
    }
}

impl Soup {
    fn new() -> Self {
        Self {
            nodes: vec![Node::Tag {
                name: "[document]".into(),
                attrs: Vec::new(),
                children: Vec::new(),
                parent: None,
            }],
            stack: vec![0],
            open: HashMap::new(),
            data: None,
            closed_empty: HashMap::new(),
            attrs: 0,
        }
    }

    fn name(&self, i: usize) -> &str {
        match &self.nodes[i] {
            Node::Tag { name, .. } => name,
            Node::Str { .. } => "",
        }
    }

    /// Whether a tag named `name` is still open.
    fn is_open(&self, name: &str) -> bool {
        self.open.get(name).is_some_and(|&n| n > 0)
    }

    fn current(&self) -> usize {
        self.stack.last().copied().unwrap_or(0)
    }

    fn append(&mut self, node: Node) -> usize {
        let parent = self.current();
        let idx = self.nodes.len();
        self.nodes.push(node);
        if let Node::Tag { children, .. } = &mut self.nodes[parent] {
            children.push(idx);
        }
        idx
    }

    fn handle_data(&mut self, s: &str) {
        self.data.get_or_insert_with(String::new).push_str(s);
    }

    /// `BeautifulSoup.endData`: text that is entirely ASCII whitespace (also empty) is condensed to `"\n"`
    /// or `" "`, except inside `pre`/`textarea`.
    fn end_data(&mut self, kind: Kind) {
        let Some(mut text) = self.data.take() else {
            return;
        };
        let preserve = self.is_open("pre") || self.is_open("textarea");
        if !preserve
            && text
                .chars()
                .all(|c| matches!(c, ' ' | '\n' | '\t' | '\x0c' | '\r'))
        {
            text = if text.contains('\n') { "\n" } else { " " }.to_owned();
        }
        let parent = self.current();
        self.append(Node::Str { kind, text, parent });
    }

    fn soup_starttag(&mut self, name: &str, attrs: Vec<(String, String)>) -> usize {
        self.end_data(Kind::Text);
        let parent = self.current();
        let idx = self.append(Node::Tag {
            name: name.to_owned(),
            attrs,
            children: Vec::new(),
            parent: Some(parent),
        });
        self.stack.push(idx);
        *self.open.entry(name.to_owned()).or_default() += 1;
        idx
    }

    /// `BeautifulSoup.handle_endtag` -> `_popToTag`: closes up to the nearest open tag with the same name; without an
    /// open tag of that name nothing is closed.
    fn soup_endtag(&mut self, name: &str) {
        self.end_data(Kind::Text);
        if !self.is_open(name) {
            return;
        }
        while self.stack.len() > 1 {
            let top = self.stack.pop().unwrap_or(0);
            if let Node::Tag { name: closed, .. } = &self.nodes[top] {
                take_one(&mut self.open, closed);
                if closed == name {
                    break;
                }
            }
        }
    }

    /// `BeautifulSoupHTMLParser.handle_starttag`: an attribute without a value becomes `""`, a duplicate attribute has
    /// the last value at the first position; a void element is closed at once and recorded.
    fn handle_starttag(&mut self, tag: &str, attrs: Vec<(String, Option<String>)>, empty: bool) {
        let mut dict: IndexMap<String, String> = IndexMap::with_capacity(attrs.len());
        for (k, v) in attrs {
            dict.insert(k, v.unwrap_or_default());
        }
        self.attrs += dict.len();
        self.soup_starttag(tag, dict.into_iter().collect());
        if empty && VOID.contains(&tag) {
            self.handle_endtag(tag, false);
            *self.closed_empty.entry(tag.to_owned()).or_default() += 1;
        }
    }

    fn handle_endtag(&mut self, tag: &str, check_already_closed: bool) {
        if !(check_already_closed && take_one(&mut self.closed_empty, tag)) {
            self.soup_endtag(tag);
        }
    }

    fn handle_comment(&mut self, data: &str, kind: Kind) {
        self.end_data(Kind::Text);
        self.handle_data(data);
        self.end_data(kind);
    }

    /// `handle_charref`: < 256 through windows-1252 (undefined bytes fall back to `chr`), then `chr`, then
    /// U+FFFD.
    fn handle_charref(&mut self, name: &str) {
        let num = if let Some(h) = name.strip_prefix(['x', 'X']) {
            u32::from_str_radix(h.trim_start_matches(['x', 'X']), 16).ok()
        } else {
            name.parse::<u32>().ok()
        };
        let ch = num.and_then(|n| {
            if n < 256 {
                cp1252(n).or_else(|| char::from_u32(n))
            } else {
                char::from_u32(n)
            }
        });
        self.handle_data(&ch.unwrap_or('\u{fffd}').to_string());
    }

    fn handle_entityref(&mut self, name: &str) {
        match HTML5.get(format!("{name};").as_str()) {
            Some(text) => {
                let t = text.clone();
                self.handle_data(&t);
            }
            None => self.handle_data(&format!("&{name}")),
        }
    }
}

/// `bytearray([n]).decode("windows-1252")` (None for 0x81, 0x8D, 0x8F, 0x90, 0x9D).
fn cp1252(n: u32) -> Option<char> {
    const HIGH: [u32; 32] = [
        0x20AC, 0, 0x201A, 0x0192, 0x201E, 0x2026, 0x2020, 0x2021, 0x02C6, 0x2030, 0x0160, 0x2039,
        0x0152, 0, 0x017D, 0, 0, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2013, 0x2014, 0x02DC,
        0x2122, 0x0161, 0x203A, 0x0153, 0, 0x017E, 0x0178,
    ];
    match n {
        0x80..=0x9F => match HIGH[(n - 0x80) as usize] {
            0 => None,
            c => char::from_u32(c),
        },
        _ => char::from_u32(n),
    }
}

fn is_tag_space(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\r' | '\x0c' | ' ')
}

/// Match `[\t\n\r\f ]*` starting at `i`, return the position after it.
fn skip_space(b: &[char], mut i: usize) -> usize {
    while i < b.len() && is_tag_space(b[i]) {
        i += 1;
    }
    i
}

/// Attribute value after `=`: `'[^']*'`, `"[^"]*"`, or `(?!['"])[^>\t\n\r\f ]*`. None if it does not match.
fn attr_value(b: &[char], i: usize) -> Option<usize> {
    match b.get(i) {
        Some(&q @ ('\'' | '"')) => b[i + 1..]
            .iter()
            .position(|&c| c == q)
            .map(|p| i + 1 + p + 1),
        _ => {
            let mut j = i;
            while j < b.len() && b[j] != '>' && !is_tag_space(b[j]) {
                j += 1;
            }
            Some(j)
        }
    }
}

/// One attribute from [`attr_at`]: `(end of name, range of raw value, end before trailing whitespace)`.
type Attr = (usize, Option<(usize, usize)>, usize);

/// One attribute of `attrfind_tolerant`/`locatetagend` starting at `i` (the caller checks the lookbehind).
fn attr_at(b: &[char], i: usize) -> Option<Attr> {
    let c = *b.get(i)?;
    if is_tag_space(c) || c == '/' || c == '>' {
        return None;
    }
    let mut j = i + 1;
    while j < b.len() && !is_tag_space(b[j]) && !matches!(b[j], '/' | '=' | '>') {
        j += 1;
    }
    let name_end = j;
    let k = skip_space(b, j);
    if b.get(k) == Some(&'=') {
        let v = skip_space(b, k + 1);
        if let Some(end) = attr_value(b, v) {
            return Some((name_end, Some((v, end)), end));
        }
    }
    Some((name_end, None, name_end))
}

fn lookbehind_ok(b: &[char], i: usize) -> bool {
    i > 0
        && matches!(
            b[i - 1],
            '\'' | '"' | '\t' | '\n' | '\r' | '\x0c' | ' ' | '/'
        )
}

/// `locatetagend.match(rawdata, i)`: end position of the pattern (after `>` if there is one).
fn locate_tag_end(b: &[char], i: usize) -> usize {
    let mut j = i + 1;
    while j < b.len() && !is_tag_space(b[j]) && !matches!(b[j], '/' | '>') {
        j += 1;
    }
    while j < b.len() && (is_tag_space(b[j]) || b[j] == '/') {
        j += 1;
    }
    while lookbehind_ok(b, j)
        && let Some((_, _, end)) = attr_at(b, j)
    {
        j = end;
        while j < b.len() && (is_tag_space(b[j]) || b[j] == '/') {
            j += 1;
        }
    }
    if b.get(j) == Some(&'>') { j + 1 } else { j }
}

/// `tagfind_tolerant`: `(name, end)`; the trailing part is `(?:[\t\n\r\f ]|/(?!>))*`.
fn tag_find(b: &[char], i: usize) -> (String, usize) {
    let mut j = i + 1;
    while j < b.len() && !is_tag_space(b[j]) && !matches!(b[j], '/' | '>') {
        j += 1;
    }
    let name: String = b[i..j].iter().collect();
    (name, skip_follow(b, j))
}

fn skip_follow(b: &[char], mut j: usize) -> usize {
    while j < b.len() && (is_tag_space(b[j]) || (b[j] == '/' && b.get(j + 1) != Some(&'>'))) {
        j += 1;
    }
    j
}

/// `_unescape_attrvalue`: `attr_charref` `&(#[0-9]+|#[xX][0-9a-fA-F]+|[a-zA-Z][a-zA-Z0-9]*)[;=]?`; numeric ones are
/// always unescaped (`unescape`), named ones only if they do not end in `=` and the name (with `;` if present) is in
/// `html5`.
fn unescape_attr(s: &str) -> String {
    let b: Vec<char> = s.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] != '&' {
            out.push(b[i]);
            i += 1;
            continue;
        }
        let mut j = i + 1;
        let numeric = b.get(j) == Some(&'#');
        if numeric {
            j += 1;
            let hex = matches!(b.get(j), Some('x' | 'X'));
            if hex {
                j += 1;
            }
            let start = j;
            while j < b.len()
                && (if hex {
                    b[j].is_ascii_hexdigit()
                } else {
                    b[j].is_ascii_digit()
                })
            {
                j += 1;
            }
            if j == start {
                out.push('&');
                i += 1;
                continue;
            }
        } else {
            if !b.get(j).is_some_and(char::is_ascii_alphabetic) {
                out.push('&');
                i += 1;
                continue;
            }
            while j < b.len() && b[j].is_ascii_alphanumeric() {
                j += 1;
            }
        }
        let term = b.get(j).copied().filter(|c| matches!(c, ';' | '='));
        let end = if term.is_some() { j + 1 } else { j };
        let r: String = b[i..end].iter().collect();
        let replace = numeric || (term != Some('=') && HTML5.contains_key(&r[1..]));
        if replace {
            out.push_str(&crate::html::unescape_html(&r));
        } else {
            out.push_str(&r);
        }
        i = end;
    }
    out
}

/// Result of `extract_script_and_style_tags`.
pub struct Extracted {
    pub html: String,
    pub scripts: Vec<Option<String>>,
    pub styles: Vec<Option<String>>,
}

/// `HTMLParser.goahead` (a single run with `end=True`, the same as BeautifulSoup's `feed` and then `close`).
fn parse(raw: &str) -> Soup {
    parse_within(raw, usize::MAX).unwrap_or_else(|_| Soup::new())
}

/// [`parse`] with a limit on the number of nodes and attributes.
pub(super) fn parse_within(raw: &str, max: usize) -> Result<Soup, SanitizeError> {
    let b: Vec<char> = raw.chars().collect();
    let n = b.len();
    let mut soup = Soup::new();
    let mut cdata: Option<(String, bool)> = None;
    let mut i = 0;
    let s = |a: usize, z: usize| -> String { b[a..z.min(n)].iter().collect() };
    let starts = |i: usize, p: &str| -> bool {
        p.chars().enumerate().all(|(k, c)| b.get(i + k) == Some(&c))
    };
    while i < n {
        if soup.nodes.len() + soup.attrs > max {
            return Err(SanitizeError::TooComplex);
        }
        let j = match &cdata {
            None => (i..n).find(|&k| matches!(b[k], '<' | '&')).unwrap_or(n),
            Some((elem, escapable)) => {
                let close = format!("</{elem}");
                let found = (i..n).find(|&k| {
                    (*escapable && b[k] == '&')
                        || (b[k] == '<'
                            && s(k, k + close.chars().count()).eq_ignore_ascii_case(&close)
                            && b.get(k + close.chars().count())
                                .is_some_and(|&c| is_tag_space(c) || c == '/' || c == '>'))
                });
                match found {
                    Some(k) => k,
                    None => {
                        soup.handle_data(&s(i, n));
                        i = n;
                        break;
                    }
                }
            }
        };
        if i < j {
            soup.handle_data(&s(i, j));
        }
        i = j;
        if i == n {
            break;
        }
        if b[i] == '<' {
            let k = if b.get(i + 1).is_some_and(char::is_ascii_alphabetic) {
                parse_starttag(&b, i, &mut soup, &mut cdata)
            } else if starts(i, "</") {
                parse_endtag(&b, i, &mut soup, &mut cdata)
            } else if starts(i, "<!--") {
                parse_comment(&b, i, &mut soup)
            } else if starts(i, "<?") {
                b[i + 2..].iter().position(|&c| c == '>').map(|p| {
                    soup.handle_comment(&s(i + 2, i + 2 + p), Kind::Pi);
                    i + 2 + p + 1
                })
            } else if starts(i, "<!") {
                parse_declaration(&b, i, &mut soup)
            } else {
                soup.handle_data("<");
                Some(i + 1)
            };
            i = match k {
                Some(k) => k,
                None => {
                    // Incomplete construct at the end of the input (`goahead(end=1)`).
                    if starts(i, "</") && i + 2 == n {
                        soup.handle_data("</");
                    } else if starts(i, "</")
                        && !b.get(i + 2).is_some_and(char::is_ascii_alphabetic)
                    {
                        soup.handle_comment(&s(i + 2, n), Kind::Comment);
                    } else if starts(i, "<!--") {
                        let mut j = n;
                        for suf in ["--!", "--", "-"] {
                            if j >= i + 4 + suf.len() && s(n - suf.len(), n) == suf {
                                j -= suf.len();
                                break;
                            }
                        }
                        soup.handle_comment(&s(i + 4, j), Kind::Comment);
                    } else if starts(i, "<![CDATA[") {
                        soup.handle_comment(&s(i + 9, n), Kind::CData);
                    } else if s(i, i + 9).eq_ignore_ascii_case("<!doctype") {
                        let d = s(i + 2, n);
                        soup.handle_comment(d.get(8..).unwrap_or(""), Kind::Doctype);
                    } else if starts(i, "<!")
                        && !b.get(i + 1).is_some_and(char::is_ascii_alphabetic)
                    {
                        soup.handle_comment(&s(i + 2, n), Kind::Comment);
                    } else if starts(i, "<?") {
                        soup.handle_comment(&s(i + 2, n), Kind::Pi);
                    }
                    n
                }
            };
        } else if starts(i, "&#") {
            let mut j = i + 2;
            let hex = matches!(b.get(j), Some('x' | 'X'));
            if hex {
                j += 1;
            }
            let start = j;
            while j < n
                && (if hex {
                    b[j].is_ascii_hexdigit()
                } else {
                    b[j].is_ascii_digit()
                })
            {
                j += 1;
            }
            if j > start && j < n && !b[j].is_ascii_hexdigit() {
                soup.handle_charref(&s(i + 2, j));
                i = if b[j] == ';' { j + 1 } else { j };
            } else if j > start && j >= n {
                // `incomplete_charref` at the end of the input.
                soup.handle_charref(&s(i + 2, n));
                i = n;
            } else if i + 3 < n {
                soup.handle_data("&#");
                i += 2;
            } else {
                break;
            }
        } else {
            // `&`.
            let mut j = i + 1;
            if b.get(j).is_some_and(char::is_ascii_alphabetic) {
                j += 1;
                while j < n && (b[j].is_ascii_alphanumeric() || matches!(b[j], '-' | '.')) {
                    j += 1;
                }
                if j < n && !b[j].is_ascii_alphanumeric() {
                    soup.handle_entityref(&s(i + 1, j));
                    i = if b[j] == ';' { j + 1 } else { j };
                } else {
                    // `incomplete` at the end of the input: the rest of the text as an entity name.
                    soup.handle_entityref(&s(i + 1, n));
                    i = n;
                }
            } else if i + 1 < n {
                soup.handle_data("&");
                i += 1;
            } else {
                break;
            }
        }
    }
    if i < n {
        soup.handle_data(&s(i, n));
    }
    soup.end_data(Kind::Text);
    Ok(soup)
}

fn parse_starttag(
    b: &[char],
    i: usize,
    soup: &mut Soup,
    cdata: &mut Option<(String, bool)>,
) -> Option<usize> {
    let endpos = locate_tag_end(b, i + 1);
    if b.get(endpos.wrapping_sub(1)) != Some(&'>') || endpos <= i + 1 {
        return None;
    }
    let (name, mut k) = tag_find(b, i + 1);
    let tag = name.to_lowercase();
    let mut attrs: Vec<(String, Option<String>)> = Vec::new();
    while k < endpos {
        if !lookbehind_ok(b, k) {
            break;
        }
        let Some((name_end, value, end)) = attr_at(b, k) else {
            break;
        };
        let attrname: String = b[k..name_end].iter().collect();
        let value = value.map(|(v0, v1)| {
            let raw: String = b[v0..v1].iter().collect();
            let first = raw.chars().next();
            let unquoted = if raw.len() >= 2
                && matches!(first, Some('\'' | '"'))
                && raw.ends_with(first.unwrap_or(' '))
            {
                raw[1..raw.len() - 1].to_owned()
            } else {
                raw
            };
            if unquoted.is_empty() {
                unquoted
            } else {
                unescape_attr(&unquoted)
            }
        });
        attrs.push((attrname.to_lowercase(), value));
        k = skip_follow(b, end);
    }
    let end: String = b[k.min(endpos)..endpos].iter().collect();
    let end = end.trim();
    if end != ">" && end != "/>" {
        soup.handle_data(&b[i..endpos].iter().collect::<String>());
        return Some(endpos);
    }
    if end.ends_with("/>") {
        soup.handle_starttag(&tag, attrs, false);
        soup.handle_endtag(&tag, true);
    } else {
        soup.handle_starttag(&tag, attrs, true);
        if CDATA.contains(&tag.as_str()) {
            *cdata = Some((tag, false));
        } else if RCDATA.contains(&tag.as_str()) {
            *cdata = Some((tag, true));
        }
    }
    Some(endpos)
}

fn parse_endtag(
    b: &[char],
    i: usize,
    soup: &mut Soup,
    cdata: &mut Option<(String, bool)>,
) -> Option<usize> {
    let gt = b[i + 2..].iter().position(|&c| c == '>')? + i + 2;
    if !b.get(i + 2).is_some_and(char::is_ascii_alphabetic) {
        if b.get(i + 2) == Some(&'>') {
            return Some(i + 3);
        }
        // `parse_bogus_comment`.
        soup.handle_comment(&b[i + 2..gt].iter().collect::<String>(), Kind::Comment);
        return Some(gt + 1);
    }
    let j = locate_tag_end(b, i + 2);
    if b.get(j.wrapping_sub(1)) != Some(&'>') {
        return None;
    }
    let (name, _) = tag_find(b, i + 2);
    soup.handle_endtag(&name.to_lowercase(), true);
    *cdata = None;
    Some(j)
}

fn parse_comment(b: &[char], i: usize, soup: &mut Soup) -> Option<usize> {
    // `commentabruptclose` `-?>` right after `<!--`.
    let k = i + 4;
    if b.get(k) == Some(&'>') {
        soup.handle_comment("", Kind::Comment);
        return Some(k + 1);
    }
    if b.get(k) == Some(&'-') && b.get(k + 1) == Some(&'>') {
        soup.handle_comment("", Kind::Comment);
        return Some(k + 2);
    }
    // `commentclose` `--!?>`.
    let mut j = k;
    while j + 2 < b.len() + 1 {
        if b.get(j) == Some(&'-') && b.get(j + 1) == Some(&'-') {
            if b.get(j + 2) == Some(&'>') {
                soup.handle_comment(&b[k..j].iter().collect::<String>(), Kind::Comment);
                return Some(j + 3);
            }
            if b.get(j + 2) == Some(&'!') && b.get(j + 3) == Some(&'>') {
                soup.handle_comment(&b[k..j].iter().collect::<String>(), Kind::Comment);
                return Some(j + 4);
            }
        }
        j += 1;
    }
    None
}

/// `parse_html_declaration`: `<![CDATA[...]]>` -> CData, `<!doctype ...>` -> Doctype (`decl[len("DOCTYPE "):]`),
/// otherwise a bogus comment.
fn parse_declaration(b: &[char], i: usize, soup: &mut Soup) -> Option<usize> {
    let head: String = b[i..(i + 9).min(b.len())].iter().collect();
    if head == "<![CDATA[" {
        let end = b[i + 9..].windows(3).position(|w| w == [']', ']', '>'])? + i + 9;
        soup.handle_comment(&b[i + 9..end].iter().collect::<String>(), Kind::CData);
        return Some(end + 3);
    }
    if head.eq_ignore_ascii_case("<!doctype") {
        let gt = b[i + 9..].iter().position(|&c| c == '>')? + i + 9;
        let decl: String = b[i + 2..gt].iter().collect();
        soup.handle_comment(decl.get(8..).unwrap_or(""), Kind::Doctype);
        return Some(gt + 1);
    }
    let gt = b[i + 2..].iter().position(|&c| c == '>')? + i + 2;
    soup.handle_comment(&b[i + 2..gt].iter().collect::<String>(), Kind::Comment);
    Some(gt + 1)
}

/// Formatter `minimal` (`EntitySubstitution.substitute_xml`): `&`, `<`, `>`.
fn minimal(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Step of bs4's `Tag._event_stream` (`bs4/element.py`): `Enter` writes a start tag or string, `Exit` writes an
/// end tag. Used by [`decode`] so that the thread's stack does not limit the nesting depth (review G3 C-1).
enum Event {
    Enter(usize),
    Exit(usize),
}

/// Start tag `<name a="..">` (attributes in order, `minimal` values, quotes as in `bs4` `quoted_attribute_value`).
fn open_tag(out: &mut String, name: &str, attrs: &[(String, String)]) {
    out.push('<');
    out.push_str(name);
    let mut sorted: Vec<&(String, String)> = attrs.iter().collect();
    sorted.sort_by(|a, b| a.0.cmp(&b.0));
    for (k, v) in sorted {
        let v = if list_attribute(name, k) {
            list_values(v).join(" ")
        } else {
            v.clone()
        };
        let v = minimal(&v);
        out.push(' ');
        out.push_str(k);
        out.push('=');
        if v.contains('"') {
            if v.contains('\'') {
                out.push('"');
                out.push_str(&v.replace('"', "&quot;"));
                out.push('"');
            } else {
                out.push('\'');
                out.push_str(&v);
                out.push('\'');
            }
        } else {
            out.push('"');
            out.push_str(&v);
            out.push('"');
        }
    }
}

/// Python's `str.isspace` (class `\s` of a `str` regex): Unicode whitespace plus `\x1c`..`\x1f`, which are not
/// Unicode `White_Space` but are used by bs4's `nonwhitespace_re` (`\S+`).
fn py_space(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
}

/// Value of a multi-valued attribute: `bs4.builder.HTMLTreeBuilder._replace_cdata_list_attribute_values` splits it with
/// `nonwhitespace_re.findall` (`\S+`).
pub(super) fn list_values(v: &str) -> Vec<&str> {
    v.split(py_space).filter(|p| !p.is_empty()).collect()
}

/// `str(soup)` (`Tag.decode`, formatter `minimal`), iterative with an explicit stack, like
/// `_event_stream` of bs4 4.13.5, which does not depend on the depth of the Python stack.
fn decode(soup: &Soup, idx: usize, out: &mut String) {
    let mut stack = vec![Event::Enter(idx)];
    while let Some(ev) = stack.pop() {
        let i = match ev {
            Event::Exit(i) => {
                out.push_str("</");
                out.push_str(soup.name(i));
                out.push('>');
                continue;
            }
            Event::Enter(i) => i,
        };
        match &soup.nodes[i] {
            Node::Str { kind, text, parent } => match kind {
                Kind::Text => {
                    if matches!(soup.name(*parent), "script" | "style") {
                        out.push_str(text);
                    } else {
                        out.push_str(&minimal(text));
                    }
                }
                Kind::CData => {
                    out.push_str("<![CDATA[");
                    out.push_str(text);
                    out.push_str("]]>");
                }
                Kind::Comment => {
                    out.push_str("<!--");
                    out.push_str(text);
                    out.push_str("-->");
                }
                Kind::Doctype => {
                    out.push_str("<!DOCTYPE ");
                    out.push_str(text);
                    out.push('>');
                }
                Kind::Pi => {
                    out.push_str("<?");
                    out.push_str(text);
                    out.push('>');
                }
            },
            Node::Tag {
                name,
                attrs,
                children,
                parent,
            } => {
                if parent.is_some() {
                    open_tag(out, name, attrs);
                    if children.is_empty() && VOID.contains(&name.as_str()) {
                        out.push_str("/>");
                        continue;
                    }
                    out.push('>');
                    stack.push(Event::Exit(i));
                }
                stack.extend(children.iter().rev().map(|&c| Event::Enter(c)));
            }
        }
    }
}

/// Tags named `name` in the tree (document order, `find_all`) that are still linked to the root. A preorder walk
/// with an explicit stack like bs4's `Tag.descendants` (review G3 C-1); `idx` itself is not matched.
fn find_all(soup: &Soup, idx: usize, name: &str, out: &mut Vec<usize>) {
    let mut stack: Vec<usize> = match &soup.nodes[idx] {
        Node::Tag { children, .. } => children.iter().rev().copied().collect(),
        Node::Str { .. } => return,
    };
    while let Some(c) = stack.pop() {
        if let Node::Tag {
            name: n, children, ..
        } = &soup.nodes[c]
        {
            if n == name {
                out.push(c);
            }
            stack.extend(children.iter().rev().copied());
        }
    }
}

/// `Tag.string`: a single string child -> its text; a single tag child -> go down to that child; otherwise None (a
/// loop, no recursion; review G3 C-1).
fn tag_string(soup: &Soup, mut idx: usize) -> Option<String> {
    loop {
        let Node::Tag { children, .. } = &soup.nodes[idx] else {
            return None;
        };
        match children.as_slice() {
            [only] => match &soup.nodes[*only] {
                Node::Str { text, .. } => return Some(text.clone()),
                Node::Tag { .. } => idx = *only,
            },
            _ => return None,
        }
    }
}

/// `tag.extract()` for all of `found`: every parent is filtered once.
fn extract(soup: &mut Soup, found: &[usize]) {
    let gone: HashSet<usize> = found.iter().copied().collect();
    let parents: HashSet<usize> = found
        .iter()
        .filter_map(|&idx| match &soup.nodes[idx] {
            Node::Tag { parent, .. } => *parent,
            Node::Str { .. } => None,
        })
        .collect();
    for p in parents {
        if let Node::Tag { children, .. } = &mut soup.nodes[p] {
            children.retain(|c| !gone.contains(c));
        }
    }
}

/// `soup.find_all(class_=class)` over `BeautifulSoup(html, "html.parser")`: the attributes (last value for a duplicate
/// attribute) of every tag whose `class` list contains `class`, in document order. Used by
/// `desk/notifications.py:extract_mentions` (`class_="mention"`). Over [`HTML_NODES`] it is rejected, and large texts
/// take turns, as in [`crate::html::sanitize_html`] (DEV-82).
pub fn find_all_class(
    html: &str,
    class: &str,
) -> Result<Vec<Vec<(String, String)>>, SanitizeError> {
    read_within_limits(html, |soup| attrs_of_class(soup, class))
}

/// Content (`.string`) of every `<style>`, in document order. Limits and turns are the same as for [`find_all_class`].
pub fn style_texts(html: &str) -> Result<Vec<String>, SanitizeError> {
    read_within_limits(html, |soup| {
        let mut found = Vec::new();
        find_all(soup, 0, "style", &mut found);
        found.iter().filter_map(|&t| tag_string(soup, t)).collect()
    })
}

/// `str(BeautifulSoup(html, "html.parser"))`: unclosed tags become balanced. The limits are the same as for
/// [`find_all_class`].
pub fn balanced(html: &str) -> Result<String, SanitizeError> {
    read_within_limits(html, |soup| {
        let mut out = String::new();
        decode(soup, 0, &mut out);
        out
    })
}

fn read_within_limits<T: Send>(
    html: &str,
    read: impl FnOnce(&Soup) -> T + Send,
) -> Result<T, SanitizeError> {
    // The parser copies its text into a `Vec<char>`.
    let weight = guard::count_nodes(html) + html.len() * size_of::<char>() / guard::NODE_BYTES;
    guard::in_turn(weight, || {
        parse_within(html, HTML_NODES).map(|soup| read(&soup))
    })?
}

/// Attributes of every tag whose `class` list contains `class`, in document order.
fn attrs_of_class(soup: &Soup, class: &str) -> Vec<Vec<(String, String)>> {
    let mut out = Vec::new();
    let mut stack: Vec<usize> = match &soup.nodes[0] {
        Node::Tag { children, .. } => children.iter().rev().copied().collect(),
        Node::Str { .. } => Vec::new(),
    };
    while let Some(c) = stack.pop() {
        if let Node::Tag {
            attrs, children, ..
        } = &soup.nodes[c]
        {
            let hit = attrs
                .iter()
                .find(|(k, _)| k == "class")
                .is_some_and(|(_, v)| {
                    let vals = list_values(v);
                    vals.contains(&class) || vals.join(" ") == class
                });
            if hit {
                out.push(attrs.clone());
            }
            stack.extend(children.iter().rev().copied());
        }
    }
    out
}

/// `web_page.py:extract_script_and_style_tags(html)`: parse with `html.parser`, extract all `<script>` and then
/// `<style>` tags (content `.string`), then `str(soup)`.
pub fn extract_script_and_style_tags(html: &str) -> Extracted {
    let mut soup = parse(html);
    let mut take = |name: &str| -> Vec<Option<String>> {
        let mut found = Vec::new();
        find_all(&soup, 0, name, &mut found);
        let texts = found.iter().map(|&t| tag_string(&soup, t)).collect();
        extract(&mut soup, &found);
        texts
    };
    let scripts = take("script");
    let styles = take("style");
    let mut out = String::new();
    decode(&soup, 0, &mut out);
    Extracted {
        html: out,
        scripts,
        styles,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn roundtrip(html: &str) -> (String, Vec<Option<String>>, Vec<Option<String>>) {
        let e = extract_script_and_style_tags(html);
        (e.html, e.scripts, e.styles)
    }

    #[test]
    fn tag_diseimbangkan() {
        let logo = r#"<div class="logo">{}<p>&copy; &amp; <br>x"#;
        let want = r#"<div class="logo">{}<p>© &amp; <br/>x</p></div>"#;
        assert_eq!(balanced(logo).unwrap(), want);
        assert_eq!(balanced("").unwrap(), "");
    }

    #[test]
    fn style_content() {
        let html = "<style>a{}</style><p><style media=print>b > c{}</style></p><style></style>\
                    <script>'<style>d{}</style>'</script>";
        assert_eq!(style_texts(html).unwrap(), ["a{}", "b > c{}"]);
        let many = format!("<style>a{{}}</style>{}", "<br>".repeat(HTML_NODES));
        assert_eq!(style_texts(&many), Err(SanitizeError::TooComplex));
    }

    /// The parse cost is linear in the number of tags, attributes, and extracted tags.
    #[test]
    fn linear_cost() {
        const N: usize = 200_000;
        let started = std::time::Instant::now();
        let e = extract_script_and_style_tags(&"<b>x ".repeat(N));
        assert_eq!(e.html.matches("</b>").count(), N);
        let e = extract_script_and_style_tags(&format!("{}{}", "<b>".repeat(N), "</i> ".repeat(N)));
        assert_eq!(e.html.matches("</b>").count(), N);
        let e = extract_script_and_style_tags(&"<br></br>".repeat(N));
        assert_eq!(e.html.matches("<br/>").count(), N);
        // A void element that has not met its end tag is not scanned again by other end tags.
        let e =
            extract_script_and_style_tags(&format!("{}{}", "<br>".repeat(N), "</em>".repeat(N)));
        assert_eq!(e.html.matches("<br/>").count(), N);
        let attrs: String = (0..N).map(|i| format!(" a{i:06}=\"\"")).collect();
        let html = format!("<p{attrs}></p>");
        assert_eq!(extract_script_and_style_tags(&html).html, html);
        let e = extract_script_and_style_tags(&"<script>1</script>".repeat(N));
        assert_eq!((e.html.as_str(), e.scripts.len()), ("", N));
        assert!(
            started.elapsed() < std::time::Duration::from_secs(20),
            "{:?}",
            started.elapsed()
        );
    }

    /// `extract_script_and_style_tags` = BeautifulSoup 4.13.5 `html.parser` (Python 3.14.8) in the oracle container
    /// (`bs4.BeautifulSoup(html, "html.parser")`, extract `script`/`style`, `str(soup)`): whitespace, attribute order,
    /// multi-valued attributes, void elements and a `<br/>` that opens, entities in text and attributes, nesting,
    /// comments, `pre`/`textarea`, duplicate attributes, script/style.
    #[test]
    fn soup_golden_oracle() {
        type Case = (
            &'static str,
            &'static str,
            Vec<Option<String>>,
            Vec<Option<String>>,
        );
        let cases: Vec<Case> = vec![
            (
                "<footer class=\"web-footer\">\n\t<div class=\"container\">\n\t\t<div>  </div>\n</div></footer>",
                "<footer class=\"web-footer\">\n<div class=\"container\">\n<div> </div>\n</div></footer>",
                vec![],
                vec![],
            ),
            (
                "<a href=\"x\" target=\"_blank\" class=\"text-muted\">Frappe</a>",
                "<a class=\"text-muted\" href=\"x\" target=\"_blank\">Frappe</a>",
                vec![],
                vec![],
            ),
            (
                "<div class=\"  a   b  \">x</div>",
                "<div class=\"a b\">x</div>",
                vec![],
                vec![],
            ),
            (
                "<br><br/><img src=\"a.png\" alt=\"Logo\"><hr>",
                "<br/><br><img alt=\"Logo\" src=\"a.png\"/><hr/></br>",
                vec![],
                vec![],
            ),
            (
                "&copy; Acme &amp; Co & x &nbsp;y &#169; &#xA9; &foo; &foo bar &lt;b&gt;",
                "© Acme &amp; Co &amp; x  y © © &amp;foo &amp;foo bar &lt;b&gt;",
                vec![],
                vec![],
            ),
            (
                "<p title=\"a &amp; b &copy\" data-x='say \"hi\"' data-y=\"it's\" data-z='both \"a\" it's'>t</p>",
                "<p data-x='say \"hi\"' data-y=\"it's\" data-z='both \"a\" it' s'=\"\" title=\"a &amp; b ©\">t</p>",
                vec![],
                vec![],
            ),
            (
                "<input disabled checked=checked VALUE=Abc><BR>",
                "<input checked=\"checked\" disabled=\"\" value=\"Abc\"/><br/>",
                vec![],
                vec![],
            ),
            (
                "<div><span>a</div>b</span>c",
                "<div><span>a</span></div>bc",
                vec![],
                vec![],
            ),
            ("</p>orphan<p>open", "orphan<p>open</p>", vec![], vec![]),
            (
                "<!-- komentar -->x<!---->",
                "<!-- komentar -->x<!-- -->",
                vec![],
                vec![],
            ),
            (
                "a < b > c <1> <",
                "a &lt; b &gt; c &lt;1&gt; &lt;",
                vec![],
                vec![],
            ),
            (
                "<pre>  \n  x  </pre><textarea>  </textarea>",
                "<pre>  \n  x  </pre><textarea>  </textarea>",
                vec![],
                vec![],
            ),
            (
                "<div a=1 a=2 b>x</div>",
                "<div a=\"2\" b=\"\">x</div>",
                vec![],
                vec![],
            ),
            ("<img/><br></br><br/>", "<img/><br/><br/>", vec![], vec![]),
            (
                "<ul>\n  <li>a</li>\n  \n  <li>b</li>\n</ul>",
                "<ul>\n<li>a</li>\n<li>b</li>\n</ul>",
                vec![],
                vec![],
            ),
            (
                "<a href=\"/x?a=1&b=2\">l</a>",
                "<a href=\"/x?a=1&amp;b=2\">l</a>",
                vec![],
                vec![],
            ),
            (
                "<div> </div><div> \t </div>",
                "<div> </div><div> </div>",
                vec![],
                vec![],
            ),
            (
                "<b>x</b><script>var a = \"<b>\";</script><style>.a>b{}</style>z",
                "<b>x</b>z",
                vec![Some("var a = \"<b>\";".to_owned())],
                vec![Some(".a>b{}".to_owned())],
            ),
            ("<p>a<br>b</p>", "<p>a<br/>b</p>", vec![], vec![]),
            (
                "x &#0; &#128; &#x110000; &#65 y",
                "x \u{0} € \u{fffd} A y",
                vec![],
                vec![],
            ),
            (
                "<div data-label=\"Grup &amp; A\">\n\t\t\t\tBuilt on <a href=\"https://frappeframework.com?source=website_footer\" target=\"_blank\" class=\"text-muted\">Frappe</a>\n</div>",
                "<div data-label=\"Grup &amp; A\">\n\t\t\t\tBuilt on <a class=\"text-muted\" href=\"https://frappeframework.com?source=website_footer\" target=\"_blank\">Frappe</a>\n</div>",
                vec![],
                vec![],
            ),
            (
                "<img src='a.png' alt=\"Footer Logo\" class=\"footer-logo\">",
                "<img alt=\"Footer Logo\" class=\"footer-logo\" src=\"a.png\"/>",
                vec![],
                vec![],
            ),
            (
                "<a href=\"https://x.test\"\n\t\t\t\t\t\t\t target=\"_blank\"   rel=\"noreferrer\">L</a>",
                "<a href=\"https://x.test\" rel=\"noreferrer\" target=\"_blank\">L</a>",
                vec![],
                vec![],
            ),
            (
                "<div class=\"\">e</div><div class>f</div>",
                "<div class=\"\">e</div><div class=\"\">f</div>",
                vec![],
                vec![],
            ),
            (
                "<svg><use href=\"#icon-menu\"></use></svg>",
                "<svg><use href=\"#icon-menu\"></use></svg>",
                vec![],
                vec![],
            ),
            (
                "a <![CDATA[ b>c ]]> d<br><![CDATA[e]]><![CDATA[f]]>g",
                "a <![CDATA[ b>c ]]> d<br/><![CDATA[e]]><![CDATA[f]]>g",
                vec![],
                vec![],
            ),
            (
                "<p>a]]>b</p><![cdata[c]]><![CDATA[<b>y</b>",
                "<p>a]]&gt;b</p><!--[cdata[c]]--><![CDATA[<b>y</b>]]>",
                vec![],
                vec![],
            ),
            (
                "<span class=\"x\u{1c}mention\u{a0}y \">a</span>",
                "<span class=\"x mention y\">a</span>",
                vec![],
                vec![],
            ),
        ];
        for (input, want, scripts, styles) in cases {
            let (html, s, st) = roundtrip(input);
            assert_eq!(html, want, "{input:?}");
            assert_eq!(s, scripts, "{input:?}");
            assert_eq!(st, styles, "{input:?}");
        }
    }

    /// Review G3 C-1: `extract_script_and_style_tags` over 200,000 levels of nesting on a thread with a 256 KiB stack
    /// (bs4 4.13.5 is iterative: `_event_stream`/`descendants`). The shape of the output = bs4 in the oracle container
    /// (`'<footer>' + '<div>'*n + 'a' + '</div>'*n + '</footer>'`, scripts `['x']`; the reviewer's `bs4deep.py`).
    #[test]
    fn deeply_nested_soup_without_recursion() {
        const N: usize = 200_000;
        let run = std::thread::Builder::new()
            .stack_size(256 * 1024)
            .spawn(|| {
                let input = format!("<footer>{}a<script>x</script>", "<div>".repeat(N));
                roundtrip(&input)
            })
            .unwrap()
            .join()
            .unwrap();
        let want = format!(
            "<footer>{}a{}</footer>",
            "<div>".repeat(N),
            "</div>".repeat(N)
        );
        assert_eq!(run.0, want);
        assert_eq!(run.1, vec![Some("x".to_string())]);
        assert!(run.2.is_empty());
        // `<style>` at the bottom of 200,000 nested `<b>`: `find_all` finds it without recursion.
        let chain = std::thread::Builder::new()
            .stack_size(256 * 1024)
            .spawn(|| {
                let input = format!("{}<style>{}s</style>", "<b>".repeat(N), "<i>".repeat(3));
                roundtrip(&input)
            })
            .unwrap()
            .join()
            .unwrap();
        assert_eq!(chain.2, vec![Some("<i><i><i>s".to_string())]);
    }

    /// `find_all(class_="mention")` = bs4 4.13.5 in the oracle container: `class` tokens are split by `\S+` (including
    /// `\x1c` and NBSP), case-sensitive, duplicate attribute takes the last value, document order including nested
    /// tags.
    #[test]
    fn find_all_class_oracle() {
        let html = "<span class=\"x\u{1c}mention\">a</span><span class=\"mention\u{a0}y\" data-id=\"b\">b</span>\
                    <p class=\" Mention \">c</p><i class=\"mention\" data-is-group=\"true\" data-id=\"g\"></i>\
                    <b class=\"mention\" data-id=\"1\" data-id=\"2\"><u class=\"mention\" data-id=\"in\"></u></b>";
        let got: Vec<Option<String>> = find_all_class(html, "mention")
            .unwrap()
            .iter()
            .map(|a| {
                a.iter()
                    .find(|(k, _)| k == "data-id")
                    .map(|(_, v)| v.clone())
            })
            .collect();
        let want =
            [None, Some("b"), Some("g"), Some("2"), Some("in")].map(|v| v.map(str::to_owned));
        assert_eq!(got, want);
        assert!(
            find_all_class("<p>tanpa</p><div class=\"\">x</div>", "mention")
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            find_all_class("<a class=\"a  b\">", "a b").unwrap().len(),
            1
        );
        // Limits on the number of tags, text, and attributes.
        let html = |n: usize| format!("<b a>{}", "<i b=c>x".repeat(n));
        assert_eq!(
            find_all_class(&html(HTML_NODES / 3 - 1), "x"),
            Ok(Vec::new())
        );
        let over = find_all_class(&html(HTML_NODES / 3 + 1), "x");
        assert_eq!(over, Err(SanitizeError::TooComplex));
    }
}
