//! Port croniter 6.0.0 (`croniter/croniter.py`, MIT, Matsumoto Taichi dan kontributor; notice lewat
//! `docs/m5/handoff-s11.md`) sejauh yang dipakai frappe v16 (FR-JOB-3, docs/m5/plan.md S11, jobs.md 3.6 dan 6.2 butir
//! 16):
//!
//! - `croniter(expr)` (`ScheduledJobType.validate`, `scheduled_job_type.py:55-69`): [`Cron::parse`] =
//!   `croniter._expand(expr_format, hash_id=None, second_at_beginning=False, from_timestamp=None)`;
//! - `croniter(expr).get_next(datetime, start_time=<naive>)` (`get_next_execution`, `scheduled_job_type.py:141`):
//!   [`Cron::get_next`] = `_get_next(is_prev=False)` dengan datetime naive (tanpa cabang DST, `tzinfo` None) dan
//!   `day_or=True`, `implement_cron_bug=False`, `max_years_between_matches=50`.
//!
//! Semantik yang ditiru apa adanya (dibandingkan dengan korpus `tests/data/croniter.v6.0.0.json` yang dibangkitkan
//! `oracle/scripts/gen_croniter_golden.py` di image oracle): 5/6/7 kolom (kolom ke-6 detik di belakang, ke-7 tahun),
//! `*`, `,`, `-`, `/`, `a/b`, nama bulan/hari (huruf besar diturunkan `str.lower()`), rentang terbalik, `L` di
//! hari-bulan, `#` dan `L<n>` di hari-minggu, alias `@…`, `?` (hanya hari-bulan/hari-minggu), `R` acak
//! (`random.randint(0, 0xFFFFFFFF)`), `H` ditolak tanpa `hash_id`; pemisah kolom `str.split()` (spasi Unicode
//! termasuk `\x1c`-`\x1f`), angka `\d`/`int()` Python (digit desimal Unicode); hari-bulan dan hari-minggu yang
//! keduanya dibatasi digabung OR (`t1`/`t2`, termasuk quirk `t1` yang tetap memakai `proc_day_of_week_nth` bila ada
//! `#`); kelas galat `CroniterBadCronError` (dan turunannya `CroniterNotAlphaError`,
//! `CroniterUnsupportedSyntaxError`) vs `CroniterBadDateError`. `ValueError` dari dalam `_expand` dibungkus
//! `CroniterBadCronError` seperti `croniter.expand`.
//!
//! Tidak di-port (tidak dipanggil frappe): `get_prev`, `hash_id`, `second_at_beginning`, `expand_from_start_time`,
//! datetime ber-zona (DST), `match`/`match_range`, `is_valid`.
//!
//! Batas yang diketahui: `datetime_to_timestamp` upstream memakai float; untuk tahun sesudah ±2242 jarak antar-double
//! melebihi 1 mikrodetik sehingga `math.floor` atas start ber-mikrodetik `.999999` bisa membulat ke detik berikutnya.
//! Karat memotong mikrodetik secara eksak (sama untuk semua tahun yang bisa dicapai SJT).

use std::collections::{BTreeMap, BTreeSet};
use time::{Date, Month, PrimitiveDateTime, Time};

/// Galat croniter (nama kelas Python di [`CronError::class_name`]).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CronError {
    /// `CroniterBadCronError`: sintaks, nilai tak dikenal, atau di luar rentang.
    #[error("{0}")]
    BadCron(String),
    /// `CroniterNotAlphaError` (turunan `CroniterBadCronError`): nama hari/bulan tidak dikenal.
    #[error("{0}")]
    NotAlpha(String),
    /// `CroniterUnsupportedSyntaxError` (turunan `CroniterBadCronError`): campuran nilai biasa dan `#`.
    #[error("{0}")]
    UnsupportedSyntax(String),
    /// `CroniterBadDateError`: tidak ada waktu yang cocok dalam 50 tahun (`failed to find next date`).
    #[error("{0}")]
    BadDate(String),
    /// `ValueError`/`OverflowError` aritmetika `datetime` Python di luar tahun 1..9999 (`get_next`).
    #[error("{0}")]
    OutOfRange(String),
}

impl CronError {
    /// Nama kelas exception upstream.
    pub fn class_name(&self) -> &'static str {
        match self {
            CronError::BadCron(_) => "CroniterBadCronError",
            CronError::NotAlpha(_) => "CroniterNotAlphaError",
            CronError::UnsupportedSyntax(_) => "CroniterUnsupportedSyntaxError",
            CronError::BadDate(_) => "CroniterBadDateError",
            CronError::OutOfRange(_) => "OverflowError",
        }
    }

    /// `isinstance(e, CroniterBadCronError)` (yang ditangkap `ScheduledJobType.validate`).
    pub fn is_bad_cron(&self) -> bool {
        matches!(
            self,
            CronError::BadCron(_) | CronError::NotAlpha(_) | CronError::UnsupportedSyntax(_)
        )
    }

    /// Nama modul berkualifikasi exception (`response.exception`/`exc_type` bila galat ini lolos ke request).
    pub fn qualified_name(&self) -> String {
        match self {
            CronError::OutOfRange(_) => "OverflowError".to_owned(),
            other => format!("croniter.croniter.{}", other.class_name()),
        }
    }
}

