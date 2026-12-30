//! Python operations and Jinja2 filters on print template values (K-M6-101).
//!
//! Only what is registered here and in [`super::jinja`] is served: minijinja runs `[...]`, `.name`, slices,
//! `%`, and its filters by its own rules, and the difference is not visible from outside. The operators are
//! inserted by [`super::rewrite`]. What is not served is answered with D-4 (STUB S-DESK-10).

use super::jinja::{
    DICT_METHODS, DictObj, equals, from_value, generator, is_dict, is_partial, is_tuple,
    is_undefined, order, special, str_of, text, write_repr,
};
use super::py::{self, Arg, Num};
use crate::www::env::unsupported;
use karat_core::urls;
use karat_doc::num;
use minijinja::value::{Enumerator, Kwargs, Object, ObjectRepr, Rest, Tuple, Value, ValueKind};
use minijinja::{Error, ErrorKind, State};
use std::fmt::Display;
use std::sync::Arc;

/// Filter arguments in the order of their names; `None` if not written.
type Args = [Option<Value>];
type Filter = fn(&Value, &Args) -> Result<Value, Error>;

pub(super) const ATTRIBUTE: &str = "karat_attr";
pub(super) const ITEM: &str = "karat_item";
pub(super) const SLICE: &str = "karat_slice";
/// What `for` iterates over.
pub(super) const LOOPED: &str = "karat_looped";

/// The filters with their argument names. Three names for `length`: `len` is Frappe's.
pub(super) const FILTERS: [(&str, &[&str], Filter); 34] = [
    (ATTRIBUTE, &["name"], |v, args| match string(args, 0) {
        Some(name) => attribute(v, name),
        None => refuse("attribute"),
    }),
    (ITEM, &["key"], |v, args| match given(args, 0) {
        Some(key) => item(v, key),
        None => item(v, &Value::from(())),
    }),
    (SLICE, &["start", "stop", "step"], slice),
    ("karat_add", &["other"], |v, args| binary(v, args, add)),
    ("karat_sub", &["other"], |v, args| {
        binary(v, args, |a, b| numbers(a, "-", b, Num::sub))
    }),
    ("karat_mul", &["other"], |v, args| binary(v, args, mul)),
    ("karat_div", &["other"], |v, args| {
        binary(v, args, |a, b| numbers(a, "/", b, Num::div))
    }),
    ("karat_floordiv", &["other"], |v, args| {
        binary(v, args, |a, b| numbers(a, "//", b, Num::floordiv))
    }),
    ("karat_pow", &["other"], |v, args| {
        binary(v, args, |a, b| numbers(a, "**", b, Num::pow))
    }),
    ("karat_rem", &["other"], |v, args| binary(v, args, rem)),
    // A sequence is read once and may be used more than once; the rest becomes a list.
    (LOOPED, &[], |v, _| {
        match special(v).is_none() && v.kind() == ValueKind::Seq {
            true => Ok(v.clone()),
            false => items(v).map(Value::from),
        }
    }),
    ("abs", &[], |v, _| match number(v).map(Num::abs) {
        Some(Some(n)) => Ok(from_num(n)),
        _ => refuse("abs"),
    }),
    ("count", &[], length),
    ("d", &["default_value", "boolean"], default),
    ("default", &["default_value", "boolean"], default),
    ("first", &[], |v, _| {
        Ok(items(v)?.into_iter().next().unwrap_or_default())
    }),
    ("float", &["default"], float),
    ("flt", &[], |v, _| Ok(num::flt(&from_value(v)).into())),
    (
        "groupby",
        &["attribute", "default", "case_sensitive"],
        group_by,
    ),
    ("int", &[], |v, _| cint(v)),
    ("join", &["d", "attribute"], join),
    ("last", &[], |v, _| match generator(v) {
        Some(_) => refuse("last of a select or map result"),
        None => Ok(items(v)?.into_iter().next_back().unwrap_or_default()),
    }),
    ("len", &[], length),
    ("length", &[], length),
    ("list", &[], |v, _| items(v).map(Value::from)),
    ("max", &["case_sensitive", "attribute"], |v, args| {
        extreme(v, args, std::cmp::Ordering::Greater)
    }),
    ("min", &["case_sensitive", "attribute"], |v, args| {
        extreme(v, args, std::cmp::Ordering::Less)
    }),
    ("replace", &["old", "new"], |v, args| match args {
        [Some(old), Some(new)] => Ok(text(v)?.replace(&text(old)?, &text(new)?).into()),
        _ => refuse("replace"),
    }),
    ("round", &["precision"], |v, args| {
        // `bool` is also `int` in Python, but `round(True)` is unusual.
        let n = number(v).filter(|_| v.is_number());
        // `round(x, None)` rounds to `int`, unlike without the argument.
        let digits = match args.first() {
            Some(Some(digits)) => int(digits),
            _ => Some(0),
        };
        match n.zip(digits).and_then(|(n, digits)| py::round(n, digits)) {
            Some(n) => Ok(from_num(n)),
            None => refuse("round"),
        }
    }),
    ("sort", &["reverse", "case_sensitive", "attribute"], sort),
    ("str", &[], |v, _| match v.is_none() {
        true => Ok("".into()),
        false => to_string(v),
    }),
    ("string", &[], |v, _| to_string(v)),
    ("sum", &["attribute"], sum),
    ("title", &[], |v, _| Ok(py::title_words(&text(v)?).into())),
];

