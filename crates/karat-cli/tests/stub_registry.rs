//! The stub registry `docs/stubs.md` and the `STUB S-<AREA>-NN` comments in the code are in sync both ways (D-5; review
//! finding RULE-DOC-7: the gate1 claim "checked both ways with grep" was not tested by machine).
//!
//! Rules checked, only for `crates/*/src/**/*.rs` (tests may mention stub IDs):
//!
//! 1. Every row `| S-...-NN |` has at least one `STUB <ID>` comment per ID (a list `STUB S-A-01, S-A-02`
//!    is allowed; a range `S-A-01..10` does not count, so that `grep 'STUB S-A-05'` always finds its place).
//! 2. Every ID in a `STUB` comment is in the registry.
//! 3. Every file that contains `STUB <ID>` is named in the Lokasi (location) column of that row (`{a,b}` is expanded;
//!    Lokasi `sama dengan S-X` (same as S-X) uses the Lokasi of row S-X).
//! 4. Every `.rs` file in the Lokasi column exists and contains a `STUB <ID>` comment for that row (except
//!    `sama dengan` rows).
//!
//! Table format (M4-D13 a, M4 bootstrap): columns are found from the header row `| ID | ... |` by name (`ID`,
//! `Lokasi kode`, `Kelas`, `Dihapus di`), not by a fixed index, and every row must have the same number of cells as the
//! header. The "Kelas" column (guard class, E-15 condition 3) must hold `D-4`, `diam` (silent), or `D-4+diam`. In
//! `docs/stubs.md` that column is right before "Dihapus di", which stays the last column because the count script of
//! ADR 0003 reads the last cell. Rule 8 (gate >= M4, M4 plan S14) uses the value of this column.
//!
//! Column "Dihapus di" (removed in; rule E-15 in `docs/spec-errata.md`, ADR 0003, handoff-keputusan K8):
//!
//! 5. Every row contains a milestone token `M<n>`, the phrase "Saat app" (when an app needs it, D-12), the anchor "Saat
//!    dibutuhkan (`SPEC.md:406`)" (when needed; E-24, rule 10), or the permanent form of E-21 `Permanen (SPEC.md:<n>)`
//!    with n in [`VALID_PERMANENT`] (73 non-goal Studio/Flow, 74 non-goal website module, 460 NFR-1; M4-D13 b, M4 plan
//!    S1; added by E-24: 71 Python apps, 72 Python API `frappe.*`, 45 Q1 if ADR 0010 is accepted, 445 no git checkout
//!    of apps). A decision reference `M<n>-D<k>` (e.g. `M3-D4`) is not a milestone token; the tokens are the same as in
//!    the regex of the ADR 0003 count script (`\bM(\d)\b(?!-D)`). Every word `Permanen` (capitalised, on word
//!    boundaries) must have exactly the form `Permanen (SPEC.md:<n>)` with a valid n, also in a row that already has a
//!    milestone token, so that a wrong permanent anchor does not hide behind another token. A permanent row has no
//!    milestone token, so the gate of rule 6 never holds it.
//! 6. With the env variable `KARAT_STUB_GATE=M<n>` (passed on by `scripts/ci.sh` when a milestone closes), no row
//!    contains a milestone token <= n. Without it (or empty) only rule 5 applies.
//!
//! Rules of E-15 conditions 2-3 (M4-D13 c, M4 plan S14; strict if `KARAT_STUB_GATE` >= M4, otherwise only printed
//! if `KARAT_STUB_REPORT=1`, which `scripts/ci.sh` exports below the M4 gate):
//!
//! 7. **Anchor.** Every row has an anchor that holds it in the "Dihapus di" column: a reference `SPEC.md:<n>` (also a
//!    continuation `` `:<n>` ``, a range `<a>-<b>` and a list `<a>/<b>`) in the valid ranges [`VALID_SPEC`], or D-12
//!    `docs/m1/decisions.md:23`; or its ID is listed in the ADR 0003 table "Pengecualian biaya bernama" (named cost
//!    exceptions). Every SPEC reference in a row that is not an exception must fall in a valid range (range `<a>-<b>`:
//!    both ends), and every reference `docs/m1/decisions.md:<n>` must have n = 23. The exception table is in sync both
//!    ways with the phrase "pengecualian biaya bernama" in the "Dihapus di" column, and every ID of that table (also of
//!    the table "Registri yang bertahan melewati M4", the registry rows that outlive M4) is in the registry or marked
//!    as removed (review finding G2 A-3).
//!
//!    **7b. Milestone-aware anchor** (M5-D19 a, M5 plan S24; strict from gate >= M5 on). Every line of the valid ranges
//!    gets the milestone of its item ([`MILESTONE_ITEMS`]: an FR marked `(M5)`/`(M6)`, a controller table row
//!    `| M5 |`/`| M6 |`, a milestone section, the "deferred to M7" list; the E-21 non-goals and NFR-1 are permanent; a
//!    section/table head has no item). At gate n, a reference `SPEC.md:<a>[-<b>]` is only valid if every item it covers
//!    has a milestone > n or is permanent, so "M6 (`SPEC.md:411`)" fails at M5 and the range `SPEC.md:404-412` (which
//!    contains `| M5 |` and `| M4 |`) fails too; a reference that only covers a head without an item is invalid. D-12
//!    is not affected. Rows of named cost exceptions stay exempt from the reference check, as in rule 7. The two E-24
//!    forms are weighed by rule 10, not by the milestone of their item: "Saat dibutuhkan (`SPEC.md:406`)" and
//!    `Permanen (SPEC.md:45)`. `SPEC.md:406` without that phrase is still a head without an item, and `SPEC.md:45`
//!    without `Permanen` is still an M6 item.
//! 8. **Guard class.** The "Kelas" column holds `D-4`, `diam`, or `D-4+diam` (always strict through
//!    [`try_parse_registry`]); a row of class `diam` must not mention a `D-4` answer in the Perilaku (behaviour) or
//!    Guard column (the right class is `D-4+diam`).
//! 9. **No "dinilai".** No cell of a registry row contains the word `dinilai` (to be assessed): the decision to port,
//!    deviate or except has been taken.
//!
//! Rules of E-24 (`docs/spec-errata.md`, U6, M6-D19, M6 plan S1; always strict):
//!
//! 10. **When needed and conditionally permanent.** In the "Dihapus di" column:
//!     - the words "Saat dibutuhkan" (any case) must have exactly the form "Saat dibutuhkan (`SPEC.md:406`)", and the
//!       part of the cell (split on `;`) that contains them must name at least one `DR-*` code of `karat doctor`, the
//!       check that reports site data that needs that controller;
//!     - every `DR-*` code must exist as a string literal in [`DR_CODES_FILE`]. As long as that file does not exist (before
//!       S8 M6) this check is skipped, except at gate >= [`DR_GATE`], which fails;
//!     - a "Saat dibutuhkan" part must not name a DocType of the M6 core controller table (`SPEC.md:412`), which must
//!       be ported in M6 ([`mentioned_core`]; R0B-5);
//!     - a part anchored to `SPEC.md:577` (moved to M7) must name its basis: an erratum `E-<n>` or a user item
//!       `U<n>`. A "hardening" part (exotic input that is already fail-closed, rule K32) may name a decision `K...`
//!       instead ([`berdasar`]; R0B-5);
//!     - `Permanen (SPEC.md:45)` is only valid if the status of ADR 0010 is acceptance by the user
//!       ([`status_accepted`]);
//!     - a reference to `SPEC.md:445` is only valid in row [`ROW_445`].

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Guard class of a row (column "Kelas", M4-D13 a; defined in the introduction of `docs/stubs.md` and in the ADR 0003
/// section "Registri yang bertahan melewati M4").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Class {
    /// Fail-closed: 501 D-4, or another error that refuses the request without writing data.
    D4,
    /// Different behaviour without an error outside the guard (accepted risk).
    Silent,
    /// A row that contains both.
    D4Silent,
}

impl Class {
    fn parse(cell: &str) -> Option<Self> {
        match cell {
            "D-4" => Some(Self::D4),
            "diam" => Some(Self::Silent),
            "D-4+diam" => Some(Self::D4Silent),
            _ => None,
        }
    }
}

/// One registry row: columns Lokasi, Kelas, and "Dihapus di", the content of columns Perilaku and Guard (rule 8), and
/// all cells (rule 9).
struct Row {
    location: String,
    class: Class,
    removed: String,
    guard_behaviour: String,
    sel: Vec<String>,
}

const COL_ID: &str = "ID";
const COL_LOCATION: &str = "Lokasi kode";
const COL_CLASS: &str = "Kelas";
const COL_REMOVED: &str = "Dihapus di";
const COL_BEHAVIOUR: &str = "Perilaku";
const COL_GUARD: &str = "Guard";

/// Cells of one Markdown table row (`| a | b |` -> `["a", "b"]`), trimmed.
fn split_cells(line: &str) -> Vec<&str> {
    line.trim()
        .trim_start_matches('|')
        .trim_end_matches('|')
        .split(" | ")
        .map(str::trim)
        .collect()
}

/// Registry column indexes by the names in the header row.
struct Header {
    names: Vec<String>,
    id: usize,
    location: usize,
    class: usize,
    removed: usize,
    /// Columns Perilaku and Guard (optional in test registries; rule 8).
    guard_behaviour: Vec<usize>,
}

impl Header {
    fn parse(line: &str) -> Result<Self, String> {
        let names: Vec<String> = split_cells(line).into_iter().map(str::to_owned).collect();
        let col = |name: &str| {
            names
                .iter()
                .position(|n| n == name)
                .ok_or_else(|| format!("registry header without column \"{name}\": {names:?}"))
        };
        Ok(Self {
            id: col(COL_ID)?,
            location: col(COL_LOCATION)?,
            class: col(COL_CLASS)?,
            removed: col(COL_REMOVED)?,
            guard_behaviour: [COL_BEHAVIOUR, COL_GUARD]
                .iter()
                .filter_map(|c| names.iter().position(|n| n == c))
                .collect(),
            names,
        })
    }
}

/// ID -> row, from the text of the registry table: the header row `| ID | ... |` sets the columns, the `| S-` rows
/// after it are the content. All format violations are collected.
fn try_parse_registry(text: &str) -> Result<(Header, BTreeMap<String, Row>), Vec<String>> {
    let mut rows = BTreeMap::new();
    let mut errors = Vec::new();
    let mut header: Option<Header> = None;
    for (i, line) in text.lines().enumerate() {
        let no = i + 1;
        if line.starts_with("| ID |") {
            match Header::parse(line) {
                Ok(h) => header = Some(h),
                Err(e) => errors.push(format!("line {no}: {e}")),
            }
            continue;
        }
        if !line.starts_with("| S-") {
            continue;
        }
        let Some(h) = &header else {
            errors.push(format!(
                "line {no}: registry row without header: no valid `| ID | ... |` line before it"
            ));
            continue;
        };
        let cells = split_cells(line);
        let id = cells[0];
        if cells.len() != h.names.len() {
            errors.push(format!(
                "line {no} ({id}): {} cells, header {} columns {:?}",
                cells.len(),
                h.names.len(),
                h.names
            ));
            continue;
        }
        let id = cells[h.id];
        if !is_id(id) {
            errors.push(format!("line {no}: invalid ID: {id:?}"));
            continue;
        }
        let Some(class) = Class::parse(cells[h.class]) else {
            errors.push(format!(
                "{id}: column \"Kelas\" must be `D-4`, `diam`, or `D-4+diam` (M4-D13 a), not {:?}",
                cells[h.class]
            ));
            continue;
        };
        let row = Row {
            location: cells[h.location].to_owned(),
            class,
            removed: cells[h.removed].to_owned(),
            guard_behaviour: h
                .guard_behaviour
                .iter()
                .map(|&i| cells[i])
                .collect::<Vec<_>>()
                .join(" | "),
            sel: cells.iter().map(|c| (*c).to_owned()).collect(),
        };
        if rows.insert(id.to_owned(), row).is_some() {
            errors.push(format!("{id}: duplicate ID"));
        }
    }
    match header {
        Some(h) if errors.is_empty() => Ok((h, rows)),
        Some(_) => Err(errors),
        None => {
            errors.push("no registry header `| ID | ... |`".to_owned());
            Err(errors)
        }
    }
}

/// [`try_parse_registry`] that fails with all format violations.
fn parse_registry(text: &str) -> BTreeMap<String, Row> {
    match try_parse_registry(text) {
        Ok((_, rows)) => rows,
        Err(errors) => panic!("stub registry format is wrong:\n{}", errors.join("\n")),
    }
}

