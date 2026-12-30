//! dbdiff (H6) and table reset from the pristine DB (H8), stage S4 (docs/m3/plan.md M3-D13, docs/m3/suite.md
//! 2.3–2.4).
//!
//! **Scenario dbdiff.** After the setup login, each side takes the checksum of all tables (`CHECKSUM TABLE`,
//!  including `SEQUENCE` objects) and then opens a read-only `WITH CONSISTENT SNAPSHOT` transaction ([`Snapshot`]).
//!  After the last step, the teardown logout, and an idle oracle job queue, the checksums are taken again. For
//!  every table whose checksum changed, the "before" content is read from the InnoDB snapshot (MVCC) and the
//!  "after" content from a normal connection; the difference is a multiset of rows that disappeared (`removed`) and
//!  that appeared (`added`) ([`Delta`]). Sequence rows (non-transactional) are read before the snapshot is opened.
//!  With a difference per side (not the full table content), dbdiff is also meaningful against an oracle that was
//!  not restored, and a difference points to the scenario that made it. Limit: writes by other clients on the live
//!  oracle during the scenario are visible too.
//!
//! Both differences are then normalized like a `db_check` dump ([`compare`]): Fernet decryption, the rules of
//! `scenarios/write/dbdiff.yaml` ([`Config`]), H1 order (`db::finish`), side masks, `volatile`, and paired tokens
//! (`normalize_pair`). To pass, the set of changed tables and their content must be equal.
//!
//! **Full dbdiff** ([`full`]): after the suite, all tables whose checksums differ between the two DBs are dumped in
//!  full and compared with the same rules (`karat-difftest dbdiff`).
//!
//! **Schema-aware reset** ([`reset_db`], M5 S2: customize.md H-C1, ci.md 7.2 O1): [`plan_reset`] (a pure function)
//!  compares the checksum and schema fingerprint ([`crate::schema::SchemaDump`]) of every table of the target DB
//!  with the pristine DB on the same MariaDB server. Tables with different content are emptied and filled with
//!  `INSERT … SELECT` from pristine in one transaction; tables with a different schema (DDL) are rebuilt with
//!  `DROP` + `CREATE TABLE … LIKE` + `INSERT … SELECT`; sequences with `ALTER SEQUENCE … RESTART WITH` (`SETVAL`
//!  cannot go down); `tab*` tables and `*_id_seq` sequences outside pristine (DocTypes created during a scenario,
//!  M6 V8) are DROPped; other tables outside pristine, missing tables, and non-table objects fail (the caller falls
//!  back to a full restore). Afterwards the checksum and fingerprint of every table must equal pristine. The caller
//!  (the runner) clears the side's cache: oracle `FLUSHALL` of `redis-cache`
//!  ([`crate::oracle_jobs::flush_oracle_cache`]), Karat prefix `<db>|*` +
//!  `PUBLISH <db>|karat:invalidate {"kind":"all"}` ([`flush_karat_redis`], `karat-core/src/cache.rs`).

use crate::db::{self, DbError, DumpRow};
use crate::diff::{Labels, diff_opt, drift};
use crate::normalize::{SideNorm, apply_volatile, mask_plain, normalize_pair};
use crate::scenario::SeedRow;
use crate::schema::SchemaDump;
use indexmap::IndexMap;
use regex::Regex;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sqlx::mysql::{MySqlConnectOptions, MySqlConnection};
use sqlx::{Connection as _, Row};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;

/// Path of the dbdiff rules relative to the scenario directory (not a scenario: the scenario loader skips it).
pub const CONFIG_FILE: &str = "write/dbdiff.yaml";

/// Replacement for values masked by the rules `mask_columns`/`mask_patterns`.
pub const MASK: &str = "<MASK>";

/// Rules of `scenarios/write/dbdiff.yaml`: per table, the columns that are dropped or masked, and their reference.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    #[serde(default)]
    pub tables: IndexMap<String, TableRule>,
}

/// Rule of one table. Every rule needs `reason` or `deviation` (M3-D13: an exception refers to a DEV or a
/// decision).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TableRule {
    /// The table is not compared at all (and is not part of the set of changed tables).
    #[serde(default)]
    pub exclude: bool,
    /// Columns dropped from both sides.
    #[serde(default)]
    pub exclude_columns: Vec<String>,
    /// Non-NULL values are replaced by [`MASK`] (whether there is a value is still compared).
    #[serde(default)]
    pub mask_columns: Vec<String>,
    /// Quoted-printable content: soft line breaks (`=\r\n`) are removed before `mask_patterns`. Their position follows
    /// the length of the host, which differs between the sides. Only the column [`SOFT_BREAK_COLUMN`].
    #[serde(default)]
    pub join_soft_breaks: Vec<String>,
    /// Regex matches in the column are replaced by [`MASK`].
    #[serde(default)]
    pub mask_patterns: IndexMap<String, Vec<String>>,
    /// Fernet tokens (`gAAAAA…`) in this column are decrypted with the shared `encryption_key` (M3-D17, H7).
    #[serde(default)]
    pub decrypt: Vec<String>,
    /// Literal Fernet tokens that were deliberately made with another key (fixture v5 `KT Types` `kt5-badtoken`,
    /// `oracle/apps/karat_fixtures/karat_fixtures/seed.py:BADTOKEN`; `utils/password.py:decrypt` -> 417 on both sides).
    /// A token that is exactly one of these values is not decrypted and is compared literally with the other side;
    /// other tokens that fail are still reported, and a listed token that turns out to be decryptable is reported as a
    /// stale rule (G1 M5). Requires `decrypt`.
    #[serde(default)]
    pub decrypt_invalid: Vec<String>,
    /// Lists that come from a Python `set` upstream are compared without order ([`sort_change_sets`]). Only the column
    /// [`CHANGE_SET_COLUMN`].
    #[serde(default)]
    pub unordered_sets: Vec<String>,
    /// Columns of child rows whose row order comes from a Python `set` upstream are compared as a multiset per
    /// `parent` ([`sort_child_values`]). Only the tables and column lists in [`CHILD_SET_COLUMNS`].
    #[serde(default)]
    pub unordered_children: Vec<String>,
    /// Rule that only applies in the full dbdiff (K14, only `tabSessions`; [`FullRule`]).
    #[serde(default)]
    pub full: Option<FullRule>,
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(default)]
    pub deviation: Option<String>,
}

/// The only table and column that may use [`TableRule::unordered_sets`].
pub const CHANGE_SET_COLUMN: (&str, &str) = ("tabPermission Log", "changes");

/// The only table and column that may use [`TableRule::join_soft_breaks`].
pub const SOFT_BREAK_COLUMN: (&str, &str) = ("tabEmail Queue", "message");

/// Tables and column lists that may use [`TableRule::unordered_children`] (K-M6-78, K-M6-88, K-M6-123). The list in
/// the rules file must be exactly the same; other tables need a new decision.
pub const CHILD_SET_COLUMNS: &[(&str, &[&str])] = &[
    ("tabWorkflow Action Permitted Role", &["role"]),
    (
        "tabEmail Queue Recipient",
        &["recipient", "status", "error"],
    ),
    (
        "tabCommunication Link",
        &["link_doctype", "link_name", "link_title"],
    ),
];

/// Tables that may use [`TableRule::full`] (orchestrator decision K14: only `tabSessions`).
pub const FULL_RULE_TABLES: &[&str] = &["tabSessions"];

