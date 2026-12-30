//! Python 3.14 built-in functions on numbers and text whose meaning differs in minijinja: `sum`, `round`,
//! `str.title`, `str.format`, and printf `%`. Independent of the template engine; `None` means that Python raises
//! an error or that the form is not ported yet.

use karat_core::json::py_float_repr;
use karat_core::pyrepr::py_repr_str;
use karat_doc::num;
use std::cmp::Ordering;

/// `int` or `float`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Num {
    Int(i128),
    Float(f64),
}

impl Num {
    pub(super) fn float(self) -> f64 {
        match self {
            Self::Int(i) => i as f64,
            Self::Float(f) => f,
        }
    }

    pub(super) fn abs(self) -> Option<Self> {
        match self {
            Self::Int(i) => i.checked_abs().map(Self::Int),
            Self::Float(f) => Some(Self::Float(f.abs())),
        }
    }

    /// Order as in Python: `int` and `float` are compared without rounding. `None` if there is a NaN.
    pub(super) fn order(self, other: Self) -> Option<Ordering> {
        match (self, other) {
            (Self::Int(a), Self::Int(b)) => Some(a.cmp(&b)),
            (Self::Float(a), Self::Float(b)) => a.partial_cmp(&b),
            (Self::Float(_), Self::Int(_)) => other.order(self).map(Ordering::reverse),
            (Self::Int(a), Self::Float(b)) => {
                let rest = 0.0.partial_cmp(&b.fract());
                // A fraction outside the `i128` range is clamped; the order stays the same.
                match a.cmp(&(b.trunc() as i128)) {
                    _ if b.is_infinite() => 0.0.partial_cmp(&b),
                    Ordering::Equal => rest,
                    whole => (!b.is_nan()).then_some(whole),
                }
            }
        }
    }

    /// `f(a, b)` on two `int`s, or `g(a, b)` if one of them is `float`. A non-finite result is an error or a complex
    /// number in Python.
    fn with(
        self,
        other: Self,
        f: impl Fn(i128, i128) -> Option<i128>,
        g: impl Fn(f64, f64) -> f64,
    ) -> Option<Self> {
        if let (Self::Int(a), Self::Int(b)) = (self, other) {
            return f(a, b).map(Self::Int);
        }
        let (a, b) = (self.float(), other.float());
        let found = g(a, b);
        let is_known = found.is_finite() || !a.is_finite() || !b.is_finite();
        is_known.then_some(Self::Float(found))
    }

    pub(super) fn add(self, other: Self) -> Option<Self> {
        self.with(other, i128::checked_add, |a, b| a + b)
    }

    pub(super) fn sub(self, other: Self) -> Option<Self> {
        self.with(other, i128::checked_sub, |a, b| a - b)
    }

    pub(super) fn mul(self, other: Self) -> Option<Self> {
        self.with(other, i128::checked_mul, |a, b| a * b)
    }

    /// `self / other`. Python divides an `int` above 2^53 without rounding it first.
    pub(super) fn div(self, other: Self) -> Option<Self> {
        let is_exact = |n: Self| match n {
            Self::Int(i) => i.unsigned_abs() <= 1 << f64::MANTISSA_DIGITS,
            Self::Float(_) => true,
        };
        let is_known = is_exact(self) && is_exact(other) && other.float() != 0.0;
        let (a, b) = (Self::Float(self.float()), Self::Float(other.float()));
        is_known.then(|| a.with(b, |_, _| None, |a, b| a / b))?
    }

    /// `self // other`, like `float_floor_div` for `float`.
    pub(super) fn floordiv(self, other: Self) -> Option<Self> {
        let is_other_side = |rest: f64, b: f64| rest != 0.0 && (rest < 0.0) != (b < 0.0);
        self.with(
            other,
            |a, b| {
                let whole = a.checked_div(b)?;
                Some(whole - i128::from(a % b != 0 && (a < 0) != (b < 0)))
            },
            |a, b| {
                let rest = a % b;
                let whole = (a - rest) / b - f64::from(is_other_side(rest, b));
                match whole.floor() {
                    _ if whole == 0.0 => 0.0_f64.copysign(a / b),
                    down if whole - down > 0.5 => down + 1.0,
                    down => down,
                }
            },
        )
        .filter(|_| other.float() != 0.0)
    }

