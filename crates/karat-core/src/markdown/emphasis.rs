//! Port `markdown2.GFMItalicAndBoldProcessor.run` (markdown2 2.5.5, `markdown2.py` 2576-2983): emphasis dan strong
//! `*`/`_` dengan aturan delimiter run kiri/kanan ala GFM, dipanggil `Markdown._do_italics_and_bold` untuk setiap
//! potongan span (paragraf, judul, butir daftar).
//!
//! Run delimiter diwakili offset byte di teks yang sedang diproses; identitas objek `re.Match` upstream (kunci dict
//! `unused_opens`, perbandingan `has_middle[0] != open`) diganti kesamaan posisi `(start, end)`, yang unik di satu
//! putaran `finditer`.

use crate::pystr::{is_py_space, py_word_char};
use std::collections::HashMap;

/// `Markdown._span_tags` (`markdown2.py` 889-892) dalam urutan alternasi regex (`</?(a|abbr|...)`: alternatif
/// pertama yang cocok menang, tanpa batas kata).
const SPAN_TAGS: &[&str] = &[
    "a", "abbr", "acronym", "b", "bdo", "big", "br", "button", "cite", "code", "dfn", "em", "i",
    "img", "input", "kbd", "label", "map", "object", "output", "q", "samp", "script", "select",
    "small", "span", "strong", "sub", "sup", "textarea", "time", "tt", "var",
];

/// Satu delimiter run `(\*+|_+)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct Run {
    start: usize,
    end: usize,
}

impl Run {
    fn len(self) -> usize {
        self.end - self.start
    }
}

/// Run berikutnya beserta sifat kiri/kanan (`_next_run`: run yang bukan keduanya dilewati).
type NextRun = Option<(Run, bool, bool)>;

/// `re.finditer(r'(\*+|_+)', text)`.
fn find_runs(text: &str) -> Vec<Run> {
    let b = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c == b'*' || c == b'_' {
            let start = i;
            while i < b.len() && b[i] == c {
                i += 1;
            }
            out.push(Run { start, end: i });
        } else {
            i += 1;
        }
    }
    out
}

fn prev_char(text: &str, at: usize) -> Option<char> {
    text[..at].chars().next_back()
}

fn next_char(text: &str, at: usize) -> Option<char> {
    text[at..].chars().next()
}

/// `_delimiter_left_or_right(run, syntax)` (2907-2936) atas `run = text[start-1:end+1]`, diturunkan ke predikat
/// karakter (`\s` = `str.isspace`, `\w` = `str.isalnum() or "_"`):
///
/// - kiri: `.*SYN\S` dan (`.*SYN[\s\w]` atau `(^|[\s\W])SYN([^\s\w]|$)`) = ada karakter sesudahnya, bukan spasi, dan
///   (karakter kata, atau tidak ada karakter sebelum, atau karakter sebelum bukan karakter kata);
/// - kanan: `\SSYN.*` dan (`[\s\w]SYN.*` atau `[^\s\w]SYN(\s|[^\s\w]|$)`) = ada karakter sebelumnya, bukan spasi, dan
///   (karakter kata, atau tidak ada karakter sesudah, atau karakter sesudah bukan karakter kata).
///
/// Karakter sebelum dan sesudah run tidak pernah sama dengan karakter run (run maksimal).
fn flanking(text: &str, run: Run) -> (bool, bool) {
    let prev = prev_char(text, run.start);
    let next = next_char(text, run.end);
    let left = next.is_some_and(|n| {
        !is_py_space(n) && (py_word_char(n) || prev.is_none_or(|p| !py_word_char(p)))
    });
    let right = prev.is_some_and(|p| {
        !is_py_space(p) && (py_word_char(p) || next.is_none_or(|n| !py_word_char(n)))
    });
    (left, right)
}

/// `_next_run(delim_runs_iter)` (2964-2979).
fn next_run(text: &str, runs: &[Run], pos: &mut usize) -> NextRun {
    while let Some(&r) = runs.get(*pos) {
        *pos += 1;
        let (l, r2) = flanking(text, r);
        if l || r2 {
            return Some((r, l, r2));
        }
    }
    None
}

