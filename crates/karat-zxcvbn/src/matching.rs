//! Port of `zxcvbn/matching.py` (zxcvbn-python 4.5.0): `omnimatch` and its eight matchers.
//!
//! The result order follows upstream exactly (matcher order, dictionary order, the stable `sorted(key=(i, j))`),
//! because the tie-breaking of the dynamic programming in `scoring.py` depends on it. `re` patterns with backreferences
//! (`repeat_match`: `(.+)\1+`, `(.+?)\1+`, `^(.+?)\1+$`) are written by hand with the semantics of CPython's
//! `re.search`: `.` does not match `\n`, greedy tries the longest group first, lazy the shortest.

use crate::ZxcvbnError;
use crate::data::{DICT_NAMES, Data, GRAPH_NAMES, USER_INPUTS};
use crate::pystr::to_string;
use crate::pyval::Num;
use crate::scoring::{REFERENCE_YEAR, most_guessable_match_sequence};
use std::collections::{HashMap, HashSet};

/// `matching.py:DATE_MAX_YEAR`, `DATE_MIN_YEAR`.
pub const DATE_MAX_YEAR: i64 = 2050;
pub const DATE_MIN_YEAR: i64 = 1000;
const MAX_DELTA: i64 = 5;

/// `matching.py:L33T_TABLE` (dict order).
const L33T_TABLE: &[(char, &[char])] = &[
    ('a', &['4', '@']),
    ('b', &['8']),
    ('c', &['(', '{', '[', '<']),
    ('e', &['3']),
    ('g', &['6', '9']),
    ('i', &['1', '!', '|']),
    ('l', &['1', '|', '7']),
    ('o', &['0']),
    ('s', &['$', '5']),
    ('t', &['+', '7']),
    ('x', &['%']),
    ('z', &['2']),
];

/// `matching.py:SHIFTED_RX`.
const SHIFTED: &str = "~!@#$%^&*()_+QWERTYUIOP{}|ASDFGHJKL:\"ZXCVBNM<>?";

/// One match (a Python dict in `sequence`). Optional fields are filled by `scoring.py:estimate_guesses`.
#[derive(Clone, Debug, PartialEq)]
pub struct Match {
    pub i: usize,
    pub j: usize,
    pub token: String,
    pub kind: Kind,
    /// `match['guesses']` (int, float, or Decimal; `max(guesses, min_guesses)`).
    pub guesses: Option<Num>,
    pub guesses_log10: Option<f64>,
}

impl Match {
    pub(crate) fn token_len(&self) -> usize {
        self.token.chars().count()
    }

    /// Pattern name (`match['pattern']`).
    pub fn pattern(&self) -> &'static str {
        match self.kind {
            Kind::Dictionary(_) => "dictionary",
            Kind::Spatial { .. } => "spatial",
            Kind::Repeat { .. } => "repeat",
            Kind::Sequence { .. } => "sequence",
            Kind::Regex { .. } => "regex",
            Kind::Date { .. } => "date",
            Kind::Bruteforce => "bruteforce",
        }
    }
}

/// Pattern-specific contents.
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Dictionary(Dictionary),
    Spatial {
        graph: &'static str,
        turns: i64,
        shifted_count: i64,
    },
    Repeat {
        base_token: String,
        /// `base_analysis['guesses']` (Decimal).
        base_guesses: Num,
        base_matches: Vec<Match>,
        /// `len(match.group(0)) / len(base_token)` (float).
        repeat_count: f64,
    },
    Sequence {
        sequence_name: &'static str,
        sequence_space: i64,
        ascending: bool,
    },
    Regex {
        regex_name: &'static str,
        /// `json_handler` serialises `re.Match` as `.string`: the searched text (password/base token).
        regex_match: String,
    },
    Date {
        separator: String,
        year: i64,
        month: i64,
        day: i64,
    },
    Bruteforce,
}

/// Dictionary match (`dictionary_match`, `reverse_dictionary_match`, `l33t_match`).
#[derive(Clone, Debug, PartialEq)]
pub struct Dictionary {
    pub matched_word: String,
    pub rank: i64,
    pub dictionary_name: &'static str,
    pub reversed: bool,
    pub l33t: bool,
    /// `sub` (l33t character -> letter, dict order) and `sub_display`, only for l33t matches.
    pub sub: Option<Vec<(char, char)>>,
    pub sub_display: Option<String>,
    /// Filled by `dictionary_guesses`.
    pub base_guesses: Option<i64>,
    pub uppercase_variations: Option<Num>,
    pub l33t_variations: Option<Num>,
}

/// Context of one `zxcvbn()` call: global data and `RANKED_DICTIONARIES['user_inputs']`.
pub(crate) struct Cx<'a> {
    pub(crate) data: &'a Data,
    /// Sorted static dictionary words ([`crate::data::sorted_words`]).
    words: &'a [&'a str],
    pub(crate) user: HashMap<String, i64>,
    user_max_len: usize,
}