const MINUTE: usize = 0;
const HOUR: usize = 1;
const DAY: usize = 2;
const MONTH: usize = 3;
const DOW: usize = 4;
const SECOND: usize = 5;
const YEAR: usize = 6;
const UNIX_LEN: usize = 5;
const SECOND_LEN: usize = 6;
const YEAR_LEN: usize = 7;

/// `croniter.RANGES`.
const RANGES: [(i64, i64); 7] = [
    (0, 59),
    (0, 23),
    (1, 31),
    (1, 12),
    (0, 6),
    (0, 59),
    (1970, 2099),
];
/// `croniter.LEN_MEANS_ALL`.
const LEN_MEANS_ALL: [usize; 7] = [60, 24, 31, 12, 7, 60, 130];
/// `croniter.DAYS`.
const DAYS: [i64; 12] = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
/// `croniter.max_years_between_matches` bawaan.
const MAX_YEARS_BETWEEN_MATCHES: i64 = 50;
/// Batas atas integer yang diurai: semua nilai di atas rentang kolom (maks 2099) setara untuk croniter (di luar
/// rentang, atau langkah yang hanya menghasilkan satu nilai); Python memakai int tak terbatas.
const INT_CAP: i64 = 1_000_000_000_000;

const M_ALPHAS: [(&str, i64); 12] = [
    ("jan", 1),
    ("feb", 2),
    ("mar", 3),
    ("apr", 4),
    ("may", 5),
    ("jun", 6),
    ("jul", 7),
    ("aug", 8),
    ("sep", 9),
    ("oct", 10),
    ("nov", 11),
    ("dec", 12),
];
const DOW_ALPHAS: [(&str, i64); 7] = [
    ("sun", 0),
    ("mon", 1),
    ("tue", 2),
    ("wed", 3),
    ("thu", 4),
    ("fri", 5),
    ("sat", 6),
];

/// Satu nilai hasil ekspansi kolom: `*`, `l` (hari terakhir bulan), atau angka.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Item {
    Star,
    Last,
    Num(i64),
}

impl Item {
    /// Kunci urut `"{:02}".format(i) if isinstance(i, int) else i`: `*` < angka (lebar sama per kolom) < `l`.
    fn sort_key(self) -> (u8, i64) {
        match self {
            Item::Star => (0, 0),
            Item::Num(n) => (1, n),
            Item::Last => (2, 0),
        }
    }
}

/// Nilai `#n` atau `l` untuk `nth_weekday_of_month`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Nth {
    N(i64),
    Last,
}

/// Elemen `e_list` (`str` asli dari teks, atau `int`/`"<n>#<nth>"` dari rentang yang diekspansi).
#[derive(Debug, Clone, PartialEq, Eq)]
enum Elem {
    Str(String),
    Int(i64),
}

impl Elem {
    fn text(&self) -> String {
        match self {
            Elem::Str(s) => s.clone(),
            Elem::Int(n) => n.to_string(),
        }
    }
}

/// Ekspresi cron yang sudah diekspansi (`croniter.expanded`, `nth_weekday_of_month`, `expressions`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cron {
    expanded: Vec<Vec<Item>>,
    nth_weekday_of_month: BTreeMap<i64, BTreeSet<Nth>>,
    expressions: Vec<String>,
}

/// `str.isspace()` Python.
fn py_space(c: char) -> bool {
    karat_core::pystr::is_py_space(c)
}

/// `^\d+$` pola `str` (`\d` = `str.isdecimal()`); teks tanpa baris baru (hasil `str.split()`).
fn only_int(s: &str) -> bool {
    !s.is_empty() && s.chars().all(karat_core::pystr::py_isdecimal)
}

/// `int(s)` untuk teks yang lolos [`only_int`] (digit desimal Unicode), dijenuhkan di [`INT_CAP`].
fn py_int(s: &str) -> Result<i64, CronError> {
    let mut acc: i64 = 0;
    for c in s.chars() {
        let d = if c.is_ascii_digit() {
            i64::from(c as u8 - b'0')
        } else {
            let mut buf = [0u8; 4];
            match karat_core::pystr::py_int_str(c.encode_utf8(&mut buf)) {
                Some(v) => v,
                None => {
                    return Err(CronError::BadCron(format!(
                        "invalid literal for int() with base 10: {}",
                        karat_core::pystr::repr_str(s)
                    )));
                }
            }
        };
        acc = acc.saturating_mul(10).saturating_add(d).min(INT_CAP);
    }
    Ok(acc)
}

