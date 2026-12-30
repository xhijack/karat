//! `dateutil/parser/_parser.py:parser._parse` and `_build_naive`/`_build_tzaware` (python-dateutil 2.9.0.post0)
//! with the default `parserinfo`, without `tzinfos`, `fuzzy` off, `ignoretz` off.
//!
//! Function names and branches follow upstream so that they are easy to match line by line. `ValueError` and
//! `IndexError` inside `_parse` make the result None (`Unknown string format`); `decimal.InvalidOperation` escapes.

use super::lex;
use super::num::{Dec, DivisionImpossible, PyInt, py_float_ok, py_int};
use super::{DateutilError, Parsed, TzInfo};
use crate::pystr::py_str_isdigit;
use std::cmp::Ordering;
use time::{Date, Duration, Month, PrimitiveDateTime, Time};

/// Failure inside `_parse`.
#[derive(Debug)]
enum Fail {
    /// `ValueError`/`IndexError` (caught by `_parse`, result None).
    Value,
    /// `decimal.InvalidOperation` (escapes from `parse`).
    Invalid,
}

impl From<DivisionImpossible> for Fail {
    fn from(_: DivisionImpossible) -> Self {
        Fail::Invalid
    }
}

type R<T> = Result<T, Fail>;

/// The default `parserinfo` (tables `JUMP`, `WEEKDAYS`, `MONTHS`, `HMS`, `AMPM`, `UTCZONE`, `PERTAIN`), looked up by
/// `name.lower()`.
mod info {
    fn lower(name: &str) -> String {
        name.to_lowercase()
    }

    pub(super) fn jump(name: &str) -> bool {
        matches!(
            lower(name).as_str(),
            " " | "."
                | ","
                | ";"
                | "-"
                | "/"
                | "'"
                | "at"
                | "on"
                | "and"
                | "ad"
                | "m"
                | "t"
                | "of"
                | "st"
                | "nd"
                | "rd"
                | "th"
        )
    }

    pub(super) fn weekday(name: &str) -> Option<u8> {
        Some(match lower(name).as_str() {
            "mon" | "monday" => 0,
            "tue" | "tuesday" => 1,
            "wed" | "wednesday" => 2,
            "thu" | "thursday" => 3,
            "fri" | "friday" => 4,
            "sat" | "saturday" => 5,
            "sun" | "sunday" => 6,
            _ => return None,
        })
    }

    pub(super) fn month(name: &str) -> Option<i64> {
        Some(match lower(name).as_str() {
            "jan" | "january" => 1,
            "feb" | "february" => 2,
            "mar" | "march" => 3,
            "apr" | "april" => 4,
            "may" => 5,
            "jun" | "june" => 6,
            "jul" | "july" => 7,
            "aug" | "august" => 8,
            "sep" | "sept" | "september" => 9,
            "oct" | "october" => 10,
            "nov" | "november" => 11,
            "dec" | "december" => 12,
            _ => return None,
        })
    }

    pub(super) fn hms(name: &str) -> Option<u8> {
        Some(match lower(name).as_str() {
            "h" | "hour" | "hours" => 0,
            "m" | "minute" | "minutes" => 1,
            "s" | "second" | "seconds" => 2,
            _ => return None,
        })
    }

    pub(super) fn ampm(name: &str) -> Option<u8> {
        Some(match lower(name).as_str() {
            "am" | "a" => 0,
            "pm" | "p" => 1,
            _ => return None,
        })
    }

    pub(super) fn pertain(name: &str) -> bool {
        lower(name) == "of"
    }

    pub(super) fn utczone(name: &str) -> bool {
        matches!(lower(name).as_str(), "utc" | "gmt" | "z")
    }

    /// `parserinfo.tzoffset(name)`: `name in self._utczone` (lower-case keys, without `lower()`), then
    /// `TZOFFSET.get(name)` (empty).
    pub(super) fn tzoffset(name: &str) -> Option<i64> {
        matches!(name, "utc" | "gmt" | "z").then_some(0)
    }

    /// `parserinfo.UTCZONE` (the comparison `token in self.info.UTCZONE`, case-sensitive).
    pub(super) const UTCZONE: [&str; 4] = ["UTC", "GMT", "Z", "z"];
}

/// Label of `_ymd.append` (`'Y'`, `'M'`; `_parse` never passes `'D'`, so `dstridx` is always None, as
/// upstream).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Label {
    Y,
    M,
}

/// `_ymd`.
#[derive(Debug, Default)]
struct Ymd {
    vals: Vec<PyInt>,
    century_specified: bool,
    dstridx: Option<usize>,
    mstridx: Option<usize>,
    ystridx: Option<usize>,
}

