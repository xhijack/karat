//! Pure functions of `frappe/desk/search.py` and the Python helpers they use (FR-DESK-5, S8 W1).
//!
//! - `relevance_sorter` (`str.casefold`, `str` comparison per code point), `filter_translated`
//!   (`re.search(re.escape (txt) + ".*", text, re.IGNORECASE)`), `page_translated` (Python list slice);
//! - `get_std_fields_list`, `build_for_autosuggest` (`to_string`: `cstr`, `unique`);
//! - the relevance needle `frappe.db.escape` (`database/mariadb/database.py:MariaDBDatabase.escape`,
//!   `pymysql.converters. escape_string`) with the outer quotes removed (upstream escape bug, replicated: the
//!   needle contains literal backslashes);
//! - `frappe/utils/data.py:make_filter_tuple` and `frappe/model/db_query.py:get_order_by`.

use super::translate::Translator;
use karat_core::{DocMeta, ExcType, FrappeError, FrappeResult, Value};
use serde_json::{Map, Value as Json};

/// `PAGE_LENGTH_FOR_LINK_VALIDATION`.
pub const PAGE_LENGTH_FOR_LINK_VALIDATION: i64 = 25_000;

/// The value of one query result column with its fieldtype (for `cstr(Decimal)`).
#[derive(Debug, Clone, PartialEq)]
pub struct Cell {
    pub value: Value,
    /// A `decimal(21,9)` column (Float/Currency/Percent): mysqlclient returns `Decimal`.
    pub decimal: bool,
}

impl Cell {
    pub fn plain(value: Value) -> Self {
        Self {
            value,
            decimal: false,
        }
    }

    /// `bool(x)` Python (`Decimal("0E-9")` falsy).
    pub fn truthy(&self) -> bool {
        match &self.value {
            Value::Null => false,
            Value::Int(i) => *i != 0,
            Value::Float(f) => *f != 0.0,
            Value::Str(s) => !s.is_empty(),
            Value::Json(j) => karat_core::pystr::truthy(j),
            Value::Time(d) => !d.is_zero(),
            Value::Date(_) | Value::Datetime(_) => true,
        }
    }

    /// `cstr(x)` (`str(x)`; None becomes `""`).
    pub fn cstr(&self) -> String {
        match &self.value {
            Value::Null => String::new(),
            Value::Float(f) if self.decimal => decimal_str(*f, 9),
            Value::Float(f) => karat_core::pyrepr::py_float_repr(*f),
            Value::Int(i) => i.to_string(),
            Value::Str(s) => s.clone(),
            Value::Json(Json::String(s)) => s.clone(),
            other => match other.to_json() {
                Json::String(s) => s,
                j => j.to_string(),
            },
        }
    }

    /// Python `a == b` for two column values (int and float are equal numerically).
    pub fn py_eq(&self, other: &Cell) -> bool {
        match (&self.value, &other.value) {
            (Value::Int(a), Value::Float(b)) | (Value::Float(b), Value::Int(a)) => {
                (*a as f64) == *b
            }
            (a, b) => a == b,
        }
    }
}

/// `str(Decimal)` for the value of a `decimal(_, scale)` column: plain notation if the adjusted exponent is >= -6,
/// otherwise scientific notation (`Decimal("0E-9")`, `Decimal("1E-9")`).
pub fn decimal_str(f: f64, scale: u32) -> String {
    let factor = 10f64.powi(scale as i32);
    let scaled = (f * factor).round();
    let negative = scaled < 0.0;
    let digits = format!("{:.0}", scaled.abs());
    let coeff = digits.trim_start_matches('0');
    let exp = -(scale as i64);
    let adjusted = if coeff.is_empty() {
        exp
    } else {
        exp + coeff.len() as i64 - 1
    };
    let sign = if negative && !coeff.is_empty() {
        "-"
    } else {
        ""
    };
    if adjusted < -6 {
        // Scientific notation: d[.ddd]E-n.
        let c = if coeff.is_empty() { "0" } else { coeff };
        let (head, tail) = c.split_at(1);
        let mantissa = if tail.is_empty() {
            head.to_owned()
        } else {
            format!("{head}.{tail}")
        };
        return format!("{sign}{mantissa}E{adjusted}");
    }
    let scale = scale as usize;
    let padded = format!("{:0>width$}", coeff, width = scale + 1);
    let (int_part, frac) = padded.split_at(padded.len() - scale);
    format!("{sign}{int_part}.{frac}")
}

