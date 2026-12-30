//! Binary form of the data sent to the render process: field contents in order without names, because both ends are the
//! same binary.
//!
//! Not `Serialize`: `json!(document)` must stay a compile error, and the response JSON merges [`Value`] types that must
//! come back exactly here (date and text, `1` and `1.0`, `NaN`).

use crate::document::DocFlags;
use crate::error::{ExcType, FrappeError};
use crate::messages::Message;
use crate::{DocMeta, Document, MetaRow, Value};
use indexmap::IndexMap;
use serde::Deserialize;
use serde_json::{Map, Value as Json};
use std::collections::{HashMap, HashSet};
use std::hash::Hash;
use std::sync::Arc;
use time::{Date, Duration, PrimitiveDateTime, Time};

pub trait Wire: Sized {
    fn put(&self, out: &mut Vec<u8>);
    /// The reverse of [`Wire::put`], from the start of `input`. `None`: the input is cut off or is not of this form.
    fn take(input: &mut &[u8]) -> Option<Self>;
}

pub(super) fn encode(v: &impl Wire) -> Vec<u8> {
    let mut out = Vec::new();
    v.put(&mut out);
    out
}

pub(super) fn decode<T: Wire>(mut input: &[u8]) -> Option<T> {
    let v = T::take(&mut input)?;
    input.is_empty().then_some(v)
}

/// [`Wire`] for a struct, field by field. A field that is not listed makes the build fail.
#[macro_export]
macro_rules! wire_struct {
    ($type:ty { $($field:ident),* $(,)? }) => {
        impl $crate::render::Wire for $type {
            fn put(&self, out: &mut Vec<u8>) {
                let Self { $($field),* } = self;
                $($crate::render::Wire::put($field, out);)*
            }

            fn take(input: &mut &[u8]) -> Option<Self> {
                $(let $field = $crate::render::Wire::take(input)?;)*
                Some(Self { $($field),* })
            }
        }
    };
}

wire_struct!(Document {
    doctype,
    fields,
    children,
    flags
});
wire_struct!(DocFlags {
    ignore_permissions,
    ignore_validate,
    ignore_mandatory,
    ignore_links,
    is_new,
});
wire_struct!(MetaRow { doctype, values });
wire_struct!(DocMeta {
    name,
    attrs,
    fields,
    permissions,
    actions,
    links,
    states,
    extra_attrs,
    is_large_table,
    table_columns,
});
wire_struct!(FrappeError {
    exc,
    message,
    exc_id,
    status_override,
    pending_message,
    doctype,
    uncaught,
});
wire_struct!(Message {
    message,
    as_list,
    as_table,
    title,
    indicator,
    is_minimizable,
    alert,
    raise_exception,
    exc_id,
    primary_action,
    wide,
});

fn bytes<'a>(input: &mut &'a [u8], len: usize) -> Option<&'a [u8]> {
    let (head, rest) = input.split_at_checked(len)?;
    *input = rest;
    Some(head)
}

macro_rules! wire_number {
    ($($type:ty),*) => {$(
        impl Wire for $type {
            fn put(&self, out: &mut Vec<u8>) {
                out.extend_from_slice(&self.to_le_bytes());
            }

            fn take(input: &mut &[u8]) -> Option<Self> {
                Some(Self::from_le_bytes(bytes(input, size_of::<Self>())?.try_into().ok()?))
            }
        }
    )*};
}

// `f64` through its bits, so `NaN` and `-0.0` come back too.
wire_number!(u8, u16, i32, u32, i64, u64, f64);

impl Wire for usize {
    fn put(&self, out: &mut Vec<u8>) {
        (*self as u64).put(out);
    }

    fn take(input: &mut &[u8]) -> Option<Self> {
        u64::take(input)?.try_into().ok()
    }
}

impl Wire for bool {
    fn put(&self, out: &mut Vec<u8>) {
        out.push(u8::from(*self));
    }

    fn take(input: &mut &[u8]) -> Option<Self> {
        match u8::take(input)? {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        }
    }
}

