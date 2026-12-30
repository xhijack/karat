//! Port of `markdown2.GFMItalicAndBoldProcessor.run` (markdown2 2.5.5, `markdown2.py` 2576-2983): emphasis and strong
//! `*`/`_` with GFM-style left/right delimiter run rules, called by `Markdown._do_italics_and_bold` for every
//! span piece (paragraph, heading, list item).
//!
//! A delimiter run is represented by byte offsets in the text being processed; the identity of upstream's `re.Match`
//! objects (keys of the dict `unused_opens`, the comparison `has_middle[0] != open`) is replaced with equality of the
//! position `(start, end)`, which is unique within one round of `finditer`.

use crate::pystr::{is_py_space, py_word_char};
use std::cell::Cell;
use std::collections::HashMap;

/// Lower what is left of the work allowance ([`crate::limits::MARKDOWN_WORK`]) by the `n` bytes read; false if it is
/// used up.
pub(super) fn spend(left: &Cell<usize>, n: usize) -> bool {
    left.set(left.get().saturating_sub(n));
    left.get() > 0
}

/// `Markdown._span_tags` (`markdown2.py` 889-892) in the order of the regex alternation (`</?(a|abbr|...)`: the first
/// alternative that matches wins, without a word boundary).
const SPAN_TAGS: &[&str] = &[
    "a", "abbr", "acronym", "b", "bdo", "big", "br", "button", "cite", "code", "dfn", "em", "i",
    "img", "input", "kbd", "label", "map", "object", "output", "q", "samp", "script", "select",
    "small", "span", "strong", "sub", "sup", "textarea", "time", "tt", "var",
];

/// One delimiter run `(\*+|_+)`.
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

/// The next run with its left/right property (`_next_run`: a run that is neither is skipped).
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

/// `_delimiter_left_or_right(run, syntax)` (2907-2936) on `run = text[start-1:end+1]`, reduced to character
/// predicates (`\s` = `str.isspace`, `\w` = `str.isalnum() or "_"`):
///
/// - left: `.*SYN\S` and (`.*SYN[\s\w]` or `(^|[\s\W])SYN([^\s\w]|$)`) = there is a character after it, not a space,
///   and (a word character, or no character before it, or the character before it is not a word character);
/// - right: `\SSYN.*` and (`[\s\w]SYN.*` or `[^\s\w]SYN(\s|[^\s\w]|$)`) = there is a character before it, not a space,
///   and (a word character, or no character after it, or the character after it is not a word character).
///
/// The characters before and after a run are never the character of the run itself (runs are maximal).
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

/// Tag names from `re.findall(rf'</?({_span_tags})', text)`.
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