/// `calendar.monthrange(year, month)[1]` for months 1..12; a year outside 1..9999 still uses `isleap(year)`.
fn days_in_month(year: &PyInt, month: i128) -> R<i128> {
    let leap = {
        let r4 = year.rem_euclid(4);
        let r100 = year.rem_euclid(100);
        let r400 = year.rem_euclid(400);
        r4 == 0 && (r100 != 0 || r400 == 0)
    };
    Ok(match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if leap {
                29
            } else {
                28
            }
        }
        _ => return Err(Fail::Value),
    })
}

impl Ymd {
    fn len(&self) -> usize {
        self.vals.len()
    }

    fn could_be_day(&self, value: &Dec) -> R<bool> {
        let in_range = |hi: i128| {
            value.cmp_i(1) != Ordering::Less
                && value.cmp_i(i64::try_from(hi).unwrap_or(i64::MAX)) != Ordering::Greater
        };
        if self.dstridx.is_some() {
            return Ok(false);
        }
        let Some(mi) = self.mstridx else {
            return Ok(in_range(31));
        };
        let month = self.vals.get(mi).ok_or(Fail::Value)?.get();
        let hi = match self.ystridx {
            None => days_in_month(&PyInt::small(2000), month)?,
            Some(yi) => days_in_month(self.vals.get(yi).ok_or(Fail::Value)?, month)?,
        };
        Ok(in_range(hi))
    }

    /// `append(val, label)` for text (`hasattr(val, '__len__')`).
    fn append_str(&mut self, val: &str, label: Option<Label>) -> R<()> {
        let mut label = label;
        if py_str_isdigit(val) && val.chars().count() > 2 {
            self.century_specified = true;
            if !matches!(label, None | Some(Label::Y)) {
                return Err(Fail::Value);
            }
            label = Some(Label::Y);
        }
        let n = py_int(val).ok_or(Fail::Value)?;
        self.push(n, label)
    }

    /// `append(val, label)` for `int` (month from its name).
    fn append_int(&mut self, val: i64, label: Option<Label>) -> R<()> {
        let mut label = label;
        if val > 100 {
            self.century_specified = true;
            if !matches!(label, None | Some(Label::Y)) {
                return Err(Fail::Value);
            }
            label = Some(Label::Y);
        }
        self.push(PyInt::small(val), label)
    }

    /// `append(val, label)` for `Decimal`.
    fn append_dec(&mut self, val: &Dec, label: Option<Label>) -> R<()> {
        let mut label = label;
        if val.cmp_i(100) == Ordering::Greater {
            self.century_specified = true;
            if !matches!(label, None | Some(Label::Y)) {
                return Err(Fail::Value);
            }
            label = Some(Label::Y);
        }
        self.push(val.trunc(), label)
    }

    fn push(&mut self, n: PyInt, label: Option<Label>) -> R<()> {
        self.vals.push(n);
        let idx = self.vals.len() - 1;
        let slot = match label {
            None => return Ok(()),
            Some(Label::M) => &mut self.mstridx,
            Some(Label::Y) => &mut self.ystridx,
        };
        if slot.is_some() {
            // `Month/Day/Year is already set`.
            return Err(Fail::Value);
        }
        *slot = Some(idx);
        Ok(())
    }

    fn at(&self, i: usize) -> R<PyInt> {
        self.vals.get(i).cloned().ok_or(Fail::Value)
    }

