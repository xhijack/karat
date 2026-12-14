//! Port zxcvbn-python 4.5.0 (`zxcvbn/__init__.py:zxcvbn`, `matching.py`, `scoring.py`, `time_estimates.py`,
//! `feedback.py`; MIT, Copyright (c) 2012-2016 Dan Wheeler and Dropbox, Inc., port Python Daniel Wolf) untuk
//! kebijakan password Frappe (`frappe/utils/password_strength.py:test_password_strength`, FR-AUTH-6, M5-D14).
//!
//! Keluaran setara dict Python upstream, termasuk tipe angka yang terlihat di JSON ([`pyval::Num`]: `int` tak
//! terbatas, `float`, `decimal.Decimal` presisi 28 dengan `ROUND_HALF_EVEN`), `REFERENCE_YEAR` 2017, dan
//! kegagalan upstream yang terlihat dari luar ([`ZxcvbnError::Python`]: `IndexError` untuk password kosong,
//! `ValueError` dari `date_match` untuk lima/enam digit diikuti `\n`). Data `frequency_lists`/`adjacency_graphs`
//! dibangkitkan dari Python oracle oleh `scripts/gen-zxcvbn-data.sh` (`data/SHA256SUMS`); vektor emas di
//! `tests/data/golden.jsonl` (`tests/golden.rs`).
//!
//! Kontrak (`docs/m5/interfaces.md` bagian 6): [`zxcvbn`], [`Strength`], [`Strength::to_python_json`].

mod data;
pub mod decimal;
mod feedback;
mod matching;
mod pystr;
pub mod pyval;
mod scoring;
mod time_estimates;

pub use feedback::Feedback;
pub use matching::{DATE_MAX_YEAR, DATE_MIN_YEAR, Dictionary, Kind, Match};
pub use pyval::{Num, PyValue, py_float_repr};
pub use scoring::REFERENCE_YEAR;
pub use time_estimates::SCENARIOS;

use decimal::Dec;
use std::time::{Duration, Instant};

/// `max_length` yang dipakai Frappe (`password_strength.py:test_password_strength`: `zxcvbn(password, user_inputs,
/// max_length=128)` sesudah memotong ke 128 karakter).
pub const MAX_LENGTH: usize = 128;

/// Kegagalan `zxcvbn()`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ZxcvbnError {
    /// Exception Python yang juga dilempar upstream untuk masukan yang sama (`exc_type: message`).
    #[error("{exc_type}: {message}")]
    Python {
        exc_type: &'static str,
        message: String,
    },
    /// Data terbangkit rusak atau invarian internal (bug Karat, bukan perilaku upstream).
    #[error("karat-zxcvbn: {0}")]
    Internal(String),
}

/// Hasil `zxcvbn()` (dict upstream tanpa key `password`).
#[derive(Clone, Debug, PartialEq)]
pub struct Strength {
    /// `result['guesses']` (Decimal; JSON float).
    pub guesses: Num,
    pub guesses_log10: f64,
    pub sequence: Vec<Match>,
    /// `result['calc_time']` (`datetime.now() - start`).
    pub calc_time: Duration,
    /// `crack_times_seconds` per [`SCENARIOS`] (Decimal).
    pub crack_times_seconds: [Dec; 4],
    pub crack_times_display: [String; 4],
    pub score: u8,
    /// `feedback.get_feedback(score, sequence)` zxcvbn (bukan versi Frappe).
    pub feedback: Feedback,
}

