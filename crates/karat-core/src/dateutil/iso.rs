//! Port `fromisoformat` CPython 3.14 (`Modules/_datetimemodule.c`): `date.fromisoformat`, `time.fromisoformat`,
//! dan `datetime.fromisoformat`. Langkah pertama `utils/data.py:getdate`, `get_datetime`, dan `get_time` sebelum
//! jatuh ke `dateutil.parser.parse` ([`super::parse`]). Dipindah dari `karat-doc/src/format.rs` (M3 K30, temuan
//! review L1b-32/L1b-41/L1b-42) ke `karat-core` oleh S23 (M5) supaya `cast` (`karat-core`), mesin query
//! (`karat-db`), dan karat-doc memakai satu port yang sama; `karat_doc::format` mengekspor ulang.

use time::{Date, Month, PrimitiveDateTime};

/// `datetime.date.fromisoformat(s)` CPython 3.14 (`date_fromisoformat`): panjang teks (byte) harus 7, 8, atau 10,
/// lalu `parse_isoformat_date` (`YYYY-MM-DD`, `YYYYMMDD`, minggu ISO `YYYY-Www[-D]`/`YYYYWww[D]`) tanpa memeriksa
/// sisa teks (oracle: `"20261207xx"` = 2026-12-07), lalu `check_date_args` (tahun 1..9999). None = `ValueError`.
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

/// Waktu hasil `get_time`: jam, menit, detik, mikrodetik, dan offset zona (mikrodetik; None = naif).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PyTime {
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
    pub micro: u32,
    /// `utcoffset()` dalam mikrodetik (`|offset|` < 24 jam).
    pub offset: Option<i64>,
}

/// `utcoffset.days * 86400 + utcoffset.seconds` (detik dibulatkan ke bawah seperti normalisasi `timedelta`; yang
/// dibaca Babel `get_timezone_gmt`).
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

/// [`datetime_fromisoformat_us`] dengan offset dalam detik; offset berpecahan detik juga None (bentuk lama untuk
/// pemanggil yang hanya mengenal offset detik).
pub fn datetime_fromisoformat(s: &str) -> Option<(PrimitiveDateTime, Option<i32>)> {
    let (dt, off) = datetime_fromisoformat_us(s)?;
    match off {
        None => Some((dt, None)),
        Some(us) if us % 1_000_000 == 0 => Some((dt, Some(offset_floor_seconds(us)))),
        Some(_) => None,
    }
}

/// `datetime.datetime.fromisoformat(s)` CPython 3.14 (`Modules/_datetimemodule.c:datetime_fromisoformat`,
/// `_sanitize_isoformat_str`, `_find_isoformat_datetime_separator`, `parse_isoformat_date`, `parse_isoformat_time`,
/// `parse_hh_mm_ss_ff`; temuan review L1b-32, L1b-41, L1b-42): tanggal `YYYY-MM-DD`/`YYYYMMDD`/minggu ISO, satu byte
/// pemisah apa pun (karakter non-ASCII = lebih dari satu byte UTF-8, jadi gagal), waktu `HH[:MM[:SS[.f]]]` atau bentuk
/// dasar `HHMM[SS[.f]]` (pecahan hanya sesudah detik), zona `Z`/`±HH[:MM[:SS[.f]]]` dengan komponen di dalam rentang
/// (`|offset|` < 24 jam; offset dalam mikrodetik, boleh berpecahan detik), dan `24:00` = tengah malam hari
/// berikutnya. None = `ValueError` (upstream lalu mencoba `dateutil.parser.parse`, [`super::parse`]).
pub fn datetime_fromisoformat_us(s: &str) -> Option<(PrimitiveDateTime, Option<i64>)> {
    if s.chars().count() < 7 {
        return None;
    }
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

/// `_find_isoformat_datetime_separator(dtstr, len)`: posisi byte pemisah tanggal/waktu.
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

/// `parse_isoformat_date(dtstr, len)`: `(tahun, bulan, hari)` sebelum pemeriksaan rentang (`check_date_args`).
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
        // `iso_to_ymd`: minggu 1..52/53 dan hari 1..7.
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

/// `parse_isoformat_time(dtstr, dtlen)` untuk `datetime.fromisoformat` (tanpa awalan `T` milik
/// `time.fromisoformat`) ditambah `tzinfo_from_isoformat_results`: `(jam, menit, detik, mikrodetik, offset
/// mikrodetik)`.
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
    // `tzinfo_from_isoformat_results`: `new_delta(0, secs, sign * usec)` lalu `new_timezone` (nol = `timezone.utc`;
    // harus di antara -24 jam dan 24 jam; komponen menit/detik tidak dibatasi 59, diamati di oracle: `+00:99` = 5940
    // detik; `+00:00:00.5` = 0,5 detik, bukan UTC).
    let off = secs * 1_000_000 + sign * i64::from(tmicro);
    if off.abs() >= 86_400_000_000 {
        return None;
    }
    Some((hour, minute, second, micro, Some(off)))
}

/// `parse_hh_mm_ss_ff(tstr, tstr_end)`: `(rv, [jam, menit, detik, mikrodetik])`, rv 1 bila karakter setelah angka
/// bukan akhir teks; None untuk kode error negatif. Byte di luar teks dibaca sebagai NUL seperti C.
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