    /// `resolve_ymd(yearfirst, dayfirst)`.
    #[allow(clippy::type_complexity)]
    fn resolve(
        &self,
        yearfirst: bool,
        dayfirst: bool,
    ) -> R<(Option<PyInt>, Option<PyInt>, Option<PyInt>)> {
        let len_ymd = self.len();
        let strids: Vec<(char, usize)> = [
            ('y', self.ystridx),
            ('m', self.mstridx),
            ('d', self.dstridx),
        ]
        .into_iter()
        .filter_map(|(k, v)| v.map(|v| (k, v)))
        .collect();
        if (len_ymd == strids.len() && len_ymd > 0) || (len_ymd == 3 && strids.len() == 2) {
            // `_resolve_from_stridxs`.
            let mut strids = strids;
            if len_ymd == 3 && strids.len() == 2 {
                let missing = (0..3).find(|x| !strids.iter().any(|(_, v)| v == x));
                let key = ['y', 'm', 'd']
                    .into_iter()
                    .find(|k| !strids.iter().any(|(s, _)| s == k));
                if let (Some(v), Some(k)) = (missing, key) {
                    strids.push((k, v));
                }
            }
            let get = |k: char| -> R<Option<PyInt>> {
                match strids.iter().find(|(s, _)| *s == k) {
                    Some((_, i)) => Ok(Some(self.at(*i)?)),
                    None => Ok(None),
                }
            };
            return Ok((get('y')?, get('m')?, get('d')?));
        }
        let mstridx = self.mstridx;
        let gt = |v: &PyInt, n: i128| v.cmp_i(n) == Ordering::Greater;
        let le = |v: &PyInt, n: i128| v.cmp_i(n) != Ordering::Greater;
        let (mut year, mut month, mut day) = (None, None, None);
        if len_ymd > 3 {
            return Err(Fail::Value);
        } else if len_ymd == 1 || (mstridx.is_some() && len_ymd == 2) {
            let other;
            if let Some(mi) = mstridx {
                month = Some(self.at(mi)?);
                // `self[mstridx - 1]`: index -1 = the last element.
                other = self.at(if mi == 0 { len_ymd - 1 } else { mi - 1 })?;
            } else {
                other = self.at(0)?;
            }
            if len_ymd > 1 || mstridx.is_none() {
                if gt(&other, 31) {
                    year = Some(other);
                } else {
                    day = Some(other);
                }
            }
        } else if len_ymd == 2 {
            let (a, b) = (self.at(0)?, self.at(1)?);
            if gt(&a, 31) {
                year = Some(a);
                month = Some(b);
            } else if gt(&b, 31) {
                month = Some(a);
                year = Some(b);
            } else if dayfirst && le(&b, 12) {
                day = Some(a);
                month = Some(b);
            } else {
                month = Some(a);
                day = Some(b);
            }
        } else if len_ymd == 3 {
            let (a, b, c) = (self.at(0)?, self.at(1)?, self.at(2)?);
            match mstridx {
                Some(0) => {
                    if gt(&b, 31) {
                        (month, year, day) = (Some(a), Some(b), Some(c));
                    } else {
                        (month, day, year) = (Some(a), Some(b), Some(c));
                    }
                }
                Some(1) => {
                    if gt(&a, 31) || (yearfirst && le(&c, 31)) {
                        (year, month, day) = (Some(a), Some(b), Some(c));
                    } else {
                        (day, month, year) = (Some(a), Some(b), Some(c));
                    }
                }
                Some(2) => {
                    if gt(&b, 31) {
                        (day, year, month) = (Some(a), Some(b), Some(c));
                    } else {
                        (year, day, month) = (Some(a), Some(b), Some(c));
                    }
                }
                _ => {
                    if gt(&a, 31)
                        || self.ystridx == Some(0)
                        || (yearfirst && le(&b, 12) && le(&c, 31))
                    {
                        if dayfirst && le(&c, 12) {
                            (year, day, month) = (Some(a), Some(b), Some(c));
                        } else {
                            (year, month, day) = (Some(a), Some(b), Some(c));
                        }
                    } else if gt(&a, 12) || (dayfirst && le(&b, 12)) {
                        (day, month, year) = (Some(a), Some(b), Some(c));
                    } else {
                        (month, day, year) = (Some(a), Some(b), Some(c));
                    }
                }
            }
        }
        Ok((year, month, day))
    }
}

/// `parser._result`.
#[derive(Debug, Default)]
pub(crate) struct Res {
    year: Option<PyInt>,
    month: Option<PyInt>,
    day: Option<PyInt>,
    weekday: Option<u8>,
    hour: Option<PyInt>,
    minute: Option<PyInt>,
    second: Option<PyInt>,
    microsecond: Option<PyInt>,
    tzname: Option<String>,
    tzoffset: Option<PyInt>,
    ampm: Option<u8>,
    century_specified: bool,
}

impl Res {
    /// `len(res)`: the number of `__slots__` attributes that are not None.
    fn len(&self) -> usize {
        [
            self.year.is_some(),
            self.month.is_some(),
            self.day.is_some(),
            self.weekday.is_some(),
            self.hour.is_some(),
            self.minute.is_some(),
            self.second.is_some(),
            self.microsecond.is_some(),
            self.tzname.is_some(),
            self.tzoffset.is_some(),
            self.ampm.is_some(),
        ]
        .into_iter()
        .filter(|b| *b)
        .count()
    }
}

fn tok(l: &[String], i: usize) -> R<&str> {
    l.get(i).map(String::as_str).ok_or(Fail::Value)
}

