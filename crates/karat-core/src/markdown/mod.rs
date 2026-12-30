//! Subset of markdown2 2.5.5 and `frappe.utils.markdown` (FR-DESK-7, M5-D13, S-DESK-09; docs/m5/timeline.md 2.5).
//!
//! The content of Comments of type `Comment` in docinfo (`frappe/desk/form/load.py:add_comments`) goes through
//! `frappe/utils/__init__.py:markdown(text, sanitize=True, linkify=True)`: text with HTML tags (output of Desk's Quill)
//! as is, otherwise `frappe/utils/data.py:md_to_html` =
//! `markdown2.markdown(text, extras={fenced-code-blocks, tables, header-ids, toc, highlightjs-lang, html-classes
//! {table, img}})`, then `sanitize_html`. Karat ports the path of `markdown2.Markdown.convert` for the following
//! subset, tested against the golden corpus `tests/data/markdown2_corpus.jsonl`
//! (`oracle/scripts/gen_markdown2_corpus.py`):
//!
//! - normalisation of `\r\n`/`\r`, `_detab` (tabs to columns of 4), lines with only spaces are emptied;
//! - paragraphs (`_form_paragraphs`, indentation of 1-3 spaces and indented continuation lines), hard break with two
//!   spaces (`<br />`);
//! - ATX headings `#`..`######` and setext (`===`/`---`) with `header-ids` (ASCII `_slugify`, duplicate counter);
//! - hr (`_hr_re`) and indented code blocks (`_do_code_blocks`);
//! - one-level lists (`*`/`+`/`-` or `N.`, attribute `start`), tight as well as loose (single-line items);
//! - code spans with one backtick (`_encode_code`), backslash escapes (`_encode_backslash_escapes`; another `\` as in
//!   `C:\data` stays), `&` outside an entity (`_encode_amps_and_angles`);
//! - square brackets and `|` as plain text (`[1]`, `[ ]`, `[a][b]` without a definition, `a | b` without a separator
//!   row);
//! - inline links and images `[text](url "title")`/`![alt](src)` (`_do_links`/`LinkProcessor`, [`links`], G4-fix-j
//!   K-M5-63 a);
//! - emphasis/strong `*`/`_` (`GFMItalicAndBoldProcessor`, [`emphasis`]).
//!
//! Input that could touch other syntax (HTML, autolinks, blockquotes, link definitions, an image alt with an escape
//! or code span, a URL with a code span, tables, fenced code, a backtick escape, nested lists or items with
//! continuation lines, non-ASCII headings that need NFKD) is rejected with [`MarkdownError::Unsupported`]; the caller
//! answers it with D-4 (STUB S-DESK-09). Content stored by `Comment.validate` (`sanitize_html` `always_sanitize`) never
//! contains a raw `<`/`>` except HTML comments, so that rejection only affects markdown syntax outside the subset. The
//! subset was extended by G3-fix-u (K-M5-48): plain text does not trigger D-4.

#[cfg(test)]
mod corpus_tests;
mod emphasis;
mod links;

use crate::html::{SanitizeError, has_html_tags, in_turn, sanitize_html};
use crate::limits::{MARKDOWN_NODES, MARKDOWN_WORK, PLAIN_MARKDOWN_BYTES, PLAIN_MARKDOWN_WORK};
use crate::pystr::{is_py_space, py_isdecimal, py_word_char};
use std::cell::Cell;
use std::collections::HashMap;

/// The marker `<!-- markdown -->` (`utils/__init__.py:markdown`).
pub const MARKDOWN_MARKER: &str = "<!-- markdown -->";