impl<'a> Cx<'a> {
    /// `build_ranked_dict(sanitized_inputs)`: a duplicate word uses the last index. Words longer than
    /// [`crate::MAX_LENGTH`] cannot match any slice of the password (`lower()` never
    /// shortens text), so they are not stored; the rank of the other words is still their index.
    pub(crate) fn new(data: &'a Data, words: &'a [&'a str], user_inputs: &[String]) -> Self {
        let mut user = HashMap::new();
        let mut user_max_len = 0;
        for (idx, w) in user_inputs.iter().enumerate() {
            let w: Vec<char> = w.chars().take(crate::MAX_LENGTH + 1).collect();
            let w = data.lower(&w);
            if w.len() <= crate::MAX_LENGTH {
                user_max_len = user_max_len.max(w.len());
                user.insert(to_string(&w), idx as i64 + 1);
            }
        }
        Cx {
            data,
            words,
            user,
            user_max_len,
        }
    }
}

fn stable_sort(m: &mut [Match]) {
    m.sort_by_key(|x| (x.i, x.j));
}

/// `omnimatch(password)`.
pub(crate) fn omnimatch(pw: &[char], cx: &Cx) -> Result<Vec<Match>, ZxcvbnError> {
    let mut matches = dictionary_match(pw, cx);
    matches.extend(reverse_dictionary_match(pw, cx));
    matches.extend(l33t_match(pw, cx));
    matches.extend(spatial_match(pw, cx.data));
    matches.extend(repeat_match(pw, cx)?);
    matches.extend(sequence_match(pw, cx.data));
    matches.extend(regex_match(pw, cx.data)?);
    matches.extend(date_match(pw, cx.data)?);
    stable_sort(&mut matches);
    Ok(matches)
}

fn dict_match(
    i: usize,
    j: usize,
    token: String,
    word: String,
    rank: i64,
    name: &'static str,
) -> Match {
    Match {
        i,
        j,
        token,
        kind: Kind::Dictionary(Dictionary {
            matched_word: word,
            rank,
            dictionary_name: name,
            reversed: false,
            l33t: false,
            sub: None,
            sub_display: None,
            base_guesses: None,
            uppercase_variations: None,
            l33t_variations: None,
        }),
        guesses: None,
        guesses_log10: None,
    }
}

/// `dictionary_match`: every substring `password.lower()[i:j+1]` (indexes `i, j` by the length of the original
/// password) that is in a dictionary; result order = order of (i, j) and then dictionary order.
pub(crate) fn dictionary_match(pw: &[char], cx: &Cx) -> Vec<Match> {
    let lower = cx.data.lower(pw);
    let max_len = cx.data.max_word_len.max(cx.user_max_len);
    let mut out = Vec::new();
    let n = pw.len();
    for i in 0..n {
        for j in i..n {
            let end = (j + 1).min(lower.len());
            if i >= end {
                break;
            }
            if end - i > max_len {
                break;
            }
            let word = to_string(&lower[i..end]);
            let static_hits = cx.data.freq.get(&word);
            let user_hit = cx.user.get(&word);
            if static_hits.is_none() && user_hit.is_none() {
                continue;
            }
            let token = to_string(&pw[i..=j]);
            for &(d, rank) in static_hits.into_iter().flatten() {
                out.push(dict_match(
                    i,
                    j,
                    token.clone(),
                    word.clone(),
                    i64::from(rank),
                    DICT_NAMES[usize::from(d)],
                ));
            }
            if let Some(&rank) = user_hit {
                out.push(dict_match(
                    i,
                    j,
                    token.clone(),
                    word.clone(),
                    rank,
                    USER_INPUTS,
                ));
            }
        }
    }
    out
}

/// `reverse_dictionary_match`.
fn reverse_dictionary_match(pw: &[char], cx: &Cx) -> Vec<Match> {
    let rev: Vec<char> = pw.iter().rev().copied().collect();
    let n = pw.len();
    let mut out = dictionary_match(&rev, cx);
    for m in &mut out {
        m.token = m.token.chars().rev().collect();
        if let Kind::Dictionary(d) = &mut m.kind {
            d.reversed = true;
        }
        let (i, j) = (n - 1 - m.j, n - 1 - m.i);
        m.i = i;
        m.j = j;
    }
    stable_sort(&mut out);
    out
}

/// `relevant_l33t_subtable`.
fn relevant_l33t_subtable(pw: &[char]) -> Vec<(char, Vec<char>)> {
    let chars: HashSet<char> = pw.iter().copied().collect();
    L33T_TABLE
        .iter()
        .filter_map(|(letter, subs)| {
            let rel: Vec<char> = subs.iter().copied().filter(|s| chars.contains(s)).collect();
            (!rel.is_empty()).then_some((*letter, rel))
        })
        .collect()
}

/// `enumerate_l33t_subs`: list of subs (order of the pairs `l33t_chr -> letter` = dict order of the upstream result).
fn enumerate_l33t_subs(table: &[(char, Vec<char>)]) -> Vec<Vec<(char, char)>> {
    // sub = list [l33t_chr, letter]
    let mut subs: Vec<Vec<(char, char)>> = vec![Vec::new()];
    for (first_key, l33t_chars) in table {
        let mut next: Vec<Vec<(char, char)>> = Vec::new();
        for &l33t_chr in l33t_chars {
            for sub in &subs {
                match sub.iter().position(|(c, _)| *c == l33t_chr) {
                    None => {
                        let mut ext = sub.clone();
                        ext.push((l33t_chr, *first_key));
                        next.push(ext);
                    }
                    Some(dup) => {
                        let mut alt = sub.clone();
                        alt.remove(dup);
                        alt.push((l33t_chr, *first_key));
                        next.push(sub.clone());
                        next.push(alt);
                    }
                }
            }
        }
        // dedup: the label comes from the sorted assoc (letter, l33t_chr).
        let mut seen: HashSet<Vec<(char, char)>> = HashSet::new();
        subs = next
            .into_iter()
            .filter(|sub| {
                let mut assoc: Vec<(char, char)> = sub.iter().map(|&(v, k)| (k, v)).collect();
                assoc.sort();
                seen.insert(assoc)
            })
            .collect();
    }
    // Conversion to a dict: duplicate keys are impossible (the dedup above keeps l33t_chr unique per sub).
    subs.into_iter()
        .map(|sub| {
            let mut d: Vec<(char, char)> = Vec::new();
            for (l, c) in sub {
                match d.iter_mut().find(|(k, _)| *k == l) {
                    Some(e) => e.1 = c,
                    None => d.push((l, c)),
                }
            }
            d
        })
        .collect()
}

/// `l33t_match`: `dictionary_match` on the substituted password, for every sub.
///
/// Many subs produce the same slice of text, and upstream repeats the same match for each of them. Identical repeats
/// never change the result (`scoring.py:update` returns when an entry with the same or a smaller `g` already exists),
/// so here every distinct match is produced once, at the position of its first occurrence. For every start `i`, subs
/// are grouped by the text they produce, and a group that is not a prefix of any dictionary word is abandoned, so the
/// cost follows the prefixes that really exist, not the number of subs times the number of slices.
fn l33t_match(pw: &[char], cx: &Cx) -> Vec<Match> {
    let subs = enumerate_l33t_subs(&relevant_l33t_subtable(pw));
    if subs.iter().any(Vec::is_empty) {
        // Upstream stops at an empty sub, which only exists when the table is empty.
        return Vec::new();
    }
    let lowers: Vec<Vec<char>> = subs
        .iter()
        .map(|sub| {
            let subbed: Vec<char> = pw
                .iter()
                .map(|c| sub.iter().find(|(k, _)| k == c).map_or(*c, |(_, v)| *v))
                .collect();
            cx.data.lower(&subbed)
        })
        .collect();
    let mut user_words: Vec<&str> = cx.user.keys().map(String::as_str).collect();
    user_words.sort_unstable();
    // A match with the number of its first sub: the upstream order is sub, then (i, j), then dictionary, followed by
    // the stable `sorted(key=(i, j))`.
    let mut out: Vec<(usize, Match)> = Vec::new();
    for i in 0..pw.len() {
        let mut groups = vec![Group {
            subs: (0..subs.len()).collect(),
            j: i,
            fixed: Prefix::all(cx.words),
            user: Prefix::all(&user_words),
        }];
        while let Some(group) = groups.pop() {
            for (c, members) in split_by_char(&group.subs, |s| lowers[s].get(group.j).copied()) {
                let fixed = group.fixed.push(c);
                let user = group.user.push(c);
                if fixed.words.is_empty() && user.words.is_empty() {
                    continue;
                }
                let j = group.j;
                if j > i
                    && let Some(word) = fixed.word().or(user.word())
                {
                    l33t_hits(pw, cx, &subs, &members, (i, j), word, &mut out);
                }
                if j + 1 < pw.len() {
                    groups.push(Group {
                        subs: members,
                        j: j + 1,
                        fixed,
                        user,
                    });
                }
            }
        }
    }
    out.sort_by_key(|(sub, m)| (m.i, m.j, *sub));
    out.into_iter().map(|(_, m)| m).collect()
}

/// Subs that produce the same text from the start of the slice up to before `j`, with the remaining dictionary words
/// that start with that text.
struct Group<'a> {
    subs: Vec<usize>,
    j: usize,
    fixed: Prefix<'a>,
    user: Prefix<'a>,
}

