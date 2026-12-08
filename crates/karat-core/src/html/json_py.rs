//! `json.loads` Python 3.14 sebagai pemeriksa saja, untuk `utils/html_utils.py:is_json` (jalan pintas
//! `sanitize_html`).
//!
//! Port `json/decoder.py:JSONDecoder.decode` dan `Modules/_json.c:scan_once_unicode` (`strict=True`):
//!
//! - spasi hanya `[ \t\n\r]`, BOM di awal ditolak (`Unexpected UTF-8 BOM`), sisa teks = `Extra data`;
//! - literal `null`, `true`, `false`, `NaN`, `Infinity`, `-Infinity`;
//! - angka `-?(0|[1-9][0-9]*)(\.[0-9]+)?([eE][-+]?[0-9]+)?` (digit ASCII saja); bilangan bulat (tanpa pecahan dan
//!   eksponen) lebih dari 4.300 digit ditolak `int()` (`ValueError: Exceeds the limit (4300 digits)`), float tidak
//!   dibatasi (`1e400` = `inf`);
//! - string: karakter kontrol `< 0x20` ditolak, escape `\" \\ \/ \b \f \n \r \t \uXXXX`;
//! - koma di akhir array/objek ditolak, key objek wajib string.
//!
//! `is_json` hanya menangkap `ValueError`. Nesting yang terlalu dalam menghasilkan `RecursionError` (lolos menjadi
//! 500), dimodelkan sebagai [`JsonRecursionError`]. Pemindai Karat iteratif (tumpukan eksplisit) dan linear, jadi
//! batasnya ditegakkan sendiri ([`PY_JSON_MAX_DEPTH`], DEV-28).

use crate::error::{ExcType, FrappeError};
use std::fmt;

/// Kedalaman nesting `[`/`{` terdalam yang masih diterima; satu tingkat lebih dalam menjadi `RecursionError`.
///
/// CPython 3.14 tidak memakai hitungan rekursi tetap untuk pemindai JSON C: `_Py_EnterRecursiveCall` memeriksa sisa
/// stack C thread (8 MiB, `RLIMIT_STACK`), jadi batasnya bergantung pada dalamnya stack saat `json.loads` dipanggil.
/// Diukur 8 Des 2026 pada oracle v16.63.1, POST Guest `/api/method/frappe.ping` dengan `x="[" * n`
/// (`is_whitelisted` → `sanitize_html` → `is_json`), enam kali per `n`: 52145 selalu 200, 52146 kadang 200 kadang
/// 500, 52147 ke atas selalu 500 `RecursionError`. Interpreter polos di container yang sama: 52152 lolos, 52153
/// `RecursionError` (run lain: 52180/52181). Batasnya per jumlah kontainer terbuka: `[`, `{"a":`, dan campuran
/// `[{"a":` memberi jumlah yang sama, jadi satu hitungan untuk keduanya. Karat memilih batas deterministik: lolos
/// sampai 52145, `RecursionError` mulai 52146 (DEV-28).
pub const PY_JSON_MAX_DEPTH: usize = 52145;

/// `int()` Python menolak teks bilangan bulat lebih dari 4.300 digit (`sys.int_info.default_max_str_digits`).
const PY_INT_MAX_STR_DIGITS: usize = 4300;

/// Jenis kontainer yang membuat `json.loads` melewati batas stack.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JsonContainer {
    Array,
    Object,
}

/// `RecursionError` dari `json.loads` di dalam `sanitize_html` (HTTP 500).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JsonRecursionError {
    pub container: JsonContainer,
}

impl fmt::Display for JsonRecursionError {
    /// Teks CPython 3.14 (`Python/ceval.c:_Py_CheckRecursiveCall`, `Stack overflow (used %d kB)%s`) dengan pesan
    /// `_json.c`. Angka kB diukur di oracle lewat insert KT Simple sebagai Administrator (`notes` = `"[" * 60000 +
    /// "<b>x</b>"`): `used 8156 kB`. Interpreter polos memberi 8152, 8156, atau 8160 bergantung pada stack pemanggil
    /// (DEV-28).
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let what = match self.container {
            JsonContainer::Array => "array",
            JsonContainer::Object => "object",
        };
        write!(
            f,
            "Stack overflow (used 8156 kB) while decoding a JSON {what} from a unicode string"
        )
    }
}