    /// `self ** other`.
    pub(super) fn pow(self, other: Self) -> Option<Self> {
        match (self, other) {
            (Self::Int(a), Self::Int(b)) if b >= 0 => {
                a.checked_pow(u32::try_from(b).ok()?).map(Self::Int)
            }
            _ => Self::Float(self.float()).with(other, |_, _| None, f64::powf),
        }
    }

    /// `self % other`: the sign follows `other`.
    pub(super) fn rem(self, other: Self) -> Option<Self> {
        if let (Self::Int(a), Self::Int(b)) = (self, other) {
            let rest = a.checked_rem(b)?;
            let is_other_side = rest != 0 && (rest < 0) != (b < 0);
            return Some(Self::Int(if is_other_side { rest + b } else { rest }));
        }
        let (a, b) = (self.float(), other.float());
        if b == 0.0 {
            return None;
        }
        let rest = a % b;
        Some(Self::Float(match rest == 0.0 {
            true => 0.0_f64.copysign(b),
            false if (rest < 0.0) != (b < 0.0) => rest + b,
            false => rest,
        }))
    }
}

/// `str.isspace()` of one character.
pub(super) fn is_space(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
}

/// `float(s)`: `Some(None)` if Python raises `ValueError`, `None` if the form is not ported yet.
pub(super) fn parse_float(s: &str) -> Option<Option<f64>> {
    let s = s.trim_matches(is_space);
    // `1_000` and digits outside ASCII.
    let is_known = !s.contains('_') && !s.chars().any(|c| c.is_numeric() && !c.is_ascii());
    is_known.then(|| s.parse().ok())
}

/// `sum(values)`: `int`s are added exactly until there is a `float`; after that the sum is compensated.
pub(super) fn sum(values: impl IntoIterator<Item = Num>) -> Option<Num> {
    let mut values = values.into_iter();
    let mut whole = 0_i128;
    while let Some(value) = values.next() {
        match value {
            Num::Int(i) => whole = whole.checked_add(i)?,
            Num::Float(f) => {
                let first = whole as f64 + f;
                let rest = values.map(Num::float);
                return Some(Num::Float(num::sum(std::iter::once(first).chain(rest))));
            }
        }
    }
    Some(Num::Int(whole))
}

/// `round(value, digits)`; ties to even.
pub(super) fn round(value: Num, digits: i64) -> Option<Num> {
    let i = match value {
        Num::Float(f) => {
            let rounded = num::py_round(f, digits);
            // `OverflowError` in Python.
            return (rounded.is_finite() == f.is_finite()).then_some(Num::Float(rounded));
        }
        Num::Int(i) if digits >= 0 => return (i != i128::MIN).then_some(value),
        Num::Int(i) => i,
    };
    let Some(unit) = u32::try_from(digits.unsigned_abs())
        .ok()
        .and_then(|d| 10_i128.checked_pow(d))
    else {
        return Some(Num::Int(0));
    };
    let (down, rest) = (i.div_euclid(unit), i.rem_euclid(unit));
    let up = rest > unit / 2 || (rest == unit / 2 && down % 2 != 0);
    (down + i128::from(up)).checked_mul(unit).map(Num::Int)
}

/// `str.title()`: the first letter after every character that is not a letter.
pub(super) fn title(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_word = false;
    // Through the whole text, because the lower case form of sigma depends on its position.
    for (c, lower) in s.chars().zip(lowered(s)) {
        match in_word {
            true => out.push_str(&lower),
            false => titled(c, &mut out),
        }
        in_word = c.is_lowercase() || c.is_uppercase() || is_titlecase(c);
    }
    out
}

/// The Jinja2 `title` filter: the first letter after a space, `-`, or an opening bracket.
pub(super) fn title_words(s: &str) -> String {
    let is_gap = |c: char| is_space(c) || matches!(c, '-' | '(' | '{' | '[' | '<');
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(first) = rest.chars().next() {
        let end = rest.find(|c| is_gap(c) != is_gap(first));
        let (word, after) = rest.split_at(end.unwrap_or(rest.len()));
        out.extend(first.to_uppercase());
        out.push_str(
            &word
                .get(first.len_utf8()..)
                .unwrap_or_default()
                .to_lowercase(),
        );
        rest = after;
    }
    out
}

/// `str.capitalize()`.
pub(super) fn capitalize(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for (i, (c, lower)) in s.chars().zip(lowered(s)).enumerate() {
        match i {
            0 => titled(c, &mut out),
            _ => out.push_str(&lower),
        }
    }
    out
}

