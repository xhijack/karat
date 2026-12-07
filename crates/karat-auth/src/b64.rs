//! `base64.b64decode(s)` dan `base64.urlsafe_b64decode(s)` Python (CPython 3.14 oracle, `validate=False`):
//! `_bytes_from_decode_data` lalu `binascii.a2b_base64` mode non-strict (docs/m2/auth.md 2.10, jebakan 5).
//!
//! Aturan yang terlihat dari luar (diuji terhadap 400 masukan oracle, `tests/data/b64_cases.oracle.json`):
//!
//! - masukan `str` non-ASCII: `ValueError` (bukan `binascii.Error`), di `validate_auth` ditelan menjadi 401;
//! - karakter di luar alfabet base64 dibuang;
//! - `=` hanya dihitung sebagai padding bila posisi dalam kuartet >= 2; karakter data berikutnya me-reset hitungan
//!   padding dan decode berlanjut (`"YQ==YQ=="` = `b"a\x06\x10"`);
//! - di akhir: sisa satu karakter data atau sisa dua/tiga karakter dengan padding kurang adalah `binascii.Error`.

/// Kegagalan decode, dibedakan menurut kelas exception Python.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PyB64Error {
    /// `ValueError: string argument should contain only ASCII characters`.
    #[error("string argument should contain only ASCII characters")]
    NonAscii,
    /// `binascii.Error` (`Incorrect padding` atau jumlah karakter data 1 lebih dari kelipatan 4).
    #[error("Incorrect padding")]
    Binascii,
}

/// Nilai 6-bit karakter alfabet base64 standar.
fn sextet(b: u8) -> Option<u8> {
    match b {
        b'A'..=b'Z' => Some(b - b'A'),
        b'a'..=b'z' => Some(b - b'a' + 26),
        b'0'..=b'9' => Some(b - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

/// `base64.b64decode(s)` untuk `s` berupa `str` yang byte-nya diberikan apa adanya (header werkzeug dibaca
/// latin-1, jadi setiap byte >= 0x80 adalah karakter non-ASCII).
pub fn py_b64decode(input: &[u8]) -> Result<Vec<u8>, PyB64Error> {
    if !input.is_ascii() {
        return Err(PyB64Error::NonAscii);
    }
    a2b_base64(input)
}

/// `base64.urlsafe_b64decode(b)` untuk masukan `bytes` (tanpa cek ASCII; byte di luar alfabet dibuang):
/// `-`/`_` diterjemahkan ke `+`/`/` lalu `binascii.a2b_base64`. Dipakai Fernet (`encode(txt)` memberi bytes).
pub fn py_urlsafe_b64decode(input: &[u8]) -> Result<Vec<u8>, PyB64Error> {
    let translated: Vec<u8> = input
        .iter()
        .map(|b| match b {
            b'-' => b'+',
            b'_' => b'/',
            other => *other,
        })
        .collect();
    a2b_base64(&translated)
}

/// `binascii.a2b_base64(data, strict_mode=False)`.
fn a2b_base64(data: &[u8]) -> Result<Vec<u8>, PyB64Error> {
    let mut out = Vec::with_capacity(data.len().div_ceil(4) * 3);
    let mut quad_pos = 0u8;
    let mut leftchar = 0u8;
    let mut pads = 0u8;
    for &ch in data {
        if ch == b'=' {
            if quad_pos >= 2 {
                pads = pads.saturating_add(1);
            }
            continue;
        }
        let Some(v) = sextet(ch) else {
            continue;
        };
        pads = 0;
        match quad_pos {
            0 => {
                quad_pos = 1;
                leftchar = v;
            }
            1 => {
                quad_pos = 2;
                out.push((leftchar << 2) | (v >> 4));
                leftchar = v & 0x0f;
            }
            2 => {
                quad_pos = 3;
                out.push((leftchar << 4) | (v >> 2));
                leftchar = v & 0x03;
            }
            _ => {
                quad_pos = 0;
                out.push((leftchar << 6) | v);
                leftchar = 0;
            }
        }
    }
    match quad_pos {
        0 => Ok(out),
        1 => Err(PyB64Error::Binascii),
        q if u16::from(q) + u16::from(pads) >= 4 => Ok(out),
        _ => Err(PyB64Error::Binascii),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    fn hex(b: &[u8]) -> String {
        b.iter().map(|x| format!("{x:02x}")).collect()
    }

    /// 400 masukan dari `base64.b64decode` CPython 3.14 oracle (`tests/data/gen_b64_cases.py`).
    #[test]
    fn sama_dengan_python_oracle() {
        let raw = include_str!("../tests/data/b64_cases.oracle.json");
        let cases: Vec<(String, Option<String>)> = serde_json::from_str(raw).unwrap();
        assert_eq!(cases.len(), 400);
        for (input, want) in cases {
            let got = py_b64decode(input.as_bytes()).ok().map(|b| hex(&b));
            assert_eq!(got, want, "masukan {input:?}");
        }
    }

    #[test]
    fn contoh_auth_md() {
        assert_eq!(py_b64decode(b"YQ==YQ==").unwrap(), b"a\x06\x10");
        assert_eq!(py_b64decode(b"Y=Tpi").unwrap(), b"a:b");
        assert_eq!(py_b64decode(b"YTpi====").unwrap(), b"a:b");
        assert_eq!(py_b64decode(b"YTp=").unwrap(), b"a:");
        assert_eq!(py_b64decode(b"!!!").unwrap(), b"");
        assert_eq!(py_b64decode(b"a"), Err(PyB64Error::Binascii));
        assert_eq!(py_b64decode(b"=YQ="), Err(PyB64Error::Binascii));
        assert_eq!(py_b64decode(b"YTp\xe9"), Err(PyB64Error::NonAscii));
    }

    #[test]
    fn urlsafe() {
        // base64.urlsafe_b64encode(b"\xfb\xff") == b"-_8="
        assert_eq!(py_urlsafe_b64decode(b"-_8=").unwrap(), b"\xfb\xff");
        // bytes: byte non-ASCII dibuang seperti karakter asing lain.
        assert_eq!(py_urlsafe_b64decode(b"-_\xe98=").unwrap(), b"\xfb\xff");
        assert_eq!(py_b64decode(b"-_8="), Err(PyB64Error::Binascii));
    }
}
