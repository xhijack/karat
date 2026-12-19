//! Property test filter (M2-D15, docs/m2/plan.md S10): `karat-difftest --property N [--seed HEX]`.
//!
//! Acceptance M2: kombinasi filter yang sah menghasilkan respons yang sama dengan oracle. Spesifikasi
//! `scenarios/property/filters.yaml` ([`Spec`]) memilih user, endpoint, DocType, dan field beserta bobotnya.
//! Saat mulai, katalog ([`Catalog`]) dibaca dari DB oracle (`--oracle-db`): keluarga tipe tiap field dari
//! `tabDocField`/`tabCustom Field` (field standar menurut `model/__init__.py:default_fields`), field Link ke
//! DocType nested set (`lft`/`rgt`, `utils/nestedset.py`) menjadi keluarga pohon, dan kumpulan nilai dari
//! `SELECT DISTINCT` yang dibatasi `restrict` (data riset/e2e oracle hidup tidak ikut).
//!
//! Kasus dibangkitkan `proptest` (`TestRunner` dengan RNG ChaCha dan seed yang selalu dicetak): user ×
//! endpoint × filter (bentuk list 3/4 elemen atau dict, 0–4 kondisi setelah `restrict`) × `or_filters` ×
//! `fields` × `order_by` (selalu diakhiri `name`, jadi urutan deterministik) × paging. Operator per keluarga
//! mengikuti `database/operator_map.py:OPERATOR_MAP` dan `NestedSetHierarchy`, tanpa `regex`/`ilike` (MariaDB
//! menolak, 1064) dan tanpa `*` di v2 (urutan `set`). `timespan` (`utils/data.py:get_timespan_date_range`)
//! bergantung tanggal hari ini; kasusnya dilewati dua menit di sekitar tengah malam Asia/Jakarta.
//!
//! Empat endpoint: `frappe.client.get_list` (GET), `frappe.desk.reportview.get` (QUERY form, `db_query_compat`),
//! `/api/resource/<dt>` (QUERY JSON, `api/v1.py:document_list`), `/api/v2/document/<dt>` (GET,
//! `api/v2.py:document_list`; tanpa `or_filters`, jadi `or_filters` dirender sebagai grup `or` bersarang).
//! Setiap kasus dikirim lewat sesi tetap per user ([`crate::runner::Session`]) dan dibandingkan persis seperti
//! langkah skenario (`status`, `body`, `raw`). Kasus yang di oracle bukan 200 tidak sah: tidak dihitung, WARN
//! bila > 5%, gagal bila > 20%. Kasus gagal diperkecil (shrinking proptest) lalu dicetak sebagai skenario YAML
//! siap tempel.

use crate::db::{DbError, connect};
use crate::generator::{escape_template, scenario_yaml};
use crate::runner::{Runner, Session, StepStatus};
use crate::scenario::{
    GENERATED_MARK, Loaded, PROPERTY_DIR, Scenario, Step, default_password, milestone_rank,
};
use indexmap::IndexMap;
use proptest::arbitrary::any;
use proptest::collection::vec;
use proptest::sample::{select, subsequence};
use proptest::strategy::{BoxedStrategy, Just, Strategy, Union, ValueTree};
use proptest::test_runner::{Config as PtConfig, RngAlgorithm, TestRng, TestRunner};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sqlx::Row;
use sqlx::mysql::{MySqlConnectOptions, MySqlConnection};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::future::Future;
use std::path::{Path, PathBuf};

/// Spesifikasi bawaan relatif terhadap root skenario.
pub const SPEC_FILE: &str = "filters.yaml";
/// Rasio kasus tidak sah (oracle bukan 200) yang memicu peringatan.
pub const WARN_INVALID: f64 = 0.05;
/// Rasio kasus tidak sah yang menggagalkan run (generator salah).
pub const FAIL_INVALID: f64 = 0.20;
/// Kelompok kegagalan yang kasus pertamanya diperkecil dan dicetak sebagai skenario; sisanya hanya diringkas.
pub const SHRINK_FAILURES: usize = 6;
/// Kelompok kegagalan yang dicetak di ringkasan.
pub const PRINT_GROUPS: usize = 12;
/// Kegagalan yang dicetak barisnya; sisanya hanya dihitung.
pub const PRINT_FAILURES: usize = 20;
/// Kasus tidak sah yang dicetak ringkasannya (untuk memperbaiki generator).
pub const PRINT_INVALID: usize = 10;
/// Kumpulan nilai per field dari DB.
const POOL_LIMIT: u32 = 40;
/// Detik di sekitar tengah malam Asia/Jakarta (UTC+7) tempat kasus `timespan` dilewati.
const MIDNIGHT_WINDOW: u64 = 120;
const JAKARTA_OFFSET: u64 = 7 * 3600;

/// Nilai `timespan` yang dikenal `utils/data.py:get_timespan_date_range`.
pub const TIMESPANS: &[&str] = &[
    "last 7 days",
    "last 14 days",
    "last 30 days",
    "last 90 days",
    "last week",
    "last month",
    "last quarter",
    "last 6 months",
    "last year",
    "yesterday",
    "today",
    "tomorrow",
    "this week",
    "this month",
    "this quarter",
    "this year",
    "next 7 days",
    "next 14 days",
    "next 30 days",
    "next week",
    "next month",
    "next quarter",
    "next 6 months",
    "next year",
];

#[derive(Debug, thiserror::Error)]
pub enum PropertyError {
    #[error("gagal membaca {path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("spesifikasi property tidak valid {path}: {source}")]
    Yaml {
        path: PathBuf,
        source: serde_yaml_ng::Error,
    },
    #[error("spesifikasi property: {0}")]
    Spec(String),
    #[error("seed `{0}` tidak valid (1-64 digit hex atau `random`)")]
    Seed(String),
    #[error("katalog: {0}")]
    Db(#[from] DbError),
    #[error("katalog: {0}")]
    Sql(#[from] sqlx::Error),
    #[error("katalog: {0}")]
    Catalog(String),
    #[error("generator: {0}")]
    Gen(String),
    #[error("{0}")]
    Session(String),
}

/// Endpoint list yang diuji.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Endpoint {
    /// `GET /api/method/frappe.client.get_list` (`client.py:get_list`).
    ClientGetList,
    /// `QUERY /api/method/frappe.desk.reportview.get` (`desk/reportview.py:get`), body form seperti Desk.
    ReportviewGet,
    /// `QUERY /api/resource/<dt>` body JSON (`api/v1.py:document_list`).
    ResourceQuery,
    /// `GET /api/v2/document/<dt>` (`api/v2.py:document_list`).
    V2Document,
}

impl Endpoint {
    pub fn label(self) -> &'static str {
        match self {
            Endpoint::ClientGetList => "client_get_list",
            Endpoint::ReportviewGet => "reportview_get",
            Endpoint::ResourceQuery => "resource_query",
            Endpoint::V2Document => "v2_document",
        }
    }
}

/// `scenarios/property/filters.yaml`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Spec {
    /// Seed bawaan (hex); `--seed` menimpa.
    pub seed: String,
    /// Batas langkah shrinking per kegagalan (setiap langkah = satu request per sisi).
    #[serde(default = "default_shrink")]
    pub max_shrink_iters: u32,
    /// Milestone acceptance property test (gerbang `--milestone`).
    #[serde(default = "default_milestone")]
    pub milestone: String,
    #[serde(default)]
    pub headers: IndexMap<String, String>,
    /// Bobot user (login harness di kedua sisi).
    pub users: IndexMap<String, u32>,
    pub endpoints: IndexMap<Endpoint, u32>,
    pub doctypes: Vec<DoctypeSpec>,
}

fn default_shrink() -> u32 {
    128
}

fn default_milestone() -> String {
    "M2".into()
}

fn one() -> u32 {
    1
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DoctypeSpec {
    pub doctype: String,
    #[serde(default = "one")]
    pub weight: u32,
    /// `[field, like|=, nilai]` yang selalu menjadi filter pertama (dan membatasi kumpulan nilai).
    #[serde(default)]
    pub restrict: Option<(String, String, String)>,
    /// Field yang boleh difilter.
    pub filter: Vec<String>,
    /// Field yang boleh dipilih (selain `name`, yang selalu pertama). Boleh `link.field`.
    pub fields: Vec<String>,
    /// Kolom `order_by` (selalu ditambah `name asc` sebagai pemecah seri).
    #[serde(default)]
    pub order: Vec<String>,
}

fn is_fieldname(s: &str) -> bool {
    let mut c = s.chars();
    c.next().is_some_and(|f| f.is_ascii_lowercase() || f == '_')
        && c.all(|x| x.is_ascii_lowercase() || x.is_ascii_digit() || x == '_')
}

fn is_doctype_name(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == ' ' || c == '_')
}

