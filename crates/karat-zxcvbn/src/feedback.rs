//! Port `zxcvbn/feedback.py` (zxcvbn-python 4.5.0). `gettext` tanpa katalog = identitas. Frappe mengganti hasil ini
//! dengan `frappe/utils/password_strength.py:get_feedback` (crate `karat-auth`), tetapi `zxcvbn()` tetap
//! mengembalikannya.

use crate::data::Data;
use crate::matching::{Kind, Match};
use crate::pystr::{all_upper, start_upper};

/// `{'warning': ..., 'suggestions': [...]}`.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Feedback {
    pub warning: String,
    pub suggestions: Vec<String>,
}

fn fb(warning: &str, suggestions: &[&str]) -> Feedback {
    Feedback {
        warning: warning.into(),
        suggestions: suggestions.iter().map(|s| (*s).to_owned()).collect(),
    }
}

/// `get_feedback(score, sequence)`.
pub(crate) fn get_feedback(score: u8, sequence: &[Match], data: &Data) -> Feedback {
    if sequence.is_empty() {
        return fb(
            "",
            &[
                "Use a few words, avoid common phrases.",
                "No need for symbols, digits, or uppercase letters.",
            ],
        );
    }
    if score > 2 {
        return fb("", &[]);
    }
    let mut longest = &sequence[0];
    for m in &sequence[1..] {
        if m.token_len() > longest.token_len() {
            longest = m;
        }
    }
    let extra = "Add another word or two. Uncommon words are better.";
    match get_match_feedback(longest, sequence.len() == 1, data) {
        Some(mut f) => {
            f.suggestions.insert(0, extra.into());
            f
        }
        None => fb("", &[extra]),
    }
}

fn get_match_feedback(m: &Match, is_sole_match: bool, data: &Data) -> Option<Feedback> {
    match &m.kind {
        Kind::Dictionary(_) => Some(get_dictionary_match_feedback(m, is_sole_match, data)),
        Kind::Spatial { turns, .. } => Some(fb(
            if *turns == 1 {
                "Straight rows of keys are easy to guess."
            } else {
                "Short keyboard patterns are easy to guess."
            },
            &["Use a longer keyboard pattern with more turns."],
        )),
        Kind::Repeat { base_token, .. } => Some(fb(
            if base_token.chars().count() == 1 {
                "Repeats like \"aaa\" are easy to guess."
            } else {
                "Repeats like \"abcabcabc\" are only slightly harder to guess than \"abc\"."
            },
            &["Avoid repeated words and characters."],
        )),
        Kind::Sequence { .. } => Some(fb(
            "Sequences like \"abc\" or \"6543\" are easy to guess.",
            &["Avoid sequences."],
        )),
        Kind::Regex { regex_name, .. } => (*regex_name == "recent_year").then(|| {
            fb(
                "Recent years are easy to guess.",
                &[
                    "Avoid recent years.",
                    "Avoid years that are associated with you.",
                ],
            )
        }),
        Kind::Date { .. } => Some(fb(
            "Dates are often easy to guess.",
            &["Avoid dates and years that are associated with you."],
        )),
        Kind::Bruteforce => None,
    }
}

fn get_dictionary_match_feedback(m: &Match, is_sole_match: bool, data: &Data) -> Feedback {
    let Kind::Dictionary(d) = &m.kind else {
        return Feedback::default();
    };
    let mut warning = "";
    match d.dictionary_name {
        "passwords" => {
            if is_sole_match && !d.l33t && !d.reversed {
                warning = if d.rank <= 10 {
                    "This is a top-10 common password."
                } else if d.rank <= 100 {
                    "This is a top-100 common password."
                } else {
                    "This is a very common password."
                };
            } else if m.guesses_log10.is_some_and(|g| g <= 4.0) {
                warning = "This is similar to a commonly used password.";
            }
        }
        "english_wikipedia" => {
            if is_sole_match {
                warning = "A word by itself is easy to guess.";
            }
        }
        "surnames" | "male_names" | "female_names" => {
            warning = if is_sole_match {
                "Names and surnames by themselves are easy to guess."
            } else {
                "Common names and surnames are easy to guess."
            };
        }
        _ => {}
    }
    let mut suggestions = Vec::new();
    let word: Vec<char> = m.token.chars().collect();
    if start_upper(&word) {
        suggestions.push("Capitalization doesn't help very much.".to_owned());
    } else if all_upper(&word) && data.lower(&word) != word {
        suggestions.push("All-uppercase is almost as easy to guess as all-lowercase.".to_owned());
    }
    if d.reversed && word.len() >= 4 {
        suggestions.push("Reversed words aren't much harder to guess.".to_owned());
    }
    if d.l33t {
        suggestions.push(
            "Predictable substitutions like '@' instead of 'a' don't help very much.".to_owned(),
        );
    }
    Feedback {
        warning: warning.into(),
        suggestions,
    }
}
