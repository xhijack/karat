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
//!
//! Aturan E-15 syarat 2-3 (M4-D13 c, rencana M4 S14; tegas bila `KARAT_STUB_GATE` >= M4, selain itu hanya dicetak
//! bila `KARAT_STUB_REPORT=1`, yang diekspor `scripts/ci.sh` di bawah gerbang M4):
//!
//! 7. **Jangkar.** Setiap baris punya jangkar penahan di kolom "Dihapus di": rujukan `SPEC.md:<n>` (juga lanjutan
//!    `` `:<n>` ``, rentang `<a>-<b>` dan daftar `<a>/<b>`) di rentang sah [`SPEC_SAH`], atau D-12
//!    `docs/m1/decisions.md:23`; atau ID-nya terdaftar di tabel ADR 0003 "Pengecualian biaya bernama". Setiap rujukan
//!    SPEC di baris yang bukan pengecualian wajib jatuh di rentang sah (rentang `<a>-<b>`: kedua ujungnya), dan setiap
//!    rujukan `docs/m1/decisions.md:<n>` wajib n = 23. Tabel pengecualian sinkron dua arah dengan frasa "pengecualian
//!    biaya bernama" di kolom "Dihapus di", dan setiap ID tabel itu (juga tabel "Registri yang bertahan melewati M4")
//!    ada di registri atau bertanda dihapus (temuan review G2 A-3).
//!
//!    **7b. Jangkar sadar milestone** (M5-D19 a, plan M5 S24; tegas sejak gerbang >= M5). Setiap baris rentang sah
//!    diberi milestone butir ([`MILESTONE_BUTIR`]: FR bertanda `(M5)`/`(M6)`, baris tabel controller `| M5 |`/`| M6 |`,
//!    bagian milestone, daftar "Ditunda ke M7"; non-goal E-21 dan NFR-1 permanen; kepala bagian/tabel tanpa butir).
//!    Di gerbang n, rujukan `SPEC.md:<a>[-<b>]` hanya sah bila setiap butir yang dicakupnya bermilestone > n atau
//!    permanen, jadi "M6 (`SPEC.md:411`)" gagal di M5 dan rentang `SPEC.md:404-412` (memuat `| M5 |` dan `| M4 |`)
//!    juga gagal; rujukan yang hanya mencakup kepala tanpa butir tidak sah. D-12 tidak terpengaruh. Baris
//!    pengecualian biaya bernama tetap dibebaskan dari pemeriksaan rujukan seperti aturan 7.
//! 8. **Kelas guard.** Kolom "Kelas" bernilai `D-4`, `diam`, atau `D-4+diam` (selalu tegas lewat
//!    [`try_parse_registry`]); baris berkelas `diam` tidak boleh menyebut jawaban `D-4` di kolom Perilaku atau Guard
//!    (kelas yang benar `D-4+diam`).
//! 9. **Tanpa "dinilai".** Tidak ada sel baris registri yang memuat kata `dinilai` (keputusan port, deviasi, atau
//!    pengecualian sudah diambil).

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

/// Satu baris registri: kolom Lokasi, Kelas, dan "Dihapus di", isi kolom Perilaku dan Guard (aturan 8), dan semua
/// sel (aturan 9).
struct Row {
    lokasi: String,
    kelas: Kelas,
    dihapus: String,
    perilaku_guard: String,
    sel: Vec<String>,
}

const COL_ID: &str = "ID";
const COL_LOKASI: &str = "Lokasi kode";
const COL_KELAS: &str = "Kelas";
const COL_DIHAPUS: &str = "Dihapus di";
const COL_PERILAKU: &str = "Perilaku";
const COL_GUARD: &str = "Guard";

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
    /// Kolom Perilaku dan Guard (opsional di registri uji; aturan 8).
    perilaku_guard: Vec<usize>,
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
            perilaku_guard: [COL_PERILAKU, COL_GUARD]
                .iter()
                .filter_map(|c| names.iter().position(|n| n == c))
                .collect(),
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
            perilaku_guard: h
                .perilaku_guard
                .iter()
                .map(|&i| cells[i])
                .collect::<Vec<_>>()
                .join(" | "),
            sel: cells.iter().map(|c| (*c).to_owned()).collect(),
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

// ---------------------------------------------------------------------------------------------------------------
// Aturan 7-9 (E-15 syarat 2-3, M4-D13 c, rencana M4 S14).

/// Rentang baris `SPEC.md` yang sah sebagai jangkar penahan (aturan 7; E-15 syarat 2, E-21, M4-D13 c), dengan alasan
/// dan penanda isi per baris yang dikunci [`rentang_spec_masih_memuat_penandanya`].
struct Rentang {
    dari: u32,
    sampai: u32,
    alasan: &'static str,
    penanda: &'static [(u32, &'static str)],
}