fn registry_text() -> String {
    std::fs::read_to_string(root().join("docs/stubs.md")).unwrap()
}

fn registry() -> BTreeMap<String, Row> {
    let rows = parse_registry(&registry_text());
    assert!(!rows.is_empty(), "docs/stubs.md has no registry rows");
    rows
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Milestone tokens in the "Dihapus di" column: `M<digit>` on word boundaries and not followed by `-D` (equal to the
/// regex `\bM(\d)\b(?!-D)` of the ADR 0003 count script). "M5/M6" and "M4–M6" give two tokens; "M3-D4" does not count.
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

/// Milestone number from the value of `KARAT_STUB_GATE` (`M3` -> 3); empty means no gate.
fn parse_gate(v: &str) -> Result<Option<u32>, String> {
    let v = v.trim();
    if v.is_empty() {
        return Ok(None);
    }
    v.strip_prefix('M')
        .and_then(|n| n.parse::<u32>().ok())
        .map(Some)
        .ok_or_else(|| format!("KARAT_STUB_GATE must have the form M<n>, not `{v}`"))
}

/// SPEC lines that are valid as the anchor of `Permanen (SPEC.md:<n>)` (E-21, M4-D13 b): `SPEC.md:73` non-goal Studio
/// and Flow, `SPEC.md:74` non-goal website module, `SPEC.md:460` NFR-1 (SQL is not assembled from input). Added by E-24
/// (U6): `SPEC.md:71` Python apps, `SPEC.md:72` Python API `frappe.*`, `SPEC.md:45` Q1 (only if ADR 0010 is accepted),
/// and `SPEC.md:445` no git checkout of apps (only [`ROW_445`]); rule 10 enforces both conditions ([`check_e24`]).
/// The content of all these lines is pinned by [`permanent_anchors_still_in_spec`].
const VALID_PERMANENT: [u32; 7] = [45, 71, 72, 73, 74, 445, 460];

/// `45|71|...` for messages.
fn valid_permanent_text() -> String {
    VALID_PERMANENT.map(|n| n.to_string()).join("|")
}

/// The "Saat dibutuhkan" (when needed) anchor (E-24, U6) in its exact form: `SPEC.md:406` "That logic is ported per
/// milestone, only for the DocTypes that are needed."
const WHEN_NEEDED: &str = "Saat dibutuhkan (`SPEC.md:406`)";
const WHEN_NEEDED_LINE: u32 = 406;
/// The permanent form of Q1 (E-24): conditional on ADR 0010, not on the milestone of item `:45`.
const PERMANENT_Q1: &str = "Permanen (SPEC.md:45)";

/// Permanent forms of E-21 in the "Dihapus di" column: `(valid anchors, violations)`. Every word `Permanen` (on word
/// boundaries) must be followed by exactly ` (SPEC.md:<n>)` with n in [`VALID_PERMANENT`]; the lower-case word
/// `permanen` is prose and does not count.
fn permanent_anchors(cell: &str) -> (Vec<u32>, Vec<String>) {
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
            bad.push(format!(
                "{shown:?} is not of the form `Permanen (SPEC.md:<n>)`"
            ));
            continue;
        };
        let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
        if digits.is_empty() || !rest[digits.len()..].starts_with(')') {
            bad.push(format!(
                "{shown:?} is not of the form `Permanen (SPEC.md:<n>)`"
            ));
            continue;
        }
        // The line number is written canonically (no leading zeros), like the other `SPEC.md:<n>` references in the
        // registry.
        match digits.parse::<u32>() {
            Ok(n) if VALID_PERMANENT.contains(&n) && !digits.starts_with('0') => ok.push(n),
            _ => bad.push(format!(
                "`Permanen (SPEC.md:{digits})` is not a valid E-21 anchor (only SPEC.md:{})",
                valid_permanent_text()
            )),
        }
    }
    (ok, bad)
}