/// Failure of [`md_to_html`]/[`markdown`].
#[derive(Debug, thiserror::Error)]
pub enum MarkdownError {
    /// Syntax outside Karat's subset (D-4 S-DESK-09).
    #[error("markdown2 syntax outside the Karat subset ({0})")]
    Unsupported(&'static str),
    /// `sanitize_html`: `RecursionError` from `is_json`, or HTML over Karat's limits.
    #[error(transparent)]
    Sanitize(#[from] SanitizeError),
}

impl From<MarkdownError> for crate::FrappeError {
    fn from(e: MarkdownError) -> Self {
        match e {
            // STUB S-DESK-09: markdown2 syntax outside the subset, in Comments, email, and prints (M7 hardening,
            // SPEC.md:577).
            MarkdownError::Unsupported(_) => crate::FrappeError::not_implemented(e.to_string()),
            MarkdownError::Sanitize(e) => e.into(),
        }
    }
}

/// Bytes of text per unit of turn weight: a conversion holds several copies of its text, and one HTML node is 370
/// bytes.
const BYTES_PER_NODE: usize = 50;

fn unsupported<T>(what: &'static str) -> Result<T, MarkdownError> {
    Err(MarkdownError::Unsupported(what))
}

/// A complete placeholder ([`Converter::code_key`], [`escape_key`], [`links::url_key`], [`links::span_key`]) whose
/// opening marker is at `at`: its range, its marker, and its number.
fn placeholder(text: &str, at: usize) -> Option<(std::ops::Range<usize>, char, usize)> {
    let (before, key) = text.split_at_checked(at)?;
    let mut chars = key.chars();
    let (kind, body) = (chars.next()?, chars.as_str());
    let (letter, close) = match kind {
        '\u{e000}' => ("", '\u{e001}'),
        '\u{e002}' => ("e", '\u{e003}'),
        '\u{e004}' => ("u", '\u{e005}'),
        '\u{e006}' => ("s", '\u{e007}'),
        _ => return None,
    };
    let start = before.strip_suffix(letter)?.len();
    let digits = body.bytes().take_while(u8::is_ascii_digit).count();
    let (n, after) = body.split_at_checked(digits)?;
    let after = after.strip_prefix(close)?.strip_prefix(letter)?;
    Some((start..text.len() - after.len(), kind, n.parse().ok()?))
}

/// The conversion cost exceeds [`crate::limits::MARKDOWN_WORK`] (DEV-82).
fn too_complex<T>() -> Result<T, MarkdownError> {
    unsupported("emphasis or link markers are too complex")
}

/// `utils/data.py:is_html(text)`: `HTML_TAG_PATTERN = re.compile("<[^>]+>")` matches somewhere.
pub fn is_html(text: &str) -> bool {
    let b = text.as_bytes();
    let mut i = 0;
    while let Some(off) = b[i..].iter().position(|&c| c == b'<') {
        let lt = i + off;
        match b[lt + 1..].iter().position(|&c| c == b'>') {
            Some(0) => i = lt + 1,
            Some(_) => return true,
            None => return false,
        }
    }
    false
}

/// `frappe/utils/__init__.py:markdown(text, sanitize=True, linkify=True)`; `None` = the value is not a string
/// (`is_html` is false, `md_to_html(None or "")`).
pub fn markdown(text: Option<&str>) -> Result<String, MarkdownError> {
    let html = match text {
        Some(t) if is_html(t) && (!t.contains(MARKDOWN_MARKER) || has_html_tags(t)) => t.to_owned(),
        other => md_to_html(other.unwrap_or(""))?,
    };
    let html = html.replace(MARKDOWN_MARKER, "");
    Ok(sanitize_html(&html)?)
}

/// Characters that are rejected at once: HTML/autolink/blockquote (`<`, `>`), other line separators of `str.splitlines`
/// (used by `_detab`), control characters, and the private use area (Karat's placeholders for code spans and escapes).
fn check_chars(text: &str) -> Result<(), MarkdownError> {
    for c in text.chars() {
        match c {
            '<' | '>' => return unsupported("HTML or blockquote"),
            '\n' | '\t' => {}
            c if (c as u32) < 0x20 || c == '\u{7f}' || c == '\u{85}' => {
                return unsupported("control character");
            }
            '\u{2028}' | '\u{2029}' => return unsupported("Unicode line separator"),
            '\u{e000}'..='\u{f8ff}' => return unsupported("private-use character"),
            _ => {}
        }
    }
    Ok(())
}

/// Syntax outside the subset that is recognised from the whole text: fenced code and code spans with double marks
/// (` `` `), a backslash before a backtick (`_code_span_re` `(?<!\\)`), link definitions (`_strip_link_definitions`
/// `^[ ]{0,3}\[(.+)\]:`), tables (extra `tables`: a line with `|` followed by a separator row), and ATX headings with
/// `\#` (`(?<!\\)\#*`). [`links`] handles inline links and images (G4-fix-j, K-M5-63 a); other square brackets (`[1]`,
/// `[ ]`, `[a][b]` without a definition) stay plain text in markdown2.
fn check_syntax(text: &str) -> Result<(), MarkdownError> {
    if text.contains("``") {
        return unsupported("fenced code or a code span with double markers");
    }
    if text.contains("\\`") {
        return unsupported("escape backtick");
    }
    let lines: Vec<&str> = text.split('\n').collect();
    for (i, line) in lines.iter().enumerate() {
        let t = line.trim_start_matches([' ', '\t']);
        if t.starts_with('[') && t.contains("]:") {
            return unsupported("link definition");
        }
        if line.starts_with('#') && line.contains("\\#") {
            return unsupported("heading with a # escape");
        }
        if line.contains('|') && lines.get(i + 1).is_some_and(|next| is_table_rule(next)) {
            return unsupported("table");
        }
    }
    Ok(())
}

/// Candidate for a table separator row (`Tables.run`, the underline row): only `|`, `:`, `-`, and spaces (Unicode
/// `\s`), containing `|` and `-`.
fn is_table_rule(line: &str) -> bool {
    line.contains('|')
        && line.contains('-')
        && line
            .chars()
            .all(|c| matches!(c, '|' | ':' | '-') || is_py_space(c))
}

/// `Markdown._detab_line` (833-842).
fn detab_line(line: &str) -> String {
    let mut out = String::new();
    let mut col = 0usize;
    for c in line.chars() {
        if c == '\t' {
            let pad = 4 - col % 4;
            out.extend(std::iter::repeat_n(' ', pad));
            col += pad;
        } else {
            out.push(c);
            col += 1;
        }
    }
    out
}

/// `Markdown._detab` (844-866): `"\n".join(_detab_line(l) for l in text.splitlines())` (the last newline is lost).
fn detab(text: &str) -> String {
    if !text.contains('\t') {
        return text.to_owned();
    }
    let mut lines: Vec<&str> = text.split('\n').collect();
    if text.ends_with('\n') {
        lines.pop();
    }
    lines
        .into_iter()
        .map(detab_line)
        .collect::<Vec<_>>()
        .join("\n")
}

/// Run of spaces that is rejected (`[ \t]{0,99}` in `_h_re` and the backtracking limits of the upstream regexes).
const LONG_SPACES: &str = "                                                 ";

/// Number of spaces at the start of the line (the text has been through `_detab`).
fn indent(line: &str) -> usize {
    line.len() - line.trim_start_matches(' ').len()
}

/// `_hr_re` = `^[ ]{0,3}([-_*])[ ]{0,2}(\1[ ]{0,2}){2,}$`.
fn is_hr(line: &str) -> bool {
    let lead = indent(line);
    if lead > 3 {
        return false;
    }
    let rest = &line[lead..];
    let Some(mark) = rest.chars().next() else {
        return false;
    };
    if !matches!(mark, '-' | '_' | '*') {
        return false;
    }
    let mut marks = 0;
    let mut spaces = 0;
    for c in rest.chars() {
        if c == mark {
            marks += 1;
            spaces = 0;
        } else if c == ' ' {
            spaces += 1;
            if spaces > 2 {
                return false;
            }
        } else {
            return false;
        }
    }
    marks >= 3
}

/// Setext underline `^(=+|-+)[ \t]*` (first alternative of `_h_re`): heading level.
fn setext_level(line: &str) -> Option<usize> {
    let t = line.trim_end_matches([' ', '\t']);
    if t.is_empty() {
        None
    } else if t.bytes().all(|b| b == b'=') {
        Some(1)
    } else if t.bytes().all(|b| b == b'-') {
        Some(2)
    } else {
        None
    }
}

/// A line that markdown2 reads as an hr (`_hr_re`) or a setext underline (`(=+|-+)[ \t]*`), and a line that is
/// only a list marker. Called after valid hrs and setext headings have been handled; the rest is rejected.
fn is_rule_like(line: &str) -> bool {
    let t = line.trim_end_matches([' ', '\t']);
    if !t.is_empty() && (t.chars().all(|c| c == '=') || t.chars().all(|c| c == '-')) {
        return true;
    }
    let marks: Vec<char> = t.chars().filter(|c| *c != ' ').collect();
    if marks.len() >= 3
        && marks.iter().all(|c| *c == marks[0])
        && matches!(marks[0], '-' | '*' | '_')
    {
        return true;
    }
    matches!(t, "-" | "*" | "+")
}

/// Class of the list marker (`_marker_ul` / `_marker_ol`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ListKind {
    Ul,
    Ol,
}

/// List item at the start of a line: `(?:[*+-]|\d+\.)[ \t]+` followed by a character that is not a space. Returns
/// (kind, marker, text).
fn list_item(line: &str) -> Option<(ListKind, &str, &str)> {
    let (kind, marker_len) = match line.as_bytes().first()? {
        b'*' | b'+' | b'-' => (ListKind::Ul, 1),
        b'0'..=b'9' => {
            let digits = line.bytes().take_while(u8::is_ascii_digit).count();
            if line.as_bytes().get(digits) != Some(&b'.') {
                return None;
            }
            (ListKind::Ol, digits + 1)
        }
        _ => return None,
    };
    let rest = &line[marker_len..];
    let text = rest.trim_start_matches([' ', '\t']);
    if text.len() == rest.len() || text.is_empty() {
        return None;
    }
    Some((kind, &line[..marker_len], text))
}

/// List marker followed only by spaces/tabs (`- `, `1.  `): with `re.S`, the `(?:.+?)` of `_list_item_re` makes
/// the next line the text of the item.
fn bare_list_marker(line: &str) -> bool {
    let marker_len = match line.as_bytes().first() {
        Some(b'*' | b'+' | b'-') => 1,
        Some(b'0'..=b'9') => {
            let digits = line.bytes().take_while(u8::is_ascii_digit).count();
            if line.as_bytes().get(digits) != Some(&b'.') {
                return false;
            }
            digits + 1
        }
        _ => return false,
    };
    let rest = &line[marker_len..];
    !rest.is_empty() && rest.trim_matches([' ', '\t']).is_empty()
}

/// Line that starts with a non-ASCII decimal digit (the Unicode `\d` in `_marker_ol`).
fn starts_with_unicode_digit(line: &str) -> bool {
    line.chars()
        .next()
        .is_some_and(|c| !c.is_ascii_digit() && py_isdecimal(c))
}

/// ATX heading (second alternative of `_h_re`): `(\#{1,6})[ \t]*(.+?)[ \t]{0,99}(?<!\\)\#*\n+`. `Ok(None)` = not a
/// heading.
fn atx_header(line: &str) -> Result<Option<(usize, &str)>, MarkdownError> {
    let k = line.bytes().take_while(|&b| b == b'#').count();
    if k == 0 {
        return Ok(None);
    }
    if k == line.len() {
        // `#` alone does not match; `##`.. matches through backtracking with the text `#` (id `-1`).
        return if k == 1 {
            Ok(None)
        } else {
            unsupported("heading without text")
        };
    }
    let n = k.min(6);
    let rest = line[n..].trim_start_matches([' ', '\t']);
    let text = rest.trim_end_matches('#').trim_end_matches([' ', '\t']);
    if text.is_empty() {
        return unsupported("heading without text");
    }
    if !text.is_ascii() {
        return unsupported("non-ASCII heading (NFKD slug)");
    }
    Ok(Some((n, text)))
}

/// `_slugify(value)` (4398-4410) for ASCII text: remove `[^\w\s-]`, `strip`, `lower`, `[-\s]+` -> `-`.
fn slugify_ascii(value: &str) -> String {
    let kept: String = value
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-' || is_py_space(*c))
        .collect();
    let lowered = kept.trim_matches(is_py_space).to_ascii_lowercase();
    let mut out = String::new();
    let mut in_sep = false;
    for c in lowered.chars() {
        if c == '-' || is_py_space(c) {
            if !in_sep {
                out.push('-');
            }
            in_sep = true;
        } else {
            out.push(c);
            in_sep = false;
        }
    }
    out
}

/// `_escape_table` (`markdown2.py` 153-154) in the insertion order of `_encode_backslash_escapes`.
const ESCAPABLE: &str = "\\`*_{}[]()>#+-.!";

/// Escape placeholder number `i` in [`ESCAPABLE`]. Starts and ends with a word character like upstream's hash
/// `md5-<hex>`, so the emphasis flanking rules and `_encode_amps_and_angles` around it behave the same.
fn escape_key(i: usize) -> String {
    format!("e\u{e002}{i}\u{e003}e")
}

/// `_escape_special_chars` -> `_encode_backslash_escapes` (2247-2250) for text without raw tags: `\` followed by a
/// character of the escape table becomes a placeholder that `_unescape_special_chars` restores; another `\` stays
/// (`C:\data`).
fn backslash_escapes(text: &str) -> String {
    if !text.contains('\\') {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len() + 16);
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let escaped = if c == '\\' {
            chars.peek().and_then(|n| ESCAPABLE.find(*n))
        } else {
            None
        };
        match escaped {
            Some(i) => {
                chars.next();
                out.push_str(&escape_key(i));
            }
            None => out.push(c),
        }
    }
    out
}

