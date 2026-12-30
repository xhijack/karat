//! Contents of a `File`: `content`/`_content` (`bytes | str`), `get_content_hash`,
//! `decode_file_content`/`safe_b64decode` (`core/doctype/file/utils.py`, `utils/__init__.py`), text decoding with
//! `FILE_ENCODING_OPTIONS` and binary detection with `filetype.guess` 1.2.0 (`File.get_content` 804-840).

use karat_core::{ExcType, FrappeError, FrappeResult};
use md5::{Digest, Md5};

/// `content: bytes | str` (`File.content`, `File._content`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileContent {
    Bytes(Vec<u8>),
    Text(String),
}

impl FileContent {
    /// `content.encode()` for `str` (UTF-8), as is for `bytes`.
    pub fn to_bytes(&self) -> Vec<u8> {
        match self {
            FileContent::Bytes(b) => b.clone(),
            FileContent::Text(s) => s.as_bytes().to_vec(),
        }
    }

    /// The bytes of `content.encode()` without a copy.
    pub fn as_bytes(&self) -> &[u8] {
        match self {
            FileContent::Bytes(b) => b,
            FileContent::Text(s) => s.as_bytes(),
        }
    }

    /// `len(content)`: number of characters for `str`, number of bytes for `bytes` (`File.check_max_file_size`).
    pub fn py_len(&self) -> usize {
        match self {
            FileContent::Bytes(b) => b.len(),
            FileContent::Text(s) => s.chars().count(),
        }
    }

    /// `not content`.
    pub fn is_empty(&self) -> bool {
        match self {
            FileContent::Bytes(b) => b.is_empty(),
            FileContent::Text(s) => s.is_empty(),
        }
    }
}

impl AsRef<[u8]> for FileContent {
    fn as_ref(&self) -> &[u8] {
        self.as_bytes()
    }
}

/// `utils.py:get_content_hash`: `hashlib.md5(content).hexdigest()` (`str` is encoded as UTF-8).
pub fn content_hash(content: &FileContent) -> String {
    md5_hex(content.as_bytes())
}

/// `hashlib.md5(b).hexdigest()`.
pub fn md5_hex(b: &[u8]) -> String {
    let digest = Md5::digest(b);
    digest.iter().map(|x| format!("{x:02x}")).collect()
}

/// `utils.py:decode_file_content`: `str` is encoded as UTF-8, the part after the first comma (`split(b",")[1]`),
/// then `safe_b64decode`.
pub fn decode_file_content(content: &FileContent) -> FrappeResult<Vec<u8>> {
    let raw = content.as_bytes();
    let part = match raw.iter().position(|&b| b == b',') {
        Some(i) => {
            let rest = &raw[i + 1..];
            // `split(b",")[1]`: only up to the next comma.
            match rest.iter().position(|&b| b == b',') {
                Some(j) => &rest[..j],
                None => rest,
            }
        }
        None => raw,
    };
    safe_b64decode(part)
}

