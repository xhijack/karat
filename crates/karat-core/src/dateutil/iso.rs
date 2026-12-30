//! Port of `fromisoformat` from CPython 3.14 (`Modules/_datetimemodule.c`): `date.fromisoformat`, `time.fromisoformat`,
//! and `datetime.fromisoformat`. The first step of `utils/data.py:getdate`, `get_datetime`, and `get_time` before they
//! fall back to `dateutil.parser.parse` ([`super::parse`]). Moved from `karat-doc/src/format.rs` (M3 K30, review
//! findings L1b-32/L1b-41/L1b-42) to `karat-core` by S23 (M5) so that `cast` (`karat-core`), the query engine
//! (`karat-db`), and karat-doc use one and the same port; `karat_doc::format` re-exports it.

use time::{Date, Month, PrimitiveDateTime};

/// CPython 3.14 `datetime.date.fromisoformat(s)` (`date_fromisoformat`): the text length (bytes) must be 7, 8, or 10,
/// then `parse_isoformat_date` (`YYYY-MM-DD`, `YYYYMMDD`, ISO week `YYYY-Www[-D]`/`YYYYWww[D]`) without checking the
/// rest of the text (oracle: `"20261207xx"` = 2026-12-07), then `check_date_args` (year 1..9999). None = `ValueError`.
pub fn date_fromisoformat(s: &str) -> Option<Date> {
    let bytes = s.as_bytes();
    if !matches!(bytes.len(), 7 | 8 | 10) {
        return None;
    }
    let (year, month, day) = parse_isoformat_date(bytes, bytes.len())?;
    if !(1..=9999).contains(&year) {
        return None;
    }
    Date::from_calendar_date(
        year,
        Month::try_from(u8::try_from(month).ok()?).ok()?,
        u8::try_from(day).ok()?,
    )
    .ok()
}

/// Time returned by `get_time`: hour, minute, second, microsecond, and zone offset (microseconds; None = naive).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PyTime {
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
    pub micro: u32,
    /// `utcoffset()` in microseconds (`|offset|` < 24 hours).
    pub offset: Option<i64>,
}

/// `utcoffset.days * 86400 + utcoffset.seconds` (seconds rounded down as `timedelta` normalises them; this is what
/// Babel's `get_timezone_gmt` reads).
pub fn offset_floor_seconds(offset_us: i64) -> i32 {
    i32::try_from(offset_us.div_euclid(1_000_000)).unwrap_or(0)
}

/// `datetime.time.fromisoformat(s)` (CPython 3.14 `_datetimemodule.c:time_fromisoformat`,
/// `parse_isoformat_time`, `parse_hh_mm_ss_ff`, `tzinfo_from_isoformat_results`). None = `ValueError`.
pub fn time_fromisoformat(s: &str) -> Option<PyTime> {
    let bytes = s.as_bytes();
    let start = usize::from(bytes.first() == Some(&b'T'));
    let end = bytes.len();
    if end <= start {
        return None;
    }
    let (mut hour, minute, second, micro, offset) = parse_isoformat_time(bytes, start, end)?;
    if hour == 24 {
        if minute == 0 && second == 0 && micro == 0 {
            hour = 0;
        } else {
            return None;
        }
    }
    if hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    Some(PyTime {
        hour: u8::try_from(hour).ok()?,
        minute: u8::try_from(minute).ok()?,
        second: u8::try_from(second).ok()?,
        micro,
        offset,
    })
}

/// [`datetime_fromisoformat_us`] with the offset in seconds; an offset with fractional seconds is None too (the old
/// form for callers that only know offsets in seconds).
pub fn datetime_fromisoformat(s: &str) -> Option<(PrimitiveDateTime, Option<i32>)> {
    let (dt, off) = datetime_fromisoformat_us(s)?;
    match off {
        None => Some((dt, None)),
        Some(us) if us % 1_000_000 == 0 => Some((dt, Some(offset_floor_seconds(us)))),
        Some(_) => None,
    }
}

