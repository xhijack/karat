//! ZIP berkas (U5 c, DEV-36, S10): `core/doctype/file/file.py:File.unzip` (726-799), `File.zip_files` (1101-1121), dan
//! `core/api/file.py:get_max_extract_size`/`get_max_extract_members` (93-102).
//!
//! Pembacaan memakai crate `zip` (hanya stored dan deflate). Arsip ditulis sendiri dengan tata letak
//! `zipfile.ZipFile.writestr` Python (header lokal tanpa data descriptor, versi 20, sistem pembuat Unix, atribut
//! `0o600 << 16`, nama ganda tetap ditulis), sedangkan data deflate-nya dari crate `zip`. Byte deflate dan timestamp
//! (`time.localtime` proses oracle) berbeda dari `zlib`/`zipfile`, jadi byte arsip berbeda (DEV-36).

use super::content::FileContent;
use super::store::{self, SiteFiles};
use super::{ops, perm};
use crate::{DocState, pyval};
use indexmap::IndexMap;
use karat_core::{Ctx, ExcType, FrappeError, FrappeResult, Value};
use serde_json::Value as Json;
use std::collections::HashSet;
use std::io::{Cursor, Read, Write};

/// `core/api/file.py:get_max_extract_size` (93-98).
pub async fn get_max_extract_size(ctx: &mut Ctx) -> FrappeResult<i64> {
    let ss = karat_db::singles::get(&ctx.site, &mut ctx.db, "System Settings").await?;
    let v = ss
        .get_int("max_zip_extract_size")
        .saturating_mul(1024 * 1024);
    if v != 0 {
        return Ok(v);
    }
    let conf = ctx
        .site
        .config
        .get("max_zip_extract_size")
        .map(karat_core::pystr::cint)
        .unwrap_or(0);
    Ok(if conf != 0 { conf } else { 25 * 1024 * 1024 })
}

/// `core/api/file.py:get_max_extract_members` (101-102).
pub fn get_max_extract_members(ctx: &Ctx) -> i64 {
    let conf = ctx
        .site
        .config
        .get("max_zip_extract_members")
        .map(karat_core::pystr::cint)
        .unwrap_or(0);
    if conf != 0 { conf } else { 1000 }
}

/// `str(x)` Python untuk nilai field (None -> `"None"`).
fn py_str(v: Option<&Value>) -> String {
    match v {
        None | Some(Value::Null) => "None".to_owned(),
        Some(v) => pyval::cstr(v),
    }
}

/// `zipfile.BadZipFile` (500, tanpa pesan merah).
fn bad_zip(msg: &str) -> FrappeError {
    FrappeError::new(ExcType::BadZipFile, msg)
}

/// `os.path.basename` POSIX.
fn basename(p: &str) -> &str {
    p.rsplit_once('/').map_or(p, |(_, b)| b)
}

/// Anggota yang diekstrak: `not (is_dir() or filename.startswith("__MACOSX/")) and not
/// basename(filename).startswith(".")`. `ZipInfo.is_dir` POSIX hanya memeriksa akhiran `/`.
pub fn is_extracted_member(name: &str) -> bool {
    !(name.ends_with('/') || name.starts_with("__MACOSX/")) && !basename(name).starts_with('.')
}

/// Satu anggota arsip dari central directory.
struct Member {
    index: usize,
    name: String,
    size: u64,
}

/// `[file for file in z.filelist if ...]` (741-747): anggota yang diekstrak beserta ukuran deklarasi central
/// directory (`ZipInfo.file_size`, termasuk nilai ZIP64).
fn list_members(archive: &mut ::zip::ZipArchive<Cursor<Vec<u8>>>) -> FrappeResult<Vec<Member>> {
    let mut members = Vec::new();
    for index in 0..archive.len() {
        let entry = archive
            .by_index_data(index)
            .map_err(|_| bad_zip("File is not a zip file"))?;
        let name = entry
            .name()
            .map_err(|_| bad_zip("File is not a zip file"))?
            .into_owned();
        if is_extracted_member(&name) {
            members.push(Member {
                index,
                name,
                size: entry.size(),
            });
        }
    }
    Ok(members)
}

/// `declared_total_size` (758); `None` bila jumlahnya melewati u64.
fn declared_total(members: &[Member]) -> Option<u64> {
    members
        .iter()
        .try_fold(0u64, |acc, m| acc.checked_add(m.size))
}

