//! UUID names (FR-DOC-7): CPython 3.14 `uuid.uuid7()` (read from the oracle's interpreter, `inspect.getsource`) and the
//! `uuid.UUID(str)` validation used by `model/naming.py:set_new_name` (the `meta.autoname == "UUID"` branch).
//!
//! `uuid7`: 48 bits `unix_ts_ms` | version 7 | `counter_hi` 12 bits | variant | `counter_lo` 30 bits | 32 random bits.
//! The 42-bit counter (MSB 0) is randomised again every new millisecond, +1 within the same millisecond; the timestamp
//! advances when the counter overflows or the clock goes back. The state `_last_timestamp_v7`/`_last_counter_v7` is per
//! process (upstream: per gunicorn worker). The value is random on each side (DEV-2 extended, M3-D17).

use karat_core::pystr::py_strip;
use karat_core::{ExcType, FrappeError, FrappeResult};
use std::sync::Mutex;

/// The exception class `model/naming.py:InvalidUUIDValue(frappe.ValidationError)`.
pub const INVALID_UUID_VALUE: ExcType = ExcType::InvalidUUIDValue;

/// `_RFC_4122_VERSION_7_FLAGS`: version 7 in bits 76–79, variant `10` in bits 62–63.
const VERSION_7_FLAGS: u128 = (7 << 76) | (0x8000 << 48);
/// Maximum of the 42-bit counter.
const COUNTER_MAX: u64 = 0x3ff_ffff_ffff;

#[derive(Debug, Default)]
struct State {
    last_timestamp: Option<i64>,
    last_counter: u64,
}

static STATE: Mutex<State> = Mutex::new(State {
    last_timestamp: None,
    last_counter: 0,
});

/// `nbytes` random bytes from the OS CSPRNG as a big-endian number (`int.from_bytes(os.urandom(n))`).
fn urandom(nbytes: usize) -> FrappeResult<u128> {
    let hex = karat_core::random::generate_hash(nbytes * 2).map_err(FrappeError::internal)?;
    u128::from_str_radix(&hex, 16).map_err(FrappeError::internal)
}

/// `_uuid7_get_counter_and_tail()`: 10 random bytes, a 42-bit counter (MSB 0) and a 32-bit tail.
fn counter_and_tail() -> FrappeResult<(u64, u128)> {
    let rand = urandom(10)?;
    let counter = u64::try_from((rand >> 32) & 0x1ff_ffff_ffff).map_err(FrappeError::internal)?;
    Ok((counter, rand & 0xffff_ffff))
}

/// `uuid7()` at time `now_ns` (`time.time_ns()`), as `str(UUID)`.
pub fn uuid7(now_ns: i128) -> FrappeResult<String> {
    let mut timestamp_ms = i64::try_from(now_ns.div_euclid(1_000_000)).unwrap_or(i64::MAX);
    let mut state = STATE
        .lock()
        .map_err(|_| FrappeError::internal("state uuid7 teracuni"))?;
    let (counter, tail) = match state.last_timestamp {
        Some(last) if timestamp_ms <= last => {
            if timestamp_ms < last {
                timestamp_ms = last + 1;
            }
            let counter = state.last_counter + 1;
            if counter > COUNTER_MAX {
                timestamp_ms += 1;
                counter_and_tail()?
            } else {
                (counter, urandom(4)?)
            }
        }
        _ => counter_and_tail()?,
    };
    let int = compose(timestamp_ms, counter, tail);
    state.last_timestamp = Some(timestamp_ms);
    state.last_counter = counter;
    Ok(format_uuid(int))
}

/// Build the UUIDv7 integer from the timestamp, the 42-bit counter, and the 32-bit tail.
fn compose(timestamp_ms: i64, counter: u64, tail: u128) -> u128 {
    let unix_ts_ms = u128::from(timestamp_ms.max(0).cast_unsigned()) & 0xffff_ffff_ffff;
    let counter_hi = u128::from((counter >> 30) & 0x0fff);
    let counter_lo = u128::from(counter & 0x3fff_ffff);
    (unix_ts_ms << 80)
        | (counter_hi << 64)
        | (counter_lo << 32)
        | (tail & 0xffff_ffff)
        | VERSION_7_FLAGS
}

/// `str(UUID)`: `8-4-4-4-12` lower case hex.
pub fn format_uuid(int: u128) -> String {
    let h = format!("{int:032x}");
    format!(
        "{}-{}-{}-{}-{}",
        &h[0..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..32]
    )
}

/// `UUID(hex)` does not raise `ValueError`: `urn:`/`uuid:` are dropped, braces at the edges are dropped, hyphens are
/// dropped, the length must be 32 code points, then Python `int(hex, 16)` (spaces at the edges, a `+` sign, a `0x`
/// prefix, single underscores between digits).
pub fn is_valid_py_uuid(name: &str) -> bool {
    let hex = name.replace("urn:", "").replace("uuid:", "");
    let hex = hex.trim_matches(['{', '}']).replace('-', "");
    if hex.chars().count() != 32 {
        return false;
    }
    py_int_base16(&hex).is_some()
}