/// `zxcvbn(password, user_inputs, max_length=128)`.
///
/// `user_inputs` sudah berupa `str` (pemanggil menerapkan `str(arg)` untuk nilai bukan str, mis. `None` ->
/// `"None"`); di sini di-`lower()` lalu menjadi kamus `user_inputs` (kata ganda: rank terakhir).
pub fn zxcvbn(password: &str, user_inputs: &[String]) -> Result<Strength, ZxcvbnError> {
    let pw: Vec<char> = password.chars().collect();
    if pw.len() > MAX_LENGTH {
        return Err(ZxcvbnError::Python {
            exc_type: "ValueError",
            message: format!("Password exceeds max length of {MAX_LENGTH} characters."),
        });
    }
    let start = Instant::now();
    let data = data::data().map_err(ZxcvbnError::Internal)?;
    let sanitized: Vec<String> = user_inputs
        .iter()
        .map(|s| pystr::to_string(&data.lower(&s.chars().collect::<Vec<_>>())))
        .collect();
    let cx = matching::Cx::new(data, &sanitized);
    let matches = matching::omnimatch(&pw, &cx)?;
    let result = scoring::most_guessable_match_sequence(&pw, matches, false, data)?;
    let calc_time = start.elapsed();
    let (crack_times_seconds, crack_times_display, score) =
        time_estimates::estimate_attack_times(&result.guesses);
    let feedback = feedback::get_feedback(score, &result.sequence, data);
    Ok(Strength {
        guesses: result.guesses,
        guesses_log10: result.guesses_log10,
        sequence: result.sequence,
        calc_time,
        crack_times_seconds,
        crack_times_display,
        score,
        feedback,
    })
}

impl Strength {
    /// Dict Python hasil (urutan key upstream sesudah `result.pop("password")`): `guesses`, `guesses_log10`,
    /// `sequence`, `calc_time`, `crack_times_seconds`, `crack_times_display`, `score`, `feedback`.
    pub fn to_py_value(&self) -> PyValue {
        let s = |v: &str| PyValue::Str(v.to_owned());
        PyValue::Dict(vec![
            ("guesses".into(), self.guesses.to_py()),
            ("guesses_log10".into(), PyValue::Float(self.guesses_log10)),
            (
                "sequence".into(),
                PyValue::List(self.sequence.iter().map(match_py).collect()),
            ),
            ("calc_time".into(), s(&format_timedelta(self.calc_time))),
            (
                "crack_times_seconds".into(),
                PyValue::Dict(
                    SCENARIOS
                        .iter()
                        .zip(&self.crack_times_seconds)
                        .map(|((k, _), v)| ((*k).to_owned(), PyValue::Float(v.to_f64())))
                        .collect(),
                ),
            ),
            (
                "crack_times_display".into(),
                PyValue::Dict(
                    SCENARIOS
                        .iter()
                        .zip(&self.crack_times_display)
                        .map(|((k, _), v)| ((*k).to_owned(), s(v)))
                        .collect(),
                ),
            ),
            ("score".into(), PyValue::Int(i64::from(self.score))),
            ("feedback".into(), feedback_py(&self.feedback)),
        ])
    }

    /// Bentuk dict Python sebagai JSON (`json_handler`: Decimal -> float, `re.Match` -> teks). Int di luar 64-bit
    /// menjadi float; jalur respons yang harus setara byte memakai [`Strength::to_py_value`] dan
    /// [`PyValue::has_big_int`]/[`PyValue::dumps`] (fallback `json.dumps` `utils/data.py:orjson_dumps`).
    pub fn to_python_json(&self) -> serde_json::Value {
        self.to_py_value().to_json()
    }
}

/// `scoring.py:START_UPPER.match(token)` (`^[A-Z][^A-Z]+$`), dipakai juga `frappe/utils/password_strength.py`.
pub fn start_upper_match(token: &str) -> bool {
    pystr::start_upper(&token.chars().collect::<Vec<_>>())
}

/// `scoring.py:ALL_UPPER.match(token)` (`^[^a-z]+$`), dipakai juga `frappe/utils/password_strength.py`.
pub fn all_upper_match(token: &str) -> bool {
    pystr::all_upper(&token.chars().collect::<Vec<_>>())
}

/// `{'warning', 'suggestions'}`.
pub fn feedback_py(f: &Feedback) -> PyValue {
    PyValue::Dict(vec![
        ("warning".into(), PyValue::Str(f.warning.clone())),
        (
            "suggestions".into(),
            PyValue::List(
                f.suggestions
                    .iter()
                    .map(|s| PyValue::Str(s.clone()))
                    .collect(),
            ),
        ),
    ])
}