/// The same, for those that return a generator in Jinja2; here the result is a list.
pub(super) const GENERATORS: [(&str, &[&str], Filter); 2] = [
    ("batch", &["linecount", "fill_with"], batch),
    ("unique", &["case_sensitive", "attribute"], unique),
];

const PREFIX: &str = "Jinja Print Format: ";

fn refuse<T>(what: impl Display) -> Result<T, Error> {
    Err(unsupported(format!("{PREFIX}{what}")))
}

/// Matches arguments with their names, like a Python function call.
pub(super) fn bind(
    names: &[&str],
    args: &Rest<Value>,
    kwargs: &Kwargs,
) -> Result<Vec<Option<Value>>, Error> {
    if args.len() > names.len() {
        return Err(Error::from(ErrorKind::TooManyArguments));
    }
    let found = names.iter().enumerate().map(|(i, name)| match args.get(i) {
        Some(v) => Ok(Some(v.clone())),
        None if kwargs.has(name) => kwargs.get(name).map(Some),
        None => Ok(None),
    });
    let found = found.collect::<Result<_, _>>()?;
    kwargs.assert_all_used()?;
    Ok(found)
}

/// Argument number `i` if it is written and not `None`.
fn given(args: &Args, i: usize) -> Option<&Value> {
    args.get(i)?.as_ref().filter(|v| !v.is_none())
}

fn string(args: &Args, i: usize) -> Option<&str> {
    str_of(given(args, i)?)
}

fn is_set(args: &Args, i: usize) -> bool {
    given(args, i).is_some_and(Value::is_true)
}

/// A Python `int`, not `bool`.
fn int(v: &Value) -> Option<i64> {
    v.as_i64().filter(|_| v.is_integer())
}

/// A `range` argument, `bool` too.
pub(super) fn index(v: &Value) -> Option<isize> {
    match number(v)? {
        Num::Int(i) => isize::try_from(i).ok(),
        Num::Float(_) => None,
    }
}

pub(super) fn number(v: &Value) -> Option<Num> {
    match v.kind() {
        ValueKind::Bool => Some(Num::Int(v.is_true().into())),
        ValueKind::Number if v.is_integer() => i128::try_from(v.clone()).ok().map(Num::Int),
        ValueKind::Number => f64::try_from(v.clone()).ok().map(Num::Float),
        _ => None,
    }
}

/// `frappe.utils.cint(v)`. `num::cint` clamps the result to 64 bits, Python does not.
pub(super) fn cint(v: &Value) -> Result<Value, Error> {
    if v.is_integer() {
        return Ok(v.clone());
    }
    match num::cint(&from_value(v)) {
        i64::MIN | i64::MAX => refuse("cint of a number this large"),
        n => Ok(n.into()),
    }
}

fn from_num(n: Num) -> Value {
    match n {
        Num::Int(i) => i64::try_from(i).map_or_else(|_| Value::from(i), Value::from),
        Num::Float(f) => Value::from(f),
    }
}

/// Python `hash(v)`: `list` and `dict` are not dict keys.
pub(super) fn hashed(v: &Value) -> Result<(), Error> {
    if special(v).is_some() {
        return Ok(());
    }
    match v.kind() {
        ValueKind::Seq if is_tuple(v) => v.try_iter()?.try_for_each(|v| hashed(&v)),
        ValueKind::Seq | ValueKind::Map => refuse("dict key that is not a single value"),
        _ if is_partial(v) => refuse("dict key that is not a single value"),
        _ => Ok(()),
    }
}

fn to_string(v: &Value) -> Result<Value, Error> {
    match str_of(v) {
        Some(_) => Ok(v.clone()),
        None => text(v).map(Value::from),
    }
}