/// Rentang sah, ditulis eksplisit (M4-D13 c): D9/Q1, non-goal E-21, daftar "Ditunda ke M7", FR-AUTH-6/7 (M5), FR
/// Desk bertanda (M5)/(M6), bagian JOBS (M5/M6), bagian SDK dan CLI (M6/M5), tabel controller kecuali baris M4
/// (`:410` File), NFR-1 (E-21), dan bagian milestone M5-M7. Baris `:410` (controller M4) dan FR <= M4 tidak sah.
const SPEC_SAH: &[Rentang] = &[
    Rentang {
        dari: 34,
        sampai: 34,
        alasan: "D9 Server Script",
        penanda: &[(34, "| D9 | Server Script")],
    },
    Rentang {
        dari: 45,
        sampai: 45,
        alasan: "Q1 runtime Server Script (spike M6)",
        penanda: &[(45, "| Q1 | Runtime Server Script")],
    },
    Rentang {
        dari: 73,
        sampai: 74,
        alasan: "non-goal Studio/Flow dan modul website (E-21)",
        penanda: &[(73, "Studio"), (73, "Flow"), (74, "Modul website")],
    },
    Rentang {
        dari: 77,
        sampai: 83,
        alasan: "Ditunda ke M7",
        penanda: &[
            (77, "Ditunda ke M7"),
            (80, "Terjemahan"),
            (81, "OAuth provider"),
            (82, "Rename"),
            (83, "Virtual DocType"),
        ],
    },
    Rentang {
        dari: 329,
        sampai: 330,
        alasan: "FR-AUTH-6/7 (M5)",
        penanda: &[
            (320, "FR-AUTH-6 dan 7 di M5"),
            (329, "**FR-AUTH-6**"),
            (330, "**FR-AUTH-7**"),
        ],
    },
    Rentang {
        dari: 355,
        sampai: 361,
        alasan: "FR-DESK-7..13 (M5/M6)",
        penanda: &[
            (355, "**FR-DESK-7**"),
            (355, "(M5)"),
            (356, "(M5)"),
            (357, "(M5)"),
            (358, "(M6)"),
            (359, "(M6)"),
            (360, "(M6)"),
            (361, "**FR-DESK-13**"),
            (361, "(M6)"),
        ],
    },
    Rentang {
        dari: 363,
        sampai: 370,
        alasan: "JOBS (M5, FR-JOB-4 M6)",
        penanda: &[
            (363, "### JOBS"),
            (363, "(M5, FR-JOB-4 di M6)"),
            (367, "**FR-JOB-1**"),
            (370, "**FR-JOB-4**"),
        ],
    },
    Rentang {
        dari: 381,
        sampai: 402,
        alasan: "SDK dan CLI (M6, FR-CLI-5/9/10 M5)",
        penanda: &[
            (381, "### SDK dan CLI (M6"),
            (383, "**FR-SDK-1**"),
            (402, "**FR-CLI-15**"),
        ],
    },
    Rentang {
        dari: 404,
        sampai: 409,
        alasan: "tabel controller inti (kepala)",
        penanda: &[
            (404, "### Controller inti yang di-port"),
            (410, "| M4 | File |"),
        ],
    },
    Rentang {
        dari: 411,
        sampai: 412,
        alasan: "tabel controller inti M5/M6",
        penanda: &[(411, "| M5 | User"), (412, "| M6 | DocType")],
    },
    Rentang {
        dari: 460,
        sampai: 460,
        alasan: "NFR-1 (E-21)",
        penanda: &[(460, "| NFR-1 |")],
    },
    Rentang {
        dari: 552,
        sampai: 580,
        alasan: "milestone M5-M7",
        penanda: &[
            (552, "### M5:"),
            (564, "### M6:"),
            (577, "### M7: hardening"),
            (581, "## Strategi testing"),
        ],
    },
];

/// D-12 (`docs/m1/decisions.md:23`, hook app di luar frappe dan karat_fixtures): satu-satunya baris dokumen keputusan
/// yang sah sebagai jangkar.
const D12: &str = "docs/m1/decisions.md:";
const D12_BARIS: u32 = 23;

/// Rentang sah yang memuat baris `n`, bila ada.
fn rentang_sah(n: u32) -> Option<&'static Rentang> {
    SPEC_SAH.iter().find(|r| (r.dari..=r.sampai).contains(&n))
}

/// Milestone butir satu baris `SPEC.md` (aturan 7b, M5-D19 a).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Butir {
    /// Butir yang dikerjakan di milestone ini (FR, baris tabel controller, bagian milestone).
    Milestone(u32),
    /// Jangkar permanen E-21 (non-goal `:73`/`:74`, NFR-1 `:460`): sah di gerbang mana pun.
    Permanen,
    /// Kepala bagian/tabel atau baris kosong: tidak menahan apa pun sendiri.
    Kepala,
}

/// Milestone butir per baris rentang sah (M5-D19 a, `docs/m5/plan.md` bagian 2), ditambah `:410` (baris tabel
/// controller M4, di luar rentang sah tetapi bisa tercakup rentang `:404-412`). Isi baris dikunci
/// [`milestone_butir_sesuai_spec`]. Urutan: rentang tidak tumpang tindih, naik.
const MILESTONE_BUTIR: &[(u32, u32, Butir)] = &[
    // D9 Server Script dan Q1 runtime Server Script: spike M6 (`SPEC.md:45`).
    (34, 34, Butir::Milestone(6)),
    (45, 45, Butir::Milestone(6)),
    // Non-goal Studio/Flow dan modul website (E-21).
    (73, 74, Butir::Permanen),
    // "Ditunda ke M7, bukan ditolak" beserta daftarnya.
    (77, 83, Butir::Milestone(7)),
    // FR-AUTH-6/7 (judul bagian `:320` "FR-AUTH-6 dan 7 di M5").
    (329, 330, Butir::Milestone(5)),
    // FR-DESK-7..9 (M5), FR-DESK-10..13 (M6).
    (355, 357, Butir::Milestone(5)),
    (358, 361, Butir::Milestone(6)),
    // JOBS: judul, acuan, FR-JOB-1..3 (M5); FR-JOB-4 (M6).
    (363, 369, Butir::Milestone(5)),
    (370, 370, Butir::Milestone(6)),
    // SDK dan CLI: M6, kecuali FR-CLI-1 (ditarik ke M5 lewat U7), FR-CLI-5, 9, 10 (M5). Judul `:381` "(M6, kecuali
    // `karat serve` di M0, serta FR-CLI-5, 9, dan 10 di M5)" menurut milestone terkecil butir yang masih dikerjakan,
    // seperti judul JOBS `:363` (K-M5-77, review G4 G4A-6): M5 (`karat serve` M0 bagian dari FR-CLI-1 yang ditarik ke M5
    // lewat U7; M0 dan M5 sama-sama <= gerbang 7b, jadi putusannya sama).
    (381, 381, Butir::Milestone(5)),
    (382, 387, Butir::Milestone(6)),
    (388, 388, Butir::Milestone(5)),
    (389, 391, Butir::Milestone(6)),
    (392, 392, Butir::Milestone(5)),
    (393, 395, Butir::Milestone(6)),
    (396, 397, Butir::Milestone(5)),
    (398, 402, Butir::Milestone(6)),
    // Tabel controller inti: kepala, baris M4 (File), M5, M6.
    (404, 409, Butir::Kepala),
    (410, 410, Butir::Milestone(4)),
    (411, 411, Butir::Milestone(5)),
    (412, 412, Butir::Milestone(6)),
    // NFR-1 (E-21).
    (460, 460, Butir::Permanen),
    // Bagian milestone M5, M6, M7.
    (552, 563, Butir::Milestone(5)),
    (564, 576, Butir::Milestone(6)),
    (577, 580, Butir::Milestone(7)),
];

/// Milestone butir baris `n`; baris di luar tabel (mis. baris kosong di antara dua rentang sah yang dicakup satu
/// rujukan rentang) dianggap kepala.
fn butir(n: u32) -> Butir {
    MILESTONE_BUTIR
        .iter()
        .find(|(a, b, _)| (*a..=*b).contains(&n))
        .map_or(Butir::Kepala, |(_, _, m)| *m)
}

