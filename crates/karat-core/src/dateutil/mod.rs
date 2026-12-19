//! Port subset `dateutil.parser.parse` (python-dateutil 2.9.0.post0, `dateutil/parser/_parser.py`) yang dicapai
//! pembungkus tanggal Frappe (`frappe/utils/data.py:getdate`, `get_datetime`, `get_timedelta`, `to_timedelta`,
//! `get_time`, `convert_type_for_between_filters`), ditambah port `fromisoformat` CPython 3.14 ([`iso`]).
//!
//! Subset: `parserinfo` bawaan, `dayfirst`/`yearfirst`, tanpa `tzinfos`, `fuzzy`, `fuzzy_with_tokens`, `ignoretz`
//! (Frappe tidak pernah memakainya). Penentu hasil yang bergantung proses oracle dijadikan parameter eksplisit
//! ([`ParseEnv`]): `default` = `datetime.now()` lokal proses jam 00:00 (proses oracle berjalan tanpa `TZ`, jadi UTC;
//! preseden `karat-meta/src/loader.rs` dan `karat-doc/src/format.rs`), dan `parserinfo._year` (tahun saat modul
//! diimpor, dipakai `convertyear` untuk tahun dua digit). `time.tzname` proses oracle `('UTC', 'UTC')`: nama zona
//! `UTC` menjadi `tzlocal()`.
//!
//! Galat mengikuti kelas Python yang terlihat dari luar (`ParserError` 500 lewat `get_datetime`, `OverflowError`,
//! `decimal.InvalidOperation`); `getdate` mengubah `ParserError` menjadi `ValidationError` 417 bertitel `Invalid
//! Date` ([`data::getdate`]). Korpus emas `tests/data/dateutil_corpus.jsonl` dibangkitkan dari image oracle oleh
//! `oracle/scripts/gen_dateutil_corpus.py` dan diuji penuh di modul `tests` di bawah.
//!
//! python-dateutil berlisensi Apache-2.0 dan BSD-3-Clause (dual), lihat `THIRD_PARTY_NOTICES.md`; struktur
//! fungsi (`_timelex`, `_ymd`, `_parse`, `_build_naive`, `_build_tzaware`) dan nama cabang mengikuti upstream.

pub mod data;
pub mod iso;
mod lex;
mod num;
mod parser;

use crate::clock::{Clock, SystemClock};
use crate::{ExcType, FrappeError};
use time::{OffsetDateTime, PrimitiveDateTime, Time, UtcOffset};

/// `tzinfo` hasil parse.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TzInfo {
    /// Datetime naif (tanpa zona, atau nama zona yang tidak dikenal: `UnknownTimezoneWarning`).
    Naive,
    /// `dateutil.tz.tzlocal()`: nama zona sama dengan `time.tzname` proses oracle (`UTC`), offset 0.
    Local,
    /// `dateutil.tz.tzutc()` (offset 0, mis. `Z`, `GMT`, `+00:00`).
    Utc,
    /// `dateutil.tz.tzoffset(name, seconds)`: offset bukan nol. Offset tidak dibatasi 24 jam (dateutil tidak
    /// memeriksanya; `utcoffset()` baru menolaknya).
    Offset { seconds: i64, name: Option<String> },
    /// `datetime.timezone(timedelta(microseconds=...))` hasil `fromisoformat` (bukan dateutil), offset dalam
    /// mikrodetik (`|offset|` < 24 jam, boleh berpecahan detik).
    Fixed(i64),
}

impl TzInfo {
    /// Offset UTC dalam mikrodetik (None = naif). `tzlocal()` proses oracle = UTC.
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

/// `datetime.datetime` hasil parse: nilai naif (`replace(tzinfo=None)`) dan zonanya.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Parsed {
    pub naive: PrimitiveDateTime,
    pub tz: TzInfo,
}

/// `repr(timedelta(microseconds=us))` (`datetime.timedelta(days=.., seconds=.., microseconds=..)`, komponen nol
/// tidak ditulis, semuanya nol `datetime.timedelta(0)`).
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
    /// `dt.utcoffset()` dalam mikrodetik dengan pemeriksaan `call_utcoffset` CPython: offset `tzoffset` dateutil
    /// yang tidak di antara -24 jam dan 24 jam menjadi `ValueError` (setiap `str(dt)`, perbandingan, atau
    /// `astimezone` memanggilnya; diamati di image oracle).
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

    /// `str(dt)` = `dt.isoformat(" ")`: mikrodetik hanya bila bukan nol, offset `+HH:MM[:SS[.ffffff]]`.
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

/// Exception yang lolos dari `dateutil.parser.parse`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DateutilError {
    /// `ParserError(template, timestr)`: `args = (template, timestr)`, `str(e) = template % timestr`.
    Parser { template: String, timestr: String },
    /// `OverflowError` (konversi `int` C di `datetime.replace`, `date value out of range`, offset zona raksasa).
    Overflow(String),
    /// `decimal.InvalidOperation` (`Decimal % 1` dengan bagian bulat lebih dari 28 digit, `_parsems`/`_to_decimal`).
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

    /// Exception yang lolos ke `app.py:handle_exception` (500 tanpa `_server_messages`).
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

/// Bagian dari keadaan proses oracle yang menentukan hasil `parser.parse`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParseEnv {
    /// `default` `parser.parse`: `datetime.datetime.now().replace(hour=0, minute=0, second=0, microsecond=0)`
    /// (waktu lokal proses = UTC).
    pub default: PrimitiveDateTime,
    /// `parserinfo._year` (`time.localtime().tm_year` saat `dateutil.parser` diimpor). Karat memakai tahun jam
    /// sekarang; beda hanya bila proses oracle hidup melewati pergantian tahun (D-2).
    pub current_year: i32,
}

impl ParseEnv {
    /// Lingkungan untuk instan `now` (dikonversi ke UTC).
    pub fn at(now: OffsetDateTime) -> Self {
        let now = now.to_offset(UtcOffset::UTC);
        Self {
            default: PrimitiveDateTime::new(now.date(), Time::MIDNIGHT),
            current_year: now.year(),
        }
    }

    /// Lingkungan dari jam (`ctx.clock`).
    pub fn from_clock(clock: &dyn Clock) -> Self {
        Self::at(clock.now_utc())
    }

    /// Lingkungan dari jam sistem, untuk pemanggil tanpa `Ctx` (D-2: satu sumber waktu tetap [`SystemClock`]).
    pub fn process() -> Self {
        Self::from_clock(&SystemClock)
    }
}

/// `dateutil.parser.parse(timestr, dayfirst=dayfirst)` dengan `DEFAULTPARSER` (`yearfirst` False).
pub fn parse(timestr: &str, env: &ParseEnv, dayfirst: bool) -> Result<Parsed, DateutilError> {
    parser::parse(timestr, env.default, dayfirst, false, env.current_year)
}

#[cfg(test)]
mod tests;