/// `list(v)`. The result of `select` and similar is used up here, like a generator.
pub(super) fn items(v: &Value) -> Result<Vec<Value>, Error> {
    if let Some(g) = generator(v) {
        return g.take();
    }
    if is_undefined(v) {
        return Ok(Vec::new());
    }
    match v.kind() {
        ValueKind::Map if !is_dict(v) => refuse("loop over this value"),
        ValueKind::Seq | ValueKind::Map | ValueKind::Iterable | ValueKind::String => {
            Ok(v.try_iter()?.collect())
        }
        _ => refuse("loop over this value"),
    }
}

/// An attribute that a document or similar rejects takes the form of an error value; here the error comes out
/// directly. Its content can only be read through its text.
fn valid(v: Value) -> Result<Value, Error> {
    if special(&v).is_some() || v.kind() != ValueKind::Invalid {
        return Ok(v);
    }
    let text = v.to_string();
    let name = text.split_once(PREFIX).map_or("error value", |(_, n)| n);
    refuse(name.trim_end_matches('>'))
}

/// `environment.getattr(v, name)`.
fn attribute(v: &Value, name: &str) -> Result<Value, Error> {
    match v.kind() {
        // In Jinja2 `d.items` is the method, even if `d` has that key.
        ValueKind::Map if DICT_METHODS.contains(&name) || name.starts_with('_') => {
            refuse(format!("dict.{name}"))
        }
        ValueKind::Map | ValueKind::Plain | ValueKind::Undefined => valid(v.get_attr(name)?),
        ValueKind::Seq if ["grouper", "list"].contains(&name) && is_group(v) => v.get_attr(name),
        _ => refuse(format!("attribute {name}")),
    }
}

/// `environment.getitem(v, key)`.
fn item(v: &Value, key: &Value) -> Result<Value, Error> {
    let at = |len| match int(key) {
        Some(i) => Ok(position(i, len)),
        None => refuse("[...] with an index that is not an int"),
    };
    let found = match (v.kind(), str_of(key)) {
        (ValueKind::String, _) => {
            let s = v.as_str().unwrap_or_default();
            let i = at(s.chars().count())?;
            i.and_then(|i| s.chars().nth(i)).map(Value::from)
        }
        (ValueKind::Seq, _) => match at(v.len().unwrap_or(0))? {
            Some(i) => Some(v.get_item_by_index(i)?),
            None => None,
        },
        (ValueKind::Plain, Some(name)) => Some(v.get_attr(name)?),
        // `doc[None]`.
        (ValueKind::Plain, None) => None,
        (ValueKind::Map, Some(name)) => {
            let found = v.get_item(&Value::from(name))?;
            match found.is_undefined() {
                false => Some(found),
                // What is not a key is looked up as an attribute; in `frappe._dict` they all exist, with the value
                // `None`.
                true => match v.downcast_object_ref::<DictObj>() {
                    Some(_) => Some(v.get_attr(name)?),
                    None => Some(attribute(v, name)?),
                },
            }
        }
        (ValueKind::Map, None) if int(key).is_some() && is_dict(v) => Some(v.get_item(key)?),
        _ => return refuse("[...] on this value"),
    };
    valid(found.unwrap_or_default())
}

/// `make_attrgetter`: `a.b` is read level by level, and numbers become indexes.
fn path(v: &Value, names: &Value, default: Option<&Value>) -> Result<Value, Error> {
    let part = |v: &Value, key: &Value| {
        let found = item(v, key)?;
        Ok(match default {
            Some(default) if found.is_undefined() => default.clone(),
            _ => found,
        })
    };
    let Some(names) = str_of(names) else {
        return part(v, names);
    };
    names.split('.').try_fold(v.clone(), |v, name| {
        let is_index = !name.is_empty() && name.bytes().all(|b| b.is_ascii_digit());
        match name.parse::<i64>() {
            Ok(i) if is_index => part(&v, &Value::from(i)),
            _ => part(&v, &Value::from(name)),
        }
    })
}

/// Python position; `None` when out of range.
fn position(i: i64, len: usize) -> Option<usize> {
    let i = match i < 0 {
        true => len.checked_sub(usize::try_from(i.unsigned_abs()).ok()?)?,
        false => usize::try_from(i).ok()?,
    };
    (i < len).then_some(i)
}

