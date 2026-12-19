//! dbdiff (H6) dan reset tabel dari DB pristine (H8), tahap S4 (docs/m3/plan.md M3-D13, docs/m3/suite.md 2.3–2.4).
//!
//! **dbdiff skenario.** Setelah login setup, setiap sisi mengambil checksum semua tabel (`CHECKSUM TABLE`, termasuk
//! objek `SEQUENCE`) lalu membuka transaksi `WITH CONSISTENT SNAPSHOT` hanya-baca ([`Snapshot`]). Setelah langkah
//! terakhir, logout teardown, dan antrean job oracle idle, checksum diambil lagi. Untuk setiap tabel yang checksum-nya
//! berubah, isi "sebelum" dibaca dari snapshot InnoDB (MVCC) dan isi "sesudah" dari koneksi biasa; selisihnya berupa
//! multiset baris yang hilang (`removed`) dan yang muncul (`added`) ([`Delta`]). Baris sequence (non-transaksional)
//! dibaca sebelum snapshot dibuka. Dengan selisih per sisi (bukan isi tabel penuh), dbdiff juga bermakna terhadap
//! oracle yang tidak dipulihkan, dan selisih ditunjuk ke skenario yang membuatnya. Batas: tulisan klien lain di
//! oracle hidup selama skenario ikut terlihat.
//!
//! Kedua selisih lalu dinormalisasi seperti dump `db_check` ([`compare`]): dekripsi Fernet, aturan
//! `scenarios/write/dbdiff.yaml` ([`Config`]), urutan H1 (`db::finish`), masker sisi, `volatile`, dan token
//! berpasangan (`normalize_pair`). Syarat lulus: himpunan tabel berubah sama dan isinya sama.
//!
//! **dbdiff penuh** ([`full`]): setelah suite, semua tabel yang checksum-nya beda antar kedua DB di-dump penuh dan
//! dibandingkan dengan aturan yang sama (`karat-difftest dbdiff`).
//!
//! **Reset sadar-skema** ([`reset_db`], M5 S2: customize.md H-C1, ci.md 7.2 O1): [`plan_reset`] (fungsi murni)
//! membandingkan checksum dan sidik skema ([`crate::schema::SchemaDump`]) setiap tabel DB target dengan DB pristine di
//! server MariaDB yang sama. Tabel berisi beda dikosongkan lalu diisi `INSERT … SELECT` dari pristine dalam satu
//! transaksi; tabel berskema beda (DDL) dibangun ulang `DROP` + `CREATE TABLE … LIKE` + `INSERT … SELECT`; sequence
//! `ALTER SEQUENCE … RESTART WITH` (`SETVAL` tidak bisa turun); tabel di luar pristine, tabel hilang, dan objek non-tabel
//! gagal (pemanggil jatuh ke pemulihan penuh). Sesudahnya checksum dan sidik semua tabel wajib sama dengan pristine. Cache sisi dikosongkan pemanggil (runner): oracle `FLUSHALL` `redis-cache`
//! ([`crate::oracle_jobs::flush_oracle_cache`]), Karat prefix `<db>|*` + `PUBLISH <db>|karat:invalidate
//! {"kind":"all"}` ([`flush_karat_redis`], `karat-core/src/cache.rs`).

use crate::db::{self, DbError, DumpRow};
use crate::diff::{Labels, diff_opt, drift};
use crate::normalize::{SideNorm, apply_volatile, mask_plain, normalize_pair};
use crate::schema::SchemaDump;
use indexmap::IndexMap;
use regex::Regex;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sqlx::Row;
use sqlx::mysql::{MySqlConnectOptions, MySqlConnection};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;

/// Path aturan dbdiff relatif terhadap direktori skenario (bukan skenario: dilewati pemuat skenario).
pub const CONFIG_FILE: &str = "write/dbdiff.yaml";

/// Pengganti nilai yang disamarkan aturan `mask_columns`/`mask_patterns`.
pub const MASK: &str = "<MASK>";

/// Aturan `scenarios/write/dbdiff.yaml`: per tabel, kolom yang dibuang atau disamarkan, dan rujukannya.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    #[serde(default)]
    pub tables: IndexMap<String, TableRule>,
}

/// Aturan satu tabel. Setiap aturan wajib `reason` atau `deviation` (M3-D13: pengecualian merujuk DEV atau keputusan).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TableRule {
    /// Tabel tidak dibandingkan sama sekali (juga tidak ikut himpunan tabel berubah).
    #[serde(default)]
    pub exclude: bool,
    /// Kolom dibuang dari kedua sisi.
    #[serde(default)]
    pub exclude_columns: Vec<String>,
    /// Nilai tidak-NULL diganti [`MASK`] (ada/tidaknya nilai tetap dibandingkan).
    #[serde(default)]
    pub mask_columns: Vec<String>,
    /// Kecocokan regex di kolom diganti [`MASK`].
    #[serde(default)]
    pub mask_patterns: IndexMap<String, Vec<String>>,
    /// Token Fernet (`gAAAAA…`) di kolom ini didekripsi dengan `encryption_key` bersama (M3-D17, H7).
    #[serde(default)]
    pub decrypt: Vec<String>,
    /// Token Fernet literal yang memang dibuat dengan kunci lain (fixture v5 `KT Types` `kt5-badtoken`,
    /// `oracle/apps/karat_fixtures/karat_fixtures/seed.py:BADTOKEN`; `utils/password.py:decrypt` -> 417 di kedua sisi).
    /// Token yang persis sama dengan salah satu nilai ini tidak didekripsi dan dibandingkan literal dengan sisi lain;
    /// token lain yang gagal tetap dilaporkan, dan token terdaftar yang ternyata bisa didekripsi dilaporkan sebagai
    /// aturan basi (G1 M5). Wajib bersama `decrypt`.
    #[serde(default)]
    pub decrypt_invalid: Vec<String>,
    /// Aturan yang hanya berlaku di dbdiff penuh (K14, hanya `tabSessions`; [`FullRule`]).
    #[serde(default)]
    pub full: Option<FullRule>,
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(default)]
    pub deviation: Option<String>,
}

/// Tabel yang boleh memakai [`TableRule::full`] (keputusan orchestrator K14: hanya `tabSessions`).
pub const FULL_RULE_TABLES: &[&str] = &["tabSessions"];

/// Aturan dbdiff penuh (K14, docs/m3/handoff-keputusan.md). `karat-difftest dbdiff` berjalan sebagai proses terpisah
/// tanpa cookie skenario, jadi masker sisi runner (`<SID>`, `<SID_HASH>`, `<CLIENT_IP>` dari `tabUser.last_ip` setelah
/// login setup) tidak tersedia untuk sesi yang tersisa di akhir suite. Setara masker skenario, hanya untuk
/// `tabSessions`: kolom lain dan jumlah baris tetap dibandingkan.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FullRule {
    /// Kolom acak per sisi → `<PREFIXn>`, bernomor per sisi menurut urutan baris (nilai sama → nomor sama). Kolom ini
    /// tidak ikut menentukan urutan baris (`db::finish_neutral`), mis. `{ sid: SID }`.
    #[serde(default)]
    pub number_columns: IndexMap<String, String>,
    /// Key string tidak kosong di kolom teks JSON → `<PLACEHOLDER>`, mis. `{ sessiondata: { session_ip: CLIENT_IP } }`.
    /// Hanya nilainya yang diganti; key lain, format teks, `null`, dan string kosong tetap dibandingkan.
    #[serde(default)]
    pub json_keys: IndexMap<String, IndexMap<String, String>>,
}

impl FullRule {
    fn is_empty(&self) -> bool {
        self.number_columns.is_empty() && self.json_keys.is_empty()
    }
}

fn valid_placeholder(p: &str) -> bool {
    let mut c = p.chars();
    c.next().is_some_and(|f| f.is_ascii_uppercase())
        && c.all(|x| x.is_ascii_uppercase() || x == '_')
}

impl Config {
    /// Muat `<root>/write/dbdiff.yaml`; file tidak ada = tanpa aturan.
    pub fn load(root: &Path) -> Result<Self, String> {
        let path = root.join(CONFIG_FILE);
        match std::fs::read_to_string(&path) {
            Ok(text) => {
                serde_yaml_ng::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(format!("{}: {e}", path.display())),
        }
    }

    /// Masalah skema (untuk `--check`): nama tabel/kolom, regex, rujukan wajib, DEV terdaftar dan belum dicabut.
    pub fn problems(&self, deviations_doc: Option<&str>) -> Vec<String> {
        let mut errs = Vec::new();
        for (table, r) in &self.tables {
            let at = format!("{CONFIG_FILE}: {table}");
            if !valid_ident(table) {
                errs.push(format!("{at}: nama tabel tidak valid"));
            }
            let reason = r.reason.as_deref().filter(|s| !s.trim().is_empty());
            if reason.is_none() && r.deviation.is_none() {
                errs.push(format!("{at}: wajib reason (tidak kosong) atau deviation"));
            }
            if let Some(dev) = &r.deviation {
                check_dev(&at, dev, deviations_doc, &mut errs);
            }
            let has_rule = r.exclude
                || !r.exclude_columns.is_empty()
                || !r.mask_columns.is_empty()
                || !r.mask_patterns.is_empty()
                || !r.decrypt.is_empty()
                || r.full.as_ref().is_some_and(|f| !f.is_empty());
            if !has_rule {
                errs.push(format!("{at}: tanpa aturan (exclude, exclude_columns, mask_columns, mask_patterns, decrypt, full)"));
            }
            if let Some(f) = &r.full {
                full_rule_problems(&at, table, f, &mut errs);
            }
            if !r.decrypt_invalid.is_empty() && r.decrypt.is_empty() {
                errs.push(format!("{at}: decrypt_invalid tanpa decrypt"));
            }
            for t in &r.decrypt_invalid {
                if !t.starts_with("gAAAAA") || t.trim() != t {
                    errs.push(format!(
                        "{at}: decrypt_invalid `{t}` bukan token Fernet (gAAAAA…)"
                    ));
                }
            }
            let cols = r
                .exclude_columns
                .iter()
                .chain(&r.mask_columns)
                .chain(r.mask_patterns.keys())
                .chain(&r.decrypt);
            for c in cols {
                if !valid_ident(c) {
                    errs.push(format!("{at}: nama kolom `{c}` tidak valid"));
                }
            }
            for (col, pats) in &r.mask_patterns {
                if pats.is_empty() {
                    errs.push(format!(
                        "{at}: mask_patterns.{col} kosong (pakai mask_columns)"
                    ));
                }
                for p in pats {
                    match Regex::new(p) {
                        Err(e) => errs.push(format!("{at}: mask_patterns.{col} `{p}`: {e}")),
                        Ok(re) if re.is_match("") => {
                            errs.push(format!(
                                "{at}: mask_patterns.{col} `{p}` cocok dengan string kosong"
                            ));
                        }
                        Ok(_) => {}
                    }
                }
            }
        }
        errs
    }

    fn rule(&self, table: &str) -> Option<&TableRule> {
        self.tables.get(table)
    }

    fn excluded(&self, table: &str) -> bool {
        self.rule(table).is_some_and(|r| r.exclude)
    }
}

fn valid_ident(s: &str) -> bool {
    !s.is_empty() && !s.contains('`') && s.trim() == s
}

/// Validasi [`FullRule`]: hanya tabel [`FULL_RULE_TABLES`], tidak kosong, nama kolom/key/placeholder sah.
fn full_rule_problems(at: &str, table: &str, f: &FullRule, errs: &mut Vec<String>) {
    if !FULL_RULE_TABLES.contains(&table) {
        errs.push(format!(
            "{at}: aturan full (K14) hanya untuk {}",
            FULL_RULE_TABLES.join(", ")
        ));
    }
    if f.is_empty() {
        errs.push(format!(
            "{at}: full tanpa aturan (number_columns, json_keys)"
        ));
    }
    for (col, ph) in &f.number_columns {
        if !valid_ident(col) {
            errs.push(format!("{at}: full.number_columns `{col}` tidak valid"));
        }
        if !valid_placeholder(ph) {
            errs.push(format!(
                "{at}: full.number_columns.{col} `{ph}` bukan nama placeholder (A-Z, _)"
            ));
        }
    }
    for (col, keys) in &f.json_keys {
        if !valid_ident(col) {
            errs.push(format!("{at}: full.json_keys `{col}` tidak valid"));
        }
        if keys.is_empty() {
            errs.push(format!("{at}: full.json_keys.{col} kosong"));
        }
        for (k, ph) in keys {
            if k.is_empty() || k.contains(['"', '\\']) {
                errs.push(format!("{at}: full.json_keys.{col} key `{k}` tidak valid"));
            }
            if !valid_placeholder(ph) {
                errs.push(format!(
                    "{at}: full.json_keys.{col}.{k} `{ph}` bukan nama placeholder (A-Z, _)"
                ));
            }
        }
    }
}

/// Rujukan `DEV-n` di aturan: format, ada di tabel `docs/deviations.md`, belum dicabut (sama dengan `--check`
/// skenario).
fn check_dev(at: &str, dev: &str, doc: Option<&str>, errs: &mut Vec<String>) {
    let valid = dev
        .strip_prefix("DEV-")
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    if !valid {
        errs.push(format!(
            "{at}: deviation `{dev}` tidak valid (format DEV-<n>)"
        ));
        return;
    }
    let Some(doc) = doc else {
        return;
    };
    let cell = format!("| {dev} |");
    match doc.lines().find(|l| l.trim_start().starts_with(&cell)) {
        None => errs.push(format!(
            "{at}: deviation `{dev}` tidak ada di docs/deviations.md"
        )),
        Some(row) if row.to_lowercase().contains("dicabut") => {
            errs.push(format!(
                "{at}: deviation `{dev}` sudah dicabut di docs/deviations.md"
            ));
        }
        Some(_) => {}
    }
}

// --- Checksum -----------------------------------------------------------------------------------------------------

/// Checksum semua tabel satu DB: `BASE TABLE` dan `SEQUENCE` (`CHECKSUM TABLE`, isi-saja, tidak bergantung urutan
/// fisik; suite.md 3.2). `None` = server tidak memberi checksum.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Checksums {
    pub tables: BTreeMap<String, Option<i64>>,
    /// Nama objek `SEQUENCE` (subset `tables`).
    pub sequences: BTreeSet<String>,
}

impl Checksums {
    /// Tabel yang checksum-nya berbeda di `other`, atau hanya ada di salah satu.
    pub fn changed(&self, other: &Checksums) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        for (t, c) in &self.tables {
            if other.tables.get(t) != Some(c) {
                out.insert(t.clone());
            }
        }
        for t in other.tables.keys() {
            if !self.tables.contains_key(t) {
                out.insert(t.clone());
            }
        }
        out
    }
}

pub(crate) fn quote(name: &str) -> Result<String, DbError> {
    if !valid_ident(name) {
        return Err(DbError::BadTable(name.to_owned()));
    }
    Ok(format!("`{name}`"))
}

/// Checksum semua tabel di `schema` (`None` = `DATABASE()` koneksi).
pub async fn checksum_all(
    conn: &mut MySqlConnection,
    schema: Option<&str>,
) -> Result<Checksums, DbError> {
    let schema = match schema {
        Some(s) => s.to_owned(),
        None => sqlx::query_scalar::<_, Option<String>>("SELECT DATABASE()")
            .fetch_one(&mut *conn)
            .await?
            .ok_or_else(|| DbError::NoTable("(koneksi tanpa database)".into()))?,
    };
    let list: Vec<(String, String)> = sqlx::query_as(
        "SELECT TABLE_NAME, TABLE_TYPE FROM information_schema.TABLES \
         WHERE TABLE_SCHEMA = ? AND TABLE_TYPE IN ('BASE TABLE', 'SEQUENCE') ORDER BY TABLE_NAME",
    )
    .bind(&schema)
    .fetch_all(&mut *conn)
    .await?;
    let mut out = Checksums::default();
    if list.is_empty() {
        return Ok(out);
    }
    let qs = quote(&schema)?;
    let names = list
        .iter()
        .map(|(t, _)| quote(t).map(|q| format!("{qs}.{q}")))
        .collect::<Result<Vec<_>, _>>()?
        .join(", ");
    let rows = sqlx::raw_sql(sqlx::AssertSqlSafe(format!("CHECKSUM TABLE {names}")))
        .fetch_all(&mut *conn)
        .await?;
    let prefix = format!("{schema}.");
    let mut sums: HashMap<String, Option<i64>> = HashMap::new();
    for row in rows {
        let name: Option<Vec<u8>> = row.try_get_unchecked(0)?;
        let sum: Option<Vec<u8>> = row.try_get_unchecked(1)?;
        let name = name
            .map(|b| String::from_utf8_lossy(&b).into_owned())
            .unwrap_or_default();
        let sum = sum.and_then(|b| String::from_utf8_lossy(&b).trim().parse::<i64>().ok());
        let t = name.strip_prefix(&prefix).unwrap_or(&name).to_owned();
        sums.insert(t, sum);
    }
    for (t, kind) in list {
        if kind == "SEQUENCE" {
            out.sequences.insert(t.clone());
        }
        let s = sums.get(&t).copied().flatten();
        out.tables.insert(t, s);
    }
    Ok(out)
}