/// Milestone rujukan (aturan 7b): milestone terkecil butir yang dicakupnya; `Permanen` bila semua butirnya permanen;
/// `Kepala` bila tidak mencakup butir apa pun.
fn butir_rujukan(r: RujukanSpec) -> Butir {
    let mut out = Butir::Kepala;
    for n in r.dari..=r.sampai {
        out = match (out, butir(n)) {
            (Butir::Milestone(a), Butir::Milestone(b)) => Butir::Milestone(a.min(b)),
            (_, Butir::Milestone(b)) => Butir::Milestone(b),
            (Butir::Kepala, Butir::Permanen) => Butir::Permanen,
            (o, _) => o,
        };
    }
    out
}

/// Gerbang mulai aturan 7b (M5-D19 a: "sejak gerbang >= M5").
const GERBANG_7B: u32 = 5;

/// Pelanggaran aturan 7b untuk satu rujukan di gerbang `n`, bila ada.
fn langgar_7b(r: RujukanSpec, gate: Option<u32>) -> Option<String> {
    let n = gate.filter(|n| *n >= GERBANG_7B)?;
    match butir_rujukan(r) {
        Butir::Permanen => None,
        Butir::Milestone(m) if m > n => None,
        Butir::Milestone(m) => {
            let contoh = (r.dari..=r.sampai)
                .find(|i| butir(*i) == Butir::Milestone(m))
                .unwrap_or(r.dari);
            Some(format!(
                "`{}` mencakup butir milestone M{m} (`SPEC.md:{contoh}`) <= gerbang M{n}; jangkar penahan wajib \
                 berbutir milestone > M{n} (M5-D19 a)",
                tampil(r)
            ))
        }
        Butir::Kepala => Some(format!(
            "`{}` hanya mencakup kepala bagian/tabel tanpa butir milestone (M5-D19 a)",
            tampil(r)
        )),
    }
}

/// Satu rujukan baris SPEC di kolom "Dihapus di": `SPEC.md:<a>`, `SPEC.md:<a>-<b>`, atau lanjutan `` `:<a>` ``.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct RujukanSpec {
    dari: u32,
    sampai: u32,
}

/// Angka di awal `s` dan sisanya.
fn angka_awal(s: &str) -> Option<(u32, &str)> {
    let n = s.bytes().take_while(u8::is_ascii_digit).count();
    let v = s[..n].parse().ok()?;
    Some((v, &s[n..]))
}

/// Rujukan SPEC dan D-12 di satu sel: `(spec, d12)`. `SPEC.md:542/548` memberi dua rujukan; `SPEC.md:367-369` satu
/// rentang; `` `:412` `` (lanjutan sesudah rujukan SPEC di sel yang sama) satu rujukan.
fn rujukan(cell: &str) -> (Vec<RujukanSpec>, Vec<u32>) {
    let mut spec = Vec::new();
    let mut d12 = Vec::new();
    let ambil = |mut rest: &str, out: &mut Vec<RujukanSpec>| {
        while let Some((a, sisa)) = angka_awal(rest) {
            let (b, sisa) = match sisa.strip_prefix('-').and_then(angka_awal) {
                Some((b, s2)) => (b, s2),
                None => (a, sisa),
            };
            out.push(RujukanSpec { dari: a, sampai: b });
            match sisa.strip_prefix('/') {
                Some(s2) => rest = s2,
                None => break,
            }
        }
    };
    for (i, _) in cell.match_indices("SPEC.md:") {
        ambil(&cell[i + "SPEC.md:".len()..], &mut spec);
    }
    if !spec.is_empty() {
        for (i, _) in cell.match_indices("`:") {
            ambil(&cell[i + 2..], &mut spec);
        }
    }
    for (i, _) in cell.match_indices(D12) {
        if let Some((n, _)) = angka_awal(&cell[i + D12.len()..]) {
            d12.push(n);
        }
    }
    (spec, d12)
}

/// Rujukan SPEC sah bila kedua ujungnya di rentang sah (`:404-412` sah walau melewati `:410`; `:410` sendiri tidak).
fn rujukan_sah(r: RujukanSpec) -> bool {
    r.dari <= r.sampai && rentang_sah(r.dari).is_some() && rentang_sah(r.sampai).is_some()
}

fn tampil(r: RujukanSpec) -> String {
    if r.dari == r.sampai {
        format!("SPEC.md:{}", r.dari)
    } else {
        format!("SPEC.md:{}-{}", r.dari, r.sampai)
    }
}

/// Tabel ADR 0003 yang diurai aturan 7.
struct Adr {
    /// Bagian "Pengecualian biaya bernama": ID -> isi baris.
    pengecualian: BTreeMap<String, String>,
    /// Bagian "Registri yang bertahan melewati M4": ID -> isi baris.
    bertahan: BTreeMap<String, String>,
}

/// Baris `| S-... |` di bagian `## <judul>` (sampai `## ` berikutnya) teks ADR: ID (sel pertama) -> baris.
fn tabel_bagian(text: &str, judul: &str) -> Result<BTreeMap<String, String>, Vec<String>> {
    let mut out = BTreeMap::new();
    let mut errors = Vec::new();
    let mut di_bagian = false;
    let mut ketemu = false;
    for line in text.lines() {
        if let Some(h) = line.strip_prefix("## ") {
            di_bagian = h.trim() == judul;
            ketemu |= di_bagian;
            continue;
        }
        if !di_bagian || !line.starts_with("| S-") {
            continue;
        }
        let id = split_cells(line)[0];
        if !is_id(id) {
            errors.push(format!(
                "ADR 0003 \"{judul}\": sel pertama harus satu ID stub, bukan {id:?}"
            ));
        } else if out.insert(id.to_owned(), line.to_owned()).is_some() {
            errors.push(format!("ADR 0003 \"{judul}\": {id} ganda"));
        }
    }
    if !ketemu {
        errors.push(format!("ADR 0003 tanpa bagian \"## {judul}\""));
    }
    if errors.is_empty() {
        Ok(out)
    } else {
        Err(errors)
    }
}

const ADR_PENGECUALIAN: &str = "Pengecualian biaya bernama";
const ADR_BERTAHAN: &str = "Registri yang bertahan melewati M4";

fn parse_adr(text: &str) -> Result<Adr, Vec<String>> {
    let p = tabel_bagian(text, ADR_PENGECUALIAN);
    let b = tabel_bagian(text, ADR_BERTAHAN);
    match (p, b) {
        (Ok(pengecualian), Ok(bertahan)) => Ok(Adr {
            pengecualian,
            bertahan,
        }),
        (p, b) => Err(p.err().into_iter().chain(b.err()).flatten().collect()),
    }
}