/// `croniter._alphaconv(index, key, expressions)`.
fn alphaconv(field: usize, key: &str, expressions: &[String]) -> Result<Item, CronError> {
    let found = match field {
        DAY if key == "l" => Some(Item::Last),
        MONTH => M_ALPHAS
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, v)| Item::Num(*v)),
        DOW => DOW_ALPHAS
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, v)| Item::Num(*v)),
        _ => None,
    };
    found.ok_or_else(|| {
        CronError::NotAlpha(format!("[{}] is not acceptable", expressions.join(" ")))
    })
}

/// `croniter.value_alias(val, field_index, len_expressions)`: `LOWMAP` (hari-bulan dan bulan 0 -> 1, hari-minggu
/// 7 -> 0) kecuali kolom yang dikecualikan per jumlah kolom.
fn value_alias(val: i64, field: usize, len: usize) -> i64 {
    let mapped = match (field, val) {
        (DAY | MONTH, 0) => Some(1),
        (DOW, 7) => Some(0),
        _ => None,
    };
    let Some(mapped) = mapped else {
        return val;
    };
    let excluded = (matches!(field, DAY | MONTH) && len == UNIX_LEN)
        || (matches!(field, MONTH | DOW) && len == SECOND_LEN)
        || (matches!(field, DAY | MONTH | DOW) && len == YEAR_LEN);
    if excluded { val } else { mapped }
}

/// Hasil `special_dow_re` (`^(?P<pre>((?P<he>((WD)(-(WD))?)|((MON)(-(MON))?)|\w+)#)|l)(?P<last>\d+)$`).
enum SpecialDow {
    /// `<he>#<last>`.
    He(String, String),
    /// `l<last>`.
    Last(String),
}

fn is_name_range(s: &str, names: &[&str]) -> bool {
    match s.split_once('-') {
        Some((a, b)) => names.contains(&a) && names.contains(&b),
        None => names.contains(&s),
    }
}

fn special_dow(s: &str) -> Option<SpecialDow> {
    const WD: [&str; 7] = ["sun", "mon", "tue", "wed", "thu", "fri", "sat"];
    const MON: [&str; 12] = [
        "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
    ];
    if let Some((he, last)) = s.split_once('#') {
        let he_ok = is_name_range(he, &WD)
            || is_name_range(he, &MON)
            || (!he.is_empty() && he.chars().all(karat_core::pystr::py_word_char));
        if he_ok && only_int(last) {
            return Some(SpecialDow::He(he.to_owned(), last.to_owned()));
        }
    }
    let rest = s.strip_prefix('l')?;
    only_int(rest).then(|| SpecialDow::Last(rest.to_owned()))
}

/// `step_search_re` (`^([^-]+)-([^-/]+)(/(\d+))?$`): `(low, high, step)`.
fn step_search(t: &str) -> Option<(String, String, Option<String>)> {
    let (low, rest) = t.split_once('-')?;
    if low.is_empty() || rest.contains('-') {
        return None;
    }
    let (high, step) = match rest.split_once('/') {
        Some((h, d)) => {
            if !only_int(d) {
                return None;
            }
            (h, Some(d.to_owned()))
        }
        None => (rest, None),
    };
    if high.is_empty() || high.contains('/') {
        return None;
    }
    Some((low.to_owned(), high.to_owned(), step))
}

/// `re.sub(r"^(.+)\/(.+)$", r"\1-<max>/\2", s)` (`.+` serakah: `/` terakhir yang kedua sisinya tidak kosong).
fn sub_start_step(s: &str, max: i64) -> String {
    match s.rfind('/') {
        Some(i) if i > 0 && i + 1 < s.len() => format!("{}-{max}/{}", &s[..i], &s[i + 1..]),
        _ => s.to_owned(),
    }
}

/// `range(start, stop, step)` Python (step > 0); `step == 0` -> `ValueError` dibungkus `CroniterBadCronError`.
fn py_range(start: i64, stop: i64, step: i64) -> Result<Vec<i64>, CronError> {
    if step == 0 {
        return Err(CronError::BadCron(
            "invalid range: range() arg 3 must not be zero".to_owned(),
        ));
    }
    let mut out = Vec::new();
    let mut i = start;
    while i < stop {
        out.push(i);
        i = i.saturating_add(step);
    }
    Ok(out)
}

/// `HashExpander.do(idx, hash_type="r", range_end, range_begin)`: `((crc >> idx) % (end - begin + 1)) + begin`
/// dengan `crc = random.randint(0, 0xFFFFFFFF)`.
fn random_do(idx: usize, begin: i64, end: i64) -> Result<i64, CronError> {
    let hex = karat_core::random::generate_hash(8)
        .map_err(|e| CronError::BadCron(format!("random: {e}")))?;
    let crc = i64::from_str_radix(&hex, 16).map_err(|e| CronError::BadCron(e.to_string()))?;
    let span = end - begin + 1;
    if span <= 0 {
        return Err(CronError::BadCron("integer modulo by zero".to_owned()));
    }
    Ok(((crc >> idx).rem_euclid(span)) + begin)
}