/// The `str.casefold()` mappings that differ from `str.lower()` (Unicode, generated with Python; Cherokee
/// is handled separately in [`casefold_char`]).
const CASEFOLD_EXTRA: &[(char, &str)] = &[
    ('\u{b5}', "\u{3bc}"),
    ('\u{df}', "\u{73}\u{73}"),
    ('\u{149}', "\u{2bc}\u{6e}"),
    ('\u{17f}', "\u{73}"),
    ('\u{1f0}', "\u{6a}\u{30c}"),
    ('\u{345}', "\u{3b9}"),
    ('\u{390}', "\u{3b9}\u{308}\u{301}"),
    ('\u{3b0}', "\u{3c5}\u{308}\u{301}"),
    ('\u{3c2}', "\u{3c3}"),
    ('\u{3d0}', "\u{3b2}"),
    ('\u{3d1}', "\u{3b8}"),
    ('\u{3d5}', "\u{3c6}"),
    ('\u{3d6}', "\u{3c0}"),
    ('\u{3f0}', "\u{3ba}"),
    ('\u{3f1}', "\u{3c1}"),
    ('\u{3f5}', "\u{3b5}"),
    ('\u{587}', "\u{565}\u{582}"),
    ('\u{1c80}', "\u{432}"),
    ('\u{1c81}', "\u{434}"),
    ('\u{1c82}', "\u{43e}"),
    ('\u{1c83}', "\u{441}"),
    ('\u{1c84}', "\u{442}"),
    ('\u{1c85}', "\u{442}"),
    ('\u{1c86}', "\u{44a}"),
    ('\u{1c87}', "\u{463}"),
    ('\u{1c88}', "\u{a64b}"),
    ('\u{1e96}', "\u{68}\u{331}"),
    ('\u{1e97}', "\u{74}\u{308}"),
    ('\u{1e98}', "\u{77}\u{30a}"),
    ('\u{1e99}', "\u{79}\u{30a}"),
    ('\u{1e9a}', "\u{61}\u{2be}"),
    ('\u{1e9b}', "\u{1e61}"),
    ('\u{1e9e}', "\u{73}\u{73}"),
    ('\u{1f50}', "\u{3c5}\u{313}"),
    ('\u{1f52}', "\u{3c5}\u{313}\u{300}"),
    ('\u{1f54}', "\u{3c5}\u{313}\u{301}"),
    ('\u{1f56}', "\u{3c5}\u{313}\u{342}"),
    ('\u{1f80}', "\u{1f00}\u{3b9}"),
    ('\u{1f81}', "\u{1f01}\u{3b9}"),
    ('\u{1f82}', "\u{1f02}\u{3b9}"),
    ('\u{1f83}', "\u{1f03}\u{3b9}"),
    ('\u{1f84}', "\u{1f04}\u{3b9}"),
    ('\u{1f85}', "\u{1f05}\u{3b9}"),
    ('\u{1f86}', "\u{1f06}\u{3b9}"),
    ('\u{1f87}', "\u{1f07}\u{3b9}"),
    ('\u{1f88}', "\u{1f00}\u{3b9}"),
    ('\u{1f89}', "\u{1f01}\u{3b9}"),
    ('\u{1f8a}', "\u{1f02}\u{3b9}"),
    ('\u{1f8b}', "\u{1f03}\u{3b9}"),
    ('\u{1f8c}', "\u{1f04}\u{3b9}"),
    ('\u{1f8d}', "\u{1f05}\u{3b9}"),
    ('\u{1f8e}', "\u{1f06}\u{3b9}"),
    ('\u{1f8f}', "\u{1f07}\u{3b9}"),
    ('\u{1f90}', "\u{1f20}\u{3b9}"),
    ('\u{1f91}', "\u{1f21}\u{3b9}"),
    ('\u{1f92}', "\u{1f22}\u{3b9}"),
    ('\u{1f93}', "\u{1f23}\u{3b9}"),
    ('\u{1f94}', "\u{1f24}\u{3b9}"),
    ('\u{1f95}', "\u{1f25}\u{3b9}"),
    ('\u{1f96}', "\u{1f26}\u{3b9}"),
    ('\u{1f97}', "\u{1f27}\u{3b9}"),
    ('\u{1f98}', "\u{1f20}\u{3b9}"),
    ('\u{1f99}', "\u{1f21}\u{3b9}"),
    ('\u{1f9a}', "\u{1f22}\u{3b9}"),
    ('\u{1f9b}', "\u{1f23}\u{3b9}"),
    ('\u{1f9c}', "\u{1f24}\u{3b9}"),
    ('\u{1f9d}', "\u{1f25}\u{3b9}"),
    ('\u{1f9e}', "\u{1f26}\u{3b9}"),
    ('\u{1f9f}', "\u{1f27}\u{3b9}"),
    ('\u{1fa0}', "\u{1f60}\u{3b9}"),
    ('\u{1fa1}', "\u{1f61}\u{3b9}"),
    ('\u{1fa2}', "\u{1f62}\u{3b9}"),
    ('\u{1fa3}', "\u{1f63}\u{3b9}"),
    ('\u{1fa4}', "\u{1f64}\u{3b9}"),
    ('\u{1fa5}', "\u{1f65}\u{3b9}"),
    ('\u{1fa6}', "\u{1f66}\u{3b9}"),
    ('\u{1fa7}', "\u{1f67}\u{3b9}"),
    ('\u{1fa8}', "\u{1f60}\u{3b9}"),
    ('\u{1fa9}', "\u{1f61}\u{3b9}"),
    ('\u{1faa}', "\u{1f62}\u{3b9}"),
    ('\u{1fab}', "\u{1f63}\u{3b9}"),
    ('\u{1fac}', "\u{1f64}\u{3b9}"),
    ('\u{1fad}', "\u{1f65}\u{3b9}"),
    ('\u{1fae}', "\u{1f66}\u{3b9}"),
    ('\u{1faf}', "\u{1f67}\u{3b9}"),
    ('\u{1fb2}', "\u{1f70}\u{3b9}"),
    ('\u{1fb3}', "\u{3b1}\u{3b9}"),
    ('\u{1fb4}', "\u{3ac}\u{3b9}"),
    ('\u{1fb6}', "\u{3b1}\u{342}"),
    ('\u{1fb7}', "\u{3b1}\u{342}\u{3b9}"),
    ('\u{1fbc}', "\u{3b1}\u{3b9}"),
    ('\u{1fbe}', "\u{3b9}"),
    ('\u{1fc2}', "\u{1f74}\u{3b9}"),
    ('\u{1fc3}', "\u{3b7}\u{3b9}"),
    ('\u{1fc4}', "\u{3ae}\u{3b9}"),
    ('\u{1fc6}', "\u{3b7}\u{342}"),
    ('\u{1fc7}', "\u{3b7}\u{342}\u{3b9}"),
    ('\u{1fcc}', "\u{3b7}\u{3b9}"),
    ('\u{1fd2}', "\u{3b9}\u{308}\u{300}"),
    ('\u{1fd3}', "\u{3b9}\u{308}\u{301}"),
    ('\u{1fd6}', "\u{3b9}\u{342}"),
    ('\u{1fd7}', "\u{3b9}\u{308}\u{342}"),
    ('\u{1fe2}', "\u{3c5}\u{308}\u{300}"),
    ('\u{1fe3}', "\u{3c5}\u{308}\u{301}"),
    ('\u{1fe4}', "\u{3c1}\u{313}"),
    ('\u{1fe6}', "\u{3c5}\u{342}"),
    ('\u{1fe7}', "\u{3c5}\u{308}\u{342}"),
    ('\u{1ff2}', "\u{1f7c}\u{3b9}"),
    ('\u{1ff3}', "\u{3c9}\u{3b9}"),
    ('\u{1ff4}', "\u{3ce}\u{3b9}"),
    ('\u{1ff6}', "\u{3c9}\u{342}"),
    ('\u{1ff7}', "\u{3c9}\u{342}\u{3b9}"),
    ('\u{1ffc}', "\u{3c9}\u{3b9}"),
    ('\u{fb00}', "\u{66}\u{66}"),
    ('\u{fb01}', "\u{66}\u{69}"),
    ('\u{fb02}', "\u{66}\u{6c}"),
    ('\u{fb03}', "\u{66}\u{66}\u{69}"),
    ('\u{fb04}', "\u{66}\u{66}\u{6c}"),
    ('\u{fb05}', "\u{73}\u{74}"),
    ('\u{fb06}', "\u{73}\u{74}"),
    ('\u{fb13}', "\u{574}\u{576}"),
    ('\u{fb14}', "\u{574}\u{565}"),
    ('\u{fb15}', "\u{574}\u{56b}"),
    ('\u{fb16}', "\u{57e}\u{576}"),
    ('\u{fb17}', "\u{574}\u{56d}"),
];

