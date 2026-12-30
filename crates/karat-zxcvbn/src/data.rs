//! Generated data (`scripts/gen-zxcvbn-data.sh`, sha256 in `data/SHA256SUMS`): `frequency_lists.py`,
//! `adjacency_graphs.py`, the CPython tables `str.isdecimal`/`str.isspace` (`unicode.json`), and CPython casing
//! (`unicode_case.json`: `islower`, `isupper`, `Case_Ignorable`, `Cased`, the `lower()` mapping; G1D-1). Loaded once
//! per process.

use serde_json::Value as Json;
use std::collections::HashMap;
use std::sync::OnceLock;

const FREQUENCY_LISTS: &str = include_str!("../data/frequency_lists.json");
const ADJACENCY_GRAPHS: &str = include_str!("../data/adjacency_graphs.json");
const UNICODE: &str = include_str!("../data/unicode.json");
const UNICODE_CASE: &str = include_str!("../data/unicode_case.json");

/// Order of `matching.RANKED_DICTIONARIES` (`FREQUENCY_LISTS` order; `zxcvbn()` inserts `user_inputs` last).
pub(crate) const DICT_NAMES: [&str; 6] = [
    "passwords",
    "english_wikipedia",
    "female_names",
    "surnames",
    "us_tv_and_film",
    "male_names",
];
pub(crate) const USER_INPUTS: &str = "user_inputs";

/// Order of `matching.GRAPHS`.
pub(crate) const GRAPH_NAMES: [&str; 4] = ["qwerty", "dvorak", "keypad", "mac_keypad"];

/// One adjacency graph: character -> neighbour per direction (`None` = edge of the keyboard).
pub(crate) type Graph = HashMap<char, Vec<Option<Vec<char>>>>;

pub(crate) struct Data {
    /// Word (lower case) -> (index in [`DICT_NAMES`], rank) in dictionary order.
    pub(crate) freq: HashMap<String, Vec<(u8, u32)>>,
    pub(crate) max_word_len: usize,
    pub(crate) graphs: Vec<Graph>,
    /// `scoring.py:KEYBOARD_AVERAGE_DEGREE`, `KEYPAD_AVERAGE_DEGREE`.
    pub(crate) keyboard_average_degree: f64,
    pub(crate) keypad_average_degree: f64,
    /// `scoring.py:KEYBOARD_STARTING_POSITIONS`, `KEYPAD_STARTING_POSITIONS`.
    pub(crate) keyboard_starting_positions: i64,
    pub(crate) keypad_starting_positions: i64,
    /// Ranges `(start, end, start value)` of `str.isdecimal`.
    pub(crate) decimal: Vec<(u32, u32, u32)>,
    /// Code point `str.isspace`.
    pub(crate) space: Vec<u32>,
    /// Casing CPython Python oracle (`unicode_case.json`, G1D-1).
    pub(crate) case: CaseTables,
}

/// CPython casing tables (`Objects/unicodectype.c`, `Objects/unicodeobject.c:lower_ucs4`/`handle_capital_sigma`) from
/// the `unicodedata` of the oracle's Python; ranges `(start, end)` inclusive, sorted.
pub(crate) struct CaseTables {
    /// `str.islower()` of one character (`Py_UNICODE_ISLOWER`).
    pub(crate) lower: Vec<(u32, u32)>,
    /// `str.isupper()` of one character (`Py_UNICODE_ISUPPER`).
    pub(crate) upper: Vec<(u32, u32)>,
    /// `_PyUnicode_IsCaseIgnorable`.
    pub(crate) case_ignorable: Vec<(u32, u32)>,
    /// `_PyUnicode_IsCased` for characters that are not case-ignorable (`handle_capital_sigma` only reads those).
    pub(crate) cased: Vec<(u32, u32)>,
    /// `_PyUnicode_ToLowerFull(c)` where it differs from `c` (without U+03A3, which depends on context).
    pub(crate) lower_map: HashMap<char, Vec<char>>,
}