// --- dbdiff skenario -------------------------------------------------------------------------------------------------

/// Perlakuan tabel non-transaksional (MyISAM, Aria; W4, ci.md 2.4/7.6) di dbdiff skenario: `DIFFTEST_MYISAM`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MyisamMode {
    /// Jalan kembali (`DIFFTEST_MYISAM=report`, bawaan sampai M5 S9): selisih tabel non-transaksional dihitung dengan
    /// benar tetapi hanya dilaporkan ([`Delta::report`], [`compare_report`]; baris `difftest:myisam laporan` ditulis
    /// runner/CI S3), tidak menggagalkan.
    Report,
    /// Bawaan sejak M5 S9 (W4 dibalik sesudah aturan Error Log S9, M5-D3, paling lambat G2): selisihnya ikut
    /// [`Delta::tables`] dan [`compare`] (bergerbang).
    #[default]
    Gate,
}

impl MyisamMode {
    /// `DIFFTEST_MYISAM` (`gate`/kosong = [`MyisamMode::Gate`], `report`); nilai lain galat.
    pub fn from_env() -> Result<MyisamMode, DbError> {
        Self::parse(std::env::var("DIFFTEST_MYISAM").ok().as_deref())
    }

    /// Nama mode seperti nilai `DIFFTEST_MYISAM` (`gate`/`report`): kunci ringkasan `myisam_mode` dan teks baris
    /// `difftest:myisam` (handoff-wave2 bagian 9 butir 6, G2-fix-c).
    pub fn key(self) -> &'static str {
        match self {
            MyisamMode::Report => "report",
            MyisamMode::Gate => "gate",
        }
    }

    pub fn parse(raw: Option<&str>) -> Result<MyisamMode, DbError> {
        match raw.map(str::trim).unwrap_or("") {
            "" | "gate" => Ok(MyisamMode::Gate),
            "report" => Ok(MyisamMode::Report),
            other => Err(DbError::SiteConfig {
                path: "DIFFTEST_MYISAM".into(),
                msg: format!("nilai `{other}` tidak dikenal (report, gate)"),
            }),
        }
    }
}

/// Keadaan "sebelum" satu sisi: checksum, baris sequence dan tabel non-transaksional, dan koneksi bertransaksi
/// snapshot konsisten.
pub struct Snapshot {
    conn: MySqlConnection,
    before: Checksums,
    /// Isi "sebelum" yang dibaca saat `begin`, di luar transaksi snapshot: sequence (non-transaksional) dan tabel dasar
    /// ber-engine selain InnoDB (W4: `START TRANSACTION WITH CONSISTENT SNAPSHOT` tidak berlaku untuk MyISAM, jadi
    /// dibaca dari snapshot pun isinya "sesudah", ci.md 3.6).
    pre_rows: BTreeMap<String, Vec<DumpRow>>,
    /// Tabel dasar non-transaksional (subset `pre_rows`).
    non_tx: BTreeSet<String>,
    mode: MyisamMode,
}

impl Snapshot {
    /// Checksum awal, baris sequence dan tabel non-transaksional, lalu `START TRANSACTION WITH CONSISTENT SNAPSHOT,
    /// READ ONLY`. Mode tabel non-transaksional dari `DIFFTEST_MYISAM` ([`MyisamMode::from_env`]).
    pub async fn begin(opts: &MySqlConnectOptions) -> Result<Self, DbError> {
        Self::begin_with(opts, MyisamMode::from_env()?).await
    }

    /// [`Snapshot::begin`] dengan mode eksplisit.
    pub async fn begin_with(opts: &MySqlConnectOptions, mode: MyisamMode) -> Result<Self, DbError> {
        let mut conn = db::connect(opts).await?;
        let before = checksum_all(&mut conn, None).await?;
        let non_tx: BTreeSet<String> = sqlx::query_scalar::<_, String>(
            "SELECT TABLE_NAME FROM information_schema.TABLES WHERE TABLE_SCHEMA = DATABASE() \
             AND TABLE_TYPE = 'BASE TABLE' AND IFNULL(ENGINE, '') <> 'InnoDB'",
        )
        .fetch_all(&mut conn)
        .await?
        .into_iter()
        .collect();
        let mut pre_rows = BTreeMap::new();
        for s in before.sequences.iter().chain(non_tx.iter()) {
            pre_rows.insert(s.clone(), db::fetch_rows(&mut conn, s, None, None).await?);
        }
        sqlx::raw_sql("START TRANSACTION WITH CONSISTENT SNAPSHOT, READ ONLY")
            .execute(&mut conn)
            .await?;
        Ok(Self {
            conn,
            before,
            pre_rows,
            non_tx,
            mode,
        })
    }

    /// Tabel non-transaksional yang isinya dibaca saat `begin`.
    pub fn non_transactional(&self) -> &BTreeSet<String> {
        &self.non_tx
    }

    /// Selisih "sebelum" → keadaan sekarang di `after` (koneksi autocommit ke DB yang sama). Snapshot ditutup.
    /// Tabel non-transaksional masuk [`Delta::tables`] (mode `Gate`) atau [`Delta::report`] (mode `Report`).
    pub async fn finish(mut self, after: &mut MySqlConnection) -> Result<Delta, DbError> {
        let now = checksum_all(after, None).await?;
        let mut delta = Delta::default();
        for t in self.before.changed(&now) {
            let before = match self.pre_rows.remove(&t) {
                Some(rows) => rows,
                None if self.before.tables.contains_key(&t) => {
                    db::fetch_rows(&mut self.conn, &t, None, None).await?
                }
                None => Vec::new(),
            };
            let after_rows = if now.tables.contains_key(&t) {
                db::fetch_rows(after, &t, None, None).await?
            } else {
                Vec::new()
            };
            let td = TableDelta::between(before, after_rows);
            if self.non_tx.contains(&t) && self.mode == MyisamMode::Report {
                delta.report.insert(t, td);
            } else {
                delta.tables.insert(t, td);
            }
        }
        let _ = sqlx::raw_sql("ROLLBACK").execute(&mut self.conn).await;
        Ok(delta)
    }
}

/// Selisih isi DB satu sisi selama satu skenario, per tabel yang checksum-nya berubah.
#[derive(Debug, Clone, Default)]
pub struct Delta {
    pub tables: BTreeMap<String, TableDelta>,
    /// Tabel non-transaksional dalam mode [`MyisamMode::Report`]: selisihnya benar tetapi hanya dilaporkan
    /// ([`compare_report`]), tidak ikut [`compare`].
    pub report: BTreeMap<String, TableDelta>,
}

/// Multiset baris yang hilang dan yang muncul (baris yang diubah = satu `removed` + satu `added`).
#[derive(Debug, Clone, Default)]
pub struct TableDelta {
    pub removed: Vec<DumpRow>,
    pub added: Vec<DumpRow>,
}

impl TableDelta {
    pub fn between(before: Vec<DumpRow>, after: Vec<DumpRow>) -> Self {
        let key = |r: &DumpRow| serde_json::to_string(&r.values).unwrap_or_default();
        let mut pool: HashMap<String, usize> = HashMap::new();
        for r in &before {
            *pool.entry(key(r)).or_default() += 1;
        }
        let mut added = Vec::new();
        for r in after {
            match pool.get_mut(&key(&r)) {
                Some(n) if *n > 0 => *n -= 1,
                _ => added.push(r),
            }
        }
        let mut removed = Vec::new();
        for r in before {
            if let Some(n) = pool.get_mut(&key(&r))
                && *n > 0
            {
                *n -= 1;
                removed.push(r);
            }
        }
        Self { removed, added }
    }

    pub fn is_empty(&self) -> bool {
        self.removed.is_empty() && self.added.is_empty()
    }
}

/// Bandingkan selisih kedua sisi; kembalikan baris laporan (kosong = lulus). `norms` = state masker/token sisi
/// (salinan dari runner; placeholder baru ditambahkan di sini, untuk legenda laporan), `key` = `encryption_key` untuk
/// aturan `decrypt`, `tol` = batas pergeseran timestamp dalam detik ([`compare_paired`]).
pub fn compare(
    deltas: [&Delta; 2],
    cfg: &Config,
    norms: [&mut SideNorm; 2],
    key: Option<&str>,
    labels: Labels<'_>,
    tol: f64,
) -> Vec<String> {
    let mut lines = Vec::new();
    let changed = |d: &Delta| -> BTreeSet<String> {
        d.tables
            .iter()
            .filter(|(t, td)| !td.is_empty() && !cfg.excluded(t))
            .map(|(t, _)| t.clone())
            .collect()
    };
    let (ca, cb) = (changed(deltas[0]), changed(deltas[1]));
    for (label, only) in [
        (labels.a, ca.difference(&cb).cloned().collect::<Vec<_>>()),
        (labels.b, cb.difference(&ca).cloned().collect::<Vec<_>>()),
    ] {
        if !only.is_empty() {
            lines.push(format!(
                "dbdiff: tabel berubah hanya di {label}: {}",
                only.join(", ")
            ));
        }
    }
    let union: BTreeSet<String> = ca.union(&cb).cloned().collect();
    let [na, nb] = norms;
    let empty = TableDelta::default();
    let side = |d: &Delta, norm: &mut SideNorm, lines: &mut Vec<String>| {
        let mut obj = Map::new();
        for t in &union {
            let td = d.tables.get(t).unwrap_or(&empty);
            let rule = cfg.rule(t);
            let mut part = Map::new();
            for (k, rows) in [("removed", &td.removed), ("added", &td.added)] {
                part.insert(
                    k.to_owned(),
                    prepare_rows(rows, rule, norm, key, lines, t, Scope::Scenario),
                );
            }
            obj.insert(t.clone(), Value::Object(part));
        }
        Value::Object(obj)
    };
    let va = side(deltas[0], na, &mut lines);
    let vb = side(deltas[1], nb, &mut lines);
    match compare_paired("dbdiff", va, vb, [na, nb], labels, tol) {
        Ok(d) => lines.extend(d),
        Err(e) => lines.push(format!("dbdiff: {e}")),
    }
    lines
}

/// Mode laporan W4 ([`MyisamMode::Report`]): bandingkan [`Delta::report`] kedua sisi dengan aturan yang sama dengan
/// [`compare`]. Baris yang dihasilkan informatif (runner/CI S3 mencatatnya sebagai `difftest:myisam laporan`), tidak
/// menggagalkan skenario. Kosong bila tidak ada tabel non-transaksional yang berubah atau selisihnya sama.
pub fn compare_report(
    deltas: [&Delta; 2],
    cfg: &Config,
    norms: [&mut SideNorm; 2],
    key: Option<&str>,
    labels: Labels<'_>,
    tol: f64,
) -> Vec<String> {
    if deltas
        .iter()
        .all(|d| d.report.values().all(TableDelta::is_empty))
    {
        return Vec::new();
    }
    let as_tables = |d: &Delta| Delta {
        tables: d.report.clone(),
        report: BTreeMap::new(),
    };
    let (a, b) = (as_tables(deltas[0]), as_tables(deltas[1]));
    compare([&a, &b], cfg, norms, key, labels, tol)
        .into_iter()
        .map(|l| format!("myisam laporan: {l}"))
        .collect()
}

/// Token berpasangan ([`normalize_pair`]) lalu bandingkan; bila isinya sama, periksa pergeseran timestamp pada nilai
/// sebelum token (temuan review L7-05). `normalize_pair` mempertahankan literal hanya untuk token yang muncul di kedua
/// sisi, jadi dua datetime berbeda di posisi sejajar sama-sama menjadi `<TSn>`; tanpa cek ini datetime yang hanya
/// dilihat dbdiff (mis. `posting_dt` kiriman klien yang disimpan apa adanya, `model/document.py:get_valid_dict` dan
/// `db_insert`, atau `tabUser.last_login`) boleh bergeser berapa pun. Sama dengan `expect_same`/`db_check` di runner
/// (`diff::drift`, batas `ts_tolerance` skenario, bawaan 300 detik). Baris sejajar karena urutan H1 diawali `creation`.
fn compare_paired(
    path: &str,
    mut va: Value,
    mut vb: Value,
    norms: [&mut SideNorm; 2],
    labels: Labels<'_>,
    tol: f64,
) -> Result<Vec<String>, crate::normalize::NormalizeError> {
    let [na, nb] = norms;
    let (raw_a, raw_b) = (va.clone(), vb.clone());
    normalize_pair(&mut va, &mut vb, na, nb)?;
    let mut lines = diff_opt(path, Some(&va), Some(&vb), labels);
    if lines.is_empty() {
        drift(path, &raw_a, &raw_b, tol, labels, &mut lines);
    }
    Ok(lines)
}

/// Jenis dbdiff yang memanggil [`prepare_rows`]: aturan [`TableRule::full`] hanya untuk dbdiff penuh.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Scope {
    Scenario,
    Full,
}

/// Baris satu sisi → array ternormalisasi tahap sisi: dekripsi, aturan tabel, (dbdiff penuh: key JSON → placeholder),
/// urutan H1 (dbdiff penuh: tanpa kolom bernomor), (dbdiff penuh: kolom bernomor), masker sisi, `volatile`.
fn prepare_rows(
    rows: &[DumpRow],
    rule: Option<&TableRule>,
    norm: &mut SideNorm,
    key: Option<&str>,
    notes: &mut Vec<String>,
    table: &str,
    scope: Scope,
) -> Value {
    let mut rows: Vec<DumpRow> = rows.to_vec();
    if let Some(r) = rule {
        apply_rule(&mut rows, r, key, |m| {
            notes.push(format!("dbdiff {table}: {m}"))
        });
    }
    let full = rule
        .and_then(|r| r.full.as_ref())
        .filter(|_| scope == Scope::Full);
    if let Some(f) = full {
        apply_json_keys(&mut rows, f);
    }
    let neutral: Vec<String> = full
        .map(|f| f.number_columns.keys().cloned().collect())
        .unwrap_or_default();
    let n = norm.clone();
    let mut v = db::finish_neutral(
        &mut rows,
        &|s: &str| n.mask_str(s).unwrap_or_else(|| s.to_owned()),
        &neutral,
    );
    if let Some(f) = full {
        number_columns(&mut v, f);
    }
    mask_plain(&mut v, norm);
    apply_volatile(&mut v, norm);
    v
}

