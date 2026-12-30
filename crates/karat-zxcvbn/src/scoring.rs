//! Port of `zxcvbn/scoring.py` (zxcvbn-python 4.5.0): `most_guessable_match_sequence` (dynamic programming on
//! `g = l! * Prod(guesses) + 10000^(l-1)` in `decimal.Decimal` of precision 28) and `estimate_guesses` per pattern.
//!
//! Number types follow Python exactly because they are visible in the JSON (`nCk` returns a float after the first
//! division, `uppercase_variations` int 1/2 or float, `spatial_guesses` float, `repeat_guesses` Decimal,
//! `bruteforce_guesses` `10**n` unbounded int).

use crate::ZxcvbnError;
use crate::data::Data;
use crate::decimal::Dec;
use crate::matching::{Kind, Match};
use crate::pystr::{all_lower, all_upper, end_upper, start_upper};
use crate::pyval::{Num, log10_py};

const BRUTEFORCE_CARDINALITY: u32 = 10;
const MIN_GUESSES_BEFORE_GROWING_SEQUENCE_LOG10: u32 = 4; // 10000
const MIN_SUBMATCH_GUESSES_SINGLE_CHAR: i64 = 10;
const MIN_SUBMATCH_GUESSES_MULTI_CHAR: i64 = 50;
const MIN_YEAR_SPACE: i64 = 20;
/// `scoring.py:REFERENCE_YEAR` (zxcvbn-python uses 2017, not the current year).
pub const REFERENCE_YEAR: i64 = 2017;

/// Result of `most_guessable_match_sequence` (without `password`).
pub(crate) struct Analysis {
    pub(crate) guesses: Num,
    pub(crate) guesses_log10: f64,
    pub(crate) sequence: Vec<Match>,
}

/// `nCk(n, k)`: `r = 1; for d in 1..k: r *= n; r /= d; n -= 1` (int 0/1 for edge cases, float otherwise).
fn n_ck(n: i64, k: i64) -> Num {
    if k > n {
        return Num::Int(0);
    }
    if k == 0 {
        return Num::Int(1);
    }
    let mut n = n;
    let mut r = 1.0f64;
    for d in 1..=k {
        r *= n as f64;
        r /= d as f64;
        n -= 1;
    }
    Num::Float(r)
}

/// Python's mixed int/float arithmetic (`*`, `+`) for variation factors.
fn py_mul(a: &Num, b: &Num) -> Num {
    match (a, b) {
        (Num::Int(x), Num::Int(y)) => Num::Int(x.saturating_mul(*y)),
        _ => Num::Float(a.to_f64() * b.to_f64()),
    }
}

fn py_add(a: &Num, b: &Num) -> Num {
    match (a, b) {
        (Num::Int(x), Num::Int(y)) => Num::Int(x.saturating_add(*y)),
        _ => Num::Float(a.to_f64() + b.to_f64()),
    }
}

/// One entry `optimal['m'|'pi'|'g'][k]` (a dict with key `l`, insertion order).
struct Slot {
    l: usize,
    m: usize,
    pi: Dec,
    g: Dec,
}

struct Dp<'a> {
    pw_len: usize,
    exclude_additive: bool,
    arena: Vec<Match>,
    optimal: Vec<Vec<Slot>>,
    factorials: Vec<Dec>,
    data: &'a Data,
}

