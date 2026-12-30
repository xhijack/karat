//! DB schema fingerprints from `information_schema` (docs/m5/plan.md stage S2, M5-D18; customize.md H-C1/H-C2,
//! ci.md 7.2 O1).
//!
//! `CHECKSUM TABLE` covers row contents only: a new index, a column `MODIFY`, or an engine change does not change
//! it (customize.md 5.5). [`SchemaDump`] reads the schema of one DB from `information_schema` (TABLES, COLUMNS,
//! STATISTICS, plus the non-table objects VIEW/TRIGGER/ROUTINE/EVENT) without the DB name, so two DBs with the same
//! schema give exactly the same dump. Used for:
//!
//! - schema-aware reset ([`crate::dbdiff::plan_reset`]): tables whose fingerprint differs from the pristine DB are
//!   rebuilt (`DDL` of Custom Field, Property Setter, Customize Form in `ddl: true` scenarios);
//! - schema dbdiff (the `dbdiff (schema)` step of runner S3 and the full dbdiff): [`SchemaDump::diff`] gives a
//!   readable list of [`SchemaDelta`];
//! - the pristine DB manifest (`fixtures/pristine-v4.sums`) and the live oracle guard (fingerprint of `tabKT*`,
//!   M5-D21): per-table fingerprints [`SchemaDump::fingerprints`] (FNV-1a 64-bit over the normalised schema lines;
//!   not cryptographic, enough to detect accidental changes, stable across Rust versions).
//!
//! Upstream counterpart: `frappe/database/mariadb/schema.py: MariaDBTable.alter` and
//! `frappe/database/schema.py: DBTable.get_column_definitions`/`get_index_definitions` determine the columns and
//! indexes compared here; the dump is the same as `scripts/roundtrip.sh: schema_dump` (H10).

use crate::db::DbError;
use sqlx::Row;
use sqlx::mysql::{MySqlConnection, MySqlRow};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// Replacement for the DB name in schema text (comments, object definitions).
pub const DB_PLACEHOLDER: &str = "<DB>";

/// One column (`information_schema.COLUMNS`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColumnSchema {
    pub position: u32,
    pub name: String,
    /// `COLUMN_TYPE`, e.g. `varchar(140)`, `decimal(21,9)`, `int(11)`.
    pub column_type: String,
    pub nullable: bool,
    /// `COLUMN_DEFAULT` as is (MariaDB writes `NULL` as text for a nullable column without a default, and
    /// string literals quoted).
    pub default: Option<String>,
    pub charset: Option<String>,
    pub collation: Option<String>,
    /// `COLUMN_KEY` (`PRI`, `UNI`, `MUL`, empty).
    pub key: String,
    pub extra: String,
    pub comment: String,
}

/// One index column (`information_schema.STATISTICS`, one row per `SEQ_IN_INDEX`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexPart {
    pub seq: u32,
    pub column: String,
    pub non_unique: bool,
    pub sub_part: Option<u64>,
    pub index_type: String,
    /// `A`, `D`, or empty.
    pub collation: String,
}

/// Schema of one base table or `SEQUENCE` object.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TableSchema {
    /// `BASE TABLE` or `SEQUENCE`.
    pub table_type: String,
    pub engine: String,
    pub row_format: String,
    pub collation: String,
    pub create_options: String,
    pub comment: String,
    /// In `ORDINAL_POSITION` order.
    pub columns: Vec<ColumnSchema>,
    /// Per index name, parts in `SEQ_IN_INDEX` order.
    pub indexes: BTreeMap<String, Vec<IndexPart>>,
    /// Foreign keys (`information_schema.KEY_COLUMN_USAGE`): `<constraint> <column> -> <table>.<column>`. Frappe tables
    /// do not use them; `CREATE TABLE … LIKE` does not copy them, so reset refuses to rebuild a table that has an FK.
    pub foreign_keys: BTreeSet<String>,
}

impl TableSchema {
    /// True when the engine is not transactional (MyISAM, Aria, MEMORY, …): `START TRANSACTION WITH CONSISTENT
    /// SNAPSHOT` does not apply to it (ci.md 2.4, W4).
    pub fn non_transactional(&self) -> bool {
        self.table_type == "BASE TABLE" && !self.engine.eq_ignore_ascii_case("InnoDB")
    }

    /// Normalised schema lines (tab-separated, the format of `scripts/roundtrip.sh: schema_dump` per table).
    pub fn lines(&self, table: &str) -> Vec<String> {
        let mut out = vec![format!(
            "T\t{table}\t{}\t{}\t{}\t{}\t{}\t{}",
            self.table_type,
            self.engine,
            self.row_format,
            self.collation,
            self.create_options,
            self.comment
        )];
        for c in &self.columns {
            out.push(format!("C\t{table}\t{}", column_text(c)));
        }
        for (name, parts) in &self.indexes {
            out.push(format!("I\t{table}\t{name}\t{}", index_text(parts)));
        }
        for fk in &self.foreign_keys {
            out.push(format!("F\t{table}\t{fk}"));
        }
        out
    }

