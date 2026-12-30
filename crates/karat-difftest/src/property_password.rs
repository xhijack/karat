//! Password policy property test (M5-D14, docs/m5/plan.md section 3.2 S6): `karat-difftest --property-password N
//! [--seed HEX]`.
//!
//! Evidence that the port of zxcvbn-python 4.5.0 (`crates/karat-zxcvbn`) and of `frappe/utils/password_strength.py`
//! is equivalent beyond the golden vectors: N passwords generated deterministically from the seed (the zxcvbn
//! `frequency_lists` dictionaries with letter case variations, l33t, reversed words, dates in many formats,
//! keyboard patterns, repeats, sequences, Unicode, > 128 characters, parts of the user's name and email, mixtures)
//! are sent to `frappe.core.doctype.user.user.test_password_strength` (allow_guest, read-only) in turn as Guest,
//! Administrator, and `user_limited` (different `user_inputs`), then compared exactly like a scenario step
//! (`status`, `body`, `raw`; `calc_time` is masked by normalization M5-D18 h). Safe on a live oracle with a shared
//! lock: there are no writes other than the login sessions.
//!
//! The corpus contains no control characters: upstream raises `ValueError` (500, Error Log) for five/six digits
//! followed by `\n` (`zxcvbn/matching.py:date_match`, `int("\n")`); that class is tested by the crate's golden
//! vectors, not on a live oracle.

use crate::property::{PropertyError, parse_seed};
use crate::runner::{Runner, Session, StepStatus};
use crate::scenario::{Loaded, Scenario, Step};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::Path;

/// Path method upstream.
pub const METHOD_PATH: &str = "/api/method/frappe.core.doctype.user.user.test_password_strength";
/// Default seed (printed; repeat it with `--seed`).
pub const DEFAULT_SEED: &str = "5a0c0b6e";
/// Failures whose lines are printed.
pub const PRINT_FAILURES: usize = 20;

/// Users in turn: (login name, `user_inputs` derived from the fixture's `tabUser` for the category `user`).
const USERS: [(&str, &[&str]); 3] = [
    ("Guest", &["guest", "guest@example.com", "none"]),
    (
        "Administrator",
        &["administrator", "admin@example.com", "admin"],
    ),
    (
        "user_limited@example.com",
        &["user terbatas", "user_limited@example.com", "terbatas"],
    ),
];

const FREQUENCY_LISTS: &str = include_str!("../../karat-zxcvbn/data/frequency_lists.json");

/// Corpus categories (order = turn).
pub const CATEGORIES: [&str; 11] = [
    "dictionary",
    "l33t",
    "reversed",
    "date",
    "keyboard",
    "repeat",
    "sequence",
    "unicode",
    "length",
    "user",
    "mixed",
];

/// Seeded SplitMix64 PRNG (deterministic across platforms; without a dependency).
struct Rng(u64);

impl Rng {
    fn new(seed: &[u8; 32]) -> Self {
        let mut s = 0x9e37_79b9_7f4a_7c15u64;
        for chunk in seed.chunks(8) {
            let mut b = [0u8; 8];
            b[..chunk.len()].copy_from_slice(chunk);
            s = s.rotate_left(17) ^ u64::from_le_bytes(b);
        }
        Rng(s)
    }

    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            (self.next() % n as u64) as usize
        }
    }

    fn range(&mut self, lo: usize, hi: usize) -> usize {
        lo + self.below(hi - lo + 1)
    }

    fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len())]
    }

    fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }
}

/// One corpus case.
#[derive(Debug, Clone, PartialEq)]
pub struct Case {
    pub category: &'static str,
    /// Index into [`USERS`].
    pub user: usize,
    pub password: String,
}

/// Corpus generator.
pub struct Corpus {
    words: Vec<Vec<String>>,
}

impl Corpus {
    pub fn load() -> Result<Self, PropertyError> {
        let lists: Value = serde_json::from_str(FREQUENCY_LISTS)
            .map_err(|e| PropertyError::Spec(format!("frequency_lists.json: {e}")))?;
        let words = lists
            .as_object()
            .ok_or_else(|| PropertyError::Spec("frequency_lists.json is not an object".into()))?
            .values()
            .filter_map(Value::as_str)
            .map(|s| s.split(',').map(str::to_owned).collect())
            .collect();
        Ok(Corpus { words })
    }