impl Dp<'_> {
    fn factorial(&mut self, l: usize) -> Dec {
        while self.factorials.len() <= l {
            let next = self.factorials.len();
            let prev = self
                .factorials
                .last()
                .cloned()
                .unwrap_or_else(|| Dec::from_u64(1));
            // `factorial(l)` as an exact int (Decimal(int) without context rounding).
            let v = if next == 0 {
                Dec::from_u64(1)
            } else {
                prev.mul_exact_small(next as u32)
            };
            self.factorials.push(v);
        }
        self.factorials[l].clone()
    }

    fn slot(&self, k: usize, l: usize) -> Option<&Slot> {
        self.optimal[k].iter().find(|s| s.l == l)
    }

    /// `update(m, l)`.
    fn update(&mut self, m: usize, l: usize) -> Result<(), ZxcvbnError> {
        let k = self.arena[m].j;
        let mut pi = estimate_guesses(&mut self.arena[m], self.pw_len, self.data)?;
        if l > 1 {
            let i = self.arena[m].i;
            let prev = self.slot(i - 1, l - 1).ok_or_else(|| {
                ZxcvbnError::Internal(format!("optimal.pi[{}][{}] is empty", i - 1, l - 1))
            })?;
            pi = pi.mul(&prev.pi);
        }
        let mut g = self.factorial(l).mul(&pi);
        if !self.exclude_additive {
            g = g.add(&Dec::pow10(
                MIN_GUESSES_BEFORE_GROWING_SEQUENCE_LOG10 * (l as u32 - 1),
            ));
        }
        for s in &self.optimal[k] {
            if s.l > l {
                continue;
            }
            if s.g.cmp_value(&g) != std::cmp::Ordering::Greater {
                return Ok(());
            }
        }
        match self.optimal[k].iter_mut().find(|s| s.l == l) {
            Some(s) => {
                s.m = m;
                s.pi = pi;
                s.g = g;
            }
            None => self.optimal[k].push(Slot { l, m, pi, g }),
        }
        Ok(())
    }

    fn bruteforce(&mut self, pw: &[char], i: usize, j: usize) -> usize {
        self.arena.push(Match {
            i,
            j,
            token: pw[i..=j].iter().collect(),
            kind: Kind::Bruteforce,
            guesses: None,
            guesses_log10: None,
        });
        self.arena.len() - 1
    }

    /// `bruteforce_update(k)`.
    fn bruteforce_update(&mut self, pw: &[char], k: usize) -> Result<(), ZxcvbnError> {
        let m = self.bruteforce(pw, 0, k);
        self.update(m, 1)?;
        for i in 1..=k {
            let m = self.bruteforce(pw, i, k);
            let prev: Vec<(usize, usize)> =
                self.optimal[i - 1].iter().map(|s| (s.l, s.m)).collect();
            for (l, last_m) in prev {
                if matches!(self.arena[last_m].kind, Kind::Bruteforce) {
                    continue;
                }
                self.update(m, l + 1)?;
            }
        }
        Ok(())
    }
}

/// `most_guessable_match_sequence(password, matches, _exclude_additive)`.
pub(crate) fn most_guessable_match_sequence(
    pw: &[char],
    matches: Vec<Match>,
    exclude_additive: bool,
    data: &Data,
) -> Result<Analysis, ZxcvbnError> {
    let n = pw.len();
    if n == 0 {
        // `unwind(0)`: `optimal['g'][-1]` on an empty list.
        return Err(ZxcvbnError::Python {
            exc_type: "IndexError",
            message: "list index out of range".into(),
        });
    }
    let mut dp = Dp {
        pw_len: n,
        exclude_additive,
        arena: matches,
        optimal: (0..n).map(|_| Vec::new()).collect(),
        factorials: Vec::new(),
        data,
    };
    let mut by_j: Vec<Vec<usize>> = vec![Vec::new(); n];
    for (idx, m) in dp.arena.iter().enumerate() {
        if let Some(bucket) = by_j.get_mut(m.j) {
            bucket.push(idx);
        }
    }
    for bucket in &mut by_j {
        let arena = &dp.arena;
        bucket.sort_by_key(|&idx| arena[idx].i);
    }
    for (k, bucket) in by_j.iter().enumerate() {
        for &m in bucket {
            let i = dp.arena[m].i;
            if i > 0 {
                let ls: Vec<usize> = dp.optimal[i - 1].iter().map(|s| s.l).collect();
                for l in ls {
                    dp.update(m, l + 1)?;
                }
            } else {
                dp.update(m, 1)?;
            }
        }
        dp.bruteforce_update(pw, k)?;
    }
    // unwind(n)
    let mut best: Option<(usize, &Dec)> = None;
    for s in &dp.optimal[n - 1] {
        if best.is_none_or(|(_, g)| s.g.cmp_value(g) == std::cmp::Ordering::Less) {
            best = Some((s.l, &s.g));
        }
    }
    let Some((mut l, g)) = best else {
        return Err(ZxcvbnError::Internal("optimal.g[n-1] is empty".into()));
    };
    let guesses = Num::Dec(g.clone());
    let mut seq_idx = Vec::new();
    let mut k = n as isize - 1;
    while k >= 0 {
        let s = dp
            .slot(k as usize, l)
            .ok_or_else(|| ZxcvbnError::Internal(format!("optimal.m[{k}][{l}] is empty")))?;
        seq_idx.push(s.m);
        k = dp.arena[s.m].i as isize - 1;
        l = l.saturating_sub(1);
    }
    seq_idx.reverse();
    let sequence = seq_idx
        .into_iter()
        .map(|idx| dp.arena[idx].clone())
        .collect();
    let guesses_log10 = log10_py(guesses.to_f64());
    Ok(Analysis {
        guesses,
        guesses_log10,
        sequence,
    })
}