    /// FNV-1a 64-bit fingerprint (16 hex digits) over [`TableSchema::lines`] without the table name: two tables with
    /// the same schema have the same fingerprint.
    pub fn fingerprint(&self) -> String {
        let mut h = Fnv64::new();
        for l in self.lines("") {
            h.write(l.as_bytes());
            h.write(b"\n");
        }
        format!("{:016x}", h.finish())
    }
}

/// Schema of one DB without its DB name.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SchemaDump {
    /// Base tables and `SEQUENCE` by name.
    pub tables: BTreeMap<String, TableSchema>,
    /// Non-table objects (`VIEW:<name>`, `TRIGGER:<name>`, `PROCEDURE:<name>`, `FUNCTION:<name>`, `EVENT:<name>`).
    /// The fixture snapshot has none (ci.md 3.4); reset refuses a DB that has them.
    pub objects: BTreeSet<String>,
}

/// Side of a [`SchemaDelta`]: the dump that calls [`SchemaDump::diff`] (`A`) or its argument (`B`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    A,
    B,
}

impl fmt::Display for Side {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Side::A => "A",
            Side::B => "B",
        })
    }
}

/// One schema difference between two DBs.
///
/// K-M5-73 (a) (review G4 G4E-1): the scenario-level schema dbdiff compares the delta lines of the oracle side and
/// the Karat side against the same pristine DB (`runner.rs:schema_report`), so columns and tables that exist in
/// only one DB must carry their definition. Without that, a column added by a scenario (Custom Field,
/// `rename_fieldname`) with a different type, NULL, default, or position per side gives the same line ("column …
/// only in B") and only the full dbdiff catches it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SchemaDelta {
    /// Table exists on one side only. `fingerprint` = [`TableSchema::fingerprint`] of that table (part of the report
    /// line); `lines` = [`TableSchema::lines`] for the details ([`delta_lines`]).
    TableOnly {
        table: String,
        side: Side,
        fingerprint: String,
        lines: Vec<String>,
    },
    /// Table attributes (`table_type`, `engine`, `row_format`, `collation`, `create_options`, `comment`) differ.
    TableAttr {
        table: String,
        attr: &'static str,
        a: String,
        b: String,
    },
    /// Column exists on one side only. `detail` = position (`ORDINAL_POSITION`), the previous column, and the column
    /// definition on that side (`position 5 after \`code\`: int(11) NOT NULL default=0 …`).
    ColumnOnly {
        table: String,
        column: String,
        side: Side,
        detail: String,
    },
    /// Column definition (type, nullable, default, charset, collation, key, extra, comment) differs.
    ColumnDef {
        table: String,
        column: String,
        a: String,
        b: String,
    },
    /// Column order differs: all columns when the sets are equal, otherwise the relative order of the columns present
    /// on both sides (the position of a one-sided column is in [`SchemaDelta::ColumnOnly`]).
    ColumnOrder {
        table: String,
        a: Vec<String>,
        b: Vec<String>,
    },
    /// Index exists on one side only.
    IndexOnly {
        table: String,
        index: String,
        side: Side,
    },
    /// Index definition (columns, order, unique, `sub_part`, type) differs.
    IndexDef {
        table: String,
        index: String,
        a: String,
        b: String,
    },
    /// Non-table object exists on one side only.
    ObjectOnly { object: String, side: Side },
    /// Foreign key exists on one side only.
    ForeignKeyOnly {
        table: String,
        key: String,
        side: Side,
    },
}

impl SchemaDelta {
    /// The affected table (`None` for non-table objects).
    pub fn table(&self) -> Option<&str> {
        match self {
            SchemaDelta::TableOnly { table, .. }
            | SchemaDelta::TableAttr { table, .. }
            | SchemaDelta::ColumnOnly { table, .. }
            | SchemaDelta::ColumnDef { table, .. }
            | SchemaDelta::ColumnOrder { table, .. }
            | SchemaDelta::IndexOnly { table, .. }
            | SchemaDelta::IndexDef { table, .. }
            | SchemaDelta::ForeignKeyOnly { table, .. } => Some(table),
            SchemaDelta::ObjectOnly { .. } => None,
        }
    }
}

impl fmt::Display for SchemaDelta {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SchemaDelta::TableOnly {
                table,
                side,
                fingerprint,
                lines,
            } => write!(
                f,
                "table `{table}` only in {side} (schema fingerprint {fingerprint}, {} schema lines)",
                lines.len()
            ),
            SchemaDelta::TableAttr { table, attr, a, b } => {
                write!(f, "table `{table}` {attr}: A `{a}`, B `{b}`")
            }
            SchemaDelta::ColumnOnly {
                table,
                column,
                side,
                detail,
            } => write!(f, "column `{table}`.`{column}` only in {side}, {detail}"),
            SchemaDelta::ColumnDef {
                table,
                column,
                a,
                b,
            } => write!(f, "column `{table}`.`{column}`: A `{a}`, B `{b}`"),
            SchemaDelta::ColumnOrder { table, a, b } => write!(
                f,
                "column order `{table}`: A [{}], B [{}]",
                a.join(", "),
                b.join(", ")
            ),
            SchemaDelta::IndexOnly { table, index, side } => {
                write!(f, "index `{table}`.`{index}` only in {side}")
            }
            SchemaDelta::IndexDef { table, index, a, b } => {
                write!(f, "index `{table}`.`{index}`: A `{a}`, B `{b}`")
            }
            SchemaDelta::ObjectOnly { object, side } => write!(f, "object {object} only in {side}"),
            SchemaDelta::ForeignKeyOnly { table, key, side } => {
                write!(f, "foreign key `{table}` {key} only in {side}")
            }
        }
    }
}