/// Rules 5 and 6 for all rows: a message per violating row.
fn check_removed(rows: &BTreeMap<String, Row>, gate: Option<u32>) -> Vec<String> {
    let mut errors = Vec::new();
    for (id, row) in rows {
        let toks = milestone_tokens(&row.removed);
        let (permanent, invalid_permanent) = permanent_anchors(&row.removed);
        for e in invalid_permanent {
            errors.push(format!(
                "{id}: column \"Dihapus di\": {e} (E-21, M4-D13 b): {:?}",
                row.removed
            ));
        }
        if toks.is_empty()
            && permanent.is_empty()
            && !row.removed.to_lowercase().contains("saat app")
            && !row.removed.contains(WHEN_NEEDED)
        {
            errors.push(format!(
                "{id}: column \"Dihapus di\" without a token M<n>, \"Saat app\", \"{WHEN_NEEDED}\", or \
                 `Permanen (SPEC.md:{})` (E-15, E-21, E-24): {:?}",
                valid_permanent_text(),
                row.removed
            ));
        }
        if let Some(n) = gate {
            let through: Vec<String> = toks
                .iter()
                .filter(|t| **t <= n)
                .map(|t| format!("M{t}"))
                .collect();
            if !through.is_empty() {
                errors.push(format!(
                    "{id}: column \"Dihapus di\" still holds {} while KARAT_STUB_GATE=M{n} (E-15, acceptance \
                     of milestone M{n}: the stubs of that milestone must already be removed or rescheduled with an anchor)",
                    through.join(", ")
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

/// IDs marked in one line of code: `STUB S-A-01`, `STUB S-A-01, S-A-02` (a `..` range does not count).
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

/// ID -> files (relative to the repo root) that contain a `STUB <ID>` comment.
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

/// Paths in the Lokasi column (the content of backticks before `:`), `{a,b}` expanded.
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
    let cell = &rows[id].location;
    match cell.strip_prefix("sama dengan ") {
        Some(rest) => {
            let target: String = rest.chars().take_while(|c| *c != ' ').collect();
            resolved_locations(rows, &target)
        }
        None => locations(cell),
    }
}

#[test]
fn stub_comment_parser() {
    assert_eq!(stub_ids("// STUB S-HTTP-03: x"), ["S-HTTP-03"]);
    assert_eq!(
        stub_ids("// STUB S-BOOT-11, S-BOOT-12"),
        ["S-BOOT-11", "S-BOOT-12"]
    );
    assert!(stub_ids("//! STUB S-BOOT-01..16: x").is_empty());
    assert_eq!(
        stub_ids("(STUB S-DOC-04) and STUB S-DOC-07."),
        ["S-DOC-04", "S-DOC-07"]
    );
    assert!(stub_ids("see S-QUERY-01").is_empty());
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
fn registry_and_code_in_sync_both_ways() {
    let rows = registry();
    let code = code_stubs();
    let mut errors = Vec::new();
    for id in rows.keys() {
        if !code.contains_key(id) {
            errors.push(format!("{id}: no comment `STUB {id}` in crates/*/src"));
        }
    }
    for (id, files) in &code {
        if !rows.contains_key(id) {
            errors.push(format!(
                "{id}: STUB comment in {files:?} without a row in docs/stubs.md"
            ));
            continue;
        }
        let allowed = resolved_locations(&rows, id);
        for f in files {
            if !allowed.contains(f) {
                errors.push(format!(
                    "{id}: {f} contains `STUB {id}` but is not in column Lokasi"
                ));
            }
        }
    }
    for (id, row) in &rows {
        let cell = &row.location;
        if cell.starts_with("sama dengan ") {
            continue;
        }
        for f in locations(cell).iter().filter(|f| f.ends_with(".rs")) {
            if !root().join(f).is_file() {
                errors.push(format!("{id}: Lokasi {f} does not exist"));
            } else if !code.get(id).is_some_and(|files| files.contains(f)) {
                errors.push(format!("{id}: Lokasi {f} without comment `STUB {id}`"));
            }
        }
    }
    assert!(
        errors.is_empty(),
        "stub registry is out of sync:\n{}",
        errors.join("\n")
    );
}

#[test]
fn milestone_and_gate_token_parser() {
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

/// Registry header and separator as in `docs/stubs.md` (for test registries).
const HEADER: &str = "\
| ID | Lokasi kode | Perilaku | Guard | Kelas | Dihapus di |
| --- | --- | --- | --- | --- | --- |
";

/// Column format (M4-D13 a): columns are found from the header by name, the three Kelas values are accepted; another
/// value, a missing column, a different number of cells, and a row without a header are rejected with a message that
/// names the ID or the row.
#[test]
fn class_column_and_header_of_test_registry() {
    let ok = format!(
        "{HEADER}\
| S-TES-01 | `crates/x/src/a.rs` | a | g | D-4 | M5 |
| S-TES-02 | `crates/x/src/b.rs` | b | g | diam | M6 |
| S-TES-03 | `crates/x/src/c.rs` | c | g | D-4+diam | M7 |
"
    );
    let rows = parse_registry(&ok);
    assert_eq!(rows["S-TES-01"].class, Class::D4);
    assert_eq!(rows["S-TES-02"].class, Class::Silent);
    assert_eq!(rows["S-TES-03"].class, Class::D4Silent);
    assert_eq!(rows["S-TES-03"].removed, "M7");

    // Another column order: still read by name, not by index.
    let other_order = "\
| ID | Dihapus di | Kelas | Guard | Lokasi kode |
| --- | --- | --- | --- | --- |
| S-TES-01 | M5 (x) | diam | g | `crates/x/src/a.rs` |
";
    let rows = parse_registry(other_order);
    assert_eq!(rows["S-TES-01"].location, "`crates/x/src/a.rs`");
    assert_eq!(rows["S-TES-01"].class, Class::Silent);
    assert_eq!(rows["S-TES-01"].removed, "M5 (x)");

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

    // A header without the Kelas column (the old five-column registry) is rejected.
    let without_class = "\
| ID | Lokasi kode | Perilaku | Guard | Dihapus di |
| --- | --- | --- | --- | --- |
| S-TES-01 | `crates/x/src/a.rs` | a | g | M5 |
";
    let errs = try_parse_registry(without_class).err().unwrap_or_default();
    assert!(
        errs.iter().any(|e| e.contains("without column \"Kelas\"")),
        "{errs:?}"
    );

    // A row whose Kelas cell was forgotten (five cells under a six-column header) is rejected, not read shifted.
    let missing_cell = format!("{HEADER}| S-TES-01 | `crates/x/src/a.rs` | a | g | M5 |\n");
    let errs = try_parse_registry(&missing_cell).err().unwrap_or_default();
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert!(
        errs[0].contains("S-TES-01") && errs[0].contains("5 cells"),
        "{errs:?}"
    );

    // Row without a header, invalid ID, and duplicate ID.
    let errs = try_parse_registry("| S-TES-01 | `crates/x/src/a.rs` | a | g | D-4 | M5 |\n")
        .err()
        .unwrap_or_default();
    assert!(
        errs.iter().any(|e| e.contains("without header")),
        "{errs:?}"
    );
    let duplicate = format!(
        "{HEADER}\
| S-TES-01 | `crates/x/src/a.rs` | a | g | D-4 | M5 |
| S-TES-01 | `crates/x/src/b.rs` | b | g | D-4 | M6 |
| S-tes-2 | `crates/x/src/c.rs` | c | g | D-4 | M6 |
"
    );
    let errs = try_parse_registry(&duplicate).err().unwrap_or_default();
    assert_eq!(errs.len(), 2, "{errs:?}");
    assert!(
        errs.iter().any(|e| e.contains("S-TES-01: duplicate ID")),
        "{errs:?}"
    );
    assert!(errs.iter().any(|e| e.contains("invalid ID")), "{errs:?}");
}

/// `docs/stubs.md`: the "Kelas" column is right before "Dihapus di", and "Dihapus di" is the last column (the ADR 0003
/// count script reads the last cell); every row passes the format ([`try_parse_registry`] checks the Kelas values).
#[test]
fn registry_class_column() {
    let (header, rows) = match try_parse_registry(&registry_text()) {
        Ok(v) => v,
        Err(errors) => panic!("format of docs/stubs.md is wrong:\n{}", errors.join("\n")),
    };
    assert!(!rows.is_empty());
    assert_eq!(
        header.removed,
        header.names.len() - 1,
        "\"Dihapus di\" must be the last column: {:?}",
        header.names
    );
    assert_eq!(
        header.class + 1,
        header.removed,
        "\"Kelas\" must be right before \"Dihapus di\" (M4-D13 a): {:?}",
        header.names
    );
}

/// Test registry: a row with M3 passes without a gate and fails with `KARAT_STUB_GATE=M3` (the message names the ID and
/// E-15), a row without a token always fails, a decision reference `M3-D4` and "Saat app" do not trigger the gate.
#[test]
fn test_registry_gate() {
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
    assert_eq!(rows["S-TES-01"].location, "`crates/x/src/a.rs`");
    assert_eq!(rows["S-TES-01"].removed, "M3 (Notification)");
    assert!(check_removed(&rows, None).is_empty());
    let errs = check_removed(&rows, Some(3));
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert!(
        errs[0].starts_with("S-TES-01:") && errs[0].contains("E-15") && errs[0].contains("M3"),
        "{errs:?}"
    );
    let errs = check_removed(&rows, Some(4));
    assert_eq!(errs.len(), 2, "{errs:?}");
    let without_token = parse_registry(&format!(
        "{HEADER}| S-TES-05 | `crates/x/src/e.rs` | e | g | D-4 | bila perlu |\n"
    ));
    let errs = check_removed(&without_token, None);
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert!(errs[0].starts_with("S-TES-05:"), "{errs:?}");
}

/// Rule 5, permanent form of E-21 (M4-D13 b): `Permanen (SPEC.md:<n>)` with n in [`VALID_PERMANENT`] passes without a
/// milestone token and is never held by the gate; another anchor, a broken form, or the word `Permanen` without an
/// anchor fails, also when the row has a milestone token. Lower-case prose `permanen` does not count.
#[test]
fn permanent_form_in_test_registry() {
    let passing = parse_registry(&format!(
        "{HEADER}\
| S-TES-01 | `crates/x/src/a.rs` | a | g | D-4 | Permanen (SPEC.md:74) |
| S-TES-02 | `crates/x/src/b.rs` | b | g | D-4 | Permanen (SPEC.md:73) (non-goal Studio, Flow; E-21) |
| S-TES-03 | `crates/x/src/c.rs` | c | g | D-4 | Permanen (SPEC.md:460) (NFR-1) |
| S-TES-04 | `crates/x/src/d.rs` | d | g | D-4 | M5 (SPEC.md:411); Flow* Permanen (SPEC.md:73) |
| S-TES-05 | `crates/x/src/e.rs` | e | g | D-4 | M6; guard permanen sampai app di-port (Saat app) |
"
    ));
    assert_eq!(
        permanent_anchors(&passing["S-TES-04"].removed),
        (vec![73], vec![])
    );
    assert!(check_removed(&passing, None).is_empty());
    // A permanent row is not held by any gate; S-TES-04/05 are held by their own M5/M6 tokens.
    let errs = check_removed(&passing, Some(6));
    assert_eq!(errs.len(), 2, "{errs:?}");
    assert!(
        errs.iter()
            .all(|e| e.starts_with("S-TES-04:") || e.starts_with("S-TES-05:")),
        "{errs:?}"
    );
    assert_eq!(check_removed(&passing, Some(9)).len(), 2);

    for (bad, pattern) in [
        ("Permanen (SPEC.md:75)", "is not a valid E-21 anchor"),
        ("Permanen (SPEC.md:4600)", "is not a valid E-21 anchor"),
        ("Permanen (SPEC.md:46)", "is not a valid E-21 anchor"),
        // E-24 adds 45, 71, 72, and 445, not their neighbours; `:406` is not a permanent form.
        ("Permanen (SPEC.md:44)", "is not a valid E-21 anchor"),
        ("Permanen (SPEC.md:70)", "is not a valid E-21 anchor"),
        ("Permanen (SPEC.md:444)", "is not a valid E-21 anchor"),
        ("Permanen (SPEC.md:406)", "is not a valid E-21 anchor"),
        ("Permanen (SPEC.md:074)", "is not a valid E-21 anchor"),
        ("M5; Permanen (SPEC.md:336)", "is not a valid E-21 anchor"),
        ("Permanen", "is not of the form"),
        ("Permanen (SPEC.md:)", "is not of the form"),
        ("Permanen (SPEC.md:74", "is not of the form"),
        ("Permanen (SPEC.md:74a)", "is not of the form"),
        ("Permanen SPEC.md:74", "is not of the form"),
        ("Permanen (spec.md:74)", "is not of the form"),
        ("Permanen(SPEC.md:74)", "is not of the form"),
        ("M6, Permanen (lihat E-21)", "is not of the form"),
    ] {
        let rows = parse_registry(&format!(
            "{HEADER}| S-TES-09 | `crates/x/src/a.rs` | a | g | D-4 | {bad} |\n"
        ));
        let errs = check_removed(&rows, None);
        assert!(
            errs.iter()
                .any(|e| e.starts_with("S-TES-09:") && e.contains(pattern) && e.contains("E-21")),
            "{bad:?}: {errs:?}"
        );
    }

    // Without a valid form and without a token: the rule 5 message names the three forms.
    let rows = parse_registry(&format!(
        "{HEADER}| S-TES-10 | `crates/x/src/a.rs` | a | g | D-4 | permanen (non-goal) |\n"
    ));
    let errs = check_removed(&rows, None);
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert!(
        errs[0].starts_with("S-TES-10:")
            && errs[0].contains("Permanen (SPEC.md:45|71|72|73|74|445|460)")
            && errs[0].contains(WHEN_NEEDED),
        "{errs:?}"
    );
    // Another word that contains "Permanen" is not that word itself.
    assert_eq!(permanent_anchors("Permanently M5"), (vec![], vec![]));
    assert_eq!(permanent_anchors("NonPermanen M5"), (vec![], vec![]));
}

/// The E-21 anchors still point to the intended content in `SPEC.md` (line 73 Studio/Flow, 74 website module, 460
/// NFR-1; E-24: 45 Q1, 71/72 Python apps and API, 445 no git checkout of apps, and 406 for "Saat dibutuhkan"), so that
/// an edit of SPEC that shifts lines does not silently change the meaning of `Permanen (SPEC.md:<n>)`.
#[test]
fn permanent_anchors_still_in_spec() {
    let spec = std::fs::read_to_string(root().join("SPEC.md")).unwrap();
    let lines: Vec<&str> = spec.lines().collect();
    let line = |n: u32| lines.get(n as usize - 1).copied().unwrap_or("");
    let marker_406 = "hanya untuk DocType yang dibutuhkan";
    assert!(
        line(WHEN_NEEDED_LINE).contains(marker_406),
        "SPEC.md:{WHEN_NEEDED_LINE} no longer contains {marker_406:?} (E-24 anchor shifted?): {:?}",
        line(WHEN_NEEDED_LINE)
    );
    let case = [
        (45, &["| Q1 | Runtime Server Script", "Tidak didukung"][..]),
        (71, &["Menjalankan ERPNext, HRMS, atau app Python"][..]),
        (72, &["Kompatibilitas API Python `frappe.*`"][..]),
        (73, &["Studio", "Flow"][..]),
        (74, &["Modul website", "Hanya halaman login"][..]),
        (445, &["bench restart", "checkout git app"][..]),
        (
            460,
            &["| NFR-1 |", "Tidak ada SQL yang dirangkai dari input"][..],
        ),
    ];
    assert_eq!(case.map(|(n, _)| n), VALID_PERMANENT);
    for (n, marker) in case {
        for p in marker {
            assert!(
                line(n).contains(p),
                "SPEC.md:{n} no longer contains {p:?} (E-21 anchor shifted?): {:?}",
                line(n)
            );
        }
    }
}

/// Rules 5 and 6 against `docs/stubs.md`. The gate comes from the env variable `KARAT_STUB_GATE` (`scripts/ci.sh`).
#[test]
fn removed_in_column_and_milestone_gate() {
    let gate = parse_gate(&std::env::var("KARAT_STUB_GATE").unwrap_or_default()).unwrap();
    let errors = check_removed(&registry(), gate);
    assert!(
        errors.is_empty(),
        "column \"Dihapus di\" of docs/stubs.md violates E-15:\n{}",
        errors.join("\n")
    );
}

// ---------------------------------------------------------------------------------------------------------------
// Rules 7-9 (E-15 conditions 2-3, M4-D13 c, M4 plan S14).

/// Line ranges of `SPEC.md` that are valid as an anchor that holds a row (rule 7; E-15 condition 2, E-21, M4-D13 c),
/// with the reason and a content marker per line, pinned by [`spec_ranges_still_contain_their_markers`].
struct LineRange {
    from: u32,
    until: u32,
    reason: &'static str,
    marker: &'static [(u32, &'static str)],
}

/// The valid ranges, written out (M4-D13 c): D9/Q1, the E-21 and E-24 non-goals, the "deferred to M7" list, FR-AUTH-6/7
/// (M5), Desk FRs marked (M5)/(M6), the JOBS section (M5/M6), the SDK and CLI section (M6/M5), the controller table
/// except the M4 row (`:410` File), no git checkout of apps (E-24, only [`ROW_445`]), NFR-1 (E-21), and milestone
/// sections M5-M7. Line `:410` (the M4 controllers) and FRs <= M4 are not valid.
const VALID_SPEC: &[LineRange] = &[
    LineRange {
        from: 34,
        until: 34,
        reason: "D9 Server Script",
        marker: &[(34, "| D9 | Server Script")],
    },
    LineRange {
        from: 45,
        until: 45,
        reason: "Q1 runtime Server Script (spike M6)",
        marker: &[(45, "| Q1 | Runtime Server Script")],
    },
    LineRange {
        from: 71,
        until: 74,
        reason: "non-goal Python apps and API (E-24), Studio/Flow and website modules (E-21)",
        marker: &[
            (71, "app Python apa pun"),
            (72, "Kompatibilitas API Python"),
            (73, "Studio"),
            (73, "Flow"),
            (74, "Modul website"),
        ],
    },
    LineRange {
        from: 77,
        until: 83,
        reason: "Ditunda ke M7",
        marker: &[
            (77, "Ditunda ke M7"),
            (80, "Terjemahan"),
            (81, "OAuth provider"),
            (82, "Rename"),
            (83, "Virtual DocType"),
        ],
    },
    LineRange {
        from: 329,
        until: 330,
        reason: "FR-AUTH-6/7 (M5)",
        marker: &[
            (320, "FR-AUTH-6 dan 7 di M5"),
            (329, "**FR-AUTH-6**"),
            (330, "**FR-AUTH-7**"),
        ],
    },
    LineRange {
        from: 355,
        until: 361,
        reason: "FR-DESK-7..13 (M5/M6)",
        marker: &[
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
    LineRange {
        from: 363,
        until: 370,
        reason: "JOBS (M5, FR-JOB-4 M6)",
        marker: &[
            (363, "### JOBS"),
            (363, "(M5, FR-JOB-4 di M6)"),
            (367, "**FR-JOB-1**"),
            (370, "**FR-JOB-4**"),
        ],
    },
    LineRange {
        from: 381,
        until: 402,
        reason: "SDK and CLI (M6, FR-CLI-5/9/10 M5)",
        marker: &[
            (381, "### SDK dan CLI (M6"),
            (383, "**FR-SDK-1**"),
            (402, "**FR-CLI-15**"),
        ],
    },
    LineRange {
        from: 404,
        until: 409,
        reason: "core controller table (header)",
        marker: &[
            (404, "### Controller inti yang di-port"),
            (410, "| M4 | File |"),
        ],
    },
    LineRange {
        from: 411,
        until: 412,
        reason: "core controller table M5/M6",
        marker: &[(411, "| M5 | User"), (412, "| M6 | DocType")],
    },
    LineRange {
        from: 445,
        until: 445,
        reason: "no git checkout of apps (E-24)",
        marker: &[(445, "bench restart"), (445, "checkout git app")],
    },
    LineRange {
        from: 460,
        until: 460,
        reason: "NFR-1 (E-21)",
        marker: &[(460, "| NFR-1 |")],
    },
    LineRange {
        from: 552,
        until: 580,
        reason: "milestone M5-M7",
        marker: &[
            (552, "### M5:"),
            (564, "### M6:"),
            (577, "### M7: hardening"),
            (581, "## Strategi testing"),
        ],
    },
];

/// D-12 (`docs/m1/decisions.md:23`, hooks of apps other than frappe and karat_fixtures): the only line of a decision
/// document that is valid as an anchor.
const D12: &str = "docs/m1/decisions.md:";
const D12_LINE: u32 = 23;

/// The valid range that contains line `n`, if any.
fn valid_range(n: u32) -> Option<&'static LineRange> {
    VALID_SPEC.iter().find(|r| (r.from..=r.until).contains(&n))
}

/// Item milestone of one `SPEC.md` line (rule 7b, M5-D19 a).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Item {
    /// An item done in this milestone (FR, controller table row, milestone section).
    Milestone(u32),
    /// Permanent anchors of E-21 and E-24 (non-goals `:71`-`:74`, no git checkout of apps `:445`, NFR-1 `:460`): valid
    /// at any gate.
    Permanent,
    /// Section/table head or empty line: holds nothing by itself.
    Heading,
}

/// Item milestone per line of the valid ranges (M5-D19 a, `docs/m5/plan.md` section 2), plus `:410` (the M4 row of the
/// controller table, outside the valid ranges but possibly covered by the range `:404-412`). The content of the lines
/// is pinned by [`milestone_items_match_spec`]. Order: ranges do not overlap, ascending.
const MILESTONE_ITEMS: &[(u32, u32, Item)] = &[
    // D9 Server Script and Q1 the Server Script runtime: M6 spike (`SPEC.md:45`).
    (34, 34, Item::Milestone(6)),
    (45, 45, Item::Milestone(6)),
    // Non-goals Python apps and API (E-24), Studio/Flow and the website module (E-21).
    (71, 74, Item::Permanent),
    // "Deferred to M7, not rejected" with its list.
    (77, 83, Item::Milestone(7)),
    // FR-AUTH-6/7 (title of section `:320` "FR-AUTH-6 and 7 in M5").
    (329, 330, Item::Milestone(5)),
    // FR-DESK-7..9 (M5), FR-DESK-10..13 (M6).
    (355, 357, Item::Milestone(5)),
    (358, 361, Item::Milestone(6)),
    // JOBS: title, reference, FR-JOB-1..3 (M5); FR-JOB-4 (M6).
    (363, 369, Item::Milestone(5)),
    (370, 370, Item::Milestone(6)),
    // SDK and CLI: M6, except FR-CLI-1 (pulled into M5 through U7), FR-CLI-5, 9, 10 (M5). Title `:381` "(M6, except
    // `karat serve` in M0, and FR-CLI-5, 9, and 10 in M5)" takes the smallest milestone of the items that are still to
    // be done, like the JOBS title `:363` (K-M5-77, review G4 G4A-6): M5 (the M0 `karat serve` is part of FR-CLI-1,
    // pulled into M5 through U7; M0 and M5 are both <= the 7b gate, so the verdict is the same).
    (381, 381, Item::Milestone(5)),
    (382, 387, Item::Milestone(6)),
    (388, 388, Item::Milestone(5)),
    (389, 391, Item::Milestone(6)),
    (392, 392, Item::Milestone(5)),
    (393, 395, Item::Milestone(6)),
    (396, 397, Item::Milestone(5)),
    (398, 402, Item::Milestone(6)),
    // Core controller table: head, rows M4 (File), M5, M6.
    (404, 409, Item::Heading),
    (410, 410, Item::Milestone(4)),
    (411, 411, Item::Milestone(5)),
    (412, 412, Item::Milestone(6)),
    // No git checkout of apps (E-24).
    (445, 445, Item::Permanent),
    // NFR-1 (E-21).
    (460, 460, Item::Permanent),
    // Milestone sections M5, M6, M7.
    (552, 563, Item::Milestone(5)),
    (564, 576, Item::Milestone(6)),
    (577, 580, Item::Milestone(7)),
];

/// Item milestone of line `n`; a line outside the table (e.g. an empty line between two valid ranges covered by one
/// range reference) counts as a head.
fn item_at(n: u32) -> Item {
    MILESTONE_ITEMS
        .iter()
        .find(|(a, b, _)| (*a..=*b).contains(&n))
        .map_or(Item::Heading, |(_, _, m)| *m)
}

/// Milestone of a reference (rule 7b): the smallest milestone of the items it covers; `Permanen` if all its items are
/// permanent; `Kepala` if it covers no item at all.
fn reference_item(r: SpecRef) -> Item {
    let mut out = Item::Heading;
    for n in r.from..=r.until {
        out = match (out, item_at(n)) {
            (Item::Milestone(a), Item::Milestone(b)) => Item::Milestone(a.min(b)),
            (_, Item::Milestone(b)) => Item::Milestone(b),
            (Item::Heading, Item::Permanent) => Item::Permanent,
            (o, _) => o,
        };
    }
    out
}

/// The gate from which rule 7b applies (M5-D19 a: "from gate >= M5 on").
const GATE_7B: u32 = 5;

/// Rule 7b violation of one reference at gate `n`, if any.
fn violates_7b(r: SpecRef, gate: Option<u32>) -> Option<String> {
    let n = gate.filter(|n| *n >= GATE_7B)?;
    match reference_item(r) {
        Item::Permanent => None,
        Item::Milestone(m) if m > n => None,
        Item::Milestone(m) => {
            let example = (r.from..=r.until)
                .find(|i| item_at(*i) == Item::Milestone(m))
                .unwrap_or(r.from);
            Some(format!(
                "`{}` covers an item of milestone M{m} (`SPEC.md:{example}`) <= gate M{n}; a holding anchor must \
                 have items of a milestone > M{n} (M5-D19 a)",
                display_ref(r)
            ))
        }
        Item::Heading => Some(format!(
            "`{}` only covers section/table headers without a milestone item (M5-D19 a)",
            display_ref(r)
        )),
    }
}

/// One SPEC line reference in the "Dihapus di" column: `SPEC.md:<a>`, `SPEC.md:<a>-<b>`, or a continuation `` `:<a>`
/// ``.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct SpecRef {
    from: u32,
    until: u32,
}

/// The number at the start of `s` and the rest.
fn leading_number(s: &str) -> Option<(u32, &str)> {
    let n = s.bytes().take_while(u8::is_ascii_digit).count();
    let v = s[..n].parse().ok()?;
    Some((v, &s[n..]))
}

/// SPEC and D-12 references in one cell: `(spec, d12)`. `SPEC.md:542/548` gives two references; `SPEC.md:367-369` one
/// range; `` `:412` `` (a continuation after a SPEC reference in the same cell) one reference.
fn references(cell: &str) -> (Vec<SpecRef>, Vec<u32>) {
    let mut spec = Vec::new();
    let mut d12 = Vec::new();
    let take = |mut rest: &str, out: &mut Vec<SpecRef>| {
        while let Some((a, remaining)) = leading_number(rest) {
            let (b, remaining) = match remaining.strip_prefix('-').and_then(leading_number) {
                Some((b, s2)) => (b, s2),
                None => (a, remaining),
            };
            out.push(SpecRef { from: a, until: b });
            match remaining.strip_prefix('/') {
                Some(s2) => rest = s2,
                None => break,
            }
        }
    };
    for (i, _) in cell.match_indices("SPEC.md:") {
        take(&cell[i + "SPEC.md:".len()..], &mut spec);
    }
    if !spec.is_empty() {
        for (i, _) in cell.match_indices("`:") {
            take(&cell[i + 2..], &mut spec);
        }
    }
    for (i, _) in cell.match_indices(D12) {
        if let Some((n, _)) = leading_number(&cell[i + D12.len()..]) {
            d12.push(n);
        }
    }
    (spec, d12)
}

/// SPEC references of a cell after the E-24 forms weighed by rule 10 are taken out (one `:406` reference per phrase
/// [`WHEN_NEEDED`], one `:45` reference per [`PERMANENT_Q1`]), and whether the cell contains one of those forms. The
/// references are taken out of the parse result, not out of the text, so that a continuation `` `:<n>` `` after them is
/// still checked.
fn split_e24(cell: &str, mut spec: Vec<SpecRef>) -> (Vec<SpecRef>, bool) {
    let mut present = false;
    for (shape, entry) in [(WHEN_NEEDED, WHEN_NEEDED_LINE), (PERMANENT_Q1, 45)] {
        let r = SpecRef {
            from: entry,
            until: entry,
        };
        for _ in cell.matches(shape) {
            present = true;
            if let Some(i) = spec.iter().position(|x| *x == r) {
                spec.remove(i);
            }
        }
    }
    (spec, present)
}

/// A SPEC reference is valid if both ends are in a valid range (`:404-412` is valid although it crosses `:410`; `:410`
/// itself is not).
fn is_valid_reference(r: SpecRef) -> bool {
    r.from <= r.until && valid_range(r.from).is_some() && valid_range(r.until).is_some()
}

fn display_ref(r: SpecRef) -> String {
    if r.from == r.until {
        format!("SPEC.md:{}", r.from)
    } else {
        format!("SPEC.md:{}-{}", r.from, r.until)
    }
}

/// The ADR 0003 tables that rule 7 parses.
struct Adr {
    /// Section "Pengecualian biaya bernama": ID -> row content.
    exception: BTreeMap<String, String>,
    /// Section "Registri yang bertahan melewati M4": ID -> row content.
    surviving: BTreeMap<String, String>,
}

/// Rows `| S-... |` in the section `## <title>` (up to the next `## `) of the ADR text: ID (first cell) -> row.
fn section_table(text: &str, title: &str) -> Result<BTreeMap<String, String>, Vec<String>> {
    let mut out = BTreeMap::new();
    let mut errors = Vec::new();
    let mut in_section = false;
    let mut found = false;
    for line in text.lines() {
        if let Some(h) = line.strip_prefix("## ") {
            in_section = h.trim() == title;
            found |= in_section;
            continue;
        }
        if !in_section || !line.starts_with("| S-") {
            continue;
        }
        let id = split_cells(line)[0];
        if !is_id(id) {
            errors.push(format!(
                "ADR 0003 \"{title}\": the first cell must be one stub ID, not {id:?}"
            ));
        } else if out.insert(id.to_owned(), line.to_owned()).is_some() {
            errors.push(format!("ADR 0003 \"{title}\": duplicate {id}"));
        }
    }
    if !found {
        errors.push(format!("ADR 0003 without section \"## {title}\""));
    }
    if errors.is_empty() {
        Ok(out)
    } else {
        Err(errors)
    }
}

const ADR_EXCEPTIONS: &str = "Pengecualian biaya bernama";
const ADR_SURVIVING: &str = "Registri yang bertahan melewati M4";

fn parse_adr(text: &str) -> Result<Adr, Vec<String>> {
    let p = section_table(text, ADR_EXCEPTIONS);
    let b = section_table(text, ADR_SURVIVING);
    match (p, b) {
        (Ok(exception), Ok(surviving)) => Ok(Adr {
            exception,
            surviving,
        }),
        (p, b) => Err(p.err().into_iter().chain(b.err()).flatten().collect()),
    }
}

/// The phrase in the "Dihapus di" column that marks a named cost exception (must be in sync with the ADR 0003 table).
const EXCEPTION_PHRASE: &str = "pengecualian biaya bernama";

/// An ADR table row whose ID is no longer in the registry must be marked with the status removed (A-3).
fn marked_as_removed(line: &str) -> bool {
    line.to_lowercase().contains("baris dihapus")
}

/// Rule 7 (and 7b at gate >= M5) for all rows and both ADR 0003 tables: a message per violation.
fn check_anchors(rows: &BTreeMap<String, Row>, adr: &Adr, gate: Option<u32>) -> Vec<String> {
    let mut errors = Vec::new();
    for (id, row) in rows {
        let exception = adr.exception.contains_key(id);
        let (spec, d12) = references(&row.removed);
        let (spec, anchored_e24) = split_e24(&row.removed, spec);
        if !exception {
            for r in spec.iter().copied().filter(|r| !is_valid_reference(*r)) {
                errors.push(format!(
                    "{id}: rule 7: `{}` in column \"Dihapus di\" is outside the valid anchor ranges (E-15 condition 2, \
                     M4-D13 c: D9/Q1, E-21, deferred to M7, FR M5/M6/M7, controller table M5/M6, milestones M5-M7)",
                    display_ref(r)
                ));
            }
            for r in spec.iter().copied().filter(|r| is_valid_reference(*r)) {
                if let Some(e) = violates_7b(r, gate) {
                    errors.push(format!("{id}: rule 7b: {e}"));
                }
            }
        }
        for n in d12.iter().filter(|n| **n != D12_LINE) {
            errors.push(format!(
                "{id}: rule 7: `{D12}{n}` is not a D-12 anchor (only `{D12}{D12_LINE}`)"
            ));
        }
        let anchored = spec
            .iter()
            .copied()
            .any(|r| is_valid_reference(r) && violates_7b(r, gate).is_none())
            || d12.contains(&D12_LINE)
            || anchored_e24;
        // References that only fall because of rule 7b are already reported above; one message per cause.
        let fails_7b = spec
            .iter()
            .any(|r| is_valid_reference(*r) && violates_7b(*r, gate).is_some());
        if !anchored && !exception && !fails_7b {
            errors.push(format!(
                "{id}: rule 7: column \"Dihapus di\" without anchor: no valid `SPEC.md:<n>` or `{D12}{D12_LINE}`, and \
                 not listed in the ADR 0003 table \"{ADR_EXCEPTIONS}\" (E-15 condition 2): {:?}",
                row.removed
            ));
        }
        let phrase = row.removed.to_lowercase().contains(EXCEPTION_PHRASE);
        if phrase && !exception {
            errors.push(format!(
                "{id}: rule 7: column \"Dihapus di\" mentions \"{EXCEPTION_PHRASE}\" but the ID is not in the table \
                 \"{ADR_EXCEPTIONS}\" of ADR 0003"
            ));
        }
        if exception && !phrase {
            errors.push(format!(
                "{id}: rule 7: listed in the ADR 0003 table \"{ADR_EXCEPTIONS}\" but column \"Dihapus di\" \
                 does not mention \"{EXCEPTION_PHRASE}\""
            ));
        }
    }
    for (title, table) in [
        (ADR_EXCEPTIONS, &adr.exception),
        (ADR_SURVIVING, &adr.surviving),
    ] {
        for (id, line) in table {
            if !rows.contains_key(id) && !marked_as_removed(line) {
                errors.push(format!(
                    "{id}: rule 7: in the ADR 0003 table \"{title}\" but not in docs/stubs.md and not \
                     marked \"baris dihapus\" (review finding G2 A-3)"
                ));
            }
        }
    }
    errors
}

// ---------------------------------------------------------------------------------------------------------------
// Rule 10 (E-24, U6, M6-D19, M6 plan S1).

/// List of `karat doctor` check codes (`docs/m6/interfaces.md` section 10; created in S8 M6).
const DR_CODES_FILE: &str = "crates/karat-cli/src/doctor/codes.rs";
/// The gate that requires [`DR_CODES_FILE`] to exist if the registry names a `DR-*` code.
const DR_GATE: u32 = 6;
/// The only row that may be anchored to `SPEC.md:445` (the leftover empty `branch`/`commit`, `docs/m6/plan.md` 4.1).
const ROW_445: &str = "S-BOOT-19";

/// The M6 row of the core controller table in `SPEC.md`: DocTypes that must be ported, so never "Saat dibutuhkan".
const CORE_TABLE_LINE: usize = 412;
/// The M7 milestone line in `SPEC.md` (the anchor of work moved through an erratum or a user decision).
const M7_LINE: u32 = 577;
/// Repo state that rule 10 reads; tests fill it in themselves.
struct ContextE24<'a> {
    gate: Option<u32>,
    /// The status of ADR 0010 is acceptance by the user ([`status_accepted`]).
    adr_0010_accepted: bool,
    /// Content of [`DR_CODES_FILE`], if the file exists.
    dr_codes: Option<&'a str>,
    /// DocTypes of the M6 core controller table ([`core_doctypes`]).
    core_names: &'a [String],
    /// Names of all standard DocTypes ([`standard_doctypes`]).
    defaults: &'a [String],
}

/// The DocTypes in [`CORE_TABLE_LINE`]. "Workflow and its derivatives" becomes "Workflow"; [`mentioned_core`]
/// recognises the derivatives.
fn core_doctypes(spec: &str) -> Vec<String> {
    let line = spec.lines().nth(CORE_TABLE_LINE - 1).unwrap_or("");
    let cells = split_cells(line);
    assert_eq!(
        cells.first().copied(),
        Some("M6"),
        "SPEC.md:{CORE_TABLE_LINE} is no longer the M6 row of the core controller table: {line:?}"
    );
    cells[1]
        .split(',')
        .map(|n| n.trim().trim_end_matches(" dan turunannya").to_owned())
        .collect()
}

/// Names of all standard DocTypes (`karat_doc::controller::CORE_MANIFEST_JSON`, from
/// `oracle/scripts/gen_core_controllers.py`): this tells "Auto Email Report" apart from "Report".
fn standard_doctypes() -> Vec<String> {
    use karat_doc::controller::{CORE_MANIFEST_JSON, parse_core_manifest};
    let manifest = parse_core_manifest(CORE_MANIFEST_JSON).unwrap();
    manifest.doctypes.into_keys().collect()
}

/// DocTypes of the core controller table that a text names, on word boundaries. At every position the longest standard
/// DocType name wins, so "Auto Email Report" and "Prepared Report" are not "Report". Names that start with "Workflow "
/// count as core ("Workflow and its derivatives"). "DocType" followed by a lower-case word ("DocType di luar tabel",
/// "DocType bawaan") is prose, except for the conjunctions "dan"/"atau" (and/or).
fn mentioned_core<'a>(text: &'a str, core_names: &[String], defaults: &[String]) -> Vec<&'a str> {
    let mut out = Vec::new();
    let mut skip_to = 0;
    for (i, _) in text.char_indices() {
        if i < skip_to || text[..i].chars().next_back().is_some_and(is_word) {
            continue;
        }
        let item_name = defaults
            .iter()
            .chain(core_names)
            .filter(|n| {
                text[i..]
                    .strip_prefix(n.as_str())
                    .is_some_and(|remaining| !remaining.chars().next().is_some_and(is_word))
            })
            .map(String::len)
            .max();
        let Some(n) = item_name else { continue };
        skip_to = i + n;
        let item_name = &text[i..skip_to];
        if !core_names.iter().any(|x| x == item_name) && !item_name.starts_with("Workflow ") {
            continue;
        }
        if item_name == "DocType" {
            let word: String = text[skip_to..]
                .strip_prefix(' ')
                .unwrap_or("")
                .chars()
                .take_while(|c| is_word(*c))
                .collect();
            if word.starts_with(char::is_lowercase) && word != "dan" && word != "atau" {
                continue;
            }
        }
        out.push(item_name);
    }
    out
}

/// Whether a part of a cell refers to [`M7_LINE`], also as a continuation `` `:577` `` or inside a range.
fn refers_to_m7(part: &str) -> bool {
    let continuation = format!(":{M7_LINE}");
    references(part)
        .0
        .iter()
        .any(|r| (r.from..=r.until).contains(&M7_LINE))
        || part.match_indices(&continuation).any(|(i, w)| {
            !part[i + w.len()..]
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_digit())
        })
}