/// `v[start:stop:step]`.
fn slice(v: &Value, args: &Args) -> Result<Value, Error> {
    let bound = |i: usize| match given(args, i) {
        None => Ok(None),
        Some(v) => match int(v) {
            Some(i) => Ok(Some(i)),
            None => refuse("slice with a bound that is not an int"),
        },
    };
    let (start, stop, step) = (bound(0)?, bound(1)?, bound(2)?);
    let picked = |len: usize| match step {
        Some(0) => refuse("slice with step 0"),
        step => Ok(positions(len, start, stop, step.unwrap_or(1))),
    };
    match v.kind() {
        ValueKind::String => {
            let chars: Vec<char> = v.as_str().unwrap_or_default().chars().collect();
            let picked = picked(chars.len())?;
            let out: String = picked.iter().filter_map(|i| chars.get(*i)).collect();
            Ok(Value::from(out))
        }
        ValueKind::Seq => {
            let picked = picked(v.len().unwrap_or(0))?.into_iter();
            let found = picked.map(|i| v.get_item_by_index(i));
            Ok(sequence(v, found.collect::<Result<_, _>>()?))
        }
        _ => refuse("slice of this value"),
    }
}

/// `range(*slice(start, stop, step).indices(len))`.
fn positions(len: usize, start: Option<i64>, stop: Option<i64>, step: i64) -> Vec<usize> {
    let len = i64::try_from(len).unwrap_or(i64::MAX);
    let (low, high) = if step > 0 { (0, len) } else { (-1, len - 1) };
    let bound = |i: i64| match i < 0 {
        true => i.saturating_add(len).max(low),
        false => i.min(high),
    };
    let first = if step > 0 { low } else { high };
    let (start, stop) = (
        start.map_or(first, bound),
        stop.map_or(low + high - first, bound),
    );
    let next = |i: &i64| i.checked_add(step);
    std::iter::successors(Some(start), next)
        .take_while(|i| if step > 0 { *i < stop } else { *i > stop })
        .filter_map(|i| usize::try_from(i).ok())
        .collect()
}

/// A sequence of the same type as `like`.
fn sequence(like: &Value, found: Vec<Value>) -> Value {
    match is_tuple(like) {
        true => Value::from(Tuple::from(found)),
        false => Value::from(found),
    }
}

fn binary(
    a: &Value,
    args: &Args,
    f: impl Fn(&Value, &Value) -> Result<Value, Error>,
) -> Result<Value, Error> {
    match args {
        [Some(b)] => f(a, b),
        _ => refuse("operator without operands"),
    }
}

fn numbers(
    a: &Value,
    symbol: &str,
    b: &Value,
    f: impl Fn(Num, Num) -> Option<Num>,
) -> Result<Value, Error> {
    match number(a).zip(number(b)).and_then(|(a, b)| f(a, b)) {
        Some(n) => Ok(from_num(n)),
        None => refuse(format!("{symbol} on this value")),
    }
}

/// `a + b`: numbers, two texts, or two sequences of the same type.
fn add(a: &Value, b: &Value) -> Result<Value, Error> {
    if let Some((a, b)) = a.as_str().zip(b.as_str()) {
        return Ok(Value::from([a, b].concat()));
    }
    let is_seq = |v: &Value| special(v).is_none() && v.kind() == ValueKind::Seq;
    if is_seq(a) && is_seq(b) && is_tuple(a) == is_tuple(b) {
        return Ok(sequence(a, [items(a)?, items(b)?].concat()));
    }
    numbers(a, "+", b, Num::add)
}

/// `a * b`: numbers, or a repeated text or sequence.
fn mul(a: &Value, b: &Value) -> Result<Value, Error> {
    let times = |n: &Value, len: usize| {
        let n = usize::try_from(int(n)?.max(0)).ok()?;
        // An allocation larger than this fails at the memory limit of the render process.
        len.checked_mul(n).filter(|len| *len < 1 << 30).map(|_| n)
    };
    for (v, n) in [(a, b), (b, a)] {
        if let Some(s) = v.as_str()
            && let Some(n) = times(n, s.len())
        {
            return Ok(Value::from(s.repeat(n)));
        }
        if special(v).is_none()
            && v.kind() == ValueKind::Seq
            && let Some(n) = times(n, v.len().unwrap_or(0))
        {
            return Ok(sequence(
                v,
                std::iter::repeat_n(items(v)?, n).flatten().collect(),
            ));
        }
    }
    numbers(a, "*", b, Num::mul)
}

/// `a % b`: remainder, or printf formatting if `a` is text.
fn rem(a: &Value, b: &Value) -> Result<Value, Error> {
    if let Some(s) = a.as_str() {
        let args = match special(b).is_none().then(|| b.kind()) {
            Some(ValueKind::Seq) if is_tuple(b) => items(b)?,
            Some(ValueKind::Map) => return refuse("% with a dict"),
            _ => vec![b.clone()],
        };
        return format_percent(s, &args);
    }
    numbers(a, "%", b, Num::rem)
}