/// Slice `s[a:b]` by code point (`b` None = to the end).
fn sl(s: &str, a: usize, b: Option<usize>) -> String {
    let it = s.chars().skip(a);
    match b {
        Some(b) => it.take(b.saturating_sub(a)).collect(),
        None => it.collect(),
    }
}

fn int_of(s: &str) -> R<PyInt> {
    py_int(s).ok_or(Fail::Value)
}

/// `_could_be_tzname(hour, tzname, tzoffset, token)`.
fn could_be_tzname(
    hour: &Option<PyInt>,
    tzname: &Option<String>,
    tzoffset: &Option<PyInt>,
    token: &str,
) -> bool {
    hour.is_some()
        && tzname.is_none()
        && tzoffset.is_none()
        && token.chars().count() <= 5
        && (token.chars().all(|c| c.is_ascii_uppercase()) || info::UTCZONE.contains(&token))
}

/// `_adjust_ampm(hour, ampm)`.
fn adjust_ampm(hour: PyInt, ampm: u8) -> PyInt {
    if hour.cmp_i(12) == Ordering::Less && ampm == 1 {
        hour.add(12)
    } else if hour.cmp_i(12) == Ordering::Equal && ampm == 0 {
        PyInt::small(0)
    } else {
        hour
    }
}

/// `_parse_min_sec(value)`.
fn parse_min_sec(value: &Dec) -> R<(PyInt, Option<PyInt>)> {
    let minute = value.trunc();
    let rem = value.rem1()?;
    let second = (!rem.is_zero()).then(|| rem.mul60().trunc());
    Ok((minute, second))
}

/// `_parsems(value)`.
fn parsems(value: &str) -> R<(PyInt, PyInt)> {
    if !value.contains('.') {
        return Ok((int_of(value)?, PyInt::small(0)));
    }
    let mut parts = value.split('.');
    let (Some(i), Some(f), None) = (parts.next(), parts.next(), parts.next()) else {
        return Err(Fail::Value);
    };
    let mut padded: String = f.to_owned();
    while padded.chars().count() < 6 {
        padded.push('0');
    }
    let six: String = padded.chars().take(6).collect();
    Ok((int_of(i)?, int_of(&six)?))
}

/// `_find_hms_idx(idx, tokens, info, allow_jump=True)`.
fn find_hms_idx(idx: usize, tokens: &[String]) -> Option<usize> {
    let len_l = tokens.len();
    let hms_at = |i: usize| tokens.get(i).and_then(|t| info::hms(t)).is_some();
    if idx + 1 < len_l && hms_at(idx + 1) {
        Some(idx + 1)
    } else if idx + 2 < len_l && tokens[idx + 1] == " " && hms_at(idx + 2) {
        Some(idx + 2)
    } else if idx > 0 && hms_at(idx - 1) {
        Some(idx - 1)
    } else if 1 < idx && idx == len_l - 1 && tokens[idx - 1] == " " && hms_at(idx - 2) {
        Some(idx - 2)
    } else {
        None
    }
}

/// `_assign_hms(res, value_repr, hms)`.
fn assign_hms(res: &mut Res, value_repr: &str, hms: u8) -> R<()> {
    let value = Dec::parse(value_repr).ok_or(Fail::Value)?;
    match hms {
        0 => {
            res.hour = Some(value.trunc());
            let rem = value.rem1()?;
            if !rem.is_zero() {
                res.minute = Some(rem.mul60().trunc());
            }
        }
        1 => {
            let (m, s) = parse_min_sec(&value)?;
            res.minute = Some(m);
            res.second = s;
        }
        2 => {
            let (s, us) = parsems(value_repr)?;
            res.second = Some(s);
            res.microsecond = Some(us);
        }
        _ => {}
    }
    Ok(())
}