/// Frasa di kolom "Dihapus di" yang menandai pengecualian biaya bernama (harus sinkron dengan tabel ADR 0003).
const FRASA_PENGECUALIAN: &str = "pengecualian biaya bernama";

/// Baris tabel ADR yang ID-nya sudah tidak ada di registri wajib bertanda status dihapus (A-3).
fn bertanda_dihapus(line: &str) -> bool {
    line.to_lowercase().contains("baris dihapus")
}

/// Aturan 7 (dan 7b di gerbang >= M5) untuk semua baris dan kedua tabel ADR 0003: pesan per pelanggaran.
fn check_jangkar(rows: &BTreeMap<String, Row>, adr: &Adr, gate: Option<u32>) -> Vec<String> {
    let mut errors = Vec::new();
    for (id, row) in rows {
        let pengecualian = adr.pengecualian.contains_key(id);
        let (spec, d12) = rujukan(&row.dihapus);
        if !pengecualian {
            for r in spec.iter().copied().filter(|r| !rujukan_sah(*r)) {
                errors.push(format!(
                    "{id}: aturan 7: `{}` di kolom \"Dihapus di\" di luar rentang jangkar sah (E-15 syarat 2, \
                     M4-D13 c: D9/Q1, E-21, Ditunda ke M7, FR M5/M6/M7, tabel controller M5/M6, milestone M5-M7)",
                    tampil(r)
                ));
            }
            for r in spec.iter().copied().filter(|r| rujukan_sah(*r)) {
                if let Some(e) = langgar_7b(r, gate) {
                    errors.push(format!("{id}: aturan 7b: {e}"));
                }
            }
        }
        for n in d12.iter().filter(|n| **n != D12_BARIS) {
            errors.push(format!(
                "{id}: aturan 7: `{D12}{n}` bukan jangkar D-12 (hanya `{D12}{D12_BARIS}`)"
            ));
        }
        let berjangkar = spec
            .iter()
            .copied()
            .any(|r| rujukan_sah(r) && langgar_7b(r, gate).is_none())
            || d12.contains(&D12_BARIS);
        // Rujukan yang hanya gugur karena aturan 7b sudah dilaporkan di atas; satu pesan per sebab.
        let gugur_7b = spec
            .iter()
            .any(|r| rujukan_sah(*r) && langgar_7b(*r, gate).is_some());
        if !berjangkar && !pengecualian && !gugur_7b {
            errors.push(format!(
                "{id}: aturan 7: kolom \"Dihapus di\" tanpa jangkar `SPEC.md:<n>` sah atau `{D12}{D12_BARIS}`, dan \
                 tidak terdaftar di tabel ADR 0003 \"{ADR_PENGECUALIAN}\" (E-15 syarat 2): {:?}",
                row.dihapus
            ));
        }
        let frasa = row.dihapus.to_lowercase().contains(FRASA_PENGECUALIAN);
        if frasa && !pengecualian {
            errors.push(format!(
                "{id}: aturan 7: kolom \"Dihapus di\" menyebut \"{FRASA_PENGECUALIAN}\" tetapi ID tidak ada di \
                 tabel ADR 0003 \"{ADR_PENGECUALIAN}\""
            ));
        }
        if pengecualian && !frasa {
            errors.push(format!(
                "{id}: aturan 7: terdaftar di tabel ADR 0003 \"{ADR_PENGECUALIAN}\" tetapi kolom \"Dihapus di\" \
                 tidak menyebut \"{FRASA_PENGECUALIAN}\""
            ));
        }
    }
    for (judul, tabel) in [
        (ADR_PENGECUALIAN, &adr.pengecualian),
        (ADR_BERTAHAN, &adr.bertahan),
    ] {
        for (id, line) in tabel {
            if !rows.contains_key(id) && !bertanda_dihapus(line) {
                errors.push(format!(
                    "{id}: aturan 7: ada di tabel ADR 0003 \"{judul}\" tetapi tidak ada di docs/stubs.md dan tidak \
                     bertanda \"baris dihapus\" (temuan review G2 A-3)"
                ));
            }
        }
    }
    errors
}

/// `D-4` sebagai kata (bukan bagian `D-40`, `S-D-4x`, atau `M4-D13`) di teks.
fn sebut_d4(text: &str) -> bool {
    text.match_indices("D-4").any(|(i, _)| {
        let before = text[..i].chars().next_back();
        let after = text[i + 3..].chars().next();
        !before.is_some_and(|c| is_word(c) || c == '-')
            && !after.is_some_and(|c| c.is_ascii_digit())
    })
}

/// Aturan 8: baris `diam` yang menyebut D-4 di Perilaku atau Guard (nilai Kelas sendiri ditegakkan saat parse).
fn check_kelas(rows: &BTreeMap<String, Row>) -> Vec<String> {
    rows.iter()
        .filter(|(_, row)| row.kelas == Kelas::Diam && sebut_d4(&row.perilaku_guard))
        .map(|(id, _)| {
            format!(
                "{id}: aturan 8: kelas `diam` tetapi kolom Perilaku/Guard menyebut D-4 (kelasnya `D-4+diam`, \
                 E-15 syarat 3)"
            )
        })
        .collect()
}

/// Aturan 9: kata `dinilai` (huruf apa pun, berbatas kata) di sel mana pun.
fn check_dinilai(rows: &BTreeMap<String, Row>) -> Vec<String> {
    let mut errors = Vec::new();
    for (id, row) in rows {
        for cell in &row.sel {
            let lower = cell.to_lowercase();
            let ada = lower.match_indices("dinilai").any(|(i, w)| {
                !lower[..i].chars().next_back().is_some_and(is_word)
                    && !lower[i + w.len()..].chars().next().is_some_and(is_word)
            });
            if ada {
                errors.push(format!(
                    "{id}: aturan 9: sel memuat \"dinilai\" (keputusan M4 belum diambil): {:?}",
                    cell.chars().take(160).collect::<String>()
                ));
                break;
            }
        }
    }
    errors
}

/// Aturan 7-9 sekaligus (7b bila gerbang >= M5), urut per aturan.
fn check_e15(rows: &BTreeMap<String, Row>, adr: &Adr, gate: Option<u32>) -> Vec<String> {
    let mut errors = check_jangkar(rows, adr, gate);
    errors.extend(check_kelas(rows));
    errors.extend(check_dinilai(rows));
    errors
}