impl std::error::Error for JsonRecursionError {}

impl From<JsonRecursionError> for FrappeError {
    /// `RecursionError` tanpa `msgprint` (500, `exc_type` `RecursionError`).
    fn from(e: JsonRecursionError) -> Self {
        FrappeError::new(ExcType::RecursionError, e.to_string())
    }
}

/// Hasil `json.loads(text)` di `is_json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JsonCheck {
    /// Diterima: `is_json` → `True`.
    Valid,
    /// `ValueError` (`JSONDecodeError` atau batas digit `int`): `is_json` → `False`.
    Invalid,
    /// `RecursionError`: tidak ditangkap `is_json`.
    TooDeep(JsonRecursionError),
}

/// `json.loads(text)` dengan hasil tiga arah ([`JsonCheck`]).
pub fn check_json_py(s: &str) -> JsonCheck {
    match Scanner::new(s).document() {
        Ok(true) => JsonCheck::Valid,
        Ok(false) => JsonCheck::Invalid,
        Err(e) => JsonCheck::TooDeep(e),
    }
}

/// `html_utils.py:is_json(text)`: `Ok(true)` bila `json.loads` menerima teks, `Ok(false)` bila `ValueError`, `Err`
/// bila `RecursionError` (diteruskan pemanggil seperti upstream).
pub fn is_json_py(s: &str) -> Result<bool, JsonRecursionError> {
    Scanner::new(s).document()
}

/// Kontainer yang sedang dipindai.
enum Frame {
    /// `first`: tepat setelah `[`, belum ada elemen.
    Array { first: bool },
    /// `first`: tepat setelah `{`, belum ada pasangan key/nilai.
    Object { first: bool },
}

/// Galat satu langkah: `None` = `ValueError`, `Some` = `RecursionError`.
type Step<T> = Result<T, Option<JsonRecursionError>>;

struct Scanner<'a> {
    b: &'a [u8],
    i: usize,
}

impl<'a> Scanner<'a> {
    fn new(s: &'a str) -> Self {
        Self {
            b: s.as_bytes(),
            i: 0,
        }
    }

    /// `JSONDecoder.decode`.
    fn document(mut self) -> Result<bool, JsonRecursionError> {
        if self.b.starts_with("\u{feff}".as_bytes()) {
            return Ok(false);
        }
        self.ws();
        match self.value() {
            Ok(()) => {
                self.ws();
                Ok(self.i == self.b.len())
            }
            Err(None) => Ok(false),
            Err(Some(e)) => Err(e),
        }
    }

    fn peek(&self) -> Option<u8> {
        self.b.get(self.i).copied()
    }