/// CPython 3.14 `datetime.datetime.fromisoformat(s)` (`Modules/_datetimemodule.c:datetime_fromisoformat`,
/// `_sanitize_isoformat_str`, `_find_isoformat_datetime_separator`, `parse_isoformat_date`, `parse_isoformat_time`,
/// `parse_hh_mm_ss_ff`; review findings L1b-32, L1b-41, L1b-42): a date `YYYY-MM-DD`/`YYYYMMDD`/ISO week, any one byte
/// as separator (`_sanitize_isoformat_str` replaces the first non-ASCII character at character position 7, 8, or 10
/// with `T`; observed on the oracle: `"2026-01-01é10:00"` and `"20260101€1000"` = 2026-01-01 10:00, `"2026-01-01é"` and
/// `"2026-01-0é 10:00"` ValueError), a time `HH[:MM[:SS[.f]]]` or the basic form `HHMM[SS[.f]]` (fraction only after
/// the seconds), a zone `Z`/`±HH[:MM[:SS[.f]]]` with components in range (`|offset|` < 24 hours; offset in
/// microseconds, may have fractional seconds), and `24:00` = midnight of the next day. None = `ValueError` (upstream
/// then tries `dateutil.parser.parse`, [`super::parse`]).
pub fn datetime_fromisoformat_us(s: &str) -> Option<(PrimitiveDateTime, Option<i64>)> {
    if s.chars().count() < 7 {
        return None;
    }
    let sanitized;
    let s = match [7_usize, 8, 10]
        .iter()
        .find_map(|&pos| s.char_indices().nth(pos).filter(|(_, c)| !c.is_ascii()))
    {
        Some((i, c)) => {
            sanitized = format!("{}T{}", &s[..i], &s[i + c.len_utf8()..]);
            sanitized.as_str()
        }
        None => s,
    };
    let bytes = s.as_bytes();
    let len = bytes.len();
    let sep = find_isoformat_datetime_separator(bytes)?;
    let (mut year, mut month, mut day) = parse_isoformat_date(bytes, sep)?;
    let (mut hour, minute, second, micro, offset) = if len > sep {
        parse_isoformat_time(bytes, sep + 1, len)?
    } else {
        (0, 0, 0, 0, None)
    };
    if hour == 24 && month <= 12 {
        let dim = u32::from(
            Month::try_from(u8::try_from(month).ok()?)
                .ok()?
                .length(year),
        );
        if day <= dim {
            if minute == 0 && second == 0 && micro == 0 {
                hour = 0;
                day += 1;
                if day > dim {
                    day = 1;
                    month += 1;
                    if month > 12 {
                        month = 1;
                        year += 1;
                    }
                }
            } else {
                return None;
            }
        }
    }
    if !(1..=9999).contains(&year) || hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    let date = Date::from_calendar_date(
        year,
        Month::try_from(u8::try_from(month).ok()?).ok()?,
        u8::try_from(day).ok()?,
    )
    .ok()?;
    let t = time::Time::from_hms_micro(
        u8::try_from(hour).ok()?,
        u8::try_from(minute).ok()?,
        u8::try_from(second).ok()?,
        micro,
    )
    .ok()?;
    Some((PrimitiveDateTime::new(date, t), offset))
}

/// `_find_isoformat_datetime_separator(dtstr, len)`: byte position of the date/time separator.
fn find_isoformat_datetime_separator(b: &[u8]) -> Option<usize> {
    let len = b.len();
    let at = |i: usize| b.get(i).copied().unwrap_or(0);
    if len == 7 {
        return Some(7);
    }
    if at(4) == b'-' {
        if at(5) == b'W' {
            if len < 8 {
                return None;
            }
            if len > 8 && at(8) == b'-' {
                if len == 9 {
                    return None;
                }
                if len > 10 && at(10).is_ascii_digit() {
                    return Some(8);
                }
                return Some(10);
            }
            return Some(8);
        }
        return Some(10);
    }
    if at(4) == b'W' {
        let mut idx = 7;
        while idx < len && at(idx).is_ascii_digit() {
            idx += 1;
        }
        if idx < 9 {
            return Some(idx);
        }
        return Some(if idx % 2 == 0 { 7 } else { 8 });
    }
    Some(8)
}

/// `parse_isoformat_date(dtstr, len)`: `(year, month, day)` before the range check (`check_date_args`).
pub(crate) fn parse_isoformat_date(b: &[u8], len: usize) -> Option<(i32, u32, u32)> {
    let at = |i: usize| b.get(i).copied().unwrap_or(0);
    let digits = |p: usize, n: usize| -> Option<u32> {
        (0..n).try_fold(0u32, |v, i| {
            let c = at(p + i);
            c.is_ascii_digit().then(|| v * 10 + u32::from(c - b'0'))
        })
    };
    let year = digits(0, 4)?;
    let mut p = 4;
    let uses_separator = at(p) == b'-';
    if uses_separator {
        p += 1;
    }
    if at(p) == b'W' {
        p += 1;
        let week = digits(p, 2)?;
        p += 2;
        let iso_day = if p < len {
            if uses_separator {
                if at(p) != b'-' {
                    return None;
                }
                p += 1;
            }
            digits(p, 1)?
        } else {
            1
        };
        // `iso_to_ymd`: week 1..52/53 and day 1..7.
        if !(1..=7).contains(&iso_day) {
            return None;
        }
        let year = i32::try_from(year).ok()?;
        let weekday = time::Weekday::Monday.nth_next(u8::try_from(iso_day - 1).ok()?);
        let date = Date::from_iso_week_date(year, u8::try_from(week).ok()?, weekday).ok()?;
        return Some((
            date.year(),
            u32::from(u8::from(date.month())),
            u32::from(date.day()),
        ));
    }
    let month = digits(p, 2)?;
    p += 2;
    if uses_separator {
        if at(p) != b'-' {
            return None;
        }
        p += 1;
    }
    let day = digits(p, 2)?;
    Some((i32::try_from(year).ok()?, month, day))
}