/// Nama tag `re.findall(rf'</?({_span_tags})', text)`.
fn span_tags_in(text: &str) -> Vec<&'static str> {
    let mut out: Vec<&'static str> = Vec::new();
    let mut i = 0;
    while let Some(off) = text[i..].find('<') {
        let at = i + off + 1;
        let rest = text[at..].strip_prefix('/').unwrap_or(&text[at..]);
        if let Some(tag) = SPAN_TAGS.iter().find(|t| rest.starts_with(**t))
            && !out.contains(tag)
        {
            out.push(tag);
        }
        i = at;
    }
    out
}

/// `Markdown._tag_is_closed(tag_name, text)` (1129-1137): jumlah `<tag(?:.*?)>` sama dengan jumlah `</tag>`, dan
/// `<tag` pertama sebelum `</tag` pertama.
fn tag_is_closed(tag: &str, text: &str) -> bool {
    let open_pat = format!("<{tag}");
    let mut opens = 0;
    for line in text.split('\n') {
        // `.*?` tidak melewati baris baru.
        let mut j = 0;
        while let Some(off) = line[j..].find(&open_pat) {
            let after = j + off + open_pat.len();
            match line[after..].find('>') {
                Some(gt) => {
                    opens += 1;
                    j = after + gt + 1;
                }
                None => break,
            }
        }
    }
    let close_pat = format!("</{tag}>");
    if opens != text.matches(&close_pat).count() {
        return false;
    }
    let close_index = text.find(&format!("</{tag}"));
    let open_index = text.find(&open_pat);
    matches!((open_index, close_index), (Some(o), Some(c)) if o < c)
}

/// `body_crosses_span_borders(open, close)` (2938-2962).
fn body_crosses_span_borders(text: &str, open: Run, close: Run) -> bool {
    if open.end > close.start {
        return false;
    }
    let body = &text[open.end..close.start];
    if body.chars().count() < 7 {
        return false;
    }
    span_tags_in(body)
        .into_iter()
        .any(|tag| !tag_is_closed(tag, body))
}

/// Perbandingan string Python dua run berkarakter sama = perbandingan panjang.
fn syntax_of(text: &str, run: Run, offset: usize) -> &str {
    let from = (run.start + offset).min(run.end);
    &text[from..run.end]
}

/// `has_middle(open, close, opens, unused_opens, unused_closes)` (2788-2835); `None` = `False`.
fn has_middle(
    text: &str,
    open: Run,
    close: Run,
    opens: &mut Vec<Run>,
    unused_opens: &mut HashMap<Run, usize>,
    unused_closes: &[Run],
) -> Option<(Run, Option<Run>)> {
    let open_offset = unused_opens.get(&open).copied().unwrap_or(0);
    let open_len = syntax_of(text, open, open_offset).len();
    let syntax_len = close.len();
    if open_len < syntax_len && !opens.is_empty() {
        let last = *opens.last()?;
        if body_crosses_span_borders(text, last, open) {
            return None;
        }
        let mut middle = Some(open);
        let new_open = opens.pop()?;
        let off = unused_opens.remove(&new_open).unwrap_or(0);
        if syntax_of(text, new_open, off).len() == syntax_len {
            middle = None;
        }
        Some((new_open, middle))
    } else if open_len > syntax_len && !unused_closes.is_empty() {
        let middle = unused_closes
            .iter()
            .copied()
            .find(|i| open.end < i.start && i.start < close.start);
        Some((open, middle))
    } else {
        None
    }
}

/// `should_process_imbalanced_delimiter_runs(open, close, unused_opens, next_delim_run)` (2837-2893).
fn should_process_imbalanced(
    text: &str,
    open: Run,
    close: Run,
    unused_opens: &HashMap<Run, usize>,
    next: NextRun,
) -> bool {
    let Some((next_run, next_left, next_right)) = next else {
        return true;
    };
    let open_offset = unused_opens.get(&open).copied().unwrap_or(0);
    let open_len = syntax_of(text, open, open_offset).len();
    let syntax_len = close.len();
    if open_len < syntax_len && syntax_len >= 3 {
        return true;
    }
    let em_type = text.as_bytes()[close.start];
    if text.as_bytes()[next_run.start] != em_type {
        return true;
    }
    let (left, right) = flanking(text, close);
    let next_len = next_run.len();
    if open_len < syntax_len
        && (left && (!next_right || next_len < open_len + syntax_len))
        && !next_left
    {
        return true;
    }
    open_len > syntax_len && (right && !next_left) && !next_right
}