/// Range of sorted words that share the same prefix of `len` bytes.
#[derive(Clone, Copy)]
struct Prefix<'a> {
    words: &'a [&'a str],
    len: usize,
}

impl<'a> Prefix<'a> {
    fn all(words: &'a [&'a str]) -> Self {
        Prefix { words, len: 0 }
    }

    /// Narrow to the words whose next character is `c`.
    fn push(self, c: char) -> Self {
        let mut buf = [0u8; 4];
        let next = c.encode_utf8(&mut buf).as_bytes();
        let rest = |w: &&'a str| &w.as_bytes()[self.len..];
        let start = self.words.partition_point(|w| rest(w) < next);
        let tail = &self.words[start..];
        let count = tail.partition_point(|w| rest(w).starts_with(next));
        Prefix {
            words: &tail[..count],
            len: self.len + next.len(),
        }
    }

    /// The word that is exactly equal to the prefix (always first in the range).
    fn word(self) -> Option<&'a str> {
        self.words.first().copied().filter(|w| w.len() == self.len)
    }
}

/// Split the subs by the next character; the order of the subs in each part stays the same.
fn split_by_char(subs: &[usize], next: impl Fn(usize) -> Option<char>) -> Vec<(char, Vec<usize>)> {
    let mut out: Vec<(char, Vec<usize>)> = Vec::new();
    for &s in subs {
        let Some(c) = next(s) else { continue };
        match out.iter_mut().find(|(k, _)| *k == c) {
            Some((_, members)) => members.push(s),
            None => out.push((c, vec![s])),
        }
    }
    out
}