/// Membership in the sorted ranges `(start, end)`.
pub(crate) fn in_ranges(ranges: &[(u32, u32)], c: char) -> bool {
    let cp = c as u32;
    let idx = ranges.partition_point(|&(start, _)| start <= cp);
    idx.checked_sub(1)
        .and_then(|i| ranges.get(i))
        .is_some_and(|&(start, end)| cp >= start && cp <= end)
}

/// Ranges `[[start, end], ...]` from `obj[key]`.
fn ranges(name: &str, obj: &Json, key: &str) -> Result<Vec<(u32, u32)>, String> {
    let mut out = obj
        .get(key)
        .and_then(Json::as_array)
        .ok_or_else(|| format!("{name} without {key}"))?
        .iter()
        .map(|r| {
            let n = |i: usize| r.get(i).and_then(Json::as_u64).map(|v| v as u32);
            match (n(0), n(1)) {
                (Some(a), Some(b)) if a <= b => Ok((a, b)),
                _ => Err(format!("{name}: invalid {key} range: {r}")),
            }
        })
        .collect::<Result<Vec<_>, String>>()?;
    out.sort_unstable();
    Ok(out)
}

fn case_tables() -> Result<CaseTables, String> {
    const NAME: &str = "unicode_case.json";
    let j = parse(NAME, UNICODE_CASE)?;
    let mut lower_map = HashMap::new();
    for e in j
        .get("lower_map")
        .and_then(Json::as_array)
        .ok_or("unicode_case.json without lower_map")?
    {
        let cp = e.get(0).and_then(Json::as_u64).map(|v| v as u32);
        let mapped = e.get(1).and_then(Json::as_str);
        match (cp.and_then(char::from_u32), mapped) {
            (Some(c), Some(m)) => {
                lower_map.insert(c, m.chars().collect());
            }
            _ => return Err(format!("{NAME}: invalid lower_map: {e}")),
        }
    }
    Ok(CaseTables {
        lower: ranges(NAME, &j, "lower")?,
        upper: ranges(NAME, &j, "upper")?,
        case_ignorable: ranges(NAME, &j, "case_ignorable")?,
        cased: ranges(NAME, &j, "cased")?,
        lower_map,
    })
}

static DATA: OnceLock<Result<Data, String>> = OnceLock::new();

pub(crate) fn data() -> Result<&'static Data, String> {
    DATA.get_or_init(load).as_ref().map_err(Clone::clone)
}

static SORTED: OnceLock<Vec<&'static str>> = OnceLock::new();