    /// `WHITESPACE = r'[ \t\n\r]*'`.
    fn ws(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.i += 1;
        }
    }

    fn eat(&mut self, lit: &[u8]) -> bool {
        let found = self
            .b
            .get(self.i..)
            .is_some_and(|rest| rest.starts_with(lit));
        if found {
            self.i += lit.len();
        }
        found
    }

    /// Satu nilai lengkap. Pemindai C rekursif membaca kiri ke kanan dan berhenti di galat pertama; tumpukan
    /// eksplisit di sini menjaga urutan itu, termasuk `RecursionError` saat membuka kontainer di kedalaman
    /// `PY_JSON_MAX_DEPTH + 1` sebelum isinya dibaca.
    fn value(&mut self) -> Step<()> {
        let mut stack: Vec<Frame> = Vec::new();
        loop {
            // Mengharapkan satu nilai; spasi sebelumnya sudah dilewati.
            match self.peek() {
                Some(open @ (b'[' | b'{')) => {
                    let container = if open == b'[' {
                        JsonContainer::Array
                    } else {
                        JsonContainer::Object
                    };
                    if stack.len() >= PY_JSON_MAX_DEPTH {
                        return Err(Some(JsonRecursionError { container }));
                    }
                    self.i += 1;
                    self.ws();
                    stack.push(match container {
                        JsonContainer::Array => Frame::Array { first: true },
                        JsonContainer::Object => Frame::Object { first: true },
                    });
                }
                _ => self.scalar()?,
            }
            // Tutup kontainer selama bisa; berhenti saat nilai berikutnya diharapkan.
            loop {
                let Some(top) = stack.last_mut() else {
                    return Ok(());
                };
                match top {
                    Frame::Array { first } => {
                        if *first {
                            *first = false;
                            if self.peek() == Some(b']') {
                                self.i += 1;
                                stack.pop();
                                continue;
                            }
                            break;
                        }
                        self.ws();
                        match self.peek() {
                            Some(b']') => {
                                self.i += 1;
                                stack.pop();
                            }
                            Some(b',') => {
                                self.i += 1;
                                self.ws();
                                // `Illegal trailing comma before end of array`.
                                if self.peek() == Some(b']') {
                                    return Err(None);
                                }
                                break;
                            }
                            _ => return Err(None),
                        }
                    }
                    Frame::Object { first } => {
                        if *first {
                            *first = false;
                            if self.peek() == Some(b'}') {
                                self.i += 1;
                                stack.pop();
                                continue;
                            }
                        } else {
                            self.ws();
                            match self.peek() {
                                Some(b'}') => {
                                    self.i += 1;
                                    stack.pop();
                                    continue;
                                }
                                Some(b',') => {
                                    self.i += 1;
                                    self.ws();
                                    // `Illegal trailing comma before end of object`.
                                    if self.peek() == Some(b'}') {
                                        return Err(None);
                                    }
                                }
                                _ => return Err(None),
                            }
                        }
                        // `Expecting property name enclosed in double quotes`.
                        if self.peek() != Some(b'"') {
                            return Err(None);
                        }
                        self.string()?;
                        self.ws();
                        if !self.eat(b":") {
                            return Err(None);
                        }
                        self.ws();
                        break;
                    }
                }
            }
        }
    }

    /// String, angka, atau literal.
    fn scalar(&mut self) -> Step<()> {
        match self.peek() {
            Some(b'"') => self.string(),
            Some(b'n') if self.eat(b"null") => Ok(()),
            Some(b't') if self.eat(b"true") => Ok(()),
            Some(b'f') if self.eat(b"false") => Ok(()),
            Some(b'N') if self.eat(b"NaN") => Ok(()),
            Some(b'I') if self.eat(b"Infinity") => Ok(()),
            Some(b'-') if self.eat(b"-Infinity") => Ok(()),
            Some(b'-' | b'0'..=b'9') => self.number(),
            _ => Err(None),
        }
    }

    fn digits(&mut self) -> usize {
        let start = self.i;
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.i += 1;
        }
        self.i - start
    }

    /// `_match_number_unicode`.
    fn number(&mut self) -> Step<()> {
        if self.peek() == Some(b'-') {
            self.i += 1;
        }
        let int_digits = match self.peek() {
            Some(b'0') => {
                self.i += 1;
                1
            }
            Some(b'1'..=b'9') => self.digits(),
            _ => return Err(None),
        };
        let mut is_float = false;
        if self.peek() == Some(b'.') && matches!(self.b.get(self.i + 1), Some(b'0'..=b'9')) {
            is_float = true;
            self.i += 1;
            self.digits();
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            let save = self.i;
            self.i += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.i += 1;
            }
            if self.digits() > 0 {
                is_float = true;
            } else {
                // `1e` = angka `1` lalu `e` sisa (`Extra data`).
                self.i = save;
            }
        }
        if !is_float && int_digits > PY_INT_MAX_STR_DIGITS {
            return Err(None);
        }
        Ok(())
    }

    /// `scanstring_unicode` (strict).
    fn string(&mut self) -> Step<()> {
        self.i += 1;
        loop {
            match self.peek() {
                None => return Err(None),
                Some(b'"') => {
                    self.i += 1;
                    return Ok(());
                }
                Some(c) if c < 0x20 => return Err(None),
                Some(b'\\') => {
                    self.i += 1;
                    match self.peek() {
                        Some(b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't') => self.i += 1,
                        Some(b'u') => {
                            let hex_ok = self
                                .b
                                .get(self.i + 1..self.i + 5)
                                .is_some_and(|h| h.iter().all(u8::is_ascii_hexdigit));
                            if !hex_ok {
                                return Err(None);
                            }
                            self.i += 5;
                        }
                        _ => return Err(None),
                    }
                }
                Some(_) => self.i += 1,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn deep(open: &str, n: usize, tail: &str) -> String {
        format!("{}{tail}", open.repeat(n))
    }

    #[test]
    fn literal_dan_angka() {
        for (s, want) in [
            ("", false),
            (" 1 ", true),
            ("NaN", true),
            ("-NaN", false),
            ("-Infinity", true),
            ("+1", false),
            ("01", false),
            ("1.", false),
            ("1e", false),
            ("1e+5", true),
            ("\u{feff}1", false),
            ("\x0c1", false),
            ("[1,]", false),
            ("{\"a\":1,}", false),
            ("{\"a\" : [true, null, -0.5e-3]}", true),
            ("\"\\u00e9\"", true),
            ("\"\\u00g9\"", false),
            ("\"a\x01\"", false),
            ("\"\\x41\"", false),
            ("１", false),
        ] {
            assert_eq!(is_json_py(s).unwrap(), want, "{s:?}");
        }
    }

    #[test]
    fn batas_digit_int() {
        assert!(is_json_py(&"1".repeat(4300)).unwrap());
        assert!(!is_json_py(&"1".repeat(4301)).unwrap());
        assert!(is_json_py(&format!("-{}", "1".repeat(4300))).unwrap());
        assert!(!is_json_py(&format!("-{}", "1".repeat(4301))).unwrap());
        assert!(is_json_py(&format!("{}.0", "1".repeat(4301))).unwrap());
        assert!(is_json_py(&format!("{}e0", "1".repeat(4301))).unwrap());
    }

    /// DEV-28: batas deterministik Karat. Oracle (jalur HTTP Guest): 52145 selalu lolos, 52146 tidak
    /// deterministik, 52147 selalu `RecursionError`.
    #[test]
    fn batas_kedalaman_deterministik() {
        let ok = deep("[", PY_JSON_MAX_DEPTH, "");
        assert_eq!(check_json_py(&ok), JsonCheck::Invalid);
        let ok_full = format!("{}{}", ok, "]".repeat(PY_JSON_MAX_DEPTH));
        assert_eq!(check_json_py(&ok_full), JsonCheck::Valid);
        let too_deep = deep("[", PY_JSON_MAX_DEPTH + 1, "");
        assert_eq!(
            check_json_py(&too_deep),
            JsonCheck::TooDeep(JsonRecursionError {
                container: JsonContainer::Array
            })
        );
        assert_eq!(PY_JSON_MAX_DEPTH, 52145);
        let obj = deep("{\"a\":", PY_JSON_MAX_DEPTH + 1, "");
        let err = is_json_py(&obj).unwrap_err();
        assert_eq!(
            err.to_string(),
            "Stack overflow (used 8156 kB) while decoding a JSON object from a unicode string"
        );
        let fe = FrappeError::from(err);
        assert_eq!(fe.exc, ExcType::RecursionError);
        assert_eq!(fe.http_status_code(), 500);
        // Objek dan campuran dihitung per kontainer terbuka, sama dengan array (diukur di oracle).
        let obj_ok = format!(
            "{}1{}",
            "{\"a\":".repeat(PY_JSON_MAX_DEPTH),
            "}".repeat(PY_JSON_MAX_DEPTH)
        );
        assert_eq!(check_json_py(&obj_ok), JsonCheck::Valid);
        let pairs = (PY_JSON_MAX_DEPTH - 1) / 2;
        let mixed_ok = format!("{}[", "[{\"a\":".repeat(pairs));
        assert_eq!(check_json_py(&mixed_ok), JsonCheck::Invalid);
        let mixed_deep = format!("{}[{{", "[{\"a\":".repeat(pairs));
        assert_eq!(
            check_json_py(&mixed_deep),
            JsonCheck::TooDeep(JsonRecursionError {
                container: JsonContainer::Object
            })
        );
        // Galat sintaks sebelum kedalaman batas menang (urutan kiri ke kanan pemindai C).
        let early = format!("[1 2{}", "[".repeat(PY_JSON_MAX_DEPTH + 10));
        assert_eq!(check_json_py(&early), JsonCheck::Invalid);
    }
}