fn put_str(s: &str, out: &mut Vec<u8>) {
    s.len().put(out);
    out.extend_from_slice(s.as_bytes());
}

fn take_str<'a>(input: &mut &'a [u8]) -> Option<&'a str> {
    let len = usize::take(input)?;
    std::str::from_utf8(bytes(input, len)?).ok()
}

impl Wire for String {
    fn put(&self, out: &mut Vec<u8>) {
        put_str(self, out);
    }

    fn take(input: &mut &[u8]) -> Option<Self> {
        take_str(input).map(str::to_owned)
    }
}

impl<T: Wire> Wire for Option<T> {
    fn put(&self, out: &mut Vec<u8>) {
        self.is_some().put(out);
        if let Some(v) = self {
            v.put(out);
        }
    }

    fn take(input: &mut &[u8]) -> Option<Self> {
        Some(match bool::take(input)? {
            true => Some(T::take(input)?),
            false => None,
        })
    }
}

impl<T: Wire, E: Wire> Wire for Result<T, E> {
    fn put(&self, out: &mut Vec<u8>) {
        self.is_ok().put(out);
        match self {
            Ok(v) => v.put(out),
            Err(e) => e.put(out),
        }
    }

    fn take(input: &mut &[u8]) -> Option<Self> {
        Some(match bool::take(input)? {
            true => Ok(T::take(input)?),
            false => Err(E::take(input)?),
        })
    }
}

impl<T: Wire> Wire for Arc<T> {
    fn put(&self, out: &mut Vec<u8>) {
        T::put(self, out);
    }

    fn take(input: &mut &[u8]) -> Option<Self> {
        T::take(input).map(Arc::new)
    }
}

impl<T: Wire> Wire for Box<T> {
    fn put(&self, out: &mut Vec<u8>) {
        T::put(self, out);
    }

    fn take(input: &mut &[u8]) -> Option<Self> {
        T::take(input).map(Box::new)
    }
}

impl Wire for () {
    fn put(&self, _out: &mut Vec<u8>) {}

    fn take(_input: &mut &[u8]) -> Option<Self> {
        Some(())
    }
}

impl<A: Wire, B: Wire> Wire for (A, B) {
    fn put(&self, out: &mut Vec<u8>) {
        self.0.put(out);
        self.1.put(out);
    }

    fn take(input: &mut &[u8]) -> Option<Self> {
        Some((A::take(input)?, B::take(input)?))
    }
}

impl<A: Wire, B: Wire, C: Wire> Wire for (A, B, C) {
    fn put(&self, out: &mut Vec<u8>) {
        self.0.put(out);
        self.1.put(out);
        self.2.put(out);
    }

    fn take(input: &mut &[u8]) -> Option<Self> {
        Some((A::take(input)?, B::take(input)?, C::take(input)?))
    }
}

fn take_all<T, C: FromIterator<T>>(
    input: &mut &[u8],
    mut item: impl FnMut(&mut &[u8]) -> Option<T>,
) -> Option<C> {
    let len = usize::take(input)?;
    (0..len).map(|_| item(input)).collect()
}

impl<T: Wire> Wire for Vec<T> {
    fn put(&self, out: &mut Vec<u8>) {
        self.len().put(out);
        self.iter().for_each(|v| v.put(out));
    }

    fn take(input: &mut &[u8]) -> Option<Self> {
        take_all(input, T::take)
    }
}

impl<T: Wire + Eq + Hash> Wire for HashSet<T> {
    fn put(&self, out: &mut Vec<u8>) {
        self.len().put(out);
        self.iter().for_each(|v| v.put(out));
    }

    fn take(input: &mut &[u8]) -> Option<Self> {
        take_all(input, T::take)
    }
}

macro_rules! wire_map {
    ($type:ty $(, $k:ident, $v:ident)?) => {
        impl $(<$k: Wire + Eq + Hash, $v: Wire>)? Wire for $type {
            fn put(&self, out: &mut Vec<u8>) {
                self.len().put(out);
                for (k, v) in self {
                    k.put(out);
                    v.put(out);
                }
            }

            fn take(input: &mut &[u8]) -> Option<Self> {
                take_all(input, <(_, _)>::take)
            }
        }
    };
}