/// `_outdent` (`^(\t|[ ]{1,4})`) for one line of a code block.
fn outdent(line: &str) -> &str {
    let n = indent(line).min(4);
    &line[n..]
}

/// Block produced by `_run_block_gamut`.
#[derive(Debug)]
enum Block<'a> {
    Header(usize, &'a str),
    Hr,
    /// Lines of a code block as is (indented or empty), with the first and last line not empty.
    Code(Vec<&'a str>),
    /// The line of an item and whether the `eols` of that item are two newlines (`_list_item_re` group 5).
    List(ListKind, Vec<(&'a str, bool)>),
    Para(Vec<&'a str>),
}

/// One conversion (`Markdown.reset`: table of code and counter of heading ids per call).
struct Converter {
    /// What is left of the work allowance ([`crate::limits::MARKDOWN_WORK`]).
    left: Cell<usize>,
    code: Vec<String>,
    header_ids: HashMap<String, usize>,
    /// URLs of `_protect_url` (already through `_html_escape_url`), restored by `_unescape_special_chars`.
    urls: Vec<String>,
    /// Image alts of `_hash_span`, restored by `_unhash_html_spans` after `_unescape_special_chars`.
    spans: Vec<String>,
}

impl Converter {
    /// `work`: work allowance for emphasis and links ([`emphasis::spend`]).
    fn new(work: usize) -> Self {
        Self {
            left: Cell::new(work),
            code: Vec::new(),
            header_ids: HashMap::new(),
            urls: Vec::new(),
            spans: Vec::new(),
        }
    }

    /// Placeholder of `_hash_text` for the content of code span number `n`.
    fn code_key(n: usize) -> String {
        format!("\u{e000}{n}\u{e001}")
    }

    /// `header_id_from_text(text, prefix=None)` (1561-1588).
    fn header_id(&mut self, text: &str) -> String {
        let mut id = slugify_ascii(text);
        let count = self.header_ids.entry(id.clone()).or_insert(0);
        *count += 1;
        if id.is_empty() || *count > 1 {
            id.push_str(&format!("-{count}"));
        }
        id
    }

    /// `_do_code_spans` (1995-2018) for paired single backticks: the content goes through `strip(" \t")`,
    /// `_encode_code`, and is then hashed until `_unescape_special_chars`.
    fn code_spans(&mut self, text: &str) -> Result<String, MarkdownError> {
        if !text.contains('`') {
            return Ok(text.to_owned());
        }
        if text.contains("``") || text.matches('`').count() % 2 == 1 {
            return unsupported("code span with double markers or unpaired");
        }
        let mut out = String::new();
        let mut parts = text.split('`');
        if let Some(first) = parts.next() {
            out.push_str(first);
        }
        while let (Some(code), Some(after)) = (parts.next(), parts.next()) {
            let c = code
                .trim_matches([' ', '\t'])
                .replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;");
            self.code.push(c);
            out.push_str("<code>");
            out.push_str(&Self::code_key(self.code.len() - 1));
            out.push_str("</code>");
            out.push_str(after);
        }
        Ok(out)
    }

    /// `_run_span_gamut` (1251-1274) for the subset: code spans, backslash escapes, inline links and images
    /// (`_do_links`, [`links`]), `_encode_amps_and_angles`, emphasis, hard breaks.
    fn span_gamut(&mut self, text: &str) -> Result<String, MarkdownError> {
        let text = self.code_spans(text)?;
        let text = backslash_escapes(&text);
        let text = self.links(&text)?;
        let text = encode_amps(&text);
        let Some(text) = emphasis::italics_and_bold(&text, &self.left) else {
            return too_complex();
        };
        Ok(hard_breaks(&text))
    }

    /// `_list_sub` + `_process_list_items` + `_list_item_sub` (1703-1850): tight items through the span gamut, loose
    /// items (`"\n\n" in item` or the previous item ended in two newlines) through `_run_block_gamut` = one paragraph.
    fn list(&mut self, kind: ListKind, items: &[(&str, bool)]) -> Result<String, MarkdownError> {
        let tag = match kind {
            ListKind::Ul => "ul",
            ListKind::Ol => "ol",
        };
        let mut opts = String::new();
        if kind == ListKind::Ol
            && let Some((_, marker, _)) = items.first().and_then(|(l, _)| list_item(l))
            && marker != "1."
        {
            opts = format!(" start=\"{}\"", &marker[..marker.len() - 1]);
        }
        let mut out = format!("<{tag}{opts}>\n");
        let mut last_two_eols = false;
        for (line, two_eols) in items {
            let Some((_, _, item)) = list_item(line) else {
                return unsupported("list line");
            };
            let loose = *two_eols || last_two_eols;
            last_two_eols = *two_eols;
            out.push_str("<li>");
            if loose {
                if item.starts_with('#') {
                    return unsupported("heading in a loose list item");
                }
                let html = self.span_gamut(item)?;
                out.push_str("<p>");
                out.push_str(html.trim_start_matches([' ', '\t']));
                out.push_str("</p>");
            } else {
                out.push_str(&self.span_gamut(item)?);
            }
            out.push_str("</li>\n");
        }
        out.push_str(&format!("</{tag}>"));
        Ok(out)
    }

    /// `_code_block_sub` (1921-1934): `_outdent`, `lstrip("\n")`, `rstrip()`, `_encode_code`.
    fn code_block(lines: &[&str]) -> String {
        let body = lines
            .iter()
            .map(|l| outdent(l))
            .collect::<Vec<_>>()
            .join("\n");
        let body = body.trim_start_matches('\n').trim_end_matches(is_py_space);
        let body = body
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;");
        format!("<pre><code>{body}\n</code></pre>")
    }

    fn convert(&mut self, text: &str) -> Result<String, MarkdownError> {
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        check_chars(&text)?;
        check_syntax(&text)?;
        let text = detab(&format!("{text}\n\n"));
        let blocks = blocks(&text)?;
        let mut out: Vec<String> = Vec::new();
        for b in blocks {
            out.push(match b {
                Block::Header(n, t) => {
                    let id = self.header_id(t);
                    let html = self.span_gamut(t)?;
                    format!("<h{n} id=\"{id}\">{html}</h{n}>")
                }
                Block::Hr => "<hr />".to_owned(),
                Block::Code(lines) => Self::code_block(&lines),
                Block::List(kind, items) => self.list(kind, &items)?,
                Block::Para(lines) => {
                    let html = self.span_gamut(&lines.join("\n"))?;
                    format!("<p>{}</p>", html.trim_start_matches([' ', '\t']))
                }
            });
        }
        if out.is_empty() {
            out.push("<p></p>".to_owned());
        }
        let mut html = String::new();
        self.restore(&out.join("\n\n"), &mut html);
        html.push('\n');
        Ok(html)
    }

    /// `_unescape_special_chars`: the URLs of `_protect_url` (whose value may contain escapes), escaped characters, and
    /// the content of code spans come back; then `_unhash_html_spans`: image alts. Upstream replaces the placeholders
    /// one by one in the whole text; here one pass, because the content of code spans and alts never contains
    /// placeholders. A placeholder that emphasis has cut is no longer recognised and stays behind, like upstream's
    /// hash.
    fn restore(&self, text: &str, out: &mut String) {
        let mut rest = text;
        while let Some(at) = rest.find(|c| ('\u{e000}'..='\u{e007}').contains(&c)) {
            let end = match placeholder(rest, at) {
                Some((range, kind, n)) if self.has(kind, n) => {
                    out.push_str(&rest[..range.start]);
                    match kind {
                        '\u{e000}' => out.push_str(&self.code[n]),
                        '\u{e002}' => out.extend(ESCAPABLE.chars().nth(n)),
                        '\u{e004}' => self.restore(&self.urls[n], out),
                        _ => out.push_str(&self.spans[n]),
                    }
                    range.end
                }
                _ => {
                    let end = at + rest[at..].chars().next().map_or(1, char::len_utf8);
                    out.push_str(&rest[..end]);
                    end
                }
            };
            rest = &rest[end..];
        }
        out.push_str(rest);
    }

    /// Whether placeholder number `n` of kind `kind` was ever created.
    fn has(&self, kind: char, n: usize) -> bool {
        n < match kind {
            '\u{e000}' => self.code.len(),
            '\u{e002}' => ESCAPABLE.len(),
            '\u{e004}' => self.urls.len(),
            _ => self.spans.len(),
        }
    }
}

/// The piece of non-empty lines being collected: a list (its first line is a list item at the start of a block) or a
/// paragraph.
#[derive(Default)]
struct Chunk<'a> {
    lines: Vec<&'a str>,
    list: bool,
}

/// Close the piece. A list of the same kind that only empty lines separate from the previous list continues it as a
/// loose list (the `whole_list` alternative `\n{2,}(?=\S)(?![ \t]*marker[ \t]+)` only stops at a line that is not
/// a marker of the same kind).
fn flush<'a>(chunk: &mut Chunk<'a>, out: &mut Vec<Block<'a>>) -> Result<(), MarkdownError> {
    if chunk.lines.is_empty() {
        return Ok(());
    }
    let lines = std::mem::take(&mut chunk.lines);
    if !std::mem::take(&mut chunk.list) {
        out.push(Block::Para(lines));
        return Ok(());
    }
    let mut kind = None;
    let mut items = Vec::with_capacity(lines.len());
    for l in lines {
        match list_item(l) {
            Some((k, _, item)) if kind.is_none_or(|prev| prev == k) => {
                if list_item(item).is_some() || is_rule_like(item) {
                    return unsupported("nested list item");
                }
                kind = Some(k);
                items.push((l, false));
            }
            _ => return unsupported("list continuation line"),
        }
    }
    let Some(kind) = kind else {
        return unsupported("list line");
    };
    if let Some(Block::List(prev, prev_items)) = out.last_mut()
        && *prev == kind
    {
        if let Some(last) = prev_items.last_mut() {
            last.1 = true;
        }
        prev_items.extend(items);
        return Ok(());
    }
    out.push(Block::List(kind, items));
    Ok(())
}

/// `_run_block_gamut` (1220-1248) over the subset, line by line in the order of the upstream passes: headings (setext
/// and then ATX), hr, lists (only at the start of the text or after an empty line/heading/hr, `(?:(?<=\n\n)|\A\n?)`),
/// code blocks (`(?:\n\n|\A\n?)` and then lines indented by 4 spaces; an indented line in the middle of a paragraph
/// stays part of it), then paragraphs.
fn blocks(text: &str) -> Result<Vec<Block<'_>>, MarkdownError> {
    // `_ws_only_line_re`: lines with only spaces/tabs are emptied.
    let lines: Vec<&str> = text
        .split('\n')
        .map(|l| {
            if l.trim_matches([' ', '\t']).is_empty() {
                ""
            } else {
                l
            }
        })
        .collect();
    let mut out: Vec<Block<'_>> = Vec::new();
    let mut chunk = Chunk::default();
    // Position after the start of the text, an empty line, a heading, or an hr (upstream output ends in `\n\n`): lists
    // and code blocks may start. False only right after a code block that an unindented line closed.
    let mut fresh = true;
    // A list just closed by an empty line: an indented line after it continues its item (`(?=\S)`).
    let mut list_open = false;
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        if line.is_empty() {
            if !chunk.lines.is_empty() {
                list_open = chunk.list;
                flush(&mut chunk, &mut out)?;
            }
            fresh = true;
            i += 1;
            continue;
        }
        if line.contains(LONG_SPACES) {
            return unsupported("consecutive spaces");
        }
        let lead = indent(line);
        let body = &line[lead..];
        if starts_with_unicode_digit(body) {
            return unsupported("non-ASCII digit at the start of a line");
        }
        if bare_list_marker(body) {
            return unsupported("list marker without text");
        }
        if list_open && lead > 0 {
            return unsupported("list item continuation after an empty line");
        }
        list_open = false;
        if chunk.lines.is_empty() && fresh && lead >= 4 {
            // `_do_code_blocks`: indented lines and the empty lines between them.
            let mut last = i;
            let mut j = i;
            while j < lines.len() && (lines[j].is_empty() || indent(lines[j]) >= 4) {
                if !lines[j].is_empty() {
                    if lines[j].contains(LONG_SPACES) {
                        return unsupported("consecutive spaces");
                    }
                    last = j;
                }
                j += 1;
            }
            // A code line right before a setext underline becomes heading text (`_do_headers` comes first).
            if lines
                .get(last + 1)
                .is_some_and(|l| setext_level(l).is_some())
            {
                return unsupported("indented setext heading");
            }
            out.push(Block::Code(lines[i..=last].to_vec()));
            fresh = false;
            i = last + 1;
            continue;
        }
        if let Some(level) = lines.get(i + 1).and_then(|l| setext_level(l)) {
            if lines[i + 1].trim_end_matches([' ', '\t']) == "-" {
                return unsupported("setext underline with a single marker");
            }
            if chunk.list
                || lead > 0
                || line.starts_with('#')
                || is_rule_like(line)
                || list_item(line).is_some()
            {
                return unsupported("setext heading outside the subset");
            }
            if !line.is_ascii() {
                return unsupported("non-ASCII heading (NFKD slug)");
            }
            flush(&mut chunk, &mut out)?;
            out.push(Block::Header(level, line));
            fresh = true;
            i += 2;
            continue;
        }
        if is_hr(line) {
            flush(&mut chunk, &mut out)?;
            out.push(Block::Hr);
            fresh = true;
            i += 1;
            continue;
        }
        if is_rule_like(body) {
            return unsupported("hr or setext");
        }
        if lead == 0
            && let Some((n, t)) = atx_header(line)?
        {
            if chunk.list {
                return unsupported("heading after a list item");
            }
            flush(&mut chunk, &mut out)?;
            out.push(Block::Header(n, t));
            fresh = true;
            i += 1;
            continue;
        }
        let item = lead <= 3 && list_item(body).is_some();
        if chunk.lines.is_empty() {
            if item && lead > 0 {
                return unsupported("indented list");
            }
            if item && !fresh {
                return unsupported("list item after a code block");
            }
            chunk.list = item;
        } else if chunk.list && (lead > 0 || !item) {
            return unsupported("list continuation line");
        }
        chunk.lines.push(line);
        i += 1;
    }
    flush(&mut chunk, &mut out)?;
    Ok(out)
}

