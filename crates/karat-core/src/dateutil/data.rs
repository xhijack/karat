//! The date wrappers of `frappe/utils/data.py` on top of [`super::parse`] and [`super::iso`]: `getdate`,
//! `get_datetime`, `get_timedelta`, `to_timedelta`, `get_time`, `parse_timedelta`, and
//! `convert_type_for_between_filters`, for `str` arguments. The branches for values that are not text (date, datetime,
//! timedelta, None) and the branch `not string_date` (today in the system zone) belong to the caller, which has the
//! `Ctx`.

use super::iso::{self, PyTime};
use super::{DateutilError, ParseEnv, Parsed, TzInfo, parse};
use crate::messages::MsgPrint;
use crate::pystr::{py_float_str, py_isdecimal, repr_str};
use crate::{ExcType, FrappeError};
use time::{Date, Duration, Month, PrimitiveDateTime, Time};

/// `is_invalid_date_string(s)` for `str`: empty, or starts with `0001-01-01`/`0000-00-00`.
pub fn is_invalid_date_string(s: &str) -> bool {
    s.is_empty() || s.starts_with("0001-01-01") || s.starts_with("0000-00-00")
}

/// `frappe.throw(_("{} is not a valid date string.").format(frappe.bold(s)), title=_("Invalid Date"))`:
/// `ValidationError` 417 with a red message with a title.
pub fn invalid_date_error(s: &str) -> FrappeError {
    let text = format!("<strong>{s}</strong> is not a valid date string.");
    let msg = MsgPrint::new(text.clone())
        .raise(ExcType::ValidationError)
        .indicator("red")
        .title("Invalid Date")
        .build();
    let mut err = FrappeError::new(ExcType::ValidationError, text);
    err.exc_id = msg.exc_id.clone();
    err.pending_message = Some(Box::new(msg));
    err
}

/// `getdate(s, parse_day_first=dayfirst)` for text: None if `is_invalid_date_string` (including `""`; the caller
/// handles the branch `not string_date` = today), then `date.fromisoformat`, then `parser.parse(...).date()`.
/// `ParserError` becomes [`invalid_date_error`]; `OverflowError`/`InvalidOperation` pass through.
pub fn getdate(s: &str, env: &ParseEnv, dayfirst: bool) -> Result<Option<Date>, FrappeError> {
    if is_invalid_date_string(s) {
        return Ok(None);
    }
    if let Some(d) = iso::date_fromisoformat(s) {
        return Ok(Some(d));
    }
    match parse(s, env, dayfirst) {
        Ok(p) => Ok(Some(p.naive.date())),
        Err(DateutilError::Parser { .. }) => Err(invalid_date_error(s)),
        Err(e) => Err(e.to_frappe()),
    }
}

/// `get_datetime(s)` for text: None if `is_invalid_date_string`, then `datetime.fromisoformat`, then
/// `parser.parse(s)` (all errors pass through, including `ParserError` 500).
pub fn get_datetime(s: &str, env: &ParseEnv) -> Result<Option<Parsed>, FrappeError> {
    if is_invalid_date_string(s) {
        return Ok(None);
    }
    if let Some((naive, off)) = iso::datetime_fromisoformat_us(s) {
        return Ok(Some(Parsed {
            naive,
            tz: off.map_or(TzInfo::Naive, TzInfo::Fixed),
        }));
    }
    Ok(Some(parse(s, env, false)?))
}

/// `timedelta(hours=t.hour, minutes=t.minute, seconds=t.second, microseconds=t.microsecond)`.
fn time_part(dt: PrimitiveDateTime) -> Duration {
    let t = dt.time();
    Duration::microseconds(
        ((i64::from(t.hour()) * 60 + i64::from(t.minute())) * 60 + i64::from(t.second()))
            * 1_000_000
            + i64::from(t.microsecond()),
    )
}

/// The condition for `get_timedelta`/`get_time` to fall back to `parse_timedelta`:
/// `"day" in e.args[1] or "hour must be in" in e.args[0]`.
fn timedelta_fallback(e: &DateutilError) -> bool {
    match e {
        DateutilError::Parser { template, timestr } => {
            timestr.contains("day") || template.contains("hour must be in")
        }
        _ => false,
    }
}

/// `get_timedelta(s)`: `s or "0:0:0"`, `parser.parse(s)` and then its time part; a `ParserError` with
/// [`timedelta_fallback`] goes through `parse_timedelta`; any exception becomes None.
pub fn get_timedelta(s: &str, env: &ParseEnv) -> Option<Duration> {
    let s = if s.is_empty() { "0:0:0" } else { s };
    match parse(s, env, false) {
        Ok(p) => Some(time_part(p.naive)),
        Err(e) if timedelta_fallback(&e) => parse_timedelta(s).ok(),
        Err(_) => None,
    }
}