/// Each character of `s.lower()`, one per source character.
fn lowered(s: &str) -> impl Iterator<Item = String> + '_ {
    let is_letter = |c: char| c.is_alphabetic();
    s.char_indices().map(move |(at, c)| {
        let before = s.get(..at).and_then(|s| s.chars().next_back());
        let after = s.get(at + c.len_utf8()..).and_then(|s| s.chars().next());
        match c {
            'Σ' if before.is_some_and(is_letter) && !after.is_some_and(is_letter) => "ς".into(),
            c => c.to_lowercase().collect(),
        }
    })
}

fn is_titlecase(c: char) -> bool {
    matches!(c, 'ǅ' | 'ǈ' | 'ǋ' | 'ǲ')
}

fn titled(c: char, out: &mut String) {
    match c {
        'Ǆ' | 'ǅ' | 'ǆ' => out.push('ǅ'),
        'Ǉ' | 'ǈ' | 'ǉ' => out.push('ǈ'),
        'Ǌ' | 'ǋ' | 'ǌ' => out.push('ǋ'),
        'Ǳ' | 'ǲ' | 'ǳ' => out.push('ǲ'),
        // Georgian: its upper case is not its title case.
        'ა'..='ჿ' => out.push(c),
        _ => {
            let mut upper = c.to_uppercase();
            out.extend(upper.next());
            out.extend(upper.flat_map(char::to_lowercase));
        }
    }
}

/// The value being formatted.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Arg {
    Num(Num),
    Str(String),
    /// The `repr` of this text is `Markup('...')`: not ported yet.
    Markup(String),
    /// Another value: `str(v)` and `repr(v)` if already ported; only valid without a format spec.
    Other {
        str: String,
        repr: Option<String>,
    },
}

impl Arg {
    fn text(&self) -> String {
        match self {
            Self::Num(Num::Int(i)) => i.to_string(),
            Self::Num(Num::Float(f)) => py_float_repr(*f),
            Self::Str(s) | Self::Markup(s) | Self::Other { str: s, .. } => s.clone(),
        }
    }

    fn repr(&self) -> Option<String> {
        match self {
            Self::Str(s) => Some(py_repr_str(s)),
            Self::Markup(_) => None,
            Self::Other { repr, .. } => repr.clone(),
            Self::Num(_) => Some(self.text()),
        }
    }
}

/// Format spec: `[[fill]align][sign][#][0][width][grouping][.precision][type]`.
#[derive(Debug, Default, Clone)]
struct Spec {
    fill: Option<char>,
    align: Option<char>,
    sign: Option<char>,
    alternate: bool,
    zero: bool,
    width: usize,
    group: Option<char>,
    precision: Option<usize>,
    kind: Option<char>,
}

/// A larger width or precision is rejected: no print needs it.
const MAX_WIDTH: usize = 1000;

fn number(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) -> Option<Option<usize>> {
    let mut found = None;
    while let Some(d) = chars.peek().and_then(|c| c.to_digit(10)) {
        let value = found.unwrap_or(0) * 10 + d as usize;
        if value > MAX_WIDTH {
            return None;
        }
        found = Some(value);
        chars.next();
    }
    Some(found)
}

impl Spec {
    fn parse(source: &str) -> Option<Self> {
        let mut spec = Self::default();
        let is_align = |c: &char| matches!(c, '<' | '>' | '^' | '=');
        let mut chars = source.chars().peekable();
        if source.chars().nth(1).as_ref().is_some_and(is_align) {
            spec.fill = chars.next();
        }
        spec.align = chars.next_if(is_align);
        spec.sign = chars.next_if(|c| matches!(c, '+' | '-' | ' '));
        spec.alternate = chars.next_if_eq(&'#').is_some();
        spec.zero = chars.next_if_eq(&'0').is_some();
        spec.width = number(&mut chars)?.unwrap_or(0);
        spec.group = chars.next_if(|c| matches!(c, ',' | '_'));
        if chars.next_if_eq(&'.').is_some() {
            spec.precision = Some(number(&mut chars)??);
        }
        spec.kind = chars.next();
        match chars.next() {
            Some(_) => None,
            None => Some(spec),
        }
    }

    fn pad(&self, text: &str, default: char) -> String {
        let missing = self.width.saturating_sub(text.chars().count());
        let left = match self.align.unwrap_or(default) {
            '<' => 0,
            '^' => missing / 2,
            _ => missing,
        };
        let fill = |n: usize| self.fill.unwrap_or(' ').to_string().repeat(n);
        format!("{}{text}{}", fill(left), fill(missing - left))
    }