/// Dict satu match (urutan key = urutan sisip upstream: pembuat match, lalu `estimate_guesses`).
fn match_py(m: &Match) -> PyValue {
    let s = |v: &str| PyValue::Str(v.to_owned());
    let int = |v: i64| PyValue::Int(v);
    let mut d: Vec<(String, PyValue)> = Vec::new();
    let mut put = |k: &str, v: PyValue| d.push((k.to_owned(), v));
    match &m.kind {
        Kind::Bruteforce => {
            put("pattern", s("bruteforce"));
            put("token", s(&m.token));
            put("i", int(m.i as i64));
            put("j", int(m.j as i64));
        }
        Kind::Regex {
            regex_name,
            regex_match,
        } => {
            put("pattern", s("regex"));
            put("token", s(&m.token));
            put("i", int(m.i as i64));
            put("j", int(m.j as i64));
            put("regex_name", s(regex_name));
            put("regex_match", s(regex_match));
        }
        Kind::Date {
            separator,
            year,
            month,
            day,
        } => {
            put("pattern", s("date"));
            put("token", s(&m.token));
            put("i", int(m.i as i64));
            put("j", int(m.j as i64));
            put("separator", s(separator));
            put("year", int(*year));
            put("month", int(*month));
            put("day", int(*day));
        }
        kind => {
            put("pattern", s(m.pattern()));
            put("i", int(m.i as i64));
            put("j", int(m.j as i64));
            put("token", s(&m.token));
            match kind {
                Kind::Dictionary(dm) => {
                    put("matched_word", s(&dm.matched_word));
                    put("rank", int(dm.rank));
                    put("dictionary_name", s(dm.dictionary_name));
                    put("reversed", PyValue::Bool(dm.reversed));
                    put("l33t", PyValue::Bool(dm.l33t));
                    if let Some(sub) = &dm.sub {
                        put(
                            "sub",
                            PyValue::Dict(
                                sub.iter()
                                    .map(|(k, v)| (k.to_string(), PyValue::Str(v.to_string())))
                                    .collect(),
                            ),
                        );
                    }
                    if let Some(sd) = &dm.sub_display {
                        put("sub_display", s(sd));
                    }
                    if let Some(b) = dm.base_guesses {
                        put("base_guesses", int(b));
                    }
                    if let Some(u) = &dm.uppercase_variations {
                        put("uppercase_variations", u.to_py());
                    }
                    if let Some(l) = &dm.l33t_variations {
                        put("l33t_variations", l.to_py());
                    }
                }
                Kind::Spatial {
                    graph,
                    turns,
                    shifted_count,
                } => {
                    put("graph", s(graph));
                    put("turns", int(*turns));
                    put("shifted_count", int(*shifted_count));
                }
                Kind::Repeat {
                    base_token,
                    base_guesses,
                    base_matches,
                    repeat_count,
                } => {
                    put("base_token", s(base_token));
                    put("base_guesses", base_guesses.to_py());
                    put(
                        "base_matches",
                        PyValue::List(base_matches.iter().map(match_py).collect()),
                    );
                    put("repeat_count", PyValue::Float(*repeat_count));
                }
                Kind::Sequence {
                    sequence_name,
                    sequence_space,
                    ascending,
                } => {
                    put("sequence_name", s(sequence_name));
                    put("sequence_space", int(*sequence_space));
                    put("ascending", PyValue::Bool(*ascending));
                }
                _ => {}
            }
        }
    }
    if let Some(g) = &m.guesses {
        put("guesses", g.to_py());
    }
    if let Some(g) = m.guesses_log10 {
        put("guesses_log10", PyValue::Float(g));
    }
    PyValue::Dict(d)
}

/// `frappe/utils/data.py:format_timedelta` untuk `calc_time` (`json_handler` timedelta): `H:MM:SS[.ffffff]`, detik
/// float diformat `format(x, "02")`.
pub fn format_timedelta(d: Duration) -> String {
    // timedelta presisi mikrodetik; total_seconds() = mikrodetik / 10**6.
    let total = d.as_micros() as f64 / 1e6;
    let hours = (total / 3600.0).floor();
    let remainder = total - hours * 3600.0;
    let minutes = (remainder / 60.0).floor();
    let seconds = remainder - minutes * 60.0;
    let rounded = (seconds * 1e6).round() / 1e6;
    let int_seconds = seconds.trunc();
    let secs = if rounded == int_seconds {
        format!("{:02}", int_seconds as i64)
    } else {
        let r = py_float_repr(rounded);
        if r.len() < 2 { format!("{r:0>2}") } else { r }
    };
    format!("{}:{:02}:{secs}", hours as i64, minutes as i64)
}