/// `to_timedelta(s)` for text: `parser.parse(s)` and then its time part; errors pass through.
pub fn to_timedelta(s: &str, env: &ParseEnv) -> Result<Duration, FrappeError> {
    Ok(time_part(parse(s, env, false)?.naive))
}

/// `get_time(s)` for text: `time.fromisoformat`, then `parser.parse(s).time()` (naive), then for
/// [`timedelta_fallback`] `(datetime.min + parse_timedelta(s)).time()`.
pub fn get_time(s: &str, env: &ParseEnv) -> Result<PyTime, FrappeError> {
    if let Some(t) = iso::time_fromisoformat(s) {
        return Ok(t);
    }
    let naive_time = |t: Time| PyTime {
        hour: t.hour(),
        minute: t.minute(),
        second: t.second(),
        micro: t.microsecond(),
        offset: None,
    };
    match parse(s, env, false) {
        Ok(p) => Ok(naive_time(p.naive.time())),
        Err(e) if timedelta_fallback(&e) => {
            let td = parse_timedelta(s)?;
            // `datetime.min + td`.
            let min = Date::from_calendar_date(1, Month::January, 1)
                .map(|d| PrimitiveDateTime::new(d, Time::MIDNIGHT))
                .map_err(FrappeError::internal)?;
            let dt = min
                .checked_add(td)
                .filter(|d| (1..=9999).contains(&d.year()))
                .ok_or_else(|| {
                    FrappeError::new(ExcType::OverflowError, "date value out of range")
                })?;
            Ok(naive_time(dt.time()))
        }
        Err(e) => Err(e.to_frappe()),
    }
}

/// `\d` of a Python `str` regex (Unicode category Nd).
fn is_re_digit(c: char) -> bool {
    py_isdecimal(c)
}

/// A simple `re.match` scanner over characters.
struct Scan<'a> {
    s: &'a str,
    pos: usize,
}

impl<'a> Scan<'a> {
    /// Take as many characters as possible that satisfy `f` (at least `min`).
    fn run(&mut self, min: usize, f: impl Fn(char) -> bool) -> Option<&'a str> {
        let rest = self.s.get(self.pos..)?;
        let mut n = 0;
        let mut end = 0;
        for (i, c) in rest.char_indices() {
            if !f(c) {
                break;
            }
            n += 1;
            end = i + c.len_utf8();
        }
        if n < min {
            return None;
        }
        self.pos += end;
        rest.get(..end)
    }

    fn lit(&mut self, t: &str) -> Option<()> {
        let rest = self.s.get(self.pos..)?;
        if rest.starts_with(t) {
            self.pos += t.len();
            Some(())
        } else {
            None
        }
    }

    /// `\d[\.\d+]*`: one digit, then the greedy class `[.\d+]`.
    fn seconds(&mut self) -> Option<&'a str> {
        let start = self.pos;
        let first = self
            .s
            .get(start..)?
            .chars()
            .next()
            .filter(|c| is_re_digit(*c))?;
        self.pos = start + first.len_utf8();
        self.run(0, |c| c == '.' || c == '+' || is_re_digit(c))?;
        self.s.get(start..self.pos)
    }
}

/// `TIMEDELTA_DAY_PATTERN.match(s)`: `(?P<days>[-\d]+) day[s]*,
/// (?P<hours>\d+):(?P<minutes>\d+):(?P<seconds>\d[\.\d+]*)`.
fn match_day(s: &str) -> Option<[&str; 4]> {
    let mut sc = Scan { s, pos: 0 };
    let days = sc.run(1, |c| c == '-' || is_re_digit(c))?;
    sc.lit(" day")?;
    sc.run(0, |c| c == 's')?;
    sc.lit(", ")?;
    let [h, m, sec] = match_base_at(&mut sc)?;
    Some([days, h, m, sec])
}

fn match_base_at<'a>(sc: &mut Scan<'a>) -> Option<[&'a str; 3]> {
    let h = sc.run(1, is_re_digit)?;
    sc.lit(":")?;
    let m = sc.run(1, is_re_digit)?;
    sc.lit(":")?;
    let sec = sc.seconds()?;
    Some([h, m, sec])
}

/// `float(val)`; `ValueError: could not convert string to float: '<val>'`.
fn py_float(val: &str) -> Result<f64, FrappeError> {
    py_float_str(val).ok_or_else(|| {
        FrappeError::new(
            ExcType::ValueError,
            format!("could not convert string to float: {}", repr_str(val)),
        )
    })
}

const C_INT_OVERFLOW: &str = "Python int too large to convert to C int";