pub(super) fn format_percent(template: &str, args: &[Value]) -> Result<Value, Error> {
    let args = args.iter().map(argument).collect::<Result<Vec<_>, _>>()?;
    match py::percent(template, &args) {
        Some(out) => Ok(Value::from(out)),
        None => refuse(format!("{template:?} % ...")),
    }
}

/// The argument of `format` and `%`.
fn argument(v: &Value) -> Result<Arg, Error> {
    if let Some(s) = str_of(v) {
        let arg = if v.as_str().is_some() {
            Arg::Str
        } else {
            Arg::Markup
        };
        return Ok(arg(s.to_owned()));
    }
    let is_plain = special(v).is_none();
    if let Some(n) = Some(v).filter(|v| v.is_number()).and_then(number) {
        return Ok(Arg::Num(n));
    }
    let mut repr = String::new();
    let has_repr = is_plain && write_repr(&mut repr, v).is_ok();
    Ok(Arg::Other {
        str: text(v)?,
        repr: has_repr.then_some(repr),
    })
}

fn length(v: &Value, _: &Args) -> Result<Value, Error> {
    if is_undefined(v) {
        return Ok(Value::from(0));
    }
    let len = match v.kind() {
        _ if generator(v).is_some() => None,
        ValueKind::Map if !is_dict(v) => None,
        ValueKind::String => v.as_str().map(|s| s.chars().count()),
        _ => v.len(),
    };
    match len {
        Some(len) => Ok(Value::from(len)),
        None => refuse("length of this value"),
    }
}

fn default(v: &Value, args: &Args) -> Result<Value, Error> {
    let is_replaced = is_undefined(v) || (is_set(args, 1) && !v.is_true());
    Ok(match (is_replaced, args.first()) {
        (true, Some(Some(other))) => other.clone(),
        (true, _) => Value::from(""),
        (false, _) => v.clone(),
    })
}

fn float(v: &Value, args: &Args) -> Result<Value, Error> {
    let found = match str_of(v) {
        Some(s) => match py::parse_float(s) {
            Some(found) => found,
            None => return refuse("float of this text"),
        },
        None if is_undefined(v) => return refuse("float of a missing value"),
        None => number(v).map(Num::float),
    };
    Ok(match (found, args.first()) {
        (Some(f), _) => Value::from(f),
        (None, Some(Some(other))) => other.clone(),
        (None, _) => Value::from(0.0),
    })
}

/// `sep.join(values)`; `each` turns one member into text.
fn joined(
    values: &[Value],
    sep: &str,
    each: impl Fn(&Value) -> Result<String, Error>,
) -> Result<Value, Error> {
    let mut out = String::new();
    for (i, item) in values.iter().enumerate() {
        out.push_str(if i > 0 { sep } else { "" });
        out.push_str(&each(item)?);
    }
    Ok(Value::from(out))
}

fn join(v: &Value, args: &Args) -> Result<Value, Error> {
    let sep = match args.first() {
        Some(Some(sep)) => text(sep)?,
        _ => String::new(),
    };
    let mut values = items(v)?;
    if let Some(names) = given(args, 1) {
        for v in &mut values {
            *v = path(v, names, None)?;
        }
    }
    joined(&values, &sep, text)
}

fn sum(v: &Value, args: &Args) -> Result<Value, Error> {
    let mut numbers = Vec::new();
    for v in items(v)? {
        let v = match given(args, 0) {
            Some(names) => path(&v, names, None)?,
            None => v,
        };
        let plain = Some(&v).filter(|v| special(v).is_none());
        match plain.and_then(number) {
            Some(n) => numbers.push(n),
            None => return refuse("sum of values that are not numbers"),
        }
    }
    match py::sum(numbers) {
        Some(n) => Ok(from_num(n)),
        None => refuse("sum out of range"),
    }
}

/// `ignore_case`: texts are compared in lower case.
fn folded(v: Value, is_case_sensitive: bool) -> Value {
    match str_of(&v) {
        Some(s) if !is_case_sensitive => Value::from(s.to_lowercase()),
        Some(s) => Value::from(s),
        None => v,
    }
}