/// `c.casefold()` for one character.
fn casefold_char(c: char, out: &mut String) {
    let cp = c as u32;
    match cp {
        // Cherokee upper case folds to itself; Cherokee lower case to its upper case.
        0x13A0..=0x13F5 => out.push(c),
        0x13F8..=0x13FD => out.extend(char::from_u32(cp - 8)),
        0xAB70..=0xABBF => out.extend(char::from_u32(cp - 0xAB70 + 0x13A0)),
        _ => match CASEFOLD_EXTRA.binary_search_by(|(k, _)| k.cmp(&c)) {
            Ok(i) => out.push_str(CASEFOLD_EXTRA[i].1),
            Err(_) => out.extend(c.to_lowercase()),
        },
    }
}

/// `str.casefold()`.
pub fn casefold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        casefold_char(c, &mut out);
    }
    out
}

/// The key of `relevance_sorter(key, query, as_dict)`: `name = cstr(key[0])`, `value = _(name)`, then
/// `(not any(text.casefold().startswith(query.casefold()) for text in (name, value)), value)`.
pub fn relevance_key(name: &str, query: &str, tr: &Translator) -> (bool, String) {
    let q = casefold(query);
    let value = tr.tr(name);
    let hit = casefold(name).starts_with(&q) || casefold(&value).starts_with(&q);
    (!hit, value)
}

/// `sorted(values, key=relevance_sorter)` (stable sort) on rows with the name in the first column.
pub fn sort_by_relevance<T>(
    rows: &mut [T],
    query: &str,
    tr: &Translator,
    name_of: impl Fn(&T) -> String,
) {
    rows.sort_by_cached_key(|r| relevance_key(&name_of(r), query, tr));
}