/// Matches for one slice `i..=j` that becomes `word` in every sub of `members`: one per distinct `match_sub`,
/// per dictionary that contains the word.
fn l33t_hits(
    pw: &[char],
    cx: &Cx,
    subs: &[Vec<(char, char)>],
    members: &[usize],
    (i, j): (usize, usize),
    word: &str,
    out: &mut Vec<(usize, Match)>,
) {
    let token_chars = &pw[i..=j];
    if to_string(&cx.data.lower(token_chars)) == word {
        return;
    }
    let mut seen: Vec<Vec<(char, char)>> = Vec::new();
    for &s in members {
        let used = || {
            subs[s]
                .iter()
                .copied()
                .filter(|(c, _)| token_chars.contains(c))
        };
        if seen.iter().any(|m| m.iter().copied().eq(used())) {
            continue;
        }
        let match_sub: Vec<(char, char)> = used().collect();
        seen.push(match_sub.clone());
        let display = match_sub
            .iter()
            .map(|(k, v)| format!("{k} -> {v}"))
            .collect::<Vec<_>>()
            .join(", ");
        let fixed = cx.data.freq.get(word).into_iter().flatten();
        let ranks = fixed
            .map(|&(d, rank)| (i64::from(rank), DICT_NAMES[usize::from(d)]))
            .chain(cx.user.get(word).map(|&rank| (rank, USER_INPUTS)));
        for (rank, name) in ranks {
            let mut m = dict_match(i, j, to_string(token_chars), word.to_owned(), rank, name);
            if let Kind::Dictionary(d) = &mut m.kind {
                d.l33t = true;
                d.sub = Some(match_sub.clone());
                d.sub_display = Some(display.clone());
            }
            out.push((s, m));
        }
    }
}

/// `spatial_match` (four graphs, `GRAPHS` order).
fn spatial_match(pw: &[char], data: &Data) -> Vec<Match> {
    let mut out = Vec::new();
    for (graph, name) in data.graphs.iter().zip(GRAPH_NAMES) {
        out.extend(spatial_match_helper(pw, graph, name));
    }
    stable_sort(&mut out);
    out
}

fn spatial_match_helper(pw: &[char], graph: &crate::data::Graph, name: &'static str) -> Vec<Match> {
    let mut out = Vec::new();
    let n = pw.len();
    let mut i = 0;
    while i + 1 < n {
        let mut j = i + 1;
        let mut last_direction: Option<usize> = None;
        let mut turns = 0i64;
        let mut shifted_count =
            i64::from((name == "qwerty" || name == "dvorak") && SHIFTED.contains(pw[i]));
        loop {
            let prev = pw[j - 1];
            let mut found = false;
            let adjacents = graph.get(&prev);
            if j < n {
                let cur = pw[j];
                for (dir, adj) in adjacents.into_iter().flatten().enumerate() {
                    let Some(adj) = adj else { continue };
                    if let Some(pos) = adj.iter().position(|&c| c == cur) {
                        found = true;
                        if pos == 1 {
                            shifted_count += 1;
                        }
                        if last_direction != Some(dir) {
                            turns += 1;
                            last_direction = Some(dir);
                        }
                        break;
                    }
                }
            }
            if found {
                j += 1;
            } else {
                if j - i > 2 {
                    out.push(Match {
                        i,
                        j: j - 1,
                        token: to_string(&pw[i..j]),
                        kind: Kind::Spatial {
                            graph: name,
                            turns,
                            shifted_count,
                        },
                        guesses: None,
                        guesses_log10: None,
                    });
                }
                i = j;
                break;
            }
        }
    }
    out
}

/// Length of the run without `\n` from `s` on (regex `.`).
fn dot_run(pw: &[char], s: usize) -> usize {
    pw[s..].iter().take_while(|&&c| c != '\n').count()
}

/// Maximum number of repeats of `pw[s..s+l]` from `s` on within the run `run` (at least 2 for a match).
fn reps(pw: &[char], s: usize, l: usize, run: usize) -> usize {
    let mut m = 1;
    while (m + 1) * l <= run && pw[s + m * l..s + (m + 1) * l] == pw[s..s + l] {
        m += 1;
    }
    m
}