fn adr_text() -> String {
    std::fs::read_to_string(root().join("docs/adr/0003-stub-m1-melewati-m4.md")).unwrap()
}

/// Mode aturan 7-9: tegas bila gerbang >= M4; laporan bila `KARAT_STUB_REPORT=1`; selain itu tidak dijalankan.
#[derive(Debug, PartialEq, Eq)]
enum ModeE15 {
    Tegas,
    Laporan,
    Mati,
}

fn mode_e15(gate: Option<u32>, report: &str) -> ModeE15 {
    if gate.is_some_and(|n| n >= 4) {
        ModeE15::Tegas
    } else if report.trim() == "1" {
        ModeE15::Laporan
    } else {
        ModeE15::Mati
    }
}

/// Ringkasan registri untuk laporan: jumlah baris per kelas dan per bentuk jangkar.
fn ringkasan(rows: &BTreeMap<String, Row>, adr: &Adr) -> String {
    let kelas = |k: Kelas| rows.values().filter(|r| r.kelas == k).count();
    let diam: Vec<&str> = rows
        .iter()
        .filter(|(_, r)| r.kelas != Kelas::D4)
        .map(|(id, _)| id.as_str())
        .collect();
    let pengecualian: Vec<&str> = rows
        .keys()
        .filter(|id| adr.pengecualian.contains_key(*id))
        .map(String::as_str)
        .collect();
    format!(
        "registri {} baris; kelas D-4 {}, diam {}, D-4+diam {}; risiko diterima (diam, D-4+diam): {}; pengecualian \
         biaya bernama ({}): {}",
        rows.len(),
        kelas(Kelas::D4),
        kelas(Kelas::Diam),
        kelas(Kelas::D4Diam),
        diam.join(", "),
        pengecualian.len(),
        pengecualian.join(", ")
    )
}

/// Aturan 7-9 terhadap `docs/stubs.md` dan ADR 0003 (M4-D13 c). Tegas dengan `KARAT_STUB_GATE` >= M4; laporan
/// (`KARAT_STUB_REPORT=1`) dicetak langsung ke stderr proses (tidak ditangkap libtest) supaya terlihat di log CI.
#[test]
fn aturan_7_8_9_registri() {
    use std::io::Write;
    let gate = parse_gate(&std::env::var("KARAT_STUB_GATE").unwrap_or_default()).unwrap();
    let mode = mode_e15(
        gate,
        &std::env::var("KARAT_STUB_REPORT").unwrap_or_default(),
    );
    let rows = registry();
    let adr = match parse_adr(&adr_text()) {
        Ok(a) => a,
        Err(e) => panic!("tabel ADR 0003 tidak bisa diurai:\n{}", e.join("\n")),
    };
    let errors = check_e15(&rows, &adr, gate);
    match mode {
        ModeE15::Tegas => assert!(
            errors.is_empty(),
            "registri stub melanggar aturan 7-9 (E-15 syarat 2-3, gerbang {gate:?}):\n{}",
            errors.join("\n")
        ),
        ModeE15::Laporan => {
            let mut err = std::io::stderr().lock();
            let _ = writeln!(
                err,
                "stub_registry aturan 7-9 (KARAT_STUB_REPORT=1, laporan): {} pelanggaran; {}",
                errors.len(),
                ringkasan(&rows, &adr)
            );
            for e in &errors {
                let _ = writeln!(err, "  {e}");
            }
        }
        ModeE15::Mati => {}
    }
}

/// Isi baris rentang sah [`SPEC_SAH`] masih memuat penandanya, supaya penyuntingan SPEC yang menggeser baris tidak
/// diam-diam mengubah arti jangkar (M4-D13 c). Rentang tidak tumpang tindih dan `:410` (controller M4) tidak sah.
#[test]
fn rentang_spec_masih_memuat_penandanya() {
    let spec = std::fs::read_to_string(root().join("SPEC.md")).unwrap();
    let lines: Vec<&str> = spec.lines().collect();
    let line = |n: u32| lines.get(n as usize - 1).copied().unwrap_or("");
    for r in SPEC_SAH {
        assert!(r.dari <= r.sampai, "{}", r.alasan);
        for (n, p) in r.penanda {
            assert!(
                line(*n).contains(p),
                "SPEC.md:{n} ({}) tidak lagi memuat {p:?}: {:?}",
                r.alasan,
                line(*n)
            );
        }
    }
    for w in SPEC_SAH.windows(2) {
        assert!(w[0].sampai < w[1].dari, "rentang tumpang tindih");
    }
    for n in PERMANEN_SAH {
        assert!(rentang_sah(n).is_some(), "jangkar E-21 SPEC.md:{n}");
    }
    for n in [36, 285, 298, 305, 336, 349, 352, 354, 410, 529, 542, 548] {
        assert!(rentang_sah(n).is_none(), "SPEC.md:{n} bukan jangkar > M4");
    }
    // D-12 masih di baris 23 dokumen keputusan M1.
    let m1 = std::fs::read_to_string(root().join("docs/m1/decisions.md")).unwrap();
    let d12 = m1.lines().nth(D12_BARIS as usize - 1).unwrap_or("");
    assert!(
        d12.contains("D-12"),
        "docs/m1/decisions.md:23 bukan D-12: {d12:?}"
    );
}

