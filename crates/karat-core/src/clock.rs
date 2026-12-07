//! Satu sumber waktu (D-2). Tidak ada `SystemTime::now()`/`OffsetDateTime::now_*` di luar modul ini.
//!
//! `frappe/utils/data.py:now_datetime`: `datetime.now(ZoneInfo(get_system_timezone())).replace(tzinfo=None)`,
//! dengan `get_system_timezone() = get_system_settings("time_zone") or "Asia/Kolkata"`. Konversi zona IANA
//! memakai `jiff` (database zoneinfo sistem, cadangan bundel); nilai tetap bertipe `time`.

use std::fmt;
use std::sync::Mutex;
use time::{OffsetDateTime, PrimitiveDateTime};

/// Zona bawaan upstream bila System Settings `time_zone` kosong.
pub const DEFAULT_TIME_ZONE: &str = "Asia/Kolkata";

pub trait Clock: Send + Sync + fmt::Debug {
    /// Waktu sekarang dalam UTC, presisi mikrodetik atau lebih.
    fn now_utc(&self) -> OffsetDateTime;
}

/// Jam sistem. Satu-satunya pemanggil `OffsetDateTime::now_utc()` di Karat.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now_utc(&self) -> OffsetDateTime {
        OffsetDateTime::now_utc()
    }
}

/// Jam tetap untuk uji; bisa dimajukan.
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
    /// `zoneinfo.ZoneInfoNotFoundError` di upstream.
    #[error("'No time zone found with key {0}'")]
    UnknownZone(String),
    #[error("waktu di luar rentang: {0}")]
    OutOfRange(String),
}

/// Konversi instan UTC ke waktu naive di zona IANA `tz`, dipotong ke mikrodetik (presisi `datetime`).
pub fn utc_to_zone(utc: OffsetDateTime, tz: &str) -> Result<PrimitiveDateTime, TzError> {
    let zone = jiff::tz::TimeZone::get(tz).map_err(|_| TzError::UnknownZone(tz.to_owned()))?;
    let micros = i64::try_from(utc.unix_timestamp_nanos().div_euclid(1000))
        .map_err(|e| TzError::OutOfRange(e.to_string()))?;
    let ts = jiff::Timestamp::from_microsecond(micros)
        .map_err(|e| TzError::OutOfRange(e.to_string()))?;
    let dt = ts.to_zoned_datetime(zone).datetime();
    let month =
        time::Month::try_from(dt.month() as u8).map_err(|e| TzError::OutOfRange(e.to_string()))?;
    let date = time::Date::from_calendar_date(i32::from(dt.year()), month, dt.day() as u8)
        .map_err(|e| TzError::OutOfRange(e.to_string()))?;
    let micro = u32::try_from(dt.subsec_nanosecond() / 1000)
        .map_err(|e| TzError::OutOfRange(e.to_string()))?;
    date.with_hms_micro(dt.hour() as u8, dt.minute() as u8, dt.second() as u8, micro)
        .map_err(|e| TzError::OutOfRange(e.to_string()))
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
    fn fixed_clock_maju() {
        let c = FixedClock::new(datetime!(2026-01-01 00:00 UTC));
        c.advance(time::Duration::seconds(90));
        assert_eq!(c.now_utc(), datetime!(2026-01-01 00:01:30 UTC));
    }
}