impl Spec {
    pub fn load(path: &Path) -> Result<Self, PropertyError> {
        let text = std::fs::read_to_string(path).map_err(|source| PropertyError::Io {
            path: path.to_owned(),
            source,
        })?;
        serde_yaml_ng::from_str(&text).map_err(|source| PropertyError::Yaml {
            path: path.to_owned(),
            source,
        })
    }

    /// `<root>/property/filters.yaml`.
    pub fn default_path(root: &Path) -> PathBuf {
        root.join(PROPERTY_DIR).join(SPEC_FILE)
    }

    /// Masalah spesifikasi (kosong berarti valid). Dipakai juga oleh `--check`.
    pub fn problems(&self) -> Vec<String> {
        let mut p = Vec::new();
        if parse_seed(&self.seed).is_err() {
            p.push(format!("seed `{}` bukan hex", self.seed));
        }
        if milestone_rank(&self.milestone).is_none() {
            p.push(format!("milestone `{}` tidak valid", self.milestone));
        }
        if self.users.values().all(|w| *w == 0) {
            p.push("users kosong".into());
        }
        for u in self.users.keys() {
            if default_password(u).is_none() {
                p.push(format!(
                    "user `{u}` tidak dikenal (password tidak diketahui)"
                ));
            }
        }
        if self.endpoints.values().all(|w| *w == 0) {
            p.push("endpoints kosong".into());
        }
        if self.doctypes.iter().all(|d| d.weight == 0) {
            p.push("doctypes kosong".into());
        }
        for d in &self.doctypes {
            let at = &d.doctype;
            if !is_doctype_name(at) {
                p.push(format!("doctype `{at}` tidak valid"));
            }
            if let Some((f, op, _)) = &d.restrict {
                if !is_fieldname(f) {
                    p.push(format!("{at}: restrict field `{f}` tidak valid"));
                }
                if op != "like" && op != "=" {
                    p.push(format!(
                        "{at}: restrict operator `{op}` (hanya like atau =)"
                    ));
                }
            }
            if d.filter.is_empty() || d.fields.is_empty() {
                p.push(format!("{at}: filter dan fields tidak boleh kosong"));
            }
            for f in d.filter.iter().chain(&d.order) {
                if !is_fieldname(f) {
                    p.push(format!("{at}: field `{f}` tidak valid"));
                }
            }
            for f in &d.fields {
                if !f.split('.').all(is_fieldname) || f.split('.').count() > 2 || f == "name" {
                    p.push(format!(
                        "{at}: fields `{f}` tidak valid (name selalu dipilih)"
                    ));
                }
            }
        }
        p
    }
}

/// Seed 32 byte untuk ChaCha dari hex (1–64 digit, diisi nol di kanan). `random` memakai waktu sekarang.
pub fn parse_seed(text: &str) -> Result<(String, [u8; 32]), PropertyError> {
    let hex = if text == "random" {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        format!("{:032x}", nanos ^ u128::from(std::process::id()) << 64)
    } else {
        text.to_ascii_lowercase()
    };
    if hex.is_empty() || hex.len() > 64 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(PropertyError::Seed(text.to_owned()));
    }
    let mut seed = [0u8; 32];
    let digits: Vec<u8> = hex
        .bytes()
        .map(|b| match b {
            b'0'..=b'9' => b - b'0',
            _ => b - b'a' + 10,
        })
        .collect();
    for (i, d) in digits.iter().enumerate() {
        seed[i / 2] |= if i % 2 == 0 { d << 4 } else { *d };
    }
    Ok((hex, seed))
}

/// Keluarga tipe field untuk memilih operator dan nilai.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Family {
    Text,
    Int,
    Float,
    Date,
    Datetime,
    Time,
    /// `name` DocType nested set atau Link ke DocType nested set (operator `descendants of` dst.).
    Tree,
}

const TEXT_OPS: &[(&str, u32)] = &[
    ("=", 4),
    ("!=", 2),
    ("like", 3),
    ("not like", 2),
    ("in", 2),
    ("not in", 2),
    ("is", 2),
    ("<", 1),
    (">", 1),
    ("<=", 1),
    (">=", 1),
];
const NUM_OPS: &[(&str, u32)] = &[
    ("=", 6),
    ("!=", 4),
    ("<", 4),
    (">", 4),
    ("<=", 2),
    (">=", 2),
    ("=<", 2),
    ("=>", 2),
    ("in", 4),
    ("not in", 2),
    ("between", 4),
    ("is", 2),
    // Aritmetika sebagai kondisi (`database/query.py:_build_criterion_for_simple_filter`).
    ("+", 1),
    ("-", 1),
    ("*", 1),
    ("/", 1),
];
const DATE_OPS: &[(&str, u32)] = &[
    ("=", 3),
    ("!=", 1),
    ("<", 3),
    (">", 3),
    ("<=", 1),
    (">=", 1),
    ("between", 4),
    ("is", 2),
    ("timespan", 2),
    ("in", 1),
];
const TIME_OPS: &[(&str, u32)] = &[
    ("=", 2),
    ("!=", 1),
    ("<", 2),
    (">", 2),
    ("<=", 1),
    (">=", 1),
    ("between", 2),
    ("is", 1),
];
const TREE_OPS: &[(&str, u32)] = &[
    ("descendants of", 3),
    ("descendants of (inclusive)", 1),
    ("ancestors of", 3),
    ("not descendants of", 1),
    ("not ancestors of", 1),
    ("=", 1),
    ("in", 1),
    ("is", 1),
];

impl Family {
    /// Keluarga dari fieldtype DocField (`nested_link`: Link ke DocType nested set).
    pub fn of_fieldtype(fieldtype: &str, nested_link: bool) -> Family {
        match fieldtype {
            "Int" | "Long Int" | "Check" => Family::Int,
            "Float" | "Currency" | "Percent" | "Rating" | "Duration" => Family::Float,
            "Date" => Family::Date,
            "Datetime" => Family::Datetime,
            "Time" => Family::Time,
            "Link" if nested_link => Family::Tree,
            _ => Family::Text,
        }
    }

    fn ops(self) -> &'static [(&'static str, u32)] {
        match self {
            Family::Text => TEXT_OPS,
            Family::Int | Family::Float => NUM_OPS,
            Family::Date | Family::Datetime => DATE_OPS,
            Family::Time => TIME_OPS,
            Family::Tree => TREE_OPS,
        }
    }

    /// Nilai tepi selain kumpulan nilai dari DB.
    fn edges(self) -> Vec<Value> {
        match self {
            Family::Text => vec![json!(""), json!("zzz-tidak-ada"), json!("é")],
            Family::Int => vec![json!(0), json!(1), json!(-1), json!(2147483647)],
            Family::Float => vec![json!(0), json!(0.5), json!(-1.5), json!(1e-9)],
            Family::Date => vec![
                json!("1999-12-31"),
                json!("2000-01-01"),
                json!("2024-02-29"),
                json!("2099-12-31"),
            ],
            Family::Datetime => vec![
                json!("2024-02-29"),
                json!("2025-01-01 00:00:00"),
                json!("2026-12-31 23:59:59.999999"),
                json!("1999-12-31 12:34:56.123456"),
            ],
            Family::Time => vec![
                json!("00:00:00"),
                json!("08:00:00.5"),
                json!("12:30:00"),
                json!("23:59:59.999999"),
            ],
            Family::Tree => Vec::new(),
        }
    }

    /// Nilai DB (teks server) menjadi nilai filter JSON.
    fn value_of(self, text: &str) -> Option<Value> {
        match self {
            Family::Int => text.parse::<i64>().ok().map(Value::from),
            Family::Float => text
                .parse::<f64>()
                .ok()
                .and_then(serde_json::Number::from_f64)
                .map(Value::Number),
            _ => Some(Value::String(text.to_owned())),
        }
    }
}

/// Field yang boleh difilter beserta kumpulan nilainya.
#[derive(Debug, Clone)]
pub struct FieldCat {
    pub name: String,
    pub family: Family,
    pub pool: Vec<Value>,
}

/// Satu DocType di katalog.
#[derive(Debug, Clone)]
pub struct DoctypeCat {
    pub doctype: String,
    pub weight: u32,
    pub restrict: Option<Cond>,
    pub filter: Vec<FieldCat>,
    pub fields: Vec<String>,
    pub order: Vec<String>,
}

/// Katalog deterministik: hasil spesifikasi + DB.
#[derive(Debug, Clone)]
pub struct Catalog {
    pub users: Vec<(String, u32)>,
    pub endpoints: Vec<(Endpoint, u32)>,
    pub doctypes: Vec<DoctypeCat>,
}

impl Catalog {
    pub fn fields_count(&self) -> usize {
        self.doctypes.iter().map(|d| d.filter.len()).sum()
    }
}