/// Whether a part of a cell names the basis for moving to another milestone: an erratum `E-<n>`, a user item `U<n>` or
/// `U-<letter><n>`; for a "hardening" part also a decision `K<n>` or `K-...<n>`.
fn has_basis(part: &str) -> bool {
    let hardening = part.to_lowercase().contains("hardening");
    part.split(|c: char| !is_word(c) && c != '-').any(|token| {
        let is_number = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit());
        let ends_with_digit = |s: &str| s.ends_with(|c: char| c.is_ascii_digit());
        token.strip_prefix("E-").is_some_and(is_number)
            || token.strip_prefix('U').is_some_and(|s| {
                is_number(s)
                    || s.strip_prefix('-').is_some_and(|s| {
                        s.starts_with(|c: char| c.is_ascii_uppercase()) && ends_with_digit(s)
                    })
            })
            || hardening
                && token
                    .strip_prefix('K')
                    .is_some_and(|s| is_number(s) || s.starts_with('-') && ends_with_digit(s))
    })
}

/// `DR-*` codes in a text: `DR-` and then segments of capital letters/digits separated by `-`, on word boundaries
/// (`DR-ATTQ`, `DR-EV-02`, `DR-SCHED-EVENT`). `DR-*` itself and `XDR-A` are not codes.
fn dr_codes(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for (i, _) in text.match_indices("DR-") {
        let before = text[..i].chars().next_back();
        if before.is_some_and(|c| is_word(c) || c == '-') {
            continue;
        }
        let code_value: String = text[i..]
            .chars()
            .take_while(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || *c == '-')
            .collect();
        let code_value = code_value.trim_end_matches('-');
        if code_value.len() > 3 {
            out.push(code_value.to_owned());
        }
    }
    out
}

