//! `dateutil/parser/_parser.py:_timelex` (python-dateutil 2.9.0.post0): splits date text into tokens.
//!
//! A token ends where the kind of character changes: letters (`str.isalpha`), digits (`str.isdigit`), whitespace
//! (`str.isspace`, normalised to `" "`), or one other character. Dots and commas inside a number/word are first kept
//! and then split again (`_split_decimal`). NUL characters are skipped, as `instream.read(1)` does upstream.

use crate::pystr::{is_py_space, py_isalpha, py_isdigit};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Word,
    Num,
    WordDot,
    NumDot,
}

/// `_timelex.split(s)`.
pub(crate) fn split(s: &str) -> Vec<String> {
    let chars: Vec<char> = s.chars().filter(|&c| c != '\0').collect();
    let mut pos = 0;
    let mut charstack: Option<char> = None;
    let mut tokenstack: std::collections::VecDeque<String> = std::collections::VecDeque::new();
    let mut eof = false;
    let mut out = Vec::new();
    loop {
        if let Some(t) = tokenstack.pop_front() {
            out.push(t);
            continue;
        }
        let mut seenletters = false;
        let mut token: Option<String> = None;
        let mut state: Option<State> = None;
        while !eof {
            let nextchar = match charstack.take() {
                Some(c) => c,
                None => match chars.get(pos) {
                    Some(&c) => {
                        pos += 1;
                        c
                    }
                    None => {
                        eof = true;
                        break;
                    }
                },
            };
            let Some(st) = state else {
                // First character of the token.
                if py_isalpha(nextchar) {
                    token = Some(nextchar.to_string());
                    state = Some(State::Word);
                    continue;
                } else if py_isdigit(nextchar) {
                    token = Some(nextchar.to_string());
                    state = Some(State::Num);
                    continue;
                } else if is_py_space(nextchar) {
                    token = Some(" ".to_owned());
                    break;
                }
                token = Some(nextchar.to_string());
                break;
            };
            let tok = token.get_or_insert_with(String::new);
            match st {
                State::Word => {
                    seenletters = true;
                    if py_isalpha(nextchar) {
                        tok.push(nextchar);
                    } else if nextchar == '.' {
                        tok.push(nextchar);
                        state = Some(State::WordDot);
                    } else {
                        charstack = Some(nextchar);
                        break;
                    }
                }
                State::Num => {
                    if py_isdigit(nextchar) {
                        tok.push(nextchar);
                    } else if nextchar == '.' || (nextchar == ',' && tok.chars().count() >= 2) {
                        tok.push(nextchar);
                        state = Some(State::NumDot);
                    } else {
                        charstack = Some(nextchar);
                        break;
                    }
                }
                State::WordDot => {
                    seenletters = true;
                    if nextchar == '.' || py_isalpha(nextchar) {
                        tok.push(nextchar);
                    } else if py_isdigit(nextchar) && tok.ends_with('.') {
                        tok.push(nextchar);
                        state = Some(State::NumDot);
                    } else {
                        charstack = Some(nextchar);
                        break;
                    }
                }
                State::NumDot => {
                    if nextchar == '.' || py_isdigit(nextchar) {
                        tok.push(nextchar);
                    } else if py_isalpha(nextchar) && tok.ends_with('.') {
                        tok.push(nextchar);
                        state = Some(State::WordDot);
                    } else {
                        charstack = Some(nextchar);
                        break;
                    }
                }
            }
        }
        let Some(mut tok) = token else {
            break;
        };
        if matches!(state, Some(State::WordDot | State::NumDot))
            && (seenletters || tok.matches('.').count() > 1 || tok.ends_with(['.', ',']))
        {
            // `_split_decimal.split(token)` with the capture group `([.,])`.
            let mut parts: Vec<String> = Vec::new();
            let mut cur = String::new();
            for c in tok.chars() {
                if c == '.' || c == ',' {
                    parts.push(std::mem::take(&mut cur));
                    parts.push(c.to_string());
                } else {
                    cur.push(c);
                }
            }
            parts.push(cur);
            let mut it = parts.into_iter();
            tok = it.next().unwrap_or_default();
            for p in it {
                if !p.is_empty() {
                    tokenstack.push_back(p);
                }
            }
        }
        if state == Some(State::NumDot) && !tok.contains('.') {
            tok = tok.replace(',', ".");
        }
        out.push(tok);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::split;

    #[test]
    fn tokens_like_upstream() {
        // Examples from the `_timelex.get_token` docstring and re-split cases.
        assert_eq!(split("Sep.20.2009"), ["Sep", ".", "20", ".", "2009"]);
        assert_eq!(split("4:30:21.447"), ["4", ":", "30", ":", "21.447"]);
        assert_eq!(split("12,5"), ["12.5"]);
        assert_eq!(split("1,5"), ["1", ",", "5"]);
        assert_eq!(split("12,"), ["12", ","]);
        assert_eq!(split("a.b.c"), ["a", ".", "b", ".", "c"]);
        assert_eq!(
            split("2026-12-07T10:00"),
            ["2026", "-", "12", "-", "07", "T", "10", ":", "00"]
        );
        assert_eq!(split("Dec\t7"), ["Dec", " ", "7"]);
        assert_eq!(split("2026\u{0}-1"), ["2026", "-", "1"]);
        assert_eq!(split(""), Vec::<String>::new());
        assert_eq!(split("1.2.3"), ["1", ".", "2", ".", "3"]);
        assert_eq!(split("a.m."), ["a", ".", "m", "."]);
    }
}