    /// A dictionary word with a random rank (small ranks more often).
    fn word(&self, rng: &mut Rng) -> String {
        let list = rng.pick(&self.words);
        let cap = if rng.chance(60) { 500 } else { list.len() };
        list[rng.below(cap.min(list.len()))].clone()
    }

    fn case_variant(word: &str, rng: &mut Rng) -> String {
        match rng.below(5) {
            0 => word.to_owned(),
            1 => word.to_uppercase(),
            2 => {
                let mut c = word.chars();
                c.next()
                    .map(|f| f.to_uppercase().chain(c).collect())
                    .unwrap_or_default()
            }
            3 => {
                let mut c: Vec<char> = word.chars().collect();
                if let Some(l) = c.last_mut() {
                    *l = l.to_ascii_uppercase();
                }
                c.into_iter().collect()
            }
            _ => word
                .chars()
                .map(|ch| {
                    if rng.chance(40) {
                        ch.to_ascii_uppercase()
                    } else {
                        ch
                    }
                })
                .collect(),
        }
    }

    fn suffix(rng: &mut Rng) -> String {
        match rng.below(6) {
            0 => String::new(),
            1 => rng.range(0, 99).to_string(),
            2 => rng.range(1950, 2030).to_string(),
            3 => rng
                .pick(&["!", "?", "#", "123", "1!", "@", "*"])
                .to_string(),
            4 => format!("{:02}{:02}", rng.range(1, 31), rng.range(1, 12)),
            _ => rng.range(0, 9999).to_string(),
        }
    }