/// Whether the ADR status is acceptance by the user (R0B-5): the first word after `Status:` is "diterima" (accepted),
/// that line names "user", and the status paragraph contains neither "menunggu" (waiting) nor "belum" (not yet). Valid
/// example: `Status: **diterima** user 23 Desember 2026`. "diterima ORCH", "berlaku bila diterima" (applies if
/// accepted), and "opsi A diterima user" (option A accepted by the user) are not acceptance for this test.
fn status_accepted(adr: &str) -> bool {
    let mut lines = adr.lines().skip_while(|l| status_adr(l).is_none());
    let Some(status) = lines.next().and_then(status_adr) else {
        return false;
    };
    let word = |s: &str| -> Vec<String> {
        s.to_lowercase()
            .split(|c: char| !is_word(c))
            .filter(|w| !w.is_empty())
            .map(str::to_owned)
            .collect()
    };
    let initial = word(status);
    let continuation = lines
        .take_while(|l| {
            let l = l.trim_start();
            !l.is_empty() && !l.starts_with(['#', '|']) && !l.starts_with("- ")
        })
        .flat_map(word);
    initial.first().is_some_and(|w| w == "diterima")
        && initial.iter().any(|w| w == "user")
        && !initial
            .iter()
            .cloned()
            .chain(continuation)
            .any(|w| w == "menunggu" || w == "belum")
}

/// The text after `Status:` in the ADR status line (`Status: ...`, `- Status: ...`, `**Status**: ...`).
fn status_adr(line: &str) -> Option<&str> {
    line.trim_start_matches(['-', ' ', '*'])
        .strip_prefix("Status")?
        .trim_start_matches('*')
        .strip_prefix(':')
}

/// Rule 10 for all rows: a message per violation.
fn check_e24(rows: &BTreeMap<String, Row>, ctx: &ContextE24<'_>) -> Vec<String> {
    let mut errors = Vec::new();
    for (id, row) in rows {
        let cell = &row.removed;
        for part in cell.split(';') {
            if refers_to_m7(part) && !has_basis(part) {
                errors.push(format!(
                    "{id}: rule 10: part anchored to `SPEC.md:{M7_LINE}` without a basis: errata `E-<n>` or user item \
                     `U<n>` (\"hardening\" part: a decision `K...` is allowed) (E-24, E-29): {:?}",
                    part.trim()
                ));
            }
            let mentions = part.to_lowercase().matches("saat dibutuhkan").count();
            if mentions == 0 {
                continue;
            }
            if part.matches(WHEN_NEEDED).count() != mentions {
                errors.push(format!(
                    "{id}: rule 10: \"Saat dibutuhkan\" must have exactly the form \"{WHEN_NEEDED}\" (E-24): {:?}",
                    part.trim()
                ));
            }
            if dr_codes(part).is_empty() {
                errors.push(format!(
                    "{id}: rule 10: \"Saat dibutuhkan\" part without a `DR-*` code of a `karat doctor` check (E-24): {:?}",
                    part.trim()
                ));
            }
            let core_names = mentioned_core(part, ctx.core_names, ctx.defaults);
            if !core_names.is_empty() {
                errors.push(format!(
                    "{id}: rule 10: \"Saat dibutuhkan\" part names DocTypes of the M6 core controller table \
                     (`SPEC.md:{CORE_TABLE_LINE}`), which must be ported (E-24): {}",
                    core_names.join(", ")
                ));
            }
        }
        let code_value: BTreeSet<String> = dr_codes(cell).into_iter().collect();
        match ctx.dr_codes {
            Some(text) => {
                for k in code_value
                    .iter()
                    .filter(|k| !text.contains(&format!("\"{k}\"")))
                {
                    errors.push(format!(
                        "{id}: rule 10: code `{k}` is not a literal in {DR_CODES_FILE} (E-24)"
                    ));
                }
            }
            None if !code_value.is_empty() && ctx.gate.is_some_and(|n| n >= DR_GATE) => {
                errors.push(format!(
                    "{id}: rule 10: {DR_CODES_FILE} is missing, so code {} cannot be proven (required since gate \
                     M{DR_GATE}, E-24)",
                    code_value.into_iter().collect::<Vec<_>>().join(", ")
                ));
            }
            None => {}
        }
        if !ctx.adr_0010_accepted && permanent_anchors(cell).0.contains(&45) {
            errors.push(format!(
                "{id}: rule 10: `{PERMANENT_Q1}` is only valid if the status of docs/adr/0010-*.md is \"diterima\" by the user (E-24, U12)"
            ));
        }
        if id != ROW_445
            && references(cell)
                .0
                .iter()
                .any(|r| (r.from..=r.until).contains(&445))
        {
            errors.push(format!(
                "{id}: rule 10: `SPEC.md:445` is only valid for {ROW_445} (no git checkout of apps, E-24)"
            ));
        }
    }
    errors
}