/// `parse_isoformat_time(dtstr, dtlen)` for `datetime.fromisoformat` (without the `T` prefix of
/// `time.fromisoformat`) plus `tzinfo_from_isoformat_results`: `(hour, minute, second, microsecond, offset in
/// microseconds)`.
fn parse_isoformat_time(
    bytes: &[u8],
    start: usize,
    end: usize,
) -> Option<(u32, u32, u32, u32, Option<i64>)> {
    let at = |i: usize| bytes.get(i).copied().unwrap_or(0);
    let mut tz_pos = start;
    loop {
        if matches!(at(tz_pos), b'Z' | b'+' | b'-') {
            break;
        }
        tz_pos += 1;
        if tz_pos >= end {
            break;
        }
    }
    let (rv, [hour, minute, second, micro]) = parse_hh_mm_ss_ff(bytes, start, tz_pos)?;
    if tz_pos >= end {
        return (rv == 0).then_some((hour, minute, second, micro, None));
    }
    if at(tz_pos) == b'Z' {
        return (at(tz_pos + 1) == 0).then_some((hour, minute, second, micro, Some(0)));
    }
    let sign: i64 = if at(tz_pos) == b'-' { -1 } else { 1 };
    let (rv, [th, tm, ts, tmicro]) = parse_hh_mm_ss_ff(bytes, tz_pos + 1, end)?;
    if rv != 0 {
        return None;
    }
    let secs = sign * (i64::from(th) * 3600 + i64::from(tm) * 60 + i64::from(ts));
    // `tzinfo_from_isoformat_results`: `new_delta(0, secs, sign * usec)`, then `new_timezone` (zero = `timezone.utc`;
    // must be between -24 hours and 24 hours; the minute/second components are not limited to 59, observed on the
    // oracle: `+00:99` = 5940 seconds; `+00:00:00.5` = 0.5 seconds, not UTC).
    let off = secs * 1_000_000 + sign * i64::from(tmicro);
    if off.abs() >= 86_400_000_000 {
        return None;
    }
    Some((hour, minute, second, micro, Some(off)))
}