/// `_parse_numeric_token(tokens, idx, info, ymd, res, fuzzy=False)`.
fn parse_numeric_token(tokens: &[String], idx: usize, ymd: &mut Ymd, res: &mut Res) -> R<usize> {
    let mut idx = idx;
    let value_repr = tokens[idx].as_str();
    let value = Dec::parse(value_repr).ok_or(Fail::Value)?;
    let len_li = value_repr.chars().count();
    let len_l = tokens.len();
    let s = value_repr;
    if ymd.len() == 3
        && matches!(len_li, 2 | 4)
        && res.hour.is_none()
        && (idx + 1 >= len_l || (tokens[idx + 1] != ":" && info::hms(&tokens[idx + 1]).is_none()))
    {
        // 19990101T23[59]
        res.hour = Some(int_of(&sl(s, 0, Some(2)))?);
        if len_li == 4 {
            res.minute = Some(int_of(&sl(s, 2, None))?);
        }
    } else if len_li == 6 || (len_li > 6 && s.chars().position(|c| c == '.') == Some(6)) {
        // YYMMDD or HHMMSS[.ss]
        if ymd.len() == 0 && !s.contains('.') {
            ymd.append_str(&sl(s, 0, Some(2)), None)?;
            ymd.append_str(&sl(s, 2, Some(4)), None)?;
            ymd.append_str(&sl(s, 4, None), None)?;
        } else {
            res.hour = Some(int_of(&sl(s, 0, Some(2)))?);
            res.minute = Some(int_of(&sl(s, 2, Some(4)))?);
            let (sec, us) = parsems(&sl(s, 4, None))?;
            res.second = Some(sec);
            res.microsecond = Some(us);
        }
    } else if matches!(len_li, 8 | 12 | 14) {
        // YYYYMMDD
        ymd.append_str(&sl(s, 0, Some(4)), Some(Label::Y))?;
        ymd.append_str(&sl(s, 4, Some(6)), None)?;
        ymd.append_str(&sl(s, 6, Some(8)), None)?;
        if len_li > 8 {
            res.hour = Some(int_of(&sl(s, 8, Some(10)))?);
            res.minute = Some(int_of(&sl(s, 10, Some(12)))?);
            if len_li > 12 {
                res.second = Some(int_of(&sl(s, 12, None))?);
            }
        }
    } else if let Some(hms_idx) = find_hms_idx(idx, tokens) {
        // HH[ ]h or MM[ ]m or SS[.ss][ ]s (`_parse_hms`)
        let label = info::hms(&tokens[hms_idx]).ok_or(Fail::Value)?;
        let hms = if hms_idx > idx {
            idx = hms_idx;
            label
        } else {
            label + 1
        };
        assign_hms(res, value_repr, hms)?;
    } else if idx + 2 < len_l && tokens[idx + 1] == ":" {
        // HH:MM[:SS[.ss]]
        res.hour = Some(value.trunc());
        let v2 = Dec::parse(&tokens[idx + 2]).ok_or(Fail::Value)?;
        let (minute, second) = parse_min_sec(&v2)?;
        res.minute = Some(minute);
        res.second = second;
        if idx + 4 < len_l && tokens[idx + 3] == ":" {
            let (sec, us) = parsems(&tokens[idx + 4])?;
            res.second = Some(sec);
            res.microsecond = Some(us);
            idx += 2;
        }
        idx += 2;
    } else if idx + 1 < len_l && matches!(tokens[idx + 1].as_str(), "-" | "/" | ".") {
        let sep = tokens[idx + 1].clone();
        ymd.append_str(value_repr, None)?;
        if idx + 2 < len_l && !info::jump(&tokens[idx + 2]) {
            if py_str_isdigit(&tokens[idx + 2]) {
                // 01-01[-01]
                ymd.append_str(&tokens[idx + 2], None)?;
            } else {
                // 01-Jan[-01]
                match info::month(&tokens[idx + 2]) {
                    Some(m) => ymd.append_int(m, Some(Label::M))?,
                    None => return Err(Fail::Value),
                }
            }
            if idx + 3 < len_l && tokens[idx + 3] == sep {
                let t4 = tok(tokens, idx + 4)?;
                match info::month(t4) {
                    Some(m) => ymd.append_int(m, Some(Label::M))?,
                    None => ymd.append_str(t4, None)?,
                }
                idx += 2;
            }
            idx += 1;
        }
        idx += 1;
    } else if idx + 1 >= len_l || info::jump(&tokens[idx + 1]) {
        match tokens.get(idx + 2).and_then(|t| info::ampm(t)) {
            Some(ampm) if idx + 2 < len_l => {
                // 12 am
                res.hour = Some(adjust_ampm(value.trunc(), ampm));
                idx += 1;
            }
            _ => ymd.append_dec(&value, None)?,
        }
        idx += 1;
    } else if let Some(ampm) = info::ampm(&tokens[idx + 1])
        && value.cmp_i(0) != Ordering::Less
        && value.cmp_i(24) == Ordering::Less
    {
        // 12am
        res.hour = Some(adjust_ampm(value.trunc(), ampm));
        idx += 1;
    } else if ymd.could_be_day(&value)? {
        ymd.append_dec(&value, None)?;
    } else {
        return Err(Fail::Value);
    }
    Ok(idx)
}