/// `_encode_amps_and_angles` (2212-2226) for text without a raw `<`/`>`: an `&` not followed by
/// `#?[xX]?(?:[0-9a-fA-F]+|\w+);` becomes `&amp;` (`_AMPERSAND_RE`), then `_ESCAPED_AMPERSAND_RE`
/// `(?:\\)*\&(body)` becomes `&amp;body`. After the first step every `&` is followed by an entity body, and pairs of
/// `\\` are already escape placeholders, so the second step = every `\&` becomes `&amp;`.
fn encode_amps(text: &str) -> String {
    let out = encode_naked_amps(text);
    if out.contains("\\&") {
        out.replace("\\&", "&amp;")
    } else {
        out
    }
}

/// `_AMPERSAND_RE.sub("&amp;", text)`.
fn encode_naked_amps(text: &str) -> String {
    if !text.contains('&') {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len() + 8);
    let mut rest = text;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        let body = after.strip_prefix('#').unwrap_or(after);
        let word_len: usize = body
            .chars()
            .take_while(|c| py_word_char(*c))
            .map(char::len_utf8)
            .sum();
        if word_len > 0 && body[word_len..].starts_with(';') {
            out.push('&');
        } else {
            out.push_str("&amp;");
        }
        rest = after;
    }
    out.push_str(rest);
    out
}