impl SchemaDump {
    /// Read the schema of DB `db` through `conn` (an admin connection on the MariaDB server that holds `db`). The DB
    /// name in schema text is replaced with [`DB_PLACEHOLDER`].
    pub async fn load(conn: &mut MySqlConnection, db: &str) -> Result<SchemaDump, DbError> {
        if db.is_empty() || !db.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            return Err(DbError::BadTable(format!("DB name `{db}`")));
        }
        let norm = |s: String| s.replace(db, DB_PLACEHOLDER);
        let mut dump = SchemaDump::default();
        let rows = sqlx::query(
            "SELECT TABLE_NAME, TABLE_TYPE, ENGINE, ROW_FORMAT, TABLE_COLLATION, CREATE_OPTIONS, TABLE_COMMENT \
             FROM information_schema.TABLES WHERE TABLE_SCHEMA = ? ORDER BY TABLE_NAME",
        )
        .bind(db)
        .fetch_all(&mut *conn)
        .await?;
        for r in &rows {
            let name = text(r, 0)?;
            let kind = text(r, 1)?;
            if kind == "BASE TABLE" || kind == "SEQUENCE" {
                dump.tables.insert(
                    name,
                    TableSchema {
                        table_type: kind,
                        engine: text(r, 2)?,
                        row_format: text(r, 3)?,
                        collation: text(r, 4)?,
                        create_options: norm(text(r, 5)?),
                        comment: norm(text(r, 6)?),
                        ..TableSchema::default()
                    },
                );
            } else {
                // VIEW / SYSTEM VIEW.
                dump.objects.insert(format!("VIEW:{name}"));
            }
        }
        let rows = sqlx::query(
            "SELECT TABLE_NAME, CAST(ORDINAL_POSITION AS CHAR), COLUMN_NAME, COLUMN_TYPE, IS_NULLABLE, \
             COLUMN_DEFAULT, CHARACTER_SET_NAME, COLLATION_NAME, COLUMN_KEY, EXTRA, COLUMN_COMMENT \
             FROM information_schema.COLUMNS WHERE TABLE_SCHEMA = ? ORDER BY TABLE_NAME, ORDINAL_POSITION",
        )
        .bind(db)
        .fetch_all(&mut *conn)
        .await?;
        for r in &rows {
            let table = text(r, 0)?;
            let Some(t) = dump.tables.get_mut(&table) else {
                continue; // VIEW columns
            };
            t.columns.push(ColumnSchema {
                position: number(r, 1)?,
                name: text(r, 2)?,
                column_type: text(r, 3)?,
                nullable: text(r, 4)? == "YES",
                default: opt_text(r, 5)?.map(norm),
                charset: opt_text(r, 6)?,
                collation: opt_text(r, 7)?,
                key: text(r, 8)?,
                extra: text(r, 9)?,
                comment: norm(text(r, 10)?),
            });
        }
        let rows = sqlx::query(
            "SELECT TABLE_NAME, INDEX_NAME, CAST(SEQ_IN_INDEX AS CHAR), COLUMN_NAME, CAST(NON_UNIQUE AS CHAR), \
             CAST(SUB_PART AS CHAR), INDEX_TYPE, COLLATION \
             FROM information_schema.STATISTICS WHERE TABLE_SCHEMA = ? \
             ORDER BY TABLE_NAME, INDEX_NAME, SEQ_IN_INDEX",
        )
        .bind(db)
        .fetch_all(&mut *conn)
        .await?;
        for r in &rows {
            let table = text(r, 0)?;
            let Some(t) = dump.tables.get_mut(&table) else {
                continue;
            };
            let part = IndexPart {
                seq: number(r, 2)?,
                column: text(r, 3)?,
                non_unique: text(r, 4)? != "0",
                sub_part: opt_text(r, 5)?.and_then(|s| s.parse().ok()),
                index_type: text(r, 6)?,
                collation: text(r, 7)?,
            };
            t.indexes.entry(text(r, 1)?).or_default().push(part);
        }
        let rows = sqlx::query(
            "SELECT TABLE_NAME, CONSTRAINT_NAME, COLUMN_NAME, REFERENCED_TABLE_NAME, REFERENCED_COLUMN_NAME \
             FROM information_schema.KEY_COLUMN_USAGE \
             WHERE TABLE_SCHEMA = ? AND REFERENCED_TABLE_NAME IS NOT NULL",
        )
        .bind(db)
        .fetch_all(&mut *conn)
        .await?;
        for r in &rows {
            let table = text(r, 0)?;
            if let Some(t) = dump.tables.get_mut(&table) {
                t.foreign_keys.insert(format!(
                    "{} {} -> {}.{}",
                    text(r, 1)?,
                    text(r, 2)?,
                    text(r, 3)?,
                    text(r, 4)?
                ));
            }
        }
        for (sql, kind) in [
            (
                "SELECT TRIGGER_NAME FROM information_schema.TRIGGERS WHERE TRIGGER_SCHEMA = ?",
                Some("TRIGGER"),
            ),
            (
                "SELECT CONCAT(ROUTINE_TYPE, ':', ROUTINE_NAME) FROM information_schema.ROUTINES \
                 WHERE ROUTINE_SCHEMA = ?",
                None,
            ),
            (
                "SELECT EVENT_NAME FROM information_schema.EVENTS WHERE EVENT_SCHEMA = ?",
                Some("EVENT"),
            ),
        ] {
            let rows = sqlx::query(sql).bind(db).fetch_all(&mut *conn).await?;
            for r in &rows {
                let n = text(r, 0)?;
                dump.objects.insert(match kind {
                    Some(k) => format!("{k}:{n}"),
                    None => n,
                });
            }
        }
        Ok(dump)
    }

    /// Fingerprint per table ([`TableSchema::fingerprint`]).
    pub fn fingerprints(&self) -> BTreeMap<String, String> {
        self.tables
            .iter()
            .map(|(n, t)| (n.clone(), t.fingerprint()))
            .collect()
    }

    /// Combined fingerprint of the tables whose name starts with `prefix` (e.g. `tabKT` for the M5-D21 guard): FNV-1a
    /// over the sorted `name fingerprint` pairs. `None` when no table matches.
    pub fn combined_fingerprint(&self, prefix: &str) -> Option<String> {
        let mut h = Fnv64::new();
        let mut any = false;
        for (n, t) in self.tables.range(prefix.to_owned()..) {
            if !n.starts_with(prefix) {
                break;
            }
            any = true;
            h.write(n.as_bytes());
            h.write(b" ");
            h.write(t.fingerprint().as_bytes());
            h.write(b"\n");
        }
        any.then(|| format!("{:016x}", h.finish()))
    }

    /// All schema lines (sorted tables, then objects `O\t<object>`).
    pub fn lines(&self) -> Vec<String> {
        let mut out: Vec<String> = self.tables.iter().flat_map(|(n, t)| t.lines(n)).collect();
        out.extend(self.objects.iter().map(|o| format!("O\t{o}")));
        out
    }

    /// Non-transactional tables ([`TableSchema::non_transactional`]).
    pub fn non_transactional(&self) -> BTreeSet<String> {
        self.tables
            .iter()
            .filter(|(_, t)| t.non_transactional())
            .map(|(n, _)| n.clone())
            .collect()
    }

    /// Differences of `self` (A) against `other` (B), ordered by table, then object. Empty = same schema.
    pub fn diff(&self, other: &SchemaDump) -> Vec<SchemaDelta> {
        let mut out = Vec::new();
        let names: BTreeSet<&String> = self.tables.keys().chain(other.tables.keys()).collect();
        for name in names {
            match (self.tables.get(name), other.tables.get(name)) {
                (Some(a), Some(b)) => diff_table(name, a, b, &mut out),
                (Some(t), None) => out.push(table_only(name, t, Side::A)),
                (None, Some(t)) => out.push(table_only(name, t, Side::B)),
                (None, None) => {}
            }
        }
        for o in self.objects.difference(&other.objects) {
            out.push(SchemaDelta::ObjectOnly {
                object: o.clone(),
                side: Side::A,
            });
        }
        for o in other.objects.difference(&self.objects) {
            out.push(SchemaDelta::ObjectOnly {
                object: o.clone(),
                side: Side::B,
            });
        }
        out
    }
}