/// `process_span(open, close, middle, open_syntax, close_syntax)` (2714-2786): token dan jumlah karakter run penutup
/// yang terpakai.
fn process_span(
    text: &str,
    open: Run,
    close: Run,
    middle: Option<Run>,
    open_syntax: &str,
    close_syntax: &str,
) -> (Vec<String>, usize) {
    // `open_syntax or open.group(1)`: string kosong jatuh ke run penuh.
    let open_syntax = if open_syntax.is_empty() {
        &text[open.start..open.end]
    } else {
        open_syntax
    };
    let close_syntax = if close_syntax.is_empty() {
        &text[close.start..close.end]
    } else {
        close_syntax
    };
    let (ol, cl) = (open_syntax.len(), close_syntax.len());
    let middle_len = middle.map_or(0, Run::len);
    let outer = ol.min(cl);
    let inner = if middle.is_some() {
        ol.max(cl).min(middle_len)
    } else {
        0
    };
    // `open_syntax[:-(outer + inner)]` (outer >= 1).
    let keep = ol.saturating_sub(outer + inner);
    let mut tokens = vec![
        open_syntax[..keep].to_owned(),
        "<em>".repeat(outer % 2),
        "<strong>".repeat(outer / 2),
    ];
    match middle {
        Some(m) => {
            let inner_tag = if middle_len == 2 { "strong" } else { "em" };
            if ol > cl {
                tokens.push(format!("<{inner_tag}>"));
            }
            tokens.push(text[open.end..m.start.max(open.end)].to_owned());
            if ol > cl {
                tokens.push(format!("</{inner_tag}>"));
            } else {
                tokens.push(format!("<{inner_tag}>"));
            }
            tokens.push(text[m.end.min(close.start)..close.start].to_owned());
            if ol < cl {
                tokens.push(format!("</{inner_tag}>"));
            }
        }
        None => tokens.push(text[open.end.min(close.start)..close.start].to_owned()),
    }
    tokens.push(format!(
        "{}{}",
        "</strong>".repeat(outer / 2),
        "</em>".repeat(outer % 2)
    ));
    let mut used = outer;
    if middle.is_some() && ol < cl {
        used += inner;
    }
    (tokens, used)
}

/// Indeks tipe emphasis (`opens = {'*': [], '_': []}`).
fn em_index(c: u8) -> usize {
    usize::from(c == b'_')
}