/// Content of `docs/adr/0010-*.md`, if it exists.
fn adr_0010_text() -> Option<String> {
    let file = std::fs::read_dir(root().join("docs/adr"))
        .unwrap()
        .filter_map(Result::ok)
        .find(|e| {
            let item_name = e.file_name().to_string_lossy().into_owned();
            item_name.starts_with("0010-") && item_name.ends_with(".md")
        })?;
    Some(std::fs::read_to_string(file.path()).unwrap())
}

/// Rule 10 against `docs/stubs.md` (always strict; the check that a `DR-*` code exists follows the gate).
#[test]
fn rule_10_registry() {
    let gate = parse_gate(&std::env::var("KARAT_STUB_GATE").unwrap_or_default()).unwrap();
    let code_value = std::fs::read_to_string(root().join(DR_CODES_FILE)).ok();
    let core_names = core_doctypes(&std::fs::read_to_string(root().join("SPEC.md")).unwrap());
    let defaults = standard_doctypes();
    let errors = check_e24(
        &registry(),
        &ContextE24 {
            gate,
            adr_0010_accepted: adr_0010_text().is_some_and(|t| status_accepted(&t)),
            dr_codes: code_value.as_deref(),
            core_names: &core_names,
            defaults: &defaults,
        },
    );
    assert!(
        errors.is_empty(),
        "stub registry violates rule 10 (E-24, gate {gate:?}):\n{}",
        errors.join("\n")
    );
}

/// Rule 10 (and rules 5, 7, 7b for the E-24 forms) against test registries.
#[test]
fn rule_10_test_registry() {
    let adr = parse_adr(&test_adr("", "")).unwrap();
    let code_value = "pub const CODES: &[&str] = &[\"DR-NOTIF\", \"DR-EV-02\", \"DR-EV-021\"];";
    let core_names = core_doctypes(&std::fs::read_to_string(root().join("SPEC.md")).unwrap());
    assert_eq!(
        core_names,
        [
            "DocType",
            "Module Def",
            "Workflow",
            "Report",
            "Print Format",
            "Email Queue",
            "Email Account",
            "Patch Log"
        ]
    );
    let defaults = standard_doctypes();
    assert!(
        core_names.iter().all(|n| defaults.contains(n)),
        "{core_names:?}"
    );
    let fixture = |id: &str, removed: &str| {
        parse_registry(&format!(
            "{HEADER}| {id} | `x` | a | g | D-4 | {removed} |\n"
        ))
    };
    let complete = |gate| ContextE24 {
        gate,
        adr_0010_accepted: true,
        dr_codes: Some(code_value),
        core_names: &core_names,
        defaults: &defaults,
    };

    // Valid at any gate: rules 5, 6, 7, 7b, and 10 are all silent.
    for (id, removed) in [
        ("S-TES-01", "Saat dibutuhkan (`SPEC.md:406`), `DR-NOTIF`"),
        (
            "S-TES-01",
            "Notification: Saat dibutuhkan (`SPEC.md:406`) (`DR-NOTIF`); Webhook: Saat dibutuhkan (`SPEC.md:406`) \
             (`DR-EV-02`); hook app Saat app (`docs/m1/decisions.md:23`)",
        ),
        ("S-TES-01", "Permanen (SPEC.md:45) (Q1, ADR 0010)"),
        // DocTypes outside the core table whose name contains a core name, and "DocType" as prose.
        (
            "S-TES-01",
            "Auto Email Report, System Health Report: Saat dibutuhkan (`SPEC.md:406`), `DR-NOTIF` (DocType di luar \
             tabel controller inti)",
        ),
        ("S-TES-01", "Permanen (SPEC.md:71); Permanen (SPEC.md:72)"),
        (
            "S-BOOT-19",
            "Permanen (SPEC.md:445) (`branch`/`commit` kosong)",
        ),
    ] {
        let rows = fixture(id, removed);
        for gate in [None, Some(5), Some(6), Some(9)] {
            let mut errs = check_removed(&rows, gate);
            errs.extend(check_anchors(&rows, &adr, gate));
            errs.extend(check_e24(&rows, &complete(gate)));
            assert!(errs.is_empty(), "{removed} @ {gate:?}: {errs:?}");
        }
    }

    // Moved to M7 with a basis; a core name in another part of the cell does not affect the "Saat dibutuhkan" part.
    for removed in [
        "Print Format M7 (`SPEC.md:577`, E-29); Webhook Saat dibutuhkan (`SPEC.md:406`), `DR-EV-02`",
        "M7 (`SPEC.md:577`, U8)",
        "M7 (email workflow, U-W3 `SPEC.md:577`)",
        "M7 hardening (`SPEC.md:577`, aturan K32)",
        "M7 (hardening `SPEC.md:577`, K-G2-5)",
        "M7 (`SPEC.md:81`)",
    ] {
        let errs = check_e24(&fixture("S-TES-01", removed), &complete(Some(6)));
        assert!(errs.is_empty(), "{removed}: {errs:?}");
    }

    // One rule 10 violation per row.
    for (removed, pattern) in [
        ("Saat dibutuhkan (`SPEC.md:406`)", "without a `DR-*` code"),
        (
            "Saat dibutuhkan (`SPEC.md:406`), kode `DR-*` menyusul",
            "without a `DR-*` code",
        ),
        // A code in another part does not cover a "Saat dibutuhkan" part that names no code.
        (
            "Saat dibutuhkan (`SPEC.md:406`); M7 (`SPEC.md:577`, E-29, `DR-NOTIF`)",
            "without a `DR-*` code",
        ),
        (
            "Saat dibutuhkan (`DR-NOTIF`); M7 (`SPEC.md:577`, E-29)",
            "exactly the form",
        ),
        (
            "saat dibutuhkan (`SPEC.md:406`), `DR-NOTIF`",
            "exactly the form",
        ),
        (
            "Saat dibutuhkan (SPEC.md:406), `DR-NOTIF`",
            "exactly the form",
        ),
        (
            "Saat dibutuhkan (`SPEC.md:412`), `DR-NOTIF`",
            "exactly the form",
        ),
        (
            "Saat dibutuhkan (`SPEC.md:406`), `DR-ATTQ`",
            "`DR-ATTQ` is not a literal",
        ),
        // A prefix of an existing code is not that code.
        (
            "Saat dibutuhkan (`SPEC.md:406`), `DR-EV-0`",
            "`DR-EV-0` is not a literal",
        ),
        ("Permanen (SPEC.md:445)", "only valid for S-BOOT-19"),
        (
            "M7 (`SPEC.md:577`, `:445`, E-29)",
            "only valid for S-BOOT-19",
        ),
        // R0B-5: a DocType of the core controller table cannot be "Saat dibutuhkan".
        (
            "Print Format: Saat dibutuhkan (`SPEC.md:406`), `DR-NOTIF`",
            "must be ported (E-24): Print Format",
        ),
        (
            "Workflow, Report, Print Format, Email Account, DocType: Saat dibutuhkan (`SPEC.md:406`), `DR-NOTIF`",
            "must be ported (E-24): Workflow, Report, Print Format, Email Account, DocType",
        ),
        (
            "controller Workflow Transition Saat dibutuhkan (`SPEC.md:406`), `DR-NOTIF`",
            "must be ported (E-24): Workflow Transition",
        ),
        (
            "Webhook Saat dibutuhkan (`SPEC.md:406`), `DR-EV-02`, juga DocType dan Patch Log",
            "must be ported (E-24): DocType, Patch Log",
        ),
        // R0B-5: moved to M7 without a basis. A U+ code, a UUID, and a stub ID are not a basis; K only for hardening.
        ("M7 (`SPEC.md:577`)", "without a basis"),
        ("M7 hardening (`SPEC.md:577`)", "without a basis"),
        ("M7 (`SPEC.md:577`, K-M6-3)", "without a basis"),
        ("M7 (`SPEC.md:579`, `:577`)", "without a basis"),
        ("M7 (`SPEC.md:576-578`)", "without a basis"),
        (
            "M7 (`SPEC.md:577`, UUID, U+0041, S-DESK-04, M4-D13)",
            "without a basis",
        ),
        // A basis in another part does not cover it.
        (
            "M7 (`SPEC.md:79`, E-29); M7 (`SPEC.md:577`)",
            "without a basis",
        ),
    ] {
        let errs = check_e24(&fixture("S-TES-09", removed), &complete(None));
        assert_eq!(errs.len(), 1, "{removed}: {errs:?}");
        assert!(
            errs[0].starts_with("S-TES-09: rule 10:") && errs[0].contains(pattern),
            "{removed}: {errs:?}"
        );
    }

    // `:45` permanent without an accepted ADR 0010.
    let rows = fixture("S-TES-09", "Permanen (SPEC.md:45)");
    let errs = check_e24(
        &rows,
        &ContextE24 {
            gate: None,
            adr_0010_accepted: false,
            dr_codes: Some(code_value),
            core_names: &core_names,
            defaults: &defaults,
        },
    );
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert!(errs[0].contains("docs/adr/0010-*.md"), "{errs:?}");

    // The code file does not exist yet: skipped up to the M5 gate, fails from M6 on; rows without a code are not
    // affected.
    let rows = fixture("S-TES-09", "Saat dibutuhkan (`SPEC.md:406`), `DR-NOTIF`");
    let without_code = fixture("S-TES-09", "M7 (`SPEC.md:577`, E-29)");
    for (gate, failed) in [
        (None, false),
        (Some(5), false),
        (Some(6), true),
        (Some(7), true),
    ] {
        let ctx = ContextE24 {
            gate,
            adr_0010_accepted: false,
            dr_codes: None,
            core_names: &core_names,
            defaults: &defaults,
        };
        let errs = check_e24(&rows, &ctx);
        assert_eq!(errs.len(), usize::from(failed), "{gate:?}: {errs:?}");
        assert!(errs.iter().all(|e| e.contains("missing")), "{errs:?}");
        assert!(check_e24(&without_code, &ctx).is_empty());
    }

    // Other references in a cell that contains the phrase are still checked by rules 7 and 7b, also a continuation
    // `:<n>`.
    let rows = fixture(
        "S-TES-09",
        "Saat dibutuhkan (`SPEC.md:406`), `DR-NOTIF`; M6 (`:412`); lain (`:336`)",
    );
    let errs: Vec<String> = check_anchors(&rows, &adr, Some(6));
    assert_eq!(errs.len(), 2, "{errs:?}");
    assert!(errs.iter().any(|e| e.contains("rule 7: `SPEC.md:336`")));
    assert!(errs.iter().any(|e| e.contains("rule 7b: `SPEC.md:412`")));

    assert_eq!(
        dr_codes("`DR-SS-00`..`DR-SS-05`, DR-SCHED-EVENT. XDR-A, A-DR-B, DR-*, DR-, DR-x"),
        ["DR-SS-00", "DR-SS-05", "DR-SCHED-EVENT"]
    );
    for (text, expected) in [
        ("# ADR\n\nStatus: diterima user (22 Des 2026)\n", true),
        (
            "# ADR\n\nStatus: **diterima**. Diputuskan user\n\nMenunggu S2.\n",
            true,
        ),
        (
            "# ADR\n\n- Status: **diterima user 23 Desember 2026**\n- Konteks: belum ada\n",
            true,
        ),
        (
            "# ADR\n\nStatus: **diterima (A\u{2032})** user: Server Script tidak didukung\n",
            true,
        ),
        // R0B-5: conditional acceptance, acceptance by ORCH, and a status that is still waiting.
        (
            "# ADR\n\nStatus: diajukan ke user; berlaku bila diterima\n",
            false,
        ),
        ("# ADR\n\nStatus: diterima ORCH, menunggu user\n", false),
        ("# ADR\n\nStatus: diterima ORCH\n", false),
        (
            "# ADR\n\nStatus: diterima ORCH atas nama user,\n  menunggu jawaban\n",
            false,
        ),
        ("# ADR\n\nStatus: diterima, belum dijawab user\n", false),
        ("# ADR\n\nStatus: opsi A diterima user\n", false),
        ("# ADR\n\nStatus: usulan\n\nStatus: diterima\n", false),
        ("# ADR\n\nStatus: usulan, menunggu diterima user\n", false),
        ("# ADR\n\nStatus: belum diterima\n", false),
        ("# ADR\n\nStatus: ditolak\n", false),
        ("# ADR\n\nditerima\n", false),
    ] {
        assert_eq!(status_accepted(text), expected, "{text:?}");
    }
}