/// Differences of one table that exists on both sides.
fn diff_table(name: &str, a: &TableSchema, b: &TableSchema, out: &mut Vec<SchemaDelta>) {
    for (attr, x, y) in [
        ("table_type", &a.table_type, &b.table_type),
        ("engine", &a.engine, &b.engine),
        ("row_format", &a.row_format, &b.row_format),
        ("collation", &a.collation, &b.collation),
        ("create_options", &a.create_options, &b.create_options),
        ("comment", &a.comment, &b.comment),
    ] {
        if x != y {
            out.push(SchemaDelta::TableAttr {
                table: name.to_owned(),
                attr,
                a: x.clone(),
                b: y.clone(),
            });
        }
    }
    let ca: BTreeMap<&str, &ColumnSchema> =
        a.columns.iter().map(|c| (c.name.as_str(), c)).collect();
    let cb: BTreeMap<&str, &ColumnSchema> =
        b.columns.iter().map(|c| (c.name.as_str(), c)).collect();
    for (col, x) in &ca {
        match cb.get(col) {
            None => out.push(column_only(name, a, x, Side::A)),
            Some(y) => {
                let (tx, ty) = (column_def(x), column_def(y));
                if tx != ty {
                    out.push(SchemaDelta::ColumnDef {
                        table: name.to_owned(),
                        column: (*col).to_owned(),
                        a: tx,
                        b: ty,
                    });
                }
            }
        }
    }
    for y in b
        .columns
        .iter()
        .filter(|c| !ca.contains_key(c.name.as_str()))
    {
        out.push(column_only(name, b, y, Side::B));
    }
    // Order of the columns present on both sides (K-M5-73 a): formerly only when the column sets were equal, so a move
    // of an old column in a table that also got a new column was not visible. The position of a one-sided column is in
    // ColumnOnly.
    let oa: Vec<String> = a
        .columns
        .iter()
        .filter(|c| cb.contains_key(c.name.as_str()))
        .map(|c| c.name.clone())
        .collect();
    let ob: Vec<String> = b
        .columns
        .iter()
        .filter(|c| ca.contains_key(c.name.as_str()))
        .map(|c| c.name.clone())
        .collect();
    if oa != ob {
        out.push(SchemaDelta::ColumnOrder {
            table: name.to_owned(),
            a: oa,
            b: ob,
        });
    }
    for (idx, x) in &a.indexes {
        match b.indexes.get(idx) {
            None => out.push(SchemaDelta::IndexOnly {
                table: name.to_owned(),
                index: idx.clone(),
                side: Side::A,
            }),
            Some(y) => {
                let (tx, ty) = (index_text(x), index_text(y));
                if tx != ty {
                    out.push(SchemaDelta::IndexDef {
                        table: name.to_owned(),
                        index: idx.clone(),
                        a: tx,
                        b: ty,
                    });
                }
            }
        }
    }
    for idx in b.indexes.keys().filter(|i| !a.indexes.contains_key(*i)) {
        out.push(SchemaDelta::IndexOnly {
            table: name.to_owned(),
            index: idx.clone(),
            side: Side::B,
        });
    }
    for (keys, other, side) in [
        (&a.foreign_keys, &b.foreign_keys, Side::A),
        (&b.foreign_keys, &a.foreign_keys, Side::B),
    ] {
        for k in keys.difference(other) {
            out.push(SchemaDelta::ForeignKeyOnly {
                table: name.to_owned(),
                key: k.clone(),
                side,
            });
        }
    }
}