/// `re._casefix._EXTRA_CASES` of Python 3.14 (oracle): lower-case letters with the same upper case, used by
/// `re._compiler._compile` for `IGNORECASE` literals (e.g. `i`/`ı`, `s`/`ſ`, `σ`/`ς`).
const EXTRA_CASES: &[(char, &[char])] = &[
    ('\u{69}', &['\u{131}']),
    ('\u{73}', &['\u{17f}']),
    ('\u{b5}', &['\u{3bc}']),
    ('\u{131}', &['\u{69}']),
    ('\u{17f}', &['\u{73}']),
    ('\u{345}', &['\u{3b9}', '\u{1fbe}']),
    ('\u{390}', &['\u{1fd3}']),
    ('\u{3b0}', &['\u{1fe3}']),
    ('\u{3b2}', &['\u{3d0}']),
    ('\u{3b5}', &['\u{3f5}']),
    ('\u{3b8}', &['\u{3d1}']),
    ('\u{3b9}', &['\u{345}', '\u{1fbe}']),
    ('\u{3ba}', &['\u{3f0}']),
    ('\u{3bc}', &['\u{b5}']),
    ('\u{3c0}', &['\u{3d6}']),
    ('\u{3c1}', &['\u{3f1}']),
    ('\u{3c2}', &['\u{3c3}']),
    ('\u{3c3}', &['\u{3c2}']),
    ('\u{3c6}', &['\u{3d5}']),
    ('\u{3d0}', &['\u{3b2}']),
    ('\u{3d1}', &['\u{3b8}']),
    ('\u{3d5}', &['\u{3c6}']),
    ('\u{3d6}', &['\u{3c0}']),
    ('\u{3f0}', &['\u{3ba}']),
    ('\u{3f1}', &['\u{3c1}']),
    ('\u{3f5}', &['\u{3b5}']),
    ('\u{432}', &['\u{1c80}']),
    ('\u{434}', &['\u{1c81}']),
    ('\u{43e}', &['\u{1c82}']),
    ('\u{441}', &['\u{1c83}']),
    ('\u{442}', &['\u{1c84}', '\u{1c85}']),
    ('\u{44a}', &['\u{1c86}']),
    ('\u{463}', &['\u{1c87}']),
    ('\u{1c80}', &['\u{432}']),
    ('\u{1c81}', &['\u{434}']),
    ('\u{1c82}', &['\u{43e}']),
    ('\u{1c83}', &['\u{441}']),
    ('\u{1c84}', &['\u{442}', '\u{1c85}']),
    ('\u{1c85}', &['\u{442}', '\u{1c84}']),
    ('\u{1c86}', &['\u{44a}']),
    ('\u{1c87}', &['\u{463}']),
    ('\u{1c88}', &['\u{a64b}']),
    ('\u{1e61}', &['\u{1e9b}']),
    ('\u{1e9b}', &['\u{1e61}']),
    ('\u{1fbe}', &['\u{345}', '\u{3b9}']),
    ('\u{1fd3}', &['\u{390}']),
    ('\u{1fe3}', &['\u{3b0}']),
    ('\u{a64b}', &['\u{1c88}']),
    ('\u{fb05}', &['\u{fb06}']),
    ('\u{fb06}', &['\u{fb05}']),
];

/// Code points that became cased only in Unicode 17 (Rust std) but not in the Unicode 16.0.0 of the oracle's Python
/// 3.14: for `_sre` both are uncased and `tolower` returns the character itself.
const UNCASED_IN_PY314: &[(char, char)] = &[
    ('\u{277}', '\u{277}'),
    ('\u{27c}', '\u{27c}'),
    ('\u{a7ce}', '\u{a7cf}'),
    ('\u{a7d2}', '\u{a7d5}'),
    ('\u{a7dd}', '\u{a7dd}'),
    ('\u{a7e2}', '\u{a7e2}'),
    ('\u{ab4b}', '\u{ab4c}'),
    ('\u{ab6c}', '\u{ab6d}'),
    ('\u{16ea0}', '\u{16eb8}'),
    ('\u{16ebb}', '\u{16ed3}'),
    ('\u{1df40}', '\u{1df41}'),
    ('\u{1df48}', '\u{1df4b}'),
    ('\u{1df4d}', '\u{1df4e}'),
    ('\u{1df51}', '\u{1df52}'),
    ('\u{1df68}', '\u{1df6f}'),
    ('\u{1df72}', '\u{1df7f}'),
    ('\u{1df95}', '\u{1df95}'),
];

fn uncased_in_py314(c: char) -> bool {
    UNCASED_IN_PY314.iter().any(|&(a, b)| (a..=b).contains(&c))
}

/// `_sre.unicode_tolower`: CPython `_PyUnicode_ToLowercase`, i.e. the first code point of the full lower-case
/// mapping (`İ` -> `i`).
fn sre_lower(c: char) -> char {
    if uncased_in_py314(c) {
        return c;
    }
    c.to_lowercase().next().unwrap_or(c)
}