/// `HashExpander.expand` (`hash_expression_re` =
/// `^(?P<hash_type>h|r)(\((?P<range_begin>\d+)-(?P<range_end>\d+)\))?(\/(?P<divisor>\d+))?$`, `hash_id=None`).
fn hash_expand(idx: usize, expr: &str) -> Result<String, CronError> {
    let mut chars = expr.char_indices();
    let Some((_, kind)) = chars.next() else {
        return Ok(expr.to_owned());
    };
    if kind != 'h' && kind != 'r' {
        return Ok(expr.to_owned());
    }
    let mut rest = &expr[1..];
    let mut range: Option<(String, String)> = None;
    if let Some(r) = rest.strip_prefix('(') {
        let Some(close) = r.find(')') else {
            return Ok(expr.to_owned());
        };
        let inner = &r[..close];
        let Some((b, e)) = inner.split_once('-') else {
            return Ok(expr.to_owned());
        };
        if !only_int(b) || !only_int(e) {
            return Ok(expr.to_owned());
        }
        range = Some((b.to_owned(), e.to_owned()));
        rest = &r[close + 1..];
    }
    let divisor = if rest.is_empty() {
        None
    } else if let Some(d) = rest.strip_prefix('/') {
        if !only_int(d) {
            return Ok(expr.to_owned());
        }
        Some(d.to_owned())
    } else {
        return Ok(expr.to_owned());
    };
    if kind == 'h' {
        return Err(CronError::BadCron(
            "Hashed definitions must include hash_id".to_owned(),
        ));
    }
    let (lo, hi) = RANGES[idx];
    if let Some((b, e)) = &range
        && py_int(b)? >= py_int(e)?
    {
        return Err(CronError::BadCron(
            "Range end must be greater than range begin".to_owned(),
        ));
    }
    match (range, divisor) {
        (Some((b, e)), Some(d)) => {
            let d = py_int(&d)?;
            if d == 0 {
                return Err(CronError::BadCron(format!("Bad expression: {expr}")));
            }
            let b = py_int(&b)?;
            Ok(format!(
                "{}-{}/{}",
                random_do(idx, b, d - 1 + b)?,
                py_int(&e)?,
                d
            ))
        }
        (Some((b, e)), None) => Ok(random_do(idx, py_int(&b)?, py_int(&e)?)?.to_string()),
        (None, Some(d)) => {
            let d = py_int(&d)?;
            if d == 0 {
                return Err(CronError::BadCron(format!("Bad expression: {expr}")));
            }
            Ok(format!("{}-{}/{}", random_do(idx, lo, d - 1 + lo)?, hi, d))
        }
        (None, None) => Ok(random_do(idx, lo, hi)?.to_string()),
    }
}

/// `croniter._expand` alias (`hash_id` None -> indeks 0).
fn alias(efl: &str) -> Option<&'static str> {
    Some(match efl {
        "@midnight" => "0 0 * * *",
        "@hourly" => "0 * * * *",
        "@daily" => "0 0 * * *",
        "@weekly" => "0 0 * * 0",
        "@monthly" => "0 0 1 * *",
        "@yearly" | "@annually" => "0 0 1 1 *",
        _ => return None,
    })
}

