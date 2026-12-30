//! Inline links and images of markdown2 2.5.5 (`Markdown._do_links` -> `LinkProcessor.run`, G4-fix-j K-M5-63 a,
//! S-DESK-09): `[text](url "title")` and `![alt](src "title")`, balanced square brackets in link text, images inside
//! links (`anchor_allowed_pos`), and `[text][id]` without a definition (plain text; link definitions are still D-4 in
//! `check_syntax`). Runs after code spans and backslash escapes, before `_encode_amps_and_angles` and emphasis, like
//! `_run_span_gamut`. Indexes count characters, like indexes of a Python `str`.
//!
//! Upstream behaviour that is replicated as is:
//!
//! - `parse_inline_anchor_or_image`: `_find_non_whitespace` (`\s*`), `_find_balanced` `(`/`)`, then
//!   `_inline_link_title.search(text, idx, end_idx)` (`([ \t]+(['"])(?P<title>.*?)\2)?\)$`, `re.S`); URL = the text
//!   before that match, including spaces at its end (`[a](b )` -> `href="b "`);
//! - `_protect_url` -> `_html_escape_url` (only `"`, `<`, `>`; `&` stays) and then hashed, so later stages do not touch
//!   `&`/`*`/`_` in a URL;
//! - the title goes through `_xml_escape_attr`: the result of `_AMPERSAND_RE.sub` is discarded (upstream bug), so only
//!   `_encode_amps_and_angles` escapes the `&` in a title;
//! - image alt `_hash_span(_xml_escape_attr(link_text))`, `class="screenshot"` (extra `html-classes`), ending ` />`.
//!
//! Outside the subset (D-4 S-DESK-09): an alt that contains a backslash escape or code span (upstream writes the hash
//! `md5-...`, with the random salt `SECRET_SALT`, into `alt`, which is not deterministic between processes), and a URL
//! that contains a code span (`<code>` triggers the `has_anglebrackets` path).

use super::emphasis::spend;
use super::{Converter, ESCAPABLE, MarkdownError, escape_key, too_complex, unsupported};
use crate::pystr::is_py_space;
use std::cell::Cell;

/// `MAX_LINK_TEXT_SENTINEL` (markdown2 issue 24).
const MAX_LINK_TEXT_SENTINEL: usize = 3000;

/// Placeholder of `_protect_url` (URL) number `n`; starts and ends with a word character, like `md5-<hex>`.
pub(super) fn url_key(n: usize) -> String {
    format!("u\u{e004}{n}\u{e005}u")
}

/// Placeholder of `_hash_span` (image alt) number `n`.
pub(super) fn span_key(n: usize) -> String {
    format!("s\u{e006}{n}\u{e007}s")
}

/// Karat's placeholder characters (code span, escape, URL, alt); `check_chars` has already rejected input that contains
/// them.
fn has_key(s: &[char]) -> bool {
    s.iter().any(|c| ('\u{e000}'..='\u{e007}').contains(c))
}

/// Placeholders other than a backslash escape (`[x](a\_b)` -> `href="a_b"` is restored by `_unescape_special_chars`).
fn has_non_escape_key(s: &[char]) -> bool {
    s.iter()
        .any(|c| ('\u{e000}'..='\u{e007}').contains(c) && !matches!(c, '\u{e002}' | '\u{e003}'))
}

