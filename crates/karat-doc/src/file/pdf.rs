//! `utils/pdf.py:pdf_contains_js` (486-541) tanpa pypdf (U5 b, DEV-36): pemindai token PDF minimal. Kunci `/JS`
//! di objek mana pun di luar string dan stream dianggap JavaScript; token nama didekode `#xx` dulu seperti
//! `pypdf.generic.NameObject.unnumber` (`/J#53`, `/#4AS` = `/JS`, review G2 C-3).
//!
//! Object stream (`/Type /ObjStm`, PDF 1.5+; K-G3-1, review G3 B-4): pypdf me-resolve objek di dalamnya lewat
//! `_reader.py:_get_object_from_stream` → `StreamObject.get_data` → `filters.py:decode_stream_data`, jadi isinya
//! didekode menurut `/Filter` lalu dipindai dengan pemindai yang sama. Filter yang didekode seperti pypdf 6.21.4
//! (container oracle): tanpa filter, `FlateDecode`/`Fl` (termasuk `/DecodeParms` predictor TIFF 2 dan PNG 10-15),
//! `ASCIIHexDecode`/`AHx`, `ASCII85Decode`/`A85`, `RunLengthDecode`/`RL`, `LZWDecode`/`LZW`, `/Crypt` tanpa
//! `/Name`/`/Type` (identitas), `DCTDecode`/`DCT` dan `JPXDecode` (identitas di pypdf), dalam rantai sampai 16
//! filter. Batas keluaran dan kerja mengikuti `pypdf/_configuration.py:Configuration` (lihat konstanta) dan
//! dilaporkan sebagai `pypdf.errors.LimitReachedError` (anti bom dekompresi, perilaku pypdf). Filter lain
//! (`CCITTFaxDecode`, `JBIG2Decode`, `BrotliDecode`, nama tak dikenal), data yang gagal didekode, dan kamus object
//! stream yang tidak bisa dibaca dianggap memuat JavaScript (fail-closed, DEV-36): setiap token nama `/ObjStm` di
//! luar string dan stream harus cocok dengan satu object stream yang berhasil didekode dan dipindai.
//!
//! Beda lain dari pypdf (DEV-36): pemindai tidak mengikuti xref, jadi objek (dan object stream) yang tidak terjangkau
//! dari `/Root` atau halaman ikut dipindai; pengecualian `/Parent` tidak berlaku; PDF terenkripsi tidak dikenali;
//! xref stream (`/Type /XRef`) tidak didekode. Karena pypdf membaca objek di offset xref, struktur yang bisa
//! menyembunyikan objek dari pemindaian linear (string tak tertutup, `stream` di luar objek, kepala objek `n g obj` di
//! dalam data stream/komentar/string, `/Type` stream tak langsung, kata kunci objek/stream di isi object stream)
//! dijawab fail-closed (review G4 B-1; rincian di [`scan`]). Pemindaian linear terhadap ukuran berkas (review G4 B-2).
//! Pemindai per objek dari xref tetap rencana M7 (`docs/m4/interfaces.md` bagian 14).

use karat_core::{ExcType, FrappeError, FrappeResult};

/// `Configuration.zlib_maximum_output_length` (`pypdf/_configuration.py`, pypdf 6.21.4 di container oracle; juga
/// `filters.py:ZLIB_MAX_OUTPUT_LENGTH`): keluaran `FlateDecode` per stream.
const ZLIB_MAXIMUM_OUTPUT_LENGTH: usize = 75_000_000;
/// `Configuration.lzw_maximum_output_length` (`_codecs/_codecs.py:LzwCodec.max_output_length`).
const LZW_MAXIMUM_OUTPUT_LENGTH: usize = 75_000_000;
/// `Configuration.run_length_maximum_output_length` (`filters.py:RunLengthDecode.decode`).
const RUN_LENGTH_MAXIMUM_OUTPUT_LENGTH: usize = 75_000_000;
/// `Configuration.stream_filters_maximum_length` (`filters.py:decode_stream_data`).
const STREAM_FILTERS_MAXIMUM_LENGTH: usize = 16;
/// `Configuration.stream_decoding_work_maximum_length` (`filters.py:decode_stream_data._check_decoding_work`):
/// jumlah panjang masukan dan keluaran setiap filter dalam satu stream.
const STREAM_DECODING_WORK_MAXIMUM_LENGTH: usize = 300_000_000;
/// `Configuration.flate_maximum_columns` (`FlateDecode._get_parameters`).
const FLATE_MAXIMUM_COLUMNS: i64 = 250_000;
/// `Configuration.flate_maximum_row_length` (`FlateDecode.decode`).
const FLATE_MAXIMUM_ROW_LENGTH: i64 = 4_000_000;
/// `filters.py:decompress` `max_tail_cut_off_bytes`: zlib gagal → potong ekor 1..8 byte lalu coba lagi.
const ZLIB_MAX_TAIL_CUT_OFF: usize = 8;

/// `pypdf/_utils.py:WHITESPACES_AS_BYTES`.
const PDF_WS: &[u8] = b"\x00\t\n\x0c\r ";

/// Kegagalan dekode object stream.
#[derive(Debug, PartialEq, Eq)]
enum Fail {
    /// `pypdf.errors.LimitReachedError` (pesan pypdf).
    Limit(String),
    /// Filter/kamus yang tidak didukung atau data rusak: fail-closed (dianggap memuat JavaScript, DEV-36).
    Unsupported,
}

/// True bila ada kunci `/JS` (token nama persis sesudah dekode `#xx`, bukan awalan `/JSON`), termasuk di dalam
/// object stream. `LimitReachedError` bila dekode object stream melewati batas pypdf. CPU-berat untuk berkas besar:
/// pemanggil async menjalankannya di thread blocking.
pub fn pdf_contains_js(bytes: &[u8]) -> FrappeResult<bool> {
    match scan(bytes, true) {
        Ok(found) => Ok(found),
        Err(Fail::Unsupported) => Ok(true),
        Err(Fail::Limit(m)) => Err(FrappeError::new(ExcType::LimitReachedError, m)),
    }
}