/// `parse_timedelta(s)`: `TIMEDELTA_DAY_PATTERN` if `"day" in s`, otherwise `TIMEDELTA_BASE_PATTERN`, then
/// `timedelta(**{k: float(v)})`. Pattern does not match: `AttributeError` (`m.groupdict()` on None).
pub fn parse_timedelta(s: &str) -> Result<Duration, FrappeError> {
    let groups: Vec<&str> = if s.contains("day") {
        match_day(s).map(|g| g.to_vec())
    } else {
        match_base_at(&mut Scan { s, pos: 0 }).map(|g| g.to_vec())
    }
    .ok_or_else(|| {
        FrappeError::new(
            ExcType::AttributeError,
            "'NoneType' object has no attribute 'groupdict'",
        )
    })?;
    // `{key: float(val) for key, val in m.groupdict().items()}`: order days, hours, minutes, seconds.
    let mut vals = Vec::with_capacity(groups.len());
    for g in &groups {
        vals.push(py_float(g)?);
    }
    let (days, rest) = if vals.len() == 4 {
        (Some(vals[0]), &vals[1..])
    } else {
        (None, &vals[..])
    };
    timedelta_from_floats(days, rest[0], rest[1], rest[2])
}

/// Limit of the integer part that is computed exactly in `i128` (`|intpart| * 86_400_000_000` still fits).
const EXACT_LIMIT: f64 = 1e24;

/// `timedelta(days=d, hours=h, minutes=m, seconds=s)` with float arguments (CPython `timedelta_new` and `accum`): the
/// integer part of each argument times its microsecond factor exactly, the fractional part times the factor in double,
/// the leftover fractions summed and then rounded half-even, and then `microseconds_to_delta_ex`.
fn timedelta_from_floats(
    days: Option<f64>,
    hours: f64,
    minutes: f64,
    seconds: f64,
) -> Result<Duration, FrappeError> {
    let overflow = |m: &str| FrappeError::new(ExcType::OverflowError, m.to_owned());
    let mut x: i128 = 0;
    let mut leftover = 0.0_f64;
    // Order of `timedelta_new`: seconds, minutes, hours, days.
    let parts = [
        (Some(seconds), 1_000_000_i128),
        (Some(minutes), 60_000_000),
        (Some(hours), 3_600_000_000),
        (days, 86_400_000_000),
    ];
    for (num, factor) in parts {
        let Some(num) = num else { continue };
        if num.is_infinite() {
            return Err(overflow("cannot convert float infinity to integer"));
        }
        let intpart = num.trunc();
        let fracpart = num - intpart;
        if intpart.abs() >= EXACT_LIMIT {
            // A value this large always exceeds the C `int` for days (branches that cancel each other out are not
            // supported).
            return Err(overflow(C_INT_OVERFLOW));
        }
        // `PyLong_FromDouble(intpart)`: a whole f64 below 1e24 is exact in i128.
        #[allow(clippy::cast_possible_truncation)]
        let ip = intpart as i128;
        x += ip * factor;
        if fracpart == 0.0 {
            continue;
        }
        #[allow(clippy::cast_precision_loss)]
        let dnum = factor as f64 * fracpart;
        let ip2 = dnum.trunc();
        let frac2 = dnum - ip2;
        #[allow(clippy::cast_possible_truncation)]
        let ip2 = ip2 as i128;
        x += ip2;
        leftover += frac2;
    }
    if leftover != 0.0 {
        let mut whole = leftover.round();
        if (whole - leftover).abs() == 0.5 {
            let odd = f64::from(u8::from(x.rem_euclid(2) == 1));
            whole = 2.0 * ((leftover + odd) * 0.5).round() - odd;
        }
        #[allow(clippy::cast_possible_truncation)]
        let w = whole as i128;
        x += w;
    }
    // `microseconds_to_delta_ex`.
    let days_total = x.div_euclid(86_400_000_000);
    let rem = x.rem_euclid(86_400_000_000);
    let d = i32::try_from(days_total).map_err(|_| overflow(C_INT_OVERFLOW))?;
    if d.unsigned_abs() > 999_999_999 {
        return Err(overflow(&format!(
            "days={d}; must have magnitude <= 999999999"
        )));
    }
    let rem = i64::try_from(rem).map_err(|_| overflow(C_INT_OVERFLOW))?;
    Ok(Duration::days(i64::from(d)) + Duration::microseconds(rem))
}

/// `convert_type_for_between_filters(s, set_time)` for text: `" " in s.strip()` -> `get_datetime(s)`, otherwise
/// `getdate(s)` (`""` = `today`, today in the system zone, from the caller) and then `datetime.combine(d, set_time)`.
/// None if `getdate`/`get_datetime` gives None.
pub fn convert_type_for_between_filters(
    s: &str,
    set_time: Time,
    today: Date,
    env: &ParseEnv,
) -> Result<Option<Parsed>, FrappeError> {
    if crate::pystr::py_strip(s).contains(' ') {
        return get_datetime(s, env);
    }
    let d = if s.is_empty() {
        Some(today)
    } else {
        getdate(s, env, false)?
    };
    Ok(d.map(|d| Parsed {
        naive: PrimitiveDateTime::new(d, set_time),
        tz: TzInfo::Naive,
    }))
}