fn quote_ident(name: &str) -> Result<String, PropertyError> {
    if name.is_empty() || name.contains('`') {
        return Err(PropertyError::Catalog(format!("nama `{name}` tidak valid")));
    }
    Ok(format!("`{name}`"))
}

fn sql_literal(s: &str) -> String {
    format!("'{}'", s.replace('\\', "\\\\").replace('\'', "''"))
}

/// Kolom pertama hasil query teks (protokol teks MariaDB: nilai persis teks server).
async fn text_column(
    conn: &mut MySqlConnection,
    sql: String,
) -> Result<Vec<Option<String>>, PropertyError> {
    let rows = sqlx::raw_sql(sqlx::AssertSqlSafe(sql))
        .fetch_all(&mut *conn)
        .await?;
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let v: Option<Vec<u8>> = row.try_get_unchecked(0)?;
        out.push(v.map(|b| String::from_utf8_lossy(&b).into_owned()));
    }
    Ok(out)
}

/// Field standar dan fieldtype-nya (`model/__init__.py:default_fields`, `child_table_fields`).
fn standard_fieldtype(f: &str) -> Option<&'static str> {
    match f {
        "name" | "owner" | "modified_by" | "parent" | "parentfield" | "parenttype" => Some("Data"),
        "creation" | "modified" => Some("Datetime"),
        "docstatus" | "idx" => Some("Int"),
        _ => None,
    }
}

/// Baca katalog dari DB (biasanya DB oracle; isinya = snapshot di kedua sisi setelah pemulihan).
pub async fn load_catalog(
    spec: &Spec,
    opts: &MySqlConnectOptions,
) -> Result<Catalog, PropertyError> {
    let problems = spec.problems();
    if !problems.is_empty() {
        return Err(PropertyError::Spec(problems.join("; ")));
    }
    let mut conn = connect(opts).await?;
    let mut nested_cache: HashMap<String, bool> = HashMap::new();
    let mut doctypes = Vec::new();
    for d in spec.doctypes.iter().filter(|d| d.weight > 0) {
        let dt = &d.doctype;
        let lit = sql_literal(dt);
        // fieldname -> (fieldtype, options)
        let mut meta: HashMap<String, (String, String)> = HashMap::new();
        let sql = format!(
            "SELECT CONCAT_WS('\\t', fieldname, fieldtype, IFNULL(options, '')) FROM `tabDocField` \
             WHERE parent = {lit} UNION ALL SELECT CONCAT_WS('\\t', fieldname, fieldtype, IFNULL(options, '')) \
             FROM `tabCustom Field` WHERE dt = {lit}"
        );
        for line in text_column(&mut conn, sql).await?.into_iter().flatten() {
            let mut parts = line.splitn(3, '\t');
            if let (Some(f), Some(t), Some(o)) = (parts.next(), parts.next(), parts.next()) {
                meta.insert(f.to_owned(), (t.to_owned(), o.to_owned()));
            }
        }
        if meta.is_empty() {
            return Err(PropertyError::Catalog(format!(
                "DocType `{dt}` tidak punya DocField"
            )));
        }
        let restrict = d.restrict.as_ref().map(|(f, op, v)| Cond {
            field: f.clone(),
            op: if op == "like" { "like" } else { "=" },
            value: Value::String(v.clone()),
        });
        let where_restrict = match &d.restrict {
            Some((f, op, v)) => format!(
                " AND {} {} {}",
                quote_ident(f)?,
                if op == "like" { "LIKE" } else { "=" },
                sql_literal(v)
            ),
            None => String::new(),
        };
        let self_nested = is_nested(&mut conn, &mut nested_cache, dt).await?;
        let mut filter = Vec::new();
        for f in &d.filter {
            let (fieldtype, options) = match (meta.get(f), standard_fieldtype(f)) {
                (Some((t, o)), _) => (t.clone(), o.clone()),
                (None, Some(t)) => (t.to_owned(), String::new()),
                (None, None) => {
                    return Err(PropertyError::Catalog(format!(
                        "{dt}: field `{f}` tidak ada"
                    )));
                }
            };
            let tree_target = if f == "name" && self_nested {
                Some(dt.clone())
            } else if fieldtype == "Link"
                && is_nested(&mut conn, &mut nested_cache, &options).await?
            {
                Some(options.clone())
            } else {
                None
            };
            let family = if tree_target.is_some() {
                Family::Tree
            } else {
                Family::of_fieldtype(&fieldtype, false)
            };
            let sql = match &tree_target {
                Some(target) => format!(
                    "SELECT `name` FROM {} ORDER BY `name` LIMIT {POOL_LIMIT}",
                    quote_ident(&format!("tab{target}"))?
                ),
                None => {
                    let col = quote_ident(f)?;
                    format!(
                        "SELECT DISTINCT {col} FROM {} WHERE {col} IS NOT NULL{where_restrict} \
                         ORDER BY {col} LIMIT {POOL_LIMIT}",
                        quote_ident(&format!("tab{dt}"))?
                    )
                }
            };
            let pool: Vec<Value> = text_column(&mut conn, sql)
                .await?
                .into_iter()
                .flatten()
                .filter_map(|t| family.value_of(&t))
                .collect();
            filter.push(FieldCat {
                name: f.clone(),
                family,
                pool,
            });
        }
        for f in &d.fields {
            let base = f.split('.').next().unwrap_or(f);
            if !meta.contains_key(base) && standard_fieldtype(base).is_none() {
                return Err(PropertyError::Catalog(format!(
                    "{dt}: fields `{f}` tidak ada"
                )));
            }
        }
        doctypes.push(DoctypeCat {
            doctype: dt.clone(),
            weight: d.weight,
            restrict,
            filter,
            fields: d.fields.clone(),
            order: d.order.clone(),
        });
    }
    Ok(Catalog {
        users: spec
            .users
            .iter()
            .filter(|(_, w)| **w > 0)
            .map(|(u, w)| (u.clone(), *w))
            .collect(),
        endpoints: spec
            .endpoints
            .iter()
            .filter(|(_, w)| **w > 0)
            .map(|(e, w)| (*e, *w))
            .collect(),
        doctypes,
    })
}

/// DocType nested set: punya field `lft` dan `rgt` (`model/meta.py:Meta.is_nested_set`).
async fn is_nested(
    conn: &mut MySqlConnection,
    cache: &mut HashMap<String, bool>,
    doctype: &str,
) -> Result<bool, PropertyError> {
    if doctype.is_empty() {
        return Ok(false);
    }
    if let Some(v) = cache.get(doctype) {
        return Ok(*v);
    }
    let sql = format!(
        "SELECT COUNT(*) FROM `tabDocField` WHERE parent = {} AND fieldname IN ('lft', 'rgt')",
        sql_literal(doctype)
    );
    let n = text_column(conn, sql)
        .await?
        .into_iter()
        .flatten()
        .next()
        .unwrap_or_default();
    let nested = n == "2";
    cache.insert(doctype.to_owned(), nested);
    Ok(nested)
}

/// Satu kondisi filter.
#[derive(Debug, Clone, PartialEq)]
pub struct Cond {
    pub field: String,
    pub op: &'static str,
    pub value: Value,
}

/// Bentuk `filters` (`database/query.py:apply_filters`: list, list 4 elemen, dict).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    List3,
    List4,
    Dict,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Order {
    /// `name <arah>`.
    Name { desc: bool },
    /// `<kolom> <arah>, name asc`.
    Col { col: String, desc: bool },
}

/// Bagian kasus yang bergantung DocType.
#[derive(Debug, Clone, PartialEq)]
pub struct Body {
    pub dt: usize,
    pub conds: Vec<Cond>,
    pub shape: Shape,
    pub or_conds: Vec<Cond>,
    pub fields: Vec<String>,
    /// reportview: kolom gaya Desk `` `tabDT`.`f` ``.
    pub qualify: bool,
    pub order: Order,
    pub limit: Option<u32>,
    pub start: Option<u32>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Case {
    pub user: String,
    pub endpoint: Endpoint,
    pub body: Body,
}

fn weighted<T: std::fmt::Debug + 'static>(
    what: &str,
    opts: Vec<(u32, BoxedStrategy<T>)>,
) -> Result<BoxedStrategy<T>, PropertyError> {
    let opts: Vec<_> = opts.into_iter().filter(|(w, _)| *w > 0).collect();
    if opts.is_empty() {
        return Err(PropertyError::Gen(format!("{what} kosong")));
    }
    Ok(Union::new_weighted(opts).boxed())
}