/// Pemindai token. `top`: tingkat berkas (melacak objek `obj` .. `endobj`, mendekode object stream); `false` untuk isi
/// object stream yang sudah didekode (tanpa object stream bersarang, jadi kedalaman pemanggilan paling banyak 2).
///
/// Pemindai ini linear, tidak mengikuti xref seperti pypdf (`_reader.py:PdfReader.get_object` membaca objek di offset
/// xref). Supaya tidak ada objek yang terlihat oleh pypdf tetapi tersembunyi dari pemindai (negatif palsu, review G4
/// B-1), struktur yang bisa menyembunyikan teks dari pemindaian linear dijawab fail-closed (`Fail::Unsupported`,
/// DEV-36):
/// - string literal `(` yang tidak tertutup sampai akhir data (kedua tingkat);
/// - kata kunci `stream` di luar objek, stream kedua dalam satu objek, atau kamus stream yang tidak terbaca utuh
///   (ada token selain whitespace/komentar antara `>>` dan `stream`);
/// - `stream` tanpa `endstream`;
/// - data stream biasa (bukan object stream), komentar, atau string literal yang memuat kepala objek `n g obj`: pypdf
///   bisa membaca objek di offset xref yang menunjuk ke dalamnya; di isi object stream (objek tanpa kepala, ditemukan
///   lewat offset) token `/JS` di dalam komentar/string dianggap JavaScript;
/// - `/Type` kamus stream berupa referensi tak langsung atau bukan nama (pypdf me-resolve `obj_stm["/Type"]`, jadi
///   bisa saja object stream);
/// - di isi object stream: kata kunci `obj`, `endobj`, `stream`, `endstream`, atau nama `/ObjStm` (object stream tidak
///   boleh memuat stream, dan isi bersarang tidak didekode).
///
/// Biaya linear terhadap ukuran berkas (review G4 B-2): kamus objek di-parse paling banyak sekali, yaitu oleh `stream`
/// pertama sesudah `obj` (sebelumnya setiap `stream` mem-parse ulang region dari `obj` terakhir, kuadratik untuk kamus
/// yang tidak tertutup).
fn scan(b: &[u8], top: bool) -> Result<bool, Fail> {
    let n = b.len();
    let mut i = 0usize;
    // Di dalam objek tingkat berkas (`obj` .. `endobj`), dan awal kamusnya selama belum dipakai `stream`.
    let mut in_obj = false;
    let mut dict_start: Option<usize> = None;
    let mut objstm_names = 0usize;
    let mut objstm_scanned = 0usize;
    while i < n {
        match b[i] {
            b'%' => {
                let start = i;
                while i < n && b[i] != b'\n' && b[i] != b'\r' {
                    i += 1;
                }
                if hidden_region(&b[start..i], top) {
                    return if top {
                        Err(Fail::Unsupported)
                    } else {
                        Ok(true)
                    };
                }
            }
            b'(' => {
                // Tanpa `i += 1` sesudahnya: karakter tepat sesudah `)` (mis. `/` dari `(x)/JS`) ikut dipindai.
                let e = skip_string(b, i).ok_or(Fail::Unsupported)?;
                if hidden_region(&b[i..e], top) {
                    return if top {
                        Err(Fail::Unsupported)
                    } else {
                        Ok(true)
                    };
                }
                i = e;
                continue;
            }
            b'/' => {
                let start = i + 1;
                let mut j = start;
                while j < n && !is_delim(b[j]) {
                    j += 1;
                }
                let name = unnumber(&b[start..j]);
                if name == b"JS" {
                    return Ok(true);
                }
                if name == b"ObjStm" {
                    if !top {
                        return Err(Fail::Unsupported);
                    }
                    objstm_names += 1;
                }
                i = j;
                continue;
            }
            b'o' if is_keyword(b, i, b"obj") => {
                if !top {
                    return Err(Fail::Unsupported);
                }
                in_obj = true;
                dict_start = Some(i + 3);
                i += 3;
                continue;
            }
            b'e' if is_keyword(b, i, b"endobj") => {
                if !top {
                    return Err(Fail::Unsupported);
                }
                in_obj = false;
                dict_start = None;
                i += 6;
                continue;
            }
            b'e' if !top && is_keyword(b, i, b"endstream") => return Err(Fail::Unsupported),
            b's' if b[i..].starts_with(b"stream") && (i == 0 || is_delim(b[i - 1])) => {
                if !top || !in_obj {
                    return Err(Fail::Unsupported);
                }
                let ds = dict_start.take().ok_or(Fail::Unsupported)?;
                let dict = StreamDict::parse_whole(&b[ds..i]).ok_or(Fail::Unsupported)?;
                let data_start = after_eol(b, i + 6);
                let data_end = stream_end(b, data_start, Some(&dict)).ok_or(Fail::Unsupported)?;
                let data = &b[data_start..data_end];
                if dict.is_objstm()? {
                    let decoded = decode_stream(&dict, data)?;
                    objstm_scanned += 1;
                    if scan(&decoded, false)? {
                        return Ok(true);
                    }
                } else if has_object_header(data) {
                    return Err(Fail::Unsupported);
                }
                // Lompati isi stream sampai sesudah `endstream`.
                let e = find(b, data_end, b"endstream").ok_or(Fail::Unsupported)?;
                i = e + 9;
                continue;
            }
            _ => {}
        }
        i += 1;
    }
    Ok(objstm_names > objstm_scanned)
}

/// Komentar atau string literal yang dilompati pemindai tetapi bisa dibaca pypdf sebagai objek, karena pypdf membaca
/// objek di offset (xref di tingkat berkas, `/First` + offset di header object stream) tanpa peduli bahwa offset itu
/// jatuh di dalam komentar/string (review G4 B-1, kelas overlap c4). Tingkat berkas: objek butuh kepala `n g obj`, jadi
/// region yang memuat kepala objek fail-closed (string berisi teks `/JS` tanpa kepala objek tetap bukan kunci, seperti
/// pypdf). Isi object stream: objek tidak berkepala, jadi token nama `/JS` di dalam komentar/string dianggap JavaScript.
fn hidden_region(region: &[u8], top: bool) -> bool {
    if top {
        return has_object_header(region);
    }
    let mut from = 0usize;
    while let Some(p) = region[from..].iter().position(|&c| c == b'/') {
        let start = from + p + 1;
        let mut j = start;
        while j < region.len() && !is_delim(region[j]) {
            j += 1;
        }
        if unnumber(&region[start..j]) == b"JS" {
            return true;
        }
        from = j.max(start);
    }
    false
}

/// Kepala objek `n g obj` (`_reader.py:PdfReader.read_object_header`: bilangan, whitespace, bilangan, lalu `obj`) di
/// mana pun di `data`. Superset yang longgar: tanpa syarat pembatas sebelum bilangan atau sesudah `obj`, karena pypdf
/// membaca dari offset xref persis. Linear: setiap kemunculan `obj` hanya memeriksa run whitespace/digit tepat
/// sebelumnya.
fn has_object_header(data: &[u8]) -> bool {
    let mut from = 0usize;
    while let Some(p) = find(data, from, b"obj") {
        from = p + 3;
        let mut k = p;
        while k > 0 && PDF_WS.contains(&data[k - 1]) {
            k -= 1;
        }
        let gen_end = k;
        while k > 0 && data[k - 1].is_ascii_digit() {
            k -= 1;
        }
        if k == gen_end {
            continue;
        }
        let ws_end = k;
        while k > 0 && PDF_WS.contains(&data[k - 1]) {
            k -= 1;
        }
        if k == ws_end {
            continue;
        }
        if k > 0 && data[k - 1].is_ascii_digit() {
            return true;
        }
    }
    false
}

/// Kata kunci `kw` di `i` dengan pembatas di kedua sisinya.
fn is_keyword(b: &[u8], i: usize, kw: &[u8]) -> bool {
    b[i..].starts_with(kw)
        && (i == 0 || is_delim(b[i - 1]))
        && b.get(i + kw.len()).is_none_or(|c| is_delim(*c))
}

/// Indeks awal data stream: sesudah `stream` lalu `\r\n`, `\n`, atau `\r`.
fn after_eol(b: &[u8], i: usize) -> usize {
    if b[i.min(b.len())..].starts_with(b"\r\n") {
        i + 2
    } else if matches!(b.get(i), Some(b'\n' | b'\r')) {
        i + 1
    } else {
        i.min(b.len())
    }
}

/// Akhir data stream: `/Length` langsung bila sesudahnya (lewat spasi) ada `endstream`, selain itu posisi
/// `endstream` dikurangi satu EOL (`\r\n`, `\n`, `\r`). None bila `endstream` tidak ada.
fn stream_end(b: &[u8], data_start: usize, dict: Option<&StreamDict<'_>>) -> Option<usize> {
    if let Some(len) = dict.and_then(StreamDict::length) {
        let end = data_start.checked_add(len)?;
        if end <= b.len() {
            let mut k = end;
            while k < b.len() && PDF_WS.contains(&b[k]) {
                k += 1;
            }
            if b[k..].starts_with(b"endstream") {
                return Some(end);
            }
        }
    }
    let e = find(b, data_start, b"endstream")?;
    let mut end = e;
    if end > data_start && b[end - 1] == b'\n' {
        end -= 1;
    }
    if end > data_start && b[end - 1] == b'\r' {
        end -= 1;
    }
    Some(end)
}

/// Kunci tingkat atas kamus stream yang dipakai (`/Type`, `/Filter`, `/DecodeParms`, `/Length`; nilai mentah).
#[derive(Debug, Default)]
struct StreamDict<'a> {
    ty: Option<&'a [u8]>,
    filter: Option<&'a [u8]>,
    parms: Option<&'a [u8]>,
    length: Option<&'a [u8]>,
    /// Kunci yang dipakai muncul lebih dari sekali: fail-closed.
    duplicate: bool,
}

