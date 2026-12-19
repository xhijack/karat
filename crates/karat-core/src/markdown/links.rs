//! Tautan dan gambar inline markdown2 2.5.5 (`Markdown._do_links` -> `LinkProcessor.run`, G4-fix-j K-M5-63 a,
//! S-DESK-09): `[teks](url "judul")` dan `![alt](src "judul")`, kurung siku berpasangan di teks tautan, gambar di
//! dalam tautan (`anchor_allowed_pos`), dan `[teks][id]` tanpa definisi (teks biasa; definisi tautan tetap D-4 di
//! `check_syntax`). Dijalankan sesudah code span dan escape backslash, sebelum `_encode_amps_and_angles` dan emphasis,
//! seperti `_run_span_gamut`. Indeks dihitung per karakter seperti indeks `str` Python.
//!
//! Upstream yang ditiru apa adanya:
//!
//! - `parse_inline_anchor_or_image`: `_find_non_whitespace` (`\s*`), `_find_balanced` `(`/`)`, lalu
//!   `_inline_link_title.search(text, idx, end_idx)` (`([ \t]+(['"])(?P<title>.*?)\2)?\)$`, `re.S`); URL = teks sebelum
//!   kecocokan itu, termasuk spasi di ujungnya (`[a](b )` -> `href="b "`);
//! - `_protect_url` -> `_html_escape_url` (`"`, `<`, `>` saja; `&` tetap) lalu di-hash, jadi `&`/`*`/`_` di URL tidak
//!   disentuh tahap sesudahnya;
//! - judul `_xml_escape_attr`: hasil `_AMPERSAND_RE.sub` dibuang (bug upstream), jadi `&` di judul baru di-escape
//!   `_encode_amps_and_angles`;
//! - alt gambar `_hash_span(_xml_escape_attr(link_text))`, `class="screenshot"` (extra `html-classes`), akhiran ` />`.
//!
//! Di luar subset (D-4 S-DESK-09): alt yang memuat escape backslash atau code span (upstream menulis hash
//! `md5-...` ber-garam acak `SECRET_SALT` ke `alt`, tidak deterministik antarproses), dan URL yang memuat code span
//! (`<code>` membuat jalur `has_anglebrackets`).

use super::{Converter, ESCAPABLE, MarkdownError, escape_key, unsupported};
use crate::pystr::is_py_space;

/// `MAX_LINK_TEXT_SENTINEL` (markdown2 issue 24).
const MAX_LINK_TEXT_SENTINEL: usize = 3000;

/// Placeholder `_protect_url` (URL) ke-`n`; diawali dan diakhiri karakter kata seperti `md5-<hex>`.
pub(super) fn url_key(n: usize) -> String {
    format!("u\u{e004}{n}\u{e005}u")
}

/// Placeholder `_hash_span` (alt gambar) ke-`n`.
pub(super) fn span_key(n: usize) -> String {
    format!("s\u{e006}{n}\u{e007}s")
}

/// Karakter placeholder Karat (code span, escape, URL, alt); masukan yang memuatnya sudah ditolak `check_chars`.
fn has_key(s: &[char]) -> bool {
    s.iter().any(|c| ('\u{e000}'..='\u{e007}').contains(c))
}

/// Placeholder selain escape backslash (`[x](a\_b)` -> `href="a_b"` dipulihkan `_unescape_special_chars`).
fn has_non_escape_key(s: &[char]) -> bool {
    s.iter()
        .any(|c| ('\u{e000}'..='\u{e007}').contains(c) && !matches!(c, '\u{e002}' | '\u{e003}'))
}