/// Tabel milestone butir aturan 7b (M5-D19 a) mencakup setiap baris rentang sah, tidak tumpang tindih, dan cocok dengan
/// penanda milestone di `SPEC.md`: FR bertanda `(M5)`/`(M6)`, sel tabel controller `| M<n> |`, judul bagian milestone,
/// dan pengecualian per baris bagian SDK dan CLI (FR-CLI-1 lewat U7, FR-CLI-5/9/10).
#[test]
fn milestone_butir_sesuai_spec() {
    let spec = std::fs::read_to_string(root().join("SPEC.md")).unwrap();
    let lines: Vec<&str> = spec.lines().collect();
    let line = |n: u32| lines.get(n as usize - 1).copied().unwrap_or("");
    for w in MILESTONE_BUTIR.windows(2) {
        assert!(
            w[0].0 <= w[0].1 && w[0].1 < w[1].0,
            "tabel butir tumpang tindih: {w:?}"
        );
    }
    for r in SPEC_SAH {
        for n in r.dari..=r.sampai {
            assert!(
                MILESTONE_BUTIR
                    .iter()
                    .any(|(a, b, _)| (*a..=*b).contains(&n)),
                "SPEC.md:{n} ({}) tanpa milestone butir aturan 7b",
                r.alasan
            );
        }
    }
    // Penanda eksplisit per baris kunci.
    for (n, p, m) in [
        (34, "| D9 | Server Script", Butir::Milestone(6)),
        (45, "Spike dilakukan di M6", Butir::Milestone(6)),
        (73, "Studio", Butir::Permanen),
        (74, "Modul website", Butir::Permanen),
        (77, "Ditunda ke M7", Butir::Milestone(7)),
        (80, "Terjemahan", Butir::Milestone(7)),
        (329, "**FR-AUTH-6**", Butir::Milestone(5)),
        (330, "**FR-AUTH-7**", Butir::Milestone(5)),
        (363, "(M5, FR-JOB-4 di M6)", Butir::Milestone(5)),
        (367, "**FR-JOB-1**", Butir::Milestone(5)),
        (369, "**FR-JOB-3**", Butir::Milestone(5)),
        (370, "**FR-JOB-4**", Butir::Milestone(6)),
        (381, "FR-CLI-5, 9, dan 10 di M5", Butir::Milestone(5)),
        (383, "**FR-SDK-1**", Butir::Milestone(6)),
        (388, "**FR-CLI-1**", Butir::Milestone(5)),
        (389, "**FR-CLI-2**", Butir::Milestone(6)),
        (392, "**FR-CLI-5**", Butir::Milestone(5)),
        (396, "**FR-CLI-9**", Butir::Milestone(5)),
        (397, "**FR-CLI-10**", Butir::Milestone(5)),
        (398, "**FR-CLI-11**", Butir::Milestone(6)),
        (402, "**FR-CLI-15**", Butir::Milestone(6)),
        (404, "### Controller inti yang di-port", Butir::Kepala),
        (410, "| M4 | File |", Butir::Milestone(4)),
        (411, "| M5 | User", Butir::Milestone(5)),
        (412, "| M6 | DocType", Butir::Milestone(6)),
        (460, "| NFR-1 |", Butir::Permanen),
        (552, "### M5:", Butir::Milestone(5)),
        (564, "### M6:", Butir::Milestone(6)),
        (577, "### M7: hardening", Butir::Milestone(7)),
    ] {
        assert!(
            line(n).contains(p),
            "SPEC.md:{n} tidak lagi memuat {p:?}: {:?}",
            line(n)
        );
        assert_eq!(butir(n), m, "SPEC.md:{n}");
    }
    // Setiap FR bertanda `(M<n>)` dan setiap FR bagian SDK/CLI tanpa tanda (M6 menurut judul `:381`) di rentang sah.
    for r in SPEC_SAH {
        for n in r.dari..=r.sampai {
            let l = line(n);
            for m in 5..=7 {
                if l.contains(&format!("(M{m})")) || l.starts_with(&format!("| M{m} |")) {
                    assert_eq!(butir(n), Butir::Milestone(m), "SPEC.md:{n}: {l:?}");
                }
            }
            if (383..=402).contains(&n) && l.starts_with("- **FR-") && !l.contains("(M5)") {
                let ditarik = n == 388 || n == 396 || n == 397;
                let m = if ditarik { 5 } else { 6 };
                assert_eq!(butir(n), Butir::Milestone(m), "SPEC.md:{n}: {l:?}");
            }
        }
    }
}