impl Cron {
    /// `croniter(expr_format)` (`_expand`): ekspansi dan validasi.
    pub fn parse(expr_format: &str) -> Result<Cron, CronError> {
        let lowered = expr_format.to_lowercase();
        let efl = alias(&lowered).map_or(lowered.clone(), str::to_owned);
        let expressions: Vec<String> = efl
            .split(py_space)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect();
        let n = expressions.len();
        if !(UNIX_LEN..=YEAR_LEN).contains(&n) {
            return Err(CronError::BadCron(
                "Exactly 5, 6 or 7 columns has to be specified for iterator expression.".to_owned(),
            ));
        }
        let mut expanded: Vec<Vec<Item>> = Vec::with_capacity(n);
        let mut nth_map: BTreeMap<i64, BTreeSet<Nth>> = BTreeMap::new();
        for (field, raw) in expressions.iter().enumerate() {
            let mut expr = hash_expand(field, raw)?;
            if expr.contains('?') {
                if expr != "?" {
                    return Err(CronError::BadCron(format!(
                        "[{expr_format}] is not acceptable. Question mark can not used with other characters"
                    )));
                }
                if field != DAY && field != DOW {
                    return Err(CronError::BadCron(format!(
                        "[{expr_format}] is not acceptable. Question mark can only used in day_of_month or \
                         day_of_week"
                    )));
                }
                expr = "*".to_owned();
            }
            let (lo_f, hi_f) = RANGES[field];
            let mut e_list: Vec<Elem> = expr.split(',').map(|s| Elem::Str(s.to_owned())).collect();
            let mut res: Vec<Item> = Vec::new();
            while let Some(e) = e_list.pop() {
                let mut e_text = e.text();
                let mut nth: Option<Nth> = None;
                if field == DOW {
                    match special_dow(&e_text) {
                        Some(SpecialDow::He(he, last)) => {
                            let v = py_int(&last)?;
                            if !(1..=5).contains(&v) {
                                return Err(CronError::BadCron(format!(
                                    "[{expr_format}] is not acceptable. Invalid day_of_week value: '{v}'"
                                )));
                            }
                            e_text = he;
                            nth = Some(Nth::N(v));
                        }
                        Some(SpecialDow::Last(last)) => {
                            e_text = last;
                            nth = Some(Nth::Last);
                        }
                        None => {}
                    }
                }
                // `re.sub(r"^\*(\/.+)$", "<min>-<max>\1", str(e))`.
                let mut t = match e_text.strip_prefix("*/") {
                    Some(rest) if !rest.is_empty() => format!("{lo_f}-{hi_f}/{rest}"),
                    _ => e_text.clone(),
                };
                let mut m = step_search(&t);
                if m.is_none() {
                    t = sub_start_step(&e_text, hi_f);
                    m = step_search(&t);
                }
                if let Some((low, high, step)) = m {
                    let high = if field == DAY && high == "l" {
                        "31".to_owned()
                    } else {
                        high
                    };
                    let conv = |s: String| -> Result<String, CronError> {
                        if only_int(&s) {
                            return Ok(s);
                        }
                        Ok(match alphaconv(field, &s, &expressions)? {
                            Item::Num(v) => v.to_string(),
                            Item::Last => "l".to_owned(),
                            Item::Star => "*".to_owned(),
                        })
                    };
                    let low = conv(low)?;
                    let high = conv(high)?;
                    let step = match step {
                        Some(s) => py_int(&s)?,
                        None => 1,
                    };
                    if !only_int(&low) || !only_int(&high) {
                        return Err(CronError::BadCron(format!(
                            "[{expr_format}] bands '{low}-{high}' in field {field} are not acceptable"
                        )));
                    }
                    let low = value_alias(py_int(&low)?, field, n);
                    let high = value_alias(py_int(&high)?, field, n);
                    if low.max(high) > lo_f.max(hi_f) {
                        return Err(CronError::BadCron(format!("{expr_format} is out of bands")));
                    }
                    let rng: Vec<i64> = if low > high {
                        let whole: Vec<i64> = (lo_f..=hi_f).collect();
                        let mut rng = py_range(low, hi_f + 1, step)?;
                        let mut to_skip = 0;
                        if let Some(&last) = rng.last() {
                            // `list(reversed(whole)).index(rng[-1])` / `whole.index(rng[-1])`: ValueError bila tidak
                            // ada (tahun di bawah 1970), dibungkus `CroniterBadCronError`.
                            let Some(curpos) = whole.iter().position(|&x| x == last) else {
                                return Err(CronError::BadCron(format!(
                                    "ValueError: {last} is not in list"
                                )));
                            };
                            let already_skipped = (whole.len() - 1 - curpos) as i64;
                            if (curpos as i64).saturating_add(step) > whole.len() as i64
                                && already_skipped < step
                            {
                                to_skip = step - already_skipped;
                            }
                        }
                        rng.extend(py_range(lo_f.saturating_add(to_skip), high + 1, step)?);
                        rng
                    } else if low == high {
                        py_range(lo_f, hi_f + 1, step)?
                    } else {
                        py_range(low, high + 1, step)?
                    };
                    let items: Vec<Elem> = match nth {
                        Some(Nth::N(k)) if field == DOW => rng
                            .into_iter()
                            .map(|i| Elem::Str(format!("{i}#{k}")))
                            .collect(),
                        _ => rng.into_iter().map(Elem::Int).collect(),
                    };
                    let fresh: Vec<Elem> =
                        items.into_iter().filter(|a| !e_list.contains(a)).collect();
                    e_list.extend(fresh);
                } else {
                    if t.starts_with('-') {
                        return Err(CronError::BadCron(format!(
                            "[{expr_format}] is not acceptable,negative numbers not allowed"
                        )));
                    }
                    let item = if t == "*" {
                        Item::Star
                    } else if only_int(&t) {
                        Item::Num(py_int(&t)?)
                    } else {
                        alphaconv(field, &t, &expressions)?
                    };
                    let item = match item {
                        Item::Num(v) => Item::Num(value_alias(v, field, n)),
                        other => other,
                    };
                    if let Item::Num(v) = item
                        && (v < lo_f || v > hi_f)
                    {
                        return Err(CronError::BadCron(format!(
                            "[{expr_format}] is not acceptable, out of range"
                        )));
                    }
                    res.push(item);
                    if field == DOW
                        && let Some(nth) = nth
                        && let Item::Num(v) = item
                    {
                        nth_map.entry(v).or_default().insert(nth);
                    }
                }
            }
            let mut res: Vec<Item> = {
                let mut seen = Vec::new();
                for r in res {
                    if !seen.contains(&r) {
                        seen.push(r);
                    }
                }
                seen
            };
            res.sort_by_key(|i| i.sort_key());
            if res.len() == LEN_MEANS_ALL[field] {
                let keep = (field == DAY && !expressions[DOW].contains('*'))
                    || (field == DOW && !expressions[DAY].contains('*'));
                if !keep {
                    res = vec![Item::Star];
                }
            }
            expanded.push(if res == [Item::Star] {
                vec![Item::Star]
            } else {
                res
            });
        }
        if !nth_map.is_empty() {
            let dow: BTreeSet<(u8, i64)> = expanded[DOW].iter().map(|i| i.sort_key()).collect();
            let leftover = expanded[DOW].iter().any(|i| match i {
                Item::Num(v) => !nth_map.contains_key(v),
                Item::Star => false,
                Item::Last => true,
            });
            if leftover && dow.len() != LEN_MEANS_ALL[DOW] {
                return Err(CronError::UnsupportedSyntax(format!(
                    "day-of-week field does not support mixing literal values and nth day of week syntax.  \
                     Cron: '{expr_format}'"
                )));
            }
        }
        Ok(Cron {
            expanded,
            nth_weekday_of_month: nth_map,
            expressions,
        })
    }