/// `_xml_escape_attr(attr)` (bawaan `skip_single_quote=True`): `"`, `<`, `>`; `&` tidak (hasil `_AMPERSAND_RE`
/// ditimpa).
fn xml_escape_attr(s: &str) -> String {
    s.replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// `_html_escape_url(url, safe_mode=None)`.
fn html_escape_url(s: &str) -> String {
    xml_escape_attr(s)
}

/// `url.replace('*', ...).replace('_', ...)` dengan placeholder `_escape_table`.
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

/// `_inline_link_title.search(text, pos, endpos)`: posisi awal kecocokan dan judul (`None` bila grup judul tidak ikut).
fn link_title(t: &[char], pos: usize, end: usize) -> Option<(usize, Option<String>)> {
    // `$` tanpa MULTILINE pada `endpos`: di `endpos` atau sebelum `\n` terakhir.
    let dollar = |k: usize| k == end || (k + 1 == end && t[k] == '\n');
    for s in pos..=end {
        if s < end && matches!(t[s], ' ' | '\t') {
            let mut q = s;
            while q < end && matches!(t[q], ' ' | '\t') {
                q += 1;
            }
            if q < end && matches!(t[q], '\'' | '"') {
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

/// `parse_inline_anchor_or_image(text, link_text, p)` dengan `t[p] == '('`: (URL, judul, indeks akhir).
#[allow(clippy::type_complexity)]
fn parse_inline(
    t: &[char],
    p: usize,
) -> Result<Option<(Vec<char>, Option<String>, usize)>, MarkdownError> {
    let mut idx = p + 1;
    while idx < t.len() && is_py_space(t[idx]) {
        idx += 1;
    }
    if idx == t.len() {
        return Ok(None);
    }
    if t[idx] == '<' {
        // Hanya `<code>` hasil code span yang bisa ada di sini (`<` mentah ditolak `check_chars`).
        return unsupported("URL tautan dengan code span");
    }
    let end = find_balanced(t, idx, '(', ')');
    let Some((start, title)) = link_title(t, idx, end) else {
        return Ok(None);
    };
    Ok(Some((t[idx..start].to_vec(), title, end)))
}

impl Converter {
    /// `_protect_url(url)`: URL kosong tidak di-hash.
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

    /// `LinkProcessor.run(text)` untuk tautan dan gambar inline (extra `link-shortrefs` dan `footnotes` tidak
    /// aktif di `md_to_html`, `safe_mode` None, `smarty-pants` tidak aktif; tanpa definisi tautan `self.urls` kosong).
    pub(super) fn links(&mut self, text: &str) -> Result<String, MarkdownError> {
        if !text.contains(['(', '[']) {
            return Ok(text.to_owned());
        }
        let mut t: Vec<char> = text.chars().collect();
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
            let Some(close) = close else {
                curr_pos = start + 1;
                continue;
            };
            let link_text: Vec<char> = t[start + 1..close].to_vec();
            let p = close + 1;
            if t.get(p) != Some(&'(') {
                // Rujukan `[teks][id]` atau `[teks]`: tanpa definisi tautan `url` None, markup dibiarkan.
                curr_pos = if tail_of_reference(&t, p) {
                    p
                } else {
                    start + 1
                };
                continue;
            }
            let Some((url, title, url_end)) = parse_inline(&t, p)? else {
                curr_pos = start + 1;
                continue;
            };
            if has_non_escape_key(&url) {
                return unsupported("URL tautan dengan code span atau placeholder");
            }
            let url = hide_emphasis(&url.iter().collect::<String>());
            let title_str = match title.filter(|s| !s.is_empty()) {
                Some(s) => format!(" title=\"{}\"", hide_emphasis(&xml_escape_attr(&s))),
                None => String::new(),
            };
            let link_text_s: String = link_text.iter().collect();
            let (result, skip) = if start > 0 && t[start - 1] == '!' {
                if has_key(&link_text) {
                    return unsupported("alt gambar dengan escape atau code span");
                }
                start -= 1;
                let src = self.protect_url(&url);
                let alt = self.hash_span(xml_escape_attr(&link_text_s));
                let result =
                    format!("<img src=\"{src}\" alt=\"{alt}\"{title_str} class=\"screenshot\" />");
                let n = result.chars().count();
                (result, n)
            } else if start >= anchor_allowed_pos {
                let href = self.protect_url(&url);
                let head = format!("<a href=\"{href}\"{title_str}>");
                let n = head.chars().count();
                (format!("{head}{link_text_s}</a>"), n)
            } else {
                curr_pos = start + 1;
                continue;
            };
            curr_pos = start + skip;
            let result: Vec<char> = result.chars().collect();
            anchor_allowed_pos = start + result.len();
            t.splice(start..url_end, result);
        }
        Ok(t.into_iter().collect())
    }
}