/// [`SchemaDelta::TableOnly`] with the fingerprint and schema lines of table `t` on side `side`.
fn table_only(name: &str, t: &TableSchema, side: Side) -> SchemaDelta {
    SchemaDelta::TableOnly {
        table: name.to_owned(),
        side,
        fingerprint: t.fingerprint(),
        lines: t.lines(name),
    }
}

/// [`SchemaDelta::ColumnOnly`] for column `c` of table `t` (side `side`): position, previous column, and
/// definition.
fn column_only(name: &str, t: &TableSchema, c: &ColumnSchema, side: Side) -> SchemaDelta {
    let prev = t
        .columns
        .iter()
        .take_while(|x| x.name != c.name)
        .last()
        .map_or_else(
            || "start of table".to_owned(),
            |p| format!("after `{}`", p.name),
        );
    SchemaDelta::ColumnOnly {
        table: name.to_owned(),
        column: c.name.clone(),
        side,
        detail: format!("position {} {prev}: {}", c.position, column_def(c)),
    }
}

/// Report lines for `deltas`: one line per delta ([`SchemaDelta`] `Display`), plus the schema lines of tables that
/// exist on one side only (`table … only in B: C\t…`) so that the difference is readable (K-M5-73 a). Used by the
/// scenario schema dbdiff (`runner.rs:SchemaDumpDiff`), the full dbdiff, and the `schema --against` subcommand.
pub fn delta_lines(deltas: &[SchemaDelta]) -> Vec<String> {
    let mut out = Vec::with_capacity(deltas.len());
    for d in deltas {
        out.push(d.to_string());
        if let SchemaDelta::TableOnly {
            table, side, lines, ..
        } = d
        {
            out.extend(
                lines
                    .iter()
                    .map(|l| format!("table `{table}` only in {side}: {l}")),
            );
        }
    }
    out
}

/// Column definition without the position (positions are compared through [`SchemaDelta::ColumnOrder`] and the
/// detail of [`SchemaDelta::ColumnOnly`]). This text is also input of [`TableSchema::fingerprint`], whose results are
/// stored in `fixtures/pristine-v<n>.sums`: a change of any word here requires `reset-db --write-manifest`.
fn column_def(c: &ColumnSchema) -> String {
    format!(
        "{} {} default={} charset={} collation={} key={} extra={} comment={}",
        c.column_type,
        if c.nullable { "NULL" } else { "NOT NULL" },
        c.default.as_deref().unwrap_or("<none>"),
        c.charset.as_deref().unwrap_or(""),
        c.collation.as_deref().unwrap_or(""),
        c.key,
        c.extra,
        c.comment
    )
}