fn scalar(f: &FieldCat) -> Result<BoxedStrategy<Value>, PropertyError> {
    let mut opts = Vec::new();
    if !f.pool.is_empty() {
        opts.push((8, select(f.pool.clone()).boxed()));
    }
    let edges = f.family.edges();
    if !edges.is_empty() {
        opts.push((2, select(edges).boxed()));
    }
    if opts.is_empty() {
        return Ok(Just(Value::String(String::new())).boxed());
    }
    weighted("nilai", opts)
}

/// Pola `like` dari nilai teks: awalan, potongan tengah, akhiran, `_`, utuh, atau pola tepi.
fn like_pattern(f: &FieldCat) -> Result<BoxedStrategy<Value>, PropertyError> {
    let edge = select(vec![
        json!("%"),
        json!("%\\%%"),
        json!("%\\_%"),
        json!("a%"),
        json!("%e%"),
    ])
    .boxed();
    let texts: Vec<String> = f
        .pool
        .iter()
        .filter_map(|v| v.as_str().map(str::to_owned))
        .filter(|s| !s.is_empty())
        .collect();
    if texts.is_empty() {
        return Ok(edge);
    }
    let derived = (select(texts), 0u8..5, 1usize..=4)
        .prop_map(|(s, kind, k)| {
            let cs: Vec<char> = s.chars().collect();
            let k = k.min(cs.len());
            let take = |a: usize, b: usize| {
                cs[a.min(cs.len())..b.min(cs.len())]
                    .iter()
                    .collect::<String>()
            };
            let p = match kind {
                0 => format!("{}%", take(0, k)),
                1 => format!("%{}%", take(k / 2, k / 2 + 3)),
                2 => format!("%{}", take(cs.len().saturating_sub(k), cs.len())),
                3 => format!("_{}", take(1, cs.len())),
                _ => s,
            };
            Value::String(p)
        })
        .boxed();
    weighted("like", vec![(4, derived), (1, edge)])
}

fn value_for(f: &FieldCat, op: &'static str) -> Result<BoxedStrategy<Value>, PropertyError> {
    Ok(match op {
        "is" => select(vec![json!("set"), json!("not set")]).boxed(),
        "timespan" => select(TIMESPANS.iter().map(|s| json!(s)).collect::<Vec<_>>()).boxed(),
        "between" => (scalar(f)?, scalar(f)?)
            .prop_map(|(a, b)| json!([a, b]))
            .boxed(),
        "in" | "not in" => {
            let list = vec(scalar(f)?, 0..=3).prop_map(Value::Array).boxed();
            if f.family == Family::Text {
                // `in` berkoma (`database/query.py:_build_criterion_for_simple_filter`, str → split(",")).
                let csv = vec(scalar(f)?, 1..=3)
                    .prop_map(|xs| {
                        Value::String(
                            xs.iter()
                                .map(|x| x.as_str().unwrap_or_default().to_owned())
                                .collect::<Vec<_>>()
                                .join(","),
                        )
                    })
                    .boxed();
                weighted("in", vec![(4, list), (1, csv)])?
            } else {
                list
            }
        }
        "like" | "not like" => like_pattern(f)?,
        "=" | "!=" if f.family == Family::Text => {
            weighted("=", vec![(19, scalar(f)?), (1, Just(Value::Null).boxed())])?
        }
        _ => scalar(f)?,
    })
}

fn cond_strategy(f: &FieldCat) -> Result<BoxedStrategy<Cond>, PropertyError> {
    let mut opts = Vec::new();
    for (op, w) in f.family.ops() {
        let op: &'static str = op;
        let name = f.name.clone();
        let s = value_for(f, op)?
            .prop_map(move |value| Cond {
                field: name.clone(),
                op,
                value,
            })
            .boxed();
        opts.push((*w, s));
    }
    weighted("operator", opts)
}

fn body_strategy(i: usize, d: &DoctypeCat) -> Result<BoxedStrategy<Body>, PropertyError> {
    let cond = weighted(
        "filter",
        d.filter
            .iter()
            .map(|f| Ok((1, cond_strategy(f)?)))
            .collect::<Result<Vec<_>, PropertyError>>()?,
    )?;
    let conds = vec(cond.clone(), 0..=4).boxed();
    let or_conds = weighted(
        "or_filters",
        vec![(7, Just(Vec::new()).boxed()), (3, vec(cond, 1..=2).boxed())],
    )?;
    let shape = weighted(
        "bentuk",
        vec![
            (4, Just(Shape::List3).boxed()),
            (3, Just(Shape::List4).boxed()),
            (3, Just(Shape::Dict).boxed()),
        ],
    )?;
    if d.fields.is_empty() {
        return Err(PropertyError::Gen(format!("{}: fields kosong", d.doctype)));
    }
    let fields = subsequence(d.fields.clone(), 1..=d.fields.len().min(4)).boxed();
    let order = if d.order.is_empty() {
        any::<bool>().prop_map(|desc| Order::Name { desc }).boxed()
    } else {
        weighted(
            "order",
            vec![
                (
                    15,
                    any::<bool>().prop_map(|desc| Order::Name { desc }).boxed(),
                ),
                (
                    85,
                    (select(d.order.clone()), any::<bool>())
                        .prop_map(|(col, desc)| Order::Col { col, desc })
                        .boxed(),
                ),
            ],
        )?
    };
    let limit = weighted(
        "limit",
        vec![
            (3, Just(None).boxed()),
            (2, Just(Some(0)).boxed()),
            (5, (1u32..=25).prop_map(Some).boxed()),
        ],
    )?;
    let start = weighted(
        "start",
        vec![
            (5, Just(None).boxed()),
            (3, (0u32..=5).prop_map(Some).boxed()),
        ],
    )?;
    Ok((
        conds,
        or_conds,
        shape,
        fields,
        any::<bool>(),
        order,
        limit,
        start,
    )
        .prop_map(
            move |(conds, or_conds, shape, fields, qualify, order, limit, start)| Body {
                dt: i,
                conds,
                shape,
                or_conds,
                fields,
                qualify,
                order,
                limit,
                start,
            },
        )
        .boxed())
}

/// Strategi kasus untuk katalog.
pub fn case_strategy(cat: &Catalog) -> Result<BoxedStrategy<Case>, PropertyError> {
    let users = weighted(
        "users",
        cat.users
            .iter()
            .map(|(u, w)| (*w, Just(u.clone()).boxed()))
            .collect(),
    )?;
    let endpoints = weighted(
        "endpoints",
        cat.endpoints
            .iter()
            .map(|(e, w)| (*w, Just(*e).boxed()))
            .collect(),
    )?;
    let bodies = weighted(
        "doctypes",
        cat.doctypes
            .iter()
            .enumerate()
            .map(|(i, d)| Ok((d.weight, body_strategy(i, d)?)))
            .collect::<Result<Vec<_>, PropertyError>>()?,
    )?;
    Ok((users, endpoints, bodies)
        .prop_map(|(user, endpoint, body)| Case {
            user,
            endpoint,
            body,
        })
        .boxed())
}

fn cond_value(c: &Cond, dt: &str, four: bool) -> Value {
    if four {
        json!([dt, c.field, c.op, c.value])
    } else {
        json!([c.field, c.op, c.value])
    }
}

