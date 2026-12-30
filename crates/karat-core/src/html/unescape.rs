//! `html.unescape` of Python 3.14 (`Lib/html/__init__.py:unescape`, `_replace_charref`), used by
//! `utils/html_utils.py:unescape_html` (e.g. `fetch_from` with a Text Editor source: `unescape_html(strip_html(v))`).
//!
//! Pattern `_charref = &(#[0-9]+;?|#[xX][0-9a-fA-F]+;?|[^\t\n\f <&#;]{1,32};?)`:
//!
//! - numeric: `_invalid_charrefs` (C1 Windows-1252, `\0` → U+FFFD, `\r`), a surrogate or > U+10FFFF → U+FFFD,
//!   `_invalid_codepoints` → dropped, otherwise `chr(num)`;
//! - named: an exact match in `html.entities.html5`, or the longest prefix (at least two characters) that is in the
//!   table plus the rest of the name, or `&` + the name as is.
//!
//! The entity table (`entities.tsv`) is generated from the oracle interpreter (`tests/gen_html_oracle.py emit`).

use std::collections::HashMap;
use std::sync::LazyLock;

/// `html.entities.html5`: name (with or without `;`) → text. Lines `name<TAB>HEX HEX ...`.
static ENTITIES: LazyLock<HashMap<&'static str, String>> = LazyLock::new(|| {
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

/// Number of entities loaded (tested against `len(html.entities.html5)` = 2231).
pub fn entity_count() -> usize {
    ENTITIES.len()
}

/// `html._invalid_charrefs`.
fn invalid_charref(num: u32) -> Option<char> {
    Some(match num {
        0x00 => '\u{fffd}',
        0x0d => '\r',
        0x80 => '\u{20ac}',
        0x81 => '\u{81}',
        0x82 => '\u{201a}',
        0x83 => '\u{0192}',
        0x84 => '\u{201e}',
        0x85 => '\u{2026}',
        0x86 => '\u{2020}',
        0x87 => '\u{2021}',
        0x88 => '\u{02c6}',
        0x89 => '\u{2030}',
        0x8a => '\u{0160}',
        0x8b => '\u{2039}',
        0x8c => '\u{0152}',
        0x8d => '\u{8d}',
        0x8e => '\u{017d}',
        0x8f => '\u{8f}',
        0x90 => '\u{90}',
        0x91 => '\u{2018}',
        0x92 => '\u{2019}',
        0x93 => '\u{201c}',
        0x94 => '\u{201d}',
        0x95 => '\u{2022}',
        0x96 => '\u{2013}',
        0x97 => '\u{2014}',
        0x98 => '\u{02dc}',
        0x99 => '\u{2122}',
        0x9a => '\u{0161}',
        0x9b => '\u{203a}',
        0x9c => '\u{0153}',
        0x9d => '\u{9d}',
        0x9e => '\u{017e}',
        0x9f => '\u{0178}',
        _ => return None,
    })
}

/// The list `html._invalid_charrefs` (for the test against the oracle).
pub fn invalid_charrefs() -> Vec<(u32, char)> {
    (0..=0x9f)
        .filter_map(|n| invalid_charref(n).map(|c| (n, c)))
        .collect()
}

/// `html._invalid_codepoints`: C0 controls (except tab, LF, FF, CR), DEL and C1, `U+FDD0..U+FDEF`, `U+0B`, and the last
/// two code points of every plane (`U+xFFFE`, `U+xFFFF`).
pub fn is_invalid_codepoint(cp: u32) -> bool {
    matches!(cp, 0x1..=0x8 | 0xb | 0xe..=0x1f | 0x7f..=0x9f | 0xfdd0..=0xfdef)
        || (cp & 0xfffe == 0xfffe && cp <= 0x10ffff)
}

