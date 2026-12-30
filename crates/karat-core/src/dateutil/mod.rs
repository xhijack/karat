//! Port of the subset of `dateutil.parser.parse` (python-dateutil 2.9.0.post0, `dateutil/parser/_parser.py`) that
//! Frappe's date wrappers reach (`frappe/utils/data.py:getdate`, `get_datetime`, `get_timedelta`, `to_timedelta`,
//! `get_time`, `convert_type_for_between_filters`), plus a port of `fromisoformat` from CPython 3.14 ([`iso`]).
//!
//! Subset: the default `parserinfo`, `dayfirst`/`yearfirst`, without `tzinfos`, `fuzzy`, `fuzzy_with_tokens`,
//! `ignoretz` (Frappe never uses them). What decides the result but depends on the oracle process is an explicit
//! parameter ([`ParseEnv`]): `default` = the process's local `datetime.now()` at 00:00 (the oracle process runs without
//! `TZ`, so UTC; precedent `karat-meta/src/loader.rs` and `karat-doc/src/format.rs`), and `parserinfo._year` (the year
//! when the module was imported, used by `convertyear` for two-digit years). `time.tzname` of the oracle process is
//! `('UTC', 'UTC')`: the zone name `UTC` becomes `tzlocal()`.
//!
//! Errors follow the Python classes that are visible from outside (`ParserError` 500 through `get_datetime`,
//! `OverflowError`, `decimal.InvalidOperation`); `getdate` turns `ParserError` into a `ValidationError` 417 with the
//! title `Invalid Date` ([`data::getdate`]). The golden corpus `tests/data/dateutil_corpus.jsonl` is generated from the
//! oracle image by `oracle/scripts/gen_dateutil_corpus.py` and tested in full in the `tests` module below.
//!
//! python-dateutil is licensed under Apache-2.0 and BSD-3-Clause (dual), see `THIRD_PARTY_NOTICES.md`; the structure of
//! the functions (`_timelex`, `_ymd`, `_parse`, `_build_naive`, `_build_tzaware`) and the branch names follow upstream.

pub mod data;
pub mod iso;
mod lex;
mod num;
mod parser;

use crate::clock::{Clock, SystemClock};
use crate::{ExcType, FrappeError};
use time::{OffsetDateTime, PrimitiveDateTime, Time, UtcOffset};

/// `tzinfo` of the parse result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TzInfo {
    /// Naive datetime (no zone, or an unknown zone name: `UnknownTimezoneWarning`).
    Naive,
    /// `dateutil.tz.tzlocal()`: the zone name equals `time.tzname` of the oracle process (`UTC`), offset 0.
    Local,
    /// `dateutil.tz.tzutc()` (offset 0, e.g. `Z`, `GMT`, `+00:00`).
    Utc,
    /// `dateutil.tz.tzoffset(name, seconds)`: non-zero offset. The offset is not limited to 24 hours (dateutil does not
    /// check it; only `utcoffset()` rejects it).
    Offset { seconds: i64, name: Option<String> },
    /// `datetime.timezone(timedelta(microseconds=...))` from `fromisoformat` (not dateutil), offset in
    /// microseconds (`|offset|` < 24 hours, may have fractional seconds).
    Fixed(i64),
}

impl TzInfo {
    /// UTC offset in microseconds (None = naive). `tzlocal()` of the oracle process = UTC.
    pub fn utcoffset_micros(&self) -> Option<i128> {
        match self {
            TzInfo::Naive => None,
            TzInfo::Local | TzInfo::Utc => Some(0),
            TzInfo::Offset { seconds, .. } => Some(i128::from(*seconds) * 1_000_000),
            TzInfo::Fixed(us) => Some(i128::from(*us)),
        }
    }

    /// `dt.tzinfo is not None`.
    pub fn is_aware(&self) -> bool {
        !matches!(self, TzInfo::Naive)
    }
}

/// `datetime.datetime` of the parse result: the naive value (`replace(tzinfo=None)`) and its zone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Parsed {
    pub naive: PrimitiveDateTime,
    pub tz: TzInfo,
}

/// `repr(timedelta(microseconds=us))` (`datetime.timedelta(days=.., seconds=.., microseconds=..)`, zero components
/// are not written, all zero gives `datetime.timedelta(0)`).
pub fn timedelta_repr(us: i128) -> String {
    let days = us.div_euclid(86_400_000_000);
    let secs = us.rem_euclid(86_400_000_000) / 1_000_000;
    let micros = us.rem_euclid(1_000_000);
    let mut parts = Vec::new();
    if days != 0 {
        parts.push(format!("days={days}"));
    }
    if secs != 0 {
        parts.push(format!("seconds={secs}"));
    }
    if micros != 0 {
        parts.push(format!("microseconds={micros}"));
    }
    if parts.is_empty() {
        return "datetime.timedelta(0)".to_owned();
    }
    format!("datetime.timedelta({})", parts.join(", "))
}