/// `utils/__init__.py:safe_b64decode`: `base64.b64decode(binary + b"===")` = `binascii.a2b_base64` in non-strict
/// mode (CPython 3.14): characters outside the alphabet are dropped, complete padding ends the decoding.
pub fn safe_b64decode(input: &[u8]) -> FrappeResult<Vec<u8>> {
    let mut data = input.to_vec();
    data.extend_from_slice(b"===");
    let mut out = Vec::with_capacity(data.len() / 4 * 3);
    let mut quad_pos = 0u8;
    let mut leftchar = 0u8;
    let mut pads = 0usize;
    let mut data_chars = 0usize;
    for &ch in &data {
        if ch == b'=' {
            if quad_pos >= 2 {
                pads += 1;
                if usize::from(quad_pos) + pads >= 4 {
                    return Ok(out);
                }
            }
            continue;
        }
        let Some(v) = b64_value(ch) else {
            continue;
        };
        data_chars += 1;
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
    if quad_pos == 0 {
        return Ok(out);
    }
    let msg = if quad_pos == 1 {
        format!(
            "Invalid base64-encoded string: number of data characters ({data_chars}) cannot be 1 more than a \
             multiple of 4"
        )
    } else {
        "Incorrect padding".to_owned()
    };
    Err(FrappeError::new(ExcType::BinasciiError, msg))
}

fn b64_value(ch: u8) -> Option<u8> {
    match ch {
        b'A'..=b'Z' => Some(ch - b'A'),
        b'a'..=b'z' => Some(ch - b'a' + 26),
        b'0'..=b'9' => Some(ch - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

/// `OLE_FILE_SIGNATURE` (`file.py` 47).
const OLE_FILE_SIGNATURE: &[u8] = b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1";

/// File contents from disk (`File.get_content` 822-838): when `filetype.guess` does not recognise them and they are
/// not OLE2, try `utf-8-sig`, `utf-8`, `windows-1250`, `windows-1252`; all fail = `bytes`.
pub fn from_disk(bytes: Vec<u8>) -> FileContent {
    if filetype_known(&bytes) || bytes.starts_with(OLE_FILE_SIGNATURE) {
        return FileContent::Bytes(bytes);
    }
    match decode_text(&bytes) {
        Some(s) => FileContent::Text(s),
        None => FileContent::Bytes(bytes),
    }
}

/// `bytes.decode(enc)` for `FILE_ENCODING_OPTIONS` in order.
pub fn decode_text(bytes: &[u8]) -> Option<String> {
    let body = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    if let Ok(s) = std::str::from_utf8(body) {
        return Some(s.to_owned());
    }
    decode_cp(bytes, &CP1250).or_else(|| decode_cp(bytes, &CP1252))
}

fn decode_cp(bytes: &[u8], high: &[u16; 128]) -> Option<String> {
    let mut s = String::with_capacity(bytes.len());
    for &b in bytes {
        if b < 0x80 {
            s.push(char::from(b));
        } else {
            let cp = high[usize::from(b - 0x80)];
            if cp == 0 {
                return None;
            }
            s.push(char::from_u32(u32::from(cp))?);
        }
    }
    Some(s)
}

/// `bytes([b]).decode("cp1250")` for 0x80-0xFF (0 = undefined, `UnicodeDecodeError`).
const CP1250: [u16; 128] = [
    0x20AC, 0, 0x201A, 0, 0x201E, 0x2026, 0x2020, 0x2021, 0, 0x2030, 0x0160, 0x2039, 0x015A,
    0x0164, 0x017D, 0x0179, 0, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2013, 0x2014, 0, 0x2122,
    0x0161, 0x203A, 0x015B, 0x0165, 0x017E, 0x017A, 0x00A0, 0x02C7, 0x02D8, 0x0141, 0x00A4, 0x0104,
    0x00A6, 0x00A7, 0x00A8, 0x00A9, 0x015E, 0x00AB, 0x00AC, 0x00AD, 0x00AE, 0x017B, 0x00B0, 0x00B1,
    0x02DB, 0x0142, 0x00B4, 0x00B5, 0x00B6, 0x00B7, 0x00B8, 0x0105, 0x015F, 0x00BB, 0x013D, 0x02DD,
    0x013E, 0x017C, 0x0154, 0x00C1, 0x00C2, 0x0102, 0x00C4, 0x0139, 0x0106, 0x00C7, 0x010C, 0x00C9,
    0x0118, 0x00CB, 0x011A, 0x00CD, 0x00CE, 0x010E, 0x0110, 0x0143, 0x0147, 0x00D3, 0x00D4, 0x0150,
    0x00D6, 0x00D7, 0x0158, 0x016E, 0x00DA, 0x0170, 0x00DC, 0x00DD, 0x0162, 0x00DF, 0x0155, 0x00E1,
    0x00E2, 0x0103, 0x00E4, 0x013A, 0x0107, 0x00E7, 0x010D, 0x00E9, 0x0119, 0x00EB, 0x011B, 0x00ED,
    0x00EE, 0x010F, 0x0111, 0x0144, 0x0148, 0x00F3, 0x00F4, 0x0151, 0x00F6, 0x00F7, 0x0159, 0x016F,
    0x00FA, 0x0171, 0x00FC, 0x00FD, 0x0163, 0x02D9,
];

/// `bytes([b]).decode("cp1252")` for 0x80-0xFF.
const CP1252: [u16; 128] = {
    let mut t = [0u16; 128];
    let low: [u16; 32] = [
        0x20AC, 0, 0x201A, 0x0192, 0x201E, 0x2026, 0x2020, 0x2021, 0x02C6, 0x2030, 0x0160, 0x2039,
        0x0152, 0, 0x017D, 0, 0, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2013, 0x2014, 0x02DC,
        0x2122, 0x0161, 0x203A, 0x0153, 0, 0x017E, 0x0178,
    ];
    let mut i = 0;
    while i < 128 {
        t[i] = if i < 32 { low[i] } else { 0x80 + i as u16 };
        i += 1;
    }
    t
};

/// `filetype.guess(buf) is not None` (filetype 1.2.0, `match(obj, TYPES)` over the first 8192 bytes): the matcher
/// order has no effect because only the existence of a match is used.
pub fn filetype_known(buf: &[u8]) -> bool {
    if buf.is_empty() {
        return false;
    }
    let b = &buf[..buf.len().min(8192)];
    MATCHERS.iter().any(|m| m(b))
}

type Matcher = fn(&[u8]) -> bool;

fn seq(b: &[u8], i: usize, s: &[u8]) -> bool {
    b.get(i..i + s.len()) == Some(s)
}

/// `IsoBmff._is_isobmff` + `_get_ftyp`: `(major_brand, compatible_brands)`.
fn ftyp(b: &[u8]) -> Option<(&[u8], Vec<&[u8]>)> {
    if b.len() < 16 || !seq(b, 4, b"ftyp") {
        return None;
    }
    let len = usize::try_from(u32::from_be_bytes([b[0], b[1], b[2], b[3]])).ok()?;
    if b.len() < len {
        return None;
    }
    let major = b.get(8..12)?;
    let mut compat = Vec::new();
    let mut i = 16;
    while i < len {
        compat.push(b.get(i..i + 4).unwrap_or(&[]));
        i += 4;
    }
    Some((major, compat))
}

fn heif_brand(b: &[u8], brand: &[u8]) -> bool {
    ftyp(b).is_some_and(|(major, compat)| {
        major == brand || ((major == b"mif1" || major == b"msf1") && compat.contains(&brand))
    })
}

fn apng(b: &[u8]) -> bool {
    if b.len() <= 8 || !seq(b, 0, b"\x89PNG\r\n\x1a\n") {
        return false;
    }
    let mut i = 8usize;
    while b.len() > i {
        let len_bytes = b.get(i..(i + 4).min(b.len())).unwrap_or(&[]);
        let data_length = len_bytes.iter().fold(0usize, |acc, &x| {
            acc.saturating_mul(256).saturating_add(usize::from(x))
        });
        i += 4;
        let chunk: String = b
            .get(i..(i + 4).min(b.len()))
            .unwrap_or(&[])
            .iter()
            .filter(|c| c.is_ascii())
            .map(|&c| char::from(c))
            .collect();
        i += 4;
        if chunk == "IDAT" || chunk == "IEND" {
            return false;
        } else if chunk == "acTL" {
            return true;
        }
        i = i.saturating_add(data_length).saturating_add(4);
    }
    false
}

fn tiff_head(b: &[u8]) -> bool {
    seq(b, 0, b"II\x2a\x00") || seq(b, 0, b"MM\x00\x2a")
}

fn zstd(b: &[u8]) -> bool {
    if b.len() > 3 && (0x22..=0x28).contains(&b[0]) && seq(b, 1, b"\xb5\x2f\xfd") {
        return true;
    }
    if b.len() < 8 {
        return false;
    }
    let magic = u32::from_le_bytes([b[0], b[1], b[2], b[3]]) & 0xFFFF_FFF0;
    if magic == 0x184D_2A50 {
        let Ok(user) = usize::try_from(u32::from_le_bytes([b[4], b[5], b[6], b[7]])) else {
            return false;
        };
        if b.len() < 8 + user {
            return false;
        }
        return zstd(&b[8 + user..]);
    }
    false
}

/// `search_signature(buf, start, 6000)`: position of the first `PK\x03\x04` in `buf[start:start+6000]`.
fn zip_sig(b: &[u8], start: usize) -> Option<usize> {
    let end = (start + 6000).min(b.len());
    b.get(start..end)?
        .windows(4)
        .position(|w| w == b"PK\x03\x04")
        .map(|p| p + start)
}

/// `OfficeOpenXml` (docx/xlsx/pptx) combined: one of them matches when the name of the first file, or of one of
/// the next four local headers after `[Content_Types].xml`/`_rels/.rels`/`docProps`, starts with `word/`, `ppt/`,
/// or `xl/`.
fn ooxml(b: &[u8]) -> bool {
    if zip_sig(b, 0) != Some(0) {
        return false;
    }
    let is_name = |off: usize| {
        [&b"word/"[..], b"ppt/", b"xl/"]
            .iter()
            .any(|n| seq(b, off, n))
    };
    if is_name(30) {
        return true;
    }
    if !(seq(b, 30, b"[Content_Types].xml")
        || seq(b, 30, b"_rels/.rels")
        || seq(b, 30, b"docProps"))
    {
        return false;
    }
    let mut idx = 0usize;
    for _ in 0..4 {
        match zip_sig(b, idx + 4) {
            Some(n) => idx = n,
            None => return false,
        }
        if is_name(idx + 30) {
            return true;
        }
    }
    false
}

/// `OpenDocument` (odt/ods/odp): the first file `mimetype` holds the MIME type of the kind.
fn odf(b: &[u8]) -> bool {
    zip_sig(b, 0) == Some(0)
        && seq(b, 30, b"mimetype")
        && [
            &b"application/vnd.oasis.opendocument.text"[..],
            b"application/vnd.oasis.opendocument.spreadsheet",
            b"application/vnd.oasis.opendocument.presentation",
        ]
        .iter()
        .any(|m| seq(b, 38, m))
}

fn ole(b: &[u8], min: usize) -> bool {
    b.len() > min && seq(b, 0, OLE_FILE_SIGNATURE)
}

const MATCHERS: &[Matcher] = &[
    // IMAGE
    |b| b.len() > 2 && seq(b, 0, b"\xff\xd8\xff"),
    |b| b.len() > 50 && seq(b, 0, b"\x00\x00\x00\x0c") && seq(b, 16, b"ftypjp2 "),
    apng,
    |b| b.len() > 3 && seq(b, 0, b"\x89PNG"),
    |b| b.len() > 2 && seq(b, 0, b"GIF"),
    |b| b.len() > 13 && seq(b, 0, b"RIFF") && seq(b, 8, b"WEBPVP"),
    |b| b.len() > 9 && tiff_head(b),
    |b| b.len() > 1 && seq(b, 0, b"BM"),
    |b| b.len() > 2 && seq(b, 0, b"II\xbc"),
    |b| b.len() > 3 && seq(b, 0, b"8BPS"),
    |b| b.len() > 3 && seq(b, 0, b"\x00\x00\x01\x00"),
    |b| heif_brand(b, b"heic"),
    |b| b.len() > 132 && seq(b, 128, b"DICM"),
    |b| seq(b, 0, b"AC10"),
    |b| seq(b, 0, b"gimp xcf v"),
    |b| heif_brand(b, b"avif"),
    // VIDEO
    |b| {
        ftyp(b).is_some_and(|(major, compat)| {
            let ok = |x: &[u8]| x == b"mp41" || x == b"mp42" || x == b"isom";
            compat.iter().any(|c| ok(c)) || ok(major)
        })
    },
    |b| b.len() > 10 && seq(b, 0, b"\x00\x00\x00\x1cftypM4V"),
    |b| seq(b, 0, b"\x1a\x45\xdf\xa3") && contains(b, b"\x42\x82\x88matroska"),
    |b| seq(b, 0, b"\x1a\x45\xdf\xa3") && contains(b, b"\x42\x82\x84webm"),
    |b| ftyp(b).is_some_and(|(major, _)| major == b"qt  "),
    |b| b.len() > 11 && seq(b, 0, b"RIFF") && seq(b, 8, b"AVI "),
    |b| b.len() > 9 && seq(b, 0, b"\x30\x26\xb2\x75\x8e\x66\xcf\x11\xa6\xd9"),
    |b| b.len() > 3 && seq(b, 0, b"FLV\x01"),
    |b| b.len() > 3 && seq(b, 0, b"\x00\x00\x01") && (0xb0..=0xbf).contains(&b[3]),
    |b| seq(b, 0, b"ftyp3gp"),
    // AUDIO
    |b| b.len() > 3 && seq(b, 0, b"MThd"),
    |b| {
        b.len() > 2
            && (seq(b, 0, b"ID3")
                || seq(b, 0, b"\xff\xf2")
                || seq(b, 0, b"\xff\xf3")
                || seq(b, 0, b"\xff\xfb"))
    },
    |b| b.len() > 10 && (seq(b, 4, b"ftypM4A") || seq(b, 0, b"M4A ")),
    |b| b.len() > 3 && seq(b, 0, b"OggS"),
    |b| b.len() > 3 && seq(b, 0, b"fLaC"),
    |b| b.len() > 11 && seq(b, 0, b"RIFF") && seq(b, 8, b"WAVE"),
    |b| b.len() > 11 && seq(b, 0, b"#!AMR\n"),
    |b| seq(b, 0, b"\xff\xf1") || seq(b, 0, b"\xff\xf9"),
    |b| b.len() > 11 && seq(b, 0, b"FORM") && seq(b, 8, b"AIFF"),
    // FONT
    |b| b.len() > 7 && seq(b, 0, b"wOFF") && woff_flavor(b),
    |b| b.len() > 7 && seq(b, 0, b"wOF2") && woff_flavor(b),
    |b| b.len() > 4 && seq(b, 0, b"\x00\x01\x00\x00\x00"),
    |b| b.len() > 4 && seq(b, 0, b"OTTO\x00"),
    // DOCUMENT
    |b| {
        ole(b, 515)
            && (seq(b, 512, b"\xec\xa5\xc1\x00")
                || (b.len() > 2142
                    && contains(
                        &b[2075..2142],
                        b"\x00\x0a\x00\x00\x00MSWordDoc\x00\x10\x00\x00\x00Word.Document.8\x00\xf49\xb2q",
                    )))
    },
    |b| {
        ole(b, 520)
            && ((seq(b, 512, b"\xfd\xff\xff\xff") && (b[518] == 0x00 || b[518] == 0x02))
                || seq(b, 512, b"\x09\x08\x10\x00\x00\x06\x05\x00")
                || (b.len() > 2095
                    && contains(
                        &b[1568..2095],
                        b"\xe2\x00\x00\x00\x5c\x00\x70\x00\x04\x00\x00Calc",
                    )))
    },
    |b| {
        ole(b, 524)
            && (seq(b, 512, b"\xa0\x46\x1d\xf0")
                || seq(b, 512, b"\x00\x6e\x1e\xf0")
                || seq(b, 512, b"\x0f\x00\xe8\x03")
                || (seq(b, 512, b"\xfd\xff\xff\xff") && seq(b, 522, b"\x00\x00"))
                || (b.len() > 2096
                    && seq(b, 2072, b"\x00\xb9\x29\xe8\x11\x00\x00\x00MS PowerPoint 97")))
    },
    ooxml,
    odf,
    // ARCHIVE
    |b| b.len() > 57 && seq(b, 0, b"PK\x03\x04") && seq(b, 30, b"mimetypeapplication/epub+zip"),
    |b| {
        b.len() > 3
            && seq(b, 0, b"PK")
            && matches!(b[2], 0x3 | 0x5 | 0x7)
            && matches!(b[3], 0x4 | 0x6 | 0x8)
    },
    |b| b.len() > 261 && seq(b, 257, b"ustar"),
    |b| b.len() > 6 && seq(b, 0, b"Rar!\x1a\x07") && (b[6] == 0 || b[6] == 1),
    |b| b.len() > 2 && seq(b, 0, b"\x1f\x8b\x08"),
    |b| b.len() > 2 && seq(b, 0, b"BZh"),
    |b| b.len() > 5 && seq(b, 0, b"7z\xbc\xaf\x27\x1c"),
    |b| {
        let b = if b.len() > 3 && seq(b, 0, b"\xef\xbb\xbf") {
            &b[3..]
        } else {
            b
        };
        b.len() > 3 && seq(b, 0, b"%PDF")
    },
    |b| b.len() > 1 && seq(b, 0, b"MZ"),
    |b| b.len() > 2 && (b[0] == 0x43 || b[0] == 0x46) && seq(b, 1, b"WS"),
    |b| b.len() > 4 && seq(b, 0, b"{\\rtf"),
    |b| b.len() > 3 && seq(b, 0, b"NES\x1a"),
    |b| b.len() > 3 && seq(b, 0, b"Cr24"),
    |b| b.len() > 3 && (seq(b, 0, b"MSCF") || seq(b, 0, b"ISc(")),
    |b| {
        b.len() > 35
            && seq(b, 34, b"LP")
            && (seq(b, 8, b"\x02\x00\x01")
                || seq(b, 8, b"\x01\x00\x00")
                || seq(b, 8, b"\x02\x00\x02"))
    },
    |b| b.len() > 1 && seq(b, 0, b"%!"),
    |b| b.len() > 5 && seq(b, 0, b"\xfd7zXZ\x00"),
    |b| b.len() > 3 && seq(b, 0, b"SQLi"),
    |b| b.len() > 20 && seq(b, 0, b"!<arch>\ndebian-binary"),
    |b| b.len() > 6 && seq(b, 0, b"!<arch>"),
    |b| b.len() > 1 && (seq(b, 0, b"\x1f\xa0") || seq(b, 0, b"\x1f\x9d")),
    |b| b.len() > 7 && seq(b, 0, b"\x89LZO\x00\x0d\x0a\x1a"),
    |b| b.len() > 3 && seq(b, 0, b"LZIP"),
    |b| b.len() > 52 && seq(b, 0, b"\x7fELF"),
    |b| b.len() > 3 && seq(b, 0, b"\x04\x22\x4d\x18"),
    |b| seq(b, 0, b"\xce\xb2\xcf\x81"),
    |b| seq(b, 0, b"\xed\xab\xee\xdb"),
    zstd,
    // APPLICATION
    |b| seq(b, 0, b"\x00asm\x01\x00\x00\x00"),
];

fn woff_flavor(b: &[u8]) -> bool {
    seq(b, 4, b"\x00\x01\x00\x00") || seq(b, 4, b"OTTO") || seq(b, 4, b"true")
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn lenient_b64_like_binascii() {
        assert_eq!(safe_b64decode(b"aGVsbG8").unwrap(), b"hello");
        assert_eq!(safe_b64decode(b"aGVs bG8=\n").unwrap(), b"hello");
        assert_eq!(safe_b64decode(b"").unwrap(), b"");
        assert_eq!(safe_b64decode(b"!!").unwrap(), b"");
        let e = safe_b64decode(b"abcde").unwrap_err();
        assert_eq!(e.exc, ExcType::BinasciiError);
        assert!(
            e.to_string()
                .contains("number of data characters (5) cannot be 1 more")
        );
        // Data after complete padding is ignored.
        assert_eq!(safe_b64decode(b"aGk=aGk=").unwrap(), b"hi");
    }

    #[test]
    fn data_url_and_md5() {
        let c = FileContent::Text("data:text/plain;base64,aGVsbG8=".into());
        assert_eq!(decode_file_content(&c).unwrap(), b"hello");
        assert_eq!(
            content_hash(&FileContent::Bytes(b"hello".to_vec())),
            "5d41402abc4b2a76b9719d911017c592"
        );
        assert_eq!(FileContent::Text("é".into()).py_len(), 1);
    }

    #[test]
    fn text_and_binary_from_disk() {
        assert_eq!(
            from_disk(b"\xef\xbb\xbfhai".to_vec()),
            FileContent::Text("hai".into())
        );
        assert_eq!(
            from_disk(b"caf\xe9".to_vec()),
            FileContent::Text("caf\u{e9}".into())
        );
        // 0x81 is undefined in both cp1250 and cp1252.
        assert_eq!(
            from_disk(b"x\x81".to_vec()),
            FileContent::Bytes(b"x\x81".to_vec())
        );
        let png = b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR".to_vec();
        assert_eq!(from_disk(png.clone()), FileContent::Bytes(png));
        assert!(filetype_known(b"%PDF-1.4 x"));
        assert!(!filetype_known(b"halo dunia"));
    }
}