/// `GFMItalicAndBoldProcessor.test(text)` lalu `run(text)`.
pub fn italics_and_bold(text: &str) -> String {
    if text.matches('*').count() <= 1 && text.matches('_').count() <= 1 {
        return text.to_owned();
    }
    let mut text = text.to_owned();
    let mut nesting = true;
    let mut orig: Option<String> = None;
    while nesting && orig.as_deref() != Some(text.as_str()) {
        orig = Some(text.clone());
        nesting = false;
        let mut opens: [Vec<Run>; 2] = [Vec::new(), Vec::new()];
        let mut unused_opens: [HashMap<Run, usize>; 2] = [HashMap::new(), HashMap::new()];
        let mut unused_closes: [Vec<Run>; 2] = [Vec::new(), Vec::new()];
        let mut tokens: Vec<String> = Vec::new();
        let mut index = 0usize;
        let runs = find_runs(&text);
        let mut pos = 0usize;
        let mut next = next_run(&text, &runs, &mut pos);
        while let Some((delim, left, right)) = next {
            next = next_run(&text, &runs, &mut pos);
            let et = em_index(text.as_bytes()[delim.start]);
            let syntax = &text[delim.start..delim.end];
            if !right || opens[et].is_empty() {
                if left {
                    opens[et].push(delim);
                }
                continue;
            }
            while let Some(&last) = opens[et].last() {
                if body_crosses_span_borders(&text, last, delim) {
                    opens[et].pop();
                } else {
                    break;
                }
            }
            let Some(mut open) = opens[et].pop() else {
                if left {
                    opens[et].push(delim);
                }
                continue;
            };
            if open.start < index {
                nesting = true;
                continue;
            }
            let mut open_offset = unused_opens[et].remove(&open).unwrap_or(0);
            let mut open_syntax = syntax_of(&text, open, open_offset);
            let mut middle = None;
            if open_syntax != syntax {
                match has_middle(
                    &text,
                    open,
                    delim,
                    &mut opens[et],
                    &mut unused_opens[et],
                    &unused_closes[et],
                ) {
                    Some((new_open, mid)) => {
                        middle = mid;
                        if new_open != open {
                            open = new_open;
                            open_offset = unused_opens[et].remove(&open).unwrap_or(0);
                            open_syntax = syntax_of(&text, open, open_offset);
                        }
                    }
                    None => {
                        if !should_process_imbalanced(&text, open, delim, &unused_opens[et], next) {
                            unused_opens[et].insert(open, open_offset);
                            opens[et].push(open);
                            if left {
                                unused_opens[et].insert(delim, 0);
                                opens[et].push(delim);
                            } else {
                                unused_closes[et].push(delim);
                            }
                            continue;
                        }
                    }
                }
            }
            let lead_end = (open.start + open_offset).min(text.len());
            tokens.push(text[index.min(lead_end)..lead_end].to_owned());
            let (span, used) = process_span(&text, open, delim, middle, open_syntax, syntax);
            let open_syntax_len = open_syntax.len();
            tokens.extend(span);
            if used < syntax.len() {
                unused_opens[et].insert(delim, used);
                opens[et].push(delim);
            } else if used < open_syntax_len
                && let Some(&prev_open) = opens[et].last()
                && prev_open.len() >= open_syntax_len - used
            {
                nesting = true;
            }
            index = delim.start + used;
        }
        if index < text.len() {
            tokens.push(text[index..].to_owned());
        }
        text = tokens.concat();
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kasus_dasar() {
        assert_eq!(italics_and_bold("*a*"), "<em>a</em>");
        assert_eq!(italics_and_bold("**a**"), "<strong>a</strong>");
        assert_eq!(
            italics_and_bold("_a_ dan __b__"),
            "<em>a</em> dan <strong>b</strong>"
        );
        assert_eq!(
            italics_and_bold("x_y_z dan snake_case"),
            "x<em>y</em>z dan snake_case"
        );
        assert_eq!(italics_and_bold("a * b * c"), "a * b * c");
        assert_eq!(
            italics_and_bold("**strong***em*"),
            "<strong>strong</strong><em>em</em>"
        );
        assert_eq!(
            italics_and_bold("*(**foo**)*"),
            "<em>(<strong>foo</strong>)</em>"
        );
        assert_eq!(italics_and_bold("tanpa"), "tanpa");
    }

    #[test]
    fn kiri_kanan() {
        let t = "a*b";
        let r = find_runs(t)[0];
        assert_eq!(flanking(t, r), (true, true));
        let t = "a *b";
        assert_eq!(flanking(t, find_runs(t)[0]), (true, false));
        let t = "a* b";
        assert_eq!(flanking(t, find_runs(t)[0]), (false, true));
        let t = "a * b";
        assert_eq!(flanking(t, find_runs(t)[0]), (false, false));
        let t = "(*a";
        assert_eq!(flanking(t, find_runs(t)[0]), (true, false));
    }

    #[test]
    fn tag_tertutup() {
        assert!(tag_is_closed("em", "a<em>b</em>c"));
        assert!(!tag_is_closed("em", "a</em>b<em>c"));
        assert!(!tag_is_closed("em", "a<em>b"));
        assert_eq!(span_tags_in("<code>x</code><br />"), ["code", "b"]);
    }
}