impl Case {
    pub fn doctype<'a>(&self, cat: &'a Catalog) -> Option<&'a DoctypeCat> {
        cat.doctypes.get(self.body.dt)
    }

    /// Memakai `timespan` (bergantung tanggal hari ini).
    pub fn uses_timespan(&self) -> bool {
        self.body
            .conds
            .iter()
            .chain(&self.body.or_conds)
            .any(|c| c.op == "timespan")
    }

    fn filters(&self, d: &DoctypeCat) -> Value {
        let b = &self.body;
        let dt = d.doctype.as_str();
        let all: Vec<&Cond> = d.restrict.iter().chain(&b.conds).collect();
        let four = b.shape == Shape::List4;
        if self.endpoint == Endpoint::V2Document && !b.or_conds.is_empty() {
            // v2 tidak punya `or_filters`: grup `or` bersarang di-AND (`database/query.py:apply_filters`
            // dengan pemisah "and"/"or" eksplisit), semantiknya sama dengan `or_filters` v1.
            let mut items = Vec::new();
            for c in &all {
                if !items.is_empty() {
                    items.push(json!("and"));
                }
                items.push(cond_value(c, dt, four));
            }
            let group = match b.or_conds.as_slice() {
                [one] => cond_value(one, dt, four),
                many => {
                    let mut g = Vec::new();
                    for c in many {
                        if !g.is_empty() {
                            g.push(json!("or"));
                        }
                        g.push(cond_value(c, dt, four));
                    }
                    Value::Array(g)
                }
            };
            if !items.is_empty() {
                items.push(json!("and"));
            }
            items.push(group);
            return Value::Array(items);
        }
        let distinct = {
            let mut seen = HashSet::new();
            all.iter().all(|c| seen.insert(c.field.as_str()))
        };
        if b.shape == Shape::Dict && distinct {
            let mut m = Map::new();
            for c in &all {
                let shorthand = c.op == "=" && (c.value.is_string() || c.value.is_number());
                m.insert(
                    c.field.clone(),
                    if shorthand {
                        c.value.clone()
                    } else {
                        json!([c.op, c.value])
                    },
                );
            }
            return Value::Object(m);
        }
        Value::Array(all.iter().map(|c| cond_value(c, dt, four)).collect())
    }

    fn or_filters(&self, d: &DoctypeCat) -> Option<Value> {
        let b = &self.body;
        (self.endpoint != Endpoint::V2Document && !b.or_conds.is_empty()).then(|| {
            Value::Array(
                b.or_conds
                    .iter()
                    .map(|c| cond_value(c, &d.doctype, b.shape == Shape::List4))
                    .collect(),
            )
        })
    }

    fn qualified(&self) -> bool {
        self.endpoint == Endpoint::ReportviewGet && self.body.qualify
    }

    fn column(&self, d: &DoctypeCat, f: &str) -> String {
        if self.qualified() && !f.contains('.') {
            format!("`tab{}`.`{f}`", d.doctype)
        } else {
            f.to_owned()
        }
    }

    fn fields_value(&self, d: &DoctypeCat) -> Value {
        let mut out = vec![json!(self.column(d, "name"))];
        out.extend(self.body.fields.iter().map(|f| json!(self.column(d, f))));
        Value::Array(out)
    }

    fn order_by(&self, d: &DoctypeCat) -> String {
        let dir = |desc: bool| if desc { "desc" } else { "asc" };
        match &self.body.order {
            Order::Name { desc } => format!("{} {}", self.column(d, "name"), dir(*desc)),
            Order::Col { col, desc } if col == "name" => {
                format!("{} {}", self.column(d, "name"), dir(*desc))
            }
            Order::Col { col, desc } => format!(
                "{} {}, {} asc",
                self.column(d, col),
                dir(*desc),
                self.column(d, "name")
            ),
        }
    }

    /// Request langkah (JSON skenario) untuk kasus ini.
    pub fn request(&self, cat: &Catalog) -> Result<Value, PropertyError> {
        let d = self
            .doctype(cat)
            .ok_or_else(|| PropertyError::Gen(format!("DocType #{} tidak ada", self.body.dt)))?;
        let dt = d.doctype.as_str();
        let b = &self.body;
        let mut args = Map::new();
        if matches!(
            self.endpoint,
            Endpoint::ClientGetList | Endpoint::ReportviewGet
        ) {
            args.insert("doctype".into(), json!(dt));
        }
        args.insert("fields".into(), self.fields_value(d));
        args.insert("filters".into(), self.filters(d));
        if let Some(or) = self.or_filters(d) {
            args.insert("or_filters".into(), or);
        }
        args.insert("order_by".into(), json!(self.order_by(d)));
        let (start_key, limit_key) = match self.endpoint {
            Endpoint::ClientGetList | Endpoint::ResourceQuery => {
                ("limit_start", "limit_page_length")
            }
            Endpoint::ReportviewGet => ("start", "page_length"),
            Endpoint::V2Document => ("start", "limit"),
        };
        if let Some(s) = b.start {
            args.insert(start_key.into(), json!(s));
        }
        if let Some(l) = b.limit {
            args.insert(limit_key.into(), json!(l));
        }
        let args = escape_template(&Value::Object(args));
        Ok(match self.endpoint {
            Endpoint::ClientGetList => json!({
                "method": "GET",
                "path": "/api/method/frappe.client.get_list",
                "query": args,
            }),
            Endpoint::ReportviewGet => json!({
                "method": "QUERY",
                "path": "/api/method/frappe.desk.reportview.get",
                "form": args,
            }),
            Endpoint::ResourceQuery => json!({
                "method": "QUERY",
                "path": format!("/api/resource/{dt}"),
                "json": args,
            }),
            Endpoint::V2Document => json!({
                "method": "GET",
                "path": format!("/api/v2/document/{dt}"),
                "query": args,
            }),
        })
    }

    /// Langkah skenario (JSON) bernama `name`.
    pub fn step_value(&self, cat: &Catalog, name: &str) -> Result<Value, PropertyError> {
        Ok(json!({
            "name": name,
            "request": self.request(cat)?,
            "expect_same": ["status", "body", "raw"],
        }))
    }

    pub fn summary(&self, cat: &Catalog) -> String {
        let dt = self.doctype(cat).map_or("?", |d| d.doctype.as_str());
        let mut conds: Vec<String> = self
            .body
            .conds
            .iter()
            .map(|c| format!("{} {} {}", c.field, c.op, c.value))
            .collect();
        if !self.body.or_conds.is_empty() {
            conds.push(format!(
                "or({})",
                self.body
                    .or_conds
                    .iter()
                    .map(|c| format!("{} {} {}", c.field, c.op, c.value))
                    .collect::<Vec<_>>()
                    .join(" | ")
            ));
        }
        format!(
            "{} {} {dt} [{}]",
            self.user,
            self.endpoint.label(),
            conds.join("; ")
        )
    }
}

/// Hasil satu kasus.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    /// Sama di kedua sisi.
    Pass,
    /// Oracle bukan 200: kasus tidak sah (status oracle).
    Invalid(u16),
    /// Berbeda (atau sisi B tidak menjawab): baris selisih dan status HTTP bila ada.
    Fail {
        http: Option<(u16, u16)>,
        lines: Vec<String>,
    },
}

/// Penilai kasus: sesi HTTP sungguhan ([`LiveJudge`]) atau tiruan di uji unit.
pub trait Judge {
    fn judge(
        &mut self,
        n: usize,
        case: &Case,
    ) -> impl Future<Output = Result<Outcome, PropertyError>>;
}

/// Penilai lewat runner difftest: satu [`Session`] per user, dibuka saat pertama dipakai.
pub struct LiveJudge<'a> {
    runner: &'a mut Runner,
    cat: &'a Catalog,
    spec: &'a Spec,
    spec_path: PathBuf,
    sessions: HashMap<String, Session>,
}

impl<'a> LiveJudge<'a> {
    pub fn new(runner: &'a mut Runner, cat: &'a Catalog, spec: &'a Spec, spec_path: &Path) -> Self {
        Self {
            runner,
            cat,
            spec,
            spec_path: spec_path.to_owned(),
            sessions: HashMap::new(),
        }
    }

    /// Logout semua sesi.
    pub async fn close(mut self) {
        let sessions: Vec<Session> = self.sessions.drain().map(|(_, s)| s).collect();
        for s in sessions {
            self.runner.close_session(s).await;
        }
    }
}

/// Skenario tanpa langkah untuk sesi user (`name` = `property/<user>`).
fn session_scenario(spec: &Spec, user: &str) -> Scenario {
    Scenario {
        name: format!("{PROPERTY_DIR}/{user}"),
        as_user: Some(user.to_owned()),
        milestone: Some(spec.milestone.clone()),
        description: None,
        headers: spec.headers.clone(),
        vars: IndexMap::new(),
        ts_tolerance: None,
        isolation: None,
        ddl: false,
        volatile: Vec::new(),
        db_diff: None,
        full_dbdiff: None,
        steps: Vec::new(),
    }
}

impl Judge for LiveJudge<'_> {
    async fn judge(&mut self, n: usize, case: &Case) -> Result<Outcome, PropertyError> {
        let step: Step = serde_json::from_value(case.step_value(self.cat, &format!("kasus {n}"))?)
            .map_err(|e| PropertyError::Gen(format!("langkah kasus {n}: {e}")))?;
        if !self.sessions.contains_key(&case.user) {
            let loaded = Loaded {
                path: self.spec_path.clone(),
                rel: format!("{PROPERTY_DIR}/{}", case.user),
                scenario: session_scenario(self.spec, &case.user),
                generated: true,
            };
            let s = self
                .runner
                .open_session(loaded)
                .await
                .map_err(PropertyError::Session)?;
            self.sessions.insert(case.user.clone(), s);
        }
        let Some(session) = self.sessions.get_mut(&case.user) else {
            return Err(PropertyError::Session(format!("sesi {} hilang", case.user)));
        };
        let rep = self.runner.run_session_step(session, n, &step).await;
        Ok(match (rep.http, rep.status) {
            (Some((a, _)), _) if a != 200 => Outcome::Invalid(a),
            (Some(_), StepStatus::Pass) => Outcome::Pass,
            (http, _) => Outcome::Fail {
                http,
                lines: rep.lines,
            },
        })
    }
}