/// `estimate_guesses(match, password)`: the result is stored in the match (cache `match['guesses']`).
pub(crate) fn estimate_guesses(
    m: &mut Match,
    pw_len: usize,
    data: &Data,
) -> Result<Dec, ZxcvbnError> {
    if let Some(g) = &m.guesses {
        return Ok(g.to_dec());
    }
    let token_len = m.token_len();
    let mut min_guesses = 1;
    if token_len < pw_len {
        min_guesses = if token_len == 1 {
            MIN_SUBMATCH_GUESSES_SINGLE_CHAR
        } else {
            MIN_SUBMATCH_GUESSES_MULTI_CHAR
        };
    }
    let token: Vec<char> = m.token.chars().collect();
    let guesses = match &mut m.kind {
        Kind::Bruteforce => bruteforce_guesses(token_len),
        Kind::Dictionary(d) => {
            d.base_guesses = Some(d.rank);
            let upper = uppercase_variations(&token, data);
            let l33t = l33t_variations(&token, d.l33t, d.sub.as_deref(), data);
            let reversed = Num::Int(if d.reversed { 2 } else { 1 });
            let g = py_mul(
                &py_mul(&py_mul(&Num::Int(d.rank), &upper), &l33t),
                &reversed,
            );
            d.uppercase_variations = Some(upper);
            d.l33t_variations = Some(l33t);
            g
        }
        Kind::Spatial {
            graph,
            turns,
            shifted_count,
        } => spatial_guesses(data, graph, token_len as i64, *turns, *shifted_count),
        Kind::Repeat {
            base_guesses,
            repeat_count,
            ..
        } => Num::Dec(base_guesses.to_dec().mul(&Dec::from_f64(*repeat_count))),
        Kind::Sequence { ascending, .. } => sequence_guesses(&token, *ascending, data),
        Kind::Regex { .. } => regex_guesses(&token, data)?,
        Kind::Date {
            year, separator, ..
        } => date_guesses(*year, !separator.is_empty()),
    };
    let g = guesses.max_int(min_guesses);
    m.guesses_log10 = Some(log10_py(g.to_f64()));
    let d = g.to_dec();
    m.guesses = Some(g);
    Ok(d)
}

/// `bruteforce_guesses`: `max(10 ** len(token), 11 | 51)`.
fn bruteforce_guesses(len: usize) -> Num {
    let min = if len == 1 {
        MIN_SUBMATCH_GUESSES_SINGLE_CHAR + 1
    } else {
        MIN_SUBMATCH_GUESSES_MULTI_CHAR + 1
    };
    let g = if len <= 18 {
        Num::Int(i64::from(BRUTEFORCE_CARDINALITY).pow(len as u32))
    } else {
        Num::Pow10(len as u32)
    };
    g.max_int(min)
}

/// `uppercase_variations`.
fn uppercase_variations(word: &[char], data: &Data) -> Num {
    if all_lower(word) || data.lower(word) == word {
        return Num::Int(1);
    }
    if start_upper(word) || end_upper(word) || all_upper(word) {
        return Num::Int(2);
    }
    let u = word.iter().filter(|&&c| data.is_upper(c)).count() as i64;
    let l = word.iter().filter(|&&c| data.is_lower(c)).count() as i64;
    let mut variations = Num::Int(0);
    for i in 1..=u.min(l) {
        variations = py_add(&variations, &n_ck(u + l, i));
    }
    variations
}

