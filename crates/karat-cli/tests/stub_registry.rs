//! Registri stub `docs/stubs.md` dan komentar `STUB S-<AREA>-NN` di kode sinkron dua arah (D-5; temuan review
//! RULE-DOC-7: klaim gate1 "dicek dua arah dengan grep" belum diuji mesin).
//!
//! Aturan yang diperiksa, hanya untuk `crates/*/src/**/*.rs` (uji boleh menyebut ID stub):
//!
//! 1. Setiap baris `| S-...-NN |` punya minimal satu komentar `STUB <ID>` per ID (daftar `STUB S-A-01, S-A-02`
//!    boleh; rentang `S-A-01..10` tidak dihitung, supaya `grep 'STUB S-A-05'` selalu menemukan tempatnya).
//! 2. Setiap ID di komentar `STUB` ada di registri.
//! 3. Setiap file yang memuat `STUB <ID>` disebut di kolom Lokasi baris itu (`{a,b}` diperluas; Lokasi
//!    `sama dengan S-X` memakai Lokasi baris S-X).
//! 4. Setiap file `.rs` di kolom Lokasi ada dan memuat komentar `STUB <ID>` untuk baris itu (kecuali baris
//!    `sama dengan`).
//!
//! Format tabel (M4-D13 a, bootstrap M4): kolom dicari dari baris header `| ID | ... |` berdasarkan namanya (`ID`,
//! `Lokasi kode`, `Kelas`, `Dihapus di`), bukan indeks tetap, dan setiap baris wajib punya jumlah sel sama dengan
//! header. Kolom "Kelas" (kelas guard, E-15 syarat 3) wajib bernilai `D-4`, `diam`, atau `D-4+diam`. Di
//! `docs/stubs.md` kolom itu tepat sebelum "Dihapus di", yang tetap kolom terakhir karena skrip hitung ADR 0003 membaca
//! sel terakhir. Aturan 8 (gerbang >= M4, rencana M4 S14) memakai nilai kolom ini.
//!
//! Kolom "Dihapus di" (aturan E-15 `docs/spec-errata.md`, ADR 0003, handoff-keputusan K8):
//!
//! 5. Setiap baris memuat token milestone `M<n>`, frasa "Saat app" (D-12), atau bentuk permanen E-21
//!    `Permanen (SPEC.md:<n>)` dengan n di [`PERMANEN_SAH`] (73 non-goal Studio/Flow, 74 non-goal modul website, 460
//!    NFR-1; M4-D13 b, rencana M4 S1). Rujukan keputusan `M<n>-D<k>` (mis. `M3-D4`) bukan token milestone; tokennya
//!    sama dengan regex skrip hitung ADR 0003 (`\bM(\d)\b(?!-D)`). Setiap kata `Permanen` (huruf besar, berbatas
//!    kata) wajib berbentuk persis `Permanen (SPEC.md:<n>)` dengan n sah, juga di baris yang sudah punya token
//!    milestone, supaya jangkar permanen yang salah tidak tersembunyi di balik token lain. Baris permanen tidak punya
//!    token milestone, jadi tidak pernah tertahan gerbang aturan 6.
//! 6. Dengan env `KARAT_STUB_GATE=M<n>` (diteruskan `scripts/ci.sh` saat penutupan milestone), tidak ada baris yang
//!    memuat token milestone <= n. Tanpa env (atau kosong) hanya aturan 5.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Kelas guard satu baris (kolom "Kelas", M4-D13 a; definisi di pembukaan `docs/stubs.md` dan ADR 0003 bagian
/// "Registri yang bertahan melewati M4").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kelas {
    /// Fail-closed: 501 D-4, atau error lain yang menolak permintaan tanpa menulis data.
    D4,
    /// Perilaku berbeda tanpa error di luar guard (risiko diterima).
    Diam,
    /// Baris yang memuat keduanya.
    D4Diam,
}

impl Kelas {
    fn parse(cell: &str) -> Option<Self> {
        match cell {
            "D-4" => Some(Self::D4),
            "diam" => Some(Self::Diam),
            "D-4+diam" => Some(Self::D4Diam),
            _ => None,
        }
    }
}

/// Satu baris registri: kolom Lokasi, Kelas, dan "Dihapus di".
struct Row {
    lokasi: String,
    kelas: Kelas,
    dihapus: String,
}