/// `_sre.unicode_iscased`: `ch != tolower(ch) or ch != toupper(ch)` (`toupper` is the first code point, `ß` ->
/// `S`).
fn sre_iscased(c: char) -> bool {
    !uncased_in_py314(c) && (c != sre_lower(c) || c.to_uppercase().next().is_some_and(|u| u != c))
}

/// One literal of an `IGNORECASE` pattern from `re._compiler._compile`.
#[derive(Debug, Clone)]
enum SreLiteral {
    /// `not iscased(av)`: `LITERAL`, exactly equal.
    Exact(char),
    /// `LITERAL_UNI_IGNORE lo` or `IN_UNI_IGNORE (lo,) + fixes[lo]`: `tolower(ch)` must be one of them.
    Lower(Vec<char>),
}

impl SreLiteral {
    fn matches(&self, ch: char) -> bool {
        match self {
            SreLiteral::Exact(c) => *c == ch,
            SreLiteral::Lower(set) => set.contains(&sre_lower(ch)),
        }
    }
}

/// `re.search(re.escape(txt) + ".*", text, re.IGNORECASE)` (`filter_translated`). `.*` may be empty, so this equals
/// "txt occurs in text" under the `IGNORECASE` literal rules of Python 3.14's `_sre` engine: each pattern letter is
/// compared per code point through `tolower` plus `_EXTRA_CASES`. The Rust regex engine (simple Unicode case
/// folding) differs for `İ`/`ı` and similar, so it is not used.
#[derive(Debug, Clone)]
pub struct TranslatedMatcher {
    pattern: Vec<SreLiteral>,
}

impl TranslatedMatcher {
    pub fn new(txt: &str) -> Self {
        let pattern = txt
            .chars()
            .map(|c| {
                if !sre_iscased(c) {
                    return SreLiteral::Exact(c);
                }
                let lo = sre_lower(c);
                let mut set = vec![lo];
                if let Some((_, extra)) = EXTRA_CASES.iter().find(|(k, _)| *k == lo) {
                    set.extend_from_slice(extra);
                }
                SreLiteral::Lower(set)
            })
            .collect();
        TranslatedMatcher { pattern }
    }

    pub fn is_match(&self, text: &str) -> bool {
        let chars: Vec<char> = text.chars().collect();
        let n = self.pattern.len();
        if n > chars.len() {
            return false;
        }
        (0..=chars.len() - n).any(|i| {
            self.pattern
                .iter()
                .zip(&chars[i..i + n])
                .all(|(p, c)| p.matches(*c))
        })
    }
}

/// Python slice `values[start : start + page_length]` (negative indexes count from the end).
pub fn py_slice<T>(values: Vec<T>, start: i64, page_length: i64) -> Vec<T> {
    let len = values.len() as i64;
    let norm = |i: i64| -> i64 { if i < 0 { (i + len).max(0) } else { i.min(len) } };
    let from = norm(start);
    let to = norm(start.saturating_add(page_length));
    if to <= from {
        return Vec::new();
    }
    values
        .into_iter()
        .skip(from as usize)
        .take((to - from) as usize)
        .collect()
}

/// `get_std_fields_list(meta, key)`: `name`, `title_field` (DocType attribute), `key`, then `search_fields`
/// (`split(",")` + `strip()`, without duplicates; empty segments are included, as upstream).
pub fn get_std_fields_list(meta: &DocMeta, key: &str) -> Vec<String> {
    let mut sflist = vec!["name".to_owned()];
    if let Some(t) = meta.get_str("title_field").filter(|t| !t.is_empty())
        && !sflist.iter().any(|f| f == t)
    {
        sflist.push(t.to_owned());
    }
    if !sflist.iter().any(|f| f == key) {
        sflist.push(key.to_owned());
    }
    if let Some(sf) = meta.get_str("search_fields").filter(|s| !s.is_empty()) {
        for d in sf.split(',') {
            let d = karat_core::pystr::py_strip(d);
            if !sflist.iter().any(|f| f == d) {
                sflist.push(d.to_owned());
            }
        }
    }
    sflist
}

/// `", ".join(unique(cstr(part) for part in parts if part))`.
pub fn to_string(parts: &[Cell], translated: Option<&Translator>) -> String {
    let mut seen: Vec<String> = Vec::new();
    for p in parts.iter().filter(|p| p.truthy()) {
        let s = match translated {
            Some(t) => t.tr(&p.cstr()),
            None => p.cstr(),
        };
        if !seen.contains(&s) {
            seen.push(s);
        }
    }
    seen.join(", ")
}