/// [`FullRule::json_keys`]: nilai string tidak kosong key JSON di kolom teks → `<PLACEHOLDER>` (teks lain tetap).
fn apply_json_keys(rows: &mut [DumpRow], f: &FullRule) {
    let res: Vec<(&String, Regex, String)> = f
        .json_keys
        .iter()
        .flat_map(|(col, keys)| {
            keys.iter().filter_map(move |(k, ph)| {
                let re = format!(r#"("{}"\s*:\s*")(?:[^"\\]|\\.)+""#, regex::escape(k));
                Regex::new(&re)
                    .ok()
                    .map(|re| (col, re, format!("${{1}}<{ph}>\"")))
            })
        })
        .collect();
    for row in rows.iter_mut() {
        for (col, re, with) in &res {
            if let Some(Value::String(s)) = row.values.get_mut(col.as_str())
                && re.is_match(s)
            {
                *s = re.replace_all(s, with.as_str()).into_owned();
            }
        }
    }
}

/// [`FullRule::number_columns`]: nilai kolom → `<PREFIXn>` menurut urutan baris yang sudah diurutkan (nilai sama →
/// nomor sama, per kolom, per sisi). `null` tetap `null`.
fn number_columns(v: &mut Value, f: &FullRule) {
    let Value::Array(rows) = v else { return };
    for (col, prefix) in &f.number_columns {
        let mut seen: IndexMap<String, String> = IndexMap::new();
        for row in rows.iter_mut() {
            if let Some(Value::String(s)) = row.get_mut(col.as_str()) {
                let n = seen.len() + 1;
                let ph = seen
                    .entry(s.clone())
                    .or_insert_with(|| format!("<{prefix}{n}>"))
                    .clone();
                *s = ph;
            }
        }
    }
}

/// Terapkan aturan tabel ke baris (urutan: dekripsi, buang kolom, masker kolom, masker pola). Token yang persis sama
/// dengan [`TableRule::decrypt_invalid`] tidak didekripsi (literal); semua kegagalan dekripsi lain dilaporkan lewat `note`.
pub fn apply_rule(
    rows: &mut [DumpRow],
    r: &TableRule,
    key: Option<&str>,
    mut note: impl FnMut(String),
) {
    let pats: Vec<(String, Vec<Regex>)> = r
        .mask_patterns
        .iter()
        .map(|(c, ps)| {
            (
                c.clone(),
                ps.iter().filter_map(|p| Regex::new(p).ok()).collect(),
            )
        })
        .collect();
    for (i, row) in rows.iter_mut().enumerate() {
        for col in &r.decrypt {
            if let Some(Value::String(s)) = row.values.get_mut(col)
                && s.starts_with("gAAAAA")
            {
                let known_bad = r.decrypt_invalid.iter().any(|t| t == s);
                match key {
                    None => note(format!("decrypt `{col}`: encryption_key tidak ada")),
                    Some(k) => match karat_auth::crypto::fernet_decrypt(s, k) {
                        Ok(_) if known_bad => note(format!(
                            "decrypt `{col}` baris {i}: token decrypt_invalid bisa didekripsi (aturan basi)"
                        )),
                        Ok(plain) => *s = plain,
                        Err(karat_auth::crypto::DecryptError::InvalidToken) if known_bad => {}
                        Err(e) => note(format!("decrypt `{col}` baris {i}: {e}")),
                    },
                }
            }
        }
        for col in &r.exclude_columns {
            row.values.shift_remove(col);
        }
        for col in &r.mask_columns {
            if let Some(v) = row.values.get_mut(col)
                && !v.is_null()
            {
                *v = json!(MASK);
            }
        }
        for (col, res) in &pats {
            if let Some(Value::String(s)) = row.values.get_mut(col) {
                for re in res {
                    if re.is_match(s) {
                        *s = re.replace_all(s, MASK).into_owned();
                    }
                }
            }
        }
    }
}

// --- dbdiff penuh --------------------------------------------------------------------------------------------------

/// Hasil dbdiff penuh.
#[derive(Debug, Default)]
pub struct FullReport {
    /// Jumlah tabel/sequence yang dibandingkan lewat checksum.
    pub tables: usize,
    /// Tabel yang checksum-nya berbeda (setelah `exclude`).
    pub differing: Vec<String>,
    /// Tabel yang dikecualikan aturan dan checksum-nya berbeda.
    pub excluded: Vec<String>,
    /// Baris laporan selisih (kosong = isi sama setelah normalisasi).
    pub lines: Vec<String>,
}

impl FullReport {
    pub fn ok(&self) -> bool {
        self.lines.is_empty()
    }
}

/// Masker sisi untuk dbdiff penuh: IP klien yang hanya ada di satu sisi (`tabUser.last_ip`), nama DB.
pub async fn full_side_norms(
    conns: [&mut MySqlConnection; 2],
    hosts: [(&str, &str); 2],
) -> Result<[SideNorm; 2], DbError> {
    let mut ips: Vec<BTreeSet<String>> = Vec::with_capacity(2);
    let mut dbs = Vec::with_capacity(2);
    let mut cs = Vec::with_capacity(2);
    for c in conns {
        let rows: Vec<Option<String>> = sqlx::query_scalar(
            "SELECT DISTINCT last_ip FROM `tabUser` WHERE IFNULL(last_ip, '') <> ''",
        )
        .fetch_all(&mut *c)
        .await?;
        ips.push(
            rows.into_iter()
                .flatten()
                .map(|s| s.trim().to_owned())
                .collect(),
        );
        let d: Option<String> = sqlx::query_scalar("SELECT DATABASE()")
            .fetch_one(&mut *c)
            .await?;
        dbs.push(d);
        cs.push(c);
    }
    let mut out = Vec::with_capacity(2);
    for (i, (host, origin)) in hosts.into_iter().enumerate() {
        let mut n = SideNorm::new(host, origin);
        let other = &ips[1 - i];
        for ip in ips[i].difference(other) {
            n.add_value_mask(ip, "<CLIENT_IP>", crate::normalize::Bound::Ip);
        }
        if let Some(d) = &dbs[i] {
            n.add_value_mask(d, "<DB>", crate::normalize::Bound::Ident);
        }
        out.push(n);
    }
    let b = out.pop().unwrap_or_default();
    let a = out.pop().unwrap_or_default();
    Ok([a, b])
}

/// Bandingkan dua DB utuh: checksum semua tabel, lalu isi tabel yang berbeda (aturan `cfg`, batas pergeseran
/// timestamp `tol` detik). Semua tabel yang berbeda dibaca dulu, supaya bukti nama hash lintas tabel
/// ([`full_hash_evidence`]) terkumpul sebelum tabel pertama dinormalisasi ([`full_tables`]).
pub async fn full(
    conns: [&mut MySqlConnection; 2],
    cfg: &Config,
    norms: [SideNorm; 2],
    key: Option<&str>,
    labels: Labels<'_>,
    tol: f64,
) -> Result<FullReport, DbError> {
    let [ca, cb] = conns;
    let sa = checksum_all(ca, None).await?;
    let sb = checksum_all(cb, None).await?;
    let mut rep = FullReport {
        tables: sa.tables.len().max(sb.tables.len()),
        ..FullReport::default()
    };
    let mut tables = Vec::new();
    for t in sa.changed(&sb) {
        if cfg.excluded(&t) {
            rep.excluded.push(t);
            continue;
        }
        let ra = if sa.tables.contains_key(&t) {
            db::fetch_rows(ca, &t, None, None).await?
        } else {
            rep.lines
                .push(format!("dbdiff[{t}]: tabel hanya ada di {}", labels.b));
            continue;
        };
        let rb = if sb.tables.contains_key(&t) {
            db::fetch_rows(cb, &t, None, None).await?
        } else {
            rep.lines
                .push(format!("dbdiff[{t}]: tabel hanya ada di {}", labels.a));
            continue;
        };
        tables.push((t, [ra, rb]));
    }
    full_tables(&tables, cfg, norms, key, labels, tol, &mut rep)?;
    // M5 S2: index, `MODIFY`, dan engine tidak mengubah `CHECKSUM TABLE` (customize.md H-C2), jadi dbdiff penuh juga
    // membandingkan skema kedua DB (nama DB dinormalisasi).
    let (dba, dbb) = (current_db(ca).await?, current_db(cb).await?);
    let (xa, xb) = (
        SchemaDump::load(ca, &dba).await?,
        SchemaDump::load(cb, &dbb).await?,
    );
    for d in crate::schema::delta_lines(&xa.diff(&xb)) {
        rep.lines.push(format!(
            "dbdiff skema (A = {}, B = {}): {d}",
            labels.a, labels.b
        ));
    }
    Ok(rep)
}

/// `DATABASE()` koneksi.
async fn current_db(conn: &mut MySqlConnection) -> Result<String, DbError> {
    sqlx::query_scalar::<_, Option<String>>("SELECT DATABASE()")
        .fetch_one(&mut *conn)
        .await?
        .ok_or_else(|| DbError::NoTable("(koneksi tanpa database)".into()))
}

/// Bagian dbdiff penuh tanpa DB: bukti nama hash lintas tabel dari semua `tables` (pasangan baris sisi A dan B tabel
/// yang checksum-nya berbeda) dipasang ke `norms`, lalu tiap tabel dibandingkan ([`full_table`]) dan hasilnya
/// ditambahkan ke `rep`. Urutan `tables` tidak memengaruhi bukti (K-G1-4).
pub fn full_tables(
    tables: &[(String, [Vec<DumpRow>; 2])],
    cfg: &Config,
    mut norms: [SideNorm; 2],
    key: Option<&str>,
    labels: Labels<'_>,
    tol: f64,
    rep: &mut FullReport,
) -> Result<(), DbError> {
    let pairs: Vec<[&[DumpRow]; 2]> = tables
        .iter()
        .map(|(_, [a, b])| [a.as_slice(), b.as_slice()])
        .collect();
    let [ea, eb] = full_hash_evidence(&pairs);
    norms[0].add_hash_evidence(ea);
    norms[1].add_hash_evidence(eb);
    let [ta, tb] = full_timed_digit_evidence(&pairs);
    norms[0].add_timed_digit_evidence(ta);
    norms[1].add_timed_digit_evidence(tb);
    for (t, [ra, rb]) in tables {
        let d = full_table(
            t,
            [ra, rb],
            cfg,
            &mut norms,
            key,
            labels,
            &mut rep.lines,
            tol,
        )?;
        if !d.is_empty() {
            rep.differing.push(t.clone());
            rep.lines.extend(d);
        }
    }
    Ok(())
}

/// Kolom yang memuat nama dokumen di tabel bawaan Frappe: `name`, `parent` (baris anak), dan kolom rujukan nama
/// (`tabDeleted Document.deleted_name`, `reference_name` Comment/Communication/Activity Log/View Log/ToDo,
/// `tabVersion.docname`, `tabNotification Log.document_name`, `tabFile.attached_to_name`, `tabDocShare.share_name`,
/// `tabDynamic Link.link_name`, `timeline_name`). Kolom teks lain (`fieldname`, `subject`, `defkey`, `field`) tidak
/// pernah menjadi bukti, walau isinya kata 10 huruf `a-v` (B-6: `references`, `parameters`, `dashboards`).
const NAME_COLUMNS: &[&str] = &[
    "name",
    "parent",
    "deleted_name",
    "reference_name",
    "docname",
    "document_name",
    "attached_to_name",
    "share_name",
    "link_name",
    "timeline_name",
];

/// Bukti nama hash lintas tabel untuk dbdiff penuh (K-G1-4; temuan G1-INT-1, saran B-6 review G1).
///
/// Masalahnya: nama `make_autoname("hash")` tanpa angka (±2,4% nama, `normalize::paired_hashes`) hanya dikenali
/// dengan bukti, dan dbdiff penuh tidak punya jendela request. Nama dokumen yang dihapus hanya muncul utuh di
/// `tabDeleted Document.deleted_name`, sedangkan `tabComment.subject` (`delete_doc.py: insert_feed`, `"{doctype}
/// {name}"`) memuatnya di dalam teks. `HashRule::of` hanya melihat tabel yang sedang dibandingkan, jadi token itu tetap
/// literal dan dbdiff gagal palsu (run CI G1 `20261211T131807Z`).
///
/// Bukti per sisi dipersempit supaya kata biasa tidak ikut (B-6):
/// - hanya nilai utuh kolom nama ([`NAME_COLUMNS`]) yang berbentuk nama 10 karakter dan memuat huruf
///   (`normalize::is_hash_like`; angka 10 digit tetap literal);
/// - hanya dari baris baru sisi itu, yaitu baris yang tidak ada persis sama di sisi lain (kedua DB dimulai dari
///   snapshot yang sama, jadi baris pristine yang tidak berubah sama di kedua sisi);
/// - dikurangi token yang muncul literal (kata `[0-9A-Za-z_]+`) di mana pun di dump sisi lain, termasuk kolom
///   bukan nama. Nama pristine yang masih ada di sisi lain, fieldname skema, dan nama yang dibuat sama di kedua sisi
///   (mis. Workspace bernama tetap) gugur di sini. Pengganti "dikurangi token pristine": dbdiff penuh tidak membaca DB
///   pristine; baris pristine yang hanya terhapus di satu sisi tetap terlihat sebagai beda jumlah baris.
///
/// Bukti hanya membuat token itu dikenali sebagai hash di sisinya ([`SideNorm::add_hash_evidence`]); pasangan dua
/// token tetap harus sejajar dan masing-masing berbukti di sisinya sendiri, sehingga kata yang hanya ada di satu sisi
/// tetap literal dan bedanya terlihat.
pub fn full_hash_evidence(tables: &[[&[DumpRow]; 2]]) -> [BTreeSet<String>; 2] {
    let mut literal: [HashSet<String>; 2] = [HashSet::new(), HashSet::new()];
    for pair in tables {
        for (side, rows) in pair.iter().enumerate() {
            for row in rows.iter() {
                for v in row.values.values() {
                    if let Value::String(s) = v {
                        literal[side].extend(
                            s.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                                .filter(|w| w.len() == 10)
                                .map(str::to_owned),
                        );
                    }
                }
            }
        }
    }
    let mut out: [BTreeSet<String>; 2] = [BTreeSet::new(), BTreeSet::new()];
    for pair in tables {
        for side in 0..2 {
            let other = 1 - side;
            let fresh = TableDelta::between(pair[other].to_vec(), pair[side].to_vec()).added;
            for row in &fresh {
                for col in NAME_COLUMNS {
                    if let Some(Value::String(s)) = row.values.get(*col)
                        && s.len() == 10
                        && crate::normalize::is_hash_like(s)
                        && !literal[other].contains(s.as_str())
                    {
                        out[side].insert(s.clone());
                    }
                }
            }
        }
    }
    out
}

/// Bukti nama hash seluruhnya angka per sisi untuk dbdiff penuh ([`timed_digit_names`] atas baris baru tiap tabel),
/// dikurangi token yang muncul literal di dump sisi lain seperti [`full_hash_evidence`]. Dipasang lewat
/// [`SideNorm::add_timed_digit_evidence`].
pub fn full_timed_digit_evidence(tables: &[[&[DumpRow]; 2]]) -> [BTreeSet<String>; 2] {
    let mut literal: [HashSet<String>; 2] = [HashSet::new(), HashSet::new()];
    for pair in tables {
        for (side, rows) in pair.iter().enumerate() {
            for row in rows.iter() {
                for v in row.values.values() {
                    if let Value::String(s) = v {
                        literal[side].extend(
                            s.split(|c: char| !c.is_ascii_alphanumeric())
                                .filter(|w| w.len() == 10)
                                .map(str::to_owned),
                        );
                    }
                }
            }
        }
    }
    let mut out: [BTreeSet<String>; 2] = [BTreeSet::new(), BTreeSet::new()];
    for pair in tables {
        for side in 0..2 {
            let other = 1 - side;
            let fresh = TableDelta::between(pair[other].to_vec(), pair[side].to_vec()).added;
            out[side].extend(
                timed_digit_names(&fresh)
                    .into_iter()
                    .filter(|s| !literal[other].contains(s.as_str())),
            );
        }
    }
    out
}

/// Kelonggaran (desidetik) selisih awalan waktu nama terhadap `creation` baris ([`timed_digit_names`]).
const TIMED_NAME_SLACK_DS: i64 = 2;
/// Jumlah nama berhuruf sebaris tabel yang selisihnya harus cocok ([`timed_digit_names`]).
const TIMED_NAME_MIN_VOTES: usize = 3;

/// `creation` `YYYY-MM-DD HH:MM:SS[.ffffff]` sebagai desidetik sejak epoch dengan jam dinding dibaca sebagai UTC. Zona
/// situs (`System Settings.time_zone`) tidak dibaca: selisihnya konstan per sisi dan hilang karena
/// [`timed_digit_names`] membandingkan dengan nama berhuruf di tabel dan sisi yang sama.
fn creation_ds(s: &str) -> Option<i64> {
    let (date, time) = s.split_once(' ')?;
    let mut d = date.splitn(3, '-').map(str::parse::<i32>);
    let (y, m, day) = (d.next()?.ok()?, d.next()?.ok()?, d.next()?.ok()?);
    let month = time::Month::try_from(u8::try_from(m).ok()?).ok()?;
    let date = time::Date::from_calendar_date(y, month, u8::try_from(day).ok()?).ok()?;
    let (hms, frac) = time.split_once('.').unwrap_or((time, ""));
    let mut t = hms.splitn(3, ':').map(str::parse::<i64>);
    let (hh, mm, ss) = (t.next()?.ok()?, t.next()?.ok()?, t.next()?.ok()?);
    let tenth = frac
        .bytes()
        .next()
        .map_or(Some(0), |c| c.is_ascii_digit().then(|| i64::from(c - b'0')))?;
    let days = i64::from(date.to_julian_day()) - 2_440_588;
    Some(((days * 86_400) + hh * 3_600 + mm * 60 + ss) * 10 + tenth)
}

/// Nama `make_autoname("hash")` yang kebetulan seluruhnya angka (≈ 8,9e-6 per nama, 3,0e-4 saat awalan waktu angka
/// semua) di kolom `name` baris baru satu sisi. dbdiff penuh tidak punya jendela request (bukti K29), jadi buktinya
/// `creation` baris itu sendiri: awalan waktu nama (`_get_timestamp_prefix`, epoch) dikurangi `creation` (jam dinding
/// zona situs) adalah selisih zona yang sama untuk setiap nama hash tabel itu. Angka 10 digit diterima bila
/// selisihnya cocok (±[`TIMED_NAME_SLACK_DS`]) dengan paling sedikit [`TIMED_NAME_MIN_VOTES`] nama berhuruf baris baru
/// di tabel dan sisi yang sama. Peluang angka bukan nama lolos ≈ 5/32768 per token, setara bukti jendela K29; pasangan
/// tetap wajib berhuruf di sisi lain (dua angka tidak pernah dipasangkan). Gladi resik G4 `20261212T173313Z`: oracle
/// `tabActivity Log` bernama `3902533522` membuat nomor `<Hn>` bergeser di segmen sebelum `write/naming/series_default`.
fn timed_digit_names(fresh: &[DumpRow]) -> Vec<String> {
    let period = crate::normalize::TS_PREFIX_PERIOD;
    let delta = |row: &DumpRow| -> Option<(String, i64)> {
        let Some(Value::String(name)) = row.values.get("name") else {
            return None;
        };
        let Some(Value::String(creation)) = row.values.get("creation") else {
            return None;
        };
        let p = crate::normalize::name_ts_prefix(name)?;
        Some((
            name.clone(),
            (p - creation_ds(creation)?).rem_euclid(period),
        ))
    };
    let votes: Vec<i64> = fresh
        .iter()
        .filter_map(delta)
        .filter(|(n, _)| crate::normalize::is_hash_like(n))
        .map(|(_, d)| d)
        .collect();
    let near = |a: i64, b: i64| {
        let x = (a - b).rem_euclid(period);
        x.min(period - x) <= TIMED_NAME_SLACK_DS
    };
    fresh
        .iter()
        .filter_map(delta)
        .filter(|(n, d)| {
            n.bytes().all(|c| c.is_ascii_digit())
                && votes.iter().filter(|v| near(**v, *d)).count() >= TIMED_NAME_MIN_VOTES
        })
        .map(|(n, _)| n)
        .collect()
}

/// Isi satu tabel dbdiff penuh kedua sisi: aturan `cfg` (termasuk [`TableRule::full`]), lalu token berpasangan dan cek
/// pergeseran timestamp (`tol` detik, [`compare_paired`]). Baris selisih dikembalikan; catatan aturan (mis. dekripsi
/// gagal) ditambahkan ke `notes`.
#[allow(clippy::too_many_arguments)]
pub fn full_table(
    t: &str,
    rows: [&[DumpRow]; 2],
    cfg: &Config,
    norms: &mut [SideNorm; 2],
    key: Option<&str>,
    labels: Labels<'_>,
    notes: &mut Vec<String>,
    tol: f64,
) -> Result<Vec<String>, DbError> {
    let rule = cfg.rule(t);
    let [na, nb] = norms;
    let va = prepare_rows(rows[0], rule, na, key, notes, t, Scope::Full);
    let vb = prepare_rows(rows[1], rule, nb, key, notes, t, Scope::Full);
    compare_paired(&format!("dbdiff[{t}]"), va, vb, [na, nb], labels, tol)
        .map_err(|e| DbError::NoTable(format!("normalisasi {t}: {e}")))
}

// --- Reset sadar-skema dari DB pristine (H8; M5 S2: H-C1, O1) ------------------------------------------------------

/// Checksum dan skema satu DB, bahan [`plan_reset`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DbFacts {
    pub sums: Checksums,
    pub schema: SchemaDump,
}