/// `File.unzip()` (726-799): anggota menjadi File baru (folder, `is_private`, dan lampiran dari File ZIP), lalu File
/// ZIP dihapus. Mengembalikan File baru berurutan seperti central directory.
pub async fn unzip(ctx: &mut Ctx, st: &mut DocState) -> FrappeResult<Vec<DocState>> {
    let file_url = match st.doc.get("file_url") {
        None | Some(Value::Null) => {
            return Err(FrappeError::new(
                ExcType::AttributeError,
                "'NoneType' object has no attribute 'endswith'",
            ));
        }
        Some(v) => pyval::cstr(v),
    };
    if !file_url.ends_with(".zip") {
        let name = py_str(st.doc.get("file_name"));
        return Err(ctx.throw(
            ExcType::ValidationError,
            format!("{name} is not a zip file"),
        ));
    }
    crate::lifecycle::check_permission(ctx, st, "read").await?;
    let sf = SiteFiles::of(ctx)?;
    let zip_path = ops::get_full_path(ctx, &sf, st)?;
    let max_extracted_size = get_max_extract_size(ctx).await?;
    let bytes = sf
        .read(&zip_path)
        .map_err(|e| store::io_error(&zip_path, &e))?;
    // `zipfile.ZipFile(zip_path)`: arsip yang tidak terbaca (tanpa end of central directory, central directory
    // rusak) -> `BadZipFile`. Teks Python untuk kerusakan selain EOCD bisa lain (DEV-36).
    let mut archive = ::zip::ZipArchive::new(Cursor::new(bytes))
        .map_err(|_| bad_zip("File is not a zip file"))?;
    let members = list_members(&mut archive)?;
    let max_members = get_max_extract_members(ctx);
    if i64::try_from(members.len()).unwrap_or(i64::MAX) > max_members {
        return Err(ctx.throw(
            ExcType::ValidationError,
            format!("Zip file contains more than the maximum allowed {max_members} files"),
        ));
    }
    let too_big = |ctx: &mut Ctx| {
        ctx.throw(
            ExcType::ValidationError,
            format!(
                "Zip file extracts to more than the maximum allowed size of {} MB",
                max_extracted_size.div_euclid(1_048_576)
            ),
        )
    };
    // `sum(file.file_size for file in members)` dengan int Python tak terbatas: jumlah yang melewati u64 (ZIP64
    // berdeklarasi raksasa) pasti melebihi batas (review G2 C-2: dulu panic di debug, wrap di release).
    let within = declared_total(&members)
        .and_then(|d| i64::try_from(d).ok())
        .is_some_and(|d| d <= max_extracted_size);
    if !within {
        return Err(too_big(ctx));
    }
    let mut files: Vec<DocState> = Vec::new();
    let res = extract_members(
        ctx,
        st,
        &mut archive,
        &members,
        max_extracted_size,
        &mut files,
    )
    .await;
    if let Err(e) = res {
        // `except Exception`: File anak yang sudah tersimpan dihapus (`ignore_permissions`, `force`), lalu raise.
        for f in &files {
            let name = f.doc.get("name").cloned().unwrap_or(Value::Null);
            crate::delete::delete_doc(
                ctx,
                "File",
                &name,
                &crate::delete::DeleteOpts {
                    ignore_permissions: true,
                    force: true,
                    ..Default::default()
                },
            )
            .await?;
        }
        return Err(e);
    }
    let name = st.doc.get("name").cloned().unwrap_or(Value::Null);
    crate::delete::delete_doc(ctx, "File", &name, &crate::delete::DeleteOpts::default()).await?;
    Ok(files)
}