/// Aturan 7b terhadap registri uji (M5-D19 a): rujukan sadar milestone lulus/gagal per gerbang; tidak aktif di bawah
/// M5 sehingga gerbang M4 tidak berubah.
#[test]
fn aturan_7b_registri_uji() {
    let adr = parse_adr(&adr_uji("| S-TES-50 | Phone | biaya | disetujui |\n", "")).unwrap();
    // (baris "Dihapus di", gerbang terkecil yang menolaknya; None = tidak pernah ditolak 7b sampai M9).
    let kasus: [(&str, Option<u32>); 19] = [
        ("M6 (`SPEC.md:411`)", Some(5)),
        // K-M5-77 G4A-6: judul SDK dan CLI `:381` memuat butir M5 (FR-CLI-5/9/10), jadi tidak menahan apa pun di M5;
        // FR-SDK (`:383-387`) tetap M6.
        ("M6 (`SPEC.md:381`)", Some(5)),
        ("M6 (`SPEC.md:381-387`)", Some(5)),
        ("M6 (FR-SDK-1 `SPEC.md:383`)", Some(6)),
        ("M6 (`SPEC.md:412`)", Some(6)),
        ("M6 (FR-CLI-2 `SPEC.md:389`)", Some(6)),
        ("M6 (FR-CLI-1 `SPEC.md:388`, U7)", Some(5)),
        ("M6 (FR-CLI-10 `SPEC.md:397`)", Some(5)),
        ("M7 (`SPEC.md:80`)", Some(7)),
        ("M7 hardening `SPEC.md:577`", Some(7)),
        ("M6 (method controller `SPEC.md:404-412`)", Some(5)),
        ("M6 (controller `SPEC.md:411-412`)", Some(5)),
        ("M6 (FR-JOB-4 `SPEC.md:370`, `:412`)", Some(6)),
        ("M6 (`SPEC.md:367-370`)", Some(5)),
        ("M6 (kepala `SPEC.md:404-409`)", Some(5)),
        ("Permanen (SPEC.md:74) (non-goal `SPEC.md:74`)", None),
        ("Permanen (SPEC.md:460) (`SPEC.md:460`)", None),
        ("Saat app (D-12, `docs/m1/decisions.md:23`)", None),
        (
            "M6 (`SPEC.md:412`); Saat app (`docs/m1/decisions.md:23`)",
            Some(6),
        ),
    ];
    for (dihapus, tolak) in kasus {
        let rows = parse_registry(&format!(
            "{HEADER}| S-TES-40 | `crates/x/src/a.rs` | a | g | D-4 | {dihapus} |\n"
        ));
        for gate in [None, Some(4), Some(5), Some(6), Some(7), Some(9)] {
            let errs: Vec<String> = check_jangkar(&rows, &adr, gate)
                .into_iter()
                .filter(|e| e.starts_with("S-TES-40:"))
                .collect();
            let harus_gagal = matches!((gate, tolak), (Some(g), Some(t)) if g >= t);
            if harus_gagal {
                // Satu pesan per rujukan yang gugur, semuanya aturan 7b (tanpa pesan "tanpa jangkar" tambahan).
                assert!(!errs.is_empty(), "{dihapus} @ {gate:?}");
                assert!(
                    errs.iter()
                        .all(|e| e.contains("aturan 7b") && e.contains("M5-D19 a")),
                    "{dihapus} @ {gate:?}: {errs:?}"
                );
            } else {
                assert!(errs.is_empty(), "{dihapus} @ {gate:?}: {errs:?}");
            }
        }
    }
    // K-M5-77 G4A-6, uji negatif review G4: baris S-ZZZ-99 berjangkar judul `:381` gagal di gerbang M5 dengan pesan
    // aturan 7b yang menyebut `SPEC.md:381` (dulu lolos karena judul diberi M6).
    let rows = parse_registry(&format!(
        "{HEADER}| S-ZZZ-99 | `crates/x/src/a.rs` | a | g | D-4 | M6 (`SPEC.md:381`) |\n"
    ));
    let errs: Vec<String> = check_jangkar(&rows, &adr, Some(5))
        .into_iter()
        .filter(|e| e.starts_with("S-ZZZ-99:"))
        .collect();
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert!(
        errs[0].contains("aturan 7b")
            && errs[0].contains("M5")
            && errs[0].contains("`SPEC.md:381`"),
        "{errs:?}"
    );
    // Pesan menyebut butir yang menahan: `:404-412` gagal karena `| M4 |` (`:410`), contoh `SPEC.md:410`.
    let rows = parse_registry(&format!(
        "{HEADER}| S-TES-41 | `x` | a | g | D-4 | M6 (`SPEC.md:404-412`) |\n"
    ));
    let errs = check_jangkar(&rows, &adr, Some(5));
    assert!(
        errs.iter()
            .any(|e| e.contains("M4") && e.contains("`SPEC.md:410`")),
        "{errs:?}"
    );
    // Rujukan M5 di samping D-12 sah tetap gagal 7b (setiap rujukan wajib sah), tanpa pesan "tanpa jangkar".
    let rows = parse_registry(&format!(
        "{HEADER}| S-TES-42 | `x` | a | g | D-4 | Saat app (`docs/m1/decisions.md:23`), M5 (`SPEC.md:355`) |\n"
    ));
    let errs: Vec<String> = check_jangkar(&rows, &adr, Some(5))
        .into_iter()
        .filter(|e| e.starts_with("S-TES-42:"))
        .collect();
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert!(
        errs[0].contains("aturan 7b") && errs[0].contains("SPEC.md:355"),
        "{errs:?}"
    );
    // Pengecualian biaya bernama tidak diperiksa rujukannya (aturan 7), juga di 7b.
    let rows = parse_registry(&format!(
        "{HEADER}| S-TES-50 | `x` | a | g | D-4 | M7; label (tepi `SPEC.md:411`), pengecualian biaya bernama |\n"
    ));
    assert!(
        check_jangkar(&rows, &adr, Some(5)).is_empty(),
        "{:?}",
        check_jangkar(&rows, &adr, Some(5))
    );
    // Pengurai butir: rentang campuran memakai milestone terkecil; permanen dan kepala tidak menurunkannya.
    let r = |a, b| RujukanSpec { dari: a, sampai: b };
    assert_eq!(butir_rujukan(r(411, 412)), Butir::Milestone(5));
    assert_eq!(butir_rujukan(r(73, 74)), Butir::Permanen);
    assert_eq!(butir_rujukan(r(404, 409)), Butir::Kepala);
    assert_eq!(butir_rujukan(r(404, 411)), Butir::Milestone(4));
    assert_eq!(butir_rujukan(r(361, 363)), Butir::Milestone(5));
    assert_eq!(langgar_7b(r(411, 411), Some(4)), None);
    assert_eq!(langgar_7b(r(411, 411), None), None);
    assert!(langgar_7b(r(411, 411), Some(5)).is_some());
}

/// Pengurai rujukan aturan 7.
#[test]
fn parser_rujukan_jangkar() {
    let r = |a, b| RujukanSpec { dari: a, sampai: b };
    assert_eq!(
        rujukan(
            "M6 (`SPEC.md:370`, `:412`), M5 `SPEC.md:367-369`; Saat app (D-12, `docs/m1/decisions.md:23`)"
        ),
        (vec![r(370, 370), r(367, 369), r(412, 412)], vec![23])
    );
    assert_eq!(
        rujukan("M7; label: (tepi FR-DOC-3, SPEC.md:298/305/529)"),
        (vec![r(298, 298), r(305, 305), r(529, 529)], vec![])
    );
    // Lanjutan `:<n>` hanya dihitung bila sel memuat rujukan SPEC.
    assert_eq!(rujukan("M5 (lihat `:411`)"), (vec![], vec![]));
    assert_eq!(rujukan("SPEC.md:"), (vec![], vec![]));
    assert!(rujukan_sah(r(404, 412)));
    assert!(rujukan_sah(r(367, 369)));
    assert!(!rujukan_sah(r(410, 412)));
    assert!(!rujukan_sah(r(410, 410)));
    assert!(!rujukan_sah(r(336, 336)));
    assert!(!rujukan_sah(r(412, 404)));
    assert!(sebut_d4("dijawab D-4."));
    assert!(sebut_d4("(D-4)"));
    assert!(!sebut_d4("DEV-40, D-41, M4-D13, S-D-4"));
}

/// ADR uji: bagian pengecualian dan bagian registri yang bertahan.
fn adr_uji(pengecualian: &str, bertahan: &str) -> String {
    format!(
        "# ADR\n\n## {ADR_BERTAHAN}\n\n| ID | Jangkar | Kelas | Bukti |\n| --- | --- | --- | --- |\n{bertahan}\n\
         ## {ADR_PENGECUALIAN}\n\n| ID | Isi | Alasan | Status |\n| --- | --- | --- | --- |\n{pengecualian}\n\
         ## Akibat\n\n| S-TES-77 | bukan tabel bagian mana pun |\n"
    )
}