    fn str(&self, text: &str) -> Option<String> {
        if self.sign.is_some() || self.alternate || self.group.is_some() {
            return None;
        }
        if self.align == Some('=') || !matches!(self.kind, None | Some('s')) {
            return None;
        }
        let text: String = text
            .chars()
            .take(self.precision.unwrap_or(usize::MAX))
            .collect();
        let zeros = Self {
            fill: self.fill.or(self.zero.then_some('0')),
            ..self.clone()
        };
        Some(zeros.pad(&text, '<'))
    }

    /// The sign, prefix, zero padding, and thousands separators around `digits` (without a sign).
    fn number(&self, is_negative: bool, prefix: &str, digits: &str) -> String {
        let sign = match (is_negative, self.sign) {
            (true, _) => "-",
            (false, Some('+')) => "+",
            (false, Some(' ')) => " ",
            _ => "",
        };
        let is_digit = |c: char| c.is_ascii_hexdigit();
        let is_hex = matches!(self.kind, Some('x' | 'X' | 'b' | 'o'));
        let whole = match is_hex {
            true => digits.len(),
            false => digits
                .find(|c: char| !c.is_ascii_digit())
                .unwrap_or(digits.len()),
        };
        let (whole, rest) = digits.split_at(whole);
        let head = format!("{sign}{prefix}");
        let size = if is_hex { 4 } else { 3 };
        let zeros = self.zero && self.align.is_none() || self.align == Some('=');
        let fill = self.fill.unwrap_or(if self.zero { '0' } else { ' ' });
        let grouped = |whole: &str| match self.group {
            Some(mark) if whole.chars().all(is_digit) => group(whole, mark, size),
            _ => whole.to_owned(),
        };
        if zeros && fill == '0' {
            let room = self.width.saturating_sub(head.len() + rest.len());
            let mut whole = whole.to_owned();
            while grouped(&whole).len() < room {
                whole.insert(0, '0');
            }
            return format!("{head}{}{rest}", grouped(&whole));
        }
        let body = format!("{}{rest}", grouped(whole));
        if zeros {
            let missing = self.width.saturating_sub(head.len() + body.chars().count());
            return format!("{head}{}{body}", fill.to_string().repeat(missing));
        }
        let padded = Self {
            fill: Some(fill),
            ..self.clone()
        };
        padded.pad(&format!("{head}{body}"), '>')
    }

    fn int(&self, value: i128) -> Option<String> {
        let kind = self.kind.unwrap_or('d');
        if matches!(kind, 'e' | 'E' | 'f' | 'F' | 'g' | 'G' | '%') {
            return self.float(value as f64);
        }
        if self.precision.is_some() || (self.group == Some(',') && kind != 'd') {
            return None;
        }
        let size = value.unsigned_abs();
        let (prefix, digits) = match kind {
            'd' => ("", size.to_string()),
            'x' => ("0x", format!("{size:x}")),
            'X' => ("0X", format!("{size:X}")),
            'o' => ("0o", format!("{size:o}")),
            'b' => ("0b", format!("{size:b}")),
            _ => return None,
        };
        let prefix = if self.alternate { prefix } else { "" };
        Some(self.number(value < 0, prefix, &digits))
    }

    fn float(&self, value: f64) -> Option<String> {
        if self.alternate {
            return None;
        }
        let size = value.abs();
        if !size.is_finite() {
            let name = if size.is_nan() { "nan" } else { "inf" };
            let is_known = matches!(self.kind, None | Some('e' | 'f' | 'g'));
            let zeros = self.zero || self.align == Some('=');
            return (is_known && !zeros)
                .then(|| self.number(value.is_sign_negative() && !size.is_nan(), "", name));
        }
        let precision = self.precision.unwrap_or(6);
        let digits = match self.kind {
            // With a precision, the rules are a mix of `g` and `repr`.
            None if self.precision.is_some() => return None,
            None => py_float_repr(size),
            Some('f' | 'F') => format!("{size:.precision$}"),
            Some('%') => format!("{:.precision$}%", size * 100.0),
            Some('e') => exponent(size, precision),
            Some('E') => exponent(size, precision).to_uppercase(),
            Some('g') => general(size, precision),
            Some('G') => general(size, precision).to_uppercase(),
            Some(_) => return None,
        };
        Some(self.number(value.is_sign_negative(), "", &digits))
    }