/// Each value with its comparison key.
fn keyed(
    values: Vec<Value>,
    names: Option<&Value>,
    default: Option<&Value>,
    is_case_sensitive: bool,
) -> Result<Vec<(Value, Value)>, Error> {
    let keyed = values.into_iter().map(|v| {
        let key = match names {
            Some(names) => path(&v, names, default)?,
            None => v.clone(),
        };
        Ok((folded(key, is_case_sensitive), v))
    });
    keyed.collect()
}

/// `sorted` on key and value pairs. Even with `is_reversed`, equal keys keep their original order.
fn sorted(found: Vec<(Value, Value)>, is_reversed: bool) -> Result<Vec<(Value, Value)>, Error> {
    let mut out: Vec<(Value, Value)> = Vec::with_capacity(found.len());
    for (key, v) in found {
        let (mut low, mut high) = (0, out.len());
        while let Some((other, _)) = out.get((low + high) / 2).filter(|_| low < high) {
            let found = order(&key, other)?;
            let is_before = if is_reversed {
                found.is_gt()
            } else {
                found.is_lt()
            };
            match is_before {
                true => high = (low + high) / 2,
                false => low = (low + high) / 2 + 1,
            }
        }
        out.insert(low, (key, v));
    }
    Ok(out)
}

fn sort(v: &Value, args: &Args) -> Result<Value, Error> {
    let mut found = items(v)?;
    // `attribute='a,b'` sorts by `a`, then `b`. The sort is stable, so the last key goes first.
    let names: Vec<Option<Value>> = match given(args, 2) {
        Some(names) => match str_of(names) {
            Some(names) => names.split(',').map(|n| Some(Value::from(n))).collect(),
            None => vec![Some(names.clone())],
        },
        None => vec![None],
    };
    for names in names.iter().rev() {
        let keyed = keyed(found, names.as_ref(), None, is_set(args, 1))?;
        found = values(sorted(keyed, is_set(args, 0))?);
    }
    Ok(Value::from(found))
}

fn values(found: Vec<(Value, Value)>) -> Vec<Value> {
    found.into_iter().map(|(_, v)| v).collect()
}

/// `min` and `max`: the first among equals.
fn extreme(v: &Value, args: &Args, better: std::cmp::Ordering) -> Result<Value, Error> {
    let mut found = keyed(items(v)?, given(args, 1), None, is_set(args, 0))?.into_iter();
    let Some(mut best) = found.next() else {
        return Ok(Value::UNDEFINED);
    };
    for other in found {
        if order(&other.0, &best.0)? == better {
            best = other;
        }
    }
    Ok(best.1)
}

fn unique(v: &Value, args: &Args) -> Result<Value, Error> {
    let mut seen: Vec<Value> = Vec::new();
    let mut out = Vec::new();
    'next: for (key, v) in keyed(items(v)?, given(args, 1), None, is_set(args, 0))? {
        if matches!(key.kind(), ValueKind::Seq | ValueKind::Map) {
            return refuse("unique on lists or dicts");
        }
        for other in &seen {
            if equals(&key, other)? {
                continue 'next;
            }
        }
        seen.push(key);
        out.push(v);
    }
    Ok(Value::from(out))
}

fn batch(v: &Value, args: &Args) -> Result<Value, Error> {
    let size = given(args, 0).and_then(int);
    let Some(size) = size
        .and_then(|n| usize::try_from(n).ok())
        .filter(|n| *n > 0)
    else {
        return refuse("batch");
    };
    let values = items(v)?;
    let rows = values.chunks(size).map(|row| {
        let mut row = row.to_vec();
        if let Some(fill) = given(args, 1) {
            row.resize(size, fill.clone());
        }
        Value::from(row)
    });
    Ok(Value::from(rows.collect::<Vec<_>>()))
}

/// The `(grouper, list)` result of `groupby`.
#[derive(Debug)]
pub(super) struct Group([Value; 2]);

impl Object for Group {
    fn repr(self: &Arc<Self>) -> ObjectRepr {
        ObjectRepr::Seq
    }

    fn get_value(self: &Arc<Self>, key: &Value) -> Option<Value> {
        self.0.get(key.as_usize()?).cloned()
    }

    fn get_value_by_str(self: &Arc<Self>, name: &str) -> Option<Value> {
        let at = ["grouper", "list"].iter().position(|n| *n == name)?;
        self.0.get(at).cloned()
    }

    fn enumerate(self: &Arc<Self>) -> Enumerator {
        Enumerator::Seq(self.0.len())
    }
}

fn is_group(v: &Value) -> bool {
    v.downcast_object_ref::<Group>().is_some()
}