/// Opsi satu run.
#[derive(Debug, Clone)]
pub struct Options {
    /// Jumlah kasus sah yang dikejar.
    pub cases: u32,
    /// Seed hex (dicetak) dan byte-nya.
    pub seed_hex: String,
    pub seed: [u8; 32],
    pub max_shrink_iters: u32,
    /// Lewati `timespan` (di sekitar tengah malam).
    pub skip_timespan: bool,
}

/// Ringkasan run.
#[derive(Debug, Clone, Default)]
pub struct Report {
    pub target: u32,
    pub drawn: u32,
    pub valid: u32,
    pub passed: u32,
    pub failed: u32,
    pub invalid: u32,
    pub skipped: u32,
    pub invalid_status: BTreeMap<u16, u32>,
    /// Ringkasan kasus gagal (tanpa batas cetak).
    pub failures: Vec<String>,
    /// Kelompok kegagalan ([`failure_signature`]) → (jumlah, ringkasan kasus pertama).
    pub groups: IndexMap<String, (u32, String)>,
    /// Skenario YAML hasil shrinking (satu per kelompok, paling banyak [`SHRINK_FAILURES`]).
    pub shrunk: Vec<String>,
}

/// Kelompok kegagalan: status kedua sisi, path selisih pertama tanpa indeks, dan baris `exception` bila ada
/// (mis. `NotImplementedError: Karat M1: operator filter ancestors of`), supaya shrinking dan ringkasan mencakup
/// penyebab yang berbeda, bukan kegagalan sejenis berulang.
pub fn failure_signature(http: Option<(u16, u16)>, lines: &[String]) -> String {
    let first = lines
        .first()
        .and_then(|l| l.split(':').next())
        .and_then(|p| p.split('[').next())
        .unwrap_or_default();
    let exc = lines
        .iter()
        .map(|l| l.trim())
        .find(|l| l.starts_with("body.exception") || l.starts_with("body.exc_type"))
        .unwrap_or_default();
    let http = http.map_or_else(|| "-".to_owned(), |(a, b)| format!("{a}/{b}"));
    format!("{http} {first} {exc}").trim_end().to_owned()
}

impl Report {
    pub fn invalid_ratio(&self) -> f64 {
        let total = self.valid + self.invalid;
        if total == 0 {
            0.0
        } else {
            f64::from(self.invalid) / f64::from(total)
        }
    }

    /// Lulus: tidak ada kasus gagal, jumlah kasus sah tercapai, kasus tidak sah ≤ 20%.
    pub fn ok(&self) -> bool {
        self.failed == 0 && self.valid >= self.target && self.invalid_ratio() <= FAIL_INVALID
    }

    pub fn render(&self, seed_hex: &str) -> String {
        let pct = self.invalid_ratio() * 100.0;
        let mut s = format!(
            "property: {} kasus sah dari target {} (lulus {}, gagal {}), tidak sah {} ({pct:.1}%), dilewati {}; \
             seed {seed_hex}",
            self.valid, self.target, self.passed, self.failed, self.invalid, self.skipped
        );
        if !self.invalid_status.is_empty() {
            let st: Vec<String> = self
                .invalid_status
                .iter()
                .map(|(k, v)| format!("{k}×{v}"))
                .collect();
            s.push_str(&format!("; status oracle tidak sah: {}", st.join(", ")));
        }
        if self.invalid_ratio() > FAIL_INVALID {
            s.push_str(&format!(
                "\nGAGAL: kasus tidak sah > {:.0}% (generator perlu diperbaiki)",
                FAIL_INVALID * 100.0
            ));
        } else if self.invalid_ratio() > WARN_INVALID {
            s.push_str(&format!(
                "\nPERINGATAN: kasus tidak sah > {:.0}%",
                WARN_INVALID * 100.0
            ));
        }
        if self.valid < self.target {
            s.push_str(&format!(
                "\nGAGAL: hanya {} kasus sah dari {} (batas undian tercapai)",
                self.valid, self.target
            ));
        }
        if !self.groups.is_empty() {
            let mut groups: Vec<_> = self.groups.iter().collect();
            groups.sort_by_key(|a| std::cmp::Reverse(a.1.0));
            s.push_str(&format!("\nkelompok kegagalan: {}", groups.len()));
            for (sig, (count, first)) in groups.iter().take(PRINT_GROUPS) {
                s.push_str(&format!("\n  {count}× {sig}\n      contoh {first}"));
            }
        }
        s
    }
}

/// Detik sejak tengah malam Asia/Jakarta (UTC+7, tanpa DST) dekat batas hari.
pub fn near_midnight_jakarta(unix: u64) -> bool {
    let sod = (unix + JAKARTA_OFFSET) % 86_400;
    !(MIDNIGHT_WINDOW..=86_400 - MIDNIGHT_WINDOW).contains(&sod)
}

/// Skenario siap tempel untuk kasus (diperkecil) `case`.
pub fn failure_yaml(
    cat: &Catalog,
    spec: &Spec,
    seed_hex: &str,
    n: usize,
    case: &Case,
    first_line: &str,
) -> Result<String, PropertyError> {
    let name = format!("read/property_{}_{n}", &seed_hex[..seed_hex.len().min(8)]);
    let mut sc = Map::new();
    sc.insert("name".into(), json!(name));
    sc.insert("as".into(), json!(case.user));
    sc.insert("milestone".into(), json!(spec.milestone));
    sc.insert(
        "description".into(),
        json!(format!(
            "Kasus property test (seed {seed_hex}, kasus {n}, diperkecil): {}",
            case.summary(cat)
        )),
    );
    if !spec.headers.is_empty() {
        sc.insert("headers".into(), json!(spec.headers));
    }
    sc.insert(
        "steps".into(),
        json!([case.step_value(cat, &format!("kasus {n}"))?]),
    );
    let header = format!(
        "{GENERATED_MARK}: karat-difftest --property --seed {seed_hex}, kasus {n}; simpan sebagai \
         scenarios/{name}.yaml\nselisih pertama: {first_line}"
    );
    scenario_yaml(&[header.as_str()], &sc).map_err(|e| PropertyError::Gen(e.to_string()))
}

/// Jalankan property test: bangkitkan kasus sampai `opts.cases` kasus sah (batas undian 130%), perkecil
/// kegagalan pertama, cetak lewat `out`.
pub async fn drive<J: Judge>(
    cat: &Catalog,
    spec: &Spec,
    opts: &Options,
    judge: &mut J,
    out: &mut dyn FnMut(&str),
) -> Result<Report, PropertyError> {
    let strategy = case_strategy(cat)?;
    let config = PtConfig {
        cases: opts.cases,
        max_shrink_iters: opts.max_shrink_iters,
        failure_persistence: None,
        ..PtConfig::default()
    };
    let mut runner =
        TestRunner::new_with_rng(config, TestRng::from_seed(RngAlgorithm::ChaCha, &opts.seed));
    let mut rep = Report {
        target: opts.cases,
        ..Report::default()
    };
    let cap = opts.cases.saturating_mul(13) / 10 + 1;
    let hard_cap = opts.cases.saturating_mul(3) + 10;
    let mut n: usize = 0;
    while rep.valid < opts.cases && rep.valid + rep.invalid < cap && rep.drawn < hard_cap {
        let mut tree = strategy
            .new_tree(&mut runner)
            .map_err(|e| PropertyError::Gen(e.to_string()))?;
        rep.drawn += 1;
        n += 1;
        let case = tree.current();
        if opts.skip_timespan && case.uses_timespan() {
            rep.skipped += 1;
            continue;
        }
        match judge.judge(n, &case).await? {
            Outcome::Pass => {
                rep.valid += 1;
                rep.passed += 1;
            }
            Outcome::Invalid(st) => {
                rep.invalid += 1;
                *rep.invalid_status.entry(st).or_default() += 1;
                if rep.invalid as usize <= PRINT_INVALID {
                    out(&format!(
                        "  tidak sah kasus {n} [{st}]: {}",
                        case.summary(cat)
                    ));
                }
            }
            Outcome::Fail { http, lines } => {
                rep.valid += 1;
                rep.failed += 1;
                let http_pair = http;
                let http = http.map(|(a, b)| format!(" [{a}/{b}]")).unwrap_or_default();
                let summary = format!("kasus {n}{http}: {}", case.summary(cat));
                if rep.failures.len() < PRINT_FAILURES {
                    out(&format!("  GAGAL {summary}"));
                    for l in lines.iter().take(6) {
                        out(&format!("        {l}"));
                    }
                }
                let sig = failure_signature(http_pair, &lines);
                let new_group = !rep.groups.contains_key(&sig);
                rep.groups
                    .entry(sig.clone())
                    .or_insert_with(|| (0, summary.clone()))
                    .0 += 1;
                rep.failures.push(summary);
                if new_group && rep.shrunk.len() < SHRINK_FAILURES {
                    let (min, min_lines, steps) =
                        shrink(&mut tree, n, (case.clone(), lines), &sig, opts, judge).await?;
                    let first = min_lines.first().cloned().unwrap_or_default();
                    let yaml = failure_yaml(cat, spec, &opts.seed_hex, n, &min, &first)?;
                    out(&format!(
                        "  kasus {n} diperkecil ({steps} langkah shrink): {}",
                        min.summary(cat)
                    ));
                    out("  --- skenario siap tempel ---");
                    out(yaml.trim_end());
                    out("  --- akhir ---");
                    rep.shrunk.push(yaml);
                }
            }
        }
    }
    Ok(rep)
}

