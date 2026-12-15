//! Data terbangkit (`scripts/gen-zxcvbn-data.sh`, sha256 di `data/SHA256SUMS`): `frequency_lists.py`,
//! `adjacency_graphs.py`, tabel `str.isdecimal`/`str.isspace` CPython (`unicode.json`), dan casing CPython
//! (`unicode_case.json`: `islower`, `isupper`, `Case_Ignorable`, `Cased`, pemetaan `lower()`; G1D-1). Dimuat sekali per
//! proses.

use serde_json::Value as Json;
use std::collections::HashMap;
use std::sync::OnceLock;

const FREQUENCY_LISTS: &str = include_str!("../data/frequency_lists.json");
const ADJACENCY_GRAPHS: &str = include_str!("../data/adjacency_graphs.json");
const UNICODE: &str = include_str!("../data/unicode.json");
const UNICODE_CASE: &str = include_str!("../data/unicode_case.json");

/// Urutan `matching.RANKED_DICTIONARIES` (urutan `FREQUENCY_LISTS`; `user_inputs` disisip terakhir oleh `zxcvbn()`).
pub(crate) const DICT_NAMES: [&str; 6] = [
    "passwords",
    "english_wikipedia",
    "female_names",
    "surnames",
    "us_tv_and_film",
    "male_names",
];
pub(crate) const USER_INPUTS: &str = "user_inputs";

/// Urutan `matching.GRAPHS`.
pub(crate) const GRAPH_NAMES: [&str; 4] = ["qwerty", "dvorak", "keypad", "mac_keypad"];

/// Satu graf ketetanggaan: karakter -> tetangga per arah (`None` = tepi papan).
pub(crate) type Graph = HashMap<char, Vec<Option<Vec<char>>>>;

pub(crate) struct Data {
    /// Kata (huruf kecil) -> (indeks [`DICT_NAMES`], rank) berurutan kamus.
    pub(crate) freq: HashMap<String, Vec<(u8, u32)>>,
    pub(crate) max_word_len: usize,
    pub(crate) graphs: Vec<Graph>,
    /// `scoring.py:KEYBOARD_AVERAGE_DEGREE`, `KEYPAD_AVERAGE_DEGREE`.
    pub(crate) keyboard_average_degree: f64,
    pub(crate) keypad_average_degree: f64,
    /// `scoring.py:KEYBOARD_STARTING_POSITIONS`, `KEYPAD_STARTING_POSITIONS`.
    pub(crate) keyboard_starting_positions: i64,
    pub(crate) keypad_starting_positions: i64,
    /// Rentang `(awal, akhir, nilai awal)` `str.isdecimal`.
    pub(crate) decimal: Vec<(u32, u32, u32)>,
    /// Code point `str.isspace`.
    pub(crate) space: Vec<u32>,
    /// Casing CPython Python oracle (`unicode_case.json`, G1D-1).
    pub(crate) case: CaseTables,
}

/// Tabel casing CPython (`Objects/unicodectype.c`, `Objects/unicodeobject.c:lower_ucs4`/`handle_capital_sigma`) dari
/// `unicodedata` Python oracle; rentang `(awal, akhir)` inklusif, terurut.
pub(crate) struct CaseTables {
    /// `str.islower()` satu karakter (`Py_UNICODE_ISLOWER`).
    pub(crate) lower: Vec<(u32, u32)>,
    /// `str.isupper()` satu karakter (`Py_UNICODE_ISUPPER`).
    pub(crate) upper: Vec<(u32, u32)>,
    /// `_PyUnicode_IsCaseIgnorable`.
    pub(crate) case_ignorable: Vec<(u32, u32)>,
    /// `_PyUnicode_IsCased` untuk karakter yang tidak case-ignorable (hanya itu yang dibaca `handle_capital_sigma`).
    pub(crate) cased: Vec<(u32, u32)>,
    /// `_PyUnicode_ToLowerFull(c)` yang berbeda dari `c` (tanpa U+03A3, yang bergantung konteks).
    pub(crate) lower_map: HashMap<char, Vec<char>>,
}

/// Anggota rentang terurut `(awal, akhir)`.
pub(crate) fn in_ranges(ranges: &[(u32, u32)], c: char) -> bool {
    let cp = c as u32;
    let idx = ranges.partition_point(|&(start, _)| start <= cp);
    idx.checked_sub(1)
        .and_then(|i| ranges.get(i))
        .is_some_and(|&(start, end)| cp >= start && cp <= end)
}