    fn l33t(word: &str, rng: &mut Rng) -> String {
        const TABLE: &[(char, &[char])] = &[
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
        word.chars()
            .map(
                |ch| match TABLE.iter().find(|(k, _)| *k == ch.to_ascii_lowercase()) {
                    Some((_, subs)) if rng.chance(70) => *rng.pick(subs),
                    _ => ch,
                },
            )
            .collect()
    }

    fn date(rng: &mut Rng) -> String {
        let d = rng.range(0, 33);
        let m = rng.range(0, 13);
        let y = match rng.below(4) {
            0 => rng.range(1900, 2050),
            1 => rng.range(0, 99),
            2 => rng.range(1000, 2100),
            _ => rng.range(50, 1200),
        };
        let sep = *rng.pick(&["", "", "/", "-", ".", "_", " ", "\\", "\u{3000}"]);
        let pad = rng.chance(50);
        let f = |v: usize, w: usize| {
            if pad {
                format!("{v:0w$}")
            } else {
                v.to_string()
            }
        };
        match rng.below(4) {
            0 => format!("{}{sep}{}{sep}{}", f(d, 2), f(m, 2), f(y, 2)),
            1 => format!("{}{sep}{}{sep}{}", f(m, 2), f(d, 2), f(y, 2)),
            2 => format!("{}{sep}{}{sep}{}", f(y, 4), f(m, 2), f(d, 2)),
            _ => format!("{}{}", f(y, 4), f(d, 2)),
        }
    }

    fn keyboard(rng: &mut Rng) -> String {
        const WALKS: &[&str] = &[
            "qwertyuiop",
            "asdfghjkl;'",
            "zxcvbnm,./",
            "1qaz2wsx3edc4rfv",
            "!QAZ@WSX#EDC",
            "qazwsxedc",
            "poiuytrewq",
            "mnbvcxz",
            "1234567890-=",
            "!@#$%^&*()_+",
            "QWERTYUIOP{}|",
            "789456123",
            "/*-+",
            "7410852963",
            "aoeuidhtns-",
            "',.pyfgcrl/",
            "qwertgfdsazxcvb",
            "zaq12wsxcde3",
        ];
        let w: Vec<char> = rng.pick(WALKS).chars().collect();
        let len = rng.range(3, w.len());
        let start = rng.below(w.len() - len + 1);
        let s: String = w[start..start + len].iter().collect();
        if rng.chance(30) {
            s.chars().rev().collect()
        } else {
            s
        }
    }

    fn repeat(&self, rng: &mut Rng) -> String {
        let base = match rng.below(4) {
            0 => rng
                .pick(&["a", "1", "!", "ab", "xyz", "12", "aab", "Ab1"])
                .to_string(),
            1 => self.word(rng),
            2 => Self::keyboard(rng),
            _ => Self::date(rng),
        };
        let times = rng.range(2, 6);
        let core = base.repeat(times);
        if rng.chance(40) {
            format!("{}{core}{}", Self::suffix(rng), Self::suffix(rng))
        } else {
            core
        }
    }

    fn sequence(rng: &mut Rng) -> String {
        let starts: &[u32] = &[
            'a' as u32, 'A' as u32, '0' as u32, 'k' as u32, 0x3b1, 0x430, 0x41, 0x4e00, 0x661,
        ];
        let start = *rng.pick(starts);
        let delta = *rng.pick(&[1i64, -1, 2, -2, 3, 5, -5, 6]);
        let len = rng.range(2, 10);
        (0..len)
            .filter_map(|k| {
                let cp = i64::from(start)
                    + delta * k as i64
                    + if delta < 0 { 9 * delta.abs() } else { 0 };
                char::from_u32(u32::try_from(cp).ok()?)
            })
            .collect()
    }

    fn unicode(rng: &mut Rng) -> String {
        const POOLS: &[&str] = &[
            "éèêëàâäôöûüçñÉÈÀÇÑß",
            "αβγδεζηθικλμνξοπρστυφχψωΑΒΓΔΕΣΩς",
            "абвгдежзийклмнопрстуфхцчшщъыьэюяАБВГД",
            "日本語漢字パスワード中文密码",
            "😀😁😂🤣😃🔒🔑💡",
            "٠١٢٣٤٥٦٧٨٩۰۱۲۳",
            "İıŞşĞğ",
            "ﬁﬂſẞǅ",
            "a\u{301}e\u{300}o\u{308}",
        ];
        let pool: Vec<char> = rng.pick(POOLS).chars().collect();
        let len = rng.range(1, 16);
        let mut s: String = (0..len).map(|_| *rng.pick(&pool)).collect();
        if rng.chance(50) {
            s.push_str(&Self::suffix(rng));
        }
        s
    }

    fn random_ascii(rng: &mut Rng, len: usize) -> String {
        const ALPHA: &[u8] =
            b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789!@#$%^&*()-_=+[]{};:,.<>/? '\"\\|`~";
        (0..len).map(|_| char::from(*rng.pick(ALPHA))).collect()
    }

    fn user_fragment(user: usize, rng: &mut Rng) -> String {
        let base = rng.pick(USERS[user].1).to_string();
        let w = Self::case_variant(&base, rng);
        format!("{w}{}", Self::suffix(rng))
    }

    fn fragment(&self, category: &str, user: usize, rng: &mut Rng) -> String {
        match category {
            "dictionary" => format!(
                "{}{}",
                Self::case_variant(&self.word(rng), rng),
                Self::suffix(rng)
            ),
            "l33t" => {
                let w = self.word(rng);
                format!(
                    "{}{}",
                    Self::l33t(&Self::case_variant(&w, rng), rng),
                    Self::suffix(rng)
                )
            }
            "reversed" => {
                let w: String = self.word(rng).chars().rev().collect();
                format!("{}{}", Self::case_variant(&w, rng), Self::suffix(rng))
            }
            "date" => {
                let d = Self::date(rng);
                if rng.chance(50) {
                    format!("{}{d}", self.word(rng))
                } else {
                    d
                }
            }
            "keyboard" => Self::keyboard(rng),
            "repeat" => self.repeat(rng),
            "sequence" => Self::sequence(rng),
            "unicode" => Self::unicode(rng),
            "user" => Self::user_fragment(user, rng),
            "length" => match rng.below(4) {
                0 => {
                    let n = rng.range(129, 220);
                    Self::random_ascii(rng, n)
                }
                1 => {
                    let mut s = String::new();
                    while s.chars().count() <= 128 {
                        s.push_str(&self.word(rng));
                        s.push_str(&Self::suffix(rng));
                    }
                    s
                }
                2 => {
                    let n = rng.range(20, 128);
                    Self::random_ascii(rng, n)
                }
                _ => {
                    let base = self.word(rng);
                    base.repeat(130 / base.chars().count().max(1) + 2)
                }
            },
            _ => {
                let parts = rng.range(2, 4);
                let mut s = String::new();
                for _ in 0..parts {
                    let c = *rng.pick(&CATEGORIES[..9]);
                    s.push_str(&self.fragment(c, user, rng));
                    if rng.chance(30) {
                        s.push_str(rng.pick(&[" ", "-", "_", ".", "!"]));
                    }
                }
                s
            }
        }
    }

    /// Case `n` (0-based) of the stream `rng`: the categories take turns, the users take turns with a shift per round
    /// of categories so that every category meets all three users.
    fn case(&self, n: usize, rng: &mut Rng) -> Case {
        let category = CATEGORIES[n % CATEGORIES.len()];
        let user = (n % CATEGORIES.len() + n / CATEGORIES.len()) % USERS.len();
        let mut password = self.fragment(category, user, rng);
        password.retain(|c| !c.is_control());
        if password.is_empty() {
            password = "x".into();
        }
        Case {
            category,
            user,
            password,
        }
    }

    /// The whole corpus for a seed.
    pub fn generate(&self, cases: usize, seed: &[u8; 32]) -> Vec<Case> {
        let mut rng = Rng::new(seed);
        (0..cases).map(|n| self.case(n, &mut rng)).collect()
    }
}

/// Options of one run.
#[derive(Debug, Clone)]
pub struct Options {
    pub cases: u32,
    pub seed_hex: String,
    pub seed: [u8; 32],
}

impl Options {
    pub fn new(cases: u32, seed: Option<&str>) -> Result<Self, PropertyError> {
        let (seed_hex, seed) = parse_seed(seed.unwrap_or(DEFAULT_SEED))?;
        Ok(Options {
            cases,
            seed_hex,
            seed,
        })
    }
}

/// Summary of the run.
#[derive(Debug, Clone, Default)]
pub struct Report {
    pub total: u32,
    pub passed: u32,
    /// Category -> (passed, total).
    pub by_category: BTreeMap<&'static str, (u32, u32)>,
    pub failures: Vec<String>,
}

impl Report {
    pub fn ok(&self) -> bool {
        self.total > 0 && self.passed == self.total
    }