wire_map!(HashMap<K, V>, K, V);
wire_map!(IndexMap<K, V>, K, V);
wire_map!(Map<String, Json>);

/// JSON text; numbers come back exactly (`float_roundtrip`), and the depth is not limited as in the parent.
impl Wire for Json {
    fn put(&self, out: &mut Vec<u8>) {
        put_str(&self.to_string(), out);
    }

    fn take(input: &mut &[u8]) -> Option<Self> {
        let mut json = serde_json::Deserializer::from_str(take_str(input)?);
        json.disable_recursion_limit();
        Json::deserialize(&mut json).ok()
    }
}

impl Wire for Date {
    fn put(&self, out: &mut Vec<u8>) {
        self.to_ordinal_date().put(out);
    }

    fn take(input: &mut &[u8]) -> Option<Self> {
        let (year, day) = Wire::take(input)?;
        Date::from_ordinal_date(year, day).ok()
    }
}

impl Wire for PrimitiveDateTime {
    fn put(&self, out: &mut Vec<u8>) {
        let (h, m, s, nano) = self.as_hms_nano();
        (self.date(), (h, m, s), nano).put(out);
    }

    fn take(input: &mut &[u8]) -> Option<Self> {
        let (date, (h, m, s), nano): (_, (u8, u8, u8), u32) = Wire::take(input)?;
        Some(Self::new(date, Time::from_hms_nano(h, m, s, nano).ok()?))
    }
}

impl Wire for Duration {
    fn put(&self, out: &mut Vec<u8>) {
        (self.whole_seconds(), self.subsec_nanoseconds()).put(out);
    }

    fn take(input: &mut &[u8]) -> Option<Self> {
        let (seconds, nano) = Wire::take(input)?;
        Some(Duration::new(seconds, nano))
    }
}

impl Wire for Value {
    fn put(&self, out: &mut Vec<u8>) {
        fn tagged(tag: u8, v: &impl Wire, out: &mut Vec<u8>) {
            out.push(tag);
            v.put(out);
        }
        match self {
            Value::Null => out.push(0),
            Value::Int(v) => tagged(1, v, out),
            Value::Float(v) => tagged(2, v, out),
            Value::Str(v) => tagged(3, v, out),
            Value::Date(v) => tagged(4, v, out),
            Value::Datetime(v) => tagged(5, v, out),
            Value::Time(v) => tagged(6, v, out),
            Value::Json(v) => tagged(7, v, out),
        }
    }

    fn take(input: &mut &[u8]) -> Option<Self> {
        Some(match u8::take(input)? {
            0 => Value::Null,
            1 => Value::Int(Wire::take(input)?),
            2 => Value::Float(Wire::take(input)?),
            3 => Value::Str(Wire::take(input)?),
            4 => Value::Date(Wire::take(input)?),
            5 => Value::Datetime(Wire::take(input)?),
            6 => Value::Time(Wire::take(input)?),
            7 => Value::Json(Wire::take(input)?),
            _ => return None,
        })
    }
}

/// Index in [`ExcType::ALL`]: two Python classes may have the same name.
impl Wire for ExcType {
    fn put(&self, out: &mut Vec<u8>) {
        let index = ExcType::ALL.iter().position(|e| e == self);
        index.unwrap_or(usize::MAX).put(out);
    }