    fn format(&self, value: &Arg) -> Option<String> {
        match value {
            Arg::Num(Num::Int(i)) => self.int(*i),
            Arg::Num(Num::Float(f)) => self.float(*f),
            Arg::Str(s) | Arg::Markup(s) => self.str(s),
            Arg::Other { .. } => None,
        }
    }
}

fn group(digits: &str, mark: char, size: usize) -> String {
    let mut out = String::with_capacity(digits.len() * 2);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(size) {
            out.push(mark);
        }
        out.push(c);
    }
    out
}

/// `format(f, ".<precision>e")`.
fn exponent(f: f64, precision: usize) -> String {
    let text = format!("{f:.precision$e}");
    match text.split_once('e') {
        Some((digits, exp)) => {
            let (sign, exp) = exp.strip_prefix('-').map_or(('+', exp), |e| ('-', e));
            format!("{digits}e{sign}{exp:0>2}")
        }
        None => text,
    }
}

/// `format(f, ".<precision>g")`.
fn general(f: f64, precision: usize) -> String {
    let precision = precision.max(1);
    let scientific = exponent(f, precision - 1);
    let (digits, exp) = scientific.split_once('e').unwrap_or((&scientific, "0"));
    let trim = |s: &str| match s.contains('.') {
        true => s.trim_end_matches('0').trim_end_matches('.').to_owned(),
        false => s.to_owned(),
    };
    let places = exp.parse::<i64>().unwrap_or(0);
    match usize::try_from(precision as i64 - 1 - places) {
        Ok(decimals) if places >= -4 => trim(&format!("{f:.decimals$}")),
        _ => format!("{}e{exp}", trim(digits)),
    }
}

/// `template.format(*args, **kwargs)`; `named` looks up named arguments.
pub(super) fn format(
    template: &str,
    args: &[Arg],
    named: impl Fn(&str) -> Option<Arg>,
) -> Option<String> {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    let (mut next, mut explicit) = (0_usize, false);
    while let Some(at) = rest.find(['{', '}']) {
        let (text, tail) = rest.split_at(at);
        out.push_str(text);
        if let Some(after) = tail.strip_prefix("{{").or(tail.strip_prefix("}}")) {
            out.push_str(tail.get(..1)?);
            rest = after;
            continue;
        }
        let (field, after) = tail.strip_prefix('{')?.split_once('}')?;
        rest = after;
        // `{:{width}}`.
        if field.contains('{') {
            return None;
        }
        let (field, spec) = field.split_once(':').unwrap_or((field, ""));
        let (name, conversion) = match field.split_once('!') {
            Some((name, conversion)) => (name, Some(conversion)),
            None => (field, None),
        };
        // Automatic and written numbers must not be mixed.
        let value = if name.is_empty() {
            next += 1;
            (!explicit).then(|| args.get(next - 1).cloned())??
        } else if name.bytes().all(|b| b.is_ascii_digit()) {
            explicit = true;
            (next == 0).then(|| args.get(name.parse::<usize>().ok()?).cloned())??
        } else if name.contains(['.', '[']) {
            return None;
        } else {
            named(name)?
        };
        let value = match conversion {
            None => value,
            Some("s") => Arg::Str(value.text()),
            Some("r") => Arg::Str(value.repr()?),
            Some(_) => return None,
        };
        out.push_str(&match spec {
            "" => value.text(),
            spec => Spec::parse(spec)?.format(&value)?,
        });
    }
    out.push_str(rest);
    Some(out)
}