/// Column line for the dump and the fingerprint (position included).
fn column_text(c: &ColumnSchema) -> String {
    format!("{}\t{}\t{}", c.position, c.name, column_def(c))
}

/// Index definition: `column(sub_part) ASC/DESC, …` + unique + type.
fn index_text(parts: &[IndexPart]) -> String {
    let cols: Vec<String> = parts
        .iter()
        .map(|p| {
            let mut s = format!("{}:{}", p.seq, p.column);
            if let Some(n) = p.sub_part {
                s.push_str(&format!("({n})"));
            }
            if !p.collation.is_empty() {
                s.push(' ');
                s.push_str(&p.collation);
            }
            s
        })
        .collect();
    let first = parts.first();
    format!(
        "{} {} [{}]",
        if first.is_some_and(|p| !p.non_unique) {
            "UNIQUE"
        } else {
            "NON_UNIQUE"
        },
        first.map_or("", |p| p.index_type.as_str()),
        cols.join(", ")
    )
}

/// Text column of `information_schema` (may have a binary type in MariaDB): `NULL` = empty.
fn text(r: &MySqlRow, i: usize) -> Result<String, DbError> {
    Ok(opt_text(r, i)?.unwrap_or_default())
}

fn opt_text(r: &MySqlRow, i: usize) -> Result<Option<String>, DbError> {
    let v: Option<Vec<u8>> = r.try_get_unchecked(i)?;
    Ok(v.map(|b| String::from_utf8_lossy(&b).into_owned()))
}

fn number(r: &MySqlRow, i: usize) -> Result<u32, DbError> {
    let s = text(r, i)?;
    s.trim()
        .parse()
        .map_err(|_| DbError::BadTable(format!("invalid information_schema number `{s}`")))
}

/// FNV-1a 64-bit (official FNV constants), stable across Rust versions (unlike `DefaultHasher`).
struct Fnv64(u64);

impl Fnv64 {
    const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0000_0100_0000_01b3;

    fn new() -> Self {
        Fnv64(Self::OFFSET)
    }

    fn write(&mut self, bytes: &[u8]) {
        for b in bytes {
            self.0 ^= u64::from(*b);
            self.0 = self.0.wrapping_mul(Self::PRIME);
        }
    }