    fn take(input: &mut &[u8]) -> Option<Self> {
        ExcType::ALL.get(usize::take(input)?).copied()
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::messages::MsgPrint;
    use serde_json::json;
    use time::macros::{date, datetime};

    fn again<T: Wire>(v: &T) -> T {
        decode(&encode(v)).unwrap()
    }

    /// Every `Value` variant comes back with the same type and content. A new variant without an example makes this
    /// test fail to compile.
    #[test]
    fn values_come_back_exactly() {
        let deep = (0..500).fold(json!(1), |v, _| json!([v]));
        let values = [
            Value::Null,
            Value::Int(0),
            Value::Int(i64::MIN),
            Value::Float(1.0),
            Value::Float(0.1 + 0.2),
            Value::Float(f64::MAX),
            Value::Float(f64::NEG_INFINITY),
            Value::Str(String::new()),
            Value::Str("2026-12-25 \0 é 🙂".into()),
            Value::Date(date!(2024 - 02 - 29)),
            Value::Date(Date::MIN),
            Value::Date(Date::MAX),
            Value::Datetime(datetime!(2026-12-25 23:59:59.999999)),
            Value::Datetime(datetime!(0001-01-01 0:00)),
            Value::Time(Duration::ZERO),
            Value::Time(Duration::microseconds(-1)),
            Value::Time(Duration::hours(-838)),
            Value::Time(Duration::new(3_020_399, 1_000)),
            Value::Json(Json::Null),
            Value::Json(json!({"b": [1, 1.0, -0.0, u64::MAX, 1e300, "2024-02-29", true], "a": {}})),
            Value::Json(deep),
        ];
        let mut seen = HashSet::new();
        for v in &values {
            seen.insert(match v {
                Value::Null => 0,
                Value::Int(_) => 1,
                Value::Float(_) => 2,
                Value::Str(_) => 3,
                Value::Date(_) => 4,
                Value::Datetime(_) => 5,
                Value::Time(_) => 6,
                Value::Json(_) => 7,
            });
            assert_eq!(&again(v), v);
        }
        assert_eq!(seen.len(), 8);
        // `PartialEq` of f64 does not tell the two apart.
        for f in [f64::NAN, -0.0] {
            let Value::Float(back) = again(&Value::Float(f)) else {
                panic!("not a Float")
            };
            assert_eq!(back.to_bits(), f.to_bits());
        }
        let Value::Json(back) = again(&values[19]) else {
            panic!("not a Json")
        };
        assert_eq!(back.to_string(), values[19].to_json().to_string());
    }

    #[test]
    fn documents_and_meta_come_back_exactly() {
        let mut child = Document::new("KT Child");
        child.set("qty", 1.5);
        let mut doc = Document::new("KT Parent");
        doc.set("tanggal", Value::Date(date!(2026 - 12 - 25)));
        doc.set("a", 1_i64);
        doc.children
            .insert("items".into(), vec![child.clone(), child]);
        doc.flags.is_new = true;
        assert_eq!(again(&doc), doc);
        let mut meta = DocMeta::new("KT Parent");
        let mut row = MetaRow::new("DocField", IndexMap::new());
        row.set("fieldname", Value::from("qty"));
        meta.fields.push(row.clone());
        meta.states.push(row);
        meta.is_large_table = Some(false);
        meta.table_columns = Some(Arc::new(vec!["name".into()]));
        meta.extra_attrs
            .insert("field_order".into(), Value::Json(json!(["qty"])));
        assert_eq!(again(&meta), meta);
    }

    #[test]
    fn errors_come_back_exactly() {
        for exc in ExcType::ALL {
            assert_eq!(again(exc), *exc);
        }
        let mut titled = FrappeError::throw(ExcType::PrintFormatError, "x").with_doctype("ToDo");
        titled.status_override = Some(503);
        titled.pending_message = Some(Box::new(
            MsgPrint::new("<b>x</b>")
                .title("Judul")
                .indicator("red")
                .build(),
        ));
        for e in [
            titled,
            FrappeError::not_implemented("y"),
            FrappeError::internal("z"),
        ] {
            let sent: Result<String, FrappeError> = Err(e);
            assert_eq!(again(&sent), sent);
        }
    }

    #[test]
    fn broken_input_rejected() {
        let good = encode(&vec![("a".to_owned(), Value::Int(1))]);
        for end in 0..good.len() {
            assert_eq!(decode::<Vec<(String, Value)>>(&good[..end]), None, "{end}");
        }
        assert_eq!(decode::<Vec<u8>>(&[good, vec![0]].concat()), None);
        assert_eq!(decode::<Vec<u8>>(&encode(&usize::MAX)), None);
        assert_eq!(decode::<Value>(&[9]), None);
    }
}