    pub fn render(&self, seed_hex: &str) -> String {
        let mut out = format!(
            "property password: {} cases, {} passed, {} failed (seed {seed_hex})\n",
            self.total,
            self.passed,
            self.total - self.passed
        );
        let cats: Vec<String> = self
            .by_category
            .iter()
            .map(|(k, (p, t))| format!("{k} {p}/{t}"))
            .collect();
        out.push_str(&format!("  per category: {}\n", cats.join(", ")));
        for f in self.failures.iter().take(PRINT_FAILURES) {
            out.push_str(&format!("  {f}\n"));
        }
        if self.failures.len() > PRINT_FAILURES {
            out.push_str(&format!(
                "  ... {} other failures\n",
                self.failures.len() - PRINT_FAILURES
            ));
        }
        out
    }
}

fn session_loaded(spec_path: &Path, user: &str) -> Result<Loaded, PropertyError> {
    let as_user = if user == "Guest" {
        Value::Null
    } else {
        json!(user)
    };
    let scenario: Scenario = serde_json::from_value(json!({
        "name": format!("property/password/{user}"),
        "as": as_user,
        "milestone": "M5",
        "headers": {"Accept": "application/json"},
        "steps": [],
    }))
    .map_err(|e| PropertyError::Spec(format!("session scenario {user}: {e}")))?;
    Ok(Loaded {
        path: spec_path.to_owned(),
        rel: format!("property/password/{user}"),
        scenario,
        generated: true,
    })
}

/// Step of one case (a JSON body, so that any text is sent intact). The request goes through the runner's template
/// (`template.rs`, `${name}`), so `${` in a password is written as `$${` (literal); without that, a random password
/// that contains `${` is rejected with "`${` without a closing `}`" before it is sent (seed `615de12f0c` case 261,
/// handoff-g1fix Issue 1).
pub fn step(n: usize, case: &Case) -> Result<Step, PropertyError> {
    let password = case.password.replace("${", "$${");
    serde_json::from_value(json!({
        "name": format!("case {n} {} {}", case.category, USERS[case.user].0),
        "request": {"method": "POST", "path": METHOD_PATH, "json": {"new_password": password}},
        "expect_same": ["status", "headers.content-type", "body", "raw"],
    }))
    .map_err(|e| PropertyError::Gen(format!("step of case {n}: {e}")))
}

/// Runs the corpus through the runner (oracle vs Karat, or self-check).
pub async fn drive(
    runner: &mut Runner,
    spec_path: &Path,
    opts: &Options,
    log: &mut impl FnMut(&str),
) -> Result<Report, PropertyError> {
    let corpus = Corpus::load()?;
    let cases = corpus.generate(opts.cases as usize, &opts.seed);
    let mut sessions: Vec<Option<Session>> = vec![None, None, None];
    let mut rep = Report::default();
    let mut result = Ok(());
    for (n, case) in cases.iter().enumerate() {
        if sessions[case.user].is_none() {
            let loaded = session_loaded(spec_path, USERS[case.user].0)?;
            match runner.open_session(loaded).await {
                Ok(s) => sessions[case.user] = Some(s),
                Err(e) => {
                    result = Err(PropertyError::Session(e));
                    break;
                }
            }
        }
        let Some(session) = sessions[case.user].as_mut() else {
            continue;
        };
        let st = step(n, case)?;
        let r = runner.run_session_step(session, n, &st).await;
        rep.total += 1;
        let entry = rep.by_category.entry(case.category).or_default();
        entry.1 += 1;
        if r.status == StepStatus::Pass {
            rep.passed += 1;
            entry.0 += 1;
        } else {
            let http = r
                .http
                .map_or_else(|| "-".to_owned(), |(a, b)| format!("{a}/{b}"));
            let first = r.lines.first().cloned().unwrap_or_default();
            rep.failures.push(format!(
                "FAILED case {n} [{}] {} {:?} [{http}]: {first}",
                case.category, USERS[case.user].0, case.password
            ));
        }
        if (n + 1) % 50 == 0 {
            log(&format!("  ... {} cases, {} passed", n + 1, rep.passed));
        }
    }
    for s in sessions.into_iter().flatten() {
        runner.close_session(s).await;
    }
    result.map(|()| rep)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn corpus_deterministic_and_complete() {
        let c = Corpus::load().unwrap();
        let (_, seed) = parse_seed(DEFAULT_SEED).unwrap();
        let a = c.generate(330, &seed);
        let b = c.generate(330, &seed);
        assert_eq!(a, b);
        let (_, other) = parse_seed("1234").unwrap();
        assert_ne!(a, c.generate(330, &other));
        for cat in CATEGORIES {
            for (user, (name, _)) in USERS.iter().enumerate() {
                assert!(
                    a.iter().any(|x| x.category == cat && x.user == user),
                    "{cat} x {name}"
                );
            }
        }
        assert!(a.iter().any(|x| x.password.chars().count() > 128));
        assert!(
            a.iter()
                .all(|x| !x.password.is_empty() && !x.password.chars().any(char::is_control))
        );
        assert!(a.iter().any(|x| !x.password.is_ascii()));
    }

    #[test]
    fn valid_steps() {
        let case = Case {
            category: "dictionary",
            user: 0,
            password: "pässword\"1".into(),
        };
        let st = step(3, &case).unwrap();
        assert_eq!(st.request.path, METHOD_PATH);
        assert_eq!(
            st.request.json,
            Some(json!({"new_password": "pässword\"1"}))
        );
        // `${` in a password arrives intact after the template (no variable).
        for pw in ["a${b", "$${x}", "${}", "$$", "x$"] {
            let case = Case {
                category: "length",
                user: 0,
                password: pw.into(),
            };
            let st = step(1, &case).unwrap();
            let body = st.request.json.unwrap();
            let rendered =
                crate::template::render_value(&body, &crate::template::Vars::new()).unwrap();
            assert_eq!(rendered, json!({"new_password": pw}), "{pw}");
        }
        let l = session_loaded(Path::new("x"), "Guest").unwrap();
        assert_eq!(l.scenario.user(), "Guest");
        let l = session_loaded(Path::new("x"), "Administrator").unwrap();
        assert_eq!(l.scenario.user(), "Administrator");
    }
}
