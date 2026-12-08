//! Skema skenario YAML: format SPEC.md lampiran C, diperluas (lihat `docs/difftest.md`).

use crate::path::{ExpectPath, Root};
use crate::template;
use indexmap::IndexMap;
use serde::Deserialize;
use serde_json::Value;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// Milestone bila skenario tidak menyebutnya.
pub const DEFAULT_MILESTONE: &str = "M1";

/// Variabel bawaan yang selalu tersedia di template `${...}` (nilainya per sisi).
pub const BUILTIN_VARS: &[&str] = &["host", "origin", "user", "run_id"];

/// Method HTTP yang boleh dipakai langkah. `QUERY` dipakai Desk (lifecycle §2.6).
pub const METHODS: &[&str] = &[
    "GET", "POST", "PUT", "PATCH", "DELETE", "QUERY", "OPTIONS", "HEAD",
];

/// Satu file skenario.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scenario {
    /// Sama dengan path relatif terhadap direktori skenario, tanpa ekstensi.
    pub name: String,
    /// User yang login di kedua sisi sebelum langkah pertama. Kosong berarti Guest.
    #[serde(rename = "as", default)]
    pub as_user: Option<String>,
    /// Milestone yang mewajibkan skenario ini lulus terhadap Karat (default M1).
    #[serde(default)]
    pub milestone: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    /// Header untuk semua langkah; header langkah menimpa.
    #[serde(default)]
    pub headers: IndexMap<String, String>,
    /// Variabel awal, sama di kedua sisi.
    #[serde(default)]
    pub vars: IndexMap<String, Value>,
    /// Selisih maksimum (detik) antar timestamp yang dinormalisasi (default 300).
    #[serde(default)]
    pub ts_tolerance: Option<u64>,
    pub steps: Vec<Step>,
}

impl Scenario {
    pub fn milestone(&self) -> &str {
        self.milestone.as_deref().unwrap_or(DEFAULT_MILESTONE)
    }