/// `build_for_autosuggest(res, doctype)` for list rows (`as_dict=False`). `translated` = `Some(_())` for a
/// `translated_doctype` DocType (the label and the description parts are translated).
pub fn build_for_autosuggest(
    rows: Vec<Vec<Cell>>,
    show_title_field_in_link: bool,
    translated: Option<&Translator>,
) -> Vec<Json> {
    let tr_cell = |c: &Cell| match translated {
        Some(t) => t.tr_cell(c),
        None => c.clone(),
    };
    let mut results = Vec::with_capacity(rows.len());
    for mut item in rows {
        let mut row = Map::new();
        if show_title_field_in_link {
            if item.len() == 1 {
                let first = item[0].clone();
                item.push(first);
            }
            let Some(label) = item.get(1).map(tr_cell) else {
                // `item[1]` on an empty row: IndexError upstream; the default query always gives `name`.
                continue;
            };
            item[1] = item[0].clone();
            if item.len() >= 3 && item[2].py_eq(&label) {
                item.remove(2);
            }
            row.insert("value".into(), item[0].value.to_json());
            row.insert(
                "description".into(),
                Json::String(to_string(&item[1..], translated)),
            );
            if label.truthy() {
                row.insert("label".into(), label.value.to_json());
            }
        } else {
            let Some(first) = item.first() else {
                continue;
            };
            row.insert("value".into(), first.value.to_json());
            row.insert(
                "description".into(),
                Json::String(to_string(&item[1..], translated)),
            );
            row.insert("label".into(), tr_cell(first).value.to_json());
        }
        results.push(Json::Object(row));
    }
    results
}

/// `frappe.db.escape(s)` without the outer quotes: `pymysql.converters.escape_string`, then `` ` `` becomes `` \`
/// ``.
pub fn mysqldb_escape_inner(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    for c in s.chars() {
        match c {
            '\0' => out.push_str("\\0"),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\u{1a}' => out.push_str("\\Z"),
            '"' => out.push_str("\\\""),
            '\'' => out.push_str("\\'"),
            '`' => out.push_str("\\`"),
            c => out.push(c),
        }
    }
    out
}

/// The `LOCATE` argument for relevance: `frappe.db.escape((txt or "").replace("%", "").replace("@", ""))` (quoted;
/// the qb function parser removes the outer quotes and uses the content as a literal).
pub fn relevance_needle(txt: &str) -> String {
    let cleaned: String = txt.chars().filter(|c| *c != '%' && *c != '@').collect();
    format!("'{}'", mysqldb_escape_inner(&cleaned))
}

/// `IndexError: list index out of range`.
fn index_error() -> FrappeError {
    FrappeError::new(ExcType::IndexError, "list index out of range")
}

/// `make_filter_tuple(doctype, key, value)`: list/tuple -> `[doctype, key, value[0], value[1]]`, otherwise
/// `[doctype, key, "=", value]`.
pub fn make_filter_tuple(doctype: &str, key: &str, value: &Json) -> FrappeResult<Json> {
    match value {
        Json::Array(items) => {
            let (Some(op), Some(v)) = (items.first(), items.get(1)) else {
                return Err(index_error());
            };
            Ok(Json::Array(vec![
                Json::String(doctype.to_owned()),
                Json::String(key.to_owned()),
                op.clone(),
                v.clone(),
            ]))
        }
        other => Ok(Json::Array(vec![
            Json::String(doctype.to_owned()),
            Json::String(key.to_owned()),
            Json::String("=".into()),
            other.clone(),
        ])),
    }
}