/// Words of [`Data::freq`] in byte order, to narrow the search per prefix (`matching.rs:l33t_match`).
pub(crate) fn sorted_words(data: &'static Data) -> &'static [&'static str] {
    SORTED.get_or_init(|| {
        let mut words: Vec<&str> = data.freq.keys().map(String::as_str).collect();
        words.sort_unstable();
        words
    })
}

fn parse(name: &str, text: &str) -> Result<Json, String> {
    serde_json::from_str(text).map_err(|e| format!("data {name}: {e}"))
}

fn load() -> Result<Data, String> {
    let freq_json = parse("frequency_lists.json", FREQUENCY_LISTS)?;
    let lists = freq_json
        .as_object()
        .ok_or("frequency_lists.json is not an object")?;
    let mut freq: HashMap<String, Vec<(u8, u32)>> = HashMap::with_capacity(100_000);
    let mut max_word_len = 0;
    for (idx, name) in DICT_NAMES.iter().enumerate() {
        let text = lists
            .get(*name)
            .and_then(Json::as_str)
            .ok_or_else(|| format!("frequency_lists.json without list {name}"))?;
        // `build_ranked_dict`: `{word: idx for idx, word in enumerate(lst, 1)}` (duplicate word: the last rank).
        for (rank, word) in text.split(',').enumerate() {
            max_word_len = max_word_len.max(word.chars().count());
            let entries = freq.entry(word.to_owned()).or_default();
            let rank = rank as u32 + 1;
            match entries.iter_mut().find(|(d, _)| usize::from(*d) == idx) {
                Some(e) => e.1 = rank,
                None => entries.push((idx as u8, rank)),
            }
        }
    }
    let graphs_json = parse("adjacency_graphs.json", ADJACENCY_GRAPHS)?;
    let mut graphs = Vec::new();
    for name in GRAPH_NAMES {
        let g = graphs_json
            .get(name)
            .and_then(Json::as_object)
            .ok_or_else(|| format!("adjacency_graphs.json without graph {name}"))?;
        let mut graph = Graph::new();
        for (key, adj) in g {
            let mut chars = key.chars();
            let (Some(k), None) = (chars.next(), chars.next()) else {
                return Err(format!("graph {name}: key is not one character: {key:?}"));
            };
            let list = adj
                .as_array()
                .ok_or_else(|| format!("graph {name}: the neighbors of {key:?} are not a list"))?
                .iter()
                .map(|a| a.as_str().map(|s| s.chars().collect()))
                .collect();
            graph.insert(k, list);
        }
        graphs.push(graph);
    }
    // `calc_average_degree`: `average += len([n for n in neighbors if n])`, then `/= float(len(graph.items()))`.
    let avg = |g: &Graph| {
        let total: usize = g
            .values()
            .map(|n| {
                n.iter()
                    .filter(|x| x.as_ref().is_some_and(|s| !s.is_empty()))
                    .count()
            })
            .sum();
        total as f64 / g.len() as f64
    };
    let uni = parse("unicode.json", UNICODE)?;
    let decimal = uni
        .get("decimal")
        .and_then(Json::as_array)
        .ok_or("unicode.json without decimal")?
        .iter()
        .map(|r| {
            let n = |i: usize| r.get(i).and_then(Json::as_u64).map(|v| v as u32);
            match (n(0), n(1), n(2)) {
                (Some(a), Some(b), Some(v)) => Ok((a, b, v)),
                _ => Err(format!("unicode.json: invalid decimal range: {r}")),
            }
        })
        .collect::<Result<Vec<_>, String>>()?;
    let mut space = uni
        .get("space")
        .and_then(Json::as_array)
        .ok_or("unicode.json without space")?
        .iter()
        .map(|v| {
            v.as_u64()
                .map(|x| x as u32)
                .ok_or("unicode.json: space is not a number")
        })
        .collect::<Result<Vec<_>, _>>()?;
    space.sort_unstable();
    let case = case_tables()?;
    let (Some(qwerty), Some(keypad)) = (graphs.first(), graphs.get(2)) else {
        return Err("the qwerty/keypad graph is missing".into());
    };
    Ok(Data {
        max_word_len,
        keyboard_average_degree: avg(qwerty),
        keypad_average_degree: avg(keypad),
        keyboard_starting_positions: qwerty.len() as i64,
        keypad_starting_positions: keypad.len() as i64,
        freq,
        graphs,
        decimal,
        space,
        case,
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    /// Module constants of `scoring.py` from the oracle's Python: `KEYBOARD_AVERAGE_DEGREE` 4.595744680851064,
    /// `KEYPAD_AVERAGE_DEGREE` 5.066666666666666, starting positions 94 and 15.
    #[test]
    fn graph_constants() {
        let d = data().unwrap();
        assert_eq!(d.keyboard_average_degree, 4.595744680851064);
        assert_eq!(d.keypad_average_degree, 5.066666666666666);
        assert_eq!(d.keyboard_starting_positions, 94);
        assert_eq!(d.keypad_starting_positions, 15);
        assert_eq!(d.freq.get("password"), Some(&vec![(0, 2)]));
        assert_eq!(d.max_word_len, 23);
    }
}