/// `re.compile(r'(.+)\1+').search(password, pos)` -> `(start, end, group length)`.
fn greedy_search(pw: &[char], pos: usize) -> Option<(usize, usize, usize)> {
    for s in pos..pw.len() {
        let run = dot_run(pw, s);
        for l in (1..=run / 2).rev() {
            let m = reps(pw, s, l, run);
            if m >= 2 {
                return Some((s, s + m * l, l));
            }
        }
    }
    None
}

/// `re.compile(r'(.+?)\1+').search(password, pos)`.
fn lazy_search(pw: &[char], pos: usize) -> Option<(usize, usize, usize)> {
    for s in pos..pw.len() {
        let run = dot_run(pw, s);
        for l in 1..=run / 2 {
            let m = reps(pw, s, l, run);
            if m >= 2 {
                return Some((s, s + m * l, l));
            }
        }
    }
    None
}

/// `re.compile(r'^(.+?)\1+$').search(s).group(1)` for text that repeats completely.
fn lazy_anchored_base(s: &[char]) -> usize {
    let n = s.len();
    (1..=n / 2)
        .find(|&l| n.is_multiple_of(l) && reps(s, 0, l, n) == n / l)
        .unwrap_or(n)
}

/// `repeat_match`.
fn repeat_match(pw: &[char], cx: &Cx) -> Result<Vec<Match>, ZxcvbnError> {
    let mut out = Vec::new();
    let mut last_index = 0;
    while last_index < pw.len() {
        let Some(greedy) = greedy_search(pw, last_index) else {
            break;
        };
        let lazy = lazy_search(pw, last_index).unwrap_or(greedy);
        let (start, end, base_len) = if greedy.1 - greedy.0 > lazy.1 - lazy.0 {
            (
                greedy.0,
                greedy.1,
                lazy_anchored_base(&pw[greedy.0..greedy.1]),
            )
        } else {
            lazy
        };
        let base: Vec<char> = pw[start..start + base_len].to_vec();
        let (i, j) = (start, end - 1);
        let base_matches = omnimatch(&base, cx)?;
        let analysis = most_guessable_match_sequence(&base, base_matches, false, cx.data)?;
        out.push(Match {
            i,
            j,
            token: to_string(&pw[start..end]),
            kind: Kind::Repeat {
                base_token: to_string(&base),
                base_guesses: analysis.guesses,
                base_matches: analysis.sequence,
                repeat_count: (end - start) as f64 / base_len as f64,
            },
            guesses: None,
            guesses_log10: None,
        });
        last_index = j + 1;
    }
    Ok(out)
}

/// `sequence_match`.
fn sequence_match(pw: &[char], data: &Data) -> Vec<Match> {
    let n = pw.len();
    if n == 1 {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut update = |i: usize, j: usize, delta: Option<i64>| {
        let Some(delta) = delta else { return };
        if (j - i > 1 || delta.abs() == 1) && 0 < delta.abs() && delta.abs() <= MAX_DELTA {
            let token = &pw[i..=j];
            let (name, space) = if crate::pystr::anchored_plus(token, |c| c.is_ascii_lowercase()) {
                ("lower", 26)
            } else if crate::pystr::anchored_plus(token, |c| c.is_ascii_uppercase()) {
                ("upper", 26)
            } else if crate::pystr::anchored_plus(token, |c| data.is_decimal(c)) {
                ("digits", 10)
            } else {
                ("unicode", 26)
            };
            out.push(Match {
                i,
                j,
                token: to_string(token),
                kind: Kind::Sequence {
                    sequence_name: name,
                    sequence_space: space,
                    ascending: delta > 0,
                },
                guesses: None,
                guesses_log10: None,
            });
        }
    };
    let mut i = 0;
    let mut last_delta: Option<i64> = None;
    for k in 1..n {
        let delta = i64::from(u32::from(pw[k])) - i64::from(u32::from(pw[k - 1]));
        if last_delta.is_none() {
            last_delta = Some(delta);
        }
        if Some(delta) == last_delta {
            continue;
        }
        let j = k - 1;
        update(i, j, last_delta);
        i = j;
        last_delta = Some(delta);
    }
    if n > 0 {
        update(i, n - 1, last_delta);
    }
    out
}

/// `regex_match` with `REGEXEN = {'recent_year': r'19\d\d|200\d|201\d'}` (`finditer`, Unicode `\d`).
fn regex_match(pw: &[char], data: &Data) -> Result<Vec<Match>, ZxcvbnError> {
    let mut out = Vec::new();
    let n = pw.len();
    let mut p = 0;
    let d = |c: char| data.is_decimal(c);
    while p + 4 <= n {
        let w = &pw[p..p + 4];
        let hit = (w[0] == '1' && w[1] == '9' && d(w[2]) && d(w[3]))
            || (w[0] == '2' && w[1] == '0' && w[2] == '0' && d(w[3]))
            || (w[0] == '2' && w[1] == '0' && w[2] == '1' && d(w[3]));
        if hit {
            out.push(Match {
                i: p,
                j: p + 3,
                token: to_string(w),
                kind: Kind::Regex {
                    regex_name: "recent_year",
                    regex_match: to_string(pw),
                },
                guesses: None,
                guesses_log10: None,
            });
            p += 4;
        } else {
            p += 1;
        }
    }
    stable_sort(&mut out);
    Ok(out)
}

/// `matching.py:DATE_SPLITS`.
fn date_splits(len: usize) -> &'static [(usize, usize)] {
    match len {
        4 => &[(1, 2), (2, 3)],
        5 => &[(1, 3), (2, 3)],
        6 => &[(1, 2), (2, 4), (4, 5)],
        7 => &[(1, 3), (2, 3), (4, 5), (4, 6)],
        8 => &[(2, 4), (4, 6)],
        _ => &[],
    }
}