/// `frappe/model/db_query.py:get_order_by(doctype, meta)`.
pub fn get_order_by(meta: &DocMeta) -> FrappeResult<String> {
    let sort_field = meta.get_str("sort_field").unwrap_or_default();
    if !sort_field.is_empty() && sort_field.contains(',') {
        let mut parts = Vec::new();
        for f in sort_field.split(',') {
            // `f.split(maxsplit=2)`: empty segments are skipped (`if f_split`), a single word -> IndexError.
            let words: Vec<&str> = f.split_whitespace().collect();
            if words.is_empty() {
                continue;
            }
            let Some(dir) = words.get(1) else {
                return Err(index_error());
            };
            // maxsplit=2: the second word is whole if there are only two words; the third word and later are dropped.
            parts.push(format!("{} {}", words[0], dir));
        }
        return Ok(parts.join(", "));
    }
    let field = if sort_field.is_empty() {
        "creation"
    } else {
        sort_field
    };
    let order = match meta.get_str("sort_order") {
        Some(o) if !sort_field.is_empty() && !o.is_empty() => o,
        _ => "desc",
    };
    Ok(format!("{field} {order}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &str) -> Cell {
        Cell::plain(Value::Str(v.into()))
    }

    #[test]
    fn needle_like_mysqldb_escape() {
        assert_eq!(relevance_needle("Alpha"), "'Alpha'");
        assert_eq!(relevance_needle("it's"), "'it\\'s'");
        assert_eq!(relevance_needle("a\\b"), "'a\\\\b'");
        assert_eq!(relevance_needle("q\"t"), "'q\\\"t'");
        assert_eq!(relevance_needle("50%@x"), "'50x'");
        assert_eq!(relevance_needle("a`b\n\r\0\u{1a}"), "'a\\`b\\n\\r\\0\\Z'");
    }

    /// Golden `str.casefold()` Python 3.10 (`python3 -c 'print(repr(s.casefold()))'`).
    #[test]
    fn casefold_like_python() {
        let cases = [
            ("Alpha", "alpha"),
            ("STRASSE Straße ẞ", "strasse strasse ss"),
            ("ΣΑΣ ς σ", "σασ σ σ"),
            ("ﬁle ﬀ", "file ff"),
            ("İstanbul", "i\u{307}stanbul"),
            ("ſ K Å µ", "s k å μ"),
            ("Ꭰꭰᏸ", "ᎠᎠᏰ"),
            ("\u{149} \u{1f0}", "\u{2bc}n j\u{30c}"),
            ("ᾈ", "ἀι"),
            ("Àlpha ÉÈ", "àlpha éè"),
        ];
        for (input, want) in cases {
            assert_eq!(casefold(input), want, "{input}");
        }
    }

    #[test]
    fn relevance_stable_prefix_first() {
        // `txt=Alpha&page_length=2` (list.md 6 pitfall 2): the SQL page is then sorted again.
        let mut rows = vec!["kt-m2-004", "Alpha-2", "kt-simple-seed-1", "alpha"];
        let id = Translator::identity();
        sort_by_relevance(&mut rows, "alpha", &id, |r| (*r).to_owned());
        assert_eq!(rows, ["Alpha-2", "alpha", "kt-m2-004", "kt-simple-seed-1"]);
        assert_eq!(
            relevance_key("Straße", "STRASS", &id),
            (false, "Straße".into())
        );
        // `_(name)` also decides the prefix and becomes the sort key (CLDR country names of `en`).
        let tr = Translator::from_pairs(&[("Virgin Islands, British", "British Virgin Islands")]);
        let mut rows = vec!["Cayman Islands", "Virgin Islands, British", "Bouvet Island"];
        sort_by_relevance(&mut rows, "br", &tr, |r| (*r).to_owned());
        assert_eq!(
            rows,
            ["Virgin Islands, British", "Bouvet Island", "Cayman Islands"]
        );
        sort_by_relevance(&mut rows, "", &tr, |r| (*r).to_owned());
        assert_eq!(
            rows,
            ["Bouvet Island", "Virgin Islands, British", "Cayman Islands"]
        );
    }

    #[test]
    fn ignorecase_matcher_equals_python() {
        // Golden `bool(re.search(f"{re.escape(t)}.*", x, re.IGNORECASE))` from the oracle's Python 3.14.8.
        let cases: &[(&str, &str, bool)] = &[
            ("i", "\u{130}", true),
            ("i", "\u{131}", true),
            ("I", "\u{131}", true),
            ("\u{131}", "I", true),
            ("\u{130}", "i", true),
            ("\u{130}", "\u{131}", true),
            ("\u{131}", "\u{130}", true),
            ("ss", "\u{df}", false),
            ("\u{df}", "\u{1e9e}", true),
            ("\u{1e9e}", "\u{df}", true),
            ("\u{df}", "SS", false),
            ("\u{fb00}", "FF", false),
            ("FF", "\u{fb00}", false),
            ("\u{3c3}", "\u{3c2}", true),
            ("\u{3a3}", "\u{3c2}", true),
            ("\u{3c2}", "\u{3a3}", true),
            ("\u{b5}", "\u{39c}", true),
            ("\u{3bc}", "\u{b5}", true),
            ("\u{1c5}", "\u{1c6}", true),
            ("\u{1c6}", "\u{1c4}", true),
            ("\u{1c4}", "\u{1c5}", true),
            ("\u{3b8}", "\u{3d1}", true),
            ("\u{3d1}", "\u{398}", true),
            ("s", "\u{17f}", true),
            ("\u{17f}", "S", true),
            ("k", "\u{212a}", true),
            ("\u{212a}", "K", true),
            ("\u{390}", "\u{1fd3}", true),
            ("\u{1fd3}", "\u{390}", true),
            ("\u{1fb3}", "\u{1fbc}", true),
            ("\u{1fbc}", "\u{1fb3}", true),
            ("\u{1fb3}", "\u{391}\u{399}", false),
            ("\u{345}", "\u{399}", true),
            ("\u{3b9}", "\u{1fbe}", true),
            ("\u{432}", "\u{1c80}", true),
            ("\u{1c80}", "\u{412}", true),
            ("\u{fb05}", "\u{fb06}", true),
            ("\u{a64b}", "\u{1c88}", true),
            ("\u{277}", "\u{a7dd}", false),
            ("\u{a7dd}", "\u{277}", false),
            ("user", "Desk User", true),
            ("a.b", "axb", false),
            ("", "", true),
            ("ROLE", "system manager role", true),
            ("x", "", false),
            ("Istanbul", "\u{130}STANBUL", true),
            ("istanbul", "\u{131}stanbul", true),
        ];
        for (t, x, want) in cases {
            assert_eq!(
                TranslatedMatcher::new(t).is_match(x),
                *want,
                "{t:?} vs {x:?}"
            );
        }
    }

    #[test]
    fn python_slice() {
        let v: Vec<i32> = (0..10).collect();
        assert_eq!(py_slice(v.clone(), 2, 3), [2, 3, 4]);
        assert_eq!(py_slice(v.clone(), 8, 10), [8, 9]);
        assert_eq!(py_slice(v.clone(), -3, 2), [7, 8]);
        assert_eq!(py_slice(v.clone(), -3, 10), Vec::<i32>::new());
        assert_eq!(py_slice(v, 20, 5), Vec::<i32>::new());
    }

    #[test]
    fn autosuggest_shape() {
        // KT Titled: `[name, label, title]`.
        let rows = vec![vec![s("kt-titled-2"), s("Titled Two"), s("Titled Two")]];
        let out = build_for_autosuggest(rows, true, None);
        assert_eq!(
            out[0],
            serde_json::json!({"value": "kt-titled-2", "description": "kt-titled-2", "label": "Titled Two"})
        );
        // Length 1 is doubled; an empty label is not written.
        let out = build_for_autosuggest(vec![vec![s("x")]], true, None);
        assert_eq!(
            out[0],
            serde_json::json!({"value": "x", "description": "x", "label": "x"})
        );
        let out = build_for_autosuggest(
            vec![vec![s("y"), Cell::plain(Value::Null), s("t")]],
            true,
            None,
        );
        assert_eq!(
            out[0],
            serde_json::json!({"value": "y", "description": "y, t"})
        );
        // Falsy values and duplicates are dropped, numbers go through `cstr`.
        let rows = vec![vec![
            s("kt-1"),
            s("Xi"),
            Cell::plain(Value::Int(-5)),
            Cell::plain(Value::Int(0)),
            s(""),
            s("Xi"),
            s("Closed"),
        ]];
        let out = build_for_autosuggest(rows, false, None);
        assert_eq!(
            out[0],
            serde_json::json!({"value": "kt-1", "description": "Xi, -5, Closed", "label": "kt-1"})
        );
        // A `translated_doctype` DocType: the label and description parts go through `_()`; value stays.
        let tr = Translator::from_pairs(&[
            ("Virgin Islands, British", "British Virgin Islands"),
            ("Xi", "Ksi"),
        ]);
        let rows = vec![vec![s("Virgin Islands, British"), s("Xi"), s("Ksi")]];
        let out = build_for_autosuggest(rows.clone(), false, Some(&tr));
        assert_eq!(
            out[0],
            serde_json::json!({"value": "Virgin Islands, British", "description": "Ksi", "label": "British Virgin Islands"})
        );
        let out = build_for_autosuggest(rows, true, Some(&tr));
        assert_eq!(
            out[0],
            serde_json::json!({"value": "Virgin Islands, British", "description": "British Virgin Islands", "label": "Ksi"})
        );
    }

    #[test]
    fn decimal_like_python() {
        assert_eq!(decimal_str(1000.5, 9), "1000.500000000");
        assert_eq!(decimal_str(-5.0, 9), "-5.000000000");
        assert_eq!(decimal_str(0.0, 9), "0E-9");
        assert_eq!(decimal_str(0.000001, 9), "0.000001000");
        assert_eq!(decimal_str(0.0000001, 9), "1.00E-7");
        assert_eq!(decimal_str(1e-9, 9), "1E-9");
        let c = Cell {
            value: Value::Float(0.0),
            decimal: true,
        };
        assert!(!c.truthy());
    }

    #[test]
    fn filter_tuple_and_order_by() {
        assert_eq!(
            make_filter_tuple("KT Simple", "status", &serde_json::json!(["!=", "Open", 3]))
                .unwrap(),
            serde_json::json!(["KT Simple", "status", "!=", "Open"])
        );
        assert_eq!(
            make_filter_tuple("KT Simple", "qty", &serde_json::json!(2)).unwrap(),
            serde_json::json!(["KT Simple", "qty", "=", 2])
        );
        assert!(make_filter_tuple("KT Simple", "qty", &serde_json::json!(["="])).is_err());
        let mut meta = DocMeta::new("KT Simple");
        assert_eq!(get_order_by(&meta).unwrap(), "creation desc");
        meta.set_attr("sort_field", Value::Str("posting_dt".into()));
        meta.set_attr("sort_order", Value::Str("ASC".into()));
        assert_eq!(get_order_by(&meta).unwrap(), "posting_dt ASC");
        meta.set_attr("sort_field", Value::Str("idx desc, creation asc".into()));
        assert_eq!(get_order_by(&meta).unwrap(), "idx desc, creation asc");
        meta.set_attr("sort_field", Value::Str("idx, creation asc".into()));
        assert!(get_order_by(&meta).is_err());
    }

    #[test]
    fn std_fields() {
        let mut meta = DocMeta::new("KT Simple");
        meta.set_attr("title_field", Value::Str("title".into()));
        meta.set_attr("search_fields", Value::Str("title,status".into()));
        assert_eq!(
            get_std_fields_list(&meta, "name"),
            ["name", "title", "status"]
        );
        assert_eq!(
            get_std_fields_list(&meta, "qty"),
            ["name", "title", "qty", "status"]
        );
    }
}