    /// Kolom terekspansi (untuk uji).
    pub fn expanded(&self) -> &[Vec<Item>] {
        &self.expanded
    }

    /// `get_next(datetime, start_time=start)` untuk datetime naive.
    pub fn get_next(&self, start: PrimitiveDateTime) -> Result<PrimitiveDateTime, CronError> {
        // `math.floor(datetime_to_timestamp(start))`: mikrodetik dibuang.
        let now = to_epoch(start);
        let star = |f: usize| self.expanded[f].first() == Some(&Item::Star);
        let result = if !star(DAY) && !star(DOW) {
            let mut a = self.expanded.clone();
            a[DOW] = vec![Item::Star];
            let t1 = self.calc(now, &a)?;
            let mut b = self.expanded.clone();
            b[DAY] = vec![Item::Star];
            let t2 = self.calc(now, &b)?;
            t1.min(t2)
        } else {
            self.calc(now, &self.expanded)?
        };
        from_epoch(result).map(Dt::to_primitive)?
    }

    /// `croniter._calc(now, expanded, nth_weekday_of_month, is_prev=False)`.
    fn calc(&self, now: i64, expanded: &[Vec<Item>]) -> Result<i64, CronError> {
        let offset = if expanded.len() > UNIX_LEN { 1 } else { 60 };
        let mut dst = from_epoch(now + offset)?;
        let current_year = dst.year;
        let mut year = dst.year;
        let has_star = |f: usize| expanded[f].contains(&Item::Star);
        while (year - current_year).abs() <= MAX_YEARS_BETWEEN_MATCHES {
            let mut restart = false;
            // proc_year
            if expanded.len() == YEAR_LEN && !has_star(YEAR) {
                match next_nearest_diff(dst.year, &expanded[YEAR], None) {
                    None => break,
                    Some(0) => {}
                    Some(diff) => {
                        dst = Dt::new(dst.year + diff, 1, 1, 0, 0, 0)?;
                        restart = true;
                    }
                }
            }
            // proc_month
            if !restart
                && !has_star(MONTH)
                && let Some(diff) = next_nearest_diff(dst.month, &expanded[MONTH], Some(12))
                && diff != 0
            {
                // `relativedelta(months=diff_month, day=1, hour=0, minute=0, second=0)`.
                let mut m = dst.month + diff;
                let mut y = dst.year;
                if m > 12 {
                    y += 1;
                    m -= 12;
                }
                dst = Dt::new(y, m, 1, 0, 0, 0)?;
                restart = true;
            }
            // proc_day_of_month
            if !restart && !has_star(DAY) {
                let days = days_in_month(dst.year, dst.month);
                let last_day = expanded[DAY].contains(&Item::Last) && days == dst.day;
                if !last_day
                    && let Some(diff) = next_nearest_diff(dst.day, &expanded[DAY], Some(days))
                    && diff != 0
                {
                    dst = dst.with_hms(0, 0, 0).add_seconds(diff * 86_400)?;
                    restart = true;
                }
            }
            // proc_day_of_week(_nth)
            if !restart {
                if self.nth_weekday_of_month.is_empty() {
                    if !has_star(DOW)
                        && let Some(diff) =
                            next_nearest_diff(dst.weekday_sun0(), &expanded[DOW], Some(7))
                        && diff != 0
                    {
                        dst = dst.with_hms(0, 0, 0).add_seconds(diff * 86_400)?;
                        restart = true;
                    }
                } else {
                    let mut candidates: Vec<i64> = Vec::new();
                    for (&wday, nths) in &self.nth_weekday_of_month {
                        let c = nth_weekdays(dst.year, dst.month, wday);
                        for n in nths {
                            let candidate = match n {
                                Nth::Last => c.last().copied(),
                                Nth::N(k) => {
                                    usize::try_from(*k - 1).ok().and_then(|i| c.get(i)).copied()
                                }
                            };
                            if let Some(candidate) = candidate
                                && dst.day <= candidate
                            {
                                candidates.push(candidate);
                            }
                        }
                    }
                    if candidates.is_empty() {
                        let days = days_in_month(dst.year, dst.month);
                        dst = dst
                            .with_hms(0, 0, 0)
                            .add_seconds((days - dst.day + 1) * 86_400)?;
                        restart = true;
                    } else {
                        candidates.sort_unstable();
                        let diff = candidates[0] - dst.day;
                        if diff != 0 {
                            dst = dst.with_hms(0, 0, 0).add_seconds(diff * 86_400)?;
                            restart = true;
                        }
                    }
                }
            }
            // proc_hour
            if !restart
                && !has_star(HOUR)
                && let Some(diff) = next_nearest_diff(dst.hour, &expanded[HOUR], Some(24))
                && diff != 0
            {
                dst = dst.with_ms(0, 0).add_seconds(diff * 3_600)?;
                restart = true;
            }
            // proc_minute
            if !restart
                && !has_star(MINUTE)
                && let Some(diff) = next_nearest_diff(dst.minute, &expanded[MINUTE], Some(60))
                && diff != 0
            {
                dst = dst.with_s(0).add_seconds(diff * 60)?;
                restart = true;
            }
            // proc_second
            if !restart {
                if expanded.len() > UNIX_LEN {
                    if !has_star(SECOND)
                        && let Some(diff) =
                            next_nearest_diff(dst.second, &expanded[SECOND], Some(60))
                        && diff != 0
                    {
                        dst = dst.add_seconds(diff)?;
                        restart = true;
                    }
                } else {
                    dst = dst.with_s(0);
                }
            }
            if restart {
                year = dst.year;
                continue;
            }
            return Ok(dst.epoch());
        }
        Err(CronError::BadDate("failed to find next date".to_owned()))
    }
}