/// Rule of the full dbdiff (K14, docs/m3/handoff-keputusan.md). `karat-difftest dbdiff` runs as a separate process
/// without the scenario cookies, so the runner's side masks (`<SID>`, `<SID_HASH>`, `<CLIENT_IP>` from
/// `tabUser.last_ip` after the setup login) are not available for sessions that remain at the end of the suite.
/// Equivalent to the scenario masks, only for `tabSessions`: other columns and the number of rows are still
/// compared.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FullRule {
    /// Column that is random per side → `<PREFIXn>`, numbered per side by row order (equal value → equal number). The
    /// column does not take part in the row order (`db::finish_neutral`), e.g. `{ sid: SID }`.
    #[serde(default)]
    pub number_columns: IndexMap<String, String>,
    /// Non-empty string key in a JSON text column → `<PLACEHOLDER>`, e.g. `{ sessiondata: { session_ip: CLIENT_IP } }`.
    /// Only its value is replaced; other keys, the text format, `null`, and empty strings are still compared.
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
    /// Load `<root>/write/dbdiff.yaml`; a missing file = no rules.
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

    /// Schema problems (for `--check`): table/column names, regexes, the required reference, DEV registered and not
    /// revoked.
    pub fn problems(&self, deviations_doc: Option<&str>) -> Vec<String> {
        let mut errs = Vec::new();
        for (table, r) in &self.tables {
            let at = format!("{CONFIG_FILE}: {table}");
            if !valid_ident(table) {
                errs.push(format!("{at}: invalid table name"));
            }
            let reason = r.reason.as_deref().filter(|s| !s.trim().is_empty());
            if reason.is_none() && r.deviation.is_none() {
                errs.push(format!("{at}: requires reason (not empty) or deviation"));
            }
            if let Some(dev) = &r.deviation {
                check_dev(&at, dev, deviations_doc, &mut errs);
            }
            let has_rule = r.exclude
                || !r.exclude_columns.is_empty()
                || !r.mask_columns.is_empty()
                || !r.join_soft_breaks.is_empty()
                || !r.mask_patterns.is_empty()
                || !r.decrypt.is_empty()
                || !r.unordered_sets.is_empty()
                || !r.unordered_children.is_empty()
                || r.full.as_ref().is_some_and(|f| !f.is_empty());
            if !has_rule {
                errs.push(format!("{at}: no rule (exclude, exclude_columns, mask_columns, join_soft_breaks, mask_patterns, decrypt, unordered_sets, unordered_children, full)"));
            }
            for c in &r.unordered_sets {
                if (table.as_str(), c.as_str()) != CHANGE_SET_COLUMN {
                    errs.push(format!(
                        "{at}: unordered_sets `{c}` is only for {}.{}",
                        CHANGE_SET_COLUMN.0, CHANGE_SET_COLUMN.1
                    ));
                }
            }
            if !r.unordered_children.is_empty() {
                child_set_problems(&at, table, &r.unordered_children, &mut errs);
            }
            for c in &r.join_soft_breaks {
                if (table.as_str(), c.as_str()) != SOFT_BREAK_COLUMN {
                    errs.push(format!(
                        "{at}: join_soft_breaks `{c}` is only for {}.{}",
                        SOFT_BREAK_COLUMN.0, SOFT_BREAK_COLUMN.1
                    ));
                }
            }
            if let Some(f) = &r.full {
                full_rule_problems(&at, table, f, &mut errs);
            }
            if !r.decrypt_invalid.is_empty() && r.decrypt.is_empty() {
                errs.push(format!("{at}: decrypt_invalid without decrypt"));
            }
            for t in &r.decrypt_invalid {
                if !t.starts_with("gAAAAA") || t.trim() != t {
                    errs.push(format!(
                        "{at}: decrypt_invalid `{t}` is not a Fernet token (gAAAAA…)"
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
                    errs.push(format!("{at}: invalid column name `{c}`"));
                }
            }
            for (col, pats) in &r.mask_patterns {
                if pats.is_empty() {
                    errs.push(format!(
                        "{at}: mask_patterns.{col} is empty (use mask_columns)"
                    ));
                }
                for p in pats {
                    match Regex::new(p) {
                        Err(e) => errs.push(format!("{at}: mask_patterns.{col} `{p}`: {e}")),
                        Ok(re) if re.is_match("") => {
                            errs.push(format!(
                                "{at}: mask_patterns.{col} `{p}` matches the empty string"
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

/// `unordered_children` only for tables in [`CHILD_SET_COLUMNS`], with exactly the same column list.
fn child_set_problems(at: &str, table: &str, columns: &[String], errs: &mut Vec<String>) {
    let allowed = CHILD_SET_COLUMNS.iter().find(|(t, _)| *t == table);
    let allowed = allowed.map_or(&[][..], |(_, columns)| columns);
    let before = errs.len();
    for c in columns.iter().filter(|c| !allowed.contains(&c.as_str())) {
        let tables: Vec<&str> = CHILD_SET_COLUMNS.iter().map(|(t, _)| *t).collect();
        errs.push(format!(
            "{at}: unordered_children `{c}` is only for the columns listed in {}",
            tables.join(", ")
        ));
    }
    if errs.len() == before && columns != allowed {
        errs.push(format!(
            "{at}: unordered_children must be [{}]",
            allowed.join(", ")
        ));
    }
}

/// Validation of [`FullRule`]: only tables in [`FULL_RULE_TABLES`], not empty, valid column/key/placeholder names.
fn full_rule_problems(at: &str, table: &str, f: &FullRule, errs: &mut Vec<String>) {
    if !FULL_RULE_TABLES.contains(&table) {
        errs.push(format!(
            "{at}: full rule (K14) is only for {}",
            FULL_RULE_TABLES.join(", ")
        ));
    }
    if f.is_empty() {
        errs.push(format!(
            "{at}: full without a rule (number_columns, json_keys)"
        ));
    }
    for (col, ph) in &f.number_columns {
        if !valid_ident(col) {
            errs.push(format!("{at}: invalid full.number_columns `{col}`"));
        }
        if !valid_placeholder(ph) {
            errs.push(format!(
                "{at}: full.number_columns.{col} `{ph}` is not a placeholder name (A-Z, _)"
            ));
        }
    }
    for (col, keys) in &f.json_keys {
        if !valid_ident(col) {
            errs.push(format!("{at}: invalid full.json_keys `{col}`"));
        }
        if keys.is_empty() {
            errs.push(format!("{at}: full.json_keys.{col} is empty"));
        }
        for (k, ph) in keys {
            if k.is_empty() || k.contains(['"', '\\']) {
                errs.push(format!("{at}: full.json_keys.{col} key `{k}` is invalid"));
            }
            if !valid_placeholder(ph) {
                errs.push(format!(
                    "{at}: full.json_keys.{col}.{k} `{ph}` is not a placeholder name (A-Z, _)"
                ));
            }
        }
    }
}

/// A `DEV-n` reference in a rule: format, present in the table of `docs/deviations.md`, not revoked (the same as
/// `--check` of scenarios).
fn check_dev(at: &str, dev: &str, doc: Option<&str>, errs: &mut Vec<String>) {
    let valid = dev
        .strip_prefix("DEV-")
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    if !valid {
        errs.push(format!(
            "{at}: deviation `{dev}` is invalid (format DEV-<n>)"
        ));
        return;
    }
    let Some(doc) = doc else {
        return;
    };
    let cell = format!("| {dev} |");
    match doc.lines().find(|l| l.trim_start().starts_with(&cell)) {
        None => errs.push(format!(
            "{at}: deviation `{dev}` not found in docs/deviations.md"
        )),
        Some(row) if row.to_lowercase().contains("dicabut") => {
            errs.push(format!(
                "{at}: deviation `{dev}` is already revoked in docs/deviations.md"
            ));
        }
        Some(_) => {}
    }
}

// --- Checksum -----------------------------------------------------------------------------------------------------

/// Checksums of all tables of one DB: `BASE TABLE` and `SEQUENCE` (`CHECKSUM TABLE`, content only, independent of
/// the physical order; suite.md 3.2). `None` = the server gives no checksum.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Checksums {
    pub tables: BTreeMap<String, Option<i64>>,
    /// Names of `SEQUENCE` objects (a subset of `tables`).
    pub sequences: BTreeSet<String>,
}

impl Checksums {
    /// Tables whose checksum differs in `other`, or that exist on only one side.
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

/// Checksums of all tables in `schema` (`None` = `DATABASE()` of the connection).
pub async fn checksum_all(
    conn: &mut MySqlConnection,
    schema: Option<&str>,
) -> Result<Checksums, DbError> {
    let schema = match schema {
        Some(s) => s.to_owned(),
        None => sqlx::query_scalar::<_, Option<String>>("SELECT DATABASE()")
            .fetch_one(&mut *conn)
            .await?
            .ok_or_else(|| DbError::NoTable("(connection without a database)".into()))?,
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

// --- scenario dbdiff
//  ---------------------------------------------------------------------------------------------

/// How the scenario dbdiff treats non-transactional tables (MyISAM, Aria; W4, ci.md 2.4/7.6): `DIFFTEST_MYISAM`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MyisamMode {
    /// The way back (`DIFFTEST_MYISAM=report`, default until M5 S9): the difference of non-transactional tables is
    /// computed correctly but only reported ([`Delta::report`], [`compare_report`]; the runner/CI S3 writes the line
    /// `difftest:myisam report`), it does not fail the run.
    Report,
    /// Default since M5 S9 (W4 reversed after the Error Log rule of S9, M5-D3, G2 at the latest): the difference is
    /// part of [`Delta::tables`] and [`compare`] (gated).
    #[default]
    Gate,
}

impl MyisamMode {
    /// `DIFFTEST_MYISAM` (`gate`/empty = [`MyisamMode::Gate`], `report`); any other value is an error.
    pub fn from_env() -> Result<MyisamMode, DbError> {
        Self::parse(std::env::var("DIFFTEST_MYISAM").ok().as_deref())
    }

    /// Mode name as in the value of `DIFFTEST_MYISAM` (`gate`/`report`): the summary key `myisam_mode` and the text of
    /// the line `difftest:myisam` (handoff-wave2 section 9 item 6, G2-fix-c).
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
                msg: format!("unknown value `{other}` (report, gate)"),
            }),
        }
    }
}

/// The "before" state of one side: checksums, rows of sequences and non-transactional tables, and a connection with
/// a consistent snapshot transaction.
pub struct Snapshot {
    conn: MySqlConnection,
    before: Checksums,
    /// The "before" content that is read in `begin`, outside the snapshot transaction: sequences (non-transactional)
    /// and base tables with an engine other than InnoDB (W4: `START TRANSACTION WITH CONSISTENT SNAPSHOT` does not
    /// apply to MyISAM, so even when read from the snapshot their content is "after", ci.md 3.6).
    pre_rows: BTreeMap<String, Vec<DumpRow>>,
    /// Non-transactional base tables (a subset of `pre_rows`).
    non_tx: BTreeSet<String>,
    mode: MyisamMode,
}

impl Snapshot {
    /// Initial checksums, rows of sequences and non-transactional tables, then
    /// `START TRANSACTION WITH CONSISTENT SNAPSHOT, READ ONLY`. The mode for non-transactional tables comes from
    /// `DIFFTEST_MYISAM` ([`MyisamMode::from_env`]).
    pub async fn begin(opts: &MySqlConnectOptions) -> Result<Self, DbError> {
        Self::begin_with(opts, MyisamMode::from_env()?).await
    }

    /// [`Snapshot::begin`] with an explicit mode.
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

    /// Non-transactional tables whose content is read in `begin`.
    pub fn non_transactional(&self) -> &BTreeSet<String> {
        &self.non_tx
    }

    /// Difference from "before" → the current state in `after` (an autocommit connection to the same DB). The snapshot
    /// is closed. Non-transactional tables go into [`Delta::tables`] (mode `Gate`) or [`Delta::report`] (mode
    /// `Report`).
    pub async fn finish(mut self, after: &mut MySqlConnection) -> Result<Delta, DbError> {
        let now = checksum_all(after, None).await?;
        let mut delta = Delta {
            lifecycle: table_lifecycle(&self.before, &now),
            ..Delta::default()
        };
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

/// Difference of the DB content of one side during one scenario, per table whose checksum changed.
#[derive(Debug, Clone, Default)]
pub struct Delta {
    pub tables: BTreeMap<String, TableDelta>,
    /// Non-transactional tables in mode [`MyisamMode::Report`]: the difference is correct but only reported
    /// ([`compare_report`]), it is not part of [`compare`].
    pub report: BTreeMap<String, TableDelta>,
    /// Tables and sequences that were created or disappeared during the scenario (`new tabX`, `missing tabY`). Compared
    /// on their own: a new table without rows has an empty content difference, so [`compare`] does not see it in
    /// [`Delta::tables`].
    pub lifecycle: BTreeSet<String>,
}

/// Tables that only exist after (`new`) or only before (`missing`) the scenario.
pub(crate) fn table_lifecycle(before: &Checksums, now: &Checksums) -> BTreeSet<String> {
    let only = |a: &Checksums, b: &Checksums, what: &str| {
        a.tables
            .keys()
            .filter(|t| !b.tables.contains_key(*t))
            .map(|t| format!("{what} {t}"))
            .collect::<Vec<_>>()
    };
    let mut out: BTreeSet<String> = only(now, before, "new").into_iter().collect();
    out.extend(only(before, now, "missing"));
    out
}

/// Multiset of rows that disappeared and appeared (a changed row = one `removed` + one `added`).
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

/// Compare the differences of both sides; returns report lines (empty = pass). `norms` = the mask/token state of
/// the sides (copies from the runner; new placeholders are added here, for the report legend), `key` =
/// `encryption_key` for the `decrypt` rule, `tol` = the limit on timestamp drift in seconds ([`compare_paired`]).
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
                "dbdiff: tables changed only in {label}: {}",
                only.join(", ")
            ));
        }
    }
    let born = |d: &Delta| -> BTreeSet<String> {
        d.lifecycle
            .iter()
            .filter(|e| !e.split_once(' ').is_some_and(|(_, t)| cfg.excluded(t)))
            .cloned()
            .collect()
    };
    let (la, lb) = (born(deltas[0]), born(deltas[1]));
    for (label, mine, other) in [(labels.a, &la, &lb), (labels.b, &lb, &la)] {
        for e in mine.difference(other) {
            lines.push(format!("dbdiff: table {e} only in {label}"));
        }
    }
    let union: BTreeSet<String> = ca.union(&cb).cloned().collect();
    let [na, nb] = norms;
    let [ta, tb] = delta_timed_digit_evidence(deltas, cfg);
    let [fa, fb] = delta_digit_file_evidence(deltas, cfg);
    na.add_digit_evidence(ta.into_iter().chain(fa));
    nb.add_digit_evidence(tb.into_iter().chain(fb));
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

/// Report mode of W4 ([`MyisamMode::Report`]): compare [`Delta::report`] of both sides with the same rules as
/// [`compare`]. The resulting lines are informative (the runner/CI S3 records them as `difftest:myisam report`),
/// they do not fail the scenario. Empty when no non-transactional table changed or the differences are equal.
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
        ..Delta::default()
    };
    let (a, b) = (as_tables(deltas[0]), as_tables(deltas[1]));
    compare([&a, &b], cfg, norms, key, labels, tol)
        .into_iter()
        .map(|l| format!("myisam report: {l}"))
        .collect()
}

/// Paired tokens ([`normalize_pair`]), then compare; when the content is equal, check the timestamp drift on the
/// values before tokenization (review finding L7-05). `normalize_pair` keeps a literal only for a token that occurs
/// on both sides, so two different datetimes in aligned positions both become `<TSn>`; without this check a
/// datetime that only dbdiff sees (e.g. a client-sent `posting_dt` that is stored as is,
/// `model/document.py:get_valid_dict` and `db_insert`, or `tabUser.last_login`) could drift by any amount. The same
/// as `expect_same`/`db_check` in the runner (`diff::drift`, limit `ts_tolerance` of the scenario, default 300
/// seconds). The rows are aligned because the H1 order starts with `creation`.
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

/// The kind of dbdiff that calls [`prepare_rows`]: the rule [`TableRule::full`] is only for the full dbdiff.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Scope {
    Scenario,
    Full,
}

/// Rows of one side → an array normalized at the side stage: decryption, table rules, (full dbdiff: JSON keys →
/// placeholders), H1 order (full dbdiff: without numbered columns), (full dbdiff: numbered columns), side masks,
/// `volatile`.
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

/// [`FullRule::json_keys`]: a non-empty string value of a JSON key in a text column → `<PLACEHOLDER>` (the rest of
/// the text stays).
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

/// [`FullRule::number_columns`]: column value → `<PREFIXn>` by the order of the sorted rows (equal value →
/// equal number, per column, per side). `null` stays `null`.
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

/// End of the JSON value that starts at `i` (the caller has already made sure that the text is valid JSON).
fn json_value_end(b: &[u8], i: usize) -> Option<usize> {
    let (mut depth, mut at) = (0usize, i);
    loop {
        match *b.get(at)? {
            b'"' => {
                at += 1;
                while *b.get(at)? != b'"' {
                    at += if b[at] == b'\\' { 2 } else { 1 };
                }
            }
            b'{' | b'[' => depth += 1,
            b'}' | b']' => depth = depth.checked_sub(1)?,
            b',' | b':' | b' ' | b'\n' | b'\r' | b'\t' => {
                at += 1;
                continue;
            }
            _ => {
                while !matches!(
                    b.get(at + 1),
                    None | Some(b',' | b'}' | b']' | b' ' | b'\n' | b'\r' | b'\t')
                ) {
                    at += 1;
                }
            }
        }
        at += 1;
        if depth == 0 {
            return Some(at);
        }
    }
}

/// Value ranges inside the object or array that starts at `i`: the key (raw text, empty for arrays) and the value
/// range.
fn json_children(text: &str, i: usize) -> Option<Vec<(&str, std::ops::Range<usize>)>> {
    let b = text.as_bytes();
    let object = b.get(i) == Some(&b'{');
    let skip = |mut at: usize| {
        while matches!(b.get(at), Some(b' ' | b'\n' | b'\r' | b'\t' | b',' | b':')) {
            at += 1;
        }
        at
    };
    let (mut out, mut at) = (Vec::new(), skip(i + 1));
    while !matches!(b.get(at)?, b'}' | b']') {
        let mut key = "";
        if object {
            let end = json_value_end(b, at)?;
            key = text.get(at..end)?;
            at = skip(end);
        }
        let end = json_value_end(b, at)?;
        out.push((key, at..end));
        at = skip(end);
    }
    Some(out)
}

/// `Permission Log.changes` = `as_json({"from": .., "to": ..})`. When a document is changed, the lists of child
/// rows on both sides of it come from the difference of two `set`s
/// (`core/doctype/permission_log/permission_log.py:get_changes_diff` 110-111:
/// `[dict(i) for i in previous - current]`), so their order is random per Python process. The elements of those
/// lists are sorted by their text: compared as a multiset, and the rest of the text (separators, indentation, keys,
/// values) must still be equal. New and deleted documents write the list as is (`get_changes`, the other side is
/// `""`), so their order is not touched. `None` = nothing was sorted.
fn sort_change_sets(text: &str) -> Option<String> {
    serde_json::from_str::<serde::de::IgnoredAny>(text).ok()?;
    let sides = json_children(text, text.find(|c: char| !c.is_ascii_whitespace())?)?;
    let side = |name: &str| {
        let (_, r) = sides.iter().find(|(k, _)| *k == name)?;
        text[r.start..]
            .starts_with('{')
            .then(|| json_children(text, r.start))?
    };
    let (from, to) = (side("\"from\"")?, side("\"to\"")?);
    let is_list = |r: &std::ops::Range<usize>| text[r.start..].starts_with('[');
    let mut lists: Vec<usize> = Vec::new();
    for (key, a) in from.iter().filter(|(_, r)| is_list(r)) {
        if let Some((_, b)) = to.iter().find(|(k, r)| k == key && is_list(r)) {
            lists.extend([a.start, b.start]);
        }
    }
    lists.sort_unstable();
    let (mut out, mut done) = (String::with_capacity(text.len()), 0);
    for start in lists {
        let slots = json_children(text, start)?;
        if !slots.iter().all(|(_, r)| text[r.start..].starts_with('{')) {
            continue;
        }
        let mut items: Vec<&str> = slots.iter().map(|(_, r)| &text[r.clone()]).collect();
        items.sort_unstable();
        for ((_, slot), item) in slots.iter().zip(items) {
            out.push_str(&text[done..slot.start]);
            out.push_str(item);
            done = slot.end;
        }
    }
    (done > 0).then(|| out + &text[done..])
}

/// Join quoted-printable lines. A line that ends with `==` is a MIME boundary, not a soft line break.
fn join_soft_breaks(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let body = line.trim_end_matches(['\r', '\n']);
        match body.strip_suffix('=') {
            Some(rest) if !rest.ends_with('=') => out.push_str(rest),
            _ => out.push_str(line),
        }
    }
    out
}

/// Sort the content of the columns `cols` among child rows with the same `parent`: the smallest content goes to the
/// smallest `idx`. The `cols` columns of one row move together. Other columns (`idx`, `parent`, `name`) are not
/// moved and are still compared, so only the order within one parent is ignored.
fn sort_child_values(rows: &mut [DumpRow], cols: &[String]) {
    let mut groups: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (i, row) in rows.iter().enumerate() {
        let parent = row.values.get("parent").map(Value::to_string);
        groups
            .entry(parent.unwrap_or_default())
            .or_default()
            .push(i);
    }
    for mut at in groups.into_values() {
        at.sort_by_key(|&i| rows[i].key.idx);
        let mut contents: Vec<Vec<Option<Value>>> = at
            .iter()
            .map(|&i| {
                cols.iter()
                    .map(|c| rows[i].values.get(c).cloned())
                    .collect()
            })
            .collect();
        contents.sort_by_cached_key(|row| {
            row.iter()
                .map(|v| v.as_ref().map(Value::to_string))
                .collect::<Vec<_>>()
        });
        for (i, content) in at.into_iter().zip(contents) {
            for (col, value) in cols.iter().zip(content) {
                if let (Some(cell), Some(value)) = (rows[i].values.get_mut(col), value) {
                    *cell = value;
                }
            }
        }
    }
}

/// Apply the table rules to the rows (order: decryption, unordered lists, dropped columns, column masks, pattern
/// masks). A token that is exactly one of [`TableRule::decrypt_invalid`] is not decrypted (literal); every other
/// decryption failure is reported through `note`.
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
    if !r.unordered_children.is_empty() {
        sort_child_values(rows, &r.unordered_children);
    }
    for (i, row) in rows.iter_mut().enumerate() {
        for col in &r.decrypt {
            if let Some(Value::String(s)) = row.values.get_mut(col)
                && s.starts_with("gAAAAA")
            {
                let known_bad = r.decrypt_invalid.iter().any(|t| t == s);
                match key {
                    None => note(format!("decrypt `{col}`: encryption_key is missing")),
                    Some(k) => match karat_auth::crypto::fernet_decrypt(s, k) {
                        Ok(_) if known_bad => note(format!(
                            "decrypt `{col}` row {i}: decrypt_invalid token can be decrypted (stale rule)"
                        )),
                        Ok(plain) => *s = plain,
                        Err(karat_auth::crypto::DecryptError::InvalidToken) if known_bad => {}
                        Err(e) => note(format!("decrypt `{col}` row {i}: {e}")),
                    },
                }
            }
        }
        for col in &r.unordered_sets {
            if let Some(Value::String(s)) = row.values.get_mut(col)
                && let Some(sorted) = sort_change_sets(s)
            {
                *s = sorted;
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
        for col in &r.join_soft_breaks {
            if let Some(Value::String(s)) = row.values.get_mut(col) {
                *s = join_soft_breaks(s);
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

// --- full dbdiff
//  -------------------------------------------------------------------------------------------------

/// Result of the full dbdiff.
#[derive(Debug, Default)]
pub struct FullReport {
    /// Number of tables/sequences compared by checksum.
    pub tables: usize,
    /// Tables whose checksum differs (after `exclude`).
    pub differing: Vec<String>,
    /// Tables that a rule excludes and whose checksum differs.
    pub excluded: Vec<String>,
    /// Report lines of the differences (empty = equal content after normalization).
    pub lines: Vec<String>,
}

impl FullReport {
    pub fn ok(&self) -> bool {
        self.lines.is_empty()
    }
}

/// Addresses of one side for the full dbdiff: `http://<host>` (links in document content) and `origin` with the
/// port (the header `X-Frappe-Site` of emails queued by a request, K-M6-110). Their placeholders differ, so a side
/// that writes the port and a side that does not are still told apart.
fn full_host_norm(host: &str, origin: &str) -> SideNorm {
    let mut n = SideNorm::new(host, &format!("http://{host}"));
    n.add_value_mask(origin, "<ORIGIN_PORT>", crate::normalize::Bound::Ident);
    n
}

/// Side masks for the full dbdiff: the target address, the client IP that exists on only one side
/// (`tabUser.last_ip`), the DB name.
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
        let mut n = full_host_norm(host, origin);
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

/// Compare two whole DBs: checksums of all tables, then the content of the tables that differ (rules `cfg`, limit
/// on timestamp drift `tol` seconds). All differing tables are read first, so that the cross-table evidence of hash
/// names ([`full_hash_evidence`]) is complete before the first table is normalized ([`full_tables`]).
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
                .push(format!("dbdiff[{t}]: table exists only in {}", labels.b));
            continue;
        };
        let rb = if sb.tables.contains_key(&t) {
            db::fetch_rows(cb, &t, None, None).await?
        } else {
            rep.lines
                .push(format!("dbdiff[{t}]: table exists only in {}", labels.a));
            continue;
        };
        tables.push((t, [ra, rb]));
    }
    full_tables(&tables, cfg, norms, key, labels, tol, &mut rep)?;
    // M5 S2: indexes, `MODIFY`, and the engine do not change `CHECKSUM TABLE` (customize.md H-C2), so the full dbdiff
    // also compares the schemas of both DBs (with the DB name normalized).
    let (dba, dbb) = (current_db(ca).await?, current_db(cb).await?);
    let (xa, xb) = (
        SchemaDump::load(ca, &dba).await?,
        SchemaDump::load(cb, &dbb).await?,
    );
    for d in crate::schema::delta_lines(&xa.diff(&xb)) {
        rep.lines.push(format!(
            "dbdiff schema (A = {}, B = {}): {d}",
            labels.a, labels.b
        ));
    }
    Ok(rep)
}

/// `DATABASE()` of the connection.
async fn current_db(conn: &mut MySqlConnection) -> Result<String, DbError> {
    sqlx::query_scalar::<_, Option<String>>("SELECT DATABASE()")
        .fetch_one(&mut *conn)
        .await?
        .ok_or_else(|| DbError::NoTable("(connection without a database)".into()))
}

/// The part of the full dbdiff without a DB: the cross-table evidence of hash names from all `tables` (pairs of
/// side A and side B rows of tables whose checksum differs) is put into `norms`, then every table is compared
/// ([`full_table`]) and the result is added to `rep`. The order of `tables` does not affect the evidence (K-G1-4).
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
    let [fa, fb] = full_digit_file_evidence(tables);
    norms[0].add_digit_evidence(ta.into_iter().chain(fa));
    norms[1].add_digit_evidence(tb.into_iter().chain(fb));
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

/// Columns that hold document names in standard Frappe tables: `name`, `parent` (child rows), and name reference
/// columns (`tabDeleted Document.deleted_name`, `reference_name` of Comment/Communication/Activity Log/View
/// Log/ToDo, `tabVersion.docname`, `tabNotification Log.document_name`, `tabFile.attached_to_name`,
/// `tabDocShare.share_name`, `tabDynamic Link.link_name`, `timeline_name`). Other text columns (`fieldname`,
/// `subject`, `defkey`, `field`) are never evidence, even when they hold a 10-letter word of `a-v` (B-6:
/// `references`, `parameters`, `dashboards`).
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

/// Cross-table evidence of hash names for the full dbdiff (K-G1-4; finding G1-INT-1, suggestion B-6 of review G1).
///
/// The problem: a `make_autoname("hash")` name without digits (±2.4% of names, `normalize::paired_hashes`) is only
/// recognized with evidence, and the full dbdiff has no request window. The name of a deleted document only appears
/// whole in `tabDeleted Document.deleted_name`, while `tabComment.subject` (`delete_doc.py: insert_feed`,
/// `"{doctype} {name}"`) holds it inside a text. `HashRule::of` only looks at the table that is being compared, so
/// that token stays literal and dbdiff fails falsely (CI G1 run `20261211T131807Z`).
///
/// The evidence per side is narrowed so that ordinary words are not included (B-6):
/// - only whole values of name columns ([`NAME_COLUMNS`]) that have the shape of a 10-character name and contain
///   letters (`normalize::is_hash_like`; 10-digit numbers stay literal);
/// - only from new rows of that side, that is rows without an exactly equal row on the other side (both DBs start
///   from the same snapshot, so unchanged pristine rows are equal on both sides);
/// - minus the tokens that occur literally (word `[0-9A-Za-z_]+`) anywhere in the dump of the other side, including
///   columns that hold no names. Pristine names that still exist on the other side, fieldnames of the schema, and
///   names that are made equal on both sides (e.g. a Workspace with a fixed name) fall away here. This replaces
///   "minus the pristine tokens": the full dbdiff does not read the pristine DB; a pristine row that is deleted on
///   only one side is still visible as a different number of rows.
///
/// The evidence only makes that token recognized as a hash on its side ([`SideNorm::add_hash_evidence`]); a pair of
/// two tokens must still be aligned and each must have evidence on its own side, so a word that exists on only one
/// side stays literal and its difference is visible.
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

/// Evidence per side for hash names of digits only in the full dbdiff ([`timed_digit_names`] over the new rows of
/// every table), minus the tokens that occur literally in the dump of the other side, as in [`full_hash_evidence`].
/// Set through [`SideNorm::add_digit_evidence`].
pub fn full_timed_digit_evidence(tables: &[[&[DumpRow]; 2]]) -> [BTreeSet<String>; 2] {
    let rows = |side: usize| tables.iter().flat_map(move |pair| pair[side]);
    let fresh = |side: usize| -> Vec<Vec<DumpRow>> {
        tables
            .iter()
            .map(|pair| TableDelta::between(pair[1 - side].to_vec(), pair[side].to_vec()).added)
            .collect()
    };
    [
        timed_digit_evidence(fresh(0).iter().map(Vec::as_slice), rows(1)),
        timed_digit_evidence(fresh(1).iter().map(Vec::as_slice), rows(0)),
    ]
}

/// The same evidence for the per-scenario dbdiff ([`compare`]): new rows of a side = [`TableDelta::added`] of every
/// table that is compared, and tokens that occur in the difference of the other side (`removed` or `added`, any
/// table) stay literal.
fn delta_timed_digit_evidence(deltas: [&Delta; 2], cfg: &Config) -> [BTreeSet<String>; 2] {
    let one = |mine: &Delta, other: &Delta| {
        let fresh = mine
            .tables
            .iter()
            .filter(|(t, _)| !cfg.excluded(t))
            .map(|(_, d)| d.added.as_slice());
        let seen = other
            .tables
            .values()
            .flat_map(|d| d.removed.iter().chain(&d.added));
        timed_digit_evidence(fresh, seen)
    };
    [one(deltas[0], deltas[1]), one(deltas[1], deltas[0])]
}

/// [`timed_digit_names`] of every `fresh` table of one side, without tokens that occur as a word in the `other`
/// rows of the other side.
fn timed_digit_evidence<'a>(
    fresh: impl Iterator<Item = &'a [DumpRow]>,
    other: impl Iterator<Item = &'a DumpRow>,
) -> BTreeSet<String> {
    without_words_of(fresh.flat_map(timed_digit_names).collect(), other)
}

/// `names` without the ones that occur as a word anywhere in the `other` rows.
fn without_words_of<'a>(
    mut names: BTreeSet<String>,
    other: impl Iterator<Item = &'a DumpRow>,
) -> BTreeSet<String> {
    if names.is_empty() {
        return names;
    }
    for v in other.flat_map(|row| row.values.values()) {
        if let Value::String(s) = v {
            for w in s.split(|c: char| !c.is_ascii_alphanumeric()) {
                names.remove(w);
            }
        }
    }
    names
}

/// Names of File documents in `rows` of `table` that happen to be all digits. `core/doctype/file/file.py:
/// File.autoname` names every File that is not a folder with `generate_hash(length=10)`, 10 random hex characters,
/// so 0.9% of them are 10 digits and the table proves that the number is a random name and never a counter. When both
/// names of a pair are digits (1 of about 12,000 pairs) no other rule applies: `normalize::paired_hashes` wants
/// letters on one side, and [`timed_digit_names`] a time prefix that these names do not have. Two tables hold such a
/// name with its evidence:
/// - `tabFile`: `name`, when `is_folder` is not set;
/// - `tabDeleted Document` (`model/delete_doc.py: add_to_deleted_document`): `deleted_name`, when `deleted_doctype` is
///   `File` and the JSON in `data` is that same File and no folder.
///
/// CI run `20261229T020019Z` (K-M6-147): oracle `9424509454` vs Karat `1459442450` in the full dbdiff of the segment
/// before `write/file/remove_attach_non_str`.
fn digit_file_names(table: &str, rows: &[DumpRow]) -> Vec<String> {
    fn digits(name: &str) -> bool {
        name.len() == 10 && name.bytes().all(|c| c.is_ascii_digit())
    }
    fn folder(v: Option<&Value>) -> bool {
        match v {
            None | Some(Value::Null) => false,
            Some(Value::String(s)) => s != "0",
            Some(v) => v != 0,
        }
    }
    let text = |row: &DumpRow, col: &str| -> Option<String> {
        row.values.get(col)?.as_str().map(str::to_owned)
    };
    let file = |row: &DumpRow| -> Option<String> {
        text(row, "name").filter(|n| digits(n) && !folder(row.values.get("is_folder")))
    };
    let deleted = |row: &DumpRow| -> Option<String> {
        let name = text(row, "deleted_name").filter(|n| digits(n))?;
        if text(row, "deleted_doctype")? != "File" {
            return None;
        }
        let doc: Value = serde_json::from_str(&text(row, "data")?).ok()?;
        (doc.get("doctype").and_then(Value::as_str) == Some("File")
            && doc.get("name").and_then(Value::as_str) == Some(name.as_str())
            && !folder(doc.get("is_folder")))
        .then_some(name)
    };
    match table {
        "tabFile" => rows.iter().filter_map(file).collect(),
        "tabDeleted Document" => rows.iter().filter_map(deleted).collect(),
        _ => Vec::new(),
    }
}

/// Evidence per side from [`digit_file_names`] over the new rows of the full dbdiff, minus the numbers that occur as a
/// word in the dump of the other side.
fn full_digit_file_evidence(tables: &[(String, [Vec<DumpRow>; 2])]) -> [BTreeSet<String>; 2] {
    let one = |side: usize| {
        let other = 1 - side;
        let names = tables
            .iter()
            .filter(|(t, _)| t == "tabFile" || t == "tabDeleted Document")
            .flat_map(|(t, pair)| {
                let fresh = TableDelta::between(pair[other].clone(), pair[side].clone()).added;
                digit_file_names(t, &fresh)
            })
            .collect();
        without_words_of(names, tables.iter().flat_map(|(_, pair)| &pair[other]))
    };
    [one(0), one(1)]
}

/// The same evidence for the per-scenario dbdiff ([`compare`]): the rows that a side added or removed (a File of an
/// earlier scenario can be deleted by this one), minus the numbers in the difference of the other side.
fn delta_digit_file_evidence(deltas: [&Delta; 2], cfg: &Config) -> [BTreeSet<String>; 2] {
    let one = |mine: &Delta, other: &Delta| {
        let names = mine
            .tables
            .iter()
            .filter(|(t, _)| !cfg.excluded(t))
            .flat_map(|(t, d)| {
                let mut names = digit_file_names(t, &d.added);
                names.extend(digit_file_names(t, &d.removed));
                names
            })
            .collect();
        let seen = other
            .tables
            .values()
            .flat_map(|d| d.removed.iter().chain(&d.added));
        without_words_of(names, seen)
    };
    [one(deltas[0], deltas[1]), one(deltas[1], deltas[0])]
}

/// Slack (deciseconds) for the difference between the time prefix of a name and the row's `creation`
/// ([`timed_digit_names`]).
const TIMED_NAME_SLACK_DS: i64 = 2;
/// Number of names with letters in the same table whose difference must match ([`timed_digit_names`]).
const TIMED_NAME_MIN_VOTES: usize = 3;

/// `creation` `YYYY-MM-DD HH:MM:SS[.ffffff]` as deciseconds since the epoch, with the wall clock read as UTC. The
/// site's time zone (`System Settings.time_zone`) is not read: the offset is constant per side and cancels out
/// because [`timed_digit_names`] compares with names with letters in the same table and side.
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

/// A `make_autoname("hash")` name that happens to be all digits (≈ 8.9e-6 per name, 3.0e-4 while the time prefix is
/// all digits) in the `name` column of a new row of one side. dbdiff has no request window (evidence K29), so the
/// evidence is the row's own `creation`: the time prefix of the name (`_get_timestamp_prefix`, epoch) minus
/// `creation` (wall clock in the site's time zone) is the same zone offset for every hash name of that table. A
/// 10-digit number is accepted when its difference matches (±[`TIMED_NAME_SLACK_DS`]) at least
/// [`TIMED_NAME_MIN_VOTES`] names with letters in new rows of the same table and side. The chance that a number
/// that is not a name passes is ≈ 5/32768 per token, on a par with the window evidence K29; the partner must still
/// have letters on the other side (two numbers are never paired). G4 dress rehearsal `20261212T173313Z`: an oracle
/// `tabActivity Log` named `3902533522` shifted the `<Hn>` numbers in the segment before
/// `write/naming/series_default`.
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

/// Content of one table of the full dbdiff on both sides: the rules `cfg` (including [`TableRule::full`]), then
/// paired tokens and the check of timestamp drift (`tol` seconds, [`compare_paired`]). The differing rows are
/// returned; notes of the rules (e.g. a failed decryption) are added to `notes`.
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
        .map_err(|e| DbError::NoTable(format!("normalize {t}: {e}")))
}