const COL_ID: &str = "ID";
const COL_LOKASI: &str = "Lokasi kode";
const COL_KELAS: &str = "Kelas";
const COL_DIHAPUS: &str = "Dihapus di";

/// Sel satu baris tabel Markdown (`| a | b |` -> `["a", "b"]`), tanpa spasi tepi.
fn split_cells(line: &str) -> Vec<&str> {
    line.trim()
        .trim_start_matches('|')
        .trim_end_matches('|')
        .split(" | ")
        .map(str::trim)
        .collect()
}

/// Indeks kolom registri menurut nama di baris header.
struct Header {
    names: Vec<String>,
    id: usize,
    lokasi: usize,
    kelas: usize,
    dihapus: usize,
}

impl Header {
    fn parse(line: &str) -> Result<Self, String> {
        let names: Vec<String> = split_cells(line).into_iter().map(str::to_owned).collect();
        let col = |name: &str| {
            names
                .iter()
                .position(|n| n == name)
                .ok_or_else(|| format!("header registri tanpa kolom \"{name}\": {names:?}"))
        };
        Ok(Self {
            id: col(COL_ID)?,
            lokasi: col(COL_LOKASI)?,
            kelas: col(COL_KELAS)?,
            dihapus: col(COL_DIHAPUS)?,
            names,
        })
    }
}

/// ID -> baris, dari teks tabel registri: baris header `| ID | ... |` menentukan kolom, baris `| S-` sesudahnya isi.
/// Semua pelanggaran format dikumpulkan.
fn try_parse_registry(text: &str) -> Result<(Header, BTreeMap<String, Row>), Vec<String>> {
    let mut rows = BTreeMap::new();
    let mut errors = Vec::new();
    let mut header: Option<Header> = None;
    for (i, line) in text.lines().enumerate() {
        let no = i + 1;
        if line.starts_with("| ID |") {
            match Header::parse(line) {
                Ok(h) => header = Some(h),
                Err(e) => errors.push(format!("baris {no}: {e}")),
            }
            continue;
        }
        if !line.starts_with("| S-") {
            continue;
        }
        let Some(h) = &header else {
            errors.push(format!(
                "baris {no}: baris registri tanpa header `| ID | ... |` yang sah sebelumnya"
            ));
            continue;
        };
        let cells = split_cells(line);
        let id = cells[0];
        if cells.len() != h.names.len() {
            errors.push(format!(
                "baris {no} ({id}): {} sel, header {} kolom {:?}",
                cells.len(),
                h.names.len(),
                h.names
            ));
            continue;
        }
        let id = cells[h.id];
        if !is_id(id) {
            errors.push(format!("baris {no}: ID tidak valid: {id:?}"));
            continue;
        }
        let Some(kelas) = Kelas::parse(cells[h.kelas]) else {
            errors.push(format!(
                "{id}: kolom \"Kelas\" harus `D-4`, `diam`, atau `D-4+diam` (M4-D13 a), bukan {:?}",
                cells[h.kelas]
            ));
            continue;
        };
        let row = Row {
            lokasi: cells[h.lokasi].to_owned(),
            kelas,
            dihapus: cells[h.dihapus].to_owned(),
        };
        if rows.insert(id.to_owned(), row).is_some() {
            errors.push(format!("{id}: ID ganda"));
        }
    }
    match header {
        Some(h) if errors.is_empty() => Ok((h, rows)),
        Some(_) => Err(errors),
        None => {
            errors.push("tidak ada header registri `| ID | ... |`".to_owned());
            Err(errors)
        }
    }
}

/// [`try_parse_registry`] yang gagal dengan semua pelanggaran format.
fn parse_registry(text: &str) -> BTreeMap<String, Row> {
    match try_parse_registry(text) {
        Ok((_, rows)) => rows,
        Err(errors) => panic!("format registri stub salah:\n{}", errors.join("\n")),
    }
}

fn registry_text() -> String {
    std::fs::read_to_string(root().join("docs/stubs.md")).unwrap()
}