    /// User efektif: `as` atau `Guest`.
    pub fn user(&self) -> &str {
        self.as_user
            .as_deref()
            .filter(|u| !u.is_empty())
            .unwrap_or("Guest")
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    pub name: String,
    pub request: Request,
    /// Path yang dibandingkan setelah normalisasi, mis. `status`, `headers.set-cookie`,
    /// `body.docs[0].name`, `raw`, `cookies`.
    pub expect_same: Vec<String>,
    /// Path array yang dibandingkan sebagai multiset (urutan upstream tidak deterministik).
    /// Boleh memakai `[*]`.
    #[serde(default)]
    pub unordered: Vec<String>,
    /// Path objek yang urutan key-nya tidak dibandingkan (key dari `set` Python: v2
    /// `fields=["*"]`, `expand`; M2-D11). Boleh memakai `[*]`, mis. `body.data[*]`. Tidak rekursif.
    #[serde(default)]
    pub unordered_keys: Vec<String>,
    /// Nilai yang disimpan per sisi untuk langkah berikutnya (`${nama}`).
    #[serde(default)]
    pub capture: IndexMap<String, Capture>,
    /// Tabel yang di-dump dari kedua database lalu dibandingkan.
    #[serde(default)]
    pub db_check: Vec<DbCheck>,
    /// Rujukan ke docs/deviations.md bila perbedaan disengaja. Memaafkan seluruh selisih langkah (kecuali
    /// `error_shape`), jadi untuk ketidakdeterministikan oracle di satu key pakai `ignore`.
    #[serde(default)]
    pub deviation: Option<String>,
    /// Key body yang dibuang dari kedua sisi (juga `raw`, juga pada self-check) sebelum perbandingan; sisa
    /// langkah tetap ketat. Setiap entri merujuk deviasi yang barisnya menyebut path itu (`crate::ignore`).
    #[serde(default)]
    pub ignore: Vec<Ignore>,
}

/// Satu entri `ignore`: `{ path: body.data.links[*].added, deviation: DEV-22 }`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ignore {
    /// Path berakar `body` yang berakhir di key objek; `[*]` boleh.
    pub path: String,
    /// Baris docs/deviations.md yang menjelaskan ketidakdeterministikan oracle dan menyebut `` `path` ``.
    pub deviation: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub method: String,
    pub path: String,
    #[serde(default)]
    pub headers: IndexMap<String, String>,
    /// Query string, di-encode seperti `encodeURIComponent` (spasi `%20`).
    #[serde(default)]
    pub query: Option<Value>,
    /// Body JSON (`Content-Type: application/json`).
    #[serde(default)]
    pub json: Option<Value>,
    /// Body form seperti `URLSearchParams` (spasi `+`). Nilai objek/array di-`JSON.stringify`.
    #[serde(default)]
    pub form: Option<Value>,
    /// Body mentah; `Content-Type` diberikan lewat `headers`.
    #[serde(default)]
    pub body: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum Capture {
    Path(String),
    Spec(CaptureSpec),
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CaptureSpec {
    pub path: String,
    /// Regex atas nilai (string). Grup 1 bila ada, selain itu seluruh kecocokan.
    #[serde(default)]
    pub regex: Option<String>,
    /// Nilai rahasia: setiap kemunculannya di respons diganti `<NAMA>`.
    #[serde(default)]
    pub secret: Option<String>,
}

impl Capture {
    pub fn path(&self) -> &str {
        match self {
            Capture::Path(p) => p,
            Capture::Spec(s) => &s.path,
        }
    }
    pub fn regex(&self) -> Option<&str> {
        match self {
            Capture::Path(_) => None,
            Capture::Spec(s) => s.regex.as_deref(),
        }
    }
    pub fn secret(&self) -> Option<&str> {
        match self {
            Capture::Path(_) => None,
            Capture::Spec(s) => s.secret.as_deref(),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum DbCheck {
    Table(String),
    Spec(DbCheckSpec),
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DbCheckSpec {
    pub table: String,
    /// Klausa `WHERE` (SQL apa adanya, boleh memakai `${var}` per sisi).
    #[serde(default, rename = "where")]
    pub where_clause: Option<String>,
    /// Hanya kolom ini (mis. kolom yang memang ditulis langkah ini, tanpa `last_ip`/`last_active` yang
    /// berbeda antar deployment). Kosong = semua kolom.
    #[serde(default)]
    pub columns: Option<Vec<String>>,
}

impl DbCheck {
    pub fn table(&self) -> &str {
        match self {
            DbCheck::Table(t) => t,
            DbCheck::Spec(s) => &s.table,
        }
    }
    pub fn where_clause(&self) -> Option<&str> {
        match self {
            DbCheck::Table(_) => None,
            DbCheck::Spec(s) => s.where_clause.as_deref(),
        }
    }
    pub fn columns(&self) -> Option<&[String]> {
        match self {
            DbCheck::Table(_) => None,
            DbCheck::Spec(s) => s.columns.as_deref(),
        }
    }
}

/// Awal file skenario hasil generator (`karat-difftest gen`, docs/m2/infra.md 7.4).
pub const GENERATED_MARK: &str = "# DIHASILKAN";

/// Skenario beserta lokasinya.
#[derive(Debug, Clone)]
pub struct Loaded {
    pub path: PathBuf,
    /// Path relatif terhadap root tanpa ekstensi, pemisah `/`.
    pub rel: String,
    pub scenario: Scenario,
    /// File diawali [`GENERATED_MARK`] (dibangkitkan, bukan tulisan tangan; plan M2 U5).
    pub generated: bool,
}

/// Kegagalan memuat skenario.
#[derive(Debug, thiserror::Error)]
pub enum LoadError {
    #[error("gagal menelusuri direktori skenario: {0}")]
    Walk(#[from] walkdir::Error),
    #[error("gagal membaca {path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("skenario tidak valid {path}: {source}")]
    Yaml {
        path: PathBuf,
        source: serde_yaml_ng::Error,
    },
}

/// Subdirektori `root` berisi spesifikasi property test (`property/filters.yaml`, M2-D15), bukan skenario.
pub const PROPERTY_DIR: &str = "property";

/// Muat semua `*.yaml`/`*.yml` di bawah `root` (kecuali [`PROPERTY_DIR`]), terurut menurut path.
pub fn load_all(root: &Path) -> Result<Vec<Loaded>, LoadError> {
    let mut files: Vec<PathBuf> = walkdir::WalkDir::new(root)
        .into_iter()
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .map(|e| e.into_path())
        .filter(|p| matches!(p.extension().and_then(|e| e.to_str()), Some("yaml" | "yml")))
        .filter(|p| {
            !p.strip_prefix(root)
                .is_ok_and(|r| r.starts_with(PROPERTY_DIR))
        })
        .collect();
    files.sort();
    files
        .into_iter()
        .map(|path| {
            let text = std::fs::read_to_string(&path).map_err(|source| LoadError::Io {
                path: path.clone(),
                source,
            })?;
            let scenario: Scenario =
                serde_yaml_ng::from_str(&text).map_err(|source| LoadError::Yaml {
                    path: path.clone(),
                    source,
                })?;
            let rel = rel_name(root, &path);
            Ok(Loaded {
                path,
                rel,
                scenario,
                generated: text.starts_with(GENERATED_MARK),
            })
        })
        .collect()
}

fn rel_name(root: &Path, path: &Path) -> String {
    let rel = path.strip_prefix(root).unwrap_or(path).with_extension("");
    rel.components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

/// Password bawaan user uji (CLAUDE.md). `ADMIN_PASSWORD` dan `DIFFTEST_USER_PASSWORD`
/// menimpa.
pub fn default_password(user: &str) -> Option<String> {
    match user {
        "Administrator" => {
            Some(std::env::var("ADMIN_PASSWORD").unwrap_or_else(|_| "admin".to_owned()))
        }
        "user_limited@example.com" | "user_perm@example.com" | "user_website@example.com" => Some(
            std::env::var("DIFFTEST_USER_PASSWORD").unwrap_or_else(|_| "Karat#Test1".to_owned()),
        ),
        _ => None,
    }
}

/// Konteks validasi `--check`.
#[derive(Debug, Default)]
pub struct ValidateCtx {
    /// Isi `docs/deviations.md`; `None` berarti rujukan `deviation` tidak bisa dicek.
    pub deviations_doc: Option<String>,
}

/// Periksa semua skenario; kembalikan daftar masalah (kosong berarti valid).
pub fn validate(all: &[Loaded], ctx: &ValidateCtx) -> Vec<String> {
    let mut errors = Vec::new();
    for l in all {
        for e in validate_one(l, ctx) {
            errors.push(format!("{}: {e}", l.path.display()));
        }
    }
    errors
}

fn validate_one(l: &Loaded, ctx: &ValidateCtx) -> Vec<String> {
    let sc = &l.scenario;
    let mut errs = Vec::new();
    if sc.name != l.rel {
        errs.push(format!(
            "name `{}` harus sama dengan path relatif `{}`",
            sc.name, l.rel
        ));
    }
    if !is_milestone(sc.milestone()) {
        errs.push(format!(
            "milestone `{}` tidak valid (format M<n>)",
            sc.milestone()
        ));
    }
    if sc.user() != "Guest" && default_password(sc.user()).is_none() {
        errs.push(format!(
            "user `{}` tidak dikenal (password tidak diketahui)",
            sc.user()
        ));
    }
    if sc.ts_tolerance == Some(0) {
        errs.push("ts_tolerance harus > 0".to_owned());
    }
    if sc.steps.is_empty() {
        errs.push("skenario tanpa langkah".to_owned());
    }
    let mut defined: HashSet<String> = BUILTIN_VARS.iter().map(|s| (*s).to_owned()).collect();
    defined.extend(sc.vars.keys().cloned());
    for (name, value) in &sc.headers {
        check_vars(&format!("headers.{name}"), value, &defined, &mut errs);
    }
    let mut step_names = HashSet::new();
    for (i, st) in sc.steps.iter().enumerate() {
        let at = format!("langkah {} `{}`", i + 1, st.name);
        if !step_names.insert(st.name.as_str()) {
            errs.push(format!("{at}: nama langkah ganda"));
        }
        validate_request(&at, &st.request, &defined, &mut errs);
        if st.expect_same.is_empty() {
            errs.push(format!("{at}: expect_same kosong"));
        }
        validate_paths(&at, st, &mut errs);
        for (name, cap) in &st.capture {
            match ExpectPath::parse(cap.path()) {
                Err(e) => errs.push(format!("{at}: capture `{name}`: {e}")),
                Ok(p) if p.has_wildcard() => errs.push(format!(
                    "{at}: capture `{name}`: `[*]` hanya untuk unordered/unordered_keys"
                )),
                Ok(p) if is_head(st) && p.root.is_body() => errs.push(format!(
                    "{at}: capture `{name}`: langkah HEAD tidak punya body"
                )),
                Ok(_) => {}
            }
            if let Some(re) = cap.regex()
                && let Err(e) = regex::Regex::new(re)
            {
                errs.push(format!("{at}: capture `{name}`: regex: {e}"));
            }
            if let Some(s) = cap.secret()
                && (s.is_empty() || !s.bytes().all(|b| b.is_ascii_uppercase() || b == b'_'))
            {
                errs.push(format!(
                    "{at}: capture `{name}`: secret harus huruf besar, mis. CSRF"
                ));
            }
        }
        for db in &st.db_check {
            if !is_table_name(db.table()) {
                errs.push(format!(
                    "{at}: db_check: nama tabel `{}` tidak valid",
                    db.table()
                ));
            }
            if let Some(w) = db.where_clause() {
                check_vars(&format!("{at}: db_check where"), w, &defined, &mut errs);
            }
        }
        validate_deviation(&at, st, ctx, &mut errs);
        validate_ignore(&at, st, ctx, &mut errs);
        defined.extend(st.capture.keys().cloned());
    }
    errs
}

/// Langkah `HEAD`: tanpa body request, dan respons tanpa body (hanya status dan header yang
/// bermakna; runner juga memeriksa body kosong di kedua sisi).
fn is_head(st: &Step) -> bool {
    st.request.method == "HEAD"
}

/// Path `expect_same`, `unordered`, dan `unordered_keys` (lihat docs/difftest.md "Path").
fn validate_paths(at: &str, st: &Step, errs: &mut Vec<String>) {
    let head = is_head(st);
    let lists = [
        ("expect_same", &st.expect_same),
        ("unordered", &st.unordered),
        ("unordered_keys", &st.unordered_keys),
    ];
    for (list, paths) in lists {
        for p in paths {
            let path = match ExpectPath::parse(p) {
                Ok(path) => path,
                Err(e) => {
                    errs.push(format!("{at}: path `{p}`: {e}"));
                    continue;
                }
            };
            if head && path.root.is_body() {
                errs.push(format!(
                    "{at}: {list} `{p}`: langkah HEAD tidak punya body (bandingkan status dan headers)"
                ));
            }
            match list {
                "expect_same" if path.has_wildcard() => errs.push(format!(
                    "{at}: expect_same `{p}`: `[*]` hanya untuk unordered/unordered_keys"
                )),
                "unordered" | "unordered_keys" if path.is_derived() => {
                    errs.push(format!("{at}: {list} `{p}`: `$keys`/`$len` tidak berlaku"))
                }
                "unordered_keys"
                    if !matches!(path.root, Root::Body | Root::Boot | Root::Cookies) =>
                {
                    errs.push(format!(
                        "{at}: unordered_keys `{p}`: hanya untuk objek di body, boot, atau cookies"
                    ));
                }
                _ => {}
            }
        }
    }
    if !st.unordered_keys.is_empty() && st.expect_same.iter().any(|p| p == "raw") {
        errs.push(format!(
            "{at}: `raw` membandingkan urutan key byte demi byte; tidak bisa digabung dengan unordered_keys"
        ));
    }
}

/// Rujukan `deviation` (D-5, ADR 0002): baris tabel `| DEV-n |` harus ada dan tidak dicabut.
/// Baris yang menyebut `` `error_shape` `` (deviasi teks error, mis. Tier B ADR 0002) mewajibkan
/// path `error_shape` di `expect_same`; sebaliknya `error_shape` pada langkah ber-`deviation`
/// hanya boleh dengan deviasi seperti itu, karena selisih `error_shape` tidak pernah dimaafkan
/// deviasi (runner).
fn validate_deviation(at: &str, st: &Step, ctx: &ValidateCtx, errs: &mut Vec<String>) {
    let Some(dev) = &st.deviation else { return };
    if !is_dev_id(dev) {
        errs.push(format!(
            "{at}: deviation `{dev}` tidak valid (format DEV-<n>)"
        ));
        return;
    }
    let Some(doc) = &ctx.deviations_doc else {
        return;
    };
    let Some(row) = dev_row(doc, dev) else {
        errs.push(format!(
            "{at}: deviation `{dev}` tidak ada di docs/deviations.md"
        ));
        return;
    };
    if is_revoked(row) {
        errs.push(format!(
            "{at}: deviation `{dev}` sudah dicabut di docs/deviations.md"
        ));
    }
    let needs_shape = row.contains(SHAPE_MARK);
    let has_full_shape = st.expect_same.iter().any(|p| p == "error_shape");
    let has_shape = st
        .expect_same
        .iter()
        .any(|p| ExpectPath::parse(p).is_ok_and(|path| path.root == Root::ErrorShape));
    if needs_shape && !has_full_shape {
        errs.push(format!(
            "{at}: deviation `{dev}` mewajibkan `error_shape` di expect_same (ADR 0002)"
        ));
    }
    if has_shape && !needs_shape {
        let shape_devs = dev_rows(doc)
            .filter(|(_, r)| r.contains(SHAPE_MARK))
            .map(|(id, _)| id)
            .collect::<Vec<_>>()
            .join(", ");
        errs.push(format!(
            "{at}: `error_shape` dengan deviation `{dev}`: baris {dev} tidak menyebut `error_shape` \
             (deviasi teks error ADR 0002: {})",
            if shape_devs.is_empty() {
                "belum ada"
            } else {
                shape_devs.as_str()
            }
        ));
    }
}

/// `ignore` (temuan review M2 RULE2-0): path sah (akar `body`, berakhir di key, bukan langkah HEAD), dan
/// rujukan deviasi yang ada, tidak dicabut, dan barisnya menyebut path itu persis dalam backtick, sehingga setiap
/// key yang dibuang dari perbandingan punya penjelasan ketidakdeterministikan oracle di docs/deviations.md.
fn validate_ignore(at: &str, st: &Step, ctx: &ValidateCtx, errs: &mut Vec<String>) {
    let mut seen = HashSet::new();
    for ig in &st.ignore {
        let p = &ig.path;
        if !seen.insert(p.as_str()) {
            errs.push(format!("{at}: ignore `{p}` ganda"));
        }
        match ExpectPath::parse(p) {
            Err(e) => errs.push(format!("{at}: ignore `{p}`: {e}")),
            Ok(path) if !crate::ignore::valid_path(&path) => errs.push(format!(
                "{at}: ignore `{p}`: harus berakar body dan berakhir di key objek (tanpa $keys/$len)"
            )),
            Ok(_) if is_head(st) => errs.push(format!(
                "{at}: ignore `{p}`: langkah HEAD tidak punya body"
            )),
            Ok(_) => {}
        }
        let dev = &ig.deviation;
        if !is_dev_id(dev) {
            errs.push(format!(
                "{at}: ignore `{p}`: deviation `{dev}` tidak valid (format DEV-<n>)"
            ));
            continue;
        }
        let Some(doc) = &ctx.deviations_doc else {
            continue;
        };
        match dev_row(doc, dev) {
            None => errs.push(format!(
                "{at}: ignore `{p}`: deviation `{dev}` tidak ada di docs/deviations.md"
            )),
            Some(row) if is_revoked(row) => errs.push(format!(
                "{at}: ignore `{p}`: deviation `{dev}` sudah dicabut di docs/deviations.md"
            )),
            Some(row) if !row.contains(&format!("`{p}`")) => errs.push(format!(
                "{at}: ignore `{p}`: baris {dev} di docs/deviations.md tidak menyebut `{p}`"
            )),
            Some(_) => {}
        }
    }
}

fn validate_request(at: &str, r: &Request, defined: &HashSet<String>, errs: &mut Vec<String>) {
    if !METHODS.contains(&r.method.as_str()) {
        errs.push(format!("{at}: method `{}` tidak dikenal", r.method));
    }
    if !r.path.starts_with('/') {
        errs.push(format!("{at}: path harus diawali `/`"));
    }
    let bodies = [r.json.is_some(), r.form.is_some(), r.body.is_some()]
        .iter()
        .filter(|b| **b)
        .count();
    if bodies > 1 {
        errs.push(format!("{at}: pilih satu dari json, form, body"));
    }
    if r.method == "HEAD" && bodies > 0 {
        errs.push(format!("{at}: langkah HEAD tanpa body request"));
    }
    if let Some(q) = &r.query
        && !q.is_object()
    {
        errs.push(format!("{at}: query harus mapping"));
    }
    if let Some(f) = &r.form
        && !f.is_object()
    {
        errs.push(format!("{at}: form harus mapping"));
    }
    check_vars(&format!("{at}: path"), &r.path, defined, errs);
    for (name, value) in &r.headers {
        check_vars(&format!("{at}: headers.{name}"), value, defined, errs);
    }
    for (label, v) in [("query", &r.query), ("json", &r.json), ("form", &r.form)] {
        if let Some(v) = v {
            let mut names = Vec::new();
            template::vars_in_value(v, &mut names);
            for n in names {
                if !defined.contains(&n) {
                    errs.push(format!(
                        "{at}: {label}: variabel `${{{n}}}` belum didefinisikan"
                    ));
                }
            }
        }
    }
    if let Some(b) = &r.body {
        check_vars(&format!("{at}: body"), b, defined, errs);
    }
}

fn check_vars(at: &str, s: &str, defined: &HashSet<String>, errs: &mut Vec<String>) {
    for n in template::vars_in(s) {
        if !defined.contains(&n) {
            errs.push(format!("{at}: variabel `${{{n}}}` belum didefinisikan"));
        }
    }
}

fn is_milestone(m: &str) -> bool {
    m.strip_prefix('M')
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// Urutan milestone untuk perbandingan (`M10` > `M9`).
pub fn milestone_rank(m: &str) -> Option<u32> {
    m.strip_prefix('M')?.parse().ok()
}

fn is_table_name(t: &str) -> bool {
    !t.is_empty()
        && t.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b' ' || b == b'_')
}

fn is_dev_id(d: &str) -> bool {
    d.strip_prefix("DEV-")
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// Penanda di baris deviasi yang mewajibkan path `error_shape` (lihat [`validate_deviation`]).
pub const SHAPE_MARK: &str = "`error_shape`";

/// Baris tabel `| DEV-n | ... |` di docs/deviations.md: `(id, baris)`.
fn dev_rows(doc: &str) -> impl Iterator<Item = (&str, &str)> {
    doc.lines().filter_map(|line| {
        let rest = line.trim_start().strip_prefix('|')?;
        let id = rest.split('|').next()?.trim();
        is_dev_id(id).then_some((id, line))
    })
}

fn dev_row<'a>(doc: &'a str, dev: &str) -> Option<&'a str> {
    dev_rows(doc).find(|(id, _)| *id == dev).map(|(_, l)| l)
}

/// Kolom deviasi diawali `**Dicabut` (mis. DEV-3).
fn is_revoked(row: &str) -> bool {
    row.split('|')
        .nth(2)
        .is_some_and(|c| c.trim_start().starts_with("**Dicabut"))
}

/// Rujukan `deviation` per DEV (urut nomor): `skenario#langkah`, atau `skenario#langkah ignore <path>` untuk
/// rujukan lewat `ignore`.
pub fn deviation_refs(all: &[Loaded]) -> Vec<(String, Vec<String>)> {
    let mut map: std::collections::BTreeMap<u32, (String, Vec<String>)> = Default::default();
    let mut add = |dev: &str, at: String| {
        let n = dev
            .strip_prefix("DEV-")
            .and_then(|n| n.parse().ok())
            .unwrap_or(u32::MAX);
        map.entry(n)
            .or_insert_with(|| (dev.to_owned(), Vec::new()))
            .1
            .push(at);
    };
    for l in all {
        for (i, st) in l.scenario.steps.iter().enumerate() {
            if let Some(dev) = &st.deviation {
                add(dev, format!("{}#{}", l.rel, i + 1));
            }
            for ig in &st.ignore {
                add(
                    &ig.deviation,
                    format!("{}#{} ignore {}", l.rel, i + 1, ig.path),
                );
            }
        }
    }
    map.into_values().collect()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn loaded(rel: &str, yaml: &str) -> Loaded {
        Loaded {
            path: PathBuf::from(format!("scenarios/{rel}.yaml")),
            rel: rel.to_owned(),
            scenario: serde_yaml_ng::from_str(yaml).unwrap(),
            generated: yaml.starts_with(GENERATED_MARK),
        }
    }

    fn errors_of(rel: &str, yaml: &str, devs: &str) -> String {
        let ctx = ValidateCtx {
            deviations_doc: Some(devs.to_owned()),
        };
        validate_one(&loaded(rel, yaml), &ctx).join("\n")
    }

    const DEVS: &str = "| ID | Deviasi | Alasan | Sejak |\n| --- | --- | --- | --- |\n\
| DEV-3 | **Dicabut di M1.** Semula: x | y | M0 |\n\
| DEV-9 | Flow launcher | D-9 | M1 |\n\
| DEV-23 | Teks Tier B ADR 0002; langkah wajib memuat `error_shape` | biaya | M2 |\n";

    #[test]
    fn deviation_rows_revoked_and_error_shape_rule() {
        let step = |dev: &str, expect: &str| {
            format!(
                "name: read/x\nsteps:\n  - name: a\n    request: {{ method: GET, path: /x }}\n    expect_same: {expect}\n    deviation: {dev}\n"
            )
        };
        // Ada dan tidak dicabut.
        assert_eq!(errors_of("read/x", &step("DEV-9", "[status]"), DEVS), "");
        // Hanya disebut di teks, bukan baris tabel.
        let e = errors_of("read/x", &step("DEV-4", "[status]"), "lihat DEV-4 nanti");
        assert!(e.contains("`DEV-4` tidak ada"), "{e}");
        let e = errors_of("read/x", &step("DEV-3", "[status]"), DEVS);
        assert!(e.contains("sudah dicabut"), "{e}");
        // Deviasi teks error wajib membawa error_shape, utuh.
        let e = errors_of("read/x", &step("DEV-23", "[status, body]"), DEVS);
        assert!(e.contains("mewajibkan `error_shape`"), "{e}");
        let e = errors_of(
            "read/x",
            &step("DEV-23", "[error_shape.status, body]"),
            DEVS,
        );
        assert!(e.contains("mewajibkan `error_shape`"), "{e}");
        assert_eq!(
            errors_of("read/x", &step("DEV-23", "[error_shape, body]"), DEVS),
            ""
        );
        // error_shape dengan deviasi lain: tunjuk deviasi yang benar.
        let e = errors_of("read/x", &step("DEV-9", "[error_shape, body]"), DEVS);
        assert!(e.contains("deviasi teks error ADR 0002: DEV-23"), "{e}");
        // Tanpa deviation, error_shape bebas dipakai.
        let plain = "name: read/x\nsteps:\n  - name: a\n    request: { method: GET, path: /x }\n    expect_same: [error_shape, error_shape.count]\n";
        assert_eq!(errors_of("read/x", plain, DEVS), "");
    }

    #[test]
    fn ignore_paths_and_deviation_rows() {
        let devs = format!(
            "{DEVS}| DEV-22 | Meta L1; oracle mengirim `body.data.links[*].added` dari satu worker | x | M2 |\n"
        );
        let step = |path: &str, dev: &str, method: &str| {
            format!(
                "name: read/x\nsteps:\n  - name: a\n    request: {{ method: {method}, path: /x }}\n    expect_same: [status]\n    ignore: [{{ path: \"{path}\", deviation: {dev} }}]\n"
            )
        };
        let ok = "body.data.links[*].added";
        assert_eq!(errors_of("read/x", &step(ok, "DEV-22", "GET"), &devs), "");
        // Baris deviasi wajib menyebut path persis.
        let e = errors_of("read/x", &step("body.data.added", "DEV-22", "GET"), &devs);
        assert!(e.contains("tidak menyebut `body.data.added`"), "{e}");
        let e = errors_of("read/x", &step(ok, "DEV-9", "GET"), &devs);
        assert!(e.contains("tidak menyebut"), "{e}");
        let e = errors_of("read/x", &step(ok, "DEV-3", "GET"), &devs);
        assert!(e.contains("sudah dicabut"), "{e}");
        let e = errors_of("read/x", &step(ok, "DEV-77", "GET"), &devs);
        assert!(e.contains("tidak ada"), "{e}");
        let e = errors_of("read/x", &step(ok, "x", "GET"), &devs);
        assert!(e.contains("tidak valid"), "{e}");
        // Akar selain body, segmen akhir bukan key, nilai turunan, HEAD.
        for bad in [
            "raw",
            "status",
            "body.data[0]",
            "body.data[*]",
            "body.data.$keys",
            "body",
        ] {
            let e = errors_of("read/x", &step(bad, "DEV-22", "GET"), &devs);
            assert!(
                e.contains("harus berakar body") || e.contains("tidak punya sub-path"),
                "{bad}: {e}"
            );
        }
        let e = errors_of("read/x", &step(ok, "DEV-22", "HEAD"), &devs);
        assert!(e.contains("HEAD tidak punya body"), "{e}");
        // Rujukan ignore ikut dihitung per DEV.
        let l = loaded("read/x", &step(ok, "DEV-22", "GET"));
        assert_eq!(
            deviation_refs(&[l]),
            [("DEV-22".to_owned(), vec![format!("read/x#1 ignore {ok}")])]
        );
    }

    #[test]
    fn head_steps_and_path_lists() {
        let yaml = r#"
name: read/h
steps:
  - name: head
    request: { method: HEAD, path: /x, json: {a: 1} }
    expect_same: [status, headers.content-length, body, raw, error_shape]
    capture: { n: body.name }
  - name: wildcard
    request: { method: GET, path: /x }
    expect_same: ["body.data[*].name", raw]
    unordered: ["body.data[*].tags", "body.data.$len"]
    unordered_keys: ["body.data[*]", status, "headers.allow", "body.data[0].$keys"]
    capture: { m: "body.data[*]" }
"#;
        let e = errors_of("read/h", yaml, DEVS);
        for needle in [
            "langkah HEAD tanpa body request",
            "expect_same `body`: langkah HEAD tidak punya body",
            "expect_same `raw`: langkah HEAD tidak punya body",
            "capture `n`: langkah HEAD tidak punya body",
            "expect_same `body.data[*].name`: `[*]` hanya",
            "unordered `body.data.$len`: `$keys`/`$len` tidak berlaku",
            "unordered_keys `status`: hanya untuk objek",
            "unordered_keys `headers.allow`: hanya untuk objek",
            "unordered_keys `body.data[0].$keys`: `$keys`/`$len`",
            "`raw` membandingkan urutan key",
            "capture `m`: `[*]` hanya",
        ] {
            assert!(e.contains(needle), "tidak ada `{needle}` di:\n{e}");
        }
        assert!(!e.contains("`headers.content-length`"), "{e}");
        assert!(!e.contains("`error_shape`: langkah HEAD"), "{e}");
        assert!(!e.contains("unordered `body.data[*].tags`"), "{e}");
        let ok = r#"
name: read/h
steps:
  - name: head
    request: { method: HEAD, path: /x }
    expect_same: [status, headers.content-length]
  - name: v2 bintang
    request: { method: GET, path: /api/v2/document/KT Simple }
    expect_same: [status, body]
    unordered_keys: ["body.data[*]"]
"#;
        assert_eq!(errors_of("read/h", ok, DEVS), "");
    }

    #[test]
    fn deviation_refs_and_generated_mark() {
        let a = loaded(
            "read/a",
            "# DIHASILKAN: karat-difftest gen; jangan diedit\nname: read/a\nsteps:\n  - name: a\n    request: { method: GET, path: /x }\n    expect_same: [status]\n    deviation: DEV-10\n  - name: b\n    request: { method: GET, path: /x }\n    expect_same: [status]\n    deviation: DEV-9\n",
        );
        assert!(a.generated);
        let b = loaded(
            "www/b",
            "name: www/b\nsteps:\n  - name: a\n    request: { method: GET, path: /x }\n    expect_same: [status]\n    deviation: DEV-9\n",
        );
        assert!(!b.generated);
        let refs = deviation_refs(&[a, b]);
        assert_eq!(
            refs,
            [
                (
                    "DEV-9".to_owned(),
                    vec!["read/a#2".to_owned(), "www/b#1".to_owned()]
                ),
                ("DEV-10".to_owned(), vec!["read/a#1".to_owned()]),
            ]
        );
    }

    #[test]
    fn parses_spec_appendix_c() {
        let sc: Scenario = serde_yaml_ng::from_str(
            r#"
name: write/insert_simple_mandatory
as: user_limited@example.com
steps:
  - name: insert tanpa field wajib
    request:
      method: POST
      path: /api/resource/KT Simple
      json: { title: null, qty: 3 }
    expect_same: [status, body.exc_type, body._server_messages]
  - name: insert valid
    request:
      method: POST
      path: /api/resource/KT Simple
      json: { title: "Satu", qty: 3, rate: 1250.5 }
    expect_same: [status, body.data]
    db_check: [tabKT Simple, tabVersion]
"#,
        )
        .unwrap();
        assert_eq!(sc.as_user.as_deref(), Some("user_limited@example.com"));
        assert_eq!(sc.steps.len(), 2);
        let tables: Vec<_> = sc.steps[1].db_check.iter().map(DbCheck::table).collect();
        assert_eq!(tables, ["tabKT Simple", "tabVersion"]);
        assert_eq!(sc.milestone(), "M1");
    }

    #[test]
    fn extended_schema_parses() {
        let sc: Scenario = serde_yaml_ng::from_str(
            r#"
name: desk/x
as: Administrator
milestone: M3
headers: { Accept: application/json }
vars: { title: e2e-x }
steps:
  - name: a
    request:
      method: POST
      path: /api/method/x
      form: { doc: { title: "${title}" }, action: Save }
    expect_same: [status]
    capture:
      docname: body.docs[0].name
      csrf: { path: raw, regex: 'csrf_token = "([^"]+)"', secret: CSRF }
    db_check:
      - tabKT Simple
      - { table: tabVersion, where: "docname = '${docname}'" }
"#,
        )
        .unwrap();
        let st = &sc.steps[0];
        assert_eq!(st.capture["docname"].path(), "body.docs[0].name");
        assert_eq!(st.capture["csrf"].secret(), Some("CSRF"));
        assert_eq!(
            st.db_check[1].where_clause(),
            Some("docname = '${docname}'")
        );
    }

    #[test]
    fn unknown_field_rejected() {
        let r: Result<Scenario, _> = serde_yaml_ng::from_str("name: x\nskip: true\nsteps: []\n");
        assert!(r.is_err());
    }

    #[test]
    fn validate_reports_problems() {
        let l = loaded(
            "desk/salah",
            r#"
name: desk/lain
as: someone@example.com
milestone: X1
steps:
  - name: a
    request: { method: FETCH, path: api, json: {}, form: {} }
    expect_same: [bodyx]
    db_check: ["tab`x"]
    deviation: DEV-99
  - name: a
    request: { method: GET, path: "/x?n=${belum}" }
    expect_same: [status]
"#,
        );
        let ctx = ValidateCtx {
            deviations_doc: Some("| DEV-1 | x |".to_owned()),
        };
        let errs = validate_one(&l, &ctx);
        let all = errs.join("\n");
        for needle in [
            "harus sama dengan path relatif",
            "milestone `X1`",
            "user `someone@example.com`",
            "method `FETCH`",
            "path harus diawali",
            "pilih satu dari json, form, body",
            "path `bodyx`",
            "nama tabel",
            "DEV-99",
            "nama langkah ganda",
            "`${belum}`",
        ] {
            assert!(all.contains(needle), "tidak ada `{needle}` di:\n{all}");
        }
    }

    #[test]
    fn captures_define_vars_for_later_steps() {
        let l = loaded(
            "desk/ok",
            r#"
name: desk/ok
as: Administrator
steps:
  - name: a
    request: { method: GET, path: /a }
    expect_same: [status]
    capture: { docname: body.name }
  - name: b
    request: { method: GET, path: "/b/${docname}", headers: { Origin: "${origin}" } }
    expect_same: [status]
"#,
        );
        assert!(validate_one(&l, &ValidateCtx::default()).is_empty());
    }

    #[test]
    fn dev_row_needs_exact_number() {
        assert!(dev_row("| DEV-6 | a |", "DEV-6").is_some());
        assert!(dev_row("| DEV-61 | a |", "DEV-6").is_none());
        assert!(dev_row("teks DEV-6 saja", "DEV-6").is_none());
        assert!(is_revoked("| DEV-3 | **Dicabut di M1.** x | y |"));
        assert!(!is_revoked("| DEV-9 | Flow, **Dicabut** di tengah | y |"));
        assert_eq!(milestone_rank("M10"), Some(10));
        assert!(is_milestone("M1") && !is_milestone("M") && !is_milestone("1"));
    }

    #[test]
    fn rel_name_uses_forward_slashes() {
        assert_eq!(
            rel_name(
                Path::new("scenarios"),
                Path::new("scenarios/desk/login.yaml")
            ),
            "desk/login"
        );
    }
}