impl DbFacts {
    /// Baca checksum ([`checksum_all`]) dan skema ([`SchemaDump::load`]) DB `db` lewat koneksi admin.
    pub async fn load(admin: &mut MySqlConnection, db: &str) -> Result<DbFacts, DbError> {
        Ok(DbFacts {
            sums: checksum_all(admin, Some(db)).await?,
            schema: SchemaDump::load(admin, db).await?,
        })
    }
}

/// Keadaan DB pristine (dibaca sekali per run): checksum, skema, dan baris sequence.
#[derive(Debug, Clone)]
pub struct Pristine {
    pub db: String,
    pub sums: Checksums,
    /// Skema DB pristine (sidik per tabel; dasar [`plan_reset`]).
    pub schema: SchemaDump,
    /// `next_not_cached_value` per sequence.
    pub seq_next: BTreeMap<String, String>,
}

impl Pristine {
    /// Fakta DB pristine untuk [`plan_reset`].
    pub fn facts(&self) -> DbFacts {
        DbFacts {
            sums: self.sums.clone(),
            schema: self.schema.clone(),
        }
    }
}

/// Baca checksum, skema, dan nilai sequence DB pristine `db` lewat koneksi admin (server MariaDB yang sama dengan DB
/// target).
pub async fn load_pristine(admin: &mut MySqlConnection, db: &str) -> Result<Pristine, DbError> {
    let sums = checksum_all(admin, Some(db)).await?;
    if sums.tables.is_empty() {
        return Err(DbError::NoTable(format!(
            "DB pristine `{db}` kosong atau tidak ada"
        )));
    }
    let schema = SchemaDump::load(admin, db).await?;
    let mut seq_next = BTreeMap::new();
    for s in &sums.sequences {
        let v: Option<Vec<u8>> = sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
            "SELECT next_not_cached_value FROM {}.{}",
            quote(db)?,
            quote(s)?
        )))
        .fetch_one(&mut *admin)
        .await?
        .try_get_unchecked(0)?;
        let v = v
            .map(|b| String::from_utf8_lossy(&b).into_owned())
            .unwrap_or_default();
        seq_next.insert(s.clone(), v);
    }
    Ok(Pristine {
        db: db.to_owned(),
        sums,
        schema,
        seq_next,
    })
}

/// Aksi reset satu tabel (ci.md 7.2 O1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TableAction {
    /// Checksum dan sidik skema sama dengan pristine.
    Skip,
    /// Skema sama, isi beda: `DELETE` + `INSERT … SELECT` dalam satu transaksi.
    Dml,
    /// Skema beda (DDL Custom Field, Property Setter, Customize Form): `DROP TABLE` + `CREATE TABLE … LIKE <pristine>`
    /// + `INSERT … SELECT` (DDL meng-commit implisit, jadi di luar transaksi DML).
    Rebuild,
    /// Sequence berubah: `ALTER SEQUENCE … RESTART WITH <nilai pristine>` (`SETVAL` tidak bisa turun).
    Sequence,
    /// Tidak bisa dipulihkan dari pristine (tabel di luar pristine, tabel hilang, objek non-tabel, FK, sidik sequence):
    /// pemanggil jatuh ke pemulihan penuh (impor snapshot).
    Fail(String),
}

/// Rencana reset `now` ke `pristine` (fungsi murni): satu aksi per tabel atau objek, urut nama. Objek non-tabel
/// (VIEW, TRIGGER, ROUTINE, EVENT) di salah satu sisi saja = `Fail`; tabel di luar pristine = `Fail` (DocType baru =
/// M6); tabel pristine yang hilang = `Fail`.
pub fn plan_reset(now: &DbFacts, pristine: &DbFacts) -> Vec<(String, TableAction)> {
    let mut out = Vec::new();
    for o in now
        .schema
        .objects
        .symmetric_difference(&pristine.schema.objects)
    {
        let why = if now.schema.objects.contains(o) {
            "objek non-tabel di luar pristine"
        } else {
            "objek non-tabel pristine hilang"
        };
        out.push((o.clone(), TableAction::Fail(why.to_owned())));
    }
    let names: BTreeSet<&String> = now
        .sums
        .tables
        .keys()
        .chain(pristine.sums.tables.keys())
        .chain(now.schema.tables.keys())
        .chain(pristine.schema.tables.keys())
        .collect();
    for t in names {
        let action = match (now.schema.tables.get(t), pristine.schema.tables.get(t)) {
            (Some(_), None) => {
                TableAction::Fail("tabel di luar pristine (DocType baru = M6)".to_owned())
            }
            (None, Some(_)) => TableAction::Fail("tabel pristine hilang".to_owned()),
            (None, None) => TableAction::Fail("tabel tanpa skema terbaca".to_owned()),
            (Some(n), Some(p)) => {
                let same_schema = n.fingerprint() == p.fingerprint();
                let sum_now = now.sums.tables.get(t).copied().flatten();
                let sum_p = pristine.sums.tables.get(t).copied().flatten();
                // Checksum tidak diberikan server: tidak bisa dibuktikan sama, jadi dipulihkan.
                let same_sum = sum_p.is_some() && sum_now == sum_p;
                let seq = p.table_type == "SEQUENCE";
                if n.table_type != p.table_type {
                    TableAction::Fail(format!(
                        "jenis objek berubah: {} -> {}",
                        p.table_type, n.table_type
                    ))
                } else if seq && !same_schema {
                    TableAction::Fail("sidik skema sequence berubah".to_owned())
                } else if seq {
                    if same_sum {
                        TableAction::Skip
                    } else {
                        TableAction::Sequence
                    }
                } else if !same_schema {
                    if !n.foreign_keys.is_empty() || !p.foreign_keys.is_empty() {
                        TableAction::Fail(
                            "skema tabel ber-foreign key berubah (CREATE TABLE … LIKE tidak menyalin FK)"
                                .to_owned(),
                        )
                    } else {
                        TableAction::Rebuild
                    }
                } else if same_sum {
                    TableAction::Skip
                } else {
                    TableAction::Dml
                }
            }
        };
        out.push((t.clone(), action));
    }
    out
}

/// Hasil satu reset.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ResetStats {
    /// Tabel yang dipulihkan lewat DML.
    pub tables: Vec<String>,
    /// Tabel yang dibangun ulang (skema beda).
    pub rebuilt: Vec<String>,
    pub sequences: Vec<String>,
}

/// Galat reset sadar-skema.
#[derive(Debug, thiserror::Error)]
pub enum ResetError {
    #[error(transparent)]
    Db(#[from] DbError),
    /// Pagar oracle hidup (M5-D18 h butir 1): pesan diawali `TIDAK-DIJALANKAN`.
    #[error("{0}")]
    Refused(String),
    /// Target sama dengan pristine, atau nama DB tidak sah.
    #[error("{0}")]
    BadTarget(String),
    /// Ada aksi `Fail`: pemanggil jatuh ke pemulihan penuh.
    #[error("reset `{target}` tidak bisa dari pristine `{pristine}`: {}", .reasons.join("; "))]
    Plan {
        target: String,
        pristine: String,
        reasons: Vec<String>,
    },
    /// Sesudah eksekusi, checksum atau sidik masih beda (atau `--verify-only` menemukan beda).
    #[error("`{target}` berbeda dari pristine `{pristine}`: {}", .tables.join("; "))]
    Verify {
        target: String,
        pristine: String,
        tables: Vec<String>,
    },
}

/// Batas tunggu kunci sesi admin reset (detik; `lock_wait_timeout` MDL dan `innodb_lock_wait_timeout` baris), supaya
/// DDL atau DELETE yang tertahan transaksi menggantung gagal cepat, bukan menunggu `lock_wait_timeout` server 86400
/// (ci.md 6.1 butir 4). `DIFFTEST_RESET_LOCK_WAIT` menimpanya.
pub const RESET_LOCK_WAIT: u64 = 60;

fn reset_lock_wait() -> u64 {
    std::env::var("DIFFTEST_RESET_LOCK_WAIT")
        .ok()
        .and_then(|v| v.trim().parse().ok())
        .filter(|v| *v > 0)
        .unwrap_or(RESET_LOCK_WAIT)
}

/// Uraian aksi selain `Skip` (`<tabel>: <aksi>`).
pub fn describe_plan(plan: &[(String, TableAction)]) -> Vec<String> {
    plan.iter()
        .filter(|(_, a)| *a != TableAction::Skip)
        .map(|(t, a)| match a {
            TableAction::Fail(why) => format!("{t}: {why}"),
            other => format!("{t}: {other:?}"),
        })
        .collect()
}

fn check_target(target: &str, p: &Pristine) -> Result<(), ResetError> {
    crate::fsrestore::guard_live_oracle(
        &crate::fsrestore::LiveOracleTarget::Db(target),
        "reset-db",
    )
    .map_err(ResetError::Refused)?;
    if target.is_empty()
        || !target
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        return Err(ResetError::BadTarget(format!(
            "nama DB target tidak valid `{target}`"
        )));
    }
    if target == p.db {
        return Err(ResetError::BadTarget(format!(
            "target reset sama dengan DB pristine `{target}`"
        )));
    }
    Ok(())
}

/// Pulihkan `target` ke isi dan skema DB pristine: [`plan_reset`] lalu [`execute_reset`]. Gagal `Plan` bila ada
/// tabel/objek yang tidak bisa dipulihkan (pemanggil jatuh ke pemulihan penuh), `Verify` bila checksum atau sidik
/// sesudahnya masih beda. DB oracle hidup (bukan `karat_…`) di luar jendela sendiri ditolak `TIDAK-DIJALANKAN` sebelum
/// query apa pun (M5-D18 h butir 1, [`crate::fsrestore::guard_live_oracle`]).
pub async fn reset_db(
    admin: &mut MySqlConnection,
    target: &str,
    p: &Pristine,
) -> Result<ResetStats, ResetError> {
    check_target(target, p)?;
    let now = DbFacts::load(admin, target).await?;
    let plan = plan_reset(&now, &p.facts());
    execute_reset(admin, target, p, &plan).await
}

/// `--verify-only`: rencana reset `target` tanpa menulis; `Ok` hanya bila semua aksi `Skip`.
pub async fn verify_reset(
    admin: &mut MySqlConnection,
    target: &str,
    p: &Pristine,
) -> Result<(), ResetError> {
    if target == p.db {
        return Err(ResetError::BadTarget(format!(
            "target verifikasi sama dengan DB pristine `{target}`"
        )));
    }
    let now = DbFacts::load(admin, target).await?;
    let diff = describe_plan(&plan_reset(&now, &p.facts()));
    if diff.is_empty() {
        Ok(())
    } else {
        Err(ResetError::Verify {
            target: target.to_owned(),
            pristine: p.db.clone(),
            tables: diff,
        })
    }
}