fn group_by(v: &Value, args: &Args) -> Result<Value, Error> {
    let (Some(names), default) = (given(args, 0), given(args, 1)) else {
        return refuse("groupby without an attribute");
    };
    let mut groups: Vec<(Value, Vec<Value>)> = Vec::new();
    for (key, v) in sorted(
        keyed(items(v)?, Some(names), default, is_set(args, 2))?,
        false,
    )? {
        match groups.last_mut() {
            Some((last, rows)) if equals(last, &key)? => rows.push(v),
            _ => groups.push((key, vec![v])),
        }
    }
    let groups = groups.into_iter().map(|(_, rows)| {
        // The group name is taken from the first row, before it is lower-cased.
        let name = match rows.first() {
            Some(row) => path(row, names, default)?,
            None => Value::UNDEFINED,
        };
        Ok(Value::from_object(Group([name, Value::from(rows)])))
    });
    groups.collect::<Result<Vec<_>, Error>>().map(Value::from)
}

/// The arguments of `map`, `select`, and similar: what follows the filter or test name is passed on as it is.
type Passed<'a> = (&'a [Value], &'a Kwargs);

fn called(v: Value, (args, kwargs): Passed<'_>) -> Vec<Value> {
    let mut all = vec![v];
    all.extend(args.iter().cloned());
    if kwargs.args().next().is_some() {
        all.push(Value::from(kwargs.clone()));
    }
    all
}

pub(super) fn map(
    state: &mut State<'_, '_>,
    v: &Value,
    (args, kwargs): Passed<'_>,
) -> Result<Vec<Value>, Error> {
    // `None` and empty values are not iterated at all.
    if !v.is_true() {
        return Ok(Vec::new());
    }
    let Some((name, rest)) = args.split_first() else {
        let names = kwargs.get::<Option<Value>>("attribute")?;
        let default = kwargs.get::<Option<Value>>("default")?;
        kwargs.assert_all_used()?;
        return match names {
            Some(names) => {
                let found = items(v)?.into_iter();
                let found = found.map(|v| path(&v, &names, default.as_ref()));
                found.collect()
            }
            None => refuse("map without a filter name"),
        };
    };
    let Some(name) = str_of(name) else {
        return refuse("map without a filter name");
    };
    let found = items(v)?.into_iter();
    let found = found.map(|v| state.apply_filter(name, &called(v, (rest, kwargs))));
    found.collect()
}

/// `select` (`keep`) and `reject`; `of_attribute` for those that end in `attr`.
pub(super) fn select(
    state: &mut State<'_, '_>,
    v: &Value,
    (args, kwargs): Passed<'_>,
    (keep, of_attribute): (bool, bool),
) -> Result<Vec<Value>, Error> {
    if !v.is_true() {
        return Ok(Vec::new());
    }
    let (names, args) = match (args, of_attribute) {
        ([names, rest @ ..], true) if !names.is_none() => (Some(names), rest),
        (_, true) => return refuse("selectattr without an attribute"),
        (args, false) => (None, args),
    };
    let mut out = Vec::new();
    for v in items(v)? {
        let tested = match names {
            Some(names) => path(&v, names, None)?,
            None => v.clone(),
        };
        let is_kept = match args.split_first() {
            None => tested.is_true(),
            Some((name, rest)) => match str_of(name) {
                Some(name) => state.perform_test(name, &called(tested, (rest, kwargs)))?,
                None => return refuse("select without a test name"),
            },
        };
        if is_kept == keep {
            out.push(v);
        }
    }
    Ok(out)
}

/// `urllib.parse.quote`, for the `urlencode` filter.
pub(super) fn quote(v: &Value) -> Result<Value, Error> {
    if is_undefined(v) {
        // `Undefined` can be iterated and has no items.
        return Ok(Value::from(""));
    }
    match str_of(v) {
        Some(s) => Ok(Value::from(urls::quote(s, "/"))),
        None if special(v).is_none() && matches!(v.kind(), ValueKind::Seq | ValueKind::Map) => {
            refuse("urlencode dict")
        }
        None => Ok(Value::from(urls::quote(&text(v)?, "/"))),
    }
}

/// Methods of built-in Python values. Methods of documents and similar are in their own objects.
pub(super) fn method(
    state: &mut State<'_, '_>,
    v: &Value,
    name: &str,
    args: &[Value],
) -> Result<Value, Error> {
    match (v.kind(), name, args) {
        (ValueKind::String, ..) => string_method(v.as_str().unwrap_or_default(), name, args),
        (ValueKind::Seq, "count", [what]) => {
            let mut count = 0;
            for v in items(v)? {
                count += i64::from(equals(&v, what)?);
            }
            Ok(Value::from(count))
        }
        (ValueKind::Map, "get" | "items" | "keys" | "values", _) if is_dict(v) => {
            args.first().map_or(Ok(()), hashed)?;
            minijinja_contrib::pycompat::unknown_method_callback(state, v, name, args)
        }
        // Contains functions stored in a `namespace` and in the result of `import`.
        (ValueKind::Map, ..) if !is_dict(v) => Err(Error::from(ErrorKind::UnknownMethod)),
        _ => refuse(format!("method {name}")),
    }
}