/// `parse_hh_mm_ss_ff(tstr, tstr_end)`: `(rv, [hour, minute, second, microsecond])`, rv 1 if the character after the
/// number is not the end of the text; None for a negative error code. A byte outside the text reads as NUL, as in C.
fn parse_hh_mm_ss_ff(bytes: &[u8], start: usize, end: usize) -> Option<(u8, [u32; 4])> {
    let at = |i: usize| bytes.get(i).copied().unwrap_or(0);
    let digits = |p: usize, n: usize| -> Option<u32> {
        let mut v = 0u32;
        for i in 0..n {
            let c = at(p + i);
            if !c.is_ascii_digit() {
                return None;
            }
            v = v * 10 + u32::from(c - b'0');
        }
        Some(v)
    };
    let mut vals = [0u32; 3];
    let mut p = start;
    let mut has_separator = true;
    for (i, slot) in vals.iter_mut().enumerate() {
        *slot = digits(p, 2)?;
        p += 2;
        let c = at(p);
        p += 1;
        if i == 0 {
            has_separator = c == b':';
        }
        if p >= end {
            let [h, m, s] = vals;
            return Some((u8::from(c != 0), [h, m, s, 0]));
        } else if has_separator && c == b':' {
            if i == 2 {
                return None;
            }
            continue;
        } else if c == b'.' || c == b',' {
            if i < 2 {
                return None;
            }
            break;
        } else if !has_separator {
            p -= 1;
        } else {
            return None;
        }
    }
    let to_parse = (end - p).min(6);
    if to_parse == 0 {
        return None;
    }
    let mut micro = digits(p, to_parse)?;
    p += to_parse;
    const CORRECTION: [u32; 5] = [100_000, 10_000, 1000, 100, 10];
    if to_parse < 6 {
        micro *= CORRECTION[to_parse - 1];
    }
    while at(p).is_ascii_digit() {
        p += 1;
    }
    let [h, m, s] = vals;
    Some((u8::from(at(p) != 0), [h, m, s, micro]))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Review findings L1b-32/L1b-41/L1b-42: `datetime.fromisoformat` compared with Python 3.14.8 of the oracle (11 Dec
    /// 2026, corpus `probe/dtc.py`): fraction only after the seconds, basic form `HHMM[SS]`, components of exactly 2
    /// digits, one-byte separator, offset < 24 hours, `24:00` next day, ISO week dates. An offset with a fraction
    /// (`+05:30:00.5`, accepted by Python) is None in the seconds API [`datetime_fromisoformat`] and real in
    /// [`datetime_fromisoformat_us`] (corpus `dateutil`). Moved from `karat-doc/src/format.rs` (S23).
    #[test]
    fn datetime_fromisoformat_like_cpython() {
        type Want = Option<(i32, u8, u8, u8, u8, u8, u32, Option<i32>)>;
        let cases: &[(&str, Want)] = &[
            (
                "2026-12-10 10:30:00",
                Some((2026, 12, 10, 10, 30, 0, 0, None)),
            ),
            (
                "2026-12-10T10:30:00.500000",
                Some((2026, 12, 10, 10, 30, 0, 500000, None)),
            ),
            ("2026-12-10", Some((2026, 12, 10, 0, 0, 0, 0, None))),
            ("20261210", Some((2026, 12, 10, 0, 0, 0, 0, None))),
            ("2026-12-10 10:30.5", None),
            ("2026-12-10 10:30,5", None),
            ("2026-12-10 10.5", None),
            ("2026-12-10 10:30:00+24:00", None),
            ("2026-12-10 10:30:00+2400", None),
            ("2026-12-10 10:30:00+99", None),
            ("2026-12-10 10:30:00-24:00", None),
            (
                "2026-12-10 10:30:00+0530",
                Some((2026, 12, 10, 10, 30, 0, 0, Some(19800))),
            ),
            ("2026-12-10 10:30:00+5", None),
            (
                "2026-12-10 10:30:00Z",
                Some((2026, 12, 10, 10, 30, 0, 0, Some(0))),
            ),
            (
                "2026-12-10 10:30:00-00:00",
                Some((2026, 12, 10, 10, 30, 0, 0, Some(0))),
            ),
            ("2026-12-10T0010", Some((2026, 12, 10, 0, 10, 0, 0, None))),
            ("2026-12-10T000005", Some((2026, 12, 10, 0, 0, 5, 0, None))),
            (
                "2026-12-10T000005.123456",
                Some((2026, 12, 10, 0, 0, 5, 123456, None)),
            ),
            ("2026-12-10 0005", Some((2026, 12, 10, 0, 5, 0, 0, None))),
            ("2026-12-10T0023", Some((2026, 12, 10, 0, 23, 0, 0, None))),
            ("2026-12-10T000023", Some((2026, 12, 10, 0, 0, 23, 0, None))),
            ("2026-12-10 000010:30:00", None),
            ("2026-12-10 000000:30:00.123456", None),
            ("2026-12-10 1", None),
            ("2026-12-10 9", None),
            ("2026-12-10 010", None),
            ("2026-12-10T1", None),
            ("2026-12-10x1:30", None),
            ("2026-12-10_10:30:5.123456", None),
            ("2026-12-10.1:30", None),
            ("2026-12-10,1:30", None),
            ("2026-12-10:1:30", None),
            ("2026-12-10a1:30", None),
            ("2026-12-10é1:30", None),
            ("2026-12-1001:30:00", None),
            ("2026-12-10 10:30:5,5", None),
            ("2026-12-10 10:30:5,123456", None),
            (
                "2026-12-10 10:30:05,5",
                Some((2026, 12, 10, 10, 30, 5, 500000, None)),
            ),
            ("2026-12-10 24:00", Some((2026, 12, 11, 0, 0, 0, 0, None))),
            ("2026-12-31 24:00:00", Some((2027, 1, 1, 0, 0, 0, 0, None))),
            ("9999-12-31 24:00", None),
            ("2026-12-10 24:00:01", None),
            ("2026-W50-1", Some((2026, 12, 7, 0, 0, 0, 0, None))),
            ("2026W501", Some((2026, 12, 7, 0, 0, 0, 0, None))),
            ("2026-W50", Some((2026, 12, 7, 0, 0, 0, 0, None))),
            ("2026W50", Some((2026, 12, 7, 0, 0, 0, 0, None))),
            ("2026-W50-1T10:00", Some((2026, 12, 7, 10, 0, 0, 0, None))),
            ("2026-W53-1", Some((2026, 12, 28, 0, 0, 0, 0, None))),
            (
                "2026-12-10 10:30:00+00:99",
                Some((2026, 12, 10, 10, 30, 0, 0, Some(5940))),
            ),
            ("2026-12-10 10", Some((2026, 12, 10, 10, 0, 0, 0, None))),
            ("2026-12-10T10:30:00.", None),
            ("2026-12-10T", None),
            (
                "2026-12-10 10:30:00.1234567",
                Some((2026, 12, 10, 10, 30, 0, 123456, None)),
            ),
            ("2026-02-30", None),
            ("2026-13-01", None),
            ("0000-01-01", None),
            ("2026-12-10 10:30:00 ", None),
            ("2026-12-10  10:30", None),
            ("07-12-2026", None),
            ("2026-1-1", None),
            (
                "2026-12-10 10:30:00.000001Z",
                Some((2026, 12, 10, 10, 30, 0, 1, Some(0))),
            ),
            (
                "2026-12-10T10:30:00+05",
                Some((2026, 12, 10, 10, 30, 0, 0, Some(18000))),
            ),
            (
                "2026-12-10T10:30+05:30",
                Some((2026, 12, 10, 10, 30, 0, 0, Some(19800))),
            ),
            (
                "2026-12-10T10+05:30",
                Some((2026, 12, 10, 10, 0, 0, 0, Some(19800))),
            ),
            ("2026121010", None),
            ("2026-12-1010:30", None),
            (
                "2026-12-10T10:30:00.5+01:00",
                Some((2026, 12, 10, 10, 30, 0, 500000, Some(3600))),
            ),
            ("2026-12-10 10:30:00Z ", None),
            (
                "2026-12-10T10:30Z",
                Some((2026, 12, 10, 10, 30, 0, 0, Some(0))),
            ),
            ("2026-12-10T25:00", None),
            ("2026-12-10T23:60", None),
            ("2026-12-10T10:30:60", None),
        ];
        for (s, want) in cases {
            let got = datetime_fromisoformat(s).map(|(dt, off)| {
                (
                    dt.year(),
                    u8::from(dt.month()),
                    dt.day(),
                    dt.hour(),
                    dt.minute(),
                    dt.second(),
                    dt.microsecond(),
                    off,
                )
            });
            assert_eq!(got, *want, "{s:?}");
        }
        assert_eq!(
            datetime_fromisoformat("2026-12-10 10:30:00+05:30:00.5"),
            None
        );
        assert_eq!(
            datetime_fromisoformat_us("2026-12-10 10:30:00+05:30:00.5").map(|(_, o)| o),
            Some(Some(19_800_500_000))
        );
    }

    #[test]
    fn time_fromisoformat_like_cpython() {
        let t = |s: &str| {
            time_fromisoformat(s).map(|t| (t.hour, t.minute, t.second, t.micro, t.offset))
        };
        assert_eq!(t("10:00:00"), Some((10, 0, 0, 0, None)));
        assert_eq!(t("10"), Some((10, 0, 0, 0, None)));
        assert_eq!(t("1000"), Some((10, 0, 0, 0, None)));
        assert_eq!(t("T1000"), Some((10, 0, 0, 0, None)));
        assert_eq!(t("10:00:00.5"), Some((10, 0, 0, 500_000, None)));
        assert_eq!(t("10:00:00.1234567"), Some((10, 0, 0, 123_456, None)));
        assert_eq!(t("10Z"), Some((10, 0, 0, 0, Some(0))));
        assert_eq!(t("10+07:00"), Some((10, 0, 0, 0, Some(25_200_000_000))));
        assert_eq!(t("100000Z"), Some((10, 0, 0, 0, Some(0))));
        assert_eq!(t("24:00"), Some((0, 0, 0, 0, None)));
        for bad in [
            "10:0",
            "1:00",
            "10:00:00.",
            "1",
            "1000.5",
            "10:00.5",
            "10.5",
            "   10:00",
            "23:60",
            "10:00:60",
            "10:00:00Z+07:00",
            "10:5",
            "25:00:00",
            "abc",
            "",
        ] {
            assert_eq!(t(bad), None, "{bad:?}");
        }
    }
}