impl<'a> StreamDict<'a> {
    /// Kamus `<< ... >>` yang mengisi seluruh `region` (teks antara `obj` dan `stream`; sesudah `>>` hanya
    /// whitespace dan komentar). None bila bukan kamus yang terbaca utuh (review G4 B-1: token di antara `>>` dan
    /// `stream` bisa menyembunyikan teks dari pemindai linear).
    fn parse_whole(region: &'a [u8]) -> Option<Self> {
        let (d, end) = Self::parse(region)?;
        (skip_ws(region, end) == region.len()).then_some(d)
    }

    /// Kamus `<< ... >>` di awal `region` beserta indeks sesudah `>>`. None bila bukan kamus yang terbaca.
    fn parse(region: &'a [u8]) -> Option<(Self, usize)> {
        let mut i = skip_ws(region, 0);
        if !region[i..].starts_with(b"<<") {
            return None;
        }
        i += 2;
        let mut d = StreamDict::default();
        loop {
            i = skip_ws(region, i);
            if i >= region.len() {
                return None;
            }
            if region[i..].starts_with(b">>") {
                return Some((d, i + 2));
            }
            if region[i] != b'/' {
                return None;
            }
            let ks = i + 1;
            let mut ke = ks;
            while ke < region.len() && !is_delim(region[ke]) {
                ke += 1;
            }
            let key = unnumber(&region[ks..ke]);
            let vs = skip_ws(region, ke);
            let ve = skip_value(region, vs)?;
            let slot = match key.as_slice() {
                b"Type" => Some(&mut d.ty),
                b"Filter" => Some(&mut d.filter),
                b"DecodeParms" => Some(&mut d.parms),
                b"Length" => Some(&mut d.length),
                _ => None,
            };
            if let Some(slot) = slot {
                if slot.is_some() {
                    d.duplicate = true;
                }
                *slot = Some(&region[vs..ve]);
            }
            i = ve;
        }
    }

    /// `/Type /ObjStm` (nama sesudah `unnumber`). `/Type` yang bukan satu token nama (referensi tak langsung `n g R`,
    /// larik, dll.) fail-closed: pypdf me-resolve `obj_stm["/Type"]` (`_reader.py:_get_object_from_stream`), jadi stream
    /// itu bisa saja object stream (review G4 B-1, kasus c5).
    fn is_objstm(&self) -> Result<bool, Fail> {
        match self.ty {
            None => Ok(false),
            Some(v) => name_of(v).map(|n| n == b"ObjStm").ok_or(Fail::Unsupported),
        }
    }

    /// `/Length` bilangan bulat langsung (bukan referensi tak langsung).
    fn length(&self) -> Option<usize> {
        let v = self.length?;
        let v = trim_ws(v);
        if !v.is_empty() && v.iter().all(u8::is_ascii_digit) {
            std::str::from_utf8(v).ok()?.parse().ok()
        } else {
            None
        }
    }
}

/// Parameter `/DecodeParms` satu filter.
#[derive(Debug, Default, Clone)]
struct Parms {
    /// Entri kamus (kunci sesudah `unnumber`, nilai mentah); kosong untuk `null`/bukan kamus.
    entries: Vec<(Vec<u8>, Vec<u8>)>,
}

impl Parms {
    fn get(&self, key: &[u8]) -> Option<&[u8]> {
        self.entries
            .iter()
            .rev()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_slice())
    }

    /// `parameters.get(key, NumberObject(default)).get_object()` yang wajib bilangan bulat ≥ 1
    /// (`FlateDecode._get_parameters`); selain itu `PdfReadError` (fail-closed).
    fn positive(&self, key: &[u8], default: i64) -> Result<i64, Fail> {
        match self.get(key) {
            None => Ok(default),
            Some(v) => match int_of(v) {
                Some(x) if x >= 1 => Ok(x),
                _ => Err(Fail::Unsupported),
            },
        }
    }

    /// Kamus `<< ... >>` mentah; None bila bukan kamus.
    fn from_dict(v: &[u8]) -> Option<Parms> {
        let v = trim_ws(v);
        if !v.starts_with(b"<<") {
            return None;
        }
        let mut i = 2;
        let mut out = Parms::default();
        loop {
            i = skip_ws(v, i);
            if i >= v.len() {
                return None;
            }
            if v[i..].starts_with(b">>") {
                return Some(out);
            }
            if v[i] != b'/' {
                return None;
            }
            let ks = i + 1;
            let mut ke = ks;
            while ke < v.len() && !is_delim(v[ke]) {
                ke += 1;
            }
            let vs = skip_ws(v, ke);
            let ve = skip_value(v, vs)?;
            out.entries.push((unnumber(&v[ks..ke]), v[vs..ve].to_vec()));
            i = ve;
        }
    }
}

/// Bilangan bulat PDF (`NumberObject`; real seperti `12.0` bukan bilangan bulat).
fn int_of(v: &[u8]) -> Option<i64> {
    let v = trim_ws(v);
    let digits = v
        .strip_prefix(b"+")
        .or_else(|| v.strip_prefix(b"-"))
        .unwrap_or(v);
    if digits.is_empty() || !digits.iter().all(u8::is_ascii_digit) {
        return None;
    }
    std::str::from_utf8(v).ok()?.parse().ok()
}

/// Nama (`/X`, sesudah `unnumber`) bila nilainya satu token nama.
fn name_of(v: &[u8]) -> Option<Vec<u8>> {
    let v = trim_ws(v);
    let rest = v.strip_prefix(b"/")?;
    if rest.iter().any(|c| is_delim(*c)) {
        return None;
    }
    Some(unnumber(rest))
}

/// Daftar filter dan parameternya seperti `decode_stream_data`: `/Filter` nama atau larik nama;
/// `/DecodeParms` kamus, `null`, atau larik (kamus/`null`); bila tidak ada, satu parameter kosong per filter.
/// `zip(filters, decode_parms)` Python memotong ke yang lebih pendek. Referensi tak langsung: fail-closed.
fn filters_of(d: &StreamDict<'_>) -> Result<Vec<(Vec<u8>, Parms)>, Fail> {
    if d.duplicate {
        return Err(Fail::Unsupported);
    }
    let names: Vec<Vec<u8>> = match d.filter.map(trim_ws) {
        None => Vec::new(),
        Some(v) if v.starts_with(b"[") => array_items(v)?
            .into_iter()
            .map(|it| name_of(it).ok_or(Fail::Unsupported))
            .collect::<Result<_, _>>()?,
        Some(v) => vec![name_of(v).ok_or(Fail::Unsupported)?],
    };
    if names.len() > STREAM_FILTERS_MAXIMUM_LENGTH {
        return Err(Fail::Limit(format!(
            "Maximum filter count {STREAM_FILTERS_MAXIMUM_LENGTH} exceeded: {}",
            names.len()
        )));
    }
    let parms: Vec<Parms> = match d.parms.map(trim_ws) {
        None => vec![Parms::default(); names.len()],
        Some(v) if v.starts_with(b"[") => array_items(v)?
            .into_iter()
            .map(parm_of)
            .collect::<Result<_, _>>()?,
        Some(v) => vec![parm_of(v)?],
    };
    Ok(names.into_iter().zip(parms).collect())
}

/// Satu elemen `/DecodeParms`: kamus, `null` (kamus kosong), atau nilai lain yang diabaikan pypdf (peringatan
/// `Ignoring invalid DecodeParms`); referensi tak langsung fail-closed.
fn parm_of(v: &[u8]) -> Result<Parms, Fail> {
    let v = trim_ws(v);
    if v.starts_with(b"<<") {
        return Parms::from_dict(v).ok_or(Fail::Unsupported);
    }
    if v.ends_with(b"R") {
        return Err(Fail::Unsupported);
    }
    Ok(Parms::default())
}

/// Elemen larik `[ ... ]` (nilai mentah).
fn array_items(v: &[u8]) -> Result<Vec<&[u8]>, Fail> {
    let mut out = Vec::new();
    let mut i = 1;
    loop {
        i = skip_ws(v, i);
        if i >= v.len() {
            return Err(Fail::Unsupported);
        }
        if v[i] == b']' {
            return Ok(out);
        }
        let e = skip_value(v, i).ok_or(Fail::Unsupported)?;
        if e == i {
            return Err(Fail::Unsupported);
        }
        out.push(&v[i..e]);
        i = e;
    }
}