/// `Markdown._tag_is_closed(tag_name, text)` (1129-1137): the number of `<tag(?:.*?)>` equals the number of `</tag>`,
/// and the first `<tag` comes before the first `</tag`.
fn tag_is_closed(tag: &str, text: &str) -> bool {
    let open_pat = format!("<{tag}");
    let mut opens = 0;
    for line in text.split('\n') {
        // `.*?` does not cross a newline.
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
fn body_crosses_span_borders(text: &str, open: Run, close: Run, left: &Cell<usize>) -> bool {
    if open.end > close.start {
        return false;
    }
    let body = &text[open.end..close.start];
    if !spend(left, body.len()) || body.chars().take(7).count() < 7 {
        return false;
    }
    span_tags_in(body)
        .into_iter()
        .any(|tag| spend(left, 4 * body.len()) && !tag_is_closed(tag, body))
}

/// Python's string comparison of two runs of the same character = comparison of their lengths.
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
    left: &Cell<usize>,
) -> Option<(Run, Option<Run>)> {
    let open_offset = unused_opens.get(&open).copied().unwrap_or(0);
    let open_len = syntax_of(text, open, open_offset).len();
    let syntax_len = close.len();
    if open_len < syntax_len && !opens.is_empty() {
        let last = *opens.last()?;
        if body_crosses_span_borders(text, last, open, left) {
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
        if !spend(left, unused_closes.len()) {
            return None;
        }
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

/// `process_span(open, close, middle, open_syntax, close_syntax)` (2714-2786): the token and the number of characters
/// of the closing run that are used.
fn process_span(
    text: &str,
    open: Run,
    close: Run,
    middle: Option<Run>,
    open_syntax: &str,
    close_syntax: &str,
) -> (Vec<String>, usize) {
    // `open_syntax or open.group(1)`: an empty string falls back to the full run.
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

/// Index of the emphasis type (`opens = {'*': [], '_': []}`).
fn em_index(c: u8) -> usize {
    usize::from(c == b'_')
}

/// `GFMItalicAndBoldProcessor.test(text)` and then `run(text)`. Upstream repeats over the whole text until it no longer
/// changes and scans the content of every pair of runs from the start; None if the allowance `left` runs out before it
/// is done.
pub(super) fn italics_and_bold(text: &str, left: &Cell<usize>) -> Option<String> {
    if text.matches('*').count() <= 1 && text.matches('_').count() <= 1 {
        return Some(text.to_owned());
    }
    let mut text = text.to_owned();
    let mut nesting = true;
    let mut orig: Option<String> = None;
    while nesting && orig.as_deref() != Some(text.as_str()) {
        if !spend(left, text.len()) {
            return None;
        }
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
        while let Some((delim, opens_here, right)) = next {
            next = next_run(&text, &runs, &mut pos);
            let et = em_index(text.as_bytes()[delim.start]);
            let syntax = &text[delim.start..delim.end];
            if !right || opens[et].is_empty() {
                if opens_here {
                    opens[et].push(delim);
                }
                continue;
            }
            while let Some(&last) = opens[et].last() {
                if body_crosses_span_borders(&text, last, delim, left) {
                    opens[et].pop();
                } else {
                    break;
                }
            }
            let Some(mut open) = opens[et].pop() else {
                if opens_here {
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
                    left,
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
                            if opens_here {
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
            // With a middle run, `used` can go past the closing run. Upstream counts it in characters.
            let past = used.saturating_sub(syntax.len());
            index = delim.end - syntax.len().saturating_sub(used)
                + text[delim.end..]
                    .chars()
                    .take(past)
                    .map(char::len_utf8)
                    .sum::<usize>();
        }
        if left.get() == 0 {
            return None;
        }
        if index < text.len() {
            tokens.push(text[index..].to_owned());
        }
        text = tokens.concat();
    }
    Some(text)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn italics_and_bold(text: &str) -> String {
        super::italics_and_bold(text, &Cell::new(100_000)).unwrap()
    }

    /// What is counted: the content of every pair of runs, once more for every tag in it, and the whole text in every
    /// round.
    #[test]
    fn cost_is_counted() {
        let pair = |body: &str| {
            let text = format!("*{body}*");
            let close = Run {
                start: text.len() - 1,
                end: text.len(),
            };
            let left = Cell::new(10_000);
            body_crosses_span_borders(&text, Run { start: 0, end: 1 }, close, &left);
            10_000 - left.get()
        };
        assert_eq!(pair("abcdefghij"), 10);
        assert!(pair("<b>abc</b>") >= 10 + 4 * 10);
        let run = |start, end| Run { start, end };
        let (closes, left) = ([run(5, 6); 7], Cell::new(10));
        let (mut opens, mut unused) = (Vec::new(), HashMap::new());
        has_middle(
            "***a b c*",
            run(0, 3),
            run(8, 9),
            &mut opens,
            &mut unused,
            &closes,
            &left,
        );
        assert_eq!(left.get(), 3);
        let whole = |tail: usize| {
            let left = Cell::new(10_000_000);
            let text = format!("*a **b *c d* e** f* {}", "x".repeat(tail));
            super::italics_and_bold(&text, &left).unwrap();
            10_000_000 - left.get()
        };
        assert!(whole(100_000) >= whole(0) + 200_000);
    }

    /// An allowance that runs out stops the process instead of giving a half-finished result.
    #[test]
    fn budget_exhausted() {
        let text = "*a b c d e f _g_ h*".repeat(20);
        let left = Cell::new(1_000_000);
        assert!(super::italics_and_bold(&text, &left).is_some());
        let used = 1_000_000 - left.get();
        assert!(super::italics_and_bold(&text, &Cell::new(used + 1)).is_some());
        assert_eq!(super::italics_and_bold(&text, &Cell::new(used)), None);
        for text in [
            "*a <b>bcdefgh* i*",
            "**a *b c d e f** g*",
            "_a <i>b c d e</i> f_",
        ] {
            let whole = italics_and_bold(text);
            for budget in 0..1000 {
                let html = super::italics_and_bold(text, &Cell::new(budget));
                assert!(html.is_none_or(|h| h == whole), "{text} {budget}");
            }
        }
        assert_eq!(
            super::italics_and_bold("a *b", &Cell::new(0)).as_deref(),
            Some("a *b")
        );
    }

    #[test]
    fn basic_cases() {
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

    /// Result of markdown2 2.5.5 (`md_to_html` in the oracle image, without `<p>`): the character after the closing run
    /// is used up too.
    #[test]
    fn middle_run_skips_closer() {
        for (text, html) in [
            ("ü___ü*___a____✓", "ü<em><strong>ü*<em>a</em></strong></em>"),
            (
                "___.__ü,a____✓ab. ",
                "<em><strong>.<strong>ü,a</strong></strong></em>ab. ",
            ),
            (
                ",a*****é._ü***ü******é___",
                ",a<em><strong><strong>é._ü<em>ü</em></strong></strong></em>__",
            ),
        ] {
            assert_eq!(italics_and_bold(text), html);
        }
    }

    #[test]
    fn left_and_right() {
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
    fn closed_tags() {
        assert!(tag_is_closed("em", "a<em>b</em>c"));
        assert!(!tag_is_closed("em", "a</em>b<em>c"));
        assert!(!tag_is_closed("em", "a<em>b"));
        assert_eq!(span_tags_in("<code>x</code><br />"), ["code", "b"]);
    }
}