/// `D-4` as a word (not part of `D-40`, `S-D-4x`, or `M4-D13`) in a text.
fn mentions_d4(text: &str) -> bool {
    text.match_indices("D-4").any(|(i, _)| {
        let before = text[..i].chars().next_back();
        let after = text[i + 3..].chars().next();
        !before.is_some_and(|c| is_word(c) || c == '-')
            && !after.is_some_and(|c| c.is_ascii_digit())
    })
}

/// Rule 8: a `diam` row that mentions D-4 in Perilaku or Guard (the Kelas value itself is enforced while parsing).
fn check_class(rows: &BTreeMap<String, Row>) -> Vec<String> {
    rows.iter()
        .filter(|(_, row)| row.class == Class::Silent && mentions_d4(&row.guard_behaviour))
        .map(|(id, _)| {
            format!(
                "{id}: rule 8: class `diam` but column Perilaku/Guard mentions D-4 (its class is `D-4+diam`, \
                 E-15 condition 3)"
            )
        })
        .collect()
}

/// Rule 9: the word `dinilai` (any case, on word boundaries) in any cell.
fn check_assessed(rows: &BTreeMap<String, Row>) -> Vec<String> {
    let mut errors = Vec::new();
    for (id, row) in rows {
        for cell in &row.sel {
            let lower = cell.to_lowercase();
            let present = lower.match_indices("dinilai").any(|(i, w)| {
                !lower[..i].chars().next_back().is_some_and(is_word)
                    && !lower[i + w.len()..].chars().next().is_some_and(is_word)
            });
            if present {
                errors.push(format!(
                    "{id}: rule 9: cell contains \"dinilai\" (M4 decision not taken yet): {:?}",
                    cell.chars().take(160).collect::<String>()
                ));
                break;
            }
        }
    }
    errors
}

/// Rules 7-9 together (7b if the gate is >= M5), in rule order.
fn check_e15(rows: &BTreeMap<String, Row>, adr: &Adr, gate: Option<u32>) -> Vec<String> {
    let mut errors = check_anchors(rows, adr, gate);
    errors.extend(check_class(rows));
    errors.extend(check_assessed(rows));
    errors
}

fn adr_text() -> String {
    std::fs::read_to_string(root().join("docs/adr/0003-stub-m1-melewati-m4.md")).unwrap()
}

/// Mode of rules 7-9: strict if the gate is >= M4; a report if `KARAT_STUB_REPORT=1`; otherwise not run.
#[derive(Debug, PartialEq, Eq)]
enum ModeE15 {
    Strict,
    Report,
    Off,
}

fn mode_e15(gate: Option<u32>, report: &str) -> ModeE15 {
    if gate.is_some_and(|n| n >= 4) {
        ModeE15::Strict
    } else if report.trim() == "1" {
        ModeE15::Report
    } else {
        ModeE15::Off
    }
}

/// Registry summary for the report: number of rows per class and per anchor form.
fn summary(rows: &BTreeMap<String, Row>, adr: &Adr) -> String {
    let class = |k: Class| rows.values().filter(|r| r.class == k).count();
    let silent: Vec<&str> = rows
        .iter()
        .filter(|(_, r)| r.class != Class::D4)
        .map(|(id, _)| id.as_str())
        .collect();
    let when_needed: Vec<&str> = rows
        .iter()
        .filter(|(_, r)| r.removed.contains(WHEN_NEEDED))
        .map(|(id, _)| id.as_str())
        .collect();
    let exception: Vec<&str> = rows
        .keys()
        .filter(|id| adr.exception.contains_key(*id))
        .map(String::as_str)
        .collect();
    format!(
        "registry {} rows; class D-4 {}, diam {}, D-4+diam {}; accepted risks (diam, D-4+diam): {}; named cost \
         exceptions ({}): {}; when needed ({}): {}",
        rows.len(),
        class(Class::D4),
        class(Class::Silent),
        class(Class::D4Silent),
        silent.join(", "),
        exception.len(),
        exception.join(", "),
        when_needed.len(),
        when_needed.join(", ")
    )
}

/// Rules 7-9 against `docs/stubs.md` and ADR 0003 (M4-D13 c). Strict with `KARAT_STUB_GATE` >= M4; the report
/// (`KARAT_STUB_REPORT=1`) is printed straight to the stderr of the process (not captured by libtest) so that it shows
/// in the CI log.
#[test]
fn rules_7_8_9_registry() {
    use std::io::Write;
    let gate = parse_gate(&std::env::var("KARAT_STUB_GATE").unwrap_or_default()).unwrap();
    let mode = mode_e15(
        gate,
        &std::env::var("KARAT_STUB_REPORT").unwrap_or_default(),
    );
    let rows = registry();
    let adr = match parse_adr(&adr_text()) {
        Ok(a) => a,
        Err(e) => panic!("the ADR 0003 tables cannot be parsed:\n{}", e.join("\n")),
    };
    let errors = check_e15(&rows, &adr, gate);
    match mode {
        ModeE15::Strict => assert!(
            errors.is_empty(),
            "stub registry violates rules 7-9 (E-15 conditions 2-3, gate {gate:?}):\n{}",
            errors.join("\n")
        ),
        ModeE15::Report => {
            let mut err = std::io::stderr().lock();
            let _ = writeln!(
                err,
                "stub_registry rules 7-9 (KARAT_STUB_REPORT=1, report): {} violations; {}",
                errors.len(),
                summary(&rows, &adr)
            );
            for e in &errors {
                let _ = writeln!(err, "  {e}");
            }
        }
        ModeE15::Off => {}
    }
}

/// The lines of the valid ranges [`VALID_SPEC`] still contain their markers, so that an edit of SPEC that shifts lines
/// does not silently change the meaning of an anchor (M4-D13 c). The ranges do not overlap and `:410` (the M4
/// controllers) is not valid.
#[test]
fn spec_ranges_still_contain_their_markers() {
    let spec = std::fs::read_to_string(root().join("SPEC.md")).unwrap();
    let lines: Vec<&str> = spec.lines().collect();
    let line = |n: u32| lines.get(n as usize - 1).copied().unwrap_or("");
    for r in VALID_SPEC {
        assert!(r.from <= r.until, "{}", r.reason);
        for (n, p) in r.marker {
            assert!(
                line(*n).contains(p),
                "SPEC.md:{n} ({}) no longer contains {p:?}: {:?}",
                r.reason,
                line(*n)
            );
        }
    }
    for w in VALID_SPEC.windows(2) {
        assert!(w[0].until < w[1].from, "ranges overlap");
    }
    for n in VALID_PERMANENT {
        assert!(valid_range(n).is_some(), "E-21 anchor SPEC.md:{n}");
    }
    for n in [
        36, 44, 46, 70, 75, 285, 298, 305, 336, 349, 352, 354, 410, 443, 444, 446, 529, 542, 548,
    ] {
        assert!(
            valid_range(n).is_none(),
            "SPEC.md:{n} is not an anchor > M4"
        );
    }
    // D-12 is still on line 23 of the M1 decision document.
    let m1 = std::fs::read_to_string(root().join("docs/m1/decisions.md")).unwrap();
    let d12 = m1.lines().nth(D12_LINE as usize - 1).unwrap_or("");
    assert!(
        d12.contains("D-12"),
        "docs/m1/decisions.md:23 is not D-12: {d12:?}"
    );
}

/// The item milestone table of rule 7b (M5-D19 a) covers every line of the valid ranges, does not overlap, and matches
/// the milestone markers in `SPEC.md`: FRs marked `(M5)`/`(M6)`, controller table cells `| M<n> |`, titles of milestone
/// sections, and the per-line exceptions of the SDK and CLI section (FR-CLI-1 through U7, FR-CLI-5/9/10).
#[test]
fn milestone_items_match_spec() {
    let spec = std::fs::read_to_string(root().join("SPEC.md")).unwrap();
    let lines: Vec<&str> = spec.lines().collect();
    let line = |n: u32| lines.get(n as usize - 1).copied().unwrap_or("");
    for w in MILESTONE_ITEMS.windows(2) {
        assert!(
            w[0].0 <= w[0].1 && w[0].1 < w[1].0,
            "the item table overlaps: {w:?}"
        );
    }
    for r in VALID_SPEC {
        for n in r.from..=r.until {
            assert!(
                MILESTONE_ITEMS
                    .iter()
                    .any(|(a, b, _)| (*a..=*b).contains(&n)),
                "SPEC.md:{n} ({}) without a milestone item of rule 7b",
                r.reason
            );
        }
    }
    // Explicit markers per key line.
    for (n, p, m) in [
        (34, "| D9 | Server Script", Item::Milestone(6)),
        (45, "Spike dilakukan di M6", Item::Milestone(6)),
        (71, "app Python apa pun", Item::Permanent),
        (72, "Kompatibilitas API Python", Item::Permanent),
        (73, "Studio", Item::Permanent),
        (74, "Modul website", Item::Permanent),
        (77, "Ditunda ke M7", Item::Milestone(7)),
        (80, "Terjemahan", Item::Milestone(7)),
        (329, "**FR-AUTH-6**", Item::Milestone(5)),
        (330, "**FR-AUTH-7**", Item::Milestone(5)),
        (363, "(M5, FR-JOB-4 di M6)", Item::Milestone(5)),
        (367, "**FR-JOB-1**", Item::Milestone(5)),
        (369, "**FR-JOB-3**", Item::Milestone(5)),
        (370, "**FR-JOB-4**", Item::Milestone(6)),
        (381, "FR-CLI-5, 9, dan 10 di M5", Item::Milestone(5)),
        (383, "**FR-SDK-1**", Item::Milestone(6)),
        (388, "**FR-CLI-1**", Item::Milestone(5)),
        (389, "**FR-CLI-2**", Item::Milestone(6)),
        (392, "**FR-CLI-5**", Item::Milestone(5)),
        (396, "**FR-CLI-9**", Item::Milestone(5)),
        (397, "**FR-CLI-10**", Item::Milestone(5)),
        (398, "**FR-CLI-11**", Item::Milestone(6)),
        (402, "**FR-CLI-15**", Item::Milestone(6)),
        (404, "### Controller inti yang di-port", Item::Heading),
        (406, "hanya untuk DocType yang dibutuhkan", Item::Heading),
        (410, "| M4 | File |", Item::Milestone(4)),
        (411, "| M5 | User", Item::Milestone(5)),
        (412, "| M6 | DocType", Item::Milestone(6)),
        (445, "checkout git app", Item::Permanent),
        (460, "| NFR-1 |", Item::Permanent),
        (552, "### M5:", Item::Milestone(5)),
        (564, "### M6:", Item::Milestone(6)),
        (577, "### M7: hardening", Item::Milestone(7)),
    ] {
        assert!(
            line(n).contains(p),
            "SPEC.md:{n} no longer contains {p:?}: {:?}",
            line(n)
        );
        assert_eq!(item_at(n), m, "SPEC.md:{n}");
    }
    // Every FR marked `(M<n>)` and every unmarked FR of the SDK/CLI section (M6 by the title `:381`) in the valid
    // ranges.
    for r in VALID_SPEC {
        for n in r.from..=r.until {
            let l = line(n);
            for m in 5..=7 {
                if l.contains(&format!("(M{m})")) || l.starts_with(&format!("| M{m} |")) {
                    assert_eq!(item_at(n), Item::Milestone(m), "SPEC.md:{n}: {l:?}");
                }
            }
            if (383..=402).contains(&n) && l.starts_with("- **FR-") && !l.contains("(M5)") {
                let pulled_forward = n == 388 || n == 396 || n == 397;
                let m = if pulled_forward { 5 } else { 6 };
                assert_eq!(item_at(n), Item::Milestone(m), "SPEC.md:{n}: {l:?}");
            }
        }
    }
}