// --- Schema-aware reset from the pristine DB (H8; M5 S2: H-C1, O1)
//  ------------------------------------------------

/// Checksums and schema of one DB, the input of [`plan_reset`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DbFacts {
    pub sums: Checksums,
    pub schema: SchemaDump,
}

impl DbFacts {
    /// Read the checksums ([`checksum_all`]) and the schema ([`SchemaDump::load`]) of DB `db` over the admin
    /// connection.
    pub async fn load(admin: &mut MySqlConnection, db: &str) -> Result<DbFacts, DbError> {
        Ok(DbFacts {
            sums: checksum_all(admin, Some(db)).await?,
            schema: SchemaDump::load(admin, db).await?,
        })
    }
}

/// State of the pristine DB (read once per run): checksums, schema, and sequence rows.
#[derive(Debug, Clone)]
pub struct Pristine {
    pub db: String,
    pub sums: Checksums,
    /// Schema of the pristine DB (fingerprint per table; the basis of [`plan_reset`]).
    pub schema: SchemaDump,
    /// `next_not_cached_value` per sequence.
    pub seq_next: BTreeMap<String, String>,
}

impl Pristine {
    /// Facts of the pristine DB for [`plan_reset`].
    pub fn facts(&self) -> DbFacts {
        DbFacts {
            sums: self.sums.clone(),
            schema: self.schema.clone(),
        }
    }
}