/// `parserinfo.convertyear(year, century_specified)` with `_year` = `current_year`.
fn convertyear(year: PyInt, century_specified: bool, current_year: i32) -> PyInt {
    let cy = i128::from(current_year);
    let century = cy.div_euclid(100) * 100;
    if year.cmp_i(100) == Ordering::Less && !century_specified {
        let mut y = year.add(century);
        if y.cmp_i(cy + 50) != Ordering::Less {
            y = y.add(-100);
        } else if y.cmp_i(cy - 50) == Ordering::Less {
            y = y.add(100);
        }
        y
    } else {
        year
    }
}

/// `parser._parse(timestr, dayfirst, yearfirst)`: `Ok(None)` = `(None, None)`.
fn parse_tokens(
    timestr: &str,
    dayfirst: bool,
    yearfirst: bool,
    current_year: i32,
) -> Result<Option<Res>, DateutilError> {
    match parse_res(timestr, dayfirst, yearfirst, current_year) {
        Ok(res) => Ok(Some(res)),
        Err(Fail::Value) => Ok(None),
        Err(Fail::Invalid) => Err(DateutilError::InvalidOperation),
    }
}

fn parse_res(timestr: &str, dayfirst: bool, yearfirst: bool, current_year: i32) -> R<Res> {
    let mut res = Res::default();
    let mut l = lex::split(timestr);
    let mut ymd = Ymd::default();
    let len_l = l.len();
    let mut i = 0;
    while i < len_l {
        let value_repr = l[i].clone();
        if py_float_ok(&value_repr) {
            i = parse_numeric_token(&l, i, &mut ymd, &mut res)?;
        } else if let Some(wd) = info::weekday(&l[i]) {
            res.weekday = Some(wd);
        } else if let Some(m) = info::month(&l[i]) {
            ymd.append_int(m, Some(Label::M))?;
            if i + 1 < len_l {
                if l[i + 1] == "-" || l[i + 1] == "/" {
                    // Jan-01[-99]
                    let sep = l[i + 1].clone();
                    ymd.append_str(tok(&l, i + 2)?, None)?;
                    if i + 3 < len_l && l[i + 3] == sep {
                        // Jan-01-99
                        ymd.append_str(tok(&l, i + 4)?, None)?;
                        i += 2;
                    }
                    i += 2;
                } else if i + 4 < len_l
                    && l[i + 1] == " "
                    && l[i + 3] == " "
                    && info::pertain(&l[i + 2])
                {
                    // Jan of 01
                    if py_str_isdigit(&l[i + 4]) {
                        let value = int_of(&l[i + 4])?;
                        let year = convertyear(value, false, current_year);
                        ymd.append_str(&year.to_string(), Some(Label::Y))?;
                    }
                    i += 4;
                }
            }
        } else if let Some(ampm) = info::ampm(&l[i]) {
            // `_ampm_valid(hour, ampm, fuzzy=False)`.
            let Some(hour) = res.hour.clone() else {
                return Err(Fail::Value);
            };
            if hour.cmp_i(0) == Ordering::Less || hour.cmp_i(12) == Ordering::Greater {
                return Err(Fail::Value);
            }
            res.hour = Some(adjust_ampm(hour, ampm));
            res.ampm = Some(ampm);
        } else if could_be_tzname(&res.hour, &res.tzname, &res.tzoffset, &l[i]) {
            res.tzname = Some(l[i].clone());
            res.tzoffset = info::tzoffset(&l[i]).map(PyInt::small);
            // "GMT+3" = UTC-3 (POSIX): the sign is reversed.
            if i + 1 < len_l && (l[i + 1] == "+" || l[i + 1] == "-") {
                l[i + 1] = if l[i + 1] == "+" { "-" } else { "+" }.to_owned();
                res.tzoffset = None;
                if info::utczone(&l[i]) {
                    res.tzname = None;
                }
            }
        } else if res.hour.is_some() && (l[i] == "+" || l[i] == "-") {
            let signal: i128 = if l[i] == "+" { 1 } else { -1 };
            let next = tok(&l, i + 1)?.to_owned();
            let len_li = next.chars().count();
            let (hour_offset, min_offset);
            if len_li == 4 {
                // -0300
                hour_offset = int_of(&sl(&next, 0, Some(2)))?;
                min_offset = int_of(&sl(&next, 2, None))?;
            } else if i + 2 < len_l && l[i + 2] == ":" {
                // -03:00
                hour_offset = int_of(&next)?;
                min_offset = int_of(tok(&l, i + 3)?)?;
                i += 2;
            } else if len_li <= 2 {
                // -[0]3
                hour_offset = int_of(&sl(&next, 0, Some(2)))?;
                min_offset = PyInt::small(0);
            } else {
                return Err(Fail::Value);
            }
            let total = hour_offset.mul(3600).add(min_offset.mul(60).get());
            res.tzoffset = Some(total.mul(signal));
            // Look for a zone name after the offset, e.g. "-03 (BRST)".
            if i + 5 < len_l
                && info::jump(&l[i + 2])
                && l[i + 3] == "("
                && l[i + 5] == ")"
                && l[i + 4].chars().count() >= 3
                && could_be_tzname(&res.hour, &res.tzname, &None, &l[i + 4])
            {
                res.tzname = Some(l[i + 4].clone());
                i += 4;
            }
            i += 1;
        } else if !info::jump(&l[i]) {
            return Err(Fail::Value);
        }
        i += 1;
    }
    let (year, month, day) = ymd.resolve(yearfirst, dayfirst)?;
    res.century_specified = ymd.century_specified;
    res.year = year;
    res.month = month;
    res.day = day;
    // `parserinfo.validate(res)`.
    if let Some(y) = res.year.take() {
        res.year = Some(convertyear(y, res.century_specified, current_year));
    }
    let tz_zero = res
        .tzoffset
        .as_ref()
        .is_some_and(|o| o.cmp_i(0) == Ordering::Equal);
    if (tz_zero && res.tzname.as_deref().is_none_or(str::is_empty))
        || matches!(res.tzname.as_deref(), Some("Z" | "z"))
    {
        res.tzname = Some("UTC".to_owned());
        res.tzoffset = Some(PyInt::small(0));
    } else if !tz_zero
        && res
            .tzname
            .as_deref()
            .is_some_and(|n| !n.is_empty() && info::utczone(n))
    {
        res.tzoffset = Some(PyInt::small(0));
    }
    Ok(res)
}