/// `croniter._get_next_nearest_diff(x, to_check, range_val)`.
fn next_nearest_diff(x: i64, to_check: &[Item], range_val: Option<i64>) -> Option<i64> {
    for d in to_check {
        let v = match (d, range_val) {
            (Item::Last, Some(r)) => r,
            (Item::Num(n), _) => *n,
            // `"l" >= x` (tanpa range_val) atau `"*"`: tidak terjadi (kolom ber-`*` tidak diperiksa; `l` hanya
            // hari-bulan dengan range_val).
            _ => continue,
        };
        if v >= x {
            return Some(v - x);
        }
    }
    let r = range_val?;
    match to_check.first() {
        Some(Item::Num(n)) => Some(n - x + r),
        Some(Item::Last) => Some(r - x + r),
        _ => None,
    }
}

/// `croniter._get_nth_weekday_of_month(year, month, day_of_week)`: tanggal-tanggal hari `day_of_week` (0 = Minggu)
/// di bulan itu, terurut.
fn nth_weekdays(year: i64, month: i64, dow_sun0: i64) -> Vec<i64> {
    let days = days_in_month(year, month);
    let first = weekday_sun0(days_from_civil(year, month, 1));
    let start = 1 + (dow_sun0 - first).rem_euclid(7);
    (0..)
        .map(|k| start + 7 * k)
        .take_while(|&d| d <= days)
        .collect()
}

fn is_leap(y: i64) -> bool {
    y % 400 == 0 || (y % 4 == 0 && y % 100 != 0)
}

fn days_in_month(y: i64, m: i64) -> i64 {
    let idx = usize::try_from(m - 1).unwrap_or(0).min(11);
    DAYS[idx] + i64::from(m == 2 && is_leap(y))
}

/// Hari sejak 1970-01-01 (algoritme `days_from_civil` Howard Hinnant).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// `d.isoweekday() % 7` (Minggu = 0) dari jumlah hari sejak epoch (1970-01-01 Kamis).
fn weekday_sun0(days: i64) -> i64 {
    (days + 4).rem_euclid(7)
}

/// Datetime naive Python (tanpa mikrodetik), tahun 1..9999.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Dt {
    year: i64,
    month: i64,
    day: i64,
    hour: i64,
    minute: i64,
    second: i64,
}

fn out_of_range(year: i64) -> CronError {
    CronError::OutOfRange(format!("year {year} is out of range"))
}