/// `re.compile(r'^\d{4,8}$').match(token)`.
fn maybe_date_no_separator(t: &[char], data: &Data) -> bool {
    let ok = |s: &[char]| (4..=8).contains(&s.len()) && s.iter().all(|&c| data.is_decimal(c));
    ok(t) || (t.last() == Some(&'\n') && ok(&t[..t.len() - 1]))
}

/// Groups 1, 2, 3, 4 of the regex for dates with separators.
type DateGroups<'t> = (&'t [char], char, &'t [char], &'t [char]);

/// `re.compile(r'^(\d{1,4})([\s/\\_.-])(\d{1,2})\2(\d{1,4})$').match(token)` -> groups 1, 2, 3, 4.
fn maybe_date_with_separator<'t>(t: &'t [char], data: &Data) -> Option<DateGroups<'t>> {
    let digit_run = |from: usize| {
        t[from..]
            .iter()
            .take_while(|&&c| data.is_decimal(c))
            .count()
    };
    let g1 = digit_run(0);
    if !(1..=4).contains(&g1) {
        return None;
    }
    let sep = *t.get(g1)?;
    if !(data.is_space(sep) || matches!(sep, '/' | '\\' | '_' | '.' | '-')) {
        return None;
    }
    let p3 = g1 + 1;
    let g3 = digit_run(p3);
    if !(1..=2).contains(&g3) {
        return None;
    }
    if t.get(p3 + g3) != Some(&sep) {
        return None;
    }
    let p4 = p3 + g3 + 1;
    let g4 = digit_run(p4);
    if !(1..=4).contains(&g4) {
        return None;
    }
    let rest = &t[p4 + g4..];
    if !(rest.is_empty() || rest == ['\n']) {
        return None;
    }
    Some((&t[..g1], sep, &t[p3..p3 + g3], &t[p4..p4 + g4]))
}

struct Dmy {
    year: i64,
    month: i64,
    day: i64,
}

/// `date_match`. `int()` on a slice of the token may fail exactly as upstream (`"12345\n"`: slice `"\n"`),
/// which becomes [`ZxcvbnError::Python`] `ValueError`.
fn date_match(pw: &[char], data: &Data) -> Result<Vec<Match>, ZxcvbnError> {
    let mut matches: Vec<Match> = Vec::new();
    let n = pw.len();
    let int = |s: &[char]| {
        data.py_int(s).map_err(|repr| ZxcvbnError::Python {
            exc_type: "ValueError",
            message: format!("invalid literal for int() with base 10: {repr}"),
        })
    };
    let date = |i: usize, j: usize, token: &[char], sep: String, dmy: Dmy| Match {
        i,
        j,
        token: to_string(token),
        kind: Kind::Date {
            separator: sep,
            year: dmy.year,
            month: dmy.month,
            day: dmy.day,
        },
        guesses: None,
        guesses_log10: None,
    };
    if n >= 4 {
        for i in 0..n - 3 {
            for j in i + 3..i + 8 {
                if j >= n {
                    break;
                }
                let token = &pw[i..=j];
                if !maybe_date_no_separator(token, data) {
                    continue;
                }
                let mut candidates = Vec::new();
                for &(k, l) in date_splits(token.len()) {
                    let ints = [int(&token[..k])?, int(&token[k..l])?, int(&token[l..])?];
                    if let Some(dmy) = map_ints_to_dmy(ints) {
                        candidates.push(dmy);
                    }
                }
                let mut it = candidates.into_iter();
                let Some(mut best) = it.next() else { continue };
                let metric = |c: &Dmy| (c.year - REFERENCE_YEAR).abs();
                let mut min_distance = metric(&best);
                for c in it {
                    let distance = metric(&c);
                    if distance < min_distance {
                        min_distance = distance;
                        best = c;
                    }
                }
                matches.push(date(i, j, token, String::new(), best));
            }
        }
    }
    if n >= 6 {
        for i in 0..n - 5 {
            for j in i + 5..i + 10 {
                if j >= n {
                    break;
                }
                let token = &pw[i..=j];
                let Some((g1, sep, g3, g4)) = maybe_date_with_separator(token, data) else {
                    continue;
                };
                let Some(dmy) = map_ints_to_dmy([int(g1)?, int(g3)?, int(g4)?]) else {
                    continue;
                };
                matches.push(date(i, j, token, sep.to_string(), dmy));
            }
        }
    }
    // Drop matches that are a sub-match of another match (`filter_fun`; `match == other` only for the same object).
    let keep: Vec<bool> = (0..matches.len())
        .map(|a| {
            !(0..matches.len())
                .any(|b| b != a && matches[b].i <= matches[a].i && matches[b].j >= matches[a].j)
        })
        .collect();
    let mut out: Vec<Match> = matches
        .into_iter()
        .zip(keep)
        .filter_map(|(m, k)| k.then_some(m))
        .collect();
    stable_sort(&mut out);
    Ok(out)
}