/// Errors of `datetime.replace`/`calendar.monthrange` in `_build_naive`.
enum BuildErr {
    /// `ValueError` (wrapped as `ParserError(str(e) + ": %s", timestr)`).
    Value(String),
    /// `OverflowError` (escapes).
    Overflow(String),
}

const C_INT_OVERFLOW: &str = "Python int too large to convert to C int";

/// `_build_naive(res, default)`.
fn build_naive(res: &Res, default: PrimitiveDateTime) -> Result<PrimitiveDateTime, BuildErr> {
    let d_year = PyInt::small(i64::from(default.year()));
    let d_month = PyInt::small(i64::from(u8::from(default.month())));
    let mut day = res.day.clone();
    if res.day.is_none() {
        let cyear = res.year.clone().unwrap_or(d_year.clone());
        let cmonth = res.month.clone().unwrap_or(d_month.clone());
        let m = cmonth.get();
        if !(1..=12).contains(&m) {
            return Err(BuildErr::Value(format!(
                "bad month number {cmonth}; must be 1-12"
            )));
        }
        let dim = days_in_month(&cyear, m)
            .map_err(|_| BuildErr::Value(format!("bad month number {cmonth}; must be 1-12")))?;
        if i128::from(default.day()) > dim {
            day = Some(PyInt::small(i64::try_from(dim).unwrap_or(31)));
        }
    }
    // Conversion of the C `int` arguments (order year, month, day, hour, minute, second, microsecond).
    let pick = |v: &Option<PyInt>, d: i64| -> Result<i32, BuildErr> {
        match v {
            None => Ok(i32::try_from(d).unwrap_or(0)),
            Some(p) => p
                .c_int()
                .ok_or_else(|| BuildErr::Overflow(C_INT_OVERFLOW.to_owned())),
        }
    };
    let year = pick(&res.year, i64::from(default.year()))?;
    let month = pick(&res.month, i64::from(u8::from(default.month())))?;
    let dday = pick(&day, i64::from(default.day()))?;
    let hour = pick(&res.hour, i64::from(default.hour()))?;
    let minute = pick(&res.minute, i64::from(default.minute()))?;
    let second = pick(&res.second, i64::from(default.second()))?;
    let micro = pick(&res.microsecond, i64::from(default.microsecond()))?;
    // `check_date_args` and then `check_time_args` (CPython 3.14).
    if !(1..=9999).contains(&year) {
        return Err(BuildErr::Value(format!(
            "year must be in 1..9999, not {year}"
        )));
    }
    if !(1..=12).contains(&month) {
        return Err(BuildErr::Value(format!(
            "month must be in 1..12, not {month}"
        )));
    }
    let m = Month::try_from(u8::try_from(month).unwrap_or(1))
        .map_err(|e| BuildErr::Value(e.to_string()))?;
    let dim = i32::from(m.length(year));
    if dday < 1 || dday > dim {
        return Err(BuildErr::Value(format!(
            "day {dday} must be in range 1..{dim} for month {month} in year {year}"
        )));
    }
    if !(0..=23).contains(&hour) {
        return Err(BuildErr::Value(format!(
            "hour must be in 0..23, not {hour}"
        )));
    }
    if !(0..=59).contains(&minute) {
        return Err(BuildErr::Value(format!(
            "minute must be in 0..59, not {minute}"
        )));
    }
    if !(0..=59).contains(&second) {
        return Err(BuildErr::Value(format!(
            "second must be in 0..59, not {second}"
        )));
    }
    if !(0..=999_999).contains(&micro) {
        return Err(BuildErr::Value(format!(
            "microsecond must be in 0..999999, not {micro}"
        )));
    }
    let to_u8 = |v: i32| u8::try_from(v).map_err(|e| BuildErr::Value(e.to_string()));
    let date = Date::from_calendar_date(year, m, to_u8(dday)?)
        .map_err(|e| BuildErr::Value(e.to_string()))?;
    let t = Time::from_hms_micro(
        to_u8(hour)?,
        to_u8(minute)?,
        to_u8(second)?,
        u32::try_from(micro).unwrap_or(0),
    )
    .map_err(|e| BuildErr::Value(e.to_string()))?;
    let mut naive = PrimitiveDateTime::new(date, t);
    // `naive + relativedelta(weekday=res.weekday)` if no day is given (`not res.day`).
    if let Some(wd) = res.weekday
        && res
            .day
            .as_ref()
            .is_none_or(|d| d.cmp_i(0) == Ordering::Equal)
    {
        let cur = i64::from(naive.weekday().number_days_from_monday());
        let jump = (7 - cur + i64::from(wd)).rem_euclid(7);
        naive = naive
            .checked_add(Duration::days(jump))
            .filter(|dt| dt.year() <= 9999)
            .ok_or_else(|| BuildErr::Overflow("date value out of range".to_owned()))?;
    }
    Ok(naive)
}