/// One `charref` (the text after `&`, including `;` if present).
fn replace_charref(s: &str, out: &mut String) {
    if let Some(num) = s.strip_prefix('#') {
        let (digits, radix) = match num.strip_prefix(['x', 'X']) {
            Some(hex) => (hex, 16),
            None => (num, 10),
        };
        let digits = digits.trim_end_matches(';');
        // Unlimited `int()`: a number that does not fit in u32 is certainly > U+10FFFF.
        let n = u32::from_str_radix(digits, radix).unwrap_or(u32::MAX);
        if let Some(c) = invalid_charref(n) {
            out.push(c);
        } else if (0xd800..=0xdfff).contains(&n) || n > 0x10ffff {
            out.push('\u{fffd}');
        } else if is_invalid_codepoint(n) {
        } else if let Some(c) = char::from_u32(n) {
            out.push(c);
        }
        return;
    }
    if let Some(text) = ENTITIES.get(s) {
        out.push_str(text);
        return;
    }
    // Longest prefix: `for x in range(len(s)-1, 1, -1)`, length in characters.
    let bounds: Vec<usize> = s.char_indices().map(|(i, _)| i).collect();
    for &end in bounds.iter().skip(2).rev() {
        if let Some(text) = ENTITIES.get(&s[..end]) {
            out.push_str(text);
            out.push_str(&s[end..]);
            return;
        }
    }
    out.push('&');
    out.push_str(s);
}

/// Length (bytes) of the `charref` that matches `_charref`, starting from the text after `&`, or `None`.
fn match_charref(rest: &str) -> Option<usize> {
    let b = rest.as_bytes();
    if b.first() == Some(&b'#') {
        let (start, is_digit): (usize, fn(&u8) -> bool) = match b.get(1) {
            Some(b'x' | b'X') if b.get(2).is_some_and(u8::is_ascii_hexdigit) => {
                (2, u8::is_ascii_hexdigit)
            }
            _ => (1, u8::is_ascii_digit),
        };
        let n = b[start..].iter().take_while(|c| is_digit(c)).count();
        if n == 0 {
            return None;
        }
        let end = start + n;
        return Some(if b.get(end) == Some(&b';') {
            end + 1
        } else {
            end
        });
    }
    // `[^\t\n\f <&#;]{1,32};?` (characters, not bytes).
    let mut end = 0;
    for (count, (i, c)) in rest.char_indices().enumerate() {
        if count == 32 || matches!(c, '\t' | '\n' | '\x0c' | ' ' | '<' | '&' | '#' | ';') {
            break;
        }
        end = i + c.len_utf8();
    }
    if end == 0 {
        return None;
    }
    Some(if b.get(end) == Some(&b';') {
        end + 1
    } else {
        end
    })
}

/// `html.unescape(s)`.
pub fn unescape_html(s: &str) -> String {
    if !s.contains('&') {
        return s.to_owned();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(pos) = rest.find('&') {
        out.push_str(&rest[..pos]);
        let after = &rest[pos + 1..];
        match match_charref(after) {
            Some(n) => {
                replace_charref(&after[..n], &mut out);
                rest = &after[n..];
            }
            None => {
                out.push('&');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn example() {
        for (s, want) in [
            ("a &amp; b", "a & b"),
            ("&amp", "&"),
            ("&ampx", "&x"),
            ("&notit;", "\u{ac}it;"),
            ("&notin;", "\u{2209}"),
            ("&#65;&#x41;&#X41", "AAA"),
            ("&#0;", "\u{fffd}"),
            ("&#128;", "\u{20ac}"),
            ("&#xD800;", "\u{fffd}"),
            ("&#x110000;", "\u{fffd}"),
            ("&#99999999999999999999;", "\u{fffd}"),
            ("&#1;", ""),
            ("&#xFFFE;", ""),
            ("&#x;", "&#x;"),
            ("&#xg;", "&#xg;"),
            ("& amp;", "& amp;"),
            ("&unknown;", "&unknown;"),
        ] {
            assert_eq!(unescape_html(s), want, "{s:?}");
        }
    }
}