/// `_xml_escape_attr(attr)` (default `skip_single_quote=True`): `"`, `<`, `>`; not `&` (the result of `_AMPERSAND_RE`
/// is overwritten).
fn xml_escape_attr(s: &str) -> String {
    s.replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// `_html_escape_url(url, safe_mode=None)`.
fn html_escape_url(s: &str) -> String {
    xml_escape_attr(s)
}

/// `url.replace('*', ...).replace('_', ...)` with the placeholders of `_escape_table`.
fn hide_emphasis(s: &str) -> String {
    let key = |c: char| ESCAPABLE.find(c).map(escape_key).unwrap_or_default();
    s.replace('*', &key('*')).replace('_', &key('_'))
}

/// `_find_balanced(text, start, open_c, close_c)`.
fn find_balanced(t: &[char], start: usize, open: char, close: char) -> usize {
    let (mut i, mut count) = (start, 1usize);
    while count > 0 && i < t.len() {
        if t[i] == open {
            count += 1;
        } else if t[i] == close {
            count -= 1;
        }
        i += 1;
    }
    i
}

/// `_inline_link_title.search(text, pos, endpos)`: start position of the match and the title (`None` if the title group
/// does not take part). The result is not valid if the allowance `left` has run out.
fn link_title(
    t: &[char],
    pos: usize,
    end: usize,
    left: &Cell<usize>,
) -> Option<(usize, Option<String>)> {
    // `$` without MULTILINE at `endpos`: at `endpos` or before the last `\n`.
    let dollar = |k: usize| k == end || (k + 1 == end && t[k] == '\n');
    for s in pos..=end {
        if s < end && matches!(t[s], ' ' | '\t') {
            let mut q = s;
            while q < end && matches!(t[q], ' ' | '\t') {
                q += 1;
            }
            let quoted = q < end && matches!(t[q], '\'' | '"');
            if quoted && !spend(left, end - s) {
                return None;
            }
            if quoted {
                let quote = t[q];
                for e in q + 1..end {
                    if t[e] == quote && e + 1 < end && t[e + 1] == ')' && dollar(e + 2) {
                        return Some((s, Some(t[q + 1..e].iter().collect())));
                    }
                }
            }
        }
        if s < end && t[s] == ')' && dollar(s + 1) {
            return Some((s, None));
        }
    }
    None
}

/// `_tail_of_reference_link_re.match(text, p)`: `[ ]?(?:\n[ ]*)?\[[^\[\]]*?\]`.
fn tail_of_reference(t: &[char], p: usize) -> bool {
    let mut i = p;
    if t.get(i) == Some(&' ') {
        i += 1;
    }
    if t.get(i) == Some(&'\n') {
        i += 1;
        while t.get(i) == Some(&' ') {
            i += 1;
        }
    }
    if t.get(i) != Some(&'[') {
        return false;
    }
    for c in &t[i + 1..] {
        match c {
            ']' => return true,
            '[' => return false,
            _ => {}
        }
    }
    false
}

/// `parse_inline_anchor_or_image(text, link_text, p)` with `t[p] == '('`: (URL, title, end index).
#[allow(clippy::type_complexity)]
fn parse_inline(
    t: &[char],
    p: usize,
    left: &Cell<usize>,
) -> Result<Option<(Vec<char>, Option<String>, usize)>, MarkdownError> {
    let mut idx = p + 1;
    while idx < t.len() && is_py_space(t[idx]) {
        idx += 1;
    }
    if idx == t.len() {
        return Ok(None);
    }
    if t[idx] == '<' {
        // Only a `<code>` made from a code span can be here (`check_chars` rejects a raw `<`).
        return unsupported("link URL with a code span");
    }
    let end = find_balanced(t, idx, '(', ')');
    spend(left, end - p);
    let found = link_title(t, idx, end, left);
    if left.get() == 0 {
        return too_complex();
    }
    let Some((start, title)) = found else {
        return Ok(None);
    };
    Ok(Some((t[idx..start].to_vec(), title, end)))
}

impl Converter {
    /// `_protect_url(url)`: an empty URL is not hashed.
    fn protect_url(&mut self, url: &str) -> String {
        if url.is_empty() {
            return String::new();
        }
        self.urls.push(html_escape_url(url));
        url_key(self.urls.len() - 1)
    }

    /// `_hash_span(text)`.
    fn hash_span(&mut self, text: String) -> String {
        self.spans.push(text);
        span_key(self.spans.len() - 1)
    }

    /// `LinkProcessor.run(text)` for inline links and images (the extras `link-shortrefs` and `footnotes` are not
    /// active in `md_to_html`, `safe_mode` is None, `smarty-pants` is not active; without link definitions `self.urls`
    /// is empty).
    pub(super) fn links(&mut self, text: &str) -> Result<String, MarkdownError> {
        if !text.contains(['(', '[']) {
            return Ok(text.to_owned());
        }
        let mut t: Vec<char> = text.chars().collect();
        // Upstream replaces the markup inside the text and then continues from there. Here the part that is not read
        // again moves to `out`; the rest of the result (link text and `</a>`, always shorter than the original markup)
        // is written right-aligned in the place of that markup, so every link only touches its own characters.
        let mut out: Vec<char> = Vec::with_capacity(t.len() + 16);
        let mut flushed = 0usize;
        let (mut anchor_allowed_pos, mut curr_pos) = (0usize, 0usize);
        while let Some(off) = t
            .get(curr_pos..)
            .and_then(|s| s.iter().position(|&c| c == '['))
        {
            let mut start = curr_pos + off;
            let mut depth = 0i32;
            let mut close = None;
            for (p, &ch) in t
                .iter()
                .enumerate()
                .take((start + MAX_LINK_TEXT_SENTINEL).min(t.len()))
                .skip(start + 1)
            {
                if ch == ']' {
                    depth -= 1;
                    if depth < 0 {
                        close = Some(p);
                        break;
                    }
                } else if ch == '[' {
                    depth += 1;
                }
            }
            let window = close.unwrap_or(t.len().min(start + MAX_LINK_TEXT_SENTINEL)) - start;
            if !spend(&self.left, window) {
                return too_complex();
            }
            let Some(close) = close else {
                curr_pos = start + 1;
                continue;
            };
            let link_text: Vec<char> = t[start + 1..close].to_vec();
            let p = close + 1;
            if t.get(p) != Some(&'(') {
                // Reference `[text][id]` or `[text]`: without a link definition `url` is None and the markup is left
                // alone.
                curr_pos = if tail_of_reference(&t, p) {
                    p
                } else {
                    start + 1
                };
                continue;
            }
            let Some((url, title, url_end)) = parse_inline(&t, p, &self.left)? else {
                curr_pos = start + 1;
                continue;
            };
            if has_non_escape_key(&url) {
                return unsupported("link URL with a code span or placeholder");
            }
            let url = hide_emphasis(&url.iter().collect::<String>());
            let title_str = match title.filter(|s| !s.is_empty()) {
                Some(s) => format!(" title=\"{}\"", hide_emphasis(&xml_escape_attr(&s))),
                None => String::new(),
            };
            let link_text_s: String = link_text.iter().collect();
            // `out` always ends with resulting markup, never with `!`.
            let tail = if start > flushed && t[start - 1] == '!' {
                if has_key(&link_text) {
                    return unsupported("image alt with an escape or code span");
                }
                start -= 1;
                let src = self.protect_url(&url);
                let alt = self.hash_span(xml_escape_attr(&link_text_s));
                out.extend(&t[flushed..start]);
                out.extend(
                    format!("<img src=\"{src}\" alt=\"{alt}\"{title_str} class=\"screenshot\" />")
                        .chars(),
                );
                Vec::new()
            } else if start >= anchor_allowed_pos {
                let href = self.protect_url(&url);
                out.extend(&t[flushed..start]);
                out.extend(format!("<a href=\"{href}\"{title_str}>").chars());
                let mut tail = link_text;
                tail.extend("</a>".chars());
                tail
            } else {
                curr_pos = start + 1;
                continue;
            };
            flushed = url_end - tail.len();
            t[flushed..url_end].copy_from_slice(&tail);
            curr_pos = flushed;
            anchor_allowed_pos = url_end;
        }
        out.extend(&t[flushed..]);
        Ok(out.into_iter().collect())
    }
}
