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
//! Kolom "Dihapus di" (kolom terakhir; aturan E-15 `docs/spec-errata.md`, ADR 0003, handoff-keputusan K8):
//!
//! 5. Setiap baris memuat token milestone `M<n>` atau frasa "Saat app" (D-12). Rujukan keputusan `M<n>-D<k>`
//!    (mis. `M3-D4`) bukan token milestone; tokennya sama dengan regex skrip hitung ADR 0003
//!    (`\bM(\d)\b(?!-D)`).
//! 6. Dengan env `KARAT_STUB_GATE=M<n>` (diteruskan `scripts/ci.sh` saat penutupan milestone), tidak ada baris yang
//!    memuat token milestone <= n. Tanpa env (atau kosong) hanya aturan 5.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Satu baris registri: kolom Lokasi (kedua) dan "Dihapus di" (terakhir).
struct Row {
    lokasi: String,
    dihapus: String,
}

/// ID -> baris, dari teks tabel `docs/stubs.md` (baris yang diawali `| S-`).
fn parse_registry(text: &str) -> BTreeMap<String, Row> {
    let mut rows = BTreeMap::new();
    for line in text.lines() {
        let Some(rest) = line.strip_prefix("| S-") else {
            continue;
        };
        let cells: Vec<&str> = rest.trim_end().trim_end_matches('|').split(" | ").collect();
        let id = format!("S-{}", cells[0].trim());
        assert!(is_id(&id), "ID tidak valid di docs/stubs.md: {id}");
        assert!(cells.len() >= 3, "{id}: baris registri kurang kolom");
        let row = Row {
            lokasi: cells[1].trim().to_owned(),
            dihapus: cells[cells.len() - 1].trim().to_owned(),
        };
        let prev = rows.insert(id.clone(), row);
        assert!(prev.is_none(), "ID ganda di docs/stubs.md: {id}");
    }
    rows
}

fn registry() -> BTreeMap<String, Row> {
    parse_registry(&std::fs::read_to_string(root().join("docs/stubs.md")).unwrap())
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

/// Aturan 5 dan 6 untuk semua baris: pesan per baris yang melanggar.
fn check_dihapus(rows: &BTreeMap<String, Row>, gate: Option<u32>) -> Vec<String> {
    let mut errors = Vec::new();
    for (id, row) in rows {
        let toks = milestone_tokens(&row.dihapus);
        if toks.is_empty() && !row.dihapus.to_lowercase().contains("saat app") {
            errors.push(format!(
                "{id}: kolom \"Dihapus di\" tanpa token M<n> atau \"Saat app\" (E-15): {:?}",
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

/// Registri uji: baris ber-M3 lolos tanpa gerbang, gagal dengan `KARAT_STUB_GATE=M3` (pesan menyebut ID dan E-15),
/// baris tanpa token selalu gagal, rujukan keputusan `M3-D4` dan "Saat app" tidak memicu gerbang.
#[test]
fn gerbang_registri_uji() {
    let text = "\
| ID | Lokasi kode | Perilaku | Guard | Dihapus di |
| --- | --- | --- | --- | --- |
| S-TES-01 | `crates/x/src/a.rs` | a | g | M3 (Notification) |
| S-TES-02 | `crates/x/src/b.rs` | b | g | M4 (runner M3-D4/DEV-29) |
| S-TES-03 | `crates/x/src/c.rs` | c | g | Saat app baru di-port (D-12) |
| S-TES-04 | `crates/x/src/d.rs` | d | g | M7; label: penundaan proyek (tepi FR-DOC-3, SPEC.md:529) |
";
    let rows = parse_registry(text);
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
    let tanpa_token = parse_registry("| S-TES-05 | `crates/x/src/e.rs` | e | g | bila perlu |\n");
    let errs = check_dihapus(&tanpa_token, None);
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert!(errs[0].starts_with("S-TES-05:"), "{errs:?}");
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