/// `decode_stream_data(stream)` untuk object stream.
fn decode_stream(d: &StreamDict<'_>, raw: &[u8]) -> Result<Vec<u8>, Fail> {
    let filters = filters_of(d)?;
    let mut data = raw.to_vec();
    if data.is_empty() {
        return Ok(data);
    }
    let mut work = 0usize;
    let mut check_work = |amount: usize| -> Result<(), Fail> {
        work = work.saturating_add(amount);
        if work > STREAM_DECODING_WORK_MAXIMUM_LENGTH {
            return Err(Fail::Limit(format!(
                "Stream decoding exceeded the maximum accumulated decoding work of \
                 {STREAM_DECODING_WORK_MAXIMUM_LENGTH} bytes."
            )));
        }
        Ok(())
    };
    for (name, parms) in filters {
        check_work(data.len())?;
        data = match name.as_slice() {
            b"ASCIIHexDecode" | b"AHx" => ascii_hex_decode(&data)?,
            b"ASCII85Decode" | b"A85" => ascii85_decode(&data)?,
            b"LZWDecode" | b"LZW" => lzw_decode(&data)?,
            b"FlateDecode" | b"Fl" => flate_decode(&data, &parms)?,
            b"RunLengthDecode" | b"RL" => run_length_decode(&data)?,
            // `DCTDecode.decode`/`JPXDecode.decode` mengembalikan data apa adanya.
            b"DCTDecode" | b"DCT" | b"JPXDecode" => data,
            b"Crypt" => {
                if parms.get(b"Name").is_some() || parms.get(b"Type").is_some() {
                    return Err(Fail::Unsupported);
                }
                data
            }
            _ => return Err(Fail::Unsupported),
        };
        check_work(data.len())?;
    }
    Ok(data)
}

/// `ASCIIHexDecode.decode`: berhenti di `>` pertama, buang whitespace (`bytes.split()`), ganjil diberi `0`, lalu
/// `binascii.unhexlify` (karakter lain `PdfStreamError`: fail-closed).
fn ascii_hex_decode(data: &[u8]) -> Result<Vec<u8>, Fail> {
    let hex = match data.iter().position(|&c| c == b'>') {
        Some(e) => &data[..e],
        None => data,
    };
    let mut digits: Vec<u8> = hex
        .iter()
        .copied()
        .filter(|c| !matches!(c, b' ' | b'\t' | b'\n' | b'\r' | b'\x0b' | b'\x0c'))
        .collect();
    if digits.len() % 2 == 1 {
        digits.push(b'0');
    }
    digits
        .chunks(2)
        .map(|p| {
            let hi = char::from(p[0]).to_digit(16).ok_or(Fail::Unsupported)?;
            let lo = char::from(p[1]).to_digit(16).ok_or(Fail::Unsupported)?;
            u8::try_from(hi * 16 + lo).map_err(|_| Fail::Unsupported)
        })
        .collect()
}

/// `ASCII85Decode.decode`: strip whitespace pypdf, rapikan `>` akhir, lalu `base64.a85decode(adobe=True)`; bila
/// penanda akhir `~>` tidak ada, ulang dengan `adobe=False`. `ValueError` lain: fail-closed.
fn ascii85_decode(data: &[u8]) -> Result<Vec<u8>, Fail> {
    let mut d = strip_set(data, PDF_WS).to_vec();
    if d.len() > 2 && d.ends_with(b">") {
        let head = rstrip_set(&d[..d.len() - 1], PDF_WS).to_vec();
        d = head;
        d.push(b'>');
    }
    match a85decode(&d, true) {
        Ok(v) => Ok(v),
        Err(A85::MissingEnd) => a85decode(&d, false).map_err(|_| Fail::Unsupported),
        Err(A85::Invalid) => Err(Fail::Unsupported),
    }
}

enum A85 {
    MissingEnd,
    Invalid,
}

/// `base64.a85decode(b, adobe=..., ignorechars=WHITESPACES_AS_BYTES)` (Python 3.14).
fn a85decode(b: &[u8], adobe: bool) -> Result<Vec<u8>, A85> {
    let body: &[u8] = if adobe {
        if !b.ends_with(b"~>") {
            return Err(A85::MissingEnd);
        }
        // Irisan Python `b[2:-2]` / `b[:-2]` (`<~>` menjadi kosong).
        let end = b.len() - 2;
        if b.starts_with(b"<~") {
            &b[2.min(end)..end]
        } else {
            &b[..end]
        }
    } else {
        b
    };
    let mut out = Vec::with_capacity(body.len() / 5 * 4 + 4);
    let mut curr: Vec<u8> = Vec::with_capacity(5);
    for &x in body.iter().chain(b"uuuu".iter()) {
        if (b'!'..=b'u').contains(&x) {
            curr.push(x);
            if curr.len() == 5 {
                let mut acc: u64 = 0;
                for &c in &curr {
                    acc = 85 * acc + u64::from(c - 33);
                }
                let v = u32::try_from(acc).map_err(|_| A85::Invalid)?;
                out.extend_from_slice(&v.to_be_bytes());
                curr.clear();
            }
        } else if x == b'z' {
            if !curr.is_empty() {
                return Err(A85::Invalid);
            }
            out.extend_from_slice(&[0, 0, 0, 0]);
        } else if PDF_WS.contains(&x) {
            continue;
        } else {
            return Err(A85::Invalid);
        }
    }
    let padding = 4 - curr.len();
    if padding > 0 {
        out.truncate(out.len().saturating_sub(padding));
    }
    Ok(out)
}

/// `RunLengthDecode.decode` dengan batas keluaran pypdf.
fn run_length_decode(data: &[u8]) -> Result<Vec<u8>, Fail> {
    let mut out = Vec::new();
    let mut index = 0usize;
    let mut total = 0usize;
    // Data habis tanpa EOD: pypdf memberi peringatan dan berhenti.
    while let Some(&length) = data.get(index) {
        index += 1;
        if length == 128 {
            break;
        }
        let run = if length < 128 {
            let l = usize::from(length) + 1;
            let end = (index + l).min(data.len());
            out.extend_from_slice(&data[index..end]);
            index += l;
            l
        } else {
            let Some(&byte) = data.get(index) else {
                break;
            };
            let l = 257 - usize::from(length);
            out.extend(std::iter::repeat_n(byte, l));
            index += 1;
            l
        };
        total += run;
        if total > RUN_LENGTH_MAXIMUM_OUTPUT_LENGTH {
            return Err(Fail::Limit("Limit reached while decompressing.".into()));
        }
    }
    Ok(out)
}