/// Rule 7b against test registries (M5-D19 a): milestone-aware references pass/fail per gate; not active below
/// M5, so the M4 gate does not change.
#[test]
fn rule_7b_test_registry() {
    let adr = parse_adr(&test_adr("| S-TES-50 | Phone | biaya | disetujui |\n", "")).unwrap();
    // ("Dihapus di" cell, the smallest gate that rejects it; None = never rejected by 7b up to M9).
    let case: [(&str, Option<u32>); 27] = [
        ("M6 (`SPEC.md:411`)", Some(5)),
        // K-M5-77 G4A-6: the SDK and CLI title `:381` contains M5 items (FR-CLI-5/9/10), so it holds nothing at M5;
        // FR-SDK (`:383-387`) stays M6.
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
        // E-24: `:406` and `:45` are only valid in their exact forms; bare, they are still a head and an M6 item.
        ("M7 (`SPEC.md:406`)", Some(5)),
        ("Saat dibutuhkan (SPEC.md:406), `DR-NOTIF`", Some(5)),
        ("Saat dibutuhkan (`SPEC.md:406`), `DR-NOTIF`", None),
        (
            "Saat dibutuhkan (`SPEC.md:406`), `DR-NOTIF`; M7 (`SPEC.md:406`)",
            Some(5),
        ),
        ("M6 (spike Q1 `SPEC.md:45`)", Some(6)),
        ("Permanen (SPEC.md:45)", None),
        ("Permanen (SPEC.md:71); Permanen (SPEC.md:72)", None),
        ("Permanen (SPEC.md:445)", None),
    ];
    for (removed, reject) in case {
        let rows = parse_registry(&format!(
            "{HEADER}| S-TES-40 | `crates/x/src/a.rs` | a | g | D-4 | {removed} |\n"
        ));
        for gate in [None, Some(4), Some(5), Some(6), Some(7), Some(9)] {
            let errs: Vec<String> = check_anchors(&rows, &adr, gate)
                .into_iter()
                .filter(|e| e.starts_with("S-TES-40:"))
                .collect();
            let must_fail = matches!((gate, reject), (Some(g), Some(t)) if g >= t);
            if must_fail {
                // One message per fallen reference, all of rule 7b (without an extra "without anchor" message).
                assert!(!errs.is_empty(), "{removed} @ {gate:?}");
                assert!(
                    errs.iter()
                        .all(|e| e.contains("rule 7b") && e.contains("M5-D19 a")),
                    "{removed} @ {gate:?}: {errs:?}"
                );
            } else {
                assert!(errs.is_empty(), "{removed} @ {gate:?}: {errs:?}");
            }
        }
    }
    // K-M5-77 G4A-6, negative test from review G4: row S-ZZZ-99 anchored to title `:381` fails at the M5 gate with a
    // rule 7b message that names `SPEC.md:381` (it used to pass because the title was given M6).
    let rows = parse_registry(&format!(
        "{HEADER}| S-ZZZ-99 | `crates/x/src/a.rs` | a | g | D-4 | M6 (`SPEC.md:381`) |\n"
    ));
    let errs: Vec<String> = check_anchors(&rows, &adr, Some(5))
        .into_iter()
        .filter(|e| e.starts_with("S-ZZZ-99:"))
        .collect();
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert!(
        errs[0].contains("rule 7b") && errs[0].contains("M5") && errs[0].contains("`SPEC.md:381`"),
        "{errs:?}"
    );
    // The message names the item that holds it back: `:404-412` fails because of `| M4 |` (`:410`), for example
    // `SPEC.md:410`.
    let rows = parse_registry(&format!(
        "{HEADER}| S-TES-41 | `x` | a | g | D-4 | M6 (`SPEC.md:404-412`) |\n"
    ));
    let errs = check_anchors(&rows, &adr, Some(5));
    assert!(
        errs.iter()
            .any(|e| e.contains("M4") && e.contains("`SPEC.md:410`")),
        "{errs:?}"
    );
    // An M5 reference next to a valid D-12 still fails 7b (every reference must be valid), without a "without anchor"
    // message.
    let rows = parse_registry(&format!(
        "{HEADER}| S-TES-42 | `x` | a | g | D-4 | Saat app (`docs/m1/decisions.md:23`), M5 (`SPEC.md:355`) |\n"
    ));
    let errs: Vec<String> = check_anchors(&rows, &adr, Some(5))
        .into_iter()
        .filter(|e| e.starts_with("S-TES-42:"))
        .collect();
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert!(
        errs[0].contains("rule 7b") && errs[0].contains("SPEC.md:355"),
        "{errs:?}"
    );
    // The references of named cost exceptions are not checked (rule 7), in 7b neither.
    let rows = parse_registry(&format!(
        "{HEADER}| S-TES-50 | `x` | a | g | D-4 | M7; label (tepi `SPEC.md:411`), pengecualian biaya bernama |\n"
    ));
    assert!(
        check_anchors(&rows, &adr, Some(5)).is_empty(),
        "{:?}",
        check_anchors(&rows, &adr, Some(5))
    );
    // Item parser: a mixed range takes the smallest milestone; permanent items and heads do not lower it.
    let r = |a, b| SpecRef { from: a, until: b };
    assert_eq!(reference_item(r(411, 412)), Item::Milestone(5));
    assert_eq!(reference_item(r(73, 74)), Item::Permanent);
    assert_eq!(reference_item(r(71, 74)), Item::Permanent);
    assert_eq!(reference_item(r(406, 406)), Item::Heading);
    assert_eq!(reference_item(r(404, 409)), Item::Heading);
    assert_eq!(reference_item(r(404, 411)), Item::Milestone(4));
    assert_eq!(reference_item(r(361, 363)), Item::Milestone(5));
    assert_eq!(violates_7b(r(411, 411), Some(4)), None);
    assert_eq!(violates_7b(r(411, 411), None), None);
    assert!(violates_7b(r(411, 411), Some(5)).is_some());
}

/// Reference parser of rule 7.
#[test]
fn anchor_reference_parser() {
    let r = |a, b| SpecRef { from: a, until: b };
    assert_eq!(
        references(
            "M6 (`SPEC.md:370`, `:412`), M5 `SPEC.md:367-369`; Saat app (D-12, `docs/m1/decisions.md:23`)"
        ),
        (vec![r(370, 370), r(367, 369), r(412, 412)], vec![23])
    );
    assert_eq!(
        references("M7; label: (tepi FR-DOC-3, SPEC.md:298/305/529)"),
        (vec![r(298, 298), r(305, 305), r(529, 529)], vec![])
    );
    // A continuation `:<n>` only counts if the cell contains a SPEC reference.
    assert_eq!(references("M5 (lihat `:411`)"), (vec![], vec![]));
    assert_eq!(references("SPEC.md:"), (vec![], vec![]));
    assert!(is_valid_reference(r(404, 412)));
    assert!(is_valid_reference(r(367, 369)));
    assert!(!is_valid_reference(r(410, 412)));
    assert!(!is_valid_reference(r(410, 410)));
    assert!(!is_valid_reference(r(336, 336)));
    assert!(!is_valid_reference(r(412, 404)));
    assert!(mentions_d4("dijawab D-4."));
    assert!(mentions_d4("(D-4)"));
    assert!(!mentions_d4("DEV-40, D-41, M4-D13, S-D-4"));
}

/// Test ADR: the exception section and the section of rows that outlive M4.
fn test_adr(exception: &str, surviving: &str) -> String {
    format!(
        "# ADR\n\n## {ADR_SURVIVING}\n\n| ID | Jangkar | Kelas | Bukti |\n| --- | --- | --- | --- |\n{surviving}\n\
         ## {ADR_EXCEPTIONS}\n\n| ID | Isi | Alasan | Status |\n| --- | --- | --- | --- |\n{exception}\n\
         ## Akibat\n\n| S-TES-77 | bukan tabel bagian mana pun |\n"
    )
}

/// Rules 7-9 against a test registry and ADR: every kind of violation fails with a message that carries the ID, rows
/// that comply pass, and the mode follows the gate.
#[test]
fn rules_7_8_9_test_registry() {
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
    let adr = parse_adr(&test_adr(
        "| S-TES-05 | Phone | biaya | usulan M4, menunggu Gate 2 |\n",
        "| S-TES-01 | x | D-4 | y |\n| S-TES-90 | x | D-4 | *Status gel. 1: baris dihapus S7* |\n",
    ))
    .unwrap();
    assert_eq!(adr.exception.len(), 1);
    assert_eq!(adr.surviving.len(), 2);
    assert!(
        check_e15(&rows, &adr, None).is_empty(),
        "{:?}",
        check_e15(&rows, &adr, None)
    );

    // One violation per test row; the message names the ID and the rule.
    for (entry, pattern) in [
        (
            "| S-TES-09 | `x` | a | g | D-4 | M5 |",
            "rule 7: column \"Dihapus di\" without anchor",
        ),
        (
            "| S-TES-09 | `x` | a | g | D-4 | M5 (`SPEC.md:367`; FR-API-1 `SPEC.md:336`) |",
            "SPEC.md:336` in column",
        ),
        (
            "| S-TES-09 | `x` | a | g | D-4 | M6 (`SPEC.md:412`; File `SPEC.md:410`) |",
            "SPEC.md:410` in column",
        ),
        (
            "| S-TES-09 | `x` | a | g | D-4 | M6 (`SPEC.md:410-412`), M7 (`:80`) |",
            "SPEC.md:410-412`",
        ),
        (
            "| S-TES-09 | `x` | a | g | D-4 | Saat app (`docs/m1/decisions.md:24`), M6 `SPEC.md:383` |",
            "is not a D-12 anchor",
        ),
        (
            "| S-TES-09 | `x` | a | g | D-4 | M7 (`SPEC.md:80`); pengecualian biaya bernama |",
            "but the ID is not in the table",
        ),
        (
            "| S-TES-09 | `x` | dijawab D-4 | g | diam | M5 (`SPEC.md:367`) |",
            "rule 8",
        ),
        (
            "| S-TES-09 | `x` | a | g | D-4 | M7 (dinilai; `SPEC.md:80`) |",
            "rule 9",
        ),
        (
            "| S-TES-09 | `x` | Dinilai nanti | g | D-4 | M7 (`SPEC.md:80`) |",
            "rule 9",
        ),
    ] {
        let rows = parse_registry(&format!("{HEADER}{entry}\n"));
        let errs = check_e15(&rows, &adr, None);
        let own_errors: Vec<&String> = errs.iter().filter(|e| e.starts_with("S-TES-09:")).collect();
        assert_eq!(own_errors.len(), 1, "{entry}: {errs:?}");
        assert!(own_errors[0].contains(pattern), "{entry}: {errs:?}");
    }
    // `diam` without D-4, a word that only contains "dinilai" as a part, and a D-4+diam row that mentions D-4 pass.
    let passing = parse_registry(&format!(
        "{HEADER}\
| S-TES-09 | `x` | log diabaikan; DEV-40 | g | diam | M5 (`SPEC.md:367`) |
| S-TES-10 | `x` | dijawab D-4 | g | D-4+diam | M5 (`SPEC.md:367`); bukan penilaian, `xdinilaix` |
"
    ));
    let errs = check_e15(&passing, &adr, None);
    assert!(
        !errs
            .iter()
            .any(|e| e.starts_with("S-TES-09:") || e.starts_with("S-TES-10:")),
        "{errs:?}"
    );

    // Exception table: an ID without the phrase in the registry, and a table ID that is no longer in the registry.
    let adr2 = parse_adr(&test_adr(
        "| S-TES-01 | x | y | z |\n| S-TES-91 | x | y | z |\n",
        "| S-TES-92 | x | D-4 | **Tanpa jangkar** |\n",
    ))
    .unwrap();
    let errs = check_anchors(&rows, &adr2, None);
    assert!(
        errs.iter()
            .any(|e| e.starts_with("S-TES-01:") && e.contains("does not mention")),
        "{errs:?}"
    );
    assert!(
        errs.iter()
            .any(|e| e.starts_with("S-TES-05:") && e.contains("but the ID is not")),
        "{errs:?}"
    );
    for id in ["S-TES-91", "S-TES-92"] {
        assert!(
            errs.iter().any(|e| e.starts_with(id) && e.contains("A-3")),
            "{id}: {errs:?}"
        );
    }

    // ADR table parser: missing section, invalid ID, duplicate ID.
    let errs = parse_adr("# ADR\n\n## Konteks\n").err().unwrap_or_default();
    assert_eq!(errs.len(), 2, "{errs:?}");
    let errs = parse_adr(&test_adr(
        "| S-TES-01, S-TES-02 | x | y | z |\n| S-TES-03 | a |\n| S-TES-03 | b |\n",
        "",
    ))
    .err()
    .unwrap_or_default();
    assert!(errs.iter().any(|e| e.contains("one stub ID")), "{errs:?}");
    assert!(
        errs.iter().any(|e| e.contains("duplicate S-TES-03")),
        "{errs:?}"
    );

    // Mode: strict >= M4, report only with KARAT_STUB_REPORT=1 below M4.
    assert_eq!(mode_e15(Some(4), ""), ModeE15::Strict);
    assert_eq!(mode_e15(Some(5), "1"), ModeE15::Strict);
    assert_eq!(mode_e15(Some(3), "1"), ModeE15::Report);
    assert_eq!(mode_e15(None, " 1 "), ModeE15::Report);
    assert_eq!(mode_e15(Some(3), ""), ModeE15::Off);
    assert_eq!(mode_e15(None, "0"), ModeE15::Off);
}