fn registry() -> BTreeMap<String, Row> {
    let rows = parse_registry(&registry_text());
    assert!(!rows.is_empty(), "docs/stubs.md tanpa baris registri");
    rows
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Token milestone di kolom "Dihapus di": `M<digit>` berbatas kata dan tidak diikuti `-D` (padanan regex
/// `\bM(\d)\b(?!-D)` skrip hitung ADR 0003). "M5/M6" dan "M4–M6" memberi dua token; "M3-D4" tidak dihitung.
fn milestone_tokens(cell: &str) -> Vec<u32> {
    let chars: Vec<char> = cell.chars().collect();
    let mut out = Vec::new();
    for i in 0..chars.len() {
        if chars[i] != 'M' || (i > 0 && is_word(chars[i - 1])) {
            continue;
        }
        let Some(d) = chars.get(i + 1).and_then(|c| c.to_digit(10)) else {
            continue;
        };
        let next = chars.get(i + 2).copied();
        if next.is_some_and(is_word) || (next == Some('-') && chars.get(i + 3) == Some(&'D')) {
            continue;
        }
        out.push(d);
    }
    out
}

/// Nomor milestone dari nilai `KARAT_STUB_GATE` (`M3` -> 3); kosong berarti tanpa gerbang.
fn parse_gate(v: &str) -> Result<Option<u32>, String> {
    let v = v.trim();
    if v.is_empty() {
        return Ok(None);
    }
    v.strip_prefix('M')
        .and_then(|n| n.parse::<u32>().ok())
        .map(Some)
        .ok_or_else(|| format!("KARAT_STUB_GATE harus berbentuk M<n>, bukan `{v}`"))
}

/// Baris SPEC yang sah sebagai jangkar `Permanen (SPEC.md:<n>)` (E-21, M4-D13 b): `SPEC.md:73` non-goal Studio dan
/// Flow, `SPEC.md:74` non-goal modul website, `SPEC.md:460` NFR-1 (SQL tidak dirangkai dari input). Isi ketiga baris
/// dikunci [`jangkar_permanen_masih_di_spec`].
const PERMANEN_SAH: [u32; 3] = [73, 74, 460];

/// Bentuk permanen E-21 di kolom "Dihapus di": `(jangkar sah, pelanggaran)`. Setiap kata `Permanen` (berbatas kata)
/// harus diikuti persis ` (SPEC.md:<n>)` dengan n di [`PERMANEN_SAH`]; kata `permanen` huruf kecil adalah prosa dan
/// tidak dihitung.
fn permanen_anchors(cell: &str) -> (Vec<u32>, Vec<String>) {
    const WORD: &str = "Permanen";
    const OPEN: &str = " (SPEC.md:";
    let mut ok = Vec::new();
    let mut bad = Vec::new();
    for (i, _) in cell.match_indices(WORD) {
        let before = cell[..i].chars().next_back();
        let after_word = &cell[i + WORD.len()..];
        if before.is_some_and(is_word) || after_word.chars().next().is_some_and(is_word) {
            continue;
        }
        let shown: String = cell[i..].chars().take(WORD.len() + 16).collect();
        let Some(rest) = after_word.strip_prefix(OPEN) else {
            bad.push(format!("{shown:?} bukan bentuk `Permanen (SPEC.md:<n>)`"));
            continue;
        };
        let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
        if digits.is_empty() || !rest[digits.len()..].starts_with(')') {
            bad.push(format!("{shown:?} bukan bentuk `Permanen (SPEC.md:<n>)`"));
            continue;
        }
        // Nomor baris ditulis kanonis (tanpa nol di depan), sama dengan rujukan `SPEC.md:<n>` lain di registri.
        match digits.parse::<u32>() {
            Ok(n) if PERMANEN_SAH.contains(&n) && !digits.starts_with('0') => ok.push(n),
            _ => bad.push(format!(
                "`Permanen (SPEC.md:{digits})` bukan jangkar E-21 yang sah (hanya SPEC.md:{})",
                PERMANEN_SAH.map(|n| n.to_string()).join("|")
            )),
        }
    }
    (ok, bad)
}

/// Aturan 5 dan 6 untuk semua baris: pesan per baris yang melanggar.
fn check_dihapus(rows: &BTreeMap<String, Row>, gate: Option<u32>) -> Vec<String> {
    let mut errors = Vec::new();
    for (id, row) in rows {
        let toks = milestone_tokens(&row.dihapus);
        let (permanen, permanen_salah) = permanen_anchors(&row.dihapus);
        for e in permanen_salah {
            errors.push(format!(
                "{id}: kolom \"Dihapus di\": {e} (E-21, M4-D13 b): {:?}",
                row.dihapus
            ));
        }
        if toks.is_empty()
            && permanen.is_empty()
            && !row.dihapus.to_lowercase().contains("saat app")
        {
            errors.push(format!(
                "{id}: kolom \"Dihapus di\" tanpa token M<n>, \"Saat app\", atau `Permanen (SPEC.md:73|74|460)` \
                 (E-15, E-21): {:?}",
                row.dihapus
            ));
        }
        if let Some(n) = gate {
            let lewat: Vec<String> = toks
                .iter()
                .filter(|t| **t <= n)
                .map(|t| format!("M{t}"))
                .collect();
            if !lewat.is_empty() {
                errors.push(format!(
                    "{id}: kolom \"Dihapus di\" masih memuat {} padahal KARAT_STUB_GATE=M{n} (E-15, acceptance \
                     milestone M{n}: stub milestone itu wajib sudah dihapus atau dijadwal ulang berjangkar)",
                    lewat.join(", ")
                ));
            }
        }
    }
    errors
}

fn is_id(s: &str) -> bool {
    let mut parts = s.splitn(3, '-');
    let (Some("S"), Some(area), Some(num)) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    !area.is_empty()
        && area.bytes().all(|b| b.is_ascii_uppercase())
        && num.len() == 2
        && num.bytes().all(|b| b.is_ascii_digit())
}

/// ID yang ditandai di satu baris kode: `STUB S-A-01`, `STUB S-A-01, S-A-02` (rentang `..` tidak dihitung).
fn stub_ids(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = line;
    while let Some(i) = rest.find("STUB S-") {
        let mut tail = &rest[i + 5..];
        loop {
            let end = tail
                .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
                .unwrap_or(tail.len());
            let id = &tail[..end];
            if !is_id(id) || tail[end..].starts_with("..") {
                break;
            }
            out.push(id.to_owned());
            match tail[end..].strip_prefix(", ") {
                Some(next) if next.starts_with("S-") => tail = next,
                _ => break,
            }
        }
        rest = &rest[i + 5..];
    }
    out
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.filter_map(Result::ok) {
        let p = e.path();
        if p.is_dir() {
            rust_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

/// ID -> file (relatif ke root repo) yang memuat komentar `STUB <ID>`.
fn code_stubs() -> BTreeMap<String, BTreeSet<String>> {
    let mut files = Vec::new();
    for e in std::fs::read_dir(root().join("crates")).unwrap() {
        rust_files(&e.unwrap().path().join("src"), &mut files);
    }
    let mut out: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for f in files {
        let rel = f
            .strip_prefix(root())
            .unwrap()
            .to_string_lossy()
            .replace("\\", "/");
        let rel = rel.trim_start_matches("./").to_owned();
        for line in std::fs::read_to_string(&f).unwrap().lines() {
            for id in stub_ids(line) {
                out.entry(id).or_default().insert(rel.clone());
            }
        }
    }
    out
}

/// Path di kolom Lokasi (isi backtick sebelum `:`), `{a,b}` diperluas.
fn locations(cell: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for (i, part) in cell.split('`').enumerate() {
        if i % 2 == 0 || !part.starts_with("crates/") {
            continue;
        }
        let path = part.split([':', ' ']).next().unwrap_or("");
        match (path.find('{'), path.find('}')) {
            (Some(a), Some(b)) if a < b => {
                for alt in path[a + 1..b].split(',') {
                    out.insert(format!("{}{}{}", &path[..a], alt, &path[b + 1..]));
                }
            }
            _ => {
                out.insert(path.to_owned());
            }
        }
    }
    out
}

fn resolved_locations(rows: &BTreeMap<String, Row>, id: &str) -> BTreeSet<String> {
    let cell = &rows[id].lokasi;
    match cell.strip_prefix("sama dengan ") {
        Some(rest) => {
            let target: String = rest.chars().take_while(|c| *c != ' ').collect();
            resolved_locations(rows, &target)
        }
        None => locations(cell),
    }
}

#[test]
fn parser_komentar_stub() {
    assert_eq!(stub_ids("// STUB S-HTTP-03: x"), ["S-HTTP-03"]);
    assert_eq!(
        stub_ids("// STUB S-BOOT-11, S-BOOT-12"),
        ["S-BOOT-11", "S-BOOT-12"]
    );
    assert!(stub_ids("//! STUB S-BOOT-01..16: x").is_empty());
    assert_eq!(
        stub_ids("(STUB S-DOC-04) dan STUB S-DOC-07."),
        ["S-DOC-04", "S-DOC-07"]
    );
    assert!(stub_ids("lihat S-QUERY-01").is_empty());
    assert_eq!(
        locations("`crates/a/src/{x,y}.rs` (komentar), `crates/b/src/z.rs:f`, `data/a.json`"),
        BTreeSet::from([
            "crates/a/src/x.rs".to_owned(),
            "crates/a/src/y.rs".to_owned(),
            "crates/b/src/z.rs".to_owned()
        ])
    );
}

#[test]
fn registri_dan_kode_sinkron_dua_arah() {
    let rows = registry();
    let code = code_stubs();
    let mut errors = Vec::new();
    for id in rows.keys() {
        if !code.contains_key(id) {
            errors.push(format!(
                "{id}: tidak ada komentar `STUB {id}` di crates/*/src"
            ));
        }
    }
    for (id, files) in &code {
        if !rows.contains_key(id) {
            errors.push(format!(
                "{id}: komentar STUB di {files:?} tanpa baris docs/stubs.md"
            ));
            continue;
        }
        let allowed = resolved_locations(&rows, id);
        for f in files {
            if !allowed.contains(f) {
                errors.push(format!(
                    "{id}: {f} memuat `STUB {id}` tetapi tidak di kolom Lokasi"
                ));
            }
        }
    }
    for (id, row) in &rows {
        let cell = &row.lokasi;
        if cell.starts_with("sama dengan ") {
            continue;
        }
        for f in locations(cell).iter().filter(|f| f.ends_with(".rs")) {
            if !root().join(f).is_file() {
                errors.push(format!("{id}: Lokasi {f} tidak ada"));
            } else if !code.get(id).is_some_and(|files| files.contains(f)) {
                errors.push(format!("{id}: Lokasi {f} tanpa komentar `STUB {id}`"));
            }
        }
    }
    assert!(
        errors.is_empty(),
        "registri stub tidak sinkron:\n{}",
        errors.join("\n")
    );
}

#[test]
fn parser_token_milestone_dan_gerbang() {
    assert_eq!(
        milestone_tokens("M4 (aksi list Desk; runner M3-D4/DEV-29)"),
        [4]
    );
    assert_eq!(milestone_tokens("M5/M6 (FR-DOC-5, otomasi)"), [5, 6]);
    assert_eq!(milestone_tokens("M4\u{2013}M6 per DocType"), [4, 6]);
    assert_eq!(milestone_tokens("(SPEC: M3)"), [3]);
    assert!(milestone_tokens("FR-DOC-3, SPEC.md:529, KM3, M10, M3_x, M3-D15").is_empty());
    assert!(milestone_tokens("Saat app baru di-port (D-12)").is_empty());
    assert_eq!(parse_gate(""), Ok(None));
    assert_eq!(parse_gate("M3"), Ok(Some(3)));
    assert!(parse_gate("3").is_err());
    assert!(parse_gate("M").is_err());
}

/// Header dan pemisah registri seperti `docs/stubs.md` (untuk registri uji).
const HEADER: &str = "\
| ID | Lokasi kode | Perilaku | Guard | Kelas | Dihapus di |
| --- | --- | --- | --- | --- | --- |
";

/// Format kolom (M4-D13 a): kolom dicari dari header berdasarkan nama, ketiga nilai Kelas diterima, nilai lain, kolom
/// hilang, jumlah sel berbeda, dan baris tanpa header ditolak dengan pesan yang menyebut ID atau baris.
#[test]
fn kolom_kelas_dan_header_registri_uji() {
    let ok = format!(
        "{HEADER}\
| S-TES-01 | `crates/x/src/a.rs` | a | g | D-4 | M5 |
| S-TES-02 | `crates/x/src/b.rs` | b | g | diam | M6 |
| S-TES-03 | `crates/x/src/c.rs` | c | g | D-4+diam | M7 |
"
    );
    let rows = parse_registry(&ok);
    assert_eq!(rows["S-TES-01"].kelas, Kelas::D4);
    assert_eq!(rows["S-TES-02"].kelas, Kelas::Diam);
    assert_eq!(rows["S-TES-03"].kelas, Kelas::D4Diam);
    assert_eq!(rows["S-TES-03"].dihapus, "M7");

    // Urutan kolom lain: tetap dibaca menurut nama, bukan indeks.
    let urutan_lain = "\
| ID | Dihapus di | Kelas | Guard | Lokasi kode |
| --- | --- | --- | --- | --- |
| S-TES-01 | M5 (x) | diam | g | `crates/x/src/a.rs` |
";
    let rows = parse_registry(urutan_lain);
    assert_eq!(rows["S-TES-01"].lokasi, "`crates/x/src/a.rs`");
    assert_eq!(rows["S-TES-01"].kelas, Kelas::Diam);
    assert_eq!(rows["S-TES-01"].dihapus, "M5 (x)");

    for bad in [
        "D4",
        "d-4",
        "Diam",
        "D-4 + diam",
        "diam+D-4",
        "D-4/diam",
        "",
        "M5",
    ] {
        let text = format!("{HEADER}| S-TES-09 | `crates/x/src/a.rs` | a | g | {bad} | M5 |\n");
        let errs = try_parse_registry(&text).err().unwrap_or_default();
        assert_eq!(errs.len(), 1, "{bad:?}: {errs:?}");
        assert!(
            errs[0].starts_with("S-TES-09:")
                && errs[0].contains("\"Kelas\"")
                && errs[0].contains("M4-D13"),
            "{bad:?}: {errs:?}"
        );
    }

    // Header tanpa kolom Kelas (registri lama lima kolom) ditolak.
    let tanpa_kelas = "\
| ID | Lokasi kode | Perilaku | Guard | Dihapus di |
| --- | --- | --- | --- | --- |
| S-TES-01 | `crates/x/src/a.rs` | a | g | M5 |
";
    let errs = try_parse_registry(tanpa_kelas).err().unwrap_or_default();
    assert!(
        errs.iter().any(|e| e.contains("tanpa kolom \"Kelas\"")),
        "{errs:?}"
    );

    // Baris yang lupa diisi sel Kelas (lima sel di bawah header enam kolom) ditolak, bukan dibaca bergeser.
    let kurang_sel = format!("{HEADER}| S-TES-01 | `crates/x/src/a.rs` | a | g | M5 |\n");
    let errs = try_parse_registry(&kurang_sel).err().unwrap_or_default();
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert!(
        errs[0].contains("S-TES-01") && errs[0].contains("5 sel"),
        "{errs:?}"
    );

    // Baris tanpa header, ID tidak sah, dan ID ganda.
    let errs = try_parse_registry("| S-TES-01 | `crates/x/src/a.rs` | a | g | D-4 | M5 |\n")
        .err()
        .unwrap_or_default();
    assert!(errs.iter().any(|e| e.contains("tanpa header")), "{errs:?}");
    let ganda = format!(
        "{HEADER}\
| S-TES-01 | `crates/x/src/a.rs` | a | g | D-4 | M5 |
| S-TES-01 | `crates/x/src/b.rs` | b | g | D-4 | M6 |
| S-tes-2 | `crates/x/src/c.rs` | c | g | D-4 | M6 |
"
    );
    let errs = try_parse_registry(&ganda).err().unwrap_or_default();
    assert_eq!(errs.len(), 2, "{errs:?}");
    assert!(
        errs.iter().any(|e| e.contains("S-TES-01: ID ganda")),
        "{errs:?}"
    );
    assert!(
        errs.iter().any(|e| e.contains("ID tidak valid")),
        "{errs:?}"
    );
}

/// `docs/stubs.md`: kolom "Kelas" ada tepat sebelum "Dihapus di", dan "Dihapus di" kolom terakhir (skrip hitung ADR
/// 0003 membaca sel terakhir); setiap baris lolos format (nilai Kelas diperiksa [`try_parse_registry`]).
#[test]
fn kolom_kelas_registri() {
    let (header, rows) = match try_parse_registry(&registry_text()) {
        Ok(v) => v,
        Err(errors) => panic!("format docs/stubs.md salah:\n{}", errors.join("\n")),
    };
    assert!(!rows.is_empty());
    assert_eq!(
        header.dihapus,
        header.names.len() - 1,
        "\"Dihapus di\" harus kolom terakhir: {:?}",
        header.names
    );
    assert_eq!(
        header.kelas + 1,
        header.dihapus,
        "\"Kelas\" harus tepat sebelum \"Dihapus di\" (M4-D13 a): {:?}",
        header.names
    );
}

/// Registri uji: baris ber-M3 lolos tanpa gerbang, gagal dengan `KARAT_STUB_GATE=M3` (pesan menyebut ID dan E-15),
/// baris tanpa token selalu gagal, rujukan keputusan `M3-D4` dan "Saat app" tidak memicu gerbang.
#[test]
fn gerbang_registri_uji() {
    let text = format!(
        "{HEADER}\
| S-TES-01 | `crates/x/src/a.rs` | a | g | D-4 | M3 (Notification) |
| S-TES-02 | `crates/x/src/b.rs` | b | g | diam | M4 (runner M3-D4/DEV-29) |
| S-TES-03 | `crates/x/src/c.rs` | c | g | D-4+diam | Saat app baru di-port (D-12) |
| S-TES-04 | `crates/x/src/d.rs` | d | g | D-4 | M7; label: penundaan proyek (tepi FR-DOC-3, SPEC.md:529) |
"
    );
    let rows = parse_registry(&text);
    assert_eq!(rows.len(), 4);
    assert_eq!(rows["S-TES-01"].lokasi, "`crates/x/src/a.rs`");
    assert_eq!(rows["S-TES-01"].dihapus, "M3 (Notification)");
    assert!(check_dihapus(&rows, None).is_empty());
    let errs = check_dihapus(&rows, Some(3));
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert!(
        errs[0].starts_with("S-TES-01:") && errs[0].contains("E-15") && errs[0].contains("M3"),
        "{errs:?}"
    );
    let errs = check_dihapus(&rows, Some(4));
    assert_eq!(errs.len(), 2, "{errs:?}");
    let tanpa_token = parse_registry(&format!(
        "{HEADER}| S-TES-05 | `crates/x/src/e.rs` | e | g | D-4 | bila perlu |\n"
    ));
    let errs = check_dihapus(&tanpa_token, None);
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert!(errs[0].starts_with("S-TES-05:"), "{errs:?}");
}

/// Aturan 5 bentuk permanen E-21 (M4-D13 b): `Permanen (SPEC.md:73|74|460)` lolos tanpa token milestone dan tidak
/// pernah tertahan gerbang; jangkar lain, bentuk rusak, atau kata `Permanen` tanpa jangkar gagal, juga bila baris itu
/// punya token milestone. Prosa `permanen` huruf kecil tidak dihitung.
#[test]
fn bentuk_permanen_registri_uji() {
    let lulus = parse_registry(&format!(
        "{HEADER}\
| S-TES-01 | `crates/x/src/a.rs` | a | g | D-4 | Permanen (SPEC.md:74) |
| S-TES-02 | `crates/x/src/b.rs` | b | g | D-4 | Permanen (SPEC.md:73) (non-goal Studio, Flow; E-21) |
| S-TES-03 | `crates/x/src/c.rs` | c | g | D-4 | Permanen (SPEC.md:460) (NFR-1) |
| S-TES-04 | `crates/x/src/d.rs` | d | g | D-4 | M5 (SPEC.md:411); Flow* Permanen (SPEC.md:73) |
| S-TES-05 | `crates/x/src/e.rs` | e | g | D-4 | M6; guard permanen sampai app di-port (Saat app) |
"
    ));
    assert_eq!(
        permanen_anchors(&lulus["S-TES-04"].dihapus),
        (vec![73], vec![])
    );
    assert!(check_dihapus(&lulus, None).is_empty());
    // Baris permanen tidak tertahan gerbang mana pun; S-TES-04/05 tertahan oleh token M5/M6-nya sendiri.
    let errs = check_dihapus(&lulus, Some(6));
    assert_eq!(errs.len(), 2, "{errs:?}");
    assert!(
        errs.iter()
            .all(|e| e.starts_with("S-TES-04:") || e.starts_with("S-TES-05:")),
        "{errs:?}"
    );
    assert_eq!(check_dihapus(&lulus, Some(9)).len(), 2);

    for (bad, pola) in [
        ("Permanen (SPEC.md:75)", "bukan jangkar E-21"),
        ("Permanen (SPEC.md:4600)", "bukan jangkar E-21"),
        ("Permanen (SPEC.md:46)", "bukan jangkar E-21"),
        ("Permanen (SPEC.md:074)", "bukan jangkar E-21"),
        ("M5; Permanen (SPEC.md:336)", "bukan jangkar E-21"),
        ("Permanen", "bukan bentuk"),
        ("Permanen (SPEC.md:)", "bukan bentuk"),
        ("Permanen (SPEC.md:74", "bukan bentuk"),
        ("Permanen (SPEC.md:74a)", "bukan bentuk"),
        ("Permanen SPEC.md:74", "bukan bentuk"),
        ("Permanen (spec.md:74)", "bukan bentuk"),
        ("Permanen(SPEC.md:74)", "bukan bentuk"),
        ("M6, Permanen (lihat E-21)", "bukan bentuk"),
    ] {
        let rows = parse_registry(&format!(
            "{HEADER}| S-TES-09 | `crates/x/src/a.rs` | a | g | D-4 | {bad} |\n"
        ));
        let errs = check_dihapus(&rows, None);
        assert!(
            errs.iter()
                .any(|e| e.starts_with("S-TES-09:") && e.contains(pola) && e.contains("E-21")),
            "{bad:?}: {errs:?}"
        );
    }

    // Tanpa bentuk sah dan tanpa token: pesan aturan 5 menyebut ketiga bentuk.
    let rows = parse_registry(&format!(
        "{HEADER}| S-TES-10 | `crates/x/src/a.rs` | a | g | D-4 | permanen (non-goal) |\n"
    ));
    let errs = check_dihapus(&rows, None);
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert!(
        errs[0].starts_with("S-TES-10:") && errs[0].contains("Permanen (SPEC.md:73|74|460)"),
        "{errs:?}"
    );
    // Kata lain yang memuat "Permanen" bukan kata itu sendiri.
    assert_eq!(permanen_anchors("Permanently M5"), (vec![], vec![]));
    assert_eq!(permanen_anchors("NonPermanen M5"), (vec![], vec![]));
}

/// Jangkar E-21 masih menunjuk isi yang dimaksud di `SPEC.md` (baris 73 Studio/Flow, 74 modul website, 460 NFR-1),
/// supaya penyuntingan SPEC yang menggeser baris tidak diam-diam mengubah arti `Permanen (SPEC.md:<n>)`.
#[test]
fn jangkar_permanen_masih_di_spec() {
    let spec = std::fs::read_to_string(root().join("SPEC.md")).unwrap();
    let lines: Vec<&str> = spec.lines().collect();
    let line = |n: u32| lines.get(n as usize - 1).copied().unwrap_or("");
    for (n, penanda) in [
        (73, &["Studio", "Flow"][..]),
        (74, &["Modul website", "Hanya halaman login"][..]),
        (
            460,
            &["| NFR-1 |", "Tidak ada SQL yang dirangkai dari input"][..],
        ),
    ] {
        assert!(PERMANEN_SAH.contains(&n));
        for p in penanda {
            assert!(
                line(n).contains(p),
                "SPEC.md:{n} tidak lagi memuat {p:?} (jangkar E-21 bergeser?): {:?}",
                line(n)
            );
        }
    }
}

/// Aturan 5 dan 6 terhadap `docs/stubs.md`. Gerbang dari env `KARAT_STUB_GATE` (`scripts/ci.sh`).
#[test]
fn kolom_dihapus_di_dan_gerbang_milestone() {
    let gate = parse_gate(&std::env::var("KARAT_STUB_GATE").unwrap_or_default()).unwrap();
    let errors = check_dihapus(&registry(), gate);
    assert!(
        errors.is_empty(),
        "kolom \"Dihapus di\" docs/stubs.md melanggar E-15:\n{}",
        errors.join("\n")
    );
}