impl Dt {
    fn new(
        year: i64,
        month: i64,
        day: i64,
        hour: i64,
        minute: i64,
        second: i64,
    ) -> Result<Dt, CronError> {
        if !(1..=9999).contains(&year) {
            return Err(out_of_range(year));
        }
        Ok(Dt {
            year,
            month,
            day,
            hour,
            minute,
            second,
        })
    }

    fn epoch(self) -> i64 {
        days_from_civil(self.year, self.month, self.day) * 86_400
            + self.hour * 3_600
            + self.minute * 60
            + self.second
    }

    fn with_hms(self, h: i64, m: i64, s: i64) -> Dt {
        Dt {
            hour: h,
            minute: m,
            second: s,
            ..self
        }
    }

    fn with_ms(self, m: i64, s: i64) -> Dt {
        Dt {
            minute: m,
            second: s,
            ..self
        }
    }

    fn with_s(self, s: i64) -> Dt {
        Dt { second: s, ..self }
    }

    fn add_seconds(self, secs: i64) -> Result<Dt, CronError> {
        from_epoch(self.epoch() + secs)
            .map_err(|_| CronError::OutOfRange("date value out of range".to_owned()))
    }

    fn weekday_sun0(self) -> i64 {
        weekday_sun0(days_from_civil(self.year, self.month, self.day))
    }

    fn to_primitive(self) -> Result<PrimitiveDateTime, CronError> {
        let month = u8::try_from(self.month)
            .ok()
            .and_then(|m| Month::try_from(m).ok())
            .ok_or_else(|| out_of_range(self.year))?;
        let year = i32::try_from(self.year).map_err(|_| out_of_range(self.year))?;
        let date = Date::from_calendar_date(year, month, small(self.day)?)
            .map_err(|_| out_of_range(self.year))?;
        let tm = Time::from_hms(small(self.hour)?, small(self.minute)?, small(self.second)?)
            .map_err(|_| out_of_range(self.year))?;
        Ok(PrimitiveDateTime::new(date, tm))
    }
}

fn small(v: i64) -> Result<u8, CronError> {
    u8::try_from(v).map_err(|_| CronError::OutOfRange(format!("value {v} is out of range")))
}

fn from_epoch(ts: i64) -> Result<Dt, CronError> {
    let days = ts.div_euclid(86_400);
    let sod = ts.rem_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    Dt::new(y, m, d, sod / 3_600, (sod % 3_600) / 60, sod % 60)
}

fn to_epoch(dt: PrimitiveDateTime) -> i64 {
    let date = dt.date();
    days_from_civil(
        i64::from(date.year()),
        i64::from(u8::from(date.month())),
        i64::from(date.day()),
    ) * 86_400
        + i64::from(dt.hour()) * 3_600
        + i64::from(dt.minute()) * 60
        + i64::from(dt.second())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;
    use time::macros::datetime;

    fn next(expr: &str, start: PrimitiveDateTime) -> String {
        let dt = Cron::parse(expr).unwrap().get_next(start).unwrap();
        format!("{} {}", dt.date(), dt.time())
    }

    #[test]
    fn contoh_jobs_3_6() {
        let s = datetime!(2026-12-07 07:49:46.614779);
        assert_eq!(next("*/4 * * * *", s), "2026-12-07 7:52:00.0");
        assert_eq!(next("0/5 * * * *", s), "2026-12-07 7:50:00.0");
        assert_eq!(next("0 0 1,15 * mon", s), "2026-12-14 0:00:00.0");
        assert_eq!(next("0 0 * * fri#5", s), "2027-01-29 0:00:00.0");
        assert_eq!(next("0 0 29 2 *", s), "2028-02-29 0:00:00.0");
        assert!(matches!(
            Cron::parse("0 0 31 2 *").unwrap().get_next(s),
            Err(CronError::BadDate(_))
        ));
        assert!(matches!(
            Cron::parse("0 0 * * 5L"),
            Err(CronError::NotAlpha(_))
        ));
        assert!(Cron::parse("H * * * *").unwrap_err().is_bad_cron());
        assert!(!CronError::BadDate(String::new()).is_bad_cron());
    }

    #[test]
    fn kalender_bolak_balik() {
        for days in [-800_000_i64, -1, 0, 1, 59, 365, 18_000, 2_932_896] {
            let (y, m, d) = civil_from_days(days);
            assert_eq!(days_from_civil(y, m, d), days);
        }
        assert_eq!(weekday_sun0(days_from_civil(2026, 12, 13)), 0);
        assert_eq!(nth_weekdays(2026, 12, 1), vec![7, 14, 21, 28]);
    }

    #[test]
    fn r_acak_dalam_rentang() {
        for _ in 0..50 {
            let c = Cron::parse("R(5-9) * * * *").unwrap();
            match c.expanded()[MINUTE].as_slice() {
                [Item::Num(v)] => assert!((5..=9).contains(v), "{v}"),
                other => panic!("{other:?}"),
            }
        }
    }
}