/// `map_ints_to_dmy`.
fn map_ints_to_dmy(ints: [i64; 3]) -> Option<Dmy> {
    if ints[1] > 31 || ints[1] <= 0 {
        return None;
    }
    let (mut over_12, mut over_31, mut under_1) = (0, 0, 0);
    for &v in &ints {
        if (99 < v && v < DATE_MIN_YEAR) || v > DATE_MAX_YEAR {
            return None;
        }
        if v > 31 {
            over_31 += 1;
        }
        if v > 12 {
            over_12 += 1;
        }
        if v <= 0 {
            under_1 += 1;
        }
    }
    if over_31 >= 2 || over_12 == 3 || under_1 >= 2 {
        return None;
    }
    let splits = [(ints[2], [ints[0], ints[1]]), (ints[0], [ints[1], ints[2]])];
    for (y, rest) in splits {
        if (DATE_MIN_YEAR..=DATE_MAX_YEAR).contains(&y) {
            return map_ints_to_dm(rest).map(|(day, month)| Dmy {
                year: y,
                month,
                day,
            });
        }
    }
    for (y, rest) in splits {
        if let Some((day, month)) = map_ints_to_dm(rest) {
            return Some(Dmy {
                year: two_to_four_digit_year(y),
                month,
                day,
            });
        }
    }
    None
}

/// `map_ints_to_dm` -> (day, month).
fn map_ints_to_dm(ints: [i64; 2]) -> Option<(i64, i64)> {
    for (d, m) in [(ints[0], ints[1]), (ints[1], ints[0])] {
        if (1..=31).contains(&d) && (1..=12).contains(&m) {
            return Some((d, m));
        }
    }
    None
}