/// `_codecs/_codecs.py:LzwCodec.decode` (port PDFsharp; `/DecodeParms` diabaikan pypdf).
fn lzw_decode(data: &[u8]) -> Result<Vec<u8>, Fail> {
    const CLEAR: usize = 256;
    const EOD: usize = 257;
    const MAX_CODE: usize = 4095;
    const AND_TABLE: [u64; 4] = [511, 1023, 2047, 4095];
    struct Bits<'a> {
        data: &'a [u8],
        ptr: usize,
        next_data: u64,
        next_bits: u32,
    }
    impl Bits<'_> {
        /// `_next_code_decode`: kehabisan data = EOD.
        fn next(&mut self, bits: u32) -> usize {
            while self.next_bits < bits {
                let Some(&byte) = self.data.get(self.ptr) else {
                    return EOD;
                };
                self.next_data = (self.next_data << 8) | u64::from(byte);
                self.ptr += 1;
                self.next_bits += 8;
            }
            let idx = usize::try_from(bits - 9).unwrap_or(0).min(3);
            let code = (self.next_data >> (self.next_bits - bits)) & AND_TABLE[idx];
            self.next_bits -= bits;
            self.next_data &= 0xFFFFF;
            usize::try_from(code).unwrap_or(EOD)
        }
    }
    let init = || -> Vec<Vec<u8>> {
        let mut t: Vec<Vec<u8>> = (0..=255u8).map(|i| vec![i]).collect();
        t.resize(MAX_CODE + 1, Vec::new());
        t
    };
    let mut table = init();
    let mut table_index = EOD + 1;
    let mut bits_to_get = 9u32;
    let mut bits = Bits {
        data,
        ptr: 0,
        next_data: 0,
        next_bits: 0,
    };
    let mut out: Vec<u8> = Vec::new();
    let mut old_code = CLEAR;
    // `_add_entry_decode`.
    let add =
        |table: &mut Vec<Vec<u8>>, index: &mut usize, bits: &mut u32, mut s: Vec<u8>, c: u8| {
            if *index > MAX_CODE {
                return;
            }
            s.push(c);
            table[*index] = s;
            *index += 1;
            match *index {
                511 => *bits = 10,
                1023 => *bits = 11,
                2047 => *bits = 12,
                _ => {}
            }
        };
    loop {
        let mut code = bits.next(bits_to_get);
        if code == EOD {
            break;
        }
        if code == CLEAR {
            table = init();
            table_index = EOD + 1;
            bits_to_get = 9;
            code = bits.next(bits_to_get);
            if code == EOD {
                break;
            }
            out.extend_from_slice(&table[code]);
        } else if code < table_index {
            let first = *table[code].first().ok_or(Fail::Unsupported)?;
            out.extend_from_slice(&table[code]);
            if old_code != CLEAR {
                let base = table[old_code].clone();
                add(&mut table, &mut table_index, &mut bits_to_get, base, first);
            }
        } else {
            // Kode di luar tabel: `base + base[:1]`.
            let base = table[old_code].clone();
            let Some(&first) = base.first() else {
                // `PdfStreamError("LZW code ... out of range with empty base ...")`.
                return Err(Fail::Unsupported);
            };
            out.extend_from_slice(&base);
            out.push(first);
            add(&mut table, &mut table_index, &mut bits_to_get, base, first);
        }
        old_code = code;
        // `output_length += len(decoded)`: sama dengan panjang keluaran sejauh ini.
        if out.len() > LZW_MAXIMUM_OUTPUT_LENGTH {
            return Err(Fail::Limit(format!(
                "Limit reached while decompressing: {} > {LZW_MAXIMUM_OUTPUT_LENGTH}",
                out.len()
            )));
        }
    }
    Ok(out)
}

/// `FlateDecode.decode`: `decompress(data)` lalu predictor `/DecodeParms`.
fn flate_decode(data: &[u8], parms: &Parms) -> Result<Vec<u8>, Fail> {
    let mut out = decompress(data)?;
    let predictor = match parms.get(b"Predictor") {
        None => 1,
        Some(v) => int_of(v).ok_or(Fail::Unsupported)?,
    };
    if predictor == 1 {
        return Ok(out);
    }
    // `_get_parameters`: urutan dan pesan pypdf.
    let columns = parms.positive(b"Columns", 1)?;
    if columns > FLATE_MAXIMUM_COLUMNS {
        return Err(Fail::Limit(format!(
            "Number of columns {columns} exceeds defined limit of {FLATE_MAXIMUM_COLUMNS}."
        )));
    }
    let colors = parms.positive(b"Colors", 1)?;
    if colors > 16 {
        return Err(Fail::Limit(format!(
            "Color value {colors} exceeds limit of 16. Please open an issue if this limits valid use cases."
        )));
    }
    let bpc = parms.positive(b"BitsPerComponent", 8)?;
    if bpc > 16 {
        return Err(Fail::Unsupported);
    }
    // `math.ceil(columns * colors * bits_per_component / 8) + 1`.
    let row_length = (columns * colors * bpc + 7) / 8 + 1;
    if row_length > FLATE_MAXIMUM_ROW_LENGTH {
        return Err(Fail::Limit(format!(
            "Row length of {row_length} exceeds defined limit of {FLATE_MAXIMUM_ROW_LENGTH}."
        )));
    }
    let row_length = usize::try_from(row_length).map_err(|_| Fail::Unsupported)?;
    let columns = usize::try_from(columns).map_err(|_| Fail::Unsupported)?;
    if predictor == 2 {
        // TIFF.
        let rl = row_length - 1;
        let bpp = rl / columns;
        for i in 0..out.len() {
            if i % rl >= bpp {
                out[i] = out[i].wrapping_add(out[i - bpp]);
            }
        }
        Ok(out)
    } else if (10..=15).contains(&predictor) {
        png_prediction(out, columns, row_length)
    } else {
        Err(Fail::Unsupported)
    }
}

/// `FlateDecode._decode_png_prediction`.
fn png_prediction(mut data: Vec<u8>, columns: usize, row_length: usize) -> Result<Vec<u8>, Fail> {
    let rem = data.len() % row_length;
    if rem != 0 {
        data.resize(data.len() + (row_length - rem), 0);
    }
    let bpp = (row_length - 1) / columns;
    let mut out = Vec::with_capacity(data.len());
    let mut prev = vec![0u8; row_length];
    for row in data.chunks(row_length) {
        let mut r = row.to_vec();
        match r[0] {
            0 => {}
            1 => {
                for i in bpp + 1..row_length {
                    r[i] = r[i].wrapping_add(r[i - bpp]);
                }
            }
            2 => {
                for i in 1..row_length {
                    r[i] = r[i].wrapping_add(prev[i]);
                }
            }
            3 => {
                for i in 1..(bpp + 1).min(row_length) {
                    r[i] = r[i].wrapping_add(prev[i] / 2);
                }
                for i in bpp + 1..row_length {
                    let floor = (u16::from(r[i - bpp]) + u16::from(prev[i])) / 2;
                    r[i] = r[i].wrapping_add(u8::try_from(floor).unwrap_or(0));
                }
            }
            4 => {
                for i in 1..(bpp + 1).min(row_length) {
                    r[i] = r[i].wrapping_add(prev[i]);
                }
                for i in bpp + 1..row_length {
                    let left = i32::from(r[i - bpp]);
                    let up = i32::from(prev[i]);
                    let up_left = i32::from(prev[i - bpp]);
                    let p = left + up - up_left;
                    let (dl, du, dul) = ((p - left).abs(), (p - up).abs(), (p - up_left).abs());
                    let paeth = if dl <= du && dl <= dul {
                        left
                    } else if du <= dul {
                        up
                    } else {
                        up_left
                    };
                    r[i] = r[i].wrapping_add(u8::try_from(paeth).unwrap_or(0));
                }
            }
            // `PdfReadError("Unsupported PNG filter ...")`.
            _ => return Err(Fail::Unsupported),
        }
        out.extend_from_slice(&r[1..]);
        prev = r;
    }
    Ok(out)
}

/// `filters.py:decompress`: `_decompress_with_limit` (`zlib.decompressobj().decompress(data, max_length=...)`, sisa
/// masukan = `LimitReachedError`); bila zlib gagal, ulang dengan ekor dipotong 1..8 byte (checksum rusak/sampah
/// akhir). Pemulihan byte demi byte pypdf berikutnya tidak ditiru: fail-closed (DEV-36).
fn decompress(data: &[u8]) -> Result<Vec<u8>, Fail> {
    match decompress_with_limit(data) {
        Err(Zlib::Error) => {}
        other => return other.map_err(Zlib::into_fail),
    }
    for cut in 1..=ZLIB_MAX_TAIL_CUT_OFF.min(data.len().saturating_sub(1)) {
        match decompress_with_limit(&data[..data.len() - cut]) {
            Err(Zlib::Error) => {}
            other => return other.map_err(Zlib::into_fail),
        }
    }
    Err(Fail::Unsupported)
}

enum Zlib {
    Error,
    Limit(usize),
}

impl Zlib {
    fn into_fail(self) -> Fail {
        match self {
            Zlib::Error => Fail::Unsupported,
            Zlib::Limit(rest) => Fail::Limit(format!(
                "Limit reached while decompressing. {rest} bytes remaining."
            )),
        }
    }
}