/// Jalankan `plan` terhadap `target`: rebuild (per tabel, di luar transaksi), DML (satu transaksi), sequence, lalu
/// verifikasi checksum dan sidik semua tabel sama dengan pristine.
pub async fn execute_reset(
    admin: &mut MySqlConnection,
    target: &str,
    p: &Pristine,
    plan: &[(String, TableAction)],
) -> Result<ResetStats, ResetError> {
    check_target(target, p)?;
    let fails: Vec<String> = plan
        .iter()
        .filter_map(|(t, a)| match a {
            TableAction::Fail(why) => Some(format!("{t}: {why}")),
            _ => None,
        })
        .collect();
    if !fails.is_empty() {
        return Err(ResetError::Plan {
            target: target.to_owned(),
            pristine: p.db.clone(),
            reasons: fails,
        });
    }
    if plan
        .iter()
        .any(|(_, a)| matches!(a, TableAction::Dml | TableAction::Rebuild))
    {
        kill_idle_trx(admin, target).await?;
    }
    let wait = reset_lock_wait();
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        "SET SESSION lock_wait_timeout = {wait}, innodb_lock_wait_timeout = {wait}"
    )))
    .execute(&mut *admin)
    .await
    .map_err(DbError::from)?;
    let mut stats = ResetStats::default();
    let (qt, qp) = (quote(target)?, quote(&p.db)?);
    for (t, _) in plan.iter().filter(|(_, a)| *a == TableAction::Rebuild) {
        let q = quote(t)?;
        let sql = format!(
            "SET SESSION FOREIGN_KEY_CHECKS = 0; DROP TABLE {qt}.{q}; CREATE TABLE {qt}.{q} LIKE {qp}.{q}; \
             INSERT INTO {qt}.{q} SELECT * FROM {qp}.{q}; SET SESSION FOREIGN_KEY_CHECKS = 1;"
        );
        if let Err(e) = sqlx::raw_sql(sqlx::AssertSqlSafe(sql))
            .execute(&mut *admin)
            .await
        {
            let _ = sqlx::raw_sql("SET SESSION FOREIGN_KEY_CHECKS = 1")
                .execute(&mut *admin)
                .await;
            return Err(DbError::from(e).into());
        }
        stats.rebuilt.push(t.clone());
    }
    let dml: Vec<&String> = plan
        .iter()
        .filter(|(_, a)| *a == TableAction::Dml)
        .map(|(t, _)| t)
        .collect();
    if !dml.is_empty() {
        let mut sql = String::from("SET SESSION FOREIGN_KEY_CHECKS = 0; START TRANSACTION;");
        for t in &dml {
            let q = quote(t)?;
            sql.push_str(&format!(
                " DELETE FROM {qt}.{q}; INSERT INTO {qt}.{q} SELECT * FROM {qp}.{q};"
            ));
        }
        sql.push_str(" COMMIT; SET SESSION FOREIGN_KEY_CHECKS = 1;");
        if let Err(e) = sqlx::raw_sql(sqlx::AssertSqlSafe(sql))
            .execute(&mut *admin)
            .await
        {
            let _ = sqlx::raw_sql("ROLLBACK; SET SESSION FOREIGN_KEY_CHECKS = 1;")
                .execute(&mut *admin)
                .await;
            return Err(DbError::from(e).into());
        }
        stats.tables = dml.iter().map(|t| (*t).clone()).collect();
    }
    for (s, _) in plan.iter().filter(|(_, a)| *a == TableAction::Sequence) {
        let next = p.seq_next.get(s).cloned().unwrap_or_default();
        if next.is_empty() || !next.bytes().all(|b| b.is_ascii_digit() || b == b'-') {
            return Err(DbError::NoTable(format!("sequence pristine `{s}` tanpa nilai")).into());
        }
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
            "ALTER SEQUENCE {qt}.{} RESTART WITH {next}",
            quote(s)?
        )))
        .execute(&mut *admin)
        .await
        .map_err(DbError::from)?;
        stats.sequences.push(s.clone());
    }
    let after = DbFacts::load(admin, target).await?;
    let still = describe_plan(&plan_reset(&after, &p.facts()));
    if !still.is_empty() {
        return Err(ResetError::Verify {
            target: target.to_owned(),
            pristine: p.db.clone(),
            tables: still,
        });
    }
    Ok(stats)
}

/// Putus koneksi ke DB `db` yang tidur (`Sleep`) dengan transaksi InnoDB terbuka, sama dengan `scripts/harness.sh:
/// kill_idle_trx`: koneksi bocor seperti itu (request yang gagal tanpa rollback, docs/m4/handoff-s01.md catatan 1)
/// menahan kunci baris dan MDL, sehingga `DELETE` dan rebuild DDL reset menunggu sampai batas waktu. Dipanggil
/// [`execute_reset`] sebelum DML/rebuild (plan bagian 3.2 S2: juga sebelum skenario `ddl: true`). Mengembalikan id yang
/// diputus; koneksi admin sendiri tidak pernah ikut.
pub async fn kill_idle_trx(admin: &mut MySqlConnection, db: &str) -> Result<Vec<u64>, DbError> {
    let ids: Vec<u64> = sqlx::query_scalar(
        "SELECT CAST(p.ID AS UNSIGNED) FROM information_schema.PROCESSLIST p \
         JOIN information_schema.INNODB_TRX t ON t.trx_mysql_thread_id = p.ID \
         WHERE p.DB = ? AND p.COMMAND = 'Sleep' AND p.ID <> CONNECTION_ID()",
    )
    .bind(db)
    .fetch_all(&mut *admin)
    .await?;
    for id in &ids {
        // Koneksi yang keburu selesai sendiri: KILL gagal "Unknown thread id", diabaikan.
        let _ = sqlx::raw_sql(sqlx::AssertSqlSafe(format!("KILL {id}")))
            .execute(&mut *admin)
            .await;
    }
    Ok(ids)
}

/// Manifest DB pristine (`fixtures/pristine-v<n>.sums`, ci.md 6.1 butir 2): satu baris per tabel
/// `<tabel>\t<checksum|NULL>\t<sidik skema>` dan per objek `O\t<objek>`, diawali `# pristine snapshot:<sha>`.
pub fn pristine_manifest(p: &Pristine, snapshot: &str) -> String {
    let mut out = format!("# pristine {snapshot}\n");
    let fps = p.schema.fingerprints();
    for (t, sum) in &p.sums.tables {
        let sum = sum.map_or_else(|| "NULL".to_owned(), |v| v.to_string());
        let fp = fps.get(t).map_or("-", String::as_str);
        out.push_str(&format!("{t}\t{sum}\t{fp}\n"));
    }
    for o in &p.schema.objects {
        out.push_str(&format!("O\t{o}\n"));
    }
    out
}

/// Beda DB pristine terhadap manifest (baris yang hanya ada di salah satu; header `#` diabaikan). Kosong = cocok.
pub fn manifest_drift(p: &Pristine, manifest: &str) -> Vec<String> {
    let want: BTreeSet<&str> = manifest
        .lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .collect();
    let now_text = pristine_manifest(p, "");
    let now: BTreeSet<&str> = now_text
        .lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .collect();
    let mut out: Vec<String> = want
        .difference(&now)
        .map(|l| format!("manifest: {l}"))
        .collect();
    out.extend(now.difference(&want).map(|l| format!("DB pristine: {l}")));
    out
}

// --- Redis Karat ------------------------------------------------------------------------------------------------------

/// Redis Karat satu-satunya yang boleh disentuh harness (M2-D1, `scripts/harness.sh: _check_karat_redis_url`).
pub const KARAT_REDIS_ADDR: &str = "127.0.0.1:6320";

/// `redis_cache` config Karat → alamat TCP, hanya bila Redis Karat ([`KARAT_REDIS_ADDR`]).
pub fn karat_redis_addr(url: &str) -> Result<String, String> {
    match url {
        "redis://127.0.0.1:6320" | "redis://127.0.0.1:6320/" | "redis://127.0.0.1:6320/0" => {
            Ok(KARAT_REDIS_ADDR.to_owned())
        }
        _ => Err(format!(
            "menolak Redis selain redis://{KARAT_REDIS_ADDR}: `{url}`"
        )),
    }
}

/// Lua: SCAN MATCH + UNLINK di sisi server (sama dengan `scripts/harness.sh: _KARAT_REDIS_FLUSH_LUA`).
const FLUSH_LUA: &str = r#"local n = 0
local cursor = "0"
repeat
  local r = redis.call("SCAN", cursor, "MATCH", ARGV[1], "COUNT", 1000)
  cursor = r[1]
  for _, k in ipairs(r[2]) do
    redis.call("UNLINK", k)
    n = n + 1
  end
until cursor == "0"
return n"#;

/// Kosongkan `<db>|*` di Redis Karat lalu `PUBLISH <db>|karat:invalidate {"kind":"all"}` supaya L1 proses Karat ikut
/// kosong (`karat-core/src/cache.rs: INVALIDATE_CHANNEL`, `CacheKind::All`). Mengembalikan jumlah kunci dihapus.
pub async fn flush_karat_redis(addr: &str, db: &str) -> Result<i64, String> {
    if db.is_empty() || !db.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        return Err(format!("nama DB tidak valid: `{db}`"));
    }
    let mut c = resp::Conn::connect(addr).await?;
    let n = c.int(&["EVAL", FLUSH_LUA, "0", &format!("{db}|*")]).await?;
    c.int(&[
        "PUBLISH",
        &format!("{db}|karat:invalidate"),
        r#"{"kind":"all"}"#,
    ])
    .await?;
    Ok(n)
}

/// Klien RESP2 minimal untuk dua perintah di atas (tanpa dependency Redis baru di harness; hanya fitur tokio `net`).
mod resp {
    use std::io::ErrorKind::WouldBlock;
    use std::time::Duration;
    use tokio::net::TcpStream;

    const TIMEOUT: Duration = Duration::from_secs(10);

    pub struct Conn {
        s: TcpStream,
        buf: Vec<u8>,
    }

    impl Conn {
        pub async fn connect(addr: &str) -> Result<Self, String> {
            let s = tokio::time::timeout(TIMEOUT, TcpStream::connect(addr))
                .await
                .map_err(|_| format!("redis {addr}: batas waktu koneksi"))?
                .map_err(|e| format!("redis {addr}: {e}"))?;
            Ok(Self { s, buf: Vec::new() })
        }

        /// Kirim perintah, harapkan balasan integer.
        pub async fn int(&mut self, args: &[&str]) -> Result<i64, String> {
            let mut out = format!("*{}\r\n", args.len()).into_bytes();
            for a in args {
                out.extend_from_slice(format!("${}\r\n", a.len()).as_bytes());
                out.extend_from_slice(a.as_bytes());
                out.extend_from_slice(b"\r\n");
            }
            tokio::time::timeout(TIMEOUT, self.write_all(&out))
                .await
                .map_err(|_| "redis: batas waktu kirim".to_owned())??;
            let line = tokio::time::timeout(TIMEOUT, self.line())
                .await
                .map_err(|_| "redis: batas waktu balasan".to_owned())??;
            match line.split_at_checked(1) {
                Some((":", n)) => n
                    .trim()
                    .parse()
                    .map_err(|_| format!("redis: balasan `{line}`")),
                Some(("-", e)) => Err(format!("redis: {e}")),
                _ => Err(format!("redis: balasan tak terduga `{line}`")),
            }
        }

        async fn write_all(&mut self, mut data: &[u8]) -> Result<(), String> {
            while !data.is_empty() {
                self.s.writable().await.map_err(|e| format!("redis: {e}"))?;
                match self.s.try_write(data) {
                    Ok(n) => data = &data[n..],
                    Err(e) if e.kind() == WouldBlock => {}
                    Err(e) => return Err(format!("redis: {e}")),
                }
            }
            Ok(())
        }