/// Read the checksums, schema, and sequence values of the pristine DB `db` over the admin connection (the same
/// MariaDB server as the target DB).
pub async fn load_pristine(admin: &mut MySqlConnection, db: &str) -> Result<Pristine, DbError> {
    let sums = checksum_all(admin, Some(db)).await?;
    if sums.tables.is_empty() {
        return Err(DbError::NoTable(format!(
            "pristine DB `{db}` is empty or missing"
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

/// The pristine DB of a `site: fresh` run (M6-D11) must be a newsite snapshot: it has DocTypes and no tables of
/// fixture DocTypes (`tabKT …`, `oracle/apps/karat_fixtures`). A fixture snapshot here would let newsite scenarios
/// pass against the wrong site.
pub async fn check_fresh_pristine(admin: &mut MySqlConnection, db: &str) -> Result<(), String> {
    let (doctype, fixture): (i64, i64) = sqlx::query_as(
        "SELECT CAST(COALESCE(SUM(table_name = 'tabDocType'), 0) AS SIGNED), \
                CAST(COALESCE(SUM(table_name LIKE 'tabKT %'), 0) AS SIGNED) \
         FROM information_schema.tables WHERE table_schema = ?",
    )
    .bind(db)
    .fetch_one(admin)
    .await
    .map_err(|e| format!("DB pristine `{db}`: {e}"))?;
    if doctype == 0 {
        return Err(format!(
            "pristine DB `{db}` is not a newsite snapshot: `tabDocType` does not exist"
        ));
    }
    if fixture > 0 {
        return Err(format!(
            "pristine DB `{db}` is not a newsite snapshot: it holds {fixture} fixture DocType tables (`tabKT …`)"
        ));
    }
    Ok(())
}

/// Reset action of one table (ci.md 7.2 O1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TableAction {
    /// Checksum and schema fingerprint equal pristine.
    Skip,
    /// Same schema, different content: `DELETE` + `INSERT … SELECT` in one transaction.
    Dml,
    /// Different schema (DDL of Custom Field, Property Setter, Customize Form): `DROP TABLE` +
    /// `CREATE TABLE … LIKE <pristine>` + `INSERT … SELECT` (DDL commits implicitly, so it is outside the DML
    /// transaction).
    Rebuild,
    /// Changed sequence: `ALTER SEQUENCE … RESTART WITH <pristine value>` (`SETVAL` cannot go down).
    Sequence,
    /// Table or sequence of a DocType created after pristine ([`is_doctype_object`]): `DROP TABLE` (M6 V8; on MariaDB
    /// `DROP TABLE` also removes sequences).
    Drop,
    /// Cannot be restored from pristine (a non-DocType table outside pristine, a missing table, a non-table object, FK,
    /// a sequence fingerprint): the caller falls back to a full restore (snapshot import).
    Fail(String),
}

/// Limit on the number of [`TableAction::Drop`] in one reset. One scenario creates a few DocTypes; more than this
/// means that the pristine DB does not belong to the target (e.g. a newsite snapshot for a DB with fixtures, some
/// 60 `tabKT *` tables), and DROP would empty the wrong DB.
pub const MAX_DROP: usize = 40;

/// Objects made by `DocType.on_update`: the table `tab<DocType>`
/// (`frappe/database/mariadb/schema.py: MariaDBTable.create`) and the sequence `<scrub(doctype)>_id_seq`
/// (`frappe/database/sequence.py: create_sequence`).
fn is_doctype_object(name: &str, table_type: &str) -> bool {
    match table_type {
        "BASE TABLE" => name.len() > 3 && name.starts_with("tab"),
        "SEQUENCE" => name.ends_with("_id_seq"),
        _ => false,
    }
}

/// Plan to reset `now` to `pristine` (a pure function): one action per table or object, sorted by name. A non-table
/// object (VIEW, TRIGGER, ROUTINE, EVENT) on only one side = `Fail`; a DocType table or sequence outside pristine =
/// `Drop` (at most [`MAX_DROP`], above that all of them are `Fail`), any other table outside pristine = `Fail`; a
/// missing pristine table = `Fail`.
pub fn plan_reset(now: &DbFacts, pristine: &DbFacts) -> Vec<(String, TableAction)> {
    let mut out = Vec::new();
    for o in now
        .schema
        .objects
        .symmetric_difference(&pristine.schema.objects)
    {
        let why = if now.schema.objects.contains(o) {
            "non-table object outside pristine"
        } else {
            "pristine non-table object missing"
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
            (Some(n), None) if is_doctype_object(t, &n.table_type) => TableAction::Drop,
            (Some(_), None) => {
                TableAction::Fail("table outside pristine and not owned by a DocType".to_owned())
            }
            (None, Some(_)) => TableAction::Fail("pristine table missing".to_owned()),
            (None, None) => TableAction::Fail("table without a readable schema".to_owned()),
            (Some(n), Some(p)) => {
                let same_schema = n.fingerprint() == p.fingerprint();
                let sum_now = now.sums.tables.get(t).copied().flatten();
                let sum_p = pristine.sums.tables.get(t).copied().flatten();
                // The server gives no checksum: equality cannot be proven, so the table is restored.
                let same_sum = sum_p.is_some() && sum_now == sum_p;
                let seq = p.table_type == "SEQUENCE";
                if n.table_type != p.table_type {
                    TableAction::Fail(format!(
                        "object type changed: {} -> {}",
                        p.table_type, n.table_type
                    ))
                } else if seq && !same_schema {
                    TableAction::Fail("sequence schema fingerprint changed".to_owned())
                } else if seq {
                    if same_sum {
                        TableAction::Skip
                    } else {
                        TableAction::Sequence
                    }
                } else if !same_schema {
                    if !n.foreign_keys.is_empty() || !p.foreign_keys.is_empty() {
                        TableAction::Fail(
                            "schema of a table with foreign keys changed (CREATE TABLE … LIKE does not copy FKs)"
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
    let drops = out.iter().filter(|(_, a)| *a == TableAction::Drop).count();
    if drops > MAX_DROP {
        for (_, a) in out.iter_mut().filter(|(_, a)| *a == TableAction::Drop) {
            *a = TableAction::Fail(format!(
                "{drops} tables outside pristine (limit {MAX_DROP}): this pristine does not belong to the target DB"
            ));
        }
    }
    out
}

/// Result of one reset.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ResetStats {
    /// Tables restored with DML.
    pub tables: Vec<String>,
    /// Tables that were rebuilt (different schema).
    pub rebuilt: Vec<String>,
    pub sequences: Vec<String>,
    /// DocType tables and sequences outside pristine that were DROPped.
    pub dropped: Vec<String>,
    /// Restored tables whose optimizer statistics were wrong and that were analyzed again ([`refresh_stats`]).
    pub analyzed: Vec<String>,
}

/// Error of the schema-aware reset.
#[derive(Debug, thiserror::Error)]
pub enum ResetError {
    #[error(transparent)]
    Db(#[from] DbError),
    /// Guard for the live oracle (M5-D18 h item 1) or a DB that belongs to the user ([`USER_DBS`]): the message starts
    /// with `NOT-RUN`.
    #[error("{0}")]
    Refused(String),
    /// The target is the same as pristine, or the DB name is invalid.
    #[error("{0}")]
    BadTarget(String),
    /// There is a `Fail` action: the caller falls back to a full restore.
    #[error("cannot reset `{target}` from pristine `{pristine}`: {}", .reasons.join("; "))]
    Plan {
        target: String,
        pristine: String,
        reasons: Vec<String>,
    },
    /// A `seed:` row cannot be planted (K-M6-13): unknown column, failed INSERT, or a changed value.
    #[error("seed `{target}`.`{table}`: {reason}")]
    Seed {
        target: String,
        table: String,
        reason: String,
    },
    /// After execution, a checksum or fingerprint still differs (or `--verify-only` found a difference).
    #[error("`{target}` differs from pristine `{pristine}`: {}", .tables.join("; "))]
    Verify {
        target: String,
        pristine: String,
        tables: Vec<String>,
    },
}

/// Lock wait limit of the reset's admin session (seconds; `lock_wait_timeout` for MDL and
/// `innodb_lock_wait_timeout` for rows), so that a DDL or DELETE held up by a hanging transaction fails fast
/// instead of waiting for the server's `lock_wait_timeout` of 86400 (ci.md 6.1 item 4). `DIFFTEST_RESET_LOCK_WAIT`
/// overrides it.
pub const RESET_LOCK_WAIT: u64 = 60;

fn reset_lock_wait() -> u64 {
    std::env::var("DIFFTEST_RESET_LOCK_WAIT")
        .ok()
        .and_then(|v| v.trim().parse().ok())
        .filter(|v| *v > 0)
        .unwrap_or(RESET_LOCK_WAIT)
}

/// Description of the actions other than `Skip` (`<table>: <action>`).
pub fn describe_plan(plan: &[(String, TableAction)]) -> Vec<String> {
    plan.iter()
        .filter(|(_, a)| *a != TableAction::Skip)
        .map(|(t, a)| match a {
            TableAction::Fail(why) => format!("{t}: {why}"),
            other => format!("{t}: {other:?}"),
        })
        .collect()
}

/// DBs of instances that belong to the user: the harness never restores, seeds, or deletes them, and there is no
/// variable that unlocks them (G1B-3). The list equals `scripts/harness.sh: USER_DBS`.
pub const USER_DBS: [&str; 2] = ["karat_uji", "karat_coba"];

fn check_target(target: &str, p: &Pristine) -> Result<(), ResetError> {
    if USER_DBS.iter().any(|d| d.eq_ignore_ascii_case(target)) {
        return Err(ResetError::Refused(format!(
            "NOT-RUN: DB `{target}` belongs to the user; the harness never restores or changes it"
        )));
    }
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
            "invalid target DB name `{target}`"
        )));
    }
    if target == p.db {
        return Err(ResetError::BadTarget(format!(
            "reset target is the same as the pristine DB `{target}`"
        )));
    }
    Ok(())
}

/// Restore `target` to the content and schema of the pristine DB: [`plan_reset`], then [`execute_reset`]. Fails
/// with `Plan` when there is a table/object that cannot be restored (the caller falls back to a full restore), with
/// `Verify` when a checksum or fingerprint still differs afterwards. A live oracle DB (not `karat_…`) outside its
/// own window is rejected with `NOT-RUN` before any query (M5-D18 h item 1,
/// [`crate::fsrestore::guard_live_oracle`]).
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

/// Plant the `seed:` rows of a scenario (K-M6-13) into `target` after [`reset_db`]. The same DB guard as the reset
/// ([`check_target`]). INSERT only, one transaction: the column names must exist exactly in `information_schema`,
/// values go through bound parameters, and a server warning (a truncated or converted value) counts as a failure,
/// so that the planted content equals the written content. Any error undoes all rows.
pub async fn insert_seed(
    admin: &mut MySqlConnection,
    target: &str,
    p: &Pristine,
    rows: &[SeedRow],
) -> Result<usize, ResetError> {
    check_target(target, p)?;
    let mut tx = admin.begin().await.map_err(DbError::from)?;
    for row in rows {
        let fail = |reason: String| ResetError::Seed {
            target: target.to_owned(),
            table: row.table.clone(),
            reason,
        };
        let known: HashSet<String> = sqlx::query_scalar(
            "SELECT CAST(COLUMN_NAME AS CHAR) FROM information_schema.COLUMNS \
             WHERE TABLE_SCHEMA = ? AND TABLE_NAME = ?",
        )
        .bind(target)
        .bind(&row.table)
        .fetch_all(&mut *tx)
        .await
        .map_err(DbError::from)?
        .into_iter()
        .collect();
        if known.is_empty() {
            return Err(fail("table does not exist".to_owned()));
        }
        let unknown: Vec<&str> = row
            .values
            .keys()
            .filter(|c| !known.contains(*c))
            .map(String::as_str)
            .collect();
        if !unknown.is_empty() {
            return Err(fail(format!("unknown columns: {}", unknown.join(", "))));
        }
        let mut cols = Vec::with_capacity(row.values.len());
        for c in row.values.keys() {
            cols.push(quote(c)?);
        }
        let sql = format!(
            "INSERT INTO `{target}`.{} ({}) VALUES ({})",
            quote(&row.table)?,
            cols.join(", "),
            vec!["?"; cols.len()].join(", ")
        );
        let mut q = sqlx::query(sqlx::AssertSqlSafe(sql));
        for (c, v) in &row.values {
            q = match v {
                Value::Null => q.bind(None::<String>),
                Value::String(s) => q.bind(s.as_str()),
                Value::Number(n) => match (n.as_i64(), n.as_f64()) {
                    (Some(i), _) => q.bind(i),
                    (None, Some(f)) => q.bind(f),
                    (None, None) => return Err(fail(format!("column {c}: invalid number {n}"))),
                },
                _ => {
                    return Err(fail(format!(
                        "column {c}: value is not a string, number, or null"
                    )));
                }
            };
        }
        q.execute(&mut *tx).await.map_err(|e| fail(e.to_string()))?;
        let warnings = sqlx::raw_sql("SHOW WARNINGS")
            .fetch_all(&mut *tx)
            .await
            .map_err(DbError::from)?;
        if !warnings.is_empty() {
            let texts: Vec<String> = warnings
                .iter()
                .map(|w| w.try_get::<String, _>(2).unwrap_or_else(|e| e.to_string()))
                .collect();
            return Err(fail(format!("server warning: {}", texts.join("; "))));
        }
    }
    tx.commit().await.map_err(DbError::from)?;
    Ok(rows.len())
}

/// `--verify-only`: the reset plan of `target` without writing; `Ok` only when all actions are `Skip`.
pub async fn verify_reset(
    admin: &mut MySqlConnection,
    target: &str,
    p: &Pristine,
) -> Result<(), ResetError> {
    if target == p.db {
        return Err(ResetError::BadTarget(format!(
            "verification target is the same as the pristine DB `{target}`"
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

/// Run `plan` against `target`: DROP and rebuild (per table, outside the transaction), DML (one transaction),
/// sequences, then verify that the checksum and fingerprint of every table equal pristine.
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
    if plan.iter().any(|(_, a)| {
        matches!(
            a,
            TableAction::Dml | TableAction::Rebuild | TableAction::Drop
        )
    }) {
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
    for (t, a) in plan
        .iter()
        .filter(|(_, a)| matches!(a, TableAction::Drop | TableAction::Rebuild))
    {
        let q = quote(t)?;
        let mut sql = format!("SET SESSION FOREIGN_KEY_CHECKS = 0; DROP TABLE {qt}.{q};");
        if *a == TableAction::Rebuild {
            sql.push_str(&format!(
                " CREATE TABLE {qt}.{q} LIKE {qp}.{q}; INSERT INTO {qt}.{q} SELECT * FROM {qp}.{q};"
            ));
        }
        sql.push_str(" SET SESSION FOREIGN_KEY_CHECKS = 1;");
        if let Err(e) = sqlx::raw_sql(sqlx::AssertSqlSafe(sql))
            .execute(&mut *admin)
            .await
        {
            let _ = sqlx::raw_sql("SET SESSION FOREIGN_KEY_CHECKS = 1")
                .execute(&mut *admin)
                .await;
            return Err(DbError::from(e).into());
        }
        match a {
            TableAction::Drop => stats.dropped.push(t.clone()),
            _ => stats.rebuilt.push(t.clone()),
        }
    }
    if !stats.dropped.is_empty() {
        println!(
            "  reset `{target}`: DROP {} tables outside pristine `{}`: {}",
            stats.dropped.len(),
            p.db,
            stats.dropped.join(", ")
        );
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
            return Err(DbError::NoTable(format!("pristine sequence `{s}` has no value")).into());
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
    let touched: Vec<String> = stats.tables.iter().chain(&stats.rebuilt).cloned().collect();
    stats.analyzed = refresh_stats(admin, target, &touched).await?;
    Ok(stats)
}

/// True when a row estimate of the optimizer is more than 10% away from the real number of rows, the same limit that
/// InnoDB uses before it calculates the statistics of a table again (`innodb_stats_auto_recalc`).
fn stats_off(real: i64, estimate: i64) -> bool {
    (real - estimate).abs().saturating_mul(10) > real
}

/// Bring the optimizer statistics of `tables` in line with their content; returns the tables that were analyzed.
///
/// InnoDB calculates persistent statistics in a background thread as soon as more than 10% of a table has changed,
/// also in the middle of a transaction, and then waits at least 10 seconds before it does so again. In a reset
/// (`DELETE` + `INSERT … SELECT` in one transaction) that moment is often between the two statements: after the commit
/// the server plans with the statistics of a table that is empty or half full. A query without `ORDER BY` then gets
/// another join order and with it another row order, on one side only. CI run `20261229T020019Z` (K-M6-147):
/// `boot.allowed_reports` (`desk/desk_views.py: _build_user_pages_or_reports`, `DISTINCT` over `tabHas Role` and
/// `tabReport`) in the four scenarios right after the restore.
///
/// `ANALYZE TABLE` costs a disk sync per table, so only tables whose stored (`mysql.innodb_table_stats`) or cached
/// (`information_schema.TABLES`) row estimate is off ([`stats_off`]) are analyzed. Tables of other engines have no
/// stored statistics and are skipped.
pub async fn refresh_stats(
    admin: &mut MySqlConnection,
    target: &str,
    tables: &[String],
) -> Result<Vec<String>, ResetError> {
    if tables.is_empty() {
        return Ok(Vec::new());
    }
    let qt = quote(target)?;
    let stored: HashMap<String, i64> = sqlx::query_as::<_, (String, i64)>(
        "SELECT CAST(table_name AS CHAR), CAST(n_rows AS SIGNED) FROM mysql.innodb_table_stats \
         WHERE database_name = ?",
    )
    .bind(target)
    .fetch_all(&mut *admin)
    .await
    .map_err(DbError::from)?
    .into_iter()
    .collect();
    let tables: Vec<&String> = tables.iter().filter(|t| stored.contains_key(*t)).collect();
    if tables.is_empty() {
        return Ok(Vec::new());
    }
    let marks = vec!["?"; tables.len()].join(", ");
    let mut q = sqlx::query_as::<_, (String, i64)>(sqlx::AssertSqlSafe(format!(
        "SELECT CAST(TABLE_NAME AS CHAR), CAST(COALESCE(TABLE_ROWS, 0) AS SIGNED) FROM information_schema.TABLES \
         WHERE TABLE_SCHEMA = ? AND TABLE_NAME IN ({marks})"
    )))
    .bind(target);
    for t in &tables {
        q = q.bind(t.as_str());
    }
    let cached: HashMap<String, i64> = q
        .fetch_all(&mut *admin)
        .await
        .map_err(DbError::from)?
        .into_iter()
        .collect();
    let mut counts = Vec::with_capacity(tables.len());
    for (i, t) in tables.iter().enumerate() {
        counts.push(format!("SELECT {i}, COUNT(*) FROM {qt}.{}", quote(t)?));
    }
    let real: HashMap<i64, i64> =
        sqlx::query_as::<_, (i64, i64)>(sqlx::AssertSqlSafe(counts.join(" UNION ALL ")))
            .fetch_all(&mut *admin)
            .await
            .map_err(DbError::from)?
            .into_iter()
            .collect();
    let mut off = Vec::new();
    for (i, t) in tables.iter().enumerate() {
        let n = i64::try_from(i)
            .ok()
            .and_then(|i| real.get(&i).copied())
            .unwrap_or_default();
        let estimates = [stored.get(*t), cached.get(*t)];
        if estimates.into_iter().flatten().any(|e| stats_off(n, *e)) {
            off.push((*t).clone());
        }
    }
    if off.is_empty() {
        return Ok(off);
    }
    let mut names = Vec::with_capacity(off.len());
    for t in &off {
        names.push(format!("{qt}.{}", quote(t)?));
    }
    let sql = format!("ANALYZE LOCAL TABLE {}", names.join(", "));
    for row in sqlx::raw_sql(sqlx::AssertSqlSafe(sql))
        .fetch_all(&mut *admin)
        .await
        .map_err(DbError::from)?
    {
        let text = |i: usize| row.try_get::<String, _>(i).unwrap_or_default();
        if text(2).eq_ignore_ascii_case("error") {
            return Err(DbError::NoTable(format!("ANALYZE {}: {}", text(0), text(3))).into());
        }
    }
    Ok(off)
}

/// Cut connections to DB `db` that sleep (`Sleep`) with an open InnoDB transaction, the same as
/// `scripts/harness.sh: kill_idle_trx`: a leaked connection like that (a request that failed without a rollback,
/// docs/m4/handoff-s01.md note 1) holds row locks and MDL, so the `DELETE` and the DDL rebuild of a reset wait
/// until the time limit. Called by [`execute_reset`] before the DML/rebuild (plan section 3.2 S2: also before a
/// scenario with `ddl: true`). Returns the ids that were cut; the admin connection itself is never among them.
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
        // A connection that ended on its own in the meantime: KILL fails with "Unknown thread id", which is ignored.
        let _ = sqlx::raw_sql(sqlx::AssertSqlSafe(format!("KILL {id}")))
            .execute(&mut *admin)
            .await;
    }
    Ok(ids)
}

/// Manifest of the pristine DB (`fixtures/pristine-v<n>.sums`, ci.md 6.1 item 2): one line per table
/// `<table>\t<checksum|NULL>\t<schema fingerprint>` and one per object `O\t<object>`, starting with
/// `# pristine snapshot:<sha>`.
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

/// Differences of the pristine DB from the manifest (lines that exist on only one side; the `#` header is ignored).
/// Empty = match.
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

// --- Redis Karat
// ------------------------------------------------------------------------------------------------------

/// Karat's Redis, the only one that the harness may touch (M2-D1, `scripts/harness.sh: _check_karat_redis_url`).
pub const KARAT_REDIS_ADDR: &str = "127.0.0.1:6320";

/// `redis_cache` of the Karat config → TCP address, only when it is Karat's Redis ([`KARAT_REDIS_ADDR`]).
pub fn karat_redis_addr(url: &str) -> Result<String, String> {
    match url {
        "redis://127.0.0.1:6320" | "redis://127.0.0.1:6320/" | "redis://127.0.0.1:6320/0" => {
            Ok(KARAT_REDIS_ADDR.to_owned())
        }
        _ => Err(format!(
            "refusing Redis other than redis://{KARAT_REDIS_ADDR}: `{url}`"
        )),
    }
}

/// Lua: SCAN MATCH + UNLINK on the server side (the same as `scripts/harness.sh: _KARAT_REDIS_FLUSH_LUA`).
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

/// Clear `<db>|*` in Karat's Redis, then `PUBLISH <db>|karat:invalidate {"kind":"all"}` so that the L1 of Karat
/// processes is cleared too (`karat-core/src/cache.rs: INVALIDATE_CHANNEL`, `CacheKind::All`). Returns the number
/// of deleted keys.
pub async fn flush_karat_redis(addr: &str, db: &str) -> Result<i64, String> {
    if db.is_empty() || !db.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        return Err(format!("invalid DB name: `{db}`"));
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

/// Minimal RESP2 client for the two commands above (no new Redis dependency in the harness; only tokio's `net`
/// feature).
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
                .map_err(|_| format!("redis {addr}: connection timed out"))?
                .map_err(|e| format!("redis {addr}: {e}"))?;
            Ok(Self { s, buf: Vec::new() })
        }

        /// Send a command, expect an integer reply.
        pub async fn int(&mut self, args: &[&str]) -> Result<i64, String> {
            let mut out = format!("*{}\r\n", args.len()).into_bytes();
            for a in args {
                out.extend_from_slice(format!("${}\r\n", a.len()).as_bytes());
                out.extend_from_slice(a.as_bytes());
                out.extend_from_slice(b"\r\n");
            }
            tokio::time::timeout(TIMEOUT, self.write_all(&out))
                .await
                .map_err(|_| "redis: send timed out".to_owned())??;
            let line = tokio::time::timeout(TIMEOUT, self.line())
                .await
                .map_err(|_| "redis: reply timed out".to_owned())??;
            match line.split_at_checked(1) {
                Some((":", n)) => n
                    .trim()
                    .parse()
                    .map_err(|_| format!("redis: reply `{line}`")),
                Some(("-", e)) => Err(format!("redis: {e}")),
                _ => Err(format!("redis: unexpected reply `{line}`")),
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
                    Ok(0) => return Err("redis: connection closed".to_owned()),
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
    fn myisam_mode_from_env() {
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

    /// `plan_reset` (ci.md 7.2 O1): six cases (equal, different content, different schema, extra table, missing table,
    /// sequence) plus non-table objects, FK, and sequence fingerprints.
    #[test]
    fn plan_reset_cases() {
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
        assert!(matches!(&plan["tabD"], TableAction::Fail(w) if w.contains("missing")));
        assert_eq!(plan["tabE"], TableAction::Drop);
        assert_eq!(plan["kt_seq"], TableAction::Sequence);
        // A different schema with the same content is still Rebuild (index only: same checksum, H-C2).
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
        // FK: a rebuild does not copy it.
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
        // Changed non-table objects and sequence fingerprints.
        n.schema.objects.insert("VIEW:v".into());
        n.schema.tables.get_mut("kt_seq").unwrap().engine = "Aria".into();
        let plan = plan_reset(&n, &p);
        assert_eq!(plan[0].0, "VIEW:v");
        assert!(matches!(&plan[0].1, TableAction::Fail(w) if w.contains("non-table object")));
        let seq = plan.iter().find(|(t, _)| t == "kt_seq").unwrap();
        assert!(matches!(&seq.1, TableAction::Fail(w) if w.contains("sequence")));
        // The server gives no checksum: not taken as equal.
        let mut nul = p.clone();
        nul.sums.tables.insert("tabA".into(), None);
        let mut pn = p.clone();
        pn.sums.tables.insert("tabA".into(), None);
        assert_eq!(of(plan_reset(&nul, &pn), "tabA"), TableAction::Dml);
        assert_eq!(describe_plan(&plan_reset(&nul, &pn)), ["tabA: Dml"]);
    }

    /// M6 V8: only `tab*` tables and `*_id_seq` sequences outside pristine are DROPped; other tables, VIEWs, and an
    /// unusual number of tables outside pristine (wrong pristine) are still `Fail`.
    /// G1B-3: DBs that belong to the user are rejected before connecting, also in a different letter case; other,
    /// similar names are not.
    #[test]
    fn check_target_rejects_user_owned_db() {
        let p = Pristine {
            db: "karat_pristine".into(),
            sums: Checksums::default(),
            schema: SchemaDump::default(),
            seq_next: BTreeMap::new(),
        };
        for db in ["karat_uji", "KARAT_UJI", "Karat_Uji"] {
            match check_target(db, &p) {
                Err(ResetError::Refused(why)) => {
                    assert!(why.starts_with("NOT-RUN"), "{why}");
                    assert!(
                        why.contains(db) && why.contains("belongs to the user"),
                        "{why}"
                    );
                }
                other => panic!("{db}: {other:?}"),
            }
        }
        for db in ["karat_difftest", "karat_ujicoba", "karat_m6s03"] {
            assert!(check_target(db, &p).is_ok(), "{db}");
        }
    }

    #[test]
    fn plan_reset_drops_only_doctype_objects() {
        let p = facts(&[("tabA", 1, ""), ("kt_seq", 5, "seq")]);
        let mut n = facts(&[
            ("tabA", 1, ""),
            ("kt_seq", 5, "seq"),
            ("tabKT6 Baru", 6, ""),
            ("kt6_baru_id_seq", 7, "seq"),
            ("kt6_lain", 8, "seq"),
            ("tab", 9, ""),
            ("__kt6", 9, ""),
        ]);
        let plan: BTreeMap<String, TableAction> = plan_reset(&n, &p).into_iter().collect();
        assert_eq!(plan["tabKT6 Baru"], TableAction::Drop);
        assert_eq!(plan["kt6_baru_id_seq"], TableAction::Drop);
        for t in ["kt6_lain", "tab", "__kt6"] {
            assert!(
                matches!(&plan[t], TableAction::Fail(w) if w.contains("not owned by a DocType")),
                "{t}: {:?}",
                plan[t]
            );
        }
        n.schema.tables.get_mut("tabKT6 Baru").unwrap().table_type = "VIEW".into();
        let plan: BTreeMap<String, TableAction> = plan_reset(&n, &p).into_iter().collect();
        assert!(matches!(&plan["tabKT6 Baru"], TableAction::Fail(_)));

        let many = |k: usize| {
            let names: Vec<String> = (0..k).map(|i| format!("tabKT6 {i:03}")).collect();
            let rows: Vec<(&str, i64, &str)> = names.iter().map(|t| (t.as_str(), 1, "")).collect();
            plan_reset(&facts(&rows), &facts(&[]))
        };
        assert!(many(MAX_DROP).iter().all(|(_, a)| *a == TableAction::Drop));
        assert!(many(MAX_DROP + 1).iter().all(
            |(_, a)| matches!(a, TableAction::Fail(w) if w.contains("does not belong to the target DB"))
        ));
    }

    /// A table created without rows on only one side has no content difference, but it still counts as different.
    #[test]
    fn table_created_without_rows_is_compared() {
        let sums = |ts: &[&str]| Checksums {
            tables: ts.iter().map(|t| ((*t).to_owned(), Some(0))).collect(),
            ..Checksums::default()
        };
        let life = table_lifecycle(&sums(&["tabA", "tabB"]), &sums(&["tabA", "tabKT6"]));
        assert_eq!(
            life.iter().collect::<Vec<_>>(),
            ["missing tabB", "new tabKT6"]
        );
        let born = Delta {
            tables: [("tabKT6".to_owned(), TableDelta::default())].into(),
            lifecycle: life,
            ..Delta::default()
        };
        let cmp = |a: &Delta, b: &Delta, cfg: &Config| {
            let (mut na, mut nb) = (SideNorm::default(), SideNorm::default());
            let labels = Labels {
                a: "oracle",
                b: "karat",
            };
            compare([a, b], cfg, [&mut na, &mut nb], None, labels, 5.0)
        };
        let none = Config::default();
        assert_eq!(cmp(&born, &born, &none), Vec::<String>::new());
        assert_eq!(
            cmp(&born, &Delta::default(), &none),
            [
                "dbdiff: table missing tabB only in oracle",
                "dbdiff: table new tabKT6 only in oracle"
            ]
        );
        let cfg: Config = serde_yaml_ng::from_str(
            "tables: { tabKT6: { exclude: true, reason: r }, tabB: { exclude: true, reason: r } }",
        )
        .unwrap();
        assert_eq!(cmp(&Delta::default(), &born, &cfg), Vec::<String>::new());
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
        // Twin rows: one of the two is gone.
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
  tabSessions: { mask_columns: [sid], mask_patterns: { sessiondata: ['"csrf_token":"[0-9a-f]+"'] }, reason: "random per side" }
  tabA: { exclude: true }
  tabB: { exclude_columns: [x], deviation: DEV-9 }
  tabC: { exclude_columns: [x], deviation: DEV-7 }
  tabD: { reason: "no rule" }
  tabE: { mask_patterns: { x: ['a*', '('], y: [] }, reason: r }
  "tab`F": { exclude: true, reason: r }
"#,
        )
        .unwrap();
        let p = cfg.problems(Some(DEVS));
        let has = |s: &str| p.iter().any(|e| e.contains(s));
        assert!(has("tabA: requires reason"), "{p:?}");
        assert!(has("tabB: deviation `DEV-9` not found"));
        assert!(has("tabC: deviation `DEV-7` is already revoked"));
        assert!(has("tabD: no rule"));
        assert!(has("mask_patterns.x `a*` matches the empty string"));
        assert!(has("mask_patterns.x `(`"));
        assert!(has("mask_patterns.y is empty"));
        assert!(has("tab`F: invalid table name"));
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
        // Wrong key: reported, no panic; without a key it is reported too.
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
    fn soft_line_break_only_for_email_queue_message() {
        let problems = |table: &str, column: &str| {
            let yaml =
                format!("tables: {{ {table}: {{ join_soft_breaks: [{column}], reason: r }} }}");
            let config: Config = serde_yaml_ng::from_str(&yaml).unwrap();
            config.problems(None)
        };
        assert!(problems("tabEmail Queue", "message").is_empty());
        for (table, column) in [("tabEmail Queue", "sender"), ("tabComment", "message")] {
            let errs = problems(table, column);
            assert_eq!(errs.len(), 1, "{errs:?}");
            assert!(errs[0].contains("is only for tabEmail Queue.message"));
        }
    }

    /// The same text with soft line breaks in different places becomes equal, and patterns see the joined text.
    #[test]
    fn soft_line_break_joined_before_patterns() {
        let r: TableRule = serde_yaml_ng::from_str(
            "{ join_soft_breaks: [message], mask_patterns: { message: ['key=3D[0-9a-f]+'] }, reason: r }",
        )
        .unwrap();
        let joined = |text: &str| {
            let mut rows = vec![row(&[("message", Some(text))])];
            apply_rule(&mut rows, &r, None, |m| panic!("{m}"));
            rows[0].values["message"].clone()
        };
        let expected = json!("a<MASK> b=3Dc\r\n--==1==\r\nd");
        assert_eq!(
            joined("a=\r\nkey=3D12=\r\nab b=3Dc\r\n--==1==\r\nd"),
            expected
        );
        assert_eq!(
            joined("akey=3D1=\n2ab b=3D=\r\nc\r\n--==1==\r\nd"),
            expected
        );
        assert_ne!(joined("akey=3D12ab b=3Dx\r\n--==1==\r\nd"), expected);
    }

    /// `as_json({"from", "to"}, indent=0)` of two `fields` lists (elements = text pieces as is).
    fn changes(from: &[&str], to: &[&str]) -> String {
        let list = |v: &[&str]| match v {
            [] => "[]".to_owned(),
            _ => format!("[\n{}\n]", v.join(",\n")),
        };
        format!(
            "{{\n\"from\": {{\n\"fields\": {},\n\"title\": \"b, [{{\"\n}},\n\"to\": {{\n\"fields\": {},\n\"title\": \"a\"\n}}\n}}",
            list(from),
            list(to)
        )
    }

    /// Rows that still differ after the `unordered_sets` rule, as the scenario dbdiff compares them.
    fn same(a: &str, b: &str) -> bool {
        let r: TableRule =
            serde_yaml_ng::from_str("{ unordered_sets: [changes], reason: r }").unwrap();
        let apply = |s: &str| {
            let mut rows = vec![row(&[("changes", Some(s))])];
            apply_rule(&mut rows, &r, None, |m| panic!("{m}"));
            rows[0].values["changes"].clone()
        };
        apply(a) == apply(b)
    }

    #[test]
    fn permission_log_changes_multiset() {
        const A: &str = "{\n\"fieldname\": \"a, }] \\\" x\",\n\"permlevel\": 0\n}";
        const B: &str = "{\n\"fieldname\": \"b\",\n\"permlevel\": 1\n}";
        const C: &str = "{\n\"fieldname\": \"c\",\n\"permlevel\": -1.5\n}";
        for (from, to) in [(vec![], vec![A]), (vec![A, B], vec![C])] {
            let text = changes(&from, &to);
            assert!(serde_json::from_str::<Value>(&text).is_ok(), "{text}");
        }
        let abc = changes(&[A], &[A, B, C]);
        assert!(same(&abc, &changes(&[A], &[C, A, B])));
        assert!(same(&changes(&[C, B], &[]), &changes(&[B, C], &[])));
        // A different content, number of occurrences, or side still fails.
        assert!(!same(&abc, &changes(&[A], &[A, B, B])));
        assert!(!same(&abc, &changes(&[A], &[A, B])));
        assert!(!same(&changes(&[], &[A, A, B]), &changes(&[], &[A, B, B])));
        assert!(!same(&changes(&[A], &[B]), &changes(&[B], &[A])));
        // Text outside the element order stays strict.
        assert!(!same(
            &abc,
            &abc.replace("\"title\": \"a\"", "\"title\": \"z\"")
        ));
        assert!(!same(&abc, &abc.replace(",\n{", ", {")));
        // New or deleted document: its list does not come from a `set`, so its order is compared too.
        let new = |v: &[&str]| changes(&[], v).replacen("[]", "\"\"", 1);
        assert!(serde_json::from_str::<Value>(&new(&[A, B])).is_ok());
        assert!(!same(&new(&[A, B]), &new(&[B, A])));
        // Lists that are not child rows are not touched either, and text that is not JSON is left alone.
        assert!(!same(
            &changes(&["1"], &["1", "2"]),
            &changes(&["1"], &["2", "1"])
        ));
        assert!(!same("[1, 2", "[2, 1"));
        assert_eq!(sort_change_sets("null"), None);
    }

    #[test]
    fn unordered_sets_only_permission_log_changes() {
        let cfg: Config = serde_yaml_ng::from_str(
            "tables: { tabPermission Log: { unordered_sets: [changes, status], reason: r }, tabVersion: { unordered_sets: [changes], reason: r } }",
        )
        .unwrap();
        let p = cfg.problems(None);
        assert_eq!(p.len(), 2, "{p:?}");
        assert!(p[0].contains("tabPermission Log: unordered_sets `status` is only for"));
        assert!(p[1].contains("tabVersion: unordered_sets `changes` is only for"));
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scenarios");
        let repo = Config::load(&root).unwrap();
        let used: Vec<_> = repo
            .tables
            .iter()
            .filter(|(_, r)| !r.unordered_sets.is_empty())
            .map(|(t, r)| (t.as_str(), r.unordered_sets.join(",")))
            .collect();
        assert_eq!(used, [("tabPermission Log", "changes".to_owned())]);
    }

    /// K-M6-78: only the order of roles within one parent is ignored.
    #[test]
    fn workflow_action_roles_set_per_parent() {
        let r: TableRule =
            serde_yaml_ng::from_str("{ unordered_children: [role], reason: r }").unwrap();
        // Row (parent, idx, role).
        let normalized = |entry: &[(&str, i64, &str)]| {
            let mut rows: Vec<DumpRow> = entry
                .iter()
                .map(|(parent, idx, role)| {
                    let idx_text = idx.to_string();
                    let mut d = row(&[
                        ("parent", Some(parent)),
                        ("idx", Some(&idx_text)),
                        ("role", Some(role)),
                    ]);
                    d.key.idx = Some(*idx);
                    d
                })
                .collect();
            apply_rule(&mut rows, &r, None, |m| panic!("{m}"));
            db::finish(&mut rows, &|s: &str| s.to_owned())
        };
        let reference = normalized(&[
            ("p1", 1, "A"),
            ("p1", 2, "B"),
            ("p2", 1, "C"),
            ("p2", 2, "A"),
        ]);
        // The order of roles within one parent, and the order of the query's rows.
        assert_eq!(
            reference,
            normalized(&[
                ("p2", 1, "A"),
                ("p1", 1, "B"),
                ("p2", 2, "C"),
                ("p1", 2, "A")
            ])
        );
        for (case, entry) in [
            (
                "hilang",
                &[("p1", 1, "A"), ("p2", 1, "C"), ("p2", 2, "A")][..],
            ),
            (
                "extra",
                &[
                    ("p1", 1, "A"),
                    ("p1", 2, "B"),
                    ("p1", 3, "C"),
                    ("p2", 1, "C"),
                    ("p2", 2, "A"),
                ],
            ),
            (
                "duplicate",
                &[
                    ("p1", 1, "A"),
                    ("p1", 2, "A"),
                    ("p2", 1, "C"),
                    ("p2", 2, "A"),
                ],
            ),
            (
                "lain",
                &[
                    ("p1", 1, "A"),
                    ("p1", 2, "D"),
                    ("p2", 1, "C"),
                    ("p2", 2, "A"),
                ],
            ),
            (
                "parent swapped",
                &[
                    ("p2", 1, "A"),
                    ("p2", 2, "B"),
                    ("p1", 1, "C"),
                    ("p1", 2, "A"),
                ],
            ),
            (
                "role moved to another parent",
                &[
                    ("p1", 1, "A"),
                    ("p1", 2, "C"),
                    ("p2", 1, "B"),
                    ("p2", 2, "A"),
                ],
            ),
            (
                "idx is not 1..n",
                &[
                    ("p1", 1, "A"),
                    ("p1", 3, "B"),
                    ("p2", 1, "C"),
                    ("p2", 2, "A"),
                ],
            ),
            (
                "duplicate idx",
                &[
                    ("p1", 1, "A"),
                    ("p1", 1, "B"),
                    ("p2", 1, "C"),
                    ("p2", 2, "A"),
                ],
            ),
        ] {
            assert_ne!(reference, normalized(entry), "{case}");
        }
        // Without this rule the order of roles is compared too.
        let plain = |role: [&str; 2]| {
            let mut rows = role.map(|r| row(&[("parent", Some("p1")), ("role", Some(r))]));
            apply_rule(&mut rows, &TableRule::default(), None, |m| panic!("{m}"));
            rows.map(|r| r.values)
        };
        assert_ne!(plain(["A", "B"]), plain(["B", "A"]));
    }

    #[test]
    fn unordered_children_only_registered_tables() {
        let cfg: Config = serde_yaml_ng::from_str(
            "tables: { tabWorkflow Action Permitted Role: { unordered_children: [role, idx], reason: r }, tabHas Role: { unordered_children: [role], reason: r } }",
        )
        .unwrap();
        let p = cfg.problems(None);
        assert_eq!(p.len(), 2, "{p:?}");
        assert!(
            p.iter()
                .any(|m| m.contains("unordered_children `idx` is only for"))
        );
        assert!(
            p.iter()
                .any(|m| m.contains("tabHas Role: unordered_children `role` is only for"))
        );
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scenarios");
        let repo = Config::load(&root).unwrap();
        let used: BTreeMap<_, _> = repo
            .tables
            .iter()
            .filter(|(_, r)| !r.unordered_children.is_empty())
            .map(|(t, r)| (t.as_str(), r.unordered_children.join(",")))
            .collect();
        let allowed: BTreeMap<_, _> = CHILD_SET_COLUMNS
            .iter()
            .map(|(t, columns)| (*t, columns.join(",")))
            .collect();
        assert_eq!(used, allowed);
    }

    /// K-M6-88: only the order of recipients within one queue entry is ignored; status and error move with their
    /// recipient.
    #[test]
    fn email_queue_recipients_set_per_queue() {
        let r: TableRule = serde_yaml_ng::from_str(
            "{ unordered_children: [recipient, status, error], reason: r }",
        )
        .unwrap();
        // Row (parent, idx, recipient, status, error).
        type ChildRow<'a> = (&'a str, i64, &'a str, &'a str, Option<&'a str>);
        let normalized = |entry: &[ChildRow]| {
            let mut rows: Vec<DumpRow> = entry
                .iter()
                .map(|(parent, idx, recipient, status, error)| {
                    let idx_text = idx.to_string();
                    let mut d = row(&[
                        ("parent", Some(parent)),
                        ("idx", Some(&idx_text)),
                        ("recipient", Some(recipient)),
                        ("status", Some(status)),
                        ("error", *error),
                    ]);
                    d.key.idx = Some(*idx);
                    d
                })
                .collect();
            apply_rule(&mut rows, &r, None, |m| panic!("{m}"));
            db::finish(&mut rows, &|s: &str| s.to_owned())
        };
        let (sent, not) = ("Sent", "Not Sent");
        let reference = normalized(&[
            ("q1", 1, "a", sent, None),
            ("q1", 2, "b", not, Some("550")),
            ("q2", 1, "a", sent, None),
        ]);
        assert_eq!(
            reference,
            normalized(&[
                ("q2", 1, "a", sent, None),
                ("q1", 1, "b", not, Some("550")),
                ("q1", 2, "a", sent, None),
            ])
        );
        let q2: ChildRow = ("q2", 1, "a", sent, None);
        for (case, entry) in [
            (
                "status on another recipient",
                vec![("q1", 1, "a", not, None), ("q1", 2, "b", sent, Some("550"))],
            ),
            (
                "error on another recipient",
                vec![("q1", 1, "a", sent, Some("550")), ("q1", 2, "b", not, None)],
            ),
            ("hilang", vec![("q1", 1, "a", sent, None)]),
            (
                "extra",
                vec![
                    ("q1", 1, "a", sent, None),
                    ("q1", 2, "b", not, Some("550")),
                    ("q1", 3, "c", sent, None),
                ],
            ),
            (
                "duplicate",
                vec![("q1", 1, "a", sent, None), ("q1", 2, "a", sent, None)],
            ),
            (
                "idx is not 1..n",
                vec![("q1", 1, "a", sent, None), ("q1", 3, "b", not, Some("550"))],
            ),
        ] {
            let all: Vec<ChildRow> = entry.into_iter().chain([q2]).collect();
            assert_ne!(reference, normalized(&all), "{case}");
        }
    }

    /// K-M6-123: only the order of links within one Communication is ignored; the DocType, name, and title move
    /// together.
    #[test]
    fn communication_links_set_per_email() {
        let r: TableRule = serde_yaml_ng::from_str(
            "{ unordered_children: [link_doctype, link_name, link_title], reason: r }",
        )
        .unwrap();
        // Row (parent, idx, DocType, name, title).
        type ChildRow<'a> = (&'a str, i64, &'a str, &'a str, Option<&'a str>);
        let normalized = |entry: &[ChildRow]| {
            let mut rows: Vec<DumpRow> = entry
                .iter()
                .map(|(parent, idx, doctype, name, title)| {
                    let idx_text = idx.to_string();
                    let mut d = row(&[
                        ("parent", Some(parent)),
                        ("idx", Some(&idx_text)),
                        ("link_doctype", Some(doctype)),
                        ("link_name", Some(name)),
                        ("link_title", *title),
                    ]);
                    d.key.idx = Some(*idx);
                    d
                })
                .collect();
            apply_rule(&mut rows, &r, None, |m| panic!("{m}"));
            db::finish(&mut rows, &|s: &str| s.to_owned())
        };
        let reference = normalized(&[
            ("c1", 1, "Contact", "Budi", Some("Budi")),
            ("c1", 2, "ToDo", "t1", None),
        ]);
        assert_eq!(
            reference,
            normalized(&[
                ("c1", 1, "ToDo", "t1", None),
                ("c1", 2, "Contact", "Budi", Some("Budi")),
            ])
        );
        for (case, entry) in [
            (
                "title on another link",
                vec![
                    ("c1", 1, "Contact", "Budi", None),
                    ("c1", 2, "ToDo", "t1", Some("Budi")),
                ],
            ),
            (
                "name on another DocType",
                vec![
                    ("c1", 1, "Contact", "t1", Some("Budi")),
                    ("c1", 2, "ToDo", "Budi", None),
                ],
            ),
            ("hilang", vec![("c1", 1, "Contact", "Budi", Some("Budi"))]),
            (
                "moved to another email",
                vec![
                    ("c1", 1, "Contact", "Budi", Some("Budi")),
                    ("c2", 1, "ToDo", "t1", None),
                ],
            ),
        ] {
            assert_ne!(reference, normalized(&entry), "{case}");
        }
    }

    /// The columns must be listed in full: without `status`, a status could move to another recipient unseen.
    #[test]
    fn unordered_children_requires_full_list() {
        let check = |table_column: &str| {
            let cfg: Config = serde_yaml_ng::from_str(&format!(
                "tables: {{ tabEmail Queue Recipient: {{ unordered_children: [{table_column}], reason: r }} }}"
            ))
            .unwrap();
            cfg.problems(None)
        };
        assert_eq!(check("recipient, status, error"), Vec::<String>::new());
        for table_column in ["recipient", "status, recipient, error"] {
            let p = check(table_column);
            assert_eq!(p.len(), 1, "{p:?}");
            assert!(p[0].contains("must be [recipient, status, error]"), "{p:?}");
        }
        assert_eq!(check("recipient, status, error, idx").len(), 1);
    }

    #[test]
    fn decrypt_invalid_only_registered_literal_tokens() {
        // G1 M5: fixture v5 `kt5-badtoken` (`seed.py:BADTOKEN`, another key) is in `__Auth` on both sides. Only a token
        // that is listed exactly is left literal; other tokens that fail (e.g. Karat encrypts a new row with the wrong
        // key) are still reported, also when another token in the same column was decrypted.
        const FKEY: &str = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8=";
        const TOKEN: &str = "gAAAAABlU_EAAAAAAAAAAAAAAAAAAAAAAE-VLv1LmmtoHIRfNyl-r0pd4BTUDge3N2cswX8ewqgIY9b0Ah0KnXkZwNY3R7WskQ==";
        const BAD: &str = "gAAAAABpLiwAAAAAAAAAAAAAAAAAAAAAABvOxqql6glKC3nYSR_dSWFpp3hY5QDzeYspJ4YmfBqnB9C2_fxGaDsvJeCNenZrFjOXW_LPvUmrX2gOgJJJ5oc=";
        // One character in the middle of TOKEN is changed (the HMAC fails). The last character before `==` cannot be
        // used: the base64 decoder drops its low bits, so the token would stay valid.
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
        // Another token with the wrong key among tokens that succeed: still reported.
        let mut rows = vec![row(TOKEN), row(BAD), row(other)];
        apply_rule(&mut rows, &r, Some(FKEY), |m| notes.push(m));
        assert_eq!(notes, ["decrypt `password` row 2: InvalidToken"]);
        assert_eq!(rows[2].values["password"], json!(other));
        // A listed token that can be decrypted: a stale rule, reported, the value stays literal.
        let r: TableRule = serde_yaml_ng::from_str(&format!(
            "{{ decrypt: [password], decrypt_invalid: ['{TOKEN}'], reason: r }}"
        ))
        .unwrap();
        let mut notes = Vec::new();
        let mut rows = vec![row(TOKEN)];
        apply_rule(&mut rows, &r, Some(FKEY), |m| notes.push(m));
        assert_eq!(notes.len(), 1, "{notes:?}");
        assert!(notes[0].contains("stale rule"), "{notes:?}");
        assert_eq!(rows[0].values["password"], json!(TOKEN));
        // Schema validation.
        let cfg: Config = serde_yaml_ng::from_str(
            "tables:\n  a: { decrypt_invalid: [gAAAAAx], reason: r }\n  b: { decrypt: [p], decrypt_invalid: [xyz], reason: r }\n",
        )
        .unwrap();
        let errs = cfg.problems(None);
        assert!(
            errs.iter()
                .any(|e| e.contains("a: decrypt_invalid without decrypt")),
            "{errs:?}"
        );
        assert!(
            errs.iter()
                .any(|e| e.contains("b: decrypt_invalid `xyz` is not a Fernet token")),
            "{errs:?}"
        );
    }

    #[test]
    fn repo_rule_auth_decrypt_invalid_matches_seed_badtoken() {
        // `__Auth.decrypt_invalid` in `scenarios/write/dbdiff.yaml` = exactly `seed.py:BADTOKEN`, and that token really
        // cannot be decrypted with the fixture's `encryption_key` (CLAUDE.md), so the rule is not stale.
        let cfg: Config =
            serde_yaml_ng::from_str(include_str!("../../../scenarios/write/dbdiff.yaml")).unwrap();
        let seed = include_str!("../../../oracle/apps/karat_fixtures/karat_fixtures/seed.py");
        let r = &cfg.tables["__Auth"];
        assert_eq!(r.decrypt_invalid.len(), 1);
        let t = &r.decrypt_invalid[0];
        assert!(
            seed.contains(&format!("\"{t}\"")),
            "BADTOKEN in seed.py changed"
        );
        assert_eq!(
            karat_auth::crypto::fernet_decrypt(t, "a2FyYXQtZml4dHVyZS12Mi1lbmNyeXB0aW9uLWtleSE="),
            Err(karat_auth::crypto::DecryptError::InvalidToken)
        );
    }

    #[test]
    fn repo_rule_deleted_document_file_optimize_dev35_is_narrow() {
        // G5 (S18b, run `20261212T232153Z`): `tabDeleted Document` in `scenarios/write/dbdiff.yaml` only masks the
        // range `content_hash`..`file_size` of File `e2e-*-opt.jpg` (`write/file/optimize_file`, DEV-35); Deleted
        // Documents of other Files are still compared in full.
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

    #[test]
    fn repo_rule_deleted_document_email_only_random_part() {
        // Full CI `20261227T111441Z`: Email Queue and Communication deleted by `undo_email_send` hold the MIME in the
        // JSON `data`. What is random per send is equal on both sides after the rules; other content and its domain
        // stay visible.
        let cfg: Config =
            serde_yaml_ng::from_str(include_str!("../../../scenarios/write/dbdiff.yaml")).unwrap();
        let r = &cfg.tables["tabDeleted Document"];
        let queue = |boundary: &str, id: &str, date: &str, to: &str, body: &str| {
            let mime = format!(
                "Content-Type: multipart/mixed; boundary=\"==============={boundary}==\"\r\nMIME-Version: 1.0\r\n\
                 Message-Id: <{id}>\r\nTo: {to}\r\nDate: {date}\r\n\r\n--==============={boundary}==\r\n\r\n{body}\r\n\
                 --==============={boundary}==--\r\n"
            );
            json!({"doctype": "Email Queue", "message": mime, "message_id": id}).to_string()
        };
        // `frappe.as_json` writes a space after the colon; `serde_json` does not.
        let queue = |b: &str, id: &str, date: &str, to: &str, body: &str| {
            queue(b, id, date, to, body).replace("\"message_id\":", "\"message_id\": ")
        };
        let base = queue(
            "2010467769920935561",
            "179837362175.12.17050497051515451445@situs",
            "Sun, 27 Dec 2026 12:13:41 +0000",
            "a@contoh.id",
            "Isi",
        );
        let random_email = |id: &str, to: &str, body: &str| {
            queue(
                "5609067158554603417",
                id,
                "Sun, 27 Dec 2026 12:13:42 +0000",
                to,
                body,
            )
        };
        let id = "179837362172.3596988.11976520189573840740@situs";
        let mut rows: Vec<DumpRow> = [
            base,
            random_email(id, "a@contoh.id", "Isi"),
            random_email(id, "b@contoh.id", "Isi"),
            random_email(id, "a@contoh.id", "Lain"),
            random_email(&id.replace("situs", "lain"), "a@contoh.id", "Isi"),
            random_email("", "a@contoh.id", "Isi"),
        ]
        .iter()
        .map(|data| row(&[("data", Some(data.as_str()))]))
        .collect();
        apply_rule(&mut rows, r, None, |m| panic!("{m}"));
        assert_eq!(rows[0].values, rows[1].values);
        for diff in &rows[2..] {
            assert_ne!(rows[0].values, diff.values);
        }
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

        // Different content, and a table that changes on only one side.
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
                .any(|l| l == "dbdiff: tables changed only in oracle: tabVersion"),
            "{lines:?}"
        );
        assert!(
            lines
                .iter()
                .any(|l| l.contains("qty") && l.contains("\"1\"") && l.contains("\"2\"")),
            "{lines:?}"
        );

        // An `exclude` table is not reported.
        let cfg: Config =
            serde_yaml_ng::from_str("tables: { tabVersion: { exclude: true, reason: r } }")
                .unwrap();
        db_.tables.get_mut("tabKT Simple").unwrap().added[0]
            .values
            .insert("qty".into(), json!("1"));
        let lines = cmp(&da, &db_, &cfg, SideNorm::default(), SideNorm::default());
        assert!(lines.is_empty(), "{lines:?}");
    }

    /// Review G2 E-1: a name of 10 digits vs 10 hex in the `name` column is only paired for `tabFile` rows (columns
    /// `file_url`/`file_name`); rows of other tables are still reported as different.
    #[test]
    fn numeric_file_name_only_for_tabfile_rows() {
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

    /// Difference of one table that holds the new rows `rows` (`name`, `creation`, `idx`).
    fn added(table: &str, rows: &[(String, String)]) -> Delta {
        let rows = rows.iter().enumerate().map(|(i, (name, creation))| {
            let idx = i.to_string();
            row(&[
                ("name", Some(name)),
                ("creation", Some(creation)),
                ("idx", Some(&idx)),
            ])
        });
        let mut d = Delta::default();
        d.tables.insert(
            table.into(),
            TableDelta {
                removed: vec![],
                added: rows.collect(),
            },
        );
        d
    }

    /// Three rows whose names have letters, then one row named `last`, with `creation` rising to `at`.
    fn named(at: &str, seeds: [&str; 3], last: &str) -> Vec<(String, String)> {
        let jkt = 7 * 36_000;
        let early = |i: usize| format!("2026-12-12 17:39:0{i}.100000");
        let mut v: Vec<(String, String)> = seeds
            .iter()
            .enumerate()
            .map(|(i, r)| (hash_name_at(&early(i), jkt, r), early(i)))
            .collect();
        v.push((last.to_owned(), at.to_owned()));
        v
    }

    /// An all-digit name whose time prefix matches the `creation` of its row is recognized in the per-scenario dbdiff
    /// as in the full dbdiff, on either side, without shifting the `<Hn>` numbers of the rows after it.
    #[test]
    fn numeric_names_with_time_evidence_paired_per_scenario() {
        let jkt = 7 * 36_000;
        let at = digit_prefix_creation(jkt);
        let digits = hash_name_at(&at, jkt, "1991587");
        assert!(digits.bytes().all(|b| b.is_ascii_digit()), "{digits}");
        let after = "2026-12-12 18:59:59.100000";
        let mut a = named(&at, ["k1m2n3p", "q4r5s6t", "u7v8a9b"], &digits);
        a.push((hash_name_at(after, jkt, "a1a1a1a"), after.to_owned()));
        let letters = hash_name_at(&at, jkt, "abcdefg");
        let mut b = named(&at, ["c1d2e3f", "g4h5i6j", "k7l8m9n"], &letters);
        b.push((hash_name_at(after, jkt, "b2b2b2b"), after.to_owned()));
        let cfg = Config::default();
        let run = |x: &Delta, y: &Delta| cmp(x, y, &cfg, SideNorm::default(), SideNorm::default());
        let (da, db_) = (added("tabKT Izin", &a), added("tabKT Izin", &b));
        assert_eq!(run(&da, &db_), Vec::<String>::new());
        assert_eq!(run(&db_, &da), Vec::<String>::new());
        // Evidence is computed per side: a side that does not hold the name gets no evidence.
        let [ea, eb] = delta_timed_digit_evidence([&da, &db_], &cfg);
        assert_eq!((ea.len(), eb.len()), (1, 0), "{ea:?} {eb:?}");
    }

    /// A 10-digit number without time evidence stays literal in the per-scenario dbdiff: the prefix does not match,
    /// there are fewer than three comparison names in the same table (other tables do not count), or the number is also
    /// on the other side.
    #[test]
    fn ten_digit_number_without_evidence_stays_visible_per_scenario() {
        let jkt = 7 * 36_000;
        let at = digit_prefix_creation(jkt);
        let digits = hash_name_at(&at, jkt, "1991587");
        let letters = hash_name_at(&at, jkt, "abcdefg");
        let b = named(&at, ["c1d2e3f", "g4h5i6j", "k7l8m9n"], &letters);
        let cfg = Config::default();
        let run = |x: &Delta, y: &Delta| cmp(x, y, &cfg, SideNorm::default(), SideNorm::default());
        let shown = |x: &Delta, y: &Delta, token: &str| {
            let lines = run(x, y);
            let literal = |l: &String| l.contains("tabKT Izin") && l.contains(token);
            assert!(lines.iter().any(literal), "{lines:?}");
        };
        // The time prefix does not match `creation`.
        let first = if digits.starts_with('0') {
            "999"
        } else {
            "000"
        };
        let off = format!("{first}{}", &digits[3..]);
        let a = named(&at, ["k1m2n3p", "q4r5s6t", "u7v8a9b"], &off);
        shown(&added("tabKT Izin", &a), &added("tabKT Izin", &b), &off);
        // Two comparison names in its table; names with letters in another table are no comparison.
        let a = named(&at, ["k1m2n3p", "q4r5s6t", "u7v8a9b"], &digits);
        let split = |rows: &[(String, String)]| {
            let mut d = added("tabKT Izin", &rows[1..]);
            d.tables.extend(added("tabKT Lain", &rows[..1]).tables);
            d
        };
        shown(&split(&a), &split(&b), &digits);
        // The same token is in the difference of the other side (here a column value of another table): no evidence.
        let mut other = added("tabKT Izin", &b);
        let mut mine = added("tabKT Izin", &a);
        for d in [&mut mine, &mut other] {
            let note = added("tabKT Catatan", &[(digits.clone(), at.clone())]);
            d.tables.extend(note.tables);
        }
        shown(&mine, &other, &digits);
    }

    /// L7-05: different datetimes in aligned positions both become `<TSn>`; their drift is still reported from the raw
    /// values (as in `expect_same`/`db_check`), and a difference within the limit is not reported.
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
        // Side B shifts posting_dt by 7 hours (e.g. a time zone conversion); creation differs by only 2 seconds.
        let db_ = mk("2026-12-01 17:00:00", "2026-12-08 10:00:02.000001");
        let lines = cmp(&da, &db_, &cfg, SideNorm::default(), SideNorm::default());
        assert!(
            lines
                .iter()
                .any(|l| l.contains("posting_dt")
                    && l.contains("timestamp shifted by 25200 seconds")),
            "{lines:?}"
        );
        assert!(!lines.iter().any(|l| l.contains("creation")), "{lines:?}");
        // Within the limit (4 seconds): passes.
        let db_ = mk("2026-12-01 10:00:04", "2026-12-08 10:00:02.000001");
        let lines = cmp(&da, &db_, &cfg, SideNorm::default(), SideNorm::default());
        assert!(lines.is_empty(), "{lines:?}");
        // Other content differences are reported as is (without an extra drift line).
        let mut db_ = mk("2026-12-01 17:00:00", "2026-12-08 10:00:02.000001");
        db_.tables.get_mut("tabKT Validate").unwrap().added[0]
            .values
            .insert("name".into(), json!("tidak-hash"));
        let lines = cmp(&da, &db_, &cfg, SideNorm::default(), SideNorm::default());
        assert!(!lines.is_empty());
        assert!(!lines.iter().any(|l| l.contains("shifted")), "{lines:?}");
    }

    /// L7-05 in the full dbdiff: a `tabUser.last_login` that is shifted by 7 hours is visible even though the `<TSn>`
    /// tokens are equal.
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
                .any(|l| l.starts_with("dbdiff[tabUser][0].last_login: timestamp shifted")),
            "{d:?}"
        );
        assert!(run("2026-12-07 11:39:21", "2026-12-07 11:39:23").is_empty());
    }

    // --- K-G1-4: cross-table evidence of hash names in the full dbdiff (K29 style) ---------------------------

    /// `Deleted` Comment row (`delete_doc.py: insert_feed`): the name of the deleted document is only inside `subject`.
    fn deleted_comment(name: &str, subject: &str) -> DumpRow {
        row(&[
            ("name", Some(name)),
            ("creation", Some("2026-12-11 13:20:00.000001")),
            ("comment_type", Some("Deleted")),
            ("reference_doctype", Some("KT Owned")),
            ("subject", Some(subject)),
        ])
    }

    /// `tabDeleted Document` row (`delete_doc.py: add_to_deleted_document`): `deleted_name` = the whole name.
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

    /// `tabDocField` rows of the schema (equal on both sides except `extra`).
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

    /// Full dbdiff without a DB (cross-table evidence + [`full_table`] per table, the order of `tables` is kept).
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

    /// (b) CI G1 failure `20261211T131807Z`: two names without digits that only occur in `tabComment.subject` are
    /// recognized through `tabDeleted Document.deleted_name`, also when `tabComment` is processed first. Without
    /// cross-table evidence (`full_table` alone) the false difference shows up.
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
            "no cross-table evidence: {lone:?}"
        );
    }

    /// (a) A 10-letter schema word of `a-v` (fieldname `references`/`parameters` in `tabDocField` on both sides) is no
    /// evidence: "Missing references" vs "Missing parameters" stay different, also when the word becomes the name of a
    /// new row on one side (literal on the other side).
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
        // The word becomes the whole name of a new row on one side: still literal on the other side, so no evidence.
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

    /// (c) A new name on only one side, while the other side has a 10-letter dictionary word in the same position (a
    /// whole value in another table, but not a name column of a new row): the difference stays visible.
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

    /// (d) A 10-digit number in a name column of a new row is no evidence: it stays literal, the difference is visible.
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

    /// A `tabDeleted Document` row of a File named `deleted`, as `delete_doc.py: add_to_deleted_document` writes it.
    fn deleted_file(name: &str, deleted: &str, doctype: &str, folder: i64) -> DumpRow {
        let data =
            json!({"doctype": doctype, "name": deleted, "is_folder": folder, "file_name": "a.txt"});
        row(&[
            ("name", Some(name)),
            ("creation", Some("2026-12-29 09:40:00.000002")),
            ("deleted_name", Some(deleted)),
            ("deleted_doctype", Some("File")),
            ("data", Some(&data.to_string())),
        ])
    }

    /// K-M6-147 (CI run `20261229T020019Z`, segment before `write/file/remove_attach_non_str`): both names of a deleted
    /// File are all digits. The table is the evidence, also for a File that is still there, and the name is recognized
    /// in the other tables.
    #[test]
    fn two_all_digit_file_names_in_a_dbdiff() {
        let (x, y) = ("9424509454", "1459442450");
        let deleted = |a: DumpRow, b: DumpRow| vec![("tabDeleted Document", vec![a], vec![b])];
        let rep = full_run(deleted(
            deleted_file("1a2b3c4d5e", x, "File", 0),
            deleted_file("1a2b3c4d6f", y, "File", 0),
        ));
        assert!(rep.lines.is_empty(), "{:?}", rep.lines);

        let file = |name: &str, folder: &str| {
            row(&[
                ("name", Some(name)),
                ("is_folder", Some(folder)),
                ("file_name", Some("a.txt")),
            ])
        };
        let comment = |n: &str, f: &str| deleted_comment(n, &format!("File {f}"));
        let kept = |folder: &str| {
            vec![
                (
                    "tabComment",
                    vec![comment("0c1d2e3f4g", x)],
                    vec![comment("0c1d2e3f5h", y)],
                ),
                ("tabFile", vec![file(x, folder)], vec![file(y, folder)]),
            ]
        };
        let rep = full_run(kept("0"));
        assert!(rep.lines.is_empty(), "{:?}", rep.lines);

        // A folder, another DocType inside `data`, and a number that the other side also holds stay literal.
        let same = |a: DumpRow, b: DumpRow| {
            let mut t = deleted(a, b);
            t.push((
                "tabKT Note",
                vec![],
                vec![row(&[("name", Some("n1")), ("note", Some(x))])],
            ));
            t
        };
        for (what, tables) in [
            ("folder", kept("1")),
            (
                "deleted folder",
                deleted(
                    deleted_file("1a2b3c4d5e", x, "File", 1),
                    deleted_file("1a2b3c4d6f", y, "File", 1),
                ),
            ),
            (
                "other data",
                deleted(
                    deleted_file("1a2b3c4d5e", x, "KT Series", 0),
                    deleted_file("1a2b3c4d6f", y, "KT Series", 0),
                ),
            ),
            (
                "seen on the other side",
                same(
                    deleted_file("1a2b3c4d5e", x, "File", 0),
                    deleted_file("1a2b3c4d6f", y, "File", 0),
                ),
            ),
        ] {
            let rep = full_run(tables);
            assert!(
                rep.lines.iter().any(|l| l.contains(x)),
                "{what}: {:?}",
                rep.lines
            );
        }

        // The per-scenario dbdiff has the same evidence, for a File that was added and for one that was removed.
        let delta = |removed: Vec<DumpRow>, added: Vec<DumpRow>| {
            let mut d = Delta::default();
            d.tables
                .insert("tabFile".into(), TableDelta { removed, added });
            d
        };
        let cfg = Config::default();
        for (a, b) in [
            (
                delta(vec![], vec![file(x, "0")]),
                delta(vec![], vec![file(y, "0")]),
            ),
            (
                delta(vec![file(x, "0")], vec![]),
                delta(vec![file(y, "0")], vec![]),
            ),
        ] {
            let lines = cmp(&a, &b, &cfg, SideNorm::default(), SideNorm::default());
            assert_eq!(lines, Vec::<String>::new());
        }
    }

    /// The limit of [`refresh_stats`]: more than 10% away from the real number of rows.
    #[test]
    fn statistics_are_off_above_ten_percent() {
        for (real, estimate, off) in [
            (73, 73, false),
            (73, 0, true),
            (73, 51, true),
            (12, 13, false),
            (12, 24, true),
            (1, 0, true),
            (0, 0, false),
            (0, 1, true),
            (4_000, 4_104, false),
        ] {
            assert_eq!(stats_off(real, estimate), off, "{real} {estimate}");
        }
    }

    /// A `make_autoname("hash")` name for a row with `creation` `c` (wall clock in the site's time zone, `offset_ds`
    /// from UTC): the time prefix from the epoch as in `_get_timestamp_prefix`, then `rest` (7 characters).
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

    /// The first second after 17.40 whose name time prefix is all digits.
    fn digit_prefix_creation(offset_ds: i64) -> String {
        (0..3_600)
            .map(|i| format!("2026-12-12 17:{:02}:{:02}.100000", 40 + i / 60 % 20, i % 60))
            .find(|c| {
                hash_name_at(c, offset_ds, "")
                    .bytes()
                    .all(|b| b.is_ascii_digit())
            })
            .unwrap()
    }

    /// G4 dress rehearsal (`20261212T173313Z`): an all-digit oracle hash name (`tabActivity Log` `3902533522`) in the
    /// full dbdiff is paired when its time prefix matches the `creation` of its row like the names with letters in the
    /// same table (Asia/Jakarta, UTC+7); without that evidence the `<Hn>` numbers after it shift.
    #[test]
    fn full_dbdiff_timed_digit_hash_name() {
        let jkt = 7 * 36_000;
        assert_eq!(creation_ds("1970-01-01 00:00:01.25"), Some(12));
        assert_eq!(
            creation_ds("2026-12-12 17:40:01"),
            creation_ds("2026-12-12 17:40:01.0")
        );
        assert_eq!(creation_ds("bukan tanggal"), None);
        let digit_c = digit_prefix_creation(jkt);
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
        // The letter evidence does not change: digits do not go into full_hash_evidence.
        let [eh, _] = full_hash_evidence(&[[a.as_slice(), b.as_slice()]]);
        assert!(!eh.contains(&oracle_digit), "{eh:?}");
        let rep = full_run(vec![("tabActivity Log", a.clone(), b.clone())]);
        assert!(rep.lines.is_empty(), "{:?}", rep.lines);

        // The prefix does not match creation: stays literal and different.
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

        // Fewer than three names with letters for comparison: no evidence.
        let a3: Vec<DumpRow> = a.iter().skip(1).cloned().collect();
        let b3: Vec<DumpRow> = b.iter().skip(1).cloned().collect();
        let [ea, _] = full_timed_digit_evidence(&[[a3.as_slice(), b3.as_slice()]]);
        assert!(!ea.contains(&oracle_digit), "{ea:?}");
    }

    /// Evidence only from name columns of new rows, minus the literal tokens of the other side.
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
        // `mrihimbndg` occurs literally on side B (subject), so it is no evidence on A; `kvjdeghbac` is the same row on
        // both sides; `lonelyword` is not in a name column.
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

    /// K-M6-110: the email header `X-Frappe-Site` holds the target's port, which differs between the sides. A link
    /// without a port is not treated as equal to one with a port.
    #[test]
    fn full_host_norm_masks_origin_with_and_without_port() {
        let sides = [("oracle.localhost", 8020), ("karat.localhost", 8022)].map(|(host, port)| {
            let n = full_host_norm(host, &format!("http://{host}:{port}"));
            [
                format!("X-Frappe-Site: http://{host}:{port}\nMIME-Version: 1.0"),
                format!("http://{host}/update-password"),
                format!("http://{host}:{port}1/x"),
            ]
            .map(|s| n.mask_str(&s).unwrap_or(s))
        });
        assert_eq!(sides[0][..2], sides[1][..2]);
        assert_eq!(
            sides[0][0],
            "X-Frappe-Site: <ORIGIN_PORT>\nMIME-Version: 1.0"
        );
        assert_eq!(sides[0][1], "<ORIGIN>/update-password");
        assert_ne!(sides[0][2], sides[1][2]);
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

    /// `tabSessions` row as in `sessions.py: Session.insert_session_record` (`frappe.as_json`, compact separators).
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
        // The two sides of the session tests differ by 600 seconds on purpose (a shift of <TSn> numbers), so the drift
        // check is off here; `full_table_reports_timestamp_drift` tests that check.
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

    /// Sids as sha256 (64 hex) in opposite order on the two sides.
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

    /// Desk session: `csrf_token` (`sessions.py: generate_csrf_token`, 56 hex) and `lang` after `/desk`.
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
        // The first Administrator session went through Desk: its content differs from the second session, and the sids
        // of side B are in reverse order, so a row order decided by the sid would pair different sessions.
        a[0] = desk_session(a[0].clone(), &"ab12".repeat(14));
        b[0] = desk_session(b[0].clone(), &"cd34".repeat(14));
        assert_eq!(full_cmp(SESSIONS_RULE, &a, &b), Vec::<String>::new());
        // Without the full rule: the raw sid and session_ip differ (Gate 2 finding).
        let plain = "tables: { tabSessions: { mask_columns: [status], reason: r } }";
        let d = full_cmp(plain, &a, &b);
        assert!(d.iter().any(|l| l.contains(".sid")), "{d:?}");
        assert!(d.iter().any(|l| l.contains("10.0.2.1")), "{d:?}");
    }

    #[test]
    fn full_sessions_rule_still_detects_extra_session_and_other_user() {
        let a = suite_sessions(SID_A, "10.0.2.1", 0);
        // An extra session on one side.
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
        // Different user.
        let mut b = suite_sessions(SID_B, "127.0.0.1", 600);
        b[2] = session("user_perm@example.com", SID_B[2], "127.0.0.1", "19:10:03");
        let d = full_cmp(SESSIONS_RULE, &a, &b);
        assert!(
            d.iter().any(|l| l.contains("user_perm@example.com")),
            "{d:?}"
        );
        // The status and other sessiondata keys are still compared.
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
        // An empty session_ip is not masked.
        let mut b = suite_sessions(SID_B, "127.0.0.1", 600);
        b[1] = session("Administrator", SID_B[1], "", "19:10:07");
        let d = full_cmp(SESSIONS_RULE, &a, &b);
        assert!(d.iter().any(|l| l.contains("sessiondata")), "{d:?}");
        // Timestamp relations in sessiondata stay visible (creation = last_updated on one side).
        let mut b = suite_sessions(SID_B, "127.0.0.1", 600);
        let sd = b[0].values["sessiondata"]
            .as_str()
            .unwrap()
            .replace("19:10:00.000010", "19:10:00.000020");
        b[0].values.insert("sessiondata".into(), json!(sd));
        let d = full_cmp(SESSIONS_RULE, &a, &b);
        assert!(d.iter().any(|l| l.contains("sessiondata")), "{d:?}");
        // The same sid for two rows on one side (same number) stays visible.
        let mut b = suite_sessions(SID_B, "127.0.0.1", 600);
        b[1].values.insert("sid".into(), json!(SID_B[0]));
        let d = full_cmp(SESSIONS_RULE, &a, &b);
        assert!(d.iter().any(|l| l.contains(".sid")), "{d:?}");
    }

    #[test]
    fn full_rule_only_in_full_dbdiff_and_only_tabsessions() {
        // The scenario dbdiff does not use the full rule: random sids stay different (the runner gives <SID_HASH> from
        // the cookie).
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
        // Validation: only tabSessions, not empty, placeholder names.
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
            has("tabUser: full rule (K14) is only for tabSessions"),
            "{p:?}"
        );
        assert!(
            has("number_columns.sid `sid` is not a placeholder name"),
            "{p:?}"
        );
        assert!(has("key `a\"b` is invalid"), "{p:?}");
        assert!(has("json_keys.x is empty"), "{p:?}");
        let empty: Config =
            serde_yaml_ng::from_str("tables: { tabSessions: { full: {}, reason: r } }").unwrap();
        assert!(
            empty
                .problems(None)
                .iter()
                .any(|e| e.contains("full without a rule")),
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
            // Two commands: answer `:7` to EVAL, `:1` to PUBLISH.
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