impl Parsed {
    /// `dt.utcoffset()` in microseconds with CPython's `call_utcoffset` check: a dateutil `tzoffset` offset
    /// that is not between -24 hours and 24 hours becomes a `ValueError` (every `str(dt)`, comparison, or
    /// `astimezone` calls it; observed in the oracle image).
    pub fn utcoffset(&self) -> Result<Option<i64>, FrappeError> {
        let Some(us) = self.tz.utcoffset_micros() else {
            return Ok(None);
        };
        if us.abs() >= 86_400_000_000 {
            return Err(FrappeError::new(
                ExcType::ValueError,
                format!(
                    "offset must be a timedelta strictly between -timedelta(hours=24) and timedelta(hours=24), not {}",
                    timedelta_repr(us)
                ),
            ));
        }
        Ok(i64::try_from(us).ok())
    }

    /// `str(dt)` = `dt.isoformat(" ")`: microseconds only if non-zero, offset `+HH:MM[:SS[.ffffff]]`.
    pub fn py_str(&self) -> Result<String, FrappeError> {
        let n = self.naive;
        let mut out = format!(
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
            n.year(),
            u8::from(n.month()),
            n.day(),
            n.hour(),
            n.minute(),
            n.second()
        );
        if n.microsecond() != 0 {
            out.push_str(&format!(".{:06}", n.microsecond()));
        }
        if let Some(us) = self.utcoffset()? {
            out.push_str(&format_offset(us));
        }
        Ok(out)
    }
}

/// `datetime._format_offset(off, sep=":")`.
pub fn format_offset(us: i64) -> String {
    let sign = if us < 0 { '-' } else { '+' };
    let a = us.unsigned_abs();
    let (h, rest) = (a / 3_600_000_000, a % 3_600_000_000);
    let (m, rest) = (rest / 60_000_000, rest % 60_000_000);
    let (sec, micro) = (rest / 1_000_000, rest % 1_000_000);
    let mut out = format!("{sign}{h:02}:{m:02}");
    if sec != 0 || micro != 0 {
        out.push_str(&format!(":{sec:02}"));
        if micro != 0 {
            out.push_str(&format!(".{micro:06}"));
        }
    }
    out
}

/// Exceptions that escape from `dateutil.parser.parse`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DateutilError {
    /// `ParserError(template, timestr)`: `args = (template, timestr)`, `str(e) = template % timestr`.
    Parser { template: String, timestr: String },
    /// `OverflowError` (conversion to C `int` in `datetime.replace`, `date value out of range`, a huge zone offset).
    Overflow(String),
    /// `decimal.InvalidOperation` (`Decimal % 1` with an integer part of more than 28 digits,
    /// `_parsems`/`_to_decimal`).
    InvalidOperation,
}

impl DateutilError {
    /// `str(e)`.
    pub fn message(&self) -> String {
        match self {
            DateutilError::Parser { template, timestr } => template.replacen("%s", timestr, 1),
            DateutilError::Overflow(m) => m.clone(),
            DateutilError::InvalidOperation => "[<class 'decimal.DivisionImpossible'>]".to_owned(),
        }
    }

    /// `isinstance(e, ParserError)`.
    pub fn is_parser_error(&self) -> bool {
        matches!(self, DateutilError::Parser { .. })
    }

    /// Exceptions that escape to `app.py:handle_exception` (500 without `_server_messages`).
    pub fn to_frappe(&self) -> FrappeError {
        let exc = match self {
            DateutilError::Parser { .. } => ExcType::ParserError,
            DateutilError::Overflow(_) => ExcType::OverflowError,
            DateutilError::InvalidOperation => ExcType::InvalidOperation,
        };
        FrappeError::new(exc, self.message())
    }
}

impl std::fmt::Display for DateutilError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message())
    }
}

impl std::error::Error for DateutilError {}

impl From<DateutilError> for FrappeError {
    fn from(e: DateutilError) -> Self {
        e.to_frappe()
    }
}

/// The part of the oracle process state that decides the result of `parser.parse`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParseEnv {
    /// `default` of `parser.parse`: `datetime.datetime.now().replace(hour=0, minute=0, second=0, microsecond=0)`
    /// (local time of the process = UTC).
    pub default: PrimitiveDateTime,
    /// `parserinfo._year` (`time.localtime().tm_year` when `dateutil.parser` is imported). Karat uses the year of the
    /// current clock; it only differs if the oracle process lives across a new year (D-2).
    pub current_year: i32,
}

impl ParseEnv {
    /// Environment for the instant `now` (converted to UTC).
    pub fn at(now: OffsetDateTime) -> Self {
        let now = now.to_offset(UtcOffset::UTC);
        Self {
            default: PrimitiveDateTime::new(now.date(), Time::MIDNIGHT),
            current_year: now.year(),
        }
    }

    /// Environment from a clock (`ctx.clock`).
    pub fn from_clock(clock: &dyn Clock) -> Self {
        Self::at(clock.now_utc())
    }

    /// Environment from the system clock, for callers without a `Ctx` (D-2: the single source of time is still
    /// [`SystemClock`]).
    pub fn process() -> Self {
        Self::from_clock(&SystemClock)
    }
}

/// `dateutil.parser.parse(timestr, dayfirst=dayfirst)` with `DEFAULTPARSER` (`yearfirst` False).
pub fn parse(timestr: &str, env: &ParseEnv, dayfirst: bool) -> Result<Parsed, DateutilError> {
    parser::parse(timestr, env.default, dayfirst, false, env.current_year)
}

#[cfg(test)]
mod tests;