/// Aturan 7-9 terhadap registri dan ADR uji: setiap jenis pelanggaran gagal dengan pesan ber-ID, baris yang memenuhi
/// lulus, dan mode mengikuti gerbang.
#[test]
fn aturan_7_8_9_registri_uji() {
    let rows = parse_registry(&format!(
        "{HEADER}\
| S-TES-01 | `crates/x/src/a.rs` | a | g | D-4 | M5 (FR-JOB-1 `SPEC.md:367`) |
| S-TES-02 | `crates/x/src/b.rs` | b | g | diam | M6 (`SPEC.md:370`, `:412`) |
| S-TES-03 | `crates/x/src/c.rs` | c | g | D-4 | Saat app (D-12, `docs/m1/decisions.md:23`) |
| S-TES-04 | `crates/x/src/d.rs` | d | g | D-4 | Permanen (SPEC.md:74) (E-21) |
| S-TES-05 | `crates/x/src/e.rs` | e | g | D-4 | M7; label: tepi FR-DOC-3 (SPEC.md:298), pengecualian biaya bernama ADR 0003 |
| S-TES-06 | `crates/x/src/f.rs` | f | g | D-4+diam | M6 (`SPEC.md:404-412`) |
"
    ));
    let adr = parse_adr(&adr_uji(
        "| S-TES-05 | Phone | biaya | usulan M4, menunggu Gate 2 |\n",
        "| S-TES-01 | x | D-4 | y |\n| S-TES-90 | x | D-4 | *Status gel. 1: baris dihapus S7* |\n",
    ))
    .unwrap();
    assert_eq!(adr.pengecualian.len(), 1);
    assert_eq!(adr.bertahan.len(), 2);
    assert!(
        check_e15(&rows, &adr, None).is_empty(),
        "{:?}",
        check_e15(&rows, &adr, None)
    );

    // Satu pelanggaran per baris uji, pesan menyebut ID dan aturannya.
    for (baris, pola) in [
        (
            "| S-TES-09 | `x` | a | g | D-4 | M5 |",
            "aturan 7: kolom \"Dihapus di\" tanpa jangkar",
        ),
        (
            "| S-TES-09 | `x` | a | g | D-4 | M5 (`SPEC.md:367`; FR-API-1 `SPEC.md:336`) |",
            "SPEC.md:336` di kolom",
        ),
        (
            "| S-TES-09 | `x` | a | g | D-4 | M6 (`SPEC.md:412`; File `SPEC.md:410`) |",
            "SPEC.md:410` di kolom",
        ),
        (
            "| S-TES-09 | `x` | a | g | D-4 | M6 (`SPEC.md:410-412`), M7 (`:80`) |",
            "SPEC.md:410-412`",
        ),
        (
            "| S-TES-09 | `x` | a | g | D-4 | Saat app (`docs/m1/decisions.md:24`), M6 `SPEC.md:383` |",
            "bukan jangkar D-12",
        ),
        (
            "| S-TES-09 | `x` | a | g | D-4 | M7 (`SPEC.md:80`); pengecualian biaya bernama |",
            "tetapi ID tidak ada di tabel",
        ),
        (
            "| S-TES-09 | `x` | dijawab D-4 | g | diam | M5 (`SPEC.md:367`) |",
            "aturan 8",
        ),
        (
            "| S-TES-09 | `x` | a | g | D-4 | M7 (dinilai; `SPEC.md:80`) |",
            "aturan 9",
        ),
        (
            "| S-TES-09 | `x` | Dinilai nanti | g | D-4 | M7 (`SPEC.md:80`) |",
            "aturan 9",
        ),
    ] {
        let rows = parse_registry(&format!("{HEADER}{baris}\n"));
        let errs = check_e15(&rows, &adr, None);
        let milik: Vec<&String> = errs.iter().filter(|e| e.starts_with("S-TES-09:")).collect();
        assert_eq!(milik.len(), 1, "{baris}: {errs:?}");
        assert!(milik[0].contains(pola), "{baris}: {errs:?}");
    }
    // `diam` tanpa D-4, kata yang hanya memuat "dinilai" sebagai bagian kata, dan D-4+diam yang menyebut D-4 lulus.
    let lulus = parse_registry(&format!(
        "{HEADER}\
| S-TES-09 | `x` | log diabaikan; DEV-40 | g | diam | M5 (`SPEC.md:367`) |
| S-TES-10 | `x` | dijawab D-4 | g | D-4+diam | M5 (`SPEC.md:367`); bukan penilaian, `xdinilaix` |
"
    ));
    let errs = check_e15(&lulus, &adr, None);
    assert!(
        !errs
            .iter()
            .any(|e| e.starts_with("S-TES-09:") || e.starts_with("S-TES-10:")),
        "{errs:?}"
    );

    // Tabel pengecualian: ID tanpa frasa di registri, dan ID tabel yang sudah tidak ada di registri.
    let adr2 = parse_adr(&adr_uji(
        "| S-TES-01 | x | y | z |\n| S-TES-91 | x | y | z |\n",
        "| S-TES-92 | x | D-4 | **Tanpa jangkar** |\n",
    ))
    .unwrap();
    let errs = check_jangkar(&rows, &adr2, None);
    assert!(
        errs.iter()
            .any(|e| e.starts_with("S-TES-01:") && e.contains("tidak menyebut")),
        "{errs:?}"
    );
    assert!(
        errs.iter()
            .any(|e| e.starts_with("S-TES-05:") && e.contains("tetapi ID tidak ada")),
        "{errs:?}"
    );
    for id in ["S-TES-91", "S-TES-92"] {
        assert!(
            errs.iter().any(|e| e.starts_with(id) && e.contains("A-3")),
            "{id}: {errs:?}"
        );
    }

    // Pengurai tabel ADR: bagian hilang, ID tidak sah, ID ganda.
    let errs = parse_adr("# ADR\n\n## Konteks\n").err().unwrap_or_default();
    assert_eq!(errs.len(), 2, "{errs:?}");
    let errs = parse_adr(&adr_uji(
        "| S-TES-01, S-TES-02 | x | y | z |\n| S-TES-03 | a |\n| S-TES-03 | b |\n",
        "",
    ))
    .err()
    .unwrap_or_default();
    assert!(errs.iter().any(|e| e.contains("satu ID stub")), "{errs:?}");
    assert!(
        errs.iter().any(|e| e.contains("S-TES-03 ganda")),
        "{errs:?}"
    );

    // Mode: tegas >= M4, laporan hanya dengan KARAT_STUB_REPORT=1 di bawah M4.
    assert_eq!(mode_e15(Some(4), ""), ModeE15::Tegas);
    assert_eq!(mode_e15(Some(5), "1"), ModeE15::Tegas);
    assert_eq!(mode_e15(Some(3), "1"), ModeE15::Laporan);
    assert_eq!(mode_e15(None, " 1 "), ModeE15::Laporan);
    assert_eq!(mode_e15(Some(3), ""), ModeE15::Mati);
    assert_eq!(mode_e15(None, "0"), ModeE15::Mati);
}