/// Inflate zlib (header zlib, `MAX_WBITS`) dengan batas keluaran; stream yang terpotong memberi keluaran parsial
/// tanpa galat dan sampah sesudah akhir stream diabaikan, seperti `decompressobj().decompress`.
fn decompress_with_limit(data: &[u8]) -> Result<Vec<u8>, Zlib> {
    use flate2::{Decompress, FlushDecompress, Status};
    let mut z = Decompress::new(true);
    let mut out: Vec<u8> = Vec::new();
    // Penyangga potongan tetap: keluaran tidak pernah melewati batas walau kapasitas `Vec` tumbuh lebih.
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let consumed = usize::try_from(z.total_in())
            .unwrap_or(data.len())
            .min(data.len());
        if out.len() >= ZLIB_MAXIMUM_OUTPUT_LENGTH {
            if consumed < data.len() {
                return Err(Zlib::Limit(data.len() - consumed));
            }
            return Ok(out);
        }
        let room = (ZLIB_MAXIMUM_OUTPUT_LENGTH - out.len()).min(buf.len());
        let before_out = z.total_out();
        let status = z
            .decompress(&data[consumed..], &mut buf[..room], FlushDecompress::None)
            .map_err(|_| Zlib::Error)?;
        let produced = usize::try_from(z.total_out() - before_out)
            .unwrap_or(0)
            .min(room);
        out.extend_from_slice(&buf[..produced]);
        let progressed = produced > 0 || usize::try_from(z.total_in()).unwrap_or(0) > consumed;
        match status {
            Status::StreamEnd => return Ok(out),
            Status::Ok | Status::BufError if progressed => {}
            Status::Ok | Status::BufError => return Ok(out),
        }
    }
}

/// `NameObject.unnumber`: setiap `#` diikuti dua digit heksadesimal menjadi byte itu; `#` lain dibiarkan. Hasil
/// dekode tidak didekode ulang (`#2353` = `#53`, bukan `S`).
fn unnumber(name: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(name.len());
    let mut i = 0;
    while i < name.len() {
        let hex = |k: usize| name.get(k).and_then(|c| char::from(*c).to_digit(16));
        match (name[i], hex(i + 1), hex(i + 2)) {
            (b'#', Some(hi), Some(lo)) => {
                out.push(u8::try_from(hi * 16 + lo).unwrap_or(0));
                i += 3;
            }
            (c, _, _) => {
                out.push(c);
                i += 1;
            }
        }
    }
    out
}

fn is_delim(c: u8) -> bool {
    matches!(
        c,
        b' ' | b'\t'
            | b'\r'
            | b'\n'
            | b'\x0c'
            | b'\0'
            | b'('
            | b')'
            | b'<'
            | b'>'
            | b'['
            | b']'
            | b'{'
            | b'}'
            | b'/'
            | b'%'
    )
}

/// Lewati whitespace PDF dan komentar `%...`.
fn skip_ws(b: &[u8], mut i: usize) -> usize {
    while i < b.len() {
        if PDF_WS.contains(&b[i]) {
            i += 1;
        } else if b[i] == b'%' {
            while i < b.len() && b[i] != b'\n' && b[i] != b'\r' {
                i += 1;
            }
        } else {
            break;
        }
    }
    i
}

fn trim_ws(v: &[u8]) -> &[u8] {
    strip_set(v, PDF_WS)
}

fn strip_set<'a>(v: &'a [u8], set: &[u8]) -> &'a [u8] {
    let s = v.iter().position(|c| !set.contains(c)).unwrap_or(v.len());
    rstrip_set(&v[s..], set)
}

fn rstrip_set<'a>(v: &'a [u8], set: &[u8]) -> &'a [u8] {
    let e = v
        .iter()
        .rposition(|c| !set.contains(c))
        .map_or(0, |p| p + 1);
    &v[..e]
}

/// Akhir satu nilai PDF yang dimulai di `i` (sesudah whitespace): nama, string, string heksa, kamus/larik
/// (bersarang, iteratif dengan penghitung kedalaman), atau token (bilangan, kata kunci, termasuk referensi
/// `n g R`). None bila tidak berakhir di `b`.
fn skip_value(b: &[u8], i: usize) -> Option<usize> {
    let n = b.len();
    if i >= n {
        return None;
    }
    match b[i] {
        b'/' => {
            let mut j = i + 1;
            while j < n && !is_delim(b[j]) {
                j += 1;
            }
            Some(j)
        }
        b'(' => skip_string(b, i),
        b'<' if b.get(i + 1) != Some(&b'<') => {
            b[i..].iter().position(|&c| c == b'>').map(|p| i + p + 1)
        }
        b'<' | b'[' => {
            let mut depth = 0usize;
            let mut j = i;
            while j < n {
                match b[j] {
                    b'(' => {
                        j = skip_string(b, j)?;
                        continue;
                    }
                    b'%' => {
                        j = skip_ws(b, j);
                        continue;
                    }
                    b'<' if b.get(j + 1) == Some(&b'<') => {
                        depth += 1;
                        j += 2;
                        continue;
                    }
                    b'<' => {
                        j = j + b[j..].iter().position(|&c| c == b'>')? + 1;
                        continue;
                    }
                    b'>' if b.get(j + 1) == Some(&b'>') => {
                        depth = depth.checked_sub(1)?;
                        j += 2;
                        if depth == 0 {
                            return Some(j);
                        }
                        continue;
                    }
                    b'[' => depth += 1,
                    b']' => {
                        depth = depth.checked_sub(1)?;
                        if depth == 0 {
                            return Some(j + 1);
                        }
                    }
                    _ => {}
                }
                j += 1;
            }
            None
        }
        _ => {
            let token_end = |k: usize| {
                let mut e = k;
                while e < n && !is_delim(b[e]) {
                    e += 1;
                }
                e
            };
            let e = token_end(i);
            if e == i {
                return None;
            }
            // `n g R`: bilangan, bilangan, `R`.
            let is_int = |s: &[u8]| !s.is_empty() && s.iter().all(u8::is_ascii_digit);
            if is_int(&b[i..e]) {
                let g = skip_ws(b, e);
                let ge = token_end(g);
                if ge > g && is_int(&b[g..ge]) {
                    let r = skip_ws(b, ge);
                    if b.get(r) == Some(&b'R') && token_end(r) == r + 1 {
                        return Some(r + 1);
                    }
                }
            }
            Some(e)
        }
    }
}