/// Python `int(s, 16)`: None on `ValueError`. `PyLong_FromUnicodeObject` first normalises the text with
/// `_PyUnicode_TransformDecimalAndSpaceToASCII` ([`karat_core::pystr::to_ascii_decimal`]: Unicode decimal digits of
/// category Nd, e.g. fullwidth `０` or Arabic-Indic `٠`, become ASCII digits; Unicode spaces become a space; any other
/// non-ASCII character is invalid), review finding L1c-02. Fullwidth hex letters (`ａ`) are not Nd, so they stay
/// invalid.
fn py_int_base16(s: &str) -> Option<u128> {
    let ascii = karat_core::pystr::to_ascii_decimal(s)?;
    let s = py_strip(&ascii);
    let s = s.strip_prefix('+').unwrap_or(s);
    let (s, prefixed) = match s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        Some(rest) => (rest, true),
        None => (s, false),
    };
    let mut value: u128 = 0;
    let mut digits = 0usize;
    let mut prev_underscore = !prefixed;
    for c in s.chars() {
        if c == '_' {
            if prev_underscore {
                return None;
            }
            prev_underscore = true;
            continue;
        }
        let d = c.to_digit(16)?;
        value = value.checked_mul(16)?.checked_add(u128::from(d))?;
        digits += 1;
        prev_underscore = false;
    }
    (digits > 0 && !prev_underscore).then_some(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uuid7_version_variant_and_monotonic() {
        let t = 1_796_610_078_259_123_456_i128; // 2026-12-07
        let a = uuid7(t).unwrap();
        let b = uuid7(t).unwrap();
        assert_eq!(a.len(), 36);
        assert_eq!(&a[14..15], "7");
        assert!(matches!(&a[19..20], "8" | "9" | "a" | "b"));
        assert!(b > a, "{b} > {a}");
        // The first 48 bits = milliseconds.
        let ms = u64::from_str_radix(&a.replace('-', "")[..12], 16).unwrap();
        assert!(i128::from(ms) >= t / 1_000_000);
        // Clock goes back: the timestamp still advances.
        let c = uuid7(t - 10_000_000_000).unwrap();
        assert!(c > b);
    }

    #[test]
    fn bit_layout() {
        let int = compose(0x0193_4f2a_1b2c, 0x3ff_ffff_ffff, 0xdead_beef);
        assert_eq!(format_uuid(int), "01934f2a-1b2c-7fff-bfff-ffffdeadbeef");
        assert_eq!(VERSION_7_FLAGS, 528_914_269_453_437_118_709_760);
    }

    #[test]
    fn python_style_validation() {
        let ok = "01a231e7-bee8-7000-8000-000000000001";
        assert!(is_valid_py_uuid(ok));
        assert!(is_valid_py_uuid("{01A231E7-BEE8-7000-8000-000000000001}"));
        assert!(is_valid_py_uuid(
            "urn:uuid:01a231e7-bee8-7000-8000-000000000001"
        ));
        assert!(is_valid_py_uuid("01a231e7bee870008000000000000001"));
        assert!(is_valid_py_uuid("0x01a231e7bee8700080000000000001"));
        assert!(is_valid_py_uuid(" 1a231e7bee87000800000000000001 "));
        assert!(is_valid_py_uuid("+1a231e7bee870008000000000000001"));
        assert!(is_valid_py_uuid("01a2_31e7bee87000800000000000001"));
        assert!(!is_valid_py_uuid("01a2__1e7bee87000800000000000001"));
        assert!(!is_valid_py_uuid("01a231e7bee87000800000000000001_"));
        assert!(!is_valid_py_uuid("_1a231e7bee870008000000000000001"));
        assert!(!is_valid_py_uuid("research-uuid"));
        assert!(!is_valid_py_uuid("01a231e7-bee8-7000-8000-00000000000g"));
        assert!(!is_valid_py_uuid("01a231e7-bee8-7000-8000-0000000000001"));
        assert!(!is_valid_py_uuid(""));
        // L1c-02: `int()` normalises Nd digits (oracle: `UUID('０1a2…')` is valid); the length is counted on the
        // original text.
        assert!(is_valid_py_uuid(
            "\u{ff10}1a231e7-bee8-7000-8000-000000000001"
        ));
        assert!(is_valid_py_uuid(
            "\u{0660}1a231e7-bee8-7000-8000-000000000001"
        ));
        assert!(!is_valid_py_uuid(
            "\u{ff41}1a231e7-bee8-7000-8000-000000000001"
        ));
    }
}
