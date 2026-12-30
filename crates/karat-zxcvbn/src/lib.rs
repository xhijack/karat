//! Port of zxcvbn-python 4.5.0 (`zxcvbn/__init__.py:zxcvbn`, `matching.py`, `scoring.py`, `time_estimates.py`,
//! `feedback.py`; MIT, Copyright (c) 2012-2016 Dan Wheeler and Dropbox, Inc., Python port by Daniel Wolf) for Frappe's
//! password policy (`frappe/utils/password_strength.py:test_password_strength`, FR-AUTH-6, M5-D14).
//!
//! The output is equivalent to the upstream Python dict, including the number types visible in JSON ([`pyval::Num`]:
//! unbounded `int`, `float`, `decimal.Decimal` of precision 28 with `ROUND_HALF_EVEN`), `REFERENCE_YEAR` 2017, and the
//! upstream failures visible from outside ([`ZxcvbnError::Python`]: `IndexError` for an empty password, `ValueError`
//! from `date_match` for five/six digits followed by `\n`). The `frequency_lists`/`adjacency_graphs` data is generated
//! from the oracle's Python by `scripts/gen-zxcvbn-data.sh` (`data/SHA256SUMS`); golden vectors are in
//! `tests/data/golden.jsonl` (`tests/golden.rs`).
//!
//! Contract (`docs/m5/interfaces.md` part 6): [`zxcvbn`], [`Strength`], [`Strength::to_python_json`].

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

/// The `max_length` that Frappe uses (`password_strength.py:test_password_strength`: `zxcvbn(password, user_inputs,
/// max_length=128)` after cutting to 128 characters).
pub const MAX_LENGTH: usize = 128;

/// Failures of `zxcvbn()`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ZxcvbnError {
    /// Python exception that upstream also raises for the same input (`exc_type: message`).
    #[error("{exc_type}: {message}")]
    Python {
        exc_type: &'static str,
        message: String,
    },
    /// Broken generated data or an internal invariant (a Karat bug, not upstream behaviour).
    #[error("karat-zxcvbn: {0}")]
    Internal(String),
}

/// Result of `zxcvbn()` (the upstream dict without the key `password`).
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
    /// zxcvbn's `feedback.get_feedback(score, sequence)` (not Frappe's version).
    pub feedback: Feedback,
}

/// `zxcvbn(password, user_inputs, max_length=128)`.
///
/// `user_inputs` is already `str` (the caller applies `str(arg)` to values that are not str, e.g. `None` ->
/// `"None"`); here it goes through `lower()` and becomes the dictionary `user_inputs` (duplicate word: the last rank).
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
    let cx = matching::Cx::new(data, data::sorted_words(data), user_inputs);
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
    /// Resulting Python dict (upstream key order after `result.pop("password")`): `guesses`, `guesses_log10`,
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

    /// The Python dict form as JSON (`json_handler`: Decimal -> float, `re.Match` -> text). An int outside 64 bits
    /// becomes a float; response paths that must be byte-equal use [`Strength::to_py_value`] and
    /// [`PyValue::has_big_int`]/[`PyValue::dumps`] (the `json.dumps` fallback of `utils/data.py:orjson_dumps`).
    pub fn to_python_json(&self) -> serde_json::Value {
        self.to_py_value().to_json()
    }
}

/// `scoring.py:START_UPPER.match(token)` (`^[A-Z][^A-Z]+$`), also used by `frappe/utils/password_strength.py`.
pub fn start_upper_match(token: &str) -> bool {
    pystr::start_upper(&token.chars().collect::<Vec<_>>())
}

/// `scoring.py:ALL_UPPER.match(token)` (`^[^a-z]+$`), also used by `frappe/utils/password_strength.py`.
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

/// Dict of one match (key order = upstream insertion order: the maker of the match, then `estimate_guesses`).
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

/// `frappe/utils/data.py:format_timedelta` for `calc_time` (`json_handler` timedelta): `H:MM:SS[.ffffff]`, seconds as a
/// float formatted with `format(x, "02")`.
pub fn format_timedelta(d: Duration) -> String {
    // timedelta has microsecond precision; total_seconds() = microseconds / 10**6.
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