/// `two_to_four_digit_year`.
fn two_to_four_digit_year(year: i64) -> i64 {
    if year > 99 {
        year
    } else if year > 50 {
        year + 1900
    } else {
        year + 2000
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn c(s: &str) -> Vec<char> {
        s.chars().collect()
    }

    /// The upstream `l33t_match` as it is: a full `dictionary_match` per sub, with identical repeats.
    fn l33t_match_upstream(pw: &[char], cx: &Cx) -> Vec<Match> {
        let mut out = Vec::new();
        for sub in enumerate_l33t_subs(&relevant_l33t_subtable(pw)) {
            if sub.is_empty() {
                break;
            }
            let subbed: Vec<char> = pw
                .iter()
                .map(|c| sub.iter().find(|(k, _)| k == c).map_or(*c, |(_, v)| *v))
                .collect();
            for mut m in dictionary_match(&subbed, cx) {
                let token_chars = &pw[m.i..=m.j];
                let Kind::Dictionary(d) = &mut m.kind else {
                    continue;
                };
                if to_string(&cx.data.lower(token_chars)) == d.matched_word {
                    continue;
                }
                let match_sub: Vec<(char, char)> = sub
                    .iter()
                    .copied()
                    .filter(|(s, _)| token_chars.contains(s))
                    .collect();
                d.l33t = true;
                d.sub_display = Some(
                    match_sub
                        .iter()
                        .map(|(k, v)| format!("{k} -> {v}"))
                        .collect::<Vec<_>>()
                        .join(", "),
                );
                d.sub = Some(match_sub);
                m.token = to_string(token_chars);
                out.push(m);
            }
        }
        out.retain(|m| m.token_len() > 1);
        stable_sort(&mut out);
        out
    }

    /// The result of `l33t_match` equals upstream's after identical repeats are dropped, in the same order, and the
    /// scores (`most_guessable_match_sequence`) of both lists are identical.
    #[test]
    fn l33t_matches_upstream() {
        let data = crate::data::data().unwrap();
        let words = crate::data::sorted_words(data);
        // Deterministic generator (xorshift) so that failures can be reproduced.
        let mut state = 0x9e37_79b9_7f4a_7c15u64;
        let mut next = |n: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state % n as u64) as usize
        };
        let alphabet: Vec<char> = "4@8({[<3691!|70$5+%2aAbceEgiIlLosStxzZ\u{3a3}\u{130}\u{e9} \n"
            .chars()
            .collect();
        let known = [
            "password", "secret", "monkey", "football", "battle", "alaska", "castle",
        ];
        let back = |ch: char, r: usize| {
            let subs = L33T_TABLE.iter().find(|(l, _)| *l == ch).map(|(_, s)| *s);
            subs.map_or(ch, |s| s[r % s.len()])
        };
        let mut total = 0;
        for round in 0..400 {
            let mut pw: Vec<char> = Vec::new();
            while pw.len() < 1 + round % 24 {
                if next(3) == 0 {
                    for ch in known[next(known.len())].chars() {
                        let r = next(8);
                        pw.push(if r < 5 { back(ch, r) } else { ch });
                    }
                } else {
                    pw.push(alphabet[next(alphabet.len())]);
                }
            }
            // User words: slices of the substituted password, so that the dictionary `user_inputs` matches too.
            let subs = enumerate_l33t_subs(&relevant_l33t_subtable(&pw));
            let inputs: Vec<String> = (0..next(6))
                .map(|_| {
                    let sub = &subs[next(subs.len())];
                    let i = next(pw.len());
                    let j = i + next(pw.len() - i);
                    pw[i..=j]
                        .iter()
                        .map(|ch| sub.iter().find(|(k, _)| k == ch).map_or(*ch, |(_, v)| *v))
                        .collect()
                })
                .collect();
            let cx = Cx::new(data, words, &inputs);
            let old = l33t_match_upstream(&pw, &cx);
            let mut unique: Vec<Match> = Vec::new();
            for m in &old {
                if !unique.contains(m) {
                    unique.push(m.clone());
                }
            }
            let new = l33t_match(&pw, &cx);
            assert_eq!(new, unique, "{:?} {inputs:?}", to_string(&pw));
            total += new.len();
            let score = |ms: Vec<Match>| {
                let a = most_guessable_match_sequence(&pw, ms, false, data).unwrap();
                (a.guesses, a.sequence)
            };
            assert_eq!(score(new), score(old), "{:?} {inputs:?}", to_string(&pw));
        }
        assert!(total > 1000, "the random cases cover too little: {total}");
    }

    /// l33t matches do not pile up with the number of subs: one relevant l33t letter with many choices for other subs
    /// still gives one match per slice and word.
    #[test]
    fn l33t_without_repeats() {
        let data = crate::data::data().unwrap();
        let pw = c("p4ssword(8{[<3691!|70$5+%2@");
        let cx = Cx::new(data, crate::data::sorted_words(data), &[]);
        let new = l33t_match(&pw, &cx);
        assert_eq!(
            new.iter().filter(|m| m.i == 0 && m.j == 7).count(),
            data.freq["password"].len()
        );
        assert!(l33t_match_upstream(&pw, &cx).len() > 50 * new.len());
    }

    /// Words longer than the password limit are not stored, but still take up one rank.
    #[test]
    fn too_long_user_word() {
        let data = crate::data::data().unwrap();
        let long = "x".repeat(crate::MAX_LENGTH + 1);
        let cx = Cx::new(
            data,
            &[],
            &[long, "Karat".into(), "x".repeat(crate::MAX_LENGTH)],
        );
        assert_eq!(cx.user.len(), 2);
        assert_eq!(cx.user.get("karat"), Some(&2));
        assert_eq!(cx.user_max_len, crate::MAX_LENGTH);
    }

    /// Example from the comment in `repeat_match`: 'aabaab' greedy [aabaab, aab], lazy [aa, a].
    #[test]
    fn repeat_greedy_lazy() {
        assert_eq!(greedy_search(&c("aabaab"), 0), Some((0, 6, 3)));
        assert_eq!(lazy_search(&c("aabaab"), 0), Some((0, 2, 1)));
        assert_eq!(lazy_anchored_base(&c("aabaabaabaab")), 3);
        assert_eq!(greedy_search(&c("ab\nab"), 0), None);
        assert_eq!(greedy_search(&c("xabcabc"), 0), Some((1, 7, 3)));
    }

    /// `enumerate_l33t_subs({'a': ['4', '@'], 'i': ['1'], 'l': ['1']})` in CPython:
    /// [{'4': 'a', '1': 'i'}, {'4': 'a', '1': 'l'}, {'@': 'a', '1': 'i'}, {'@': 'a', '1': 'l'}].
    #[test]
    fn sub_l33t() {
        let t = vec![('a', vec!['4', '@']), ('i', vec!['1']), ('l', vec!['1'])];
        let subs = enumerate_l33t_subs(&t);
        assert_eq!(
            subs,
            vec![
                vec![('4', 'a'), ('1', 'i')],
                vec![('4', 'a'), ('1', 'l')],
                vec![('@', 'a'), ('1', 'i')],
                vec![('@', 'a'), ('1', 'l')],
            ]
        );
    }

    #[test]
    fn date_dmy() {
        let d = map_ints_to_dmy([1, 1, 1991]).unwrap();
        assert_eq!((d.year, d.month, d.day), (1991, 1, 1));
        let d = map_ints_to_dmy([11, 15, 4]).unwrap();
        assert_eq!((d.year, d.month, d.day), (2004, 11, 15));
        assert!(map_ints_to_dmy([1, 0, 1]).is_none());
    }
}
