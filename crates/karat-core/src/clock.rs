//! The single source of time (D-2). No `SystemTime::now()`/`OffsetDateTime::now_*` outside this module.
//!
//! `frappe/utils/data.py:now_datetime`: `datetime.now(ZoneInfo(get_system_timezone())).replace(tzinfo=None)`,
//! with `get_system_timezone() = get_system_settings("time_zone") or "Asia/Kolkata"`. IANA zone conversion
//! uses `jiff` (the system zoneinfo database, with the bundled one as fallback); values keep their `time` types.

use std::fmt;
use std::sync::Mutex;
use time::{OffsetDateTime, PrimitiveDateTime};

/// Upstream's default zone if System Settings `time_zone` is empty.
pub const DEFAULT_TIME_ZONE: &str = "Asia/Kolkata";

pub trait Clock: Send + Sync + fmt::Debug {
    /// The current time in UTC, microsecond precision or better.
    fn now_utc(&self) -> OffsetDateTime;
}

/// System clock. The only caller of `OffsetDateTime::now_utc()` in Karat.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now_utc(&self) -> OffsetDateTime {
        OffsetDateTime::now_utc()
    }
}

/// Fixed clock for tests; can be advanced.
#[derive(Debug)]
pub struct FixedClock(Mutex<OffsetDateTime>);

impl FixedClock {
    pub fn new(at: OffsetDateTime) -> Self {
        Self(Mutex::new(at))
    }

    pub fn set(&self, at: OffsetDateTime) {
        match self.0.lock() {
            Ok(mut g) => *g = at,
            Err(p) => *p.into_inner() = at,
        }
    }

    pub fn advance(&self, by: time::Duration) {
        let now = self.now_utc();
        self.set(now + by);
    }
}

impl Clock for FixedClock {
    fn now_utc(&self) -> OffsetDateTime {
        match self.0.lock() {
            Ok(g) => *g,
            Err(p) => *p.into_inner(),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum TzError {
    /// `zoneinfo.ZoneInfoNotFoundError` upstream.
    #[error("'No time zone found with key {0}'")]
    UnknownZone(String),
    #[error("time out of range: {0}")]
    OutOfRange(String),
}

/// Convert a UTC instant to naive time in the IANA zone `tz`, truncated to microseconds (the precision of `datetime`).
pub fn utc_to_zone(utc: OffsetDateTime, tz: &str) -> Result<PrimitiveDateTime, TzError> {
    zoned(utc, tz).map(|(local, _)| local)
}

/// `str(convert_utc_to_timezone(utc, tz))` (`utils/data.py`): local time with its offset, UTC for an unknown zone.
pub fn utc_to_zone_text(utc: OffsetDateTime, tz: &str) -> Result<String, TzError> {
    let (local, offset) = match zoned(utc, tz) {
        Err(TzError::UnknownZone(_)) => zoned(utc, "UTC")?,
        other => other?,
    };
    Ok(format!(
        "{}{}",
        crate::value::py_str_datetime(&local),
        utc_offset_text(offset)
    ))
}

/// Suffix of `str(datetime)` with a fixed time zone (`+HH:MM`, seconds when present).
pub fn utc_offset_text(seconds: i32) -> String {
    let sign = if seconds < 0 { '-' } else { '+' };
    let s = seconds.unsigned_abs();
    let (h, m, sec) = (s / 3600, (s % 3600) / 60, s % 60);
    if sec == 0 {
        format!("{sign}{h:02}:{m:02}")
    } else {
        format!("{sign}{h:02}:{m:02}:{sec:02}")
    }
}

/// Local time and offset (seconds) of a UTC instant in the IANA zone `tz`.
fn zoned(utc: OffsetDateTime, tz: &str) -> Result<(PrimitiveDateTime, i32), TzError> {
    let zone = jiff::tz::TimeZone::get(tz).map_err(|_| TzError::UnknownZone(tz.to_owned()))?;
    let micros = i64::try_from(utc.unix_timestamp_nanos().div_euclid(1000))
        .map_err(|e| TzError::OutOfRange(e.to_string()))?;
    let ts = jiff::Timestamp::from_microsecond(micros)
        .map_err(|e| TzError::OutOfRange(e.to_string()))?;
    let local = ts.to_zoned_datetime(zone);
    let (dt, offset) = (local.datetime(), local.offset().seconds());
    let month =
        time::Month::try_from(dt.month() as u8).map_err(|e| TzError::OutOfRange(e.to_string()))?;
    let date = time::Date::from_calendar_date(i32::from(dt.year()), month, dt.day() as u8)
        .map_err(|e| TzError::OutOfRange(e.to_string()))?;
    let micro = u32::try_from(dt.subsec_nanosecond() / 1000)
        .map_err(|e| TzError::OutOfRange(e.to_string()))?;
    let local = date
        .with_hms_micro(dt.hour() as u8, dt.minute() as u8, dt.second() as u8, micro)
        .map_err(|e| TzError::OutOfRange(e.to_string()))?;
    Ok((local, offset))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use time::macros::datetime;

    #[test]
    fn jakarta_utc_plus_7() {
        let utc = datetime!(2026-12-07 04:39:21.778023 UTC);
        let local = utc_to_zone(utc, "Asia/Jakarta").unwrap();
        assert_eq!(local, datetime!(2026-12-07 11:39:21.778023));
        assert!(matches!(
            utc_to_zone(utc, "Nowhere/City"),
            Err(TzError::UnknownZone(_))
        ));
    }

    #[test]
    fn zone_text_has_the_offset() {
        let utc = datetime!(2026-12-29 05:32:18.629338 UTC);
        let text = |utc, tz| utc_to_zone_text(utc, tz).unwrap();
        assert_eq!(
            text(utc, "Asia/Jakarta"),
            "2026-12-29 12:32:18.629338+07:00"
        );
        assert_eq!(
            text(utc, "America/New_York"),
            "2026-12-29 00:32:18.629338-05:00"
        );
        assert_eq!(
            text(utc, "Nowhere/City"),
            "2026-12-29 05:32:18.629338+00:00"
        );
        assert_eq!(
            text(datetime!(2026-07-01 00:00 UTC), "Asia/Kolkata"),
            "2026-07-01 05:30:00+05:30"
        );
    }

    #[test]
    fn fixed_clock_advances() {
        let c = FixedClock::new(datetime!(2026-01-01 00:00 UTC));
        c.advance(time::Duration::seconds(90));
        assert_eq!(c.now_utc(), datetime!(2026-01-01 00:01:30 UTC));
    }
}