/// `template % args`; `%(name)s` is not ported yet.
pub(super) fn percent(template: &str, args: &[Arg]) -> Option<String> {
    let mut out = String::with_capacity(template.len());
    let mut args = args.iter();
    let mut chars = template.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        let mut spec = Spec::default();
        while let Some(flag) = chars.next_if(|c| "-+ 0#".contains(*c)) {
            match flag {
                '-' => spec.align = Some('<'),
                '+' => spec.sign = Some('+'),
                ' ' => spec.sign = spec.sign.or(Some(' ')),
                '0' => spec.zero = true,
                _ => spec.alternate = true,
            }
        }
        spec.width = number(&mut chars)?.unwrap_or(0);
        if chars.next_if_eq(&'.').is_some() {
            spec.precision = Some(number(&mut chars)?.unwrap_or(0));
        }
        let kind = chars.next()?;
        if kind == '%' {
            // `%5%` and similar are unusual.
            let is_plain = spec.width == 0 && spec.precision.is_none();
            is_plain.then(|| out.push('%'))?;
            continue;
        }
        let value = args.next()?.clone();
        // `-` beats `0`.
        spec.zero &= spec.align.is_none();
        out.push_str(&match (kind, value) {
            ('s' | 'r', value) => Spec {
                align: spec.align.or(Some('>')),
                precision: spec.precision,
                width: spec.width,
                ..Spec::default()
            }
            .str(&match kind {
                's' => value.text(),
                _ => value.repr()?,
            })?,
            ('d' | 'i' | 'u', Arg::Num(value)) if spec.precision.is_none() => {
                let value = match value {
                    Num::Int(i) => i,
                    Num::Float(f) if f.is_finite() && f.abs() < 1e30 => f.trunc() as i128,
                    Num::Float(_) => return None,
                };
                Spec {
                    alternate: false,
                    ..spec
                }
                .int(value)?
            }
            ('e' | 'E' | 'f' | 'F' | 'g' | 'G', Arg::Num(value)) => {
                spec.kind = Some(kind);
                spec.float(value.float())?
            }
            _ => return None,
        });
    }
    // "not all arguments converted during string formatting".
    match args.next() {
        Some(_) => None,
        None => Some(out),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value as Json;

    /// Recorded from Python 3.14 by `tests/gen_print_jinja.py`.
    const PYTHON: &str = include_str!("../../tests/data/python_format.json");

    fn num(v: &Json) -> Num {
        match (v.as_i64(), v.as_str()) {
            (Some(i), _) => Num::Int(i.into()),
            (_, Some(big)) => Num::Int(big.parse().unwrap()),
            _ => Num::Float(v.as_f64().unwrap()),
        }
    }

    fn arg(v: &Json) -> Arg {
        match v.as_str() {
            Some(s) => Arg::Str(s.to_owned()),
            None => Arg::Num(num(v)),
        }
    }

    fn args(v: &Json) -> Vec<Arg> {
        v.as_array().unwrap().iter().map(arg).collect()
    }

    fn text(v: &Json) -> &str {
        v.as_str().unwrap()
    }

    /// `None` is allowed anywhere (D-4), but only for the listed forms.
    #[test]
    fn matches_python() {
        let cases: Json = serde_json::from_str(PYTHON).unwrap();
        let of = |name: &str| cases[name].as_array().unwrap().clone();
        let (mut wrong, mut outside) = (Vec::new(), std::collections::BTreeSet::new());
        let mut check = |what: String, form: &str, got: Option<String>, expected: &Json| match (
            got,
            expected.as_str(),
        ) {
            (None, Some(_)) => {
                outside.insert(form.to_owned());
            }
            (got, expected) if got.as_deref() == expected => {}
            (got, expected) => wrong.push(format!("{what}: {got:?}, Python {expected:?}")),
        };
        for c in of("format") {
            let got = match text(&c[1]) {
                "" => Some(arg(&c[0]).text()),
                spec => Spec::parse(spec).and_then(|s| s.format(&arg(&c[0]))),
            };
            check(c.to_string(), text(&c[1]), got, &c[2]);
        }
        for c in of("percent") {
            let got = percent(text(&c[0]), &args(&c[1]));
            check(c.to_string(), text(&c[0]), got, &c[2]);
        }
        for c in of("method") {
            let got = format(text(&c[0]), &args(&c[1]), |name| c[2].get(name).map(arg));
            check(c.to_string(), text(&c[0]), got, &c[3]);
        }
        for c in of("title") {
            check(c.to_string(), "title", Some(title(text(&c[0]))), &c[1]);
            check(
                c.to_string(),
                "capitalize",
                Some(capitalize(text(&c[0]))),
                &c[2],
            );
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
        assert_eq!(Vec::from_iter(outside), OUTSIDE);
    }

    const OUTSIDE: [&str; 2] = ["%x", ".2"];

    #[test]
    fn sum_and_round() {
        let cases: Json = serde_json::from_str(PYTHON).unwrap();
        for c in cases["sum"].as_array().unwrap() {
            let values = c[0].as_array().unwrap().iter().map(num);
            assert_eq!(sum(values), Some(num(&c[1])), "{c}");
        }
        for c in cases["round"].as_array().unwrap() {
            let got = round(num(&c[0]), c[1].as_i64().unwrap());
            assert_eq!(got, Some(num(&c[2])), "{c}");
        }
    }
}