/// Shrinking gaya proptest (`TestRunner::shrink`): sederhanakan selama kasus tetap gagal dengan kelompok yang
/// sama (`sig`), perumit bila tidak. Kasus yang di oracle tidak sah dianggap lulus (bukan kegagalan yang dicari).
async fn shrink<J: Judge, T: ValueTree<Value = Case>>(
    tree: &mut T,
    n: usize,
    (case, lines): (Case, Vec<String>),
    sig: &str,
    opts: &Options,
    judge: &mut J,
) -> Result<(Case, Vec<String>, u32), PropertyError> {
    let mut best = case;
    let mut best_lines = lines;
    let mut iters = 0;
    if !tree.simplify() {
        return Ok((best, best_lines, iters));
    }
    loop {
        if iters >= opts.max_shrink_iters {
            break;
        }
        iters += 1;
        let c = tree.current();
        let failing = if opts.skip_timespan && c.uses_timespan() {
            None
        } else {
            match judge.judge(n, &c).await? {
                Outcome::Fail { http, lines } if failure_signature(http, &lines) == sig => {
                    Some(lines)
                }
                _ => None,
            }
        };
        match failing {
            Some(l) => {
                best = c;
                best_lines = l;
                if !tree.simplify() {
                    break;
                }
            }
            None => {
                if !tree.complicate() {
                    break;
                }
            }
        }
    }
    Ok((best, best_lines, iters))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::scenario::{ValidateCtx, validate};

    pub(crate) fn catalog() -> Catalog {
        let text = |name: &str, pool: &[&str]| FieldCat {
            name: name.into(),
            family: Family::Text,
            pool: pool.iter().map(|s| json!(s)).collect(),
        };
        Catalog {
            users: vec![
                ("Administrator".into(), 6),
                ("user_limited@example.com".into(), 2),
                ("user_perm@example.com".into(), 2),
            ],
            endpoints: vec![
                (Endpoint::ClientGetList, 3),
                (Endpoint::ReportviewGet, 3),
                (Endpoint::ResourceQuery, 2),
                (Endpoint::V2Document, 3),
            ],
            doctypes: vec![
                DoctypeCat {
                    doctype: "KT Simple".into(),
                    weight: 3,
                    restrict: Some(Cond {
                        field: "name".into(),
                        op: "like",
                        value: json!("kt-%"),
                    }),
                    filter: vec![
                        text("title", &["Alpha", "O'Brien", "x${y}", "日本語"]),
                        FieldCat {
                            name: "qty".into(),
                            family: Family::Int,
                            pool: vec![json!(-5), json!(0), json!(42)],
                        },
                        FieldCat {
                            name: "rate".into(),
                            family: Family::Float,
                            pool: vec![json!(0.5), json!(1234567.123456789)],
                        },
                        FieldCat {
                            name: "posting_date".into(),
                            family: Family::Date,
                            pool: vec![json!("2024-02-29")],
                        },
                    ],
                    fields: vec!["title".into(), "qty".into(), "rate".into()],
                    order: vec!["qty".into(), "title".into()],
                },
                DoctypeCat {
                    doctype: "KT Tree".into(),
                    weight: 1,
                    restrict: None,
                    filter: vec![FieldCat {
                        name: "name".into(),
                        family: Family::Tree,
                        pool: vec![json!("tree-a"), json!("tree-root")],
                    }],
                    fields: vec!["lft".into()],
                    order: Vec::new(),
                },
            ],
        }
    }

    fn spec() -> Spec {
        serde_yaml_ng::from_str(
            r#"
seed: "6b61726174"
headers: { Accept: application/json }
users: { Administrator: 6, user_limited@example.com: 2, user_perm@example.com: 2 }
endpoints: { client_get_list: 3, reportview_get: 3, resource_query: 2, v2_document: 3 }
doctypes:
  - { doctype: KT Simple, restrict: [name, like, "kt-%"], filter: [title], fields: [title, simple.title], order: [title] }
"#,
        )
        .unwrap()
    }

    fn cases(cat: &Catalog, seed: &str, n: usize) -> Vec<Case> {
        let s = case_strategy(cat).unwrap();
        let (_, bytes) = parse_seed(seed).unwrap();
        let mut r = TestRunner::new_with_rng(
            PtConfig::default(),
            TestRng::from_seed(RngAlgorithm::ChaCha, &bytes),
        );
        (0..n)
            .map(|_| s.new_tree(&mut r).unwrap().current())
            .collect()
    }

    #[test]
    fn seed_parsing() {
        let (hex, b) = parse_seed("6B61").unwrap();
        assert_eq!(hex, "6b61");
        assert_eq!(&b[..3], &[0x6b, 0x61, 0]);
        let (_, b) = parse_seed("abc").unwrap();
        assert_eq!(&b[..2], &[0xab, 0xc0]);
        assert!(parse_seed("").is_err());
        assert!(parse_seed("xyz").is_err());
        assert!(parse_seed(&"a".repeat(65)).is_err());
        let (hex, _) = parse_seed("random").unwrap();
        assert!(hex.bytes().all(|b| b.is_ascii_hexdigit()));
    }

    #[test]
    fn spec_file_in_repo_is_valid() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../scenarios")
            .join(PROPERTY_DIR)
            .join(SPEC_FILE);
        let spec = Spec::load(&path).unwrap();
        assert_eq!(spec.problems(), Vec::<String>::new());
        assert_eq!(spec.milestone, "M2");
        assert_eq!(spec.endpoints.len(), 4);
        assert_eq!(spec.users.len(), 3);
    }

    #[test]
    fn spec_problems_are_reported() {
        let mut s = spec();
        assert!(s.problems().is_empty(), "{:?}", s.problems());
        s.users.insert("x@example.com".into(), 1);
        s.doctypes[0].restrict = Some(("name".into(), "in".into(), "a".into()));
        s.doctypes[0].fields.push("name".into());
        s.seed = "zz".into();
        let p = s.problems();
        assert_eq!(p.len(), 4, "{p:?}");
    }

    #[test]
    fn generation_is_deterministic_per_seed() {
        let cat = catalog();
        let a = cases(&cat, "6b61726174", 60);
        let b = cases(&cat, "6b61726174", 60);
        assert_eq!(a, b);
        let c = cases(&cat, "1234", 60);
        assert_ne!(a, c);
    }

    #[test]
    fn requests_are_valid_steps() {
        let cat = catalog();
        let spec = spec();
        let mut seen = HashSet::new();
        for (i, case) in cases(&cat, "6b61726174", 300).iter().enumerate() {
            seen.insert(case.endpoint);
            let v = case.step_value(&cat, &format!("kasus {i}")).unwrap();
            let step: Step = serde_json::from_value(v.clone()).unwrap();
            let req = &step.request;
            let args = req
                .query
                .as_ref()
                .or(req.form.as_ref())
                .or(req.json.as_ref())
                .unwrap();
            // `name` selalu kolom pertama, `order_by` selalu diakhiri name (deterministik).
            let f0 = args["fields"][0].as_str().unwrap();
            assert!(f0 == "name" || f0 == "`tabKT Simple`.`name`" || f0 == "`tabKT Tree`.`name`");
            let ob = args["order_by"].as_str().unwrap();
            assert!(ob.contains("name"), "{ob}");
            // Pembatas selalu filter pertama.
            if case.body.dt == 0 {
                let f = &args["filters"];
                let first = f
                    .as_array()
                    .map(|a| a[0].clone())
                    .or_else(|| f.get("name").cloned())
                    .unwrap();
                assert!(first.to_string().contains("kt-%"), "{f}");
            }
            match case.endpoint {
                Endpoint::V2Document => {
                    assert!(args.get("or_filters").is_none());
                    assert!(req.path.starts_with("/api/v2/document/"));
                }
                Endpoint::ResourceQuery => assert!(req.json.is_some()),
                Endpoint::ReportviewGet => assert_eq!(req.method, "QUERY"),
                Endpoint::ClientGetList => {
                    assert_eq!(args["doctype"], json!(cat.doctypes[case.body.dt].doctype));
                }
            }
            // `${` di nilai tidak pernah menjadi variabel template.
            assert!(!v.to_string().contains("\"x${y}\""), "{v}");
            // YAML siap tempel valid dan bolak-balik.
            let yaml = failure_yaml(&cat, &spec, "6b61726174", i, case, "x").unwrap();
            let sc: Scenario = serde_yaml_ng::from_str(&yaml).unwrap();
            let l = Loaded {
                path: PathBuf::from(format!("{}.yaml", sc.name)),
                rel: sc.name.clone(),
                scenario: sc,
                generated: true,
            };
            assert_eq!(
                validate(&[l], &ValidateCtx::default()),
                Vec::<String>::new()
            );
        }
        assert_eq!(seen.len(), 4);
    }

    #[test]
    fn v2_or_filters_become_nested_group() {
        let cat = catalog();
        let c = |f: &str, op: &'static str, v: Value| Cond {
            field: f.into(),
            op,
            value: v,
        };
        let case = Case {
            user: "Administrator".into(),
            endpoint: Endpoint::V2Document,
            body: Body {
                dt: 0,
                conds: vec![c("qty", ">", json!(1))],
                shape: Shape::Dict,
                or_conds: vec![c("title", "=", json!("Alpha")), c("qty", "<", json!(0))],
                fields: vec!["title".into()],
                qualify: true,
                order: Order::Col {
                    col: "qty".into(),
                    desc: true,
                },
                limit: Some(0),
                start: Some(2),
            },
        };
        let r = case.request(&cat).unwrap();
        assert_eq!(
            r["query"]["filters"],
            json!([
                ["name", "like", "kt-%"],
                "and",
                ["qty", ">", 1],
                "and",
                [["title", "=", "Alpha"], "or", ["qty", "<", 0]]
            ])
        );
        assert_eq!(r["query"]["order_by"], json!("qty desc, name asc"));
        assert_eq!(r["query"]["fields"], json!(["name", "title"]));
        assert_eq!(r["query"]["limit"], json!(0));
        assert_eq!(r["query"]["start"], json!(2));
        // Endpoint lain: dict + or_filters; reportview memakai kolom gaya Desk.
        let mut rv = case.clone();
        rv.endpoint = Endpoint::ReportviewGet;
        let r = rv.request(&cat).unwrap();
        assert_eq!(
            r["form"]["filters"],
            json!({"name": ["like", "kt-%"], "qty": [">", 1]})
        );
        assert_eq!(
            r["form"]["or_filters"],
            json!([["title", "=", "Alpha"], ["qty", "<", 0]])
        );
        assert_eq!(
            r["form"]["order_by"],
            json!("`tabKT Simple`.`qty` desc, `tabKT Simple`.`name` asc")
        );
        assert_eq!(r["form"]["page_length"], json!(0));
        // Dict dengan field ganda kembali ke list.
        let mut dup = rv.clone();
        dup.body.conds.push(c("name", "!=", json!("kt-1")));
        let r = dup.request(&cat).unwrap();
        assert!(r["form"]["filters"].is_array());
    }

    /// Penilai tiruan: gagal bila ada kondisi `between`; oracle tidak sah untuk `timespan`.
    struct FakeJudge {
        calls: usize,
    }

    impl Judge for FakeJudge {
        async fn judge(&mut self, _n: usize, case: &Case) -> Result<Outcome, PropertyError> {
            self.calls += 1;
            let conds = case.body.conds.iter().chain(&case.body.or_conds);
            Ok(if case.uses_timespan() {
                Outcome::Invalid(417)
            } else if conds.clone().any(|c| c.op == "between") {
                Outcome::Fail {
                    http: Some((200, 200)),
                    lines: vec!["body: beda".into()],
                }
            } else {
                Outcome::Pass
            })
        }
    }

    fn opts(cases: u32) -> Options {
        let (seed_hex, seed) = parse_seed("6b61726174").unwrap();
        Options {
            cases,
            seed_hex,
            seed,
            max_shrink_iters: 256,
            skip_timespan: false,
        }
    }

    #[tokio::test]
    async fn drive_counts_and_shrinks() {
        let cat = catalog();
        let spec = spec();
        let mut judge = FakeJudge { calls: 0 };
        let mut lines = Vec::new();
        let rep = drive(&cat, &spec, &opts(200), &mut judge, &mut |l| {
            lines.push(l.to_owned())
        })
        .await
        .unwrap();
        assert_eq!(rep.valid, 200);
        assert!(rep.failed > 0);
        assert!(rep.invalid > 0);
        assert!(!rep.ok());
        assert!(rep.shrunk.len() <= SHRINK_FAILURES && !rep.shrunk.is_empty());
        // Hasil shrinking: satu kondisi `between` saja, tanpa or_filters.
        let sc: Scenario = serde_yaml_ng::from_str(&rep.shrunk[0]).unwrap();
        let req = &sc.steps[0].request;
        let args = req
            .query
            .as_ref()
            .or(req.form.as_ref())
            .or(req.json.as_ref())
            .unwrap();
        let text = args["filters"].to_string()
            + &args
                .get("or_filters")
                .map(|v| v.to_string())
                .unwrap_or_default();
        assert_eq!(text.matches("between").count(), 1, "{text}");
        assert!(lines.iter().any(|l| l.contains("skenario siap tempel")));
        assert!(rep.render("6b61726174").contains("seed 6b61726174"));
    }

    #[tokio::test]
    async fn skip_timespan_near_midnight() {
        let cat = catalog();
        let spec = spec();
        let mut judge = FakeJudge { calls: 0 };
        let mut o = opts(100);
        o.skip_timespan = true;
        let rep = drive(&cat, &spec, &o, &mut judge, &mut |_| {})
            .await
            .unwrap();
        assert_eq!(rep.invalid, 0);
        assert!(rep.skipped > 0);
        assert_eq!(rep.valid, 100);
    }

    #[test]
    fn failure_signature_groups_by_cause() {
        let l = |xs: &[&str]| xs.iter().map(|x| (*x).to_owned()).collect::<Vec<_>>();
        let a = failure_signature(
            Some((200, 501)),
            &l(&[
                "status: oracle=200 karat=501",
                "body.message: hanya di oracle = []",
                "body.exception: hanya di karat = \"NotImplementedError: Karat M1: operator filter ancestors of\"",
            ]),
        );
        assert_eq!(
            a,
            "200/501 status body.exception: hanya di karat = \"NotImplementedError: Karat M1: operator filter ancestors of\""
        );
        let v1 = failure_signature(
            Some((200, 200)),
            &l(&["body.message[3].rate: oracle=1.5 karat=1.0"]),
        );
        let v2 = failure_signature(
            Some((200, 200)),
            &l(&["body.message[7].rate: oracle=2 karat=3"]),
        );
        assert_eq!(v1, v2);
        assert_eq!(v1, "200/200 body.message");
        assert_eq!(failure_signature(None, &[]), "-");
    }

    #[test]
    fn report_thresholds() {
        let mut r = Report {
            target: 100,
            valid: 100,
            passed: 100,
            invalid: 4,
            ..Report::default()
        };
        assert!(r.ok());
        assert!(!r.render("x").contains("PERINGATAN"));
        r.invalid = 10;
        assert!(r.ok());
        assert!(r.render("x").contains("PERINGATAN"));
        r.invalid = 30;
        assert!(!r.ok());
        assert!(r.render("x").contains("GAGAL"));
        r.invalid = 0;
        r.valid = 90;
        assert!(!r.ok());
    }

    #[test]
    fn midnight_window() {
        // 2026-12-08 17:00:00 UTC = 00:00 Jakarta.
        let midnight = 1_796_749_200;
        assert!(near_midnight_jakarta(midnight));
        assert!(near_midnight_jakarta(midnight - 60));
        assert!(near_midnight_jakarta(midnight + 60));
        assert!(!near_midnight_jakarta(midnight + 3600));
    }

    #[test]
    fn family_values_from_db_text() {
        assert_eq!(Family::Int.value_of("42"), Some(json!(42)));
        assert_eq!(
            Family::Float.value_of("1000.500000000"),
            Some(json!(1000.5))
        );
        assert_eq!(Family::Float.value_of("0.000000001"), Some(json!(1e-9)));
        assert_eq!(Family::Text.value_of("x"), Some(json!("x")));
        assert_eq!(Family::Int.value_of("x"), None);
        assert_eq!(Family::of_fieldtype("Currency", false), Family::Float);
        assert_eq!(Family::of_fieldtype("Check", false), Family::Int);
        assert_eq!(Family::of_fieldtype("Link", true), Family::Tree);
        assert_eq!(Family::of_fieldtype("Link", false), Family::Text);
        assert_eq!(standard_fieldtype("creation"), Some("Datetime"));
    }
}