/// Badan `try` di `File.unzip` (771-794).
async fn extract_members(
    ctx: &mut Ctx,
    st: &DocState,
    archive: &mut ::zip::ZipArchive<Cursor<Vec<u8>>>,
    members: &[Member],
    max_extracted_size: i64,
    files: &mut Vec<DocState>,
) -> FrappeResult<()> {
    // `z.read(name)` memakai `getinfo(name)`: entri TERAKHIR bernama sama di central directory.
    let mut last: IndexMap<&str, usize> = IndexMap::new();
    for m in members {
        last.insert(m.name.as_str(), m.index);
    }
    let zip_name = py_str(st.doc.get("file_name"));
    let mut total: i64 = 0;
    for m in members {
        let index = last.get(m.name.as_str()).copied().unwrap_or(m.index);
        let content =
            read_member(archive, index, &m.name).map_err(|e| e.into_frappe(ctx, &zip_name))?;
        total = total.saturating_add(i64::try_from(content.len()).unwrap_or(i64::MAX));
        if total > max_extracted_size {
            return Err(ctx.throw(
                ExcType::ValidationError,
                format!(
                    "Zip file extracts to more than the maximum allowed size of {} MB",
                    max_extracted_size.div_euclid(1_048_576)
                ),
            ));
        }
        let mut values: IndexMap<String, Value> = IndexMap::new();
        let get = |f: &str| st.doc.get(f).cloned().unwrap_or(Value::Null);
        values.insert("file_name".into(), Value::Str(basename(&m.name).to_owned()));
        values.insert("folder".into(), get("folder"));
        values.insert("is_private".into(), get("is_private"));
        values.insert("attached_to_doctype".into(), get("attached_to_doctype"));
        values.insert("attached_to_name".into(), get("attached_to_name"));
        let mut doc = DocState::from_values(ctx, "File", values).await?;
        doc.flags.file.content = Some(FileContent::Bytes(content));
        crate::lifecycle::save(ctx, &mut doc).await?;
        files.push(doc);
    }
    Ok(())
}

/// Galat `z.read(name)`.
enum ReadError {
    /// `zipfile.BadZipFile` (header lokal, CRC, data deflate rusak): ditangkap `File.unzip` menjadi pesan merah.
    Bad,
    /// `RuntimeError("File %r is encrypted, password required for extraction")`.
    Encrypted(String),
}

impl ReadError {
    fn into_frappe(self, ctx: &mut Ctx, zip_name: &str) -> FrappeError {
        match self {
            ReadError::Bad => ctx.throw(
                ExcType::ValidationError,
                format!("{zip_name} is a not a valid zip file"),
            ),
            ReadError::Encrypted(name) => FrappeError::new(
                ExcType::RuntimeError,
                format!(
                    "File {} is encrypted, password required for extraction",
                    karat_core::pyrepr::py_repr_str(&name)
                ),
            ),
        }
    }
}

/// `ZipFile.read(name)`. Metode kompresi selain stored/deflate (bzip2, lzma, zstd yang didukung `zipfile` Python
/// 3.14) tidak didukung build crate `zip` ini dan diperlakukan sebagai arsip rusak (DEV-36).
fn read_member(
    archive: &mut ::zip::ZipArchive<Cursor<Vec<u8>>>,
    index: usize,
    name: &str,
) -> Result<Vec<u8>, ReadError> {
    let (encrypted, declared) = {
        let data = archive.by_index_data(index).map_err(|_| ReadError::Bad)?;
        (data.encrypted(), data.size())
    };
    if encrypted {
        return Err(ReadError::Encrypted(name.to_owned()));
    }
    let f = archive.by_index(index).map_err(|_| ReadError::Bad)?;
    // `ZipExtFile` membaca paling banyak `file_size` byte lalu memeriksa CRC; data yang mengembang melebihi
    // deklarasinya adalah arsip rusak (`BadZipFile`). Dibatasi eksplisit supaya pemakaian memori per anggota tidak
    // bergantung pada batas internal crate (review G2 C-2).
    let mut out = Vec::new();
    f.take(declared.saturating_add(1))
        .read_to_end(&mut out)
        .map_err(|_| ReadError::Bad)?;
    if u64::try_from(out.len()).unwrap_or(u64::MAX) > declared {
        return Err(ReadError::Bad);
    }
    Ok(out)
}