/// `_build_tzaware(naive, res, tzinfos=None)` with `time.tzname == ('UTC', 'UTC')` (oracle process without `TZ`).
fn build_tzaware(res: &Res) -> Result<TzInfo, DateutilError> {
    let name = res.tzname.as_deref().filter(|n| !n.is_empty());
    let off = res.tzoffset.as_ref();
    if name == Some("UTC") {
        return Ok(TzInfo::Local);
    }
    if off.is_some_and(|o| o.cmp_i(0) == Ordering::Equal) {
        return Ok(TzInfo::Utc);
    }
    if let Some(o) = off {
        // `tz.tzoffset(name, offset)` -> `timedelta(seconds=offset)`.
        let secs = o.get();
        let days = secs.div_euclid(86_400);
        if o.c_int().is_none() && i32::try_from(days).is_err() {
            return Err(DateutilError::Overflow(C_INT_OVERFLOW.to_owned()));
        }
        if i32::try_from(days).is_err() {
            return Err(DateutilError::Overflow(C_INT_OVERFLOW.to_owned()));
        }
        if days.abs() > 999_999_999 {
            return Err(DateutilError::Overflow(format!(
                "days={days}; must have magnitude <= 999999999"
            )));
        }
        return Ok(TzInfo::Offset {
            seconds: i64::try_from(secs).unwrap_or(i64::MAX),
            name: name.map(str::to_owned),
        });
    }
    // No zone, or an unknown zone name (`UnknownTimezoneWarning`): naive.
    Ok(TzInfo::Naive)
}

/// `parser.parse(timestr, default, dayfirst=..., yearfirst=...)` (`DEFAULTPARSER`).
pub(crate) fn parse(
    timestr: &str,
    default: PrimitiveDateTime,
    dayfirst: bool,
    yearfirst: bool,
    current_year: i32,
) -> Result<Parsed, DateutilError> {
    let parser_err = |template: &str| DateutilError::Parser {
        template: template.to_owned(),
        timestr: timestr.to_owned(),
    };
    let Some(res) = parse_tokens(timestr, dayfirst, yearfirst, current_year)? else {
        return Err(parser_err("Unknown string format: %s"));
    };
    if res.len() == 0 {
        return Err(parser_err("String does not contain a date: %s"));
    }
    let naive = match build_naive(&res, default) {
        Ok(n) => n,
        Err(BuildErr::Value(msg)) => return Err(parser_err(&format!("{msg}: %s"))),
        Err(BuildErr::Overflow(msg)) => return Err(DateutilError::Overflow(msg)),
    };
    let tz = build_tzaware(&res)?;
    Ok(Parsed { naive, tz })
}