/// Indeks setelah string literal `( ... )` (kurung bersarang, escape `\`); None bila tidak tertutup sampai akhir `b`
/// (review G4 B-1: dulu `b.len()`, sehingga sisa berkas diam-diam dianggap isi string).
fn skip_string(b: &[u8], start: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut i = start;
    while i < b.len() {
        match b[i] {
            b'\\' => i += 1,
            b'(' => depth += 1,
            b')' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(i + 1);
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

fn find(hay: &[u8], from: usize, needle: &[u8]) -> Option<usize> {
    hay.get(from..)?
        .windows(needle.len())
        .position(|w| w == needle)
        .map(|p| p + from)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn js(b: &[u8]) -> bool {
        pdf_contains_js(b).unwrap()
    }

    #[test]
    fn kunci_js_di_luar_string_dan_stream() {
        assert!(js(
            b"%PDF-1.4\n1 0 obj << /OpenAction << /S /JavaScript /JS (app.alert(1)) >> >> endobj"
        ));
        assert!(!js(
            b"%PDF-1.4\n1 0 obj << /Title (x /JS y) /JSON 1 >> endobj"
        ));
        assert!(!js(
            b"%PDF-1.4\n1 0 obj << /Length 5 >> stream\n/JS 1\nendstream endobj"
        ));
        assert!(!js(b"%PDF-1.4 % /JS komentar\n"));
        // Nama tepat sesudah string literal (sebelumnya karakter sesudah `)` terlewat).
        assert!(js(
            b"%PDF-1.4\n1 0 obj << /S /JavaScript /T (x)/JS (y) >> endobj"
        ));
    }

    /// Review G2 C-3: nama ber-escape `#xx` (PDF 1.2+) didekode seperti pypdf sebelum dibandingkan.
    #[test]
    fn nama_ber_escape_didekode() {
        for name in ["/J#53", "/#4AS", "/#4a#53", "/#4A#53"] {
            let pdf = format!(
                "%PDF-1.4\n1 0 obj << /OpenAction << /S /JavaScript {name} (app.alert(1)) >> >> endobj"
            );
            assert!(js(pdf.as_bytes()), "{name}");
        }
        for name in ["/J#5", "/J#5G", "/JS#20", "/J#2353", "/#JS"] {
            let pdf = format!(
                "%PDF-1.4\n1 0 obj << /OpenAction << /S /JavaScript {name} (x) >> >> endobj"
            );
            assert!(!js(pdf.as_bytes()), "{name}");
        }
        assert_eq!(unnumber(b"a#20b#2"), b"a b#2");
        assert_eq!(unnumber(b"#2353"), b"#53");
    }

    /// Berkas uji reviewer G2 (`mkpdf.py`): OpenAction ke kamus `/S /JavaScript` dengan kunci `/JS` polos dan
    /// ber-escape; pypdf 6.21.4 oracle mendeteksi ketiganya.
    #[test]
    fn pdf_reviewer_g2() {
        let pdf = |js_key: &str| {
            format!(
                "%PDF-1.4\n1 0 obj\n<< /Type /Catalog /Pages 2 0 R /OpenAction 4 0 R >>\nendobj\n2 0 obj\n<< /Type \
                 /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 10 \
                 10] >>\nendobj\n4 0 obj\n<< /S /JavaScript {js_key} (app.alert\\(1\\)) >>\nendobj\ntrailer\n<< \
                 /Root 1 0 R >>\n%%EOF\n"
            )
        };
        assert!(js(pdf("/JS").as_bytes()));
        assert!(js(pdf("/J#53").as_bytes()));
        assert!(js(pdf("/#4AS").as_bytes()));
        assert!(!js(pdf("/JSX").as_bytes()));
    }

    fn unhex(s: &str) -> Vec<u8> {
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
            .collect()
    }

    /// K-G3-1, review G3 B-4: `/JS` hanya di object stream untuk setiap filter yang dibaca pypdf (tanpa filter,
    /// AHx, A85, Flate/Fl, RL, LZW, rantai AHx+Flate, predictor PNG, nama filter/tipe ber-escape), object stream
    /// bersih, dan bom/batas pypdf (`LimitReachedError` dengan pesan pypdf). Golden: salinan persis
    /// `utils/pdf.py:pdf_contains_js` dengan pypdf 6.21.4 di container oracle (`tests/data/pdf_objstm_gen.py`).
    /// Filter tak dikenal: pypdf `NotImplementedError` (500), Karat fail-closed (dianggap memuat JS, DEV-36).
    #[test]
    fn object_stream_seperti_pypdf_oracle() {
        let golden: serde_json::Value =
            serde_json::from_str(include_str!("../../tests/data/pdf_objstm.oracle.json")).unwrap();
        let mut n = 0;
        for (name, case) in golden.as_object().unwrap() {
            let Some(hex) = case.get("hex").and_then(|h| h.as_str()) else {
                continue;
            };
            n += 1;
            let got = pdf_contains_js(&unhex(hex));
            match (case.get("pypdf"), case.get("exc").and_then(|e| e.as_str())) {
                (Some(want), _) => {
                    assert_eq!(got.unwrap(), want.as_bool().unwrap(), "{name}");
                }
                (None, Some("pypdf.errors.LimitReachedError")) => {
                    let err = got.err().unwrap_or_else(|| panic!("{name}: tanpa galat"));
                    assert_eq!(err.exc, ExcType::LimitReachedError, "{name}");
                    assert_eq!(err.message, case["msg"].as_str().unwrap(), "{name}");
                }
                (None, Some("builtins.NotImplementedError")) => assert!(got.unwrap(), "{name}"),
                other => panic!("{name}: kasus golden tak dikenal {other:?}"),
            }
        }
        assert!(n >= 17, "{n}");
    }

    /// Fail-closed (DEV-36): token nama `/ObjStm` tanpa object stream yang berhasil didekode, kamus stream yang
    /// tidak terbaca, `/Filter` referensi tak langsung, dan data Flate rusak dianggap memuat JavaScript.
    #[test]
    fn object_stream_tak_terbaca_fail_closed() {
        let objstm = |dict: &str, data: &[u8]| {
            let mut v = format!("%PDF-1.7\n5 0 obj\n{dict}\nstream\n").into_bytes();
            v.extend_from_slice(data);
            v.extend_from_slice(b"\nendstream\nendobj\n");
            v
        };
        let clean = b"4 0 << /S /URI /URI (x) >>";
        assert!(!js(&objstm("<< /Type /ObjStm /N 1 /First 4 >>", clean)));
        assert!(js(&objstm(
            "<< /Type /ObjStm /N 1 /First 4 /Filter 7 0 R >>",
            clean
        )));
        assert!(js(&objstm(
            "<< /Type /ObjStm /N 1 /First 4 /Filter /FlateDecode >>",
            b"bukan zlib"
        )));
        assert!(js(&objstm(
            "<< /Type /ObjStm /Type /ObjStm /N 1 /First 4 >>",
            clean
        )));
        assert!(js(
            b"%PDF-1.7\n5 0 obj\n<< /Type /ObjStm /N 1 /First 4 >>\nendobj\n"
        ));
        // `/Crypt` tanpa `/Name`/`/Type` = identitas; dengan `/Name` fail-closed.
        assert!(!js(&objstm(
            "<< /Type /ObjStm /N 1 /First 4 /Filter /Crypt >>",
            clean
        )));
        assert!(js(&objstm(
            "<< /Type /ObjStm /N 1 /First 4 /Filter /Crypt /DecodeParms << /Name /StdCF >> >>",
            clean
        )));
        // `zip(filters, decode_parms)`: DecodeParms tunggal untuk dua filter -> hanya filter pertama.
        let hex: Vec<u8> = clean
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
            .into_bytes();
        assert!(!js(&objstm(
            "<< /Type /ObjStm /N 1 /First 4 /Filter [/AHx /FooDecode] /DecodeParms null >>",
            &[hex.as_slice(), b">"].concat()
        )));
    }

    /// Review G4 B-1: struktur yang bisa menyembunyikan objek dari pemindai linear (sementara pypdf membacanya lewat
    /// xref) dijawab fail-closed (dianggap memuat JavaScript, DEV-36). Kasus PDF utuh c0-c7 ada di golden pypdf
    /// (`g4b1_*`); di sini bentuk minimal per cabang, ditambah kontrol yang tetap bersih.
    #[test]
    fn struktur_penyembunyi_fail_closed() {
        // String literal tak tertutup sampai akhir berkas (c2).
        assert!(js(
            b"%PDF-1.4\njunk ( tak seimbang\n6 0 obj << /S /JavaScript >> endobj\n"
        ));
        assert!(js(b"%PDF-1.4\n1 0 obj << /T ((x) >> endobj\n"));
        // `stream` di luar objek (c3), stream kedua dalam satu objek, stream tanpa `endstream`.
        assert!(js(
            b"%PDF-1.4\n1 0 obj << >> endobj\nstream\n6 0 obj << /S /URI >> endobj\nendstream\n"
        ));
        assert!(js(
            b"%PDF-1.4\n1 0 obj << /Length 1 >> stream\nx\nendstream stream\ny\nendstream endobj"
        ));
        assert!(js(b"%PDF-1.4\n1 0 obj << /Length 1 >> stream\nx"));
        // Kamus stream tidak terbaca utuh: token di antara `>>` dan `stream`, kamus tak tertutup, bukan kamus.
        assert!(js(
            b"%PDF-1.4\n1 0 obj << /Length 1 >> sampah stream\nx\nendstream endobj"
        ));
        assert!(js(b"%PDF-1.4\n1 0 obj << /K [ stream\nx\nendstream endobj"));
        assert!(js(b"%PDF-1.4\n1 0 obj 12 stream\nx\nendstream endobj"));
        // Kepala objek di dalam data stream biasa (c4: offset xref objek 6 menunjuk ke dalam data objek 5).
        assert!(js(
            b"%PDF-1.4\n5 0 obj << /Length 22 >> stream\n6 0 obj << >> endobj\n\nendstream endobj"
        ));
        // `/Type` kamus stream referensi tak langsung atau bukan nama (c5).
        let objstm = |dict: &str, data: &[u8]| {
            let mut v = format!("%PDF-1.7\n5 0 obj\n{dict}\nstream\n").into_bytes();
            v.extend_from_slice(data);
            v.extend_from_slice(b"\nendstream\nendobj\n");
            v
        };
        let clean = b"4 0 << /S /URI /URI (x) >>";
        assert!(js(&objstm("<< /Type 9 0 R /N 1 /First 4 >>", clean)));
        assert!(js(&objstm("<< /Type [/ObjStm] /N 1 /First 4 >>", clean)));
        // Isi object stream: `(` tak seimbang (c6), `stream` (c7), `endstream`, `obj`, `endobj`, `/ObjStm` bersarang.
        for junk in [
            "4 0 ( << /S /JavaScript >>",
            "4 0 stream << /S /URI >>",
            "4 0 endstream << /S /URI >>",
            "4 0 4 0 obj << /S /URI >>",
            "4 0 << /S /URI >> endobj",
            "4 0 << /Type /ObjStm >>",
        ] {
            let dict = format!("<< /Type /ObjStm /N 1 /First 4 /Length {} >>", junk.len());
            assert!(js(&objstm(&dict, junk.as_bytes())), "{junk}");
        }
        // Objek di dalam komentar atau string literal yang dijangkau lewat offset: kepala `n g obj` di tingkat berkas,
        // token `/JS` di isi object stream.
        assert!(js(
            b"%PDF-1.4\n% 6 0 obj << /S /JavaScript /JS (x) >> endobj\n1 0 obj << >> endobj\n"
        ));
        assert!(js(
            b"%PDF-1.4\n1 0 obj << /T (6 0 obj << /S /JavaScript /JS 7 0 R >> endobj) >> endobj\n"
        ));
        assert!(js(&objstm(
            "<< /Type /ObjStm /N 1 /First 4 >>",
            b"4 0 << /T (<< /S /JavaScript /JS (x) >>) >>"
        )));
        assert!(js(&objstm(
            "<< /Type /ObjStm /N 1 /First 4 >>",
            b"4 0 << /T 1 >> % << /J#53 (x) >>\n"
        )));
        // Kontrol bersih: komentar di antara `>>` dan `stream`, `stream\r\n`, `/Type` nama selain ObjStm, data
        // stream berisi bilangan dan operator tanpa kepala objek, referensi `n g R` di kamus.
        assert!(!js(
            b"%PDF-1.4\n1 0 obj << /Length 3 >> % komentar\nstream\r\nabc\r\nendstream\r\nendobj\n"
        ));
        assert!(!js(&objstm(
            "<< /Type /XRef /N 1 /First 4 >>",
            b"\x01\x00\x0f"
        )));
        assert!(!js(
            b"%PDF-1.4\n4 0 obj << /Length 5 0 R >> stream\nBT 1 0 0 1 72 720 Tm (1 0 R) Tj ET\nendstream\nendobj\n"
        ));
        assert!(!js(&objstm("<< /Type /ObjStm /N 1 /First 4 >>", clean)));
    }

    #[test]
    fn kepala_objek_di_data() {
        for (data, want) in [
            (&b"6 0 obj"[..], true),
            (b"x6 0 obj", true),
            (b"6 0obj<<", true),
            (b"1  2\r\n obj", true),
            (b"BT 1 0 0 1 72 720 Tm (12 0 obj) Tj", true),
            (b"60 obj", false),
            (b"0 obj", false),
            (b"obj", false),
            (b"6 x obj", false),
            (b"1 0 R 2 0 R", false),
            (b"", false),
        ] {
            assert_eq!(
                has_object_header(data),
                want,
                "{:?}",
                String::from_utf8_lossy(data)
            );
        }
    }

    /// Review G4 B-2: biaya pemindaian linear. Berkas reviewer (`1 0 obj << /K [ ` + `stream\nendstream\n` × 128000,
    /// ±2,1 MB) dulu 88,5 dtk di release karena kamus di-parse ulang untuk setiap `stream`; kini kamus objek di-parse
    /// paling banyak sekali. Juga varian banyak objek dengan region kamus panjang tak tertutup tanpa `stream`, dan
    /// banyak stream sah (ukuran setara), masing-masing harus selesai jauh di bawah batas uji debug.
    #[test]
    fn biaya_pindai_linear() {
        let n = 128_000;
        let mut cases: Vec<Vec<u8>> = Vec::new();
        let mut a = b"%PDF-1.4\n1 0 obj\n<< /K [ ".to_vec();
        a.extend(b"stream\nendstream\n".repeat(n));
        a.extend_from_slice(b"]>>\nendobj\n%%EOF\n");
        cases.push(a);
        let mut b = b"%PDF-1.4\n1 0 obj\n<< /K << ".to_vec();
        b.extend(b"stream\nendstream\n".repeat(n));
        cases.push(b);
        let mut c = b"%PDF-1.4\n".to_vec();
        for k in 0..n {
            c.extend_from_slice(format!("{k} 0 obj << /K [ 1 2 ").as_bytes());
        }
        cases.push(c);
        let mut d = b"%PDF-1.4\n".to_vec();
        for k in 0..n / 2 {
            d.extend_from_slice(
                format!("{k} 0 obj << /Length 1 /K [1 2] >> stream\nx\nendstream endobj\n")
                    .as_bytes(),
            );
        }
        cases.push(d);
        for (idx, pdf) in cases.iter().enumerate() {
            let t = std::time::Instant::now();
            let _ = pdf_contains_js(pdf);
            let secs = t.elapsed().as_secs_f64();
            assert!(
                secs < 10.0,
                "kasus {idx} ({} byte): {secs:.2} dtk",
                pdf.len()
            );
        }
        assert!(js(&cases[0]));
        assert!(!js(&cases[3]));
    }

    #[test]
    fn dekoder_filter() {
        assert_eq!(ascii_hex_decode(b"4a 53\n4>zz").unwrap(), b"JS@");
        assert_eq!(ascii_hex_decode(b"4g>"), Err(Fail::Unsupported));
        assert_eq!(
            ascii85_decode(b"<~87cURD]i,\"Ebo7~>").unwrap(),
            b"Hello World"
        );
        assert_eq!(ascii85_decode(b"z~>").unwrap(), [0, 0, 0, 0]);
        assert_eq!(ascii85_decode(b"87cURD]i,\"Ebo7").unwrap(), b"Hello World");
        assert_eq!(ascii85_decode(b"s8W-\"~>"), Err(Fail::Unsupported));
        assert_eq!(
            run_length_decode(&[2, b'a', b'b', b'c', 254, b'x', 128]).unwrap(),
            b"abcxxx"
        );
        // Contoh LZW ISO 32000-1 7.4.4.2: 45 45 45 45 45 65 45 45 45 66.
        assert_eq!(
            lzw_decode(&[0x80, 0x0B, 0x60, 0x50, 0x22, 0x0C, 0x0C, 0x85, 0x01]).unwrap(),
            b"-----A---B"
        );
        let mut p = Parms::default();
        p.entries.push((b"Predictor".to_vec(), b"12".to_vec()));
        p.entries.push((b"Columns".to_vec(), b"300000".to_vec()));
        let z = {
            use std::io::Write;
            let mut e = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
            e.write_all(&[2, 1, 2]).unwrap();
            e.finish().unwrap()
        };
        assert_eq!(
            flate_decode(&z, &p),
            Err(Fail::Limit(
                "Number of columns 300000 exceeds defined limit of 250000.".into()
            ))
        );
        // Checksum adler32 rusak: pypdf memotong ekor lalu mendekode ulang.
        let mut bad = z.clone();
        let last = bad.len() - 1;
        bad[last] ^= 0xFF;
        assert_eq!(decompress(&bad).unwrap(), [2, 1, 2]);
    }
}