/// `File.zip_files(files)` (1101-1121): nama yang sama atau folder dilewati, File tanpa izin baca (hook
/// `has_permission` File) dilewati diam-diam, nama yang tidak ada -> `DoesNotExistError`. Unsur selain string (dict,
/// angka) dilewati (`isinstance(_file, File)` gagal).
pub async fn zip_files(ctx: &mut Ctx, files: &[Json]) -> FrappeResult<Vec<u8>> {
    let mut requested: HashSet<String> = HashSet::new();
    let mut added: HashSet<String> = HashSet::new();
    let mut entries: Vec<(String, Vec<u8>)> = Vec::new();
    for item in files {
        let Json::String(name) = item else {
            continue;
        };
        if !requested.insert(name.clone()) {
            continue;
        }
        let Some(loaded) = crate::load::get_doc(ctx, "File", name, false).await? else {
            return Err(crate::load::not_found(ctx, "File", name));
        };
        let mut st = DocState::from_loaded(loaded.doc, loaded.metas);
        ops::init_state(&mut st);
        let doc_name = py_str(st.doc.get("name"));
        if st.doc.get("is_folder").is_some_and(pyval::truthy) || added.contains(&doc_name) {
            continue;
        }
        if !perm::has_permission(ctx, &st.doc, "read", None).await? {
            continue;
        }
        added.insert(doc_name);
        let file_name = match st.doc.get("file_name") {
            None | Some(Value::Null) => {
                return Err(FrappeError::new(
                    ExcType::AttributeError,
                    "'NoneType' object has no attribute 'find'",
                ));
            }
            Some(v) => pyval::cstr(v),
        };
        let content = ops::get_content(ctx, &mut st).await?;
        entries.push((file_name, content.to_bytes()));
    }
    let now = time::OffsetDateTime::now_utc();
    let stamp = DosTime::from_parts(
        now.year(),
        u8::from(now.month()),
        now.day(),
        now.hour(),
        now.minute(),
        now.second(),
    );
    write_archive(&entries, stamp).map_err(|e| FrappeError::internal(format!("zip_files: {e}")))
}

/// Tanggal dan waktu MS-DOS (`ZipInfo.date_time`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DosTime {
    pub date: u16,
    pub time: u16,
}

impl DosTime {
    /// `dosdate = (year - 1980) << 9 | month << 5 | day`, `dostime = hour << 11 | minute << 5 | second // 2`.
    pub fn from_parts(year: i32, month: u8, day: u8, hour: u8, minute: u8, second: u8) -> Self {
        let y = u16::try_from(year.saturating_sub(1980).clamp(0, 127)).unwrap_or(0);
        Self {
            date: (y << 9) | (u16::from(month) << 5) | u16::from(day),
            time: (u16::from(hour) << 11) | (u16::from(minute) << 5) | u16::from(second / 2),
        }
    }
}

/// Data satu anggota setelah kompresi.
struct Packed {
    name: Vec<u8>,
    flags: u16,
    method: u16,
    crc: u32,
    data: Vec<u8>,
    size: u32,
}

/// `ZipInfo._encodeFilenameFlags`: ASCII apa adanya, selain itu UTF-8 dengan bit 11. Nama dipotong di NUL pertama
/// (`_sanitize_filename`).
fn encode_name(name: &str) -> (Vec<u8>, u16) {
    let name = name.split('\0').next().unwrap_or_default();
    if name.is_ascii() {
        (name.as_bytes().to_vec(), 0)
    } else {
        (name.as_bytes().to_vec(), 0x800)
    }
}

/// Deflate setiap isi lewat crate `zip` (arsip sementara bernama indeks, karena crate menolak nama ganda yang
/// diterima `zipfile`), lalu ambil data mentah, CRC, dan metodenya.
fn pack(entries: &[(String, Vec<u8>)]) -> Result<Vec<Packed>, String> {
    let mut w = ::zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts = ::zip::write::SimpleFileOptions::default()
        .compression_method(::zip::CompressionMethod::Deflated);
    for (i, (_, data)) in entries.iter().enumerate() {
        w.start_file(i.to_string(), opts)
            .map_err(|e| e.to_string())?;
        w.write_all(data).map_err(|e| e.to_string())?;
    }
    let buf = w.finish().map_err(|e| e.to_string())?.into_inner();
    let mut r = ::zip::ZipArchive::new(Cursor::new(buf)).map_err(|e| e.to_string())?;
    let mut out = Vec::with_capacity(entries.len());
    for (i, (name, data)) in entries.iter().enumerate() {
        let mut f = r.by_index_raw(i).map_err(|e| e.to_string())?;
        let method = match f.compression() {
            ::zip::CompressionMethod::Stored => 0,
            _ => 8,
        };
        let crc = f.crc32();
        let mut raw = Vec::new();
        f.read_to_end(&mut raw).map_err(|e| e.to_string())?;
        let (name, flags) = encode_name(name);
        out.push(Packed {
            name,
            flags,
            method,
            crc,
            data: raw,
            size: u32::try_from(data.len()).map_err(|_| "anggota > 4 GiB (ZIP64)".to_owned())?,
        });
    }
    Ok(out)
}