    fn finish(&self) -> u64 {
        self.0
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    fn col(pos: u32, name: &str, ty: &str) -> ColumnSchema {
        ColumnSchema {
            position: pos,
            name: name.into(),
            column_type: ty.into(),
            nullable: true,
            default: Some("NULL".into()),
            charset: Some("utf8mb4".into()),
            collation: Some("utf8mb4_unicode_ci".into()),
            key: String::new(),
            extra: String::new(),
            comment: String::new(),
        }
    }

    fn part(seq: u32, column: &str, non_unique: bool) -> IndexPart {
        IndexPart {
            seq,
            column: column.into(),
            non_unique,
            sub_part: None,
            index_type: "BTREE".into(),
            collation: "A".into(),
        }
    }

    fn table() -> TableSchema {
        let mut t = TableSchema {
            table_type: "BASE TABLE".into(),
            engine: "InnoDB".into(),
            row_format: "Dynamic".into(),
            collation: "utf8mb4_unicode_ci".into(),
            create_options: "row_format=DYNAMIC".into(),
            comment: String::new(),
            columns: vec![col(1, "name", "varchar(140)"), col(2, "qty", "int(11)")],
            indexes: BTreeMap::new(),
            foreign_keys: BTreeSet::new(),
        };
        t.indexes
            .insert("PRIMARY".into(), vec![part(1, "name", false)]);
        t
    }

    fn dump() -> SchemaDump {
        let mut d = SchemaDump::default();
        d.tables.insert("tabKT Simple".into(), table());
        d.tables.insert("tabKT Child".into(), table());
        d.tables.insert("tabZ".into(), table());
        d
    }

    /// Fnv64 against the official FNV-1a 64-bit test vectors.
    #[test]
    fn fnv1a_official_vectors() {
        let h = |s: &[u8]| {
            let mut f = Fnv64::new();
            f.write(s);
            f.finish()
        };
        assert_eq!(h(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(h(b"a"), 0xaf63_dc4c_8601_ec8c);
        assert_eq!(h(b"foobar"), 0x8594_4171_f739_67e8);
    }

    /// The fingerprint input is a stored format (`fixtures/pristine-v<n>.sums`): this test pins it, with a column
    /// without a default, a foreign key and an index. If it fails, either undo the change of the text or write the
    /// manifest again (`karat-difftest reset-db --write-manifest`).
    #[test]
    fn fingerprint_input_is_a_stored_format() {
        let mut t = table();
        t.columns[0].default = None;
        t.columns[0].nullable = false;
        t.columns[0].key = "PRI".into();
        t.foreign_keys.insert("fk1 qty -> tabX.name".into());
        assert_eq!(
            t.lines(""),
            [
                "T\t\tBASE TABLE\tInnoDB\tDynamic\tutf8mb4_unicode_ci\trow_format=DYNAMIC\t",
                "C\t\t1\tname\tvarchar(140) NOT NULL default=<none> charset=utf8mb4 \
                 collation=utf8mb4_unicode_ci key=PRI extra= comment=",
                "C\t\t2\tqty\tint(11) NULL default=NULL charset=utf8mb4 collation=utf8mb4_unicode_ci key= \
                 extra= comment=",
                "I\t\tPRIMARY\tUNIQUE BTREE [1:name A]",
                "F\t\tfk1 qty -> tabX.name",
            ]
        );
        assert_eq!(t.fingerprint(), "bb933736e2d23aa4");
    }

    #[test]
    fn diff_of_equal_is_empty_and_fingerprint_stable() {
        let a = dump();
        assert!(a.diff(&a.clone()).is_empty());
        let fp = a.fingerprints();
        assert_eq!(fp.len(), 3);
        assert_eq!(fp["tabKT Simple"], fp["tabKT Child"]);
        // The table name is part of the combined fingerprint; tables outside the prefix are not.
        let k = a.combined_fingerprint("tabKT").unwrap();
        let mut b = a.clone();
        b.tables.get_mut("tabZ").unwrap().engine = "MyISAM".into();
        assert_eq!(b.combined_fingerprint("tabKT").unwrap(), k);
        assert!(a.combined_fingerprint("tabNope").is_none());
        assert_eq!(b.non_transactional(), BTreeSet::from(["tabZ".to_owned()]));
    }

    #[test]
    fn diff_columns_indexes_tables_objects() {
        let a = dump();
        let mut b = a.clone();
        // ADD COLUMN (Custom Field), MODIFY (Property Setter length), ADD INDEX (search_index), extra table, objects.
        let s = b.tables.get_mut("tabKT Simple").unwrap();
        s.columns.push(col(3, "custom_x", "varchar(140)"));
        s.columns[1].column_type = "bigint(20)".into();
        s.indexes.insert("qty".into(), vec![part(1, "qty", true)]);
        b.tables.insert("tabKT Baru".into(), table());
        b.objects.insert("VIEW:v".into());
        // Only an index changes: the fingerprint changes although CHECKSUM TABLE does not (H-C2).
        let c = b.tables.get_mut("tabKT Child").unwrap();
        c.indexes.get_mut("PRIMARY").unwrap()[0].sub_part = Some(10);
        let d = a.diff(&b);
        let text: Vec<String> = d.iter().map(ToString::to_string).collect();
        let new = table().fingerprint();
        assert_eq!(
            text,
            [
                format!("table `tabKT Baru` only in B (schema fingerprint {new}, 4 schema lines)"),
                "index `tabKT Child`.`PRIMARY`: A `UNIQUE BTREE [1:name A]`, B `UNIQUE BTREE [1:name(10) A]`"
                    .to_owned(),
                "column `tabKT Simple`.`qty`: A `int(11) NULL default=NULL charset=utf8mb4 \
                 collation=utf8mb4_unicode_ci key= extra= comment=`, B `bigint(20) NULL default=NULL \
                 charset=utf8mb4 collation=utf8mb4_unicode_ci key= extra= comment=`"
                    .to_owned(),
                "column `tabKT Simple`.`custom_x` only in B, position 3 after `qty`: varchar(140) NULL \
                 default=NULL charset=utf8mb4 collation=utf8mb4_unicode_ci key= extra= comment="
                    .to_owned(),
                "index `tabKT Simple`.`qty` only in B".to_owned(),
                "object VIEW:v only in B".to_owned(),
            ]
        );
        // Report lines: a one-sided table is also detailed per schema line.
        let lines = delta_lines(&d);
        assert_eq!(lines.len(), text.len() + 4);
        assert_eq!(
            lines[1],
            "table `tabKT Baru` only in B: T\ttabKT Baru\tBASE TABLE\tInnoDB\tDynamic\tutf8mb4_unicode_ci\t\
             row_format=DYNAMIC\t"
        );
        assert!(lines[2].starts_with(
            "table `tabKT Baru` only in B: C\ttabKT Baru\t1\tname\tvarchar(140) NULL"
        ));
        assert_eq!(d[0].table(), Some("tabKT Baru"));
        assert_eq!(d[5].table(), None);
        assert_ne!(
            a.tables["tabKT Child"].fingerprint(),
            b.tables["tabKT Child"].fingerprint()
        );
        // The reverse: sides swapped.
        assert!(b.diff(&a).iter().any(|x| {
            x.to_string()
                .starts_with("table `tabKT Baru` only in A (schema fingerprint")
        }));
    }

    /// K-M5-73 (a), review G4 G4E-1, suite test (v): the scenario schema dbdiff compares the oracle and Karat delta
    /// lines against the same pristine DB (`runner.rs:schema_report`). A column added by the scenario on both sides
    /// whose definition (W7b `rename_fieldname`: `int(11) NULL default=NULL` vs `int(11) NOT NULL default=0`) or
    /// position differs, and a new table whose schema differs, must give different lines. Before, all three gave the
    /// same line ("column … only in B", "table … only in B"), so the `dbdiff (schema)` step passed.
    #[test]
    fn one_sided_delta_carries_definition_and_position() {
        let pristine = dump();
        let lines_of = |side: &SchemaDump| delta_lines(&pristine.diff(side));
        let with_col = |c: ColumnSchema, at: Option<usize>| {
            let mut d = pristine.clone();
            let cols = &mut d.tables.get_mut("tabKT Simple").unwrap().columns;
            match at {
                Some(i) => cols.insert(i, c),
                None => cols.push(c),
            }
            for (i, c) in cols.iter_mut().enumerate() {
                c.position = u32::try_from(i + 1).unwrap();
            }
            d
        };
        let joined = || col(0, "custom_e2e_ikut", "int(11)");
        let oracle = with_col(joined(), None);
        let mut not_null = joined();
        not_null.nullable = false;
        not_null.default = Some("0".into());
        let karat = with_col(not_null, None);
        // Same sides: same lines (the scenario passes).
        assert_eq!(lines_of(&oracle), lines_of(&with_col(joined(), None)));
        // Different definition (NULL/default): different lines.
        assert_ne!(lines_of(&oracle), lines_of(&karat));
        assert_eq!(
            lines_of(&karat),
            [
                "column `tabKT Simple`.`custom_e2e_ikut` only in B, position 3 after `qty`: int(11) NOT NULL \
              default=0 charset=utf8mb4 collation=utf8mb4_unicode_ci key= extra= comment="
            ]
        );
        // Different position (insert_after/AFTER vs at the end): different lines even though the definition is the
        // same.
        let middle = with_col(joined(), Some(1));
        assert_ne!(lines_of(&oracle), lines_of(&middle));
        assert!(
            lines_of(&middle)[0].contains("position 2 after `name`"),
            "{:?}",
            lines_of(&middle)
        );
        let first = with_col(joined(), Some(0));
        assert!(lines_of(&first)[0].contains("position 1 start of table"));
        // An old column moves in a table that also gets a new column: the order of the shared columns is reported.
        let mut moved = with_col(joined(), None);
        moved
            .tables
            .get_mut("tabKT Simple")
            .unwrap()
            .columns
            .swap(0, 1);
        assert!(
            lines_of(&moved)
                .iter()
                .any(|l| l == "column order `tabKT Simple`: A [name, qty], B [qty, name]"),
            "{:?}",
            lines_of(&moved)
        );
        // A column removed on one side carries its pristine definition.
        let mut dropped = pristine.clone();
        dropped
            .tables
            .get_mut("tabKT Simple")
            .unwrap()
            .columns
            .pop();
        assert_eq!(
            lines_of(&dropped),
            [
                "column `tabKT Simple`.`qty` only in A, position 2 after `name`: int(11) NULL default=NULL \
              charset=utf8mb4 collation=utf8mb4_unicode_ci key= extra= comment="
            ]
        );
        // A new table (TableOnly) whose schema differs between sides: fingerprint and details differ.
        let mut ta = pristine.clone();
        ta.tables.insert("tabKT Baru".into(), table());
        let mut tb = pristine.clone();
        let mut t = table();
        t.columns[1].nullable = false;
        tb.tables.insert("tabKT Baru".into(), t);
        assert_ne!(lines_of(&ta), lines_of(&tb));
        assert_ne!(
            lines_of(&ta)[0],
            lines_of(&tb)[0],
            "fingerprint in the main line"
        );
        let mut tc = pristine.clone();
        tc.tables.insert("tabKT Baru".into(), table());
        assert_eq!(lines_of(&ta), lines_of(&tc));
    }

    #[test]
    fn diff_order_and_table_attributes() {
        let a = dump();
        let mut b = a.clone();
        let s = b.tables.get_mut("tabZ").unwrap();
        s.columns.swap(0, 1);
        s.engine = "Aria".into();
        s.foreign_keys.insert("fk1 qty -> tabKT Simple.name".into());
        let d: Vec<String> = a.diff(&b).iter().map(ToString::to_string).collect();
        assert_eq!(
            d,
            [
                "table `tabZ` engine: A `InnoDB`, B `Aria`",
                "column order `tabZ`: A [name, qty], B [qty, name]",
                "foreign key `tabZ` fk1 qty -> tabKT Simple.name only in B",
            ]
        );
    }

    #[test]
    fn dump_lines() {
        let d = dump();
        let l = d.lines();
        assert_eq!(l.len(), 3 * 4);
        assert_eq!(
            l[0],
            "T\ttabKT Child\tBASE TABLE\tInnoDB\tDynamic\tutf8mb4_unicode_ci\trow_format=DYNAMIC\t"
        );
        assert!(l[1].starts_with("C\ttabKT Child\t1\tname\tvarchar(140) NULL"));
        assert_eq!(l[3], "I\ttabKT Child\tPRIMARY\tUNIQUE BTREE [1:name A]");
    }
}