/// Rentang `[[awal, akhir], ...]` dari `obj[key]`.
fn ranges(name: &str, obj: &Json, key: &str) -> Result<Vec<(u32, u32)>, String> {
    let mut out = obj
        .get(key)
        .and_then(Json::as_array)
        .ok_or_else(|| format!("{name} tanpa {key}"))?
        .iter()
        .map(|r| {
            let n = |i: usize| r.get(i).and_then(Json::as_u64).map(|v| v as u32);
            match (n(0), n(1)) {
                (Some(a), Some(b)) if a <= b => Ok((a, b)),
                _ => Err(format!("{name}: rentang {key} tidak sah: {r}")),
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
        .ok_or("unicode_case.json tanpa lower_map")?
    {
        let cp = e.get(0).and_then(Json::as_u64).map(|v| v as u32);
        let mapped = e.get(1).and_then(Json::as_str);
        match (cp.and_then(char::from_u32), mapped) {
            (Some(c), Some(m)) => {
                lower_map.insert(c, m.chars().collect());
            }
            _ => return Err(format!("{NAME}: lower_map tidak sah: {e}")),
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

fn parse(name: &str, text: &str) -> Result<Json, String> {
    serde_json::from_str(text).map_err(|e| format!("data {name}: {e}"))
}

fn load() -> Result<Data, String> {
    let freq_json = parse("frequency_lists.json", FREQUENCY_LISTS)?;
    let lists = freq_json
        .as_object()
        .ok_or("frequency_lists.json bukan objek")?;
    let mut freq: HashMap<String, Vec<(u8, u32)>> = HashMap::with_capacity(100_000);
    let mut max_word_len = 0;
    for (idx, name) in DICT_NAMES.iter().enumerate() {
        let text = lists
            .get(*name)
            .and_then(Json::as_str)
            .ok_or_else(|| format!("frequency_lists.json tanpa daftar {name}"))?;
        // `build_ranked_dict`: `{word: idx for idx, word in enumerate(lst, 1)}` (kata ganda: rank terakhir).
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
            .ok_or_else(|| format!("adjacency_graphs.json tanpa graf {name}"))?;
        let mut graph = Graph::new();
        for (key, adj) in g {
            let mut chars = key.chars();
            let (Some(k), None) = (chars.next(), chars.next()) else {
                return Err(format!("graf {name}: key bukan satu karakter: {key:?}"));
            };
            let list = adj
                .as_array()
                .ok_or_else(|| format!("graf {name}: tetangga {key:?} bukan list"))?
                .iter()
                .map(|a| a.as_str().map(|s| s.chars().collect()))
                .collect();
            graph.insert(k, list);
        }
        graphs.push(graph);
    }
    // `calc_average_degree`: `average += len([n for n in neighbors if n])`, lalu `/= float(len(graph.items()))`.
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
        .ok_or("unicode.json tanpa decimal")?
        .iter()
        .map(|r| {
            let n = |i: usize| r.get(i).and_then(Json::as_u64).map(|v| v as u32);
            match (n(0), n(1), n(2)) {
                (Some(a), Some(b), Some(v)) => Ok((a, b, v)),
                _ => Err(format!("unicode.json: rentang decimal tidak sah: {r}")),
            }
        })
        .collect::<Result<Vec<_>, String>>()?;
    let mut space = uni
        .get("space")
        .and_then(Json::as_array)
        .ok_or("unicode.json tanpa space")?
        .iter()
        .map(|v| {
            v.as_u64()
                .map(|x| x as u32)
                .ok_or("unicode.json: space bukan angka")
        })
        .collect::<Result<Vec<_>, _>>()?;
    space.sort_unstable();
    let case = case_tables()?;
    let (Some(qwerty), Some(keypad)) = (graphs.first(), graphs.get(2)) else {
        return Err("graf qwerty/keypad tidak ada".into());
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

    /// Konstanta modul `scoring.py` dari Python oracle: `KEYBOARD_AVERAGE_DEGREE` 4.595744680851064,
    /// `KEYPAD_AVERAGE_DEGREE` 5.066666666666666, posisi awal 94 dan 15.
    #[test]
    fn konstanta_graf() {
        let d = data().unwrap();
        assert_eq!(d.keyboard_average_degree, 4.595744680851064);
        assert_eq!(d.keypad_average_degree, 5.066666666666666);
        assert_eq!(d.keyboard_starting_positions, 94);
        assert_eq!(d.keypad_starting_positions, 15);
        assert_eq!(d.freq.get("password"), Some(&vec![(0, 2)]));
        assert_eq!(d.max_word_len, 23);
    }
}