fn string_method(s: &str, name: &str, args: &[Value]) -> Result<Value, Error> {
    if name == "format" {
        return format(s, args);
    }
    let is_space = |c: char| py::is_space(c);
    let texts: Vec<&str> = args.iter().filter_map(Value::as_str).collect();
    let is_text = texts.len() == args.len();
    let ascii = |test: fn(&u8) -> bool| match s.is_ascii() {
        true => Ok(Value::from(!s.is_empty() && s.as_bytes().iter().all(test))),
        false => refuse(format!("method {name} on non-ASCII letters")),
    };
    Ok(match (name, texts.as_slice()) {
        ("join", _) => {
            return match args {
                [values] => joined(&items(values)?, s, |v| match str_of(v) {
                    Some(s) => Ok(s.to_owned()),
                    None => refuse("join of something that is not text"),
                }),
                _ => refuse("method join"),
            };
        }
        ("split", [sep]) if args.len() == 2 && !sep.is_empty() => match args.get(1).and_then(int) {
            Some(n) if n >= 0 => {
                let n = usize::try_from(n).unwrap_or(usize::MAX);
                s.splitn(n.saturating_add(1), sep)
                    .map(Value::from)
                    .collect()
            }
            _ => return refuse("method split"),
        },
        _ if !is_text => return refuse(format!("method {name}")),
        ("upper", []) => Value::from(s.to_uppercase()),
        ("lower", []) => Value::from(s.to_lowercase()),
        ("title", []) => Value::from(py::title(s)),
        ("capitalize", []) => Value::from(py::capitalize(s)),
        ("strip", []) => Value::from(s.trim_matches(is_space)),
        ("lstrip", []) => Value::from(s.trim_start_matches(is_space)),
        ("rstrip", []) => Value::from(s.trim_end_matches(is_space)),
        ("strip", [chars]) => Value::from(s.trim_matches(|c: char| chars.contains(c))),
        ("lstrip", [chars]) => Value::from(s.trim_start_matches(|c: char| chars.contains(c))),
        ("rstrip", [chars]) => Value::from(s.trim_end_matches(|c: char| chars.contains(c))),
        ("replace", [old, new]) => Value::from(s.replace(old, new)),
        ("split", []) => {
            let words = s.split(is_space).filter(|w| !w.is_empty());
            words.map(Value::from).collect()
        }
        ("split", [sep]) if !sep.is_empty() => s.split(sep).map(Value::from).collect(),
        ("startswith", [prefix]) => Value::from(s.starts_with(prefix)),
        ("endswith", [suffix]) => Value::from(s.ends_with(suffix)),
        ("count", [part]) => Value::from(s.matches(part).count()),
        ("find", [part]) => Value::from(
            s.find(part)
                .and_then(|at| s.get(..at))
                .map_or(-1, |s| s.chars().count() as i64),
        ),
        ("isdigit", []) => return ascii(u8::is_ascii_digit),
        ("isalpha", []) => return ascii(u8::is_ascii_alphabetic),
        ("isalnum", []) => return ascii(u8::is_ascii_alphanumeric),
        _ => return refuse(format!("method {name}")),
    })
}

/// `s.format(...)`.
fn format(s: &str, args: &[Value]) -> Result<Value, Error> {
    let (args, kwargs): (&[Value], Kwargs) = minijinja::value::from_args(args)?;
    let args = args.iter().map(argument).collect::<Result<Vec<_>, _>>()?;
    let mut named = Vec::new();
    for name in kwargs.args() {
        named.push((name, argument(&kwargs.get::<Value>(name)?)?));
    }
    let find = |name: &str| {
        named
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, v)| v.clone())
    };
    match py::format(s, &args, find) {
        Some(out) => Ok(Value::from(out)),
        None => refuse(format!("{s:?}.format(...)")),
    }
}

/// The `~` concatenation.
pub(super) fn concat(first: &Value, rest: &[Value]) -> Result<Value, Error> {
    let mut out = text(first)?;
    for v in rest {
        out.push_str(&text(v)?);
    }
    Ok(Value::from(out))
}
