//! Nama UUID (FR-DOC-7): `uuid.uuid7()` CPython 3.14 (dibaca dari interpreter oracle, `inspect.getsource`) dan
//! validasi `uuid.UUID(str)` yang dipakai `model/naming.py:set_new_name` (cabang `meta.autoname == "UUID"`).
//!
//! `uuid7`: 48 bit `unix_ts_ms` | versi 7 | `counter_hi` 12 bit | varian | `counter_lo` 30 bit | 32 bit acak.
//! Counter 42 bit (MSB 0) diacak ulang setiap milidetik baru, +1 dalam milidetik yang sama; timestamp maju bila
//! counter meluap atau jam mundur. State `_last_timestamp_v7`/`_last_counter_v7` per proses (upstream: per worker
//! gunicorn). Nilainya acak per sisi (DEV-2 diperluas, M3-D17).

use karat_core::pystr::py_strip;
use karat_core::{ExcType, FrappeError, FrappeResult};
use std::sync::Mutex;

/// Kelas exception `model/naming.py:InvalidUUIDValue(frappe.ValidationError)`.
pub const INVALID_UUID_VALUE: ExcType = ExcType::InvalidUUIDValue;

/// `_RFC_4122_VERSION_7_FLAGS`: versi 7 di bit 76–79, varian `10` di bit 62–63.
const VERSION_7_FLAGS: u128 = (7 << 76) | (0x8000 << 48);
/// Counter 42 bit maksimum.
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

/// `nbytes` byte acak dari CSPRNG OS sebagai bilangan big-endian (`int.from_bytes(os.urandom(n))`).
fn urandom(nbytes: usize) -> FrappeResult<u128> {
    let hex = karat_core::random::generate_hash(nbytes * 2).map_err(FrappeError::internal)?;
    u128::from_str_radix(&hex, 16).map_err(FrappeError::internal)
}

/// `_uuid7_get_counter_and_tail()`: 10 byte acak, counter 42 bit (MSB 0) dan tail 32 bit.
fn counter_and_tail() -> FrappeResult<(u64, u128)> {
    let rand = urandom(10)?;
    let counter = u64::try_from((rand >> 32) & 0x1ff_ffff_ffff).map_err(FrappeError::internal)?;
    Ok((counter, rand & 0xffff_ffff))
}

/// `uuid7()` pada waktu `now_ns` (`time.time_ns()`), sebagai `str(UUID)`.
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

/// Susun integer UUIDv7 dari timestamp, counter 42 bit, dan tail 32 bit.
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

/// `str(UUID)`: `8-4-4-4-12` hex huruf kecil.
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

/// `UUID(hex)` tidak melempar `ValueError`: `urn:`/`uuid:` dibuang, kurung kurawal di tepi dibuang, tanda hubung
/// dibuang, panjang harus 32 code point, lalu `int(hex, 16)` Python (spasi tepi, tanda `+`, awalan `0x`, garis
/// bawah tunggal di antara digit).
pub fn is_valid_py_uuid(name: &str) -> bool {
    let hex = name.replace("urn:", "").replace("uuid:", "");
    let hex = hex.trim_matches(['{', '}']).replace('-', "");
    if hex.chars().count() != 32 {
        return false;
    }
    py_int_base16(&hex).is_some()
}

/// `int(s, 16)` Python: None bila `ValueError`. `PyLong_FromUnicodeObject` lebih dulu menormalkan teks lewat
/// `_PyUnicode_TransformDecimalAndSpaceToASCII` ([`karat_core::pystr::to_ascii_decimal`]: digit desimal Unicode
/// kategori Nd, mis. `０` fullwidth atau `٠` Arab-Indik, menjadi digit ASCII; spasi Unicode menjadi spasi; karakter
/// non-ASCII lain tidak sah), temuan review L1c-02. Huruf hex fullwidth (`ａ`) bukan Nd, jadi tetap tidak sah.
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
    fn uuid7_versi_varian_dan_monoton() {
        let t = 1_796_610_078_259_123_456_i128; // 2026-12-07
        let a = uuid7(t).unwrap();
        let b = uuid7(t).unwrap();
        assert_eq!(a.len(), 36);
        assert_eq!(&a[14..15], "7");
        assert!(matches!(&a[19..20], "8" | "9" | "a" | "b"));
        assert!(b > a, "{b} > {a}");
        // 48 bit pertama = milidetik.
        let ms = u64::from_str_radix(&a.replace('-', "")[..12], 16).unwrap();
        assert!(i128::from(ms) >= t / 1_000_000);
        // Jam mundur: timestamp tetap maju.
        let c = uuid7(t - 10_000_000_000).unwrap();
        assert!(c > b);
    }

    #[test]
    fn susun_bit() {
        let int = compose(0x0193_4f2a_1b2c, 0x3ff_ffff_ffff, 0xdead_beef);
        assert_eq!(format_uuid(int), "01934f2a-1b2c-7fff-bfff-ffffdeadbeef");
        assert_eq!(VERSION_7_FLAGS, 528_914_269_453_437_118_709_760);
    }

    #[test]
    fn validasi_gaya_python() {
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
        // L1c-02: digit Nd dinormalkan `int()` (oracle: `UUID('０1a2…')` sah); panjang dihitung atas teks asli.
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