fn u32_of(n: usize) -> Result<u32, String> {
    u32::try_from(n).map_err(|_| "arsip > 4 GiB (ZIP64)".to_owned())
}

fn u16_of(n: usize) -> Result<u16, String> {
    u16::try_from(n)
        .map_err(|_| "terlalu banyak anggota atau nama terlalu panjang (ZIP64)".to_owned())
}

/// Arsip dengan tata letak `zipfile.ZipFile(BytesIO, "w", ZIP_DEFLATED)` + `writestr(nama, isi)` per anggota.
pub fn write_archive(entries: &[(String, Vec<u8>)], stamp: DosTime) -> Result<Vec<u8>, String> {
    let packed = pack(entries)?;
    let mut out: Vec<u8> = Vec::new();
    let mut central: Vec<u8> = Vec::new();
    for p in &packed {
        let offset = u32_of(out.len())?;
        let csize = u32_of(p.data.len())?;
        let nlen = u16_of(p.name.len())?;
        // Header lokal: `<4s2B4HL2L2H`.
        out.extend_from_slice(b"PK\x03\x04");
        out.extend_from_slice(&[20, 0]);
        for v in [p.flags, p.method, stamp.time, stamp.date] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        for v in [p.crc, csize, p.size] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out.extend_from_slice(&nlen.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&p.name);
        out.extend_from_slice(&p.data);
        // Central directory: `<4s4B4HL2L5H2L`, sistem pembuat 3 (Unix), atribut `0o600 << 16`.
        central.extend_from_slice(b"PK\x01\x02");
        central.extend_from_slice(&[20, 3, 20, 0]);
        for v in [p.flags, p.method, stamp.time, stamp.date] {
            central.extend_from_slice(&v.to_le_bytes());
        }
        for v in [p.crc, csize, p.size] {
            central.extend_from_slice(&v.to_le_bytes());
        }
        for v in [nlen, 0, 0, 0, 0] {
            central.extend_from_slice(&v.to_le_bytes());
        }
        for v in [0o600u32 << 16, offset] {
            central.extend_from_slice(&v.to_le_bytes());
        }
        central.extend_from_slice(&p.name);
    }
    let cd_offset = u32_of(out.len())?;
    let cd_size = u32_of(central.len())?;
    let count = u16_of(packed.len())?;
    out.extend_from_slice(&central);
    // End of central directory: `<4s4H2LH`.
    out.extend_from_slice(b"PK\x05\x06");
    for v in [0u16, 0, count, count] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    for v in [cd_size, cd_offset] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.extend_from_slice(&0u16.to_le_bytes());
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_all(buf: Vec<u8>) -> Vec<(String, Vec<u8>, u32)> {
        let mut r = ::zip::ZipArchive::new(Cursor::new(buf)).expect("arsip");
        let mut out = Vec::new();
        for i in 0..r.len() {
            let mut f = r.by_index(i).expect("anggota");
            let mut b = Vec::new();
            f.read_to_end(&mut b).expect("baca");
            out.push((
                f.name().expect("nama").into_owned(),
                b,
                f.unix_mode().unwrap_or(0),
            ));
        }
        out
    }

    #[test]
    fn arsip_terbaca_dan_isi_sama() {
        let entries = vec![
            ("a.txt".to_owned(), b"isi a\n".to_vec()),
            ("kosong.txt".to_owned(), Vec::new()),
            (
                "berkas é.bin".to_owned(),
                (0u8..=255).cycle().take(5000).collect(),
            ),
        ];
        let buf =
            write_archive(&entries, DosTime::from_parts(2026, 12, 12, 4, 35, 35)).expect("zip");
        let got = read_all(buf);
        assert_eq!(got.len(), 3);
        for ((n, b), (gn, gb, mode)) in entries.iter().zip(&got) {
            assert_eq!(n, gn);
            assert_eq!(b, gb);
            assert_eq!(mode & 0o777, 0o600);
        }
    }

    #[test]
    fn nama_ganda_ditulis_dua_kali_seperti_zipfile() {
        let entries = vec![
            ("a.txt".to_owned(), b"satu".to_vec()),
            ("a.txt".to_owned(), b"dua".to_vec()),
        ];
        let buf = write_archive(&entries, DosTime::from_parts(2026, 1, 1, 0, 0, 0)).expect("zip");
        // Dua header lokal dan dua entri central directory.
        let locals = buf.windows(4).filter(|w| *w == b"PK\x03\x04").count();
        let centrals = buf.windows(4).filter(|w| *w == b"PK\x01\x02").count();
        assert_eq!((locals, centrals), (2, 2));
        // EOCD mencatat 2 entri.
        let eocd = buf.len() - 22;
        assert_eq!(&buf[eocd..eocd + 4], b"PK\x05\x06");
        assert_eq!(u16::from_le_bytes([buf[eocd + 10], buf[eocd + 11]]), 2);
    }

    #[test]
    fn header_seperti_zipfile_python() {
        // `zipfile.ZipFile(BytesIO(), "w", ZIP_DEFLATED).writestr(ZipInfo("a.txt", (2026, 1, 1, 0, 0, 0)), b"x")`:
        // 504b0304 1400 0000 0800 0000 215c ...
        let buf = write_archive(
            &[("a.txt".to_owned(), b"x".to_vec())],
            DosTime::from_parts(2026, 1, 1, 0, 0, 0),
        )
        .expect("zip");
        assert_eq!(
            &buf[..14],
            b"PK\x03\x04\x14\x00\x00\x00\x08\x00\x00\x00\x21\x5c"
        );
        let name_utf8 = write_archive(
            &[("é.txt".to_owned(), b"x".to_vec())],
            DosTime::from_parts(2026, 1, 1, 0, 0, 0),
        )
        .expect("zip");
        assert_eq!(&name_utf8[6..8], &[0x00, 0x08]);
    }

    #[test]
    fn dos_time() {
        let t = DosTime::from_parts(2026, 12, 12, 4, 35, 35);
        assert_eq!(t.date, (46 << 9) | (12 << 5) | 12);
        assert_eq!(t.time, (4 << 11) | (35 << 5) | 17);
    }

    #[test]
    fn anggota_yang_dilewati() {
        assert!(is_extracted_member("a.txt"));
        assert!(is_extracted_member("sub/b.txt"));
        assert!(!is_extracted_member("sub/"));
        assert!(!is_extracted_member("__MACOSX/._a.txt"));
        assert!(!is_extracted_member("sub/.tersembunyi"));
        assert!(!is_extracted_member(".env"));
        // Garis miring terbalik bukan pemisah di POSIX.
        assert!(is_extracted_member("dir\\.x"));
    }

    /// ZIP64 seperti `mkzip64.py` reviewer G2 (C-2): anggota stored `e2e-a.txt` berdeklarasi 2^64-1000 byte dan
    /// `e2e-b.txt` 2000 byte. `zipfile` Python membaca keduanya dan `sum()` > 25 MiB.
    fn zip64_overflow() -> Vec<u8> {
        fn put(b: &mut Vec<u8>, parts: &[&[u8]]) {
            for p in parts {
                b.extend_from_slice(p);
            }
        }
        let members: [(&[u8], &[u8], u64); 2] = [
            (b"e2e-a.txt", b"hello zip64\n", u64::MAX - 999),
            (b"e2e-b.txt", b"b", 2000),
        ];
        let (mut body, mut central) = (Vec::new(), Vec::new());
        for (name, data, declared) in members {
            let off = u64::try_from(body.len()).unwrap();
            let nlen = u16::try_from(name.len()).unwrap().to_le_bytes();
            let dlen = u64::try_from(data.len()).unwrap().to_le_bytes();
            put(
                &mut body,
                &[
                    &0x0403_4b50u32.to_le_bytes(),
                    &45u16.to_le_bytes(),
                    &[0, 0, 0, 0, 0, 0],
                    &0x21u16.to_le_bytes(),
                    &[0, 0, 0, 0],
                    &[0xFF; 8],
                    &nlen,
                    &20u16.to_le_bytes(),
                    name,
                    &1u16.to_le_bytes(),
                    &16u16.to_le_bytes(),
                    &declared.to_le_bytes(),
                    &dlen,
                    data,
                ],
            );
            put(
                &mut central,
                &[
                    &0x0201_4b50u32.to_le_bytes(),
                    &45u16.to_le_bytes(),
                    &45u16.to_le_bytes(),
                    &[0, 0, 0, 0, 0, 0],
                    &0x21u16.to_le_bytes(),
                    &[0, 0, 0, 0],
                    &[0xFF; 8],
                    &nlen,
                    &28u16.to_le_bytes(),
                    &[0; 10],
                    &[0xFF; 4],
                    name,
                    &1u16.to_le_bytes(),
                    &24u16.to_le_bytes(),
                    &declared.to_le_bytes(),
                    &dlen,
                    &off.to_le_bytes(),
                ],
            );
        }
        let cd_off = u64::try_from(body.len()).unwrap();
        let cd_size = u64::try_from(central.len()).unwrap();
        let mut out = body;
        out.extend_from_slice(&central);
        let eocd64_off = cd_off + cd_size;
        put(
            &mut out,
            &[
                &0x0606_4b50u32.to_le_bytes(),
                &44u64.to_le_bytes(),
                &45u16.to_le_bytes(),
                &45u16.to_le_bytes(),
                &[0; 8],
                &2u64.to_le_bytes(),
                &2u64.to_le_bytes(),
                &cd_size.to_le_bytes(),
                &cd_off.to_le_bytes(),
                &0x0706_4b50u32.to_le_bytes(),
                &[0; 4],
                &eocd64_off.to_le_bytes(),
                &1u32.to_le_bytes(),
                &0x0605_4b50u32.to_le_bytes(),
                &[0, 0, 0, 0],
                &[0xFF; 4],
                &[0xFF; 8],
                &[0, 0],
            ],
        );
        out
    }

    /// Review G2 C-2: jumlah ukuran deklarasi ZIP64 yang melewati u64 tidak panic/wrap, tetapi `None` (= lebih
    /// besar dari batas apa pun, seperti `sum()` Python); arsip biasa tetap dijumlah.
    #[test]
    fn jumlah_deklarasi_zip64_tidak_overflow() {
        let mut archive = ::zip::ZipArchive::new(Cursor::new(zip64_overflow())).expect("zip64");
        let members = list_members(&mut archive).expect("anggota");
        let sizes: Vec<u64> = members.iter().map(|m| m.size).collect();
        assert_eq!(sizes, [u64::MAX - 999, 2000]);
        assert_eq!(declared_total(&members), None);
        let buf = write_archive(
            &[
                ("a.txt".to_owned(), vec![b'a'; 300]),
                ("b.txt".to_owned(), vec![b'b'; 40]),
            ],
            DosTime::from_parts(2026, 1, 1, 0, 0, 0),
        )
        .expect("zip");
        let mut archive = ::zip::ZipArchive::new(Cursor::new(buf)).expect("arsip");
        assert_eq!(
            declared_total(&list_members(&mut archive).expect("anggota")),
            Some(340)
        );
    }

    /// Anggota yang mengembang melebihi ukuran deklarasinya dibaca paling banyak deklarasi + 1 byte lalu ditolak
    /// sebagai arsip rusak (`ZipExtFile` membaca `file_size` byte, CRC gagal -> `BadZipFile`).
    #[test]
    fn anggota_melebihi_deklarasi_ditolak() {
        let mut buf = write_archive(
            &[("a.txt".to_owned(), vec![b'x'; 100_000])],
            DosTime::from_parts(2026, 1, 1, 0, 0, 0),
        )
        .expect("zip");
        let local = buf
            .windows(4)
            .position(|w| w == b"PK\x03\x04")
            .expect("lokal");
        let central = buf
            .windows(4)
            .position(|w| w == b"PK\x01\x02")
            .expect("central");
        buf[local + 22..local + 26].copy_from_slice(&5u32.to_le_bytes());
        buf[central + 24..central + 28].copy_from_slice(&5u32.to_le_bytes());
        let mut archive = ::zip::ZipArchive::new(Cursor::new(buf)).expect("arsip");
        assert!(matches!(
            read_member(&mut archive, 0, "a.txt"),
            Err(ReadError::Bad)
        ));
    }
}