        async fn line(&mut self) -> Result<String, String> {
            loop {
                if let Some(i) = self.buf.windows(2).position(|w| w == b"\r\n") {
                    let l = String::from_utf8_lossy(&self.buf[..i]).into_owned();
                    self.buf.drain(..i + 2);
                    return Ok(l);
                }
                self.s.readable().await.map_err(|e| format!("redis: {e}"))?;
                let mut tmp = [0u8; 512];
                match self.s.try_read(&mut tmp) {
                    Ok(0) => return Err("redis: koneksi ditutup".to_owned()),
                    Ok(n) => self.buf.extend_from_slice(&tmp[..n]),
                    Err(e) if e.kind() == WouldBlock => {}
                    Err(e) => return Err(format!("redis: {e}")),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn facts(tables: &[(&str, i64, &str)]) -> DbFacts {
        use crate::schema::{ColumnSchema, TableSchema};
        let mut f = DbFacts::default();
        for (t, sum, ty) in tables {
            f.sums.tables.insert((*t).to_owned(), Some(*sum));
            let table_type = if *ty == "seq" {
                "SEQUENCE"
            } else {
                "BASE TABLE"
            };
            if *ty == "seq" {
                f.sums.sequences.insert((*t).to_owned());
            }
            f.schema.tables.insert(
                (*t).to_owned(),
                TableSchema {
                    table_type: table_type.into(),
                    engine: "InnoDB".into(),
                    columns: vec![ColumnSchema {
                        position: 1,
                        name: "name".into(),
                        column_type: if *ty == "wide" {
                            "varchar(255)"
                        } else {
                            "varchar(140)"
                        }
                        .into(),
                        nullable: false,
                        default: None,
                        charset: None,
                        collation: None,
                        key: "PRI".into(),
                        extra: String::new(),
                        comment: String::new(),
                    }],
                    ..TableSchema::default()
                },
            );
        }
        f
    }

    #[test]
    fn mode_myisam_dari_env() {
        assert_eq!(MyisamMode::parse(None).unwrap(), MyisamMode::Gate);
        assert_eq!(MyisamMode::parse(Some("")).unwrap(), MyisamMode::Gate);
        assert_eq!(MyisamMode::default(), MyisamMode::Gate);
        assert_eq!(
            MyisamMode::parse(Some("report")).unwrap(),
            MyisamMode::Report
        );
        assert_eq!(MyisamMode::parse(Some(" gate ")).unwrap(), MyisamMode::Gate);
        assert!(MyisamMode::parse(Some("off")).is_err());
        assert_eq!(MyisamMode::Gate.key(), "gate");
        assert_eq!(MyisamMode::Report.key(), "report");
        for m in [MyisamMode::Gate, MyisamMode::Report] {
            assert_eq!(MyisamMode::parse(Some(m.key())).unwrap(), m);
        }
    }

    /// `plan_reset` (ci.md 7.2 O1): enam kasus (sama, isi beda, skema beda, tabel ekstra, tabel hilang, sequence)
    /// ditambah objek non-tabel, FK, dan sidik sequence.
    #[test]
    fn plan_reset_kasus() {
        let p = facts(&[
            ("tabA", 1, ""),
            ("tabB", 2, ""),
            ("tabC", 3, ""),
            ("tabD", 4, ""),
            ("kt_seq", 5, "seq"),
        ]);
        assert!(
            plan_reset(&p, &p)
                .iter()
                .all(|(_, a)| *a == TableAction::Skip)
        );
        let mut n = facts(&[
            ("tabA", 1, ""),
            ("tabB", 9, ""),
            ("tabC", 3, "wide"),
            ("tabE", 6, ""),
            ("kt_seq", 7, "seq"),
        ]);
        let plan: BTreeMap<String, TableAction> = plan_reset(&n, &p).into_iter().collect();
        assert_eq!(plan["tabA"], TableAction::Skip);
        assert_eq!(plan["tabB"], TableAction::Dml);
        assert_eq!(plan["tabC"], TableAction::Rebuild);
        assert!(matches!(&plan["tabD"], TableAction::Fail(w) if w.contains("hilang")));
        assert!(matches!(&plan["tabE"], TableAction::Fail(w) if w.contains("di luar pristine")));
        assert_eq!(plan["kt_seq"], TableAction::Sequence);
        // Skema beda dengan isi sama tetap Rebuild (index saja: checksum sama, H-C2).
        let mut idx = p.clone();
        idx.schema
            .tables
            .get_mut("tabA")
            .unwrap()
            .indexes
            .insert("i".into(), Vec::new());
        let of = |plan: Vec<(String, TableAction)>, t: &str| {
            plan.into_iter()
                .find(|(n, _)| n == t)
                .map(|(_, a)| a)
                .unwrap()
        };
        assert_eq!(of(plan_reset(&idx, &p), "tabA"), TableAction::Rebuild);
        // FK: rebuild tidak menyalinnya.
        let mut fk = idx.clone();
        fk.schema
            .tables
            .get_mut("tabA")
            .unwrap()
            .foreign_keys
            .insert("f a -> tabB.name".into());
        assert!(
            matches!(&of(plan_reset(&fk, &p), "tabA"), TableAction::Fail(w) if w.contains("foreign key"))
        );
        // Objek non-tabel dan sidik sequence berubah.
        n.schema.objects.insert("VIEW:v".into());
        n.schema.tables.get_mut("kt_seq").unwrap().engine = "Aria".into();
        let plan = plan_reset(&n, &p);
        assert_eq!(plan[0].0, "VIEW:v");
        assert!(matches!(&plan[0].1, TableAction::Fail(w) if w.contains("objek non-tabel")));
        let seq = plan.iter().find(|(t, _)| t == "kt_seq").unwrap();
        assert!(matches!(&seq.1, TableAction::Fail(w) if w.contains("sequence")));
        // Checksum tidak diberikan server: tidak dianggap sama.
        let mut nul = p.clone();
        nul.sums.tables.insert("tabA".into(), None);
        let mut pn = p.clone();
        pn.sums.tables.insert("tabA".into(), None);
        assert_eq!(of(plan_reset(&nul, &pn), "tabA"), TableAction::Dml);
        assert_eq!(describe_plan(&plan_reset(&nul, &pn)), ["tabA: Dml"]);
    }
    use crate::db::OrderKey;

    fn row(pairs: &[(&str, Option<&str>)]) -> DumpRow {
        let mut values = Map::new();
        let mut key = OrderKey::default();
        for (k, v) in pairs {
            values.insert((*k).to_owned(), v.map_or(Value::Null, |s| json!(s)));
            if *k == "creation" {
                key.creation = v.map(str::to_owned);
            }
        }
        DumpRow { key, values }
    }

    #[test]
    fn delta_is_multiset_difference() {
        let a = row(&[("name", Some("a")), ("qty", Some("1"))]);
        let b = row(&[("name", Some("b")), ("qty", Some("1"))]);
        let b2 = row(&[("name", Some("b")), ("qty", Some("2"))]);
        let c = row(&[("name", Some("c")), ("qty", Some("1"))]);
        // Baris kembar: satu hilang dari dua.
        let d = TableDelta::between(
            vec![a.clone(), b.clone(), a.clone()],
            vec![a.clone(), b2.clone(), c.clone()],
        );
        assert_eq!(d.removed, vec![a, b]);
        assert_eq!(d.added, vec![b2, c]);
        assert!(TableDelta::between(vec![], vec![]).is_empty());
    }

    #[test]
    fn checksums_changed_includes_missing_tables() {
        let mut x = Checksums::default();
        x.tables.insert("a".into(), Some(1));
        x.tables.insert("b".into(), Some(2));
        x.tables.insert("c".into(), None);
        let mut y = x.clone();
        y.tables.insert("b".into(), Some(3));
        y.tables.remove("c");
        y.tables.insert("d".into(), Some(4));
        assert_eq!(
            x.changed(&y).into_iter().collect::<Vec<_>>(),
            vec!["b".to_owned(), "c".into(), "d".into()]
        );
        assert!(x.changed(&x).is_empty());
    }

    const DEVS: &str = "| ID | Deviasi | Alasan | Sejak |\n| --- | --- | --- | --- |\n| DEV-2 | Nama hash acak | x | M0 |\n| DEV-7 | (dicabut) x | y | M1 |\n";

    #[test]
    fn config_problems() {
        let cfg: Config = serde_yaml_ng::from_str(
            r#"
tables:
  __Auth: { decrypt: [password], deviation: DEV-2 }
  tabSessions: { mask_columns: [sid], mask_patterns: { sessiondata: ['"csrf_token":"[0-9a-f]+"'] }, reason: "acak per sisi" }
  tabA: { exclude: true }
  tabB: { exclude_columns: [x], deviation: DEV-9 }
  tabC: { exclude_columns: [x], deviation: DEV-7 }
  tabD: { reason: "tanpa aturan" }
  tabE: { mask_patterns: { x: ['a*', '('], y: [] }, reason: r }
  "tab`F": { exclude: true, reason: r }
"#,
        )
        .unwrap();
        let p = cfg.problems(Some(DEVS));
        let has = |s: &str| p.iter().any(|e| e.contains(s));
        assert!(has("tabA: wajib reason"), "{p:?}");
        assert!(has("tabB: deviation `DEV-9` tidak ada"));
        assert!(has("tabC: deviation `DEV-7` sudah dicabut"));
        assert!(has("tabD: tanpa aturan"));
        assert!(has("mask_patterns.x `a*` cocok dengan string kosong"));
        assert!(has("mask_patterns.x `(`"));
        assert!(has("mask_patterns.y kosong"));
        assert!(has("tab`F: nama tabel tidak valid"));
        assert!(
            !p.iter()
                .any(|e| e.contains("__Auth") || e.contains("tabSessions")),
            "{p:?}"
        );
        assert!(serde_yaml_ng::from_str::<Config>("tables: { tabX: { exclud: true } }").is_err());
    }

    #[test]
    fn rule_decrypts_excludes_and_masks() {
        const FKEY: &str = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8=";
        const TOKEN: &str = "gAAAAABlU_EAAAAAAAAAAAAAAAAAAAAAAE-VLv1LmmtoHIRfNyl-r0pd4BTUDge3N2cswX8ewqgIY9b0Ah0KnXkZwNY3R7WskQ==";
        let r: TableRule = serde_yaml_ng::from_str(
            r#"{ decrypt: [password], exclude_columns: [x], mask_columns: [sid, nul], mask_patterns: { data: ['"csrf_token":"[0-9a-f]+"'] }, reason: r }"#,
        )
        .unwrap();
        let mut rows = vec![row(&[
            ("password", Some(TOKEN)),
            ("x", Some("1")),
            ("sid", Some("abc")),
            ("nul", None),
            ("data", Some(r#"{"csrf_token":"12ab","user":"A"}"#)),
        ])];
        let mut notes = Vec::new();
        apply_rule(&mut rows, &r, Some(FKEY), |m| notes.push(m));
        assert!(notes.is_empty(), "{notes:?}");
        assert_eq!(
            Value::Object(rows[0].values.clone()),
            json!({"password": "research-secret", "sid": MASK, "nul": null,
                   "data": r#"{<MASK>,"user":"A"}"#})
        );
        // Kunci salah: dilaporkan, tidak panik; tanpa kunci juga dilaporkan.
        let mut rows = vec![row(&[("password", Some(TOKEN))])];
        apply_rule(
            &mut rows,
            &r,
            Some("AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA="),
            |m| notes.push(m),
        );
        apply_rule(&mut rows, &r, None, |m| notes.push(m));
        assert_eq!(notes.len(), 2, "{notes:?}");
    }

    #[test]
    fn decrypt_invalid_hanya_token_literal_terdaftar() {
        // G1 M5: fixture v5 `kt5-badtoken` (`seed.py:BADTOKEN`, kunci lain) ada di `__Auth` kedua sisi. Hanya token yang
        // persis terdaftar yang dibiarkan literal; token lain yang gagal (mis. Karat mengenkripsi baris baru dengan kunci
        // salah) tetap dilaporkan, juga bila ada token lain di kolom yang sama yang berhasil didekripsi.
        const FKEY: &str = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8=";
        const TOKEN: &str = "gAAAAABlU_EAAAAAAAAAAAAAAAAAAAAAAE-VLv1LmmtoHIRfNyl-r0pd4BTUDge3N2cswX8ewqgIY9b0Ah0KnXkZwNY3R7WskQ==";
        const BAD: &str = "gAAAAABpLiwAAAAAAAAAAAAAAAAAAAAAABvOxqql6glKC3nYSR_dSWFpp3hY5QDzeYspJ4YmfBqnB9C2_fxGaDsvJeCNenZrFjOXW_LPvUmrX2gOgJJJ5oc=";
        // Satu karakter tengah TOKEN diubah (HMAC gagal). Karakter terakhir sebelum `==` tidak bisa dipakai: bit
        // rendahnya dibuang dekoder base64, jadi token tetap valid.
        let other = "gAAAAABlU_EAAAAAAAAAAAAAAAAAAAAAAE-VLv2LmmtoHIRfNyl-r0pd4BTUDge3N2cswX8ewqgIY9b0Ah0KnXkZwNY3R7WskQ==";
        let row = |v: &str| row(&[("password", Some(v))]);
        let r: TableRule = serde_yaml_ng::from_str(&format!(
            "{{ decrypt: [password], decrypt_invalid: ['{BAD}'], reason: r }}"
        ))
        .unwrap();
        let mut notes = Vec::new();
        let mut rows = vec![row(TOKEN), row(BAD)];
        apply_rule(&mut rows, &r, Some(FKEY), |m| notes.push(m));
        assert!(notes.is_empty(), "{notes:?}");
        assert_eq!(rows[0].values["password"], json!("research-secret"));
        assert_eq!(rows[1].values["password"], json!(BAD));
        // Token lain dari kunci salah di antara token yang berhasil: tetap dilaporkan.
        let mut rows = vec![row(TOKEN), row(BAD), row(other)];
        apply_rule(&mut rows, &r, Some(FKEY), |m| notes.push(m));
        assert_eq!(notes, ["decrypt `password` baris 2: InvalidToken"]);
        assert_eq!(rows[2].values["password"], json!(other));
        // Token terdaftar yang bisa didekripsi: aturan basi, dilaporkan, nilai tetap literal.
        let r: TableRule = serde_yaml_ng::from_str(&format!(
            "{{ decrypt: [password], decrypt_invalid: ['{TOKEN}'], reason: r }}"
        ))
        .unwrap();
        let mut notes = Vec::new();
        let mut rows = vec![row(TOKEN)];
        apply_rule(&mut rows, &r, Some(FKEY), |m| notes.push(m));
        assert_eq!(notes.len(), 1, "{notes:?}");
        assert!(notes[0].contains("aturan basi"), "{notes:?}");
        assert_eq!(rows[0].values["password"], json!(TOKEN));
        // Validasi skema.
        let cfg: Config = serde_yaml_ng::from_str(
            "tables:\n  a: { decrypt_invalid: [gAAAAAx], reason: r }\n  b: { decrypt: [p], decrypt_invalid: [xyz], reason: r }\n",
        )
        .unwrap();
        let errs = cfg.problems(None);
        assert!(
            errs.iter()
                .any(|e| e.contains("a: decrypt_invalid tanpa decrypt")),
            "{errs:?}"
        );
        assert!(
            errs.iter()
                .any(|e| e.contains("b: decrypt_invalid `xyz` bukan token Fernet")),
            "{errs:?}"
        );
    }

    #[test]
    fn aturan_repo_auth_decrypt_invalid_sama_dengan_seed_badtoken() {
        // `scenarios/write/dbdiff.yaml` `__Auth.decrypt_invalid` = `seed.py:BADTOKEN` persis, dan token itu memang gagal
        // didekripsi dengan `encryption_key` fixture (CLAUDE.md) sehingga aturan tidak basi.
        let cfg: Config =
            serde_yaml_ng::from_str(include_str!("../../../scenarios/write/dbdiff.yaml")).unwrap();
        let seed = include_str!("../../../oracle/apps/karat_fixtures/karat_fixtures/seed.py");
        let r = &cfg.tables["__Auth"];
        assert_eq!(r.decrypt_invalid.len(), 1);
        let t = &r.decrypt_invalid[0];
        assert!(
            seed.contains(&format!("\"{t}\"")),
            "BADTOKEN seed.py berubah"
        );
        assert_eq!(
            karat_auth::crypto::fernet_decrypt(t, "a2FyYXQtZml4dHVyZS12Mi1lbmNyeXB0aW9uLWtleSE="),
            Err(karat_auth::crypto::DecryptError::InvalidToken)
        );
    }

    #[test]
    fn aturan_repo_deleted_document_file_optimasi_dev35_sempit() {
        // G5 (S18b, run `20261212T232153Z`): `scenarios/write/dbdiff.yaml` `tabDeleted Document` hanya menyamarkan
        // rentang `content_hash`..`file_size` File `e2e-*-opt.jpg` (`write/file/optimize_file`, DEV-35); Deleted
        // Document File lain tetap dibandingkan utuh.
        let cfg: Config =
            serde_yaml_ng::from_str(include_str!("../../../scenarios/write/dbdiff.yaml")).unwrap();
        let dev = include_str!("../../../docs/deviations.md");
        assert!(
            cfg.problems(Some(dev)).is_empty(),
            "{:?}",
            cfg.problems(Some(dev))
        );
        let r = &cfg.tables["tabDeleted Document"];
        let data = |file: &str, hash: &str, size: u32| {
            format!(
                "{{\n \"attached_to_name\": null,\n \"content_hash\": \"{hash}\",\n \"creation\": \"2026-12-13 07:05:43.145762\",\n \
                 \"docstatus\": 0,\n \"doctype\": \"File\",\n \"file_name\": \"{file}\",\n \"file_size\": {size},\n \
                 \"file_type\": \"JPG\"\n}}"
            )
        };
        let o = data("e2e-abc-opt.jpg", "f652e143b2b7c869379e9cf3d94c7b8d", 6463);
        let k = data("e2e-xyz-opt.jpg", "4e253450e3820bda77c953c6db7d5f80", 11158);
        let other = data("e2e-abc-a.jpg", "f652e143b2b7c869379e9cf3d94c7b8d", 6463);
        let mut rows = vec![
            row(&[("data", Some(o.as_str()))]),
            row(&[("data", Some(k.as_str()))]),
            row(&[("data", Some(other.as_str()))]),
        ];
        apply_rule(&mut rows, r, None, |m| panic!("{m}"));
        assert_eq!(rows[0].values, rows[1].values);
        let masked = rows[0].values["data"].as_str().unwrap();
        assert!(
            masked.contains(MASK) && masked.contains("\"file_type\": \"JPG\""),
            "{masked}"
        );
        assert_eq!(rows[2].values["data"], Value::String(other));
    }

    fn labels() -> Labels<'static> {
        Labels {
            a: "oracle",
            b: "karat",
        }
    }

    fn cmp(
        da: &Delta,
        db_: &Delta,
        cfg: &Config,
        mut na: SideNorm,
        mut nb: SideNorm,
    ) -> Vec<String> {
        compare(
            [da, db_],
            cfg,
            [&mut na, &mut nb],
            None,
            labels(),
            crate::runner::DEFAULT_TS_TOLERANCE as f64,
        )
    }

    #[test]
    fn compare_normalizes_hash_names_and_reports_table_sets() {
        let mut da = Delta::default();
        let mut db_ = Delta::default();
        da.tables.insert(
            "tabKT Simple".into(),
            TableDelta {
                removed: vec![],
                added: vec![row(&[
                    ("name", Some("a1b2c3d4e5")),
                    ("creation", Some("2026-12-08 10:00:00.000001")),
                    ("qty", Some("1")),
                ])],
            },
        );
        db_.tables.insert(
            "tabKT Simple".into(),
            TableDelta {
                removed: vec![],
                added: vec![row(&[
                    ("name", Some("9f8e7d6c5b")),
                    ("creation", Some("2026-12-08 10:00:03.123456")),
                    ("qty", Some("1")),
                ])],
            },
        );
        let cfg = Config::default();
        let ok = cmp(&da, &db_, &cfg, SideNorm::default(), SideNorm::default());
        assert!(ok.is_empty(), "{ok:?}");

        // Isi berbeda dan tabel yang hanya berubah di satu sisi.
        db_.tables.get_mut("tabKT Simple").unwrap().added[0]
            .values
            .insert("qty".into(), json!("2"));
        da.tables.insert(
            "tabVersion".into(),
            TableDelta {
                removed: vec![],
                added: vec![row(&[("name", Some("q1w2e3r4t5"))])],
            },
        );
        let lines = cmp(&da, &db_, &cfg, SideNorm::default(), SideNorm::default());
        assert!(
            lines
                .iter()
                .any(|l| l == "dbdiff: tabel berubah hanya di oracle: tabVersion"),
            "{lines:?}"
        );
        assert!(
            lines
                .iter()
                .any(|l| l.contains("qty") && l.contains("\"1\"") && l.contains("\"2\"")),
            "{lines:?}"
        );

        // Tabel `exclude` tidak dilaporkan.
        let cfg: Config =
            serde_yaml_ng::from_str("tables: { tabVersion: { exclude: true, reason: r } }")
                .unwrap();
        db_.tables.get_mut("tabKT Simple").unwrap().added[0]
            .values
            .insert("qty".into(), json!("1"));
        let lines = cmp(&da, &db_, &cfg, SideNorm::default(), SideNorm::default());
        assert!(lines.is_empty(), "{lines:?}");
    }

    /// Review G2 E-1: nama 10 angka vs 10 hex di kolom `name` hanya dipasangkan untuk baris `tabFile` (kolom
    /// `file_url`/`file_name`); baris tabel lain tetap dilaporkan berbeda.
    #[test]
    fn nama_file_angka_hanya_untuk_baris_tabfile() {
        let delta = |table: &str, cols: &[(&str, Option<&str>)]| {
            let mut d = Delta::default();
            d.tables.insert(
                table.into(),
                TableDelta {
                    removed: vec![],
                    added: vec![row(cols)],
                },
            );
            d
        };
        let cfg = Config::default();
        let lines = cmp(
            &delta(
                "tabKontak",
                &[("name", Some("0812345678")), ("telepon", Some("x"))],
            ),
            &delta(
                "tabKontak",
                &[("name", Some("0a1b2c3d4e")), ("telepon", Some("x"))],
            ),
            &cfg,
            SideNorm::default(),
            SideNorm::default(),
        );
        assert!(lines.iter().any(|l| l.contains("0812345678")), "{lines:?}");
        let file = |n: &'static str| {
            delta(
                "tabFile",
                &[
                    ("name", Some(n)),
                    ("file_name", Some("e2e-x.txt")),
                    ("file_url", Some("/files/e2e-x.txt")),
                ],
            )
        };
        let lines = cmp(
            &file("9248432372"),
            &file("06150af581"),
            &cfg,
            SideNorm::default(),
            SideNorm::default(),
        );
        assert!(lines.is_empty(), "{lines:?}");
    }

    /// L7-05: datetime berbeda di posisi sejajar sama-sama menjadi `<TSn>`; pergeserannya tetap dilaporkan dari nilai
    /// mentah (seperti `expect_same`/`db_check`), dan selisih dalam batas tidak dilaporkan.
    #[test]
    fn compare_reports_timestamp_drift() {
        let mk = |posting: &str, creation: &str| {
            let mut d = Delta::default();
            d.tables.insert(
                "tabKT Validate".into(),
                TableDelta {
                    removed: vec![],
                    added: vec![row(&[
                        ("name", Some("a1b2c3d4e5")),
                        ("creation", Some(creation)),
                        ("posting_dt", Some(posting)),
                    ])],
                },
            );
            d
        };
        let cfg = Config::default();
        let da = mk("2026-12-01 10:00:00", "2026-12-08 10:00:00.000001");
        // Sisi B menggeser posting_dt 7 jam (mis. konversi zona waktu); creation hanya selisih 2 detik.
        let db_ = mk("2026-12-01 17:00:00", "2026-12-08 10:00:02.000001");
        let lines = cmp(&da, &db_, &cfg, SideNorm::default(), SideNorm::default());
        assert!(
            lines
                .iter()
                .any(|l| l.contains("posting_dt") && l.contains("timestamp bergeser 25200 detik")),
            "{lines:?}"
        );
        assert!(!lines.iter().any(|l| l.contains("creation")), "{lines:?}");
        // Dalam batas (4 detik): lulus.
        let db_ = mk("2026-12-01 10:00:04", "2026-12-08 10:00:02.000001");
        let lines = cmp(&da, &db_, &cfg, SideNorm::default(), SideNorm::default());
        assert!(lines.is_empty(), "{lines:?}");
        // Selisih isi lain dilaporkan apa adanya (tanpa baris pergeseran tambahan).
        let mut db_ = mk("2026-12-01 17:00:00", "2026-12-08 10:00:02.000001");
        db_.tables.get_mut("tabKT Validate").unwrap().added[0]
            .values
            .insert("name".into(), json!("tidak-hash"));
        let lines = cmp(&da, &db_, &cfg, SideNorm::default(), SideNorm::default());
        assert!(!lines.is_empty());
        assert!(!lines.iter().any(|l| l.contains("bergeser")), "{lines:?}");
    }

    /// L7-05 di dbdiff penuh: `tabUser.last_login` yang bergeser 7 jam terlihat walau token `<TSn>` sama.
    #[test]
    fn full_table_reports_timestamp_drift() {
        let user = |login: &str| {
            row(&[
                ("name", Some("user_limited@example.com")),
                ("creation", Some("2026-12-01 09:00:00")),
                ("last_login", Some(login)),
            ])
        };
        let cfg = Config::default();
        let run = |a: &str, b: &str| {
            let mut norms = [SideNorm::default(), SideNorm::default()];
            let mut notes = Vec::new();
            let d = full_table(
                "tabUser",
                [&[user(a)], &[user(b)]],
                &cfg,
                &mut norms,
                None,
                labels(),
                &mut notes,
                crate::runner::DEFAULT_TS_TOLERANCE as f64,
            )
            .unwrap();
            assert!(notes.is_empty(), "{notes:?}");
            d
        };
        let d = run("2026-12-07 11:39:21", "2026-12-07 04:39:21");
        assert!(
            d.iter()
                .any(|l| l.starts_with("dbdiff[tabUser][0].last_login: timestamp bergeser")),
            "{d:?}"
        );
        assert!(run("2026-12-07 11:39:21", "2026-12-07 11:39:23").is_empty());
    }

    // --- K-G1-4: bukti nama hash lintas tabel dbdiff penuh (gaya K29) -------------------------------------------

    /// Baris Comment `Deleted` (`delete_doc.py: insert_feed`): nama dokumen terhapus hanya di dalam `subject`.
    fn deleted_comment(name: &str, subject: &str) -> DumpRow {
        row(&[
            ("name", Some(name)),
            ("creation", Some("2026-12-11 13:20:00.000001")),
            ("comment_type", Some("Deleted")),
            ("reference_doctype", Some("KT Owned")),
            ("subject", Some(subject)),
        ])
    }

    /// Baris `tabDeleted Document` (`delete_doc.py: add_to_deleted_document`): `deleted_name` = nama utuh.
    fn deleted_document(name: &str, deleted: &str) -> DumpRow {
        let data = format!(r#"{{"doctype": "KT Owned", "name": "{deleted}"}}"#);
        row(&[
            ("name", Some(name)),
            ("creation", Some("2026-12-11 13:20:00.000002")),
            ("deleted_name", Some(deleted)),
            ("deleted_doctype", Some("KT Owned")),
            ("data", Some(&data)),
        ])
    }

    /// Baris `tabDocField` skema (sama di kedua sisi kecuali `extra`).
    fn docfields(extra: &str) -> Vec<DumpRow> {
        let f = |name: &str, fieldname: &str| {
            row(&[
                ("name", Some(name)),
                ("creation", Some("2026-01-01 00:00:00")),
                ("parent", Some("KT Validate")),
                ("fieldname", Some(fieldname)),
            ])
        };
        vec![
            f("0ab1cd2ef3", "references"),
            f("0ab1cd2ef4", "parameters"),
            f("0ab1cd2ef5", "navigation"),
            f(extra, "kt_extra"),
        ]
    }

    /// dbdiff penuh tanpa DB (bukti lintas tabel + [`full_table`] per tabel, urutan `tables` dipertahankan).
    fn full_run(tables: Vec<(&str, Vec<DumpRow>, Vec<DumpRow>)>) -> FullReport {
        let tables: Vec<(String, [Vec<DumpRow>; 2])> = tables
            .into_iter()
            .map(|(t, a, b)| (t.to_owned(), [a, b]))
            .collect();
        let mut rep = FullReport::default();
        full_tables(
            &tables,
            &Config::default(),
            [SideNorm::default(), SideNorm::default()],
            None,
            labels(),
            crate::runner::DEFAULT_TS_TOLERANCE as f64,
            &mut rep,
        )
        .unwrap();
        rep
    }

    /// (b) Kegagalan CI G1 `20261211T131807Z`: dua nama tanpa angka yang hanya muncul di `tabComment.subject` dikenali
    /// lewat `tabDeleted Document.deleted_name`, juga bila `tabComment` diproses lebih dulu. Tanpa bukti lintas tabel
    /// (`full_table` saja) beda palsunya muncul.
    #[test]
    fn full_dbdiff_cross_table_evidence_pairs_deleted_names() {
        let comments = |n: &str, d: &str| vec![deleted_comment(n, &format!("KT Owned {d}"))];
        let deleted = |n: &str, d: &str| vec![deleted_document(n, d)];
        let comment_first = vec![
            (
                "tabComment",
                comments("0c1d2e3f4g", "mrihimbndg"),
                comments("0c1d2e3f5h", "mrihfidtaj"),
            ),
            (
                "tabDeleted Document",
                deleted("1a2b3c4d5e", "mrihimbndg"),
                deleted("1a2b3c4d6f", "mrihfidtaj"),
            ),
        ];
        let mut deleted_first = comment_first.clone();
        deleted_first.reverse();
        for tables in [comment_first.clone(), deleted_first] {
            let rep = full_run(tables);
            assert!(rep.ok(), "{:?}", rep.lines);
        }
        let mut norms = [SideNorm::default(), SideNorm::default()];
        let mut notes = Vec::new();
        let (_, a, b) = &comment_first[0];
        let lone = full_table(
            "tabComment",
            [a, b],
            &Config::default(),
            &mut norms,
            None,
            labels(),
            &mut notes,
            crate::runner::DEFAULT_TS_TOLERANCE as f64,
        )
        .unwrap();
        assert!(
            lone.iter().any(|l| l.contains("mrihimbndg")),
            "tanpa bukti lintas tabel: {lone:?}"
        );
    }

    /// (a) Kata skema 10 huruf `a-v` (fieldname `references`/`parameters` di `tabDocField` kedua sisi) bukan bukti:
    /// "Missing references" vs "Missing parameters" tetap beda, juga bila kata itu menjadi nama baris baru di satu sisi
    /// (literal di sisi lain).
    #[test]
    fn full_dbdiff_schema_words_are_not_evidence() {
        let missing = |n: &str, w: &str| vec![deleted_comment(n, &format!("Missing {w}"))];
        let rep = full_run(vec![
            (
                "tabComment",
                missing("0c1d2e3f4g", "references"),
                missing("0c1d2e3f5h", "parameters"),
            ),
            (
                "tabDocField",
                docfields("0ab1cd2ef6"),
                docfields("0ab1cd2ef7"),
            ),
        ]);
        assert!(
            rep.differing.iter().any(|t| t == "tabComment"),
            "{:?}",
            rep.lines
        );
        assert!(
            rep.lines
                .iter()
                .any(|l| l.contains("Missing references") && l.contains("Missing parameters")),
            "{:?}",
            rep.lines
        );
        // Kata itu menjadi nama utuh baris baru di satu sisi: tetap literal di sisi lain, jadi bukan bukti.
        let renamed = |n: &str| {
            vec![row(&[
                ("name", Some(n)),
                ("creation", Some("2026-12-11 13:20:00.000003")),
                ("parent", Some(n)),
            ])]
        };
        let rep = full_run(vec![
            (
                "tabComment",
                missing("0c1d2e3f4g", "references"),
                missing("0c1d2e3f5h", "parameters"),
            ),
            (
                "tabDocField",
                docfields("0ab1cd2ef6"),
                docfields("0ab1cd2ef7"),
            ),
            (
                "tabKT V4 Misc",
                renamed("references"),
                renamed("parameters"),
            ),
        ]);
        assert!(
            rep.lines
                .iter()
                .any(|l| l.contains("Missing references") && l.contains("Missing parameters")),
            "{:?}",
            rep.lines
        );
        let pairs: Vec<[&[DumpRow]; 2]> = Vec::new();
        assert_eq!(
            full_hash_evidence(&pairs),
            [BTreeSet::new(), BTreeSet::new()]
        );
    }

    /// (c) Nama baru hanya di satu sisi, sisi lain punya kata kamus 10 huruf di posisi yang sama (nilai utuh di tabel
    /// lain, tetapi bukan kolom nama baris baru): bedanya tetap terlihat.
    #[test]
    fn full_dbdiff_one_sided_evidence_keeps_dictionary_word() {
        let rep = full_run(vec![
            (
                "tabComment",
                vec![deleted_comment("0c1d2e3f4g", "KT Owned mrihimbndg")],
                vec![deleted_comment("0c1d2e3f5h", "KT Owned navigation")],
            ),
            (
                "tabDeleted Document",
                vec![deleted_document("1a2b3c4d5e", "mrihimbndg")],
                vec![deleted_document("1a2b3c4d6f", "k4m5n6p7q8")],
            ),
            (
                "tabDocField",
                docfields("0ab1cd2ef6"),
                docfields("0ab1cd2ef7"),
            ),
        ]);
        assert!(
            rep.lines
                .iter()
                .any(|l| l.starts_with("dbdiff[tabComment]") && l.contains("navigation")),
            "{:?}",
            rep.lines
        );
    }

    /// (d) Angka 10 digit di kolom nama baris baru bukan bukti: tetap literal, bedanya terlihat.
    #[test]
    fn full_dbdiff_ten_digit_numbers_stay_literal() {
        let tables = vec![
            (
                "tabComment",
                vec![deleted_comment("0c1d2e3f4g", "KT Owned 1765400000")],
                vec![deleted_comment("0c1d2e3f5h", "KT Owned 1765400001")],
            ),
            (
                "tabDeleted Document",
                vec![deleted_document("1a2b3c4d5e", "1765400000")],
                vec![deleted_document("1a2b3c4d6f", "1765400001")],
            ),
        ];
        let rep = full_run(tables.clone());
        assert!(
            rep.lines
                .iter()
                .any(|l| l.starts_with("dbdiff[tabComment]") && l.contains("1765400000")),
            "{:?}",
            rep.lines
        );
        let pairs: Vec<[&[DumpRow]; 2]> = tables
            .iter()
            .map(|(_, a, b)| [a.as_slice(), b.as_slice()])
            .collect();
        let [ea, eb] = full_hash_evidence(&pairs);
        assert!(
            ea.iter()
                .chain(&eb)
                .all(|t| t.bytes().any(|c| c.is_ascii_lowercase())),
            "{ea:?} {eb:?}"
        );
        assert!(!ea.contains("1765400000") && !eb.contains("1765400001"));
    }

    /// Nama `make_autoname("hash")` untuk baris ber-`creation` `c` (jam dinding zona situs, `offset_ds` dari UTC):
    /// awalan waktu dari epoch seperti `_get_timestamp_prefix`, lalu `rest` (7 karakter).
    fn hash_name_at(c: &str, offset_ds: i64, rest: &str) -> String {
        const B32: &[u8] = b"0123456789abcdefghijklmnopqrstuv";
        let v = (creation_ds(c).unwrap() - offset_ds).rem_euclid(32_768);
        let mut n: String = [v >> 10, (v >> 5) & 31, v & 31]
            .iter()
            .map(|&i| char::from(B32[usize::try_from(i).unwrap()]))
            .collect();
        n.push_str(rest);
        n
    }

    /// Gladi resik G4 (`20261212T173313Z`): nama hash oracle seluruhnya angka (`tabActivity Log` `3902533522`) di dbdiff
    /// penuh dipasangkan bila awalan waktunya cocok dengan `creation` barisnya seperti nama berhuruf di tabel yang sama
    /// (Asia/Jakarta, UTC+7); tanpa bukti itu nomor `<Hn>` sesudahnya bergeser.
    #[test]
    fn full_dbdiff_timed_digit_hash_name() {
        let jkt = 7 * 36_000;
        assert_eq!(creation_ds("1970-01-01 00:00:01.25"), Some(12));
        assert_eq!(
            creation_ds("2026-12-12 17:40:01"),
            creation_ds("2026-12-12 17:40:01.0")
        );
        assert_eq!(creation_ds("bukan tanggal"), None);
        // Detik pertama sesudah 17:40 yang awalan waktunya seluruhnya angka.
        let digit_c = (0..3_600)
            .map(|i| format!("2026-12-12 17:{:02}:{:02}.100000", 40 + i / 60 % 20, i % 60))
            .find(|c| hash_name_at(c, jkt, "").bytes().all(|b| b.is_ascii_digit()))
            .unwrap();
        let al = |name: &str, c: &str| {
            row(&[
                ("name", Some(name)),
                ("creation", Some(c)),
                ("subject", Some("login")),
            ])
        };
        let times = [
            "2026-12-12 17:39:01.100000",
            "2026-12-12 17:39:02.200000",
            "2026-12-12 17:39:03.300000",
        ];
        let mk = |rests: [&str; 3], last: &str| {
            let mut v: Vec<DumpRow> = times
                .iter()
                .zip(rests)
                .map(|(c, r)| al(&hash_name_at(c, jkt, r), c))
                .collect();
            v.push(al(last, &digit_c));
            v
        };
        let oracle_digit = hash_name_at(&digit_c, jkt, "2533522");
        assert!(
            oracle_digit.bytes().all(|b| b.is_ascii_digit()),
            "{oracle_digit}"
        );
        let a = mk(["k1m2n3p", "q4r5s6t", "u7v8a9b"], &oracle_digit);
        let b = mk(
            ["c1d2e3f", "g4h5i6j", "k7l8m9n"],
            &hash_name_at(&digit_c, jkt, "abcdefg"),
        );
        let [ea, _] = full_timed_digit_evidence(&[[a.as_slice(), b.as_slice()]]);
        assert!(ea.contains(&oracle_digit), "{ea:?}");
        // Bukti huruf tidak berubah: angka tidak masuk full_hash_evidence.
        let [eh, _] = full_hash_evidence(&[[a.as_slice(), b.as_slice()]]);
        assert!(!eh.contains(&oracle_digit), "{eh:?}");
        let rep = full_run(vec![("tabActivity Log", a.clone(), b.clone())]);
        assert!(rep.lines.is_empty(), "{:?}", rep.lines);

        // Awalan tidak cocok dengan creation: tetap literal dan berbeda.
        let off = format!(
            "{}2533522",
            if oracle_digit.starts_with('0') {
                "999"
            } else {
                "000"
            }
        );
        let a2 = mk(["k1m2n3p", "q4r5s6t", "u7v8a9b"], &off);
        let [ea, _] = full_timed_digit_evidence(&[[a2.as_slice(), b.as_slice()]]);
        assert!(!ea.contains(&off), "{ea:?}");
        assert!(
            !full_run(vec![("tabActivity Log", a2, b.clone())])
                .lines
                .is_empty()
        );

        // Kurang dari tiga nama berhuruf sebagai pembanding: bukan bukti.
        let a3: Vec<DumpRow> = a.iter().skip(1).cloned().collect();
        let b3: Vec<DumpRow> = b.iter().skip(1).cloned().collect();
        let [ea, _] = full_timed_digit_evidence(&[[a3.as_slice(), b3.as_slice()]]);
        assert!(!ea.contains(&oracle_digit), "{ea:?}");
    }

    /// Bukti hanya dari kolom nama baris baru, dikurangi token literal sisi lain.
    #[test]
    fn full_hash_evidence_narrows_to_fresh_name_columns() {
        let shared = row(&[
            ("name", Some("kvjdeghbac")),
            ("creation", Some("2026-01-01 00:00:00")),
        ]);
        let a = vec![
            shared.clone(),
            deleted_document("1a2b3c4d5e", "mrihimbndg"),
            row(&[
                ("name", Some("0b0b0b0b0b")),
                ("subject", Some("lonelyword")),
            ]),
        ];
        let b = vec![
            shared,
            deleted_document("1a2b3c4d6f", "mrihfidtaj"),
            row(&[
                ("name", Some("0b0b0b0b0c")),
                ("subject", Some("mrihimbndg plus")),
            ]),
        ];
        let [ea, eb] = full_hash_evidence(&[[a.as_slice(), b.as_slice()]]);
        // `mrihimbndg` muncul literal di sisi B (subject), jadi bukan bukti di A; `kvjdeghbac` baris yang sama di kedua
        // sisi; `lonelyword` bukan kolom nama.
        assert!(
            !ea.contains("mrihimbndg") && !ea.contains("kvjdeghbac") && !ea.contains("lonelyword"),
            "{ea:?}"
        );
        assert!(eb.contains("mrihfidtaj"), "{eb:?}");
        assert!(
            ea.contains("1a2b3c4d5e") && ea.contains("0b0b0b0b0b"),
            "{ea:?}"
        );
    }

    #[test]
    fn compare_applies_side_masks() {
        let mut da = Delta::default();
        let mut db_ = Delta::default();
        let mk = |ip: &str| TableDelta {
            removed: vec![row(&[
                ("name", Some("Administrator")),
                ("last_ip", Some(ip)),
            ])],
            added: vec![],
        };
        da.tables.insert("tabUser".into(), mk("10.0.2.1"));
        db_.tables.insert("tabUser".into(), mk("127.0.0.1"));
        let mut na = SideNorm::default();
        na.add_value_mask("10.0.2.1", "<CLIENT_IP>", crate::normalize::Bound::Ip);
        let mut nb = SideNorm::default();
        nb.add_value_mask("127.0.0.1", "<CLIENT_IP>", crate::normalize::Bound::Ip);
        let lines = cmp(&da, &db_, &Config::default(), na, nb);
        assert!(lines.is_empty(), "{lines:?}");
    }

    const SESSIONS_RULE: &str = r#"
tables:
  tabSessions:
    mask_patterns: { sessiondata: ['"csrf_token": "[0-9a-f]+"'] }
    full:
      number_columns: { sid: SID }
      json_keys: { sessiondata: { session_ip: CLIENT_IP } }
    reason: r
"#;

    /// Baris `tabSessions` seperti `sessions.py: Session.insert_session_record` (`frappe.as_json`, pemisah rapat).
    fn session(user: &str, sid: &str, ip: &str, at: &str) -> DumpRow {
        let data = format!(
            r#"{{"creation":"2026-12-08 {at}.000020","full_name":null,"last_updated":"2026-12-08 {at}.000010","session_expiry":"170:00:00","session_ip":"{ip}","user":"{user}","user_agent":null,"user_type":"System User"}}"#
        );
        row(&[
            ("user", Some(user)),
            ("sid", Some(sid)),
            ("sessiondata", Some(&data)),
            ("ipaddress", None),
            ("lastupdate", Some(&format!("2026-12-08 {at}.000030"))),
            ("status", Some("Active")),
        ])
    }

    fn full_cmp(cfg: &str, a: &[DumpRow], b: &[DumpRow]) -> Vec<String> {
        let cfg: Config = serde_yaml_ng::from_str(cfg).unwrap();
        assert!(cfg.problems(None).is_empty(), "{:?}", cfg.problems(None));
        let mut norms = [SideNorm::default(), SideNorm::default()];
        let mut notes = Vec::new();
        // Kedua sisi uji sesi sengaja berselisih 600 detik (geseran nomor <TSn>), jadi cek pergeseran dimatikan di
        // sini; cek itu diuji `full_table_reports_timestamp_drift`.
        let d = full_table(
            "tabSessions",
            [a, b],
            &cfg,
            &mut norms,
            None,
            labels(),
            &mut notes,
            f64::INFINITY,
        )
        .unwrap();
        assert!(notes.is_empty(), "{notes:?}");
        d
    }

    /// Sid sha256 (64 hex) dengan urutan berlawanan di kedua sisi.
    const SID_A: [&str; 3] = [
        "1111111111111111111111111111111111111111111111111111111111111111",
        "5555555555555555555555555555555555555555555555555555555555555555",
        "9999999999999999999999999999999999999999999999999999999999999999",
    ];
    const SID_B: [&str; 3] = [
        "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee",
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        "2222222222222222222222222222222222222222222222222222222222222222",
    ];

    fn suite_sessions(sids: [&str; 3], ip: &str, base: u32) -> Vec<DumpRow> {
        let t = |s: u32| format!("19:{:02}:{:02}", s / 60, s % 60);
        vec![
            session("Administrator", sids[0], ip, &t(base)),
            session("Administrator", sids[1], ip, &t(base + 7)),
            session("user_limited@example.com", sids[2], ip, &t(base + 3)),
        ]
    }

    /// Sesi Desk: `csrf_token` (`sessions.py: generate_csrf_token`, 56 hex) dan `lang` setelah `/desk`.
    fn desk_session(mut r: DumpRow, csrf: &str) -> DumpRow {
        let sd = r.values["sessiondata"].as_str().unwrap().replace(
            "\"full_name\":null,",
            &format!("\"csrf_token\":\"{csrf}\",\"full_name\":null,\"lang\":\"en\","),
        );
        r.values.insert("sessiondata".into(), json!(sd));
        r
    }

    #[test]
    fn full_sessions_rule_normalizes_sid_ip_and_timestamps() {
        let mut a = suite_sessions(SID_A, "10.0.2.1", 0);
        let mut b = suite_sessions(SID_B, "127.0.0.1", 600);
        // Sesi Administrator pertama lewat Desk: isinya beda dari sesi kedua, dan sid sisi B berurutan terbalik, jadi
        // urutan baris yang ditentukan sid akan memasangkan sesi yang berbeda.
        a[0] = desk_session(a[0].clone(), &"ab12".repeat(14));
        b[0] = desk_session(b[0].clone(), &"cd34".repeat(14));
        assert_eq!(full_cmp(SESSIONS_RULE, &a, &b), Vec::<String>::new());
        // Tanpa aturan full: sid dan session_ip mentah berbeda (temuan Gerbang 2).
        let plain = "tables: { tabSessions: { mask_columns: [status], reason: r } }";
        let d = full_cmp(plain, &a, &b);
        assert!(d.iter().any(|l| l.contains(".sid")), "{d:?}");
        assert!(d.iter().any(|l| l.contains("10.0.2.1")), "{d:?}");
    }

    #[test]
    fn full_sessions_rule_still_detects_extra_session_and_other_user() {
        let a = suite_sessions(SID_A, "10.0.2.1", 0);
        // Sesi tambahan di satu sisi.
        let mut b = suite_sessions(SID_B, "127.0.0.1", 600);
        b.push(session(
            "Administrator",
            "3333333333333333333333333333333333333333333333333333333333333333",
            "127.0.0.1",
            "19:30:00",
        ));
        let d = full_cmp(SESSIONS_RULE, &a, &b);
        assert!(
            d.iter().any(|l| l.contains("panjang") || l.contains("[3]")),
            "{d:?}"
        );
        // User berbeda.
        let mut b = suite_sessions(SID_B, "127.0.0.1", 600);
        b[2] = session("user_perm@example.com", SID_B[2], "127.0.0.1", "19:10:03");
        let d = full_cmp(SESSIONS_RULE, &a, &b);
        assert!(
            d.iter().any(|l| l.contains("user_perm@example.com")),
            "{d:?}"
        );
        // Status dan key lain sessiondata tetap dibandingkan.
        let mut b = suite_sessions(SID_B, "127.0.0.1", 600);
        b[0].values.insert("status".into(), json!("Expired"));
        let d = full_cmp(SESSIONS_RULE, &a, &b);
        assert!(d.iter().any(|l| l.contains("Expired")), "{d:?}");
        let mut b = suite_sessions(SID_B, "127.0.0.1", 600);
        let sd = b[1].values["sessiondata"]
            .as_str()
            .unwrap()
            .replace("\"user_agent\":null", "\"user_agent\":\"curl\"");
        b[1].values.insert("sessiondata".into(), json!(sd));
        let d = full_cmp(SESSIONS_RULE, &a, &b);
        assert!(d.iter().any(|l| l.contains("sessiondata")), "{d:?}");
        // session_ip kosong tidak disamarkan.
        let mut b = suite_sessions(SID_B, "127.0.0.1", 600);
        b[1] = session("Administrator", SID_B[1], "", "19:10:07");
        let d = full_cmp(SESSIONS_RULE, &a, &b);
        assert!(d.iter().any(|l| l.contains("sessiondata")), "{d:?}");
        // Relasi timestamp di sessiondata tetap terlihat (creation = last_updated di satu sisi).
        let mut b = suite_sessions(SID_B, "127.0.0.1", 600);
        let sd = b[0].values["sessiondata"]
            .as_str()
            .unwrap()
            .replace("19:10:00.000010", "19:10:00.000020");
        b[0].values.insert("sessiondata".into(), json!(sd));
        let d = full_cmp(SESSIONS_RULE, &a, &b);
        assert!(d.iter().any(|l| l.contains("sessiondata")), "{d:?}");
        // Sid yang sama untuk dua baris di satu sisi (nomor sama) tetap terlihat.
        let mut b = suite_sessions(SID_B, "127.0.0.1", 600);
        b[1].values.insert("sid".into(), json!(SID_B[0]));
        let d = full_cmp(SESSIONS_RULE, &a, &b);
        assert!(d.iter().any(|l| l.contains(".sid")), "{d:?}");
    }

    #[test]
    fn full_rule_only_in_full_dbdiff_and_only_tabsessions() {
        // dbdiff skenario tidak memakai aturan full: sid acak tetap berbeda (runner memberi <SID_HASH> dari cookie).
        let cfg: Config = serde_yaml_ng::from_str(SESSIONS_RULE).unwrap();
        let mk = |rows: Vec<DumpRow>| {
            let mut d = Delta::default();
            d.tables.insert(
                "tabSessions".into(),
                TableDelta {
                    removed: vec![],
                    added: rows,
                },
            );
            d
        };
        let (da, db_) = (
            mk(suite_sessions(SID_A, "127.0.0.1", 0)),
            mk(suite_sessions(SID_B, "127.0.0.1", 600)),
        );
        let lines = cmp(&da, &db_, &cfg, SideNorm::default(), SideNorm::default());
        assert!(lines.iter().any(|l| l.contains(".sid")), "{lines:?}");
        // Validasi: hanya tabSessions, tidak kosong, nama placeholder.
        let bad: Config = serde_yaml_ng::from_str(
            r#"
tables:
  tabUser: { full: { number_columns: { name: N } }, reason: r }
  tabSessions: { full: { number_columns: { sid: sid }, json_keys: { sessiondata: { 'a"b': X }, x: {} } }, reason: r }
"#,
        )
        .unwrap();
        let p = bad.problems(None);
        let has = |s: &str| p.iter().any(|e| e.contains(s));
        assert!(
            has("tabUser: aturan full (K14) hanya untuk tabSessions"),
            "{p:?}"
        );
        assert!(
            has("number_columns.sid `sid` bukan nama placeholder"),
            "{p:?}"
        );
        assert!(has("key `a\"b` tidak valid"), "{p:?}");
        assert!(has("json_keys.x kosong"), "{p:?}");
        let empty: Config =
            serde_yaml_ng::from_str("tables: { tabSessions: { full: {}, reason: r } }").unwrap();
        assert!(
            empty
                .problems(None)
                .iter()
                .any(|e| e.contains("full tanpa aturan")),
            "{:?}",
            empty.problems(None)
        );
        assert!(
            serde_yaml_ng::from_str::<Config>(
                "tables: { tabSessions: { full: { numbers: {} }, reason: r } }"
            )
            .is_err()
        );
    }

    #[test]
    fn karat_redis_only() {
        assert_eq!(
            karat_redis_addr("redis://127.0.0.1:6320").unwrap(),
            KARAT_REDIS_ADDR
        );
        assert_eq!(
            karat_redis_addr("redis://127.0.0.1:6320/0").unwrap(),
            KARAT_REDIS_ADDR
        );
        assert!(karat_redis_addr("redis://127.0.0.1:6379").is_err());
        assert!(karat_redis_addr("redis://127.0.0.1:13311").is_err());
    }

    #[tokio::test]
    async fn karat_redis_flush_sends_eval_then_publish() {
        use std::io::ErrorKind::WouldBlock;
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap().to_string();
        let srv = tokio::spawn(async move {
            let (s, _) = l.accept().await.unwrap();
            let mut got = Vec::new();
            let mut tmp = [0u8; 4096];
            // Dua perintah: balas `:7` untuk EVAL, `:1` untuk PUBLISH.
            for reply in [&b":7\r\n"[..], &b":1\r\n"[..]] {
                let start = got.len();
                loop {
                    s.readable().await.unwrap();
                    match s.try_read(&mut tmp) {
                        Ok(n) => got.extend_from_slice(&tmp[..n]),
                        Err(e) if e.kind() == WouldBlock => continue,
                        Err(e) => panic!("{e}"),
                    }
                    let text = String::from_utf8_lossy(&got[start..]).into_owned();
                    if (text.contains("EVAL") && text.ends_with("karat_m3s04|*\r\n"))
                        || text.ends_with("{\"kind\":\"all\"}\r\n")
                    {
                        break;
                    }
                }
                s.writable().await.unwrap();
                s.try_write(reply).unwrap();
            }
            String::from_utf8_lossy(&got).into_owned()
        });
        assert_eq!(flush_karat_redis(&addr, "karat_m3s04").await.unwrap(), 7);
        let sent = srv.await.unwrap();
        assert!(sent.contains("$4\r\nEVAL\r\n"));
        assert!(
            sent.contains("$7\r\nPUBLISH\r\n$28\r\nkarat_m3s04|karat:invalidate\r\n$14\r\n{\"kind\":\"all\"}\r\n"),
            "{sent}"
        );
        assert!(flush_karat_redis(&addr, "x|*").await.is_err());
    }
}