/// `l33t_variations`.
fn l33t_variations(
    token: &[char],
    is_l33t: bool,
    sub: Option<&[(char, char)]>,
    data: &Data,
) -> Num {
    if !is_l33t {
        return Num::Int(1);
    }
    let mut variations = Num::Int(1);
    let chrs = data.lower(token);
    for &(subbed, unsubbed) in sub.unwrap_or_default() {
        let s = chrs.iter().filter(|&&c| c == subbed).count() as i64;
        let u = chrs.iter().filter(|&&c| c == unsubbed).count() as i64;
        if s == 0 || u == 0 {
            variations = py_mul(&variations, &Num::Int(2));
        } else {
            let p = u.min(s);
            let mut possibilities = Num::Int(0);
            for i in 1..=p {
                possibilities = py_add(&possibilities, &n_ck(u + s, i));
            }
            variations = py_mul(&variations, &possibilities);
        }
    }
    variations
}

/// `spatial_guesses`.
fn spatial_guesses(data: &Data, graph: &str, len: i64, t: i64, shifted_count: i64) -> Num {
    let (s, d) = if graph == "qwerty" || graph == "dvorak" {
        (
            data.keyboard_starting_positions,
            data.keyboard_average_degree,
        )
    } else {
        (data.keypad_starting_positions, data.keypad_average_degree)
    };
    let mut guesses = Num::Int(0);
    for i in 2..=len {
        let possible_turns = t.min(i - 1) + 1;
        for j in 1..possible_turns {
            let term = py_mul(
                &py_mul(&n_ck(i - 1, j - 1), &Num::Int(s)),
                &Num::Float(d.powf(j as f64)),
            );
            guesses = py_add(&guesses, &term);
        }
    }
    if shifted_count != 0 {
        let su = shifted_count;
        let un = len - shifted_count;
        if su == 0 || un == 0 {
            guesses = py_mul(&guesses, &Num::Int(2));
        } else {
            let mut shifted_variations = Num::Int(0);
            for i in 1..=su.min(un) {
                shifted_variations = py_add(&shifted_variations, &n_ck(su + un, i));
            }
            guesses = py_mul(&guesses, &shifted_variations);
        }
    }
    guesses
}

/// `sequence_guesses`.
fn sequence_guesses(token: &[char], ascending: bool, data: &Data) -> Num {
    let first = token.first().copied();
    let mut base: i64 = match first {
        Some('a' | 'A' | 'z' | 'Z' | '0' | '1' | '9') => 4,
        Some(c) if data.is_decimal(c) => 10,
        _ => 26,
    };
    if !ascending {
        base *= 2;
    }
    Num::Int(base * token.len() as i64)
}

/// `regex_guesses` (only `recent_year` is in `REGEXEN`).
fn regex_guesses(token: &[char], data: &Data) -> Result<Num, ZxcvbnError> {
    let year = data.py_int(token).map_err(|repr| ZxcvbnError::Python {
        exc_type: "ValueError",
        message: format!("invalid literal for int() with base 10: {repr}"),
    })?;
    Ok(Num::Int((year - REFERENCE_YEAR).abs().max(MIN_YEAR_SPACE)))
}

/// `date_guesses`.
fn date_guesses(year: i64, has_separator: bool) -> Num {
    let year_space = (year - REFERENCE_YEAR).abs().max(MIN_YEAR_SPACE);
    let mut guesses = year_space * 365;
    if has_separator {
        guesses *= 4;
    }
    Num::Int(guesses)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nck_python_types() {
        assert_eq!(n_ck(3, 5), Num::Int(0));
        assert_eq!(n_ck(3, 0), Num::Int(1));
        assert_eq!(n_ck(10, 3), Num::Float(120.0));
    }

    #[test]
    fn uppercase_variations_cases() {
        let data = crate::data::data().unwrap_or_else(|e| panic!("{e}"));
        let w: Vec<char> = "PassWord".chars().collect();
        // U=2, L=6: nCk(8,1) + nCk(8,2) = 8.0 + 28.0
        assert_eq!(uppercase_variations(&w, data), Num::Float(36.0));
        let w: Vec<char> = "Password".chars().collect();
        assert_eq!(uppercase_variations(&w, data), Num::Int(2));
        let w: Vec<char> = "password".chars().collect();
        assert_eq!(uppercase_variations(&w, data), Num::Int(1));
    }

    #[test]
    fn date_and_brute_guesses() {
        assert_eq!(date_guesses(1991, true), Num::Int(26 * 365 * 4));
        assert_eq!(date_guesses(2016, false), Num::Int(20 * 365));
        assert_eq!(bruteforce_guesses(1), Num::Int(11));
        assert_eq!(bruteforce_guesses(19), Num::Pow10(19));
    }
}