/// Hard break `re.sub(r" {2,}\n(?!\<(?:\/?(ul|ol|li))\>)", "<br />\n", text)`.
fn hard_breaks(text: &str) -> String {
    if !text.contains("  \n") {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len() + 16);
    let mut lines = text.split('\n').peekable();
    while let Some(line) = lines.next() {
        if lines.peek().is_none() {
            out.push_str(line);
            break;
        }
        let trimmed = line.trim_end_matches(' ');
        let next = lines.peek().copied().unwrap_or("");
        let blocked = ["<ul>", "</ul>", "<ol>", "</ol>", "<li>", "</li>"]
            .iter()
            .any(|t| next.starts_with(t));
        if line.len() - trimmed.len() >= 2 && !blocked {
            out.push_str(trimmed);
            out.push_str("<br />\n");
        } else {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

/// Yield the tokio worker to other tasks between the conversions of many texts.
pub async fn give_way() {
    tokio::task::yield_now().await;
}

/// `frappe/utils/data.py:md_to_html(text)` for Karat's subset (see the module documentation). Heavy ones are started
/// over outside the tokio workers, taking turns together with the large sanitises (DEV-82).
pub fn md_to_html(text: &str) -> Result<String, MarkdownError> {
    if text.len() <= PLAIN_MARKDOWN_BYTES {
        let mut direct = Converter::new(PLAIN_MARKDOWN_WORK);
        let html = direct.convert(text);
        // What is left of the allowance does not affect the result.
        if direct.left.get() > 0 {
            return html;
        }
    }
    let weight = MARKDOWN_NODES + text.len() / BYTES_PER_NODE;
    in_turn(weight, || Converter::new(MARKDOWN_WORK).convert(text))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timeline_research_cases() {
        let ok = |t: &str| md_to_html(t).unwrap();
        assert_eq!(ok("halo"), "<p>halo</p>\n");
        assert_eq!(ok("a\n\nb"), "<p>a</p>\n\n<p>b</p>\n");
        assert_eq!(ok("a  \nb"), "<p>a<br />\nb</p>\n");
        assert_eq!(ok("# judul"), "<h1 id=\"judul\">judul</h1>\n");
        assert_eq!(
            ok("- satu\n- dua"),
            "<ul>\n<li>satu</li>\n<li>dua</li>\n</ul>\n"
        );
        assert_eq!(ok(""), "<p></p>\n");
        assert_eq!(ok("a\tb"), "<p>a   b</p>\n");
        assert_eq!(
            ok("2. a\n3. b"),
            "<ol start=\"2\">\n<li>a</li>\n<li>b</li>\n</ol>\n"
        );
        assert_eq!(
            ok("*miring* **tebal** `kode`"),
            "<p><em>miring</em> <strong>tebal</strong> <code>kode</code></p>\n"
        );
        assert_eq!(ok("a & b &amp; c"), "<p>a &amp; b &amp; c</p>\n");
    }

    #[test]
    fn plain_text_g3fixu() {
        let ok = |t: &str| md_to_html(t).unwrap();
        assert_eq!(ok("[1]"), "<p>[1]</p>\n");
        assert_eq!(ok("a [b] c [ ]"), "<p>a [b] c [ ]</p>\n");
        assert_eq!(ok("C:\\data\\*.txt"), "<p>C:\\data*.txt</p>\n");
        assert_eq!(ok("\\\\"), "<p>\\</p>\n");
        assert_eq!(ok("a | b"), "<p>a | b</p>\n");
        assert_eq!(
            ok("    kode & x"),
            "<pre><code>kode &amp; x\n</code></pre>\n"
        );
        assert_eq!(ok("teks\n    lanjut"), "<p>teks\n    lanjut</p>\n");
        assert_eq!(ok("a\n***\nb"), "<p>a</p>\n\n<hr />\n\n<p>b</p>\n");
        assert_eq!(ok("judul\n==="), "<h1 id=\"judul\">judul</h1>\n");
        assert_eq!(
            ok("- a\n- b\n\n- c\n- d"),
            "<ul>\n<li>a</li>\n<li><p>b</p></li>\n<li><p>c</p></li>\n<li>d</li>\n</ul>\n"
        );
    }

    /// K-M5-63 (a): inline links and images of markdown2 2.5.5 (expected values from the oracle image, `md_to_html`).
    #[test]
    fn inline_links_and_images() {
        for (t, want) in [
            (
                "[a](u \"t\" x)",
                "<p><a href=\"u &quot;t&quot; x\">a</a></p>\n",
            ),
            ("[a]( b )", "<p><a href=\"b \">a</a></p>\n"),
            (
                "[a](u \"t&x\")",
                "<p><a href=\"u\" title=\"t&amp;x\">a</a></p>\n",
            ),
            ("[x](a\\_b)", "<p><a href=\"a_b\">x</a></p>\n"),
            ("[a [b](c)][x]", "<p>[a [b](c)][x]</p>\n"),
            ("[[a](b)](c)", "<p><a href=\"c\">[a](b)</a></p>\n"),
            (
                "![![a](b)](c)",
                "<p><img src=\"c\" alt=\"![a](b)\" class=\"screenshot\" /></p>\n",
            ),
            (
                "**[a](b)**",
                "<p><strong><a href=\"b\">a</a></strong></p>\n",
            ),
            (
                "[a](b 'c\"d')",
                "<p><a href=\"b\" title=\"c&quot;d\">a</a></p>\n",
            ),
        ] {
            assert_eq!(md_to_html(t).unwrap(), want, "{t:?}");
        }
        // The stored content of scenario `read/timeline/docinfo_comments` through `frappe.utils.markdown` (docinfo).
        for (stored, want) in [
            (
                "Lihat [dokumen *penting*](http://a.b/c?d=1&amp;e=2 \"Judul &amp; catatan\") dan [rujukan][x] \
                 serta [x](/app/kt-simple).",
                "<p>Lihat <a href=\"http://a.b/c?d=1&amp;e=2\" title=\"Judul &amp; catatan\" \
                 rel=\"noopener noreferrer\">dokumen <em>penting</em></a> dan [rujukan][x] serta <a \
                 href=\"/app/kt-simple\" rel=\"noopener noreferrer\">x</a>.</p>\n",
            ),
            (
                "![tangkapan layar](/files/g.png \"Gambar\")\n\n[![logo](/files/l.png)](http://a.b)",
                "<p><img src=\"/files/g.png\" alt=\"tangkapan layar\" title=\"Gambar\" class=\"screenshot\"></p>\n\n\
                 <p><a href=\"http://a.b\" rel=\"noopener noreferrer\"><img src=\"/files/l.png\" alt=\"logo\" \
                 class=\"screenshot\"></a></p>\n",
            ),
        ] {
            assert_eq!(markdown(Some(stored)).unwrap(), want, "{stored:?}");
        }
    }

    /// The cost of one conversion is limited (DEV-82): many valid links stay linear, and one that re-reads more of its
    /// text than `MARKDOWN_WORK` is rejected before it is worked through to the end.
    #[test]
    fn cost_is_limited() {
        let started = std::time::Instant::now();
        let html = md_to_html(&"[a](b) ![c](d) `e` ".repeat(50_000)).unwrap();
        assert_eq!(html.matches("<a href=\"b\">a</a>").count(), 50_000);
        assert_eq!(html.matches("<code>e</code>").count(), 50_000);
        let window = |n: usize| md_to_html(&"[".repeat(n));
        let title = |n: usize| md_to_html(&format!("[a](b{})", " \"x".repeat(n)));
        let nested =
            |n: usize| md_to_html(&format!("{}abcdefg{}", "*a ".repeat(n), " a*".repeat(n)));
        assert!(window(3_000).is_ok() && title(1_500).is_ok() && nested(50).is_ok());
        let refused = too_complex::<()>().unwrap_err();
        for html in [window(10_000), title(20_000), nested(5_000)] {
            assert_eq!(html.unwrap_err().to_string(), refused.to_string());
        }
        let took = started.elapsed();
        assert!(took < std::time::Duration::from_secs(20), "{took:?}");
    }

    /// The result equals one conversion with the full allowance, whether it finished directly or was started over
    /// because it was heavy or long.
    #[test]
    fn repeated_conversion_is_identical() {
        let nested = |n: usize| format!("{}abcdefg{}", "*a ".repeat(n), " a*".repeat(n));
        let work = |text: &str| {
            let mut whole = Converter::new(MARKDOWN_WORK);
            let html = whole.convert(text).unwrap();
            (html, MARKDOWN_WORK - whole.left.get())
        };
        for (text, heavy) in [
            ("*a* _b_ [c](d) `e`".to_owned(), false),
            (nested(5), false),
            ("[".repeat(3_000), true),
            (format!("[a](b{})", " \"x".repeat(1_500)), true),
            ("kata ".repeat(PLAIN_MARKDOWN_BYTES / 4), false),
        ] {
            let (html, work) = work(&text);
            assert_eq!(work > PLAIN_MARKDOWN_WORK, heavy, "{work}");
            assert_eq!(md_to_html(&text).unwrap(), html);
        }
    }

    #[test]
    fn outside_subset() {
        for t in [
            "<p>x</p>",
            "> kutip",
            "![a\\*b](x)",
            "![a`c`b](x)",
            "[a](`x`)",
            "[1]: http://x.y",
            "a | b\n--- | ---",
            "a\n-",
            "- a\nlanjut",
            "- a\n\n  lanjut",
            "- a\n\n    kode",
            "    kode\n- a",
            "    kode\n---",
            "- a\n---",
            "- a\n\n- # b",
            "##",
            "# café",
            "# a \\#",
            "``a``",
            "`a",
            "\\`a`",
            "===",
            "1.  \nteks",
        ] {
            assert!(
                matches!(md_to_html(t), Err(MarkdownError::Unsupported(_))),
                "{t:?}"
            );
        }
    }

    #[test]
    fn is_html_and_marker() {
        assert!(is_html("<p>x</p>"));
        assert!(is_html("a <!-- markdown --> b"));
        assert!(!is_html("a <> b"));
        assert!(!is_html("a < b"));
        assert_eq!(markdown(Some("<p>x</p>")).unwrap(), "<p>x</p>");
        assert_eq!(markdown(None).unwrap(), "<p></p>\n");
    }

    #[test]
    fn slug() {
        assert_eq!(slugify_ascii("judul: dengan tanda!"), "judul-dengan-tanda");
        assert_eq!(slugify_ascii("*miring* judul"), "miring-judul");
        assert_eq!(slugify_ascii("  a -- b  "), "a-b");
    }
}
