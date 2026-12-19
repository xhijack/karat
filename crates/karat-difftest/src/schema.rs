//! Sidik skema DB dari `information_schema` (docs/m5/plan.md tahap S2, M5-D18; customize.md H-C1/H-C2, ci.md 7.2 O1).
//!
//! `CHECKSUM TABLE` hanya meliputi isi baris: index baru, `MODIFY` kolom, atau perubahan engine tidak mengubahnya
//! (customize.md 5.5). [`SchemaDump`] membaca skema satu DB dari `information_schema` (TABLES, COLUMNS, STATISTICS,
//! ditambah objek non-tabel VIEW/TRIGGER/ROUTINE/EVENT) tanpa nama DB, sehingga dua DB dengan skema sama memberi dump
//! sama persis. Dipakai untuk:
//!
//! - reset sadar-skema ([`crate::dbdiff::plan_reset`]): tabel yang sidiknya beda dari DB pristine dibangun ulang
//!   (`DDL` Custom Field, Property Setter, Customize Form di skenario `ddl: true`);
//! - dbdiff skema (langkah `dbdiff (skema)` runner S3 dan dbdiff penuh): [`SchemaDump::diff`] memberi daftar
//!   [`SchemaDelta`] yang bisa dibaca;
//! - manifest DB pristine (`fixtures/pristine-v4.sums`) dan penjaga oracle hidup (sidik `tabKT*`, M5-D21): sidik per
//!   tabel [`SchemaDump::fingerprints`] (FNV-1a 64-bit atas baris skema ternormalisasi; bukan kriptografis, cukup
//!   untuk mendeteksi perubahan tak sengaja, stabil lintas versi Rust).
//!
//! Padanan upstream: `frappe/database/mariadb/schema.py: MariaDBTable.alter` dan `frappe/database/schema.py:
//! DBTable.get_column_definitions`/`get_index_definitions` menentukan kolom dan index yang dibandingkan di sini; dump
//! sama dengan `scripts/roundtrip.sh: schema_dump` (H10).

use crate::db::DbError;
use sqlx::Row;
use sqlx::mysql::{MySqlConnection, MySqlRow};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// Pengganti nama DB di teks skema (komentar, definisi objek).
pub const DB_PLACEHOLDER: &str = "<DB>";

/// Satu kolom (`information_schema.COLUMNS`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColumnSchema {
    pub position: u32,
    pub name: String,
    /// `COLUMN_TYPE`, mis. `varchar(140)`, `decimal(21,9)`, `int(11)`.
    pub column_type: String,
    pub nullable: bool,
    /// `COLUMN_DEFAULT` apa adanya (MariaDB menulis `NULL` sebagai teks untuk kolom nullable tanpa default, dan
    /// literal string berkutip).
    pub default: Option<String>,
    pub charset: Option<String>,
    pub collation: Option<String>,
    /// `COLUMN_KEY` (`PRI`, `UNI`, `MUL`, kosong).
    pub key: String,
    pub extra: String,
    pub comment: String,
}

/// Satu kolom index (`information_schema.STATISTICS`, satu baris per `SEQ_IN_INDEX`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexPart {
    pub seq: u32,
    pub column: String,
    pub non_unique: bool,
    pub sub_part: Option<u64>,
    pub index_type: String,
    /// `A`, `D`, atau kosong.
    pub collation: String,
}

/// Skema satu tabel dasar atau objek `SEQUENCE`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TableSchema {
    /// `BASE TABLE` atau `SEQUENCE`.
    pub table_type: String,
    pub engine: String,
    pub row_format: String,
    pub collation: String,
    pub create_options: String,
    pub comment: String,
    /// Urut `ORDINAL_POSITION`.
    pub columns: Vec<ColumnSchema>,
    /// Per nama index, bagian urut `SEQ_IN_INDEX`.
    pub indexes: BTreeMap<String, Vec<IndexPart>>,
    /// Foreign key (`information_schema.KEY_COLUMN_USAGE`): `<constraint> <kolom> -> <tabel>.<kolom>`. Tabel Frappe
    /// tidak memakainya; `CREATE TABLE … LIKE` tidak menyalinnya, jadi reset menolak membangun ulang tabel ber-FK.
    pub foreign_keys: BTreeSet<String>,
}

impl TableSchema {
    /// Benar bila engine tidak transaksional (MyISAM, Aria, MEMORY, …): `START TRANSACTION WITH CONSISTENT
    /// SNAPSHOT` tidak berlaku untuknya (ci.md 2.4, W4).
    pub fn non_transactional(&self) -> bool {
        self.table_type == "BASE TABLE" && !self.engine.eq_ignore_ascii_case("InnoDB")
    }

    /// Baris skema ternormalisasi (tab-separated, format `scripts/roundtrip.sh: schema_dump` per tabel).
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

    /// Sidik FNV-1a 64-bit (16 digit hex) atas [`TableSchema::lines`] tanpa nama tabel: dua tabel berskema sama
    /// bersidik sama.
    pub fn fingerprint(&self) -> String {
        let mut h = Fnv64::new();
        for l in self.lines("") {
            h.write(l.as_bytes());
            h.write(b"\n");
        }
        format!("{:016x}", h.finish())
    }
}

/// Skema satu DB tanpa nama DB-nya.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SchemaDump {
    /// Tabel dasar dan `SEQUENCE` per nama.
    pub tables: BTreeMap<String, TableSchema>,
    /// Objek non-tabel (`VIEW:<nama>`, `TRIGGER:<nama>`, `PROCEDURE:<nama>`, `FUNCTION:<nama>`, `EVENT:<nama>`).
    /// Snapshot fixture tidak memuatnya (ci.md 3.4); reset menolak DB yang memilikinya.
    pub objects: BTreeSet<String>,
}

/// Sisi [`SchemaDelta`]: dump yang memanggil [`SchemaDump::diff`] (`A`) atau argumennya (`B`).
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

/// Satu perbedaan skema antara dua DB.
///
/// K-M5-73 (a) (review G4 G4E-1): dbdiff skema tingkat skenario membandingkan baris delta sisi oracle dan sisi Karat
/// terhadap DB pristine yang sama (`runner.rs:schema_report`), jadi kolom dan tabel yang hanya ada di salah satu DB
/// wajib membawa definisinya. Tanpa itu kolom yang ditambah skenario (Custom Field, `rename_fieldname`) dengan tipe,
/// NULL, default, atau posisi berbeda antar-sisi memberi baris yang sama ("kolom … hanya di B") dan hanya dbdiff penuh
/// yang menangkapnya.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SchemaDelta {
    /// Tabel hanya ada di satu sisi. `fingerprint` = [`TableSchema::fingerprint`] tabel itu (ikut baris laporan);
    /// `lines` = [`TableSchema::lines`] untuk rincian ([`delta_lines`]).
    TableOnly {
        table: String,
        side: Side,
        fingerprint: String,
        lines: Vec<String>,
    },
    /// Atribut tabel (`table_type`, `engine`, `row_format`, `collation`, `create_options`, `comment`) berbeda.
    TableAttr {
        table: String,
        attr: &'static str,
        a: String,
        b: String,
    },
    /// Kolom hanya ada di satu sisi. `detail` = posisi (`ORDINAL_POSITION`), kolom sebelumnya, dan definisi kolom di
    /// sisi itu (`posisi 5 sesudah \`code\`: int(11) NOT NULL default=0 …`).
    ColumnOnly {
        table: String,
        column: String,
        side: Side,
        detail: String,
    },
    /// Definisi kolom (tipe, nullable, default, charset, collation, key, extra, comment) berbeda.
    ColumnDef {
        table: String,
        column: String,
        a: String,
        b: String,
    },
    /// Urutan kolom beda: seluruh kolom bila himpunannya sama, selain itu urutan relatif kolom yang ada di kedua sisi
    /// (posisi kolom satu sisi ada di [`SchemaDelta::ColumnOnly`]).
    ColumnOrder {
        table: String,
        a: Vec<String>,
        b: Vec<String>,
    },
    /// Index hanya ada di satu sisi.
    IndexOnly {
        table: String,
        index: String,
        side: Side,
    },
    /// Definisi index (kolom, urutan, unik, `sub_part`, tipe) berbeda.
    IndexDef {
        table: String,
        index: String,
        a: String,
        b: String,
    },
    /// Objek non-tabel hanya ada di satu sisi.
    ObjectOnly { object: String, side: Side },
    /// Foreign key hanya ada di satu sisi.
    ForeignKeyOnly {
        table: String,
        key: String,
        side: Side,
    },
}

impl SchemaDelta {
    /// Tabel yang terdampak (`None` untuk objek non-tabel).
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
                "tabel `{table}` hanya di {side} (sidik skema {fingerprint}, {} baris skema)",
                lines.len()
            ),
            SchemaDelta::TableAttr { table, attr, a, b } => {
                write!(f, "tabel `{table}` {attr}: A `{a}`, B `{b}`")
            }
            SchemaDelta::ColumnOnly {
                table,
                column,
                side,
                detail,
            } => write!(f, "kolom `{table}`.`{column}` hanya di {side}, {detail}"),
            SchemaDelta::ColumnDef {
                table,
                column,
                a,
                b,
            } => write!(f, "kolom `{table}`.`{column}`: A `{a}`, B `{b}`"),
            SchemaDelta::ColumnOrder { table, a, b } => write!(
                f,
                "urutan kolom `{table}`: A [{}], B [{}]",
                a.join(", "),
                b.join(", ")
            ),
            SchemaDelta::IndexOnly { table, index, side } => {
                write!(f, "index `{table}`.`{index}` hanya di {side}")
            }
            SchemaDelta::IndexDef { table, index, a, b } => {
                write!(f, "index `{table}`.`{index}`: A `{a}`, B `{b}`")
            }
            SchemaDelta::ObjectOnly { object, side } => write!(f, "objek {object} hanya di {side}"),
            SchemaDelta::ForeignKeyOnly { table, key, side } => {
                write!(f, "foreign key `{table}` {key} hanya di {side}")
            }
        }
    }
}

impl SchemaDump {
    /// Baca skema DB `db` lewat `conn` (koneksi admin di server MariaDB yang memuat `db`). Nama DB di teks skema
    /// diganti [`DB_PLACEHOLDER`].
    pub async fn load(conn: &mut MySqlConnection, db: &str) -> Result<SchemaDump, DbError> {
        if db.is_empty() || !db.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            return Err(DbError::BadTable(format!("nama DB `{db}`")));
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
                continue; // kolom VIEW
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

    /// Sidik per tabel ([`TableSchema::fingerprint`]).
    pub fn fingerprints(&self) -> BTreeMap<String, String> {
        self.tables
            .iter()
            .map(|(n, t)| (n.clone(), t.fingerprint()))
            .collect()
    }

    /// Sidik gabungan tabel yang namanya berawalan `prefix` (mis. `tabKT` untuk penjaga M5-D21): FNV-1a atas pasangan
    /// `nama sidik` terurut. `None` bila tidak ada tabel yang cocok.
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

    /// Semua baris skema (tabel terurut, lalu objek `O\t<objek>`).
    pub fn lines(&self) -> Vec<String> {
        let mut out: Vec<String> = self.tables.iter().flat_map(|(n, t)| t.lines(n)).collect();
        out.extend(self.objects.iter().map(|o| format!("O\t{o}")));
        out
    }

    /// Tabel non-transaksional ([`TableSchema::non_transactional`]).
    pub fn non_transactional(&self) -> BTreeSet<String> {
        self.tables
            .iter()
            .filter(|(_, t)| t.non_transactional())
            .map(|(n, _)| n.clone())
            .collect()
    }

    /// Perbedaan `self` (A) terhadap `other` (B), urut tabel lalu objek. Kosong = skema sama.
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

/// Perbedaan satu tabel yang ada di kedua sisi.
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
    // Urutan kolom yang ada di kedua sisi (K-M5-73 a): dulu hanya bila himpunan kolom sama, sehingga perpindahan kolom
    // lama di tabel yang juga mendapat kolom baru tidak terlihat. Posisi kolom satu sisi ada di ColumnOnly.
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

/// [`SchemaDelta::TableOnly`] dengan sidik dan baris skema tabel `t` di sisi `side`.
fn table_only(name: &str, t: &TableSchema, side: Side) -> SchemaDelta {
    SchemaDelta::TableOnly {
        table: name.to_owned(),
        side,
        fingerprint: t.fingerprint(),
        lines: t.lines(name),
    }
}

/// [`SchemaDelta::ColumnOnly`] untuk kolom `c` tabel `t` (sisi `side`): posisi, kolom sebelumnya, dan definisi.
fn column_only(name: &str, t: &TableSchema, c: &ColumnSchema, side: Side) -> SchemaDelta {
    let prev = t
        .columns
        .iter()
        .take_while(|x| x.name != c.name)
        .last()
        .map_or_else(
            || "awal tabel".to_owned(),
            |p| format!("sesudah `{}`", p.name),
        );
    SchemaDelta::ColumnOnly {
        table: name.to_owned(),
        column: c.name.clone(),
        side,
        detail: format!("posisi {} {prev}: {}", c.position, column_def(c)),
    }
}

/// Baris laporan untuk `deltas`: satu baris per delta ([`SchemaDelta`] `Display`), ditambah baris skema tabel yang
/// hanya ada di satu sisi (`tabel … hanya di B: C\t…`) supaya bedanya terbaca (K-M5-73 a). Dipakai dbdiff skema
/// skenario (`runner.rs:SchemaDumpDiff`), dbdiff penuh, dan subperintah `schema --against`.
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
                    .map(|l| format!("tabel `{table}` hanya di {side}: {l}")),
            );
        }
    }
    out
}

/// Definisi kolom tanpa posisi (posisi dibandingkan lewat [`SchemaDelta::ColumnOrder`] dan detail
/// [`SchemaDelta::ColumnOnly`]).
fn column_def(c: &ColumnSchema) -> String {
    format!(
        "{} {} default={} charset={} collation={} key={} extra={} comment={}",
        c.column_type,
        if c.nullable { "NULL" } else { "NOT NULL" },
        c.default.as_deref().unwrap_or("<tanpa>"),
        c.charset.as_deref().unwrap_or(""),
        c.collation.as_deref().unwrap_or(""),
        c.key,
        c.extra,
        c.comment
    )
}

/// Baris kolom untuk dump dan sidik (posisi ikut).
fn column_text(c: &ColumnSchema) -> String {
    format!("{}\t{}\t{}", c.position, c.name, column_def(c))
}

/// Definisi index: `kolom(sub_part) ASC/DESC, …` + unik + tipe.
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

/// Kolom teks `information_schema` (bisa bertipe biner di MariaDB): `NULL` = kosong.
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
        .map_err(|_| DbError::BadTable(format!("angka information_schema tidak valid `{s}`")))
}

/// FNV-1a 64-bit (konstanta resmi FNV), stabil lintas versi Rust (tidak seperti `DefaultHasher`).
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

    /// Fnv64 terhadap vektor uji resmi FNV-1a 64-bit.
    #[test]
    fn fnv1a_vektor_resmi() {
        let h = |s: &[u8]| {
            let mut f = Fnv64::new();
            f.write(s);
            f.finish()
        };
        assert_eq!(h(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(h(b"a"), 0xaf63_dc4c_8601_ec8c);
        assert_eq!(h(b"foobar"), 0x8594_4171_f739_67e8);
    }

    #[test]
    fn diff_sama_kosong_dan_sidik_stabil() {
        let a = dump();
        assert!(a.diff(&a.clone()).is_empty());
        let fp = a.fingerprints();
        assert_eq!(fp.len(), 3);
        assert_eq!(fp["tabKT Simple"], fp["tabKT Child"]);
        // Nama tabel ikut sidik gabungan; tabel di luar awalan tidak.
        let k = a.combined_fingerprint("tabKT").unwrap();
        let mut b = a.clone();
        b.tables.get_mut("tabZ").unwrap().engine = "MyISAM".into();
        assert_eq!(b.combined_fingerprint("tabKT").unwrap(), k);
        assert!(a.combined_fingerprint("tabNope").is_none());
        assert_eq!(b.non_transactional(), BTreeSet::from(["tabZ".to_owned()]));
    }

    #[test]
    fn diff_kolom_index_tabel_objek() {
        let a = dump();
        let mut b = a.clone();
        // ADD COLUMN (Custom Field), MODIFY (Property Setter length), ADD INDEX (search_index), tabel ekstra, objek.
        let s = b.tables.get_mut("tabKT Simple").unwrap();
        s.columns.push(col(3, "custom_x", "varchar(140)"));
        s.columns[1].column_type = "bigint(20)".into();
        s.indexes.insert("qty".into(), vec![part(1, "qty", true)]);
        b.tables.insert("tabKT Baru".into(), table());
        b.objects.insert("VIEW:v".into());
        // Hanya index berubah: sidik berubah walau CHECKSUM TABLE tidak (H-C2).
        let c = b.tables.get_mut("tabKT Child").unwrap();
        c.indexes.get_mut("PRIMARY").unwrap()[0].sub_part = Some(10);
        let d = a.diff(&b);
        let text: Vec<String> = d.iter().map(ToString::to_string).collect();
        let baru = table().fingerprint();
        assert_eq!(
            text,
            [
                format!("tabel `tabKT Baru` hanya di B (sidik skema {baru}, 4 baris skema)"),
                "index `tabKT Child`.`PRIMARY`: A `UNIQUE BTREE [1:name A]`, B `UNIQUE BTREE [1:name(10) A]`"
                    .to_owned(),
                "kolom `tabKT Simple`.`qty`: A `int(11) NULL default=NULL charset=utf8mb4 \
                 collation=utf8mb4_unicode_ci key= extra= comment=`, B `bigint(20) NULL default=NULL \
                 charset=utf8mb4 collation=utf8mb4_unicode_ci key= extra= comment=`"
                    .to_owned(),
                "kolom `tabKT Simple`.`custom_x` hanya di B, posisi 3 sesudah `qty`: varchar(140) NULL \
                 default=NULL charset=utf8mb4 collation=utf8mb4_unicode_ci key= extra= comment="
                    .to_owned(),
                "index `tabKT Simple`.`qty` hanya di B".to_owned(),
                "objek VIEW:v hanya di B".to_owned(),
            ]
        );
        // Baris laporan: tabel satu sisi ikut dirinci per baris skema.
        let lines = delta_lines(&d);
        assert_eq!(lines.len(), text.len() + 4);
        assert_eq!(
            lines[1],
            "tabel `tabKT Baru` hanya di B: T\ttabKT Baru\tBASE TABLE\tInnoDB\tDynamic\tutf8mb4_unicode_ci\t\
             row_format=DYNAMIC\t"
        );
        assert!(lines[2].starts_with(
            "tabel `tabKT Baru` hanya di B: C\ttabKT Baru\t1\tname\tvarchar(140) NULL"
        ));
        assert_eq!(d[0].table(), Some("tabKT Baru"));
        assert_eq!(d[5].table(), None);
        assert_ne!(
            a.tables["tabKT Child"].fingerprint(),
            b.tables["tabKT Child"].fingerprint()
        );
        // Kebalikannya: sisi tertukar.
        assert!(b.diff(&a).iter().any(|x| {
            x.to_string()
                .starts_with("tabel `tabKT Baru` hanya di A (sidik")
        }));
    }

    /// K-M5-73 (a), review G4 G4E-1, uji suite (v): dbdiff skema skenario membandingkan baris delta oracle dan Karat
    /// terhadap pristine yang sama (`runner.rs:schema_report`). Kolom yang ditambah skenario di kedua sisi tetapi
    /// definisinya (W7b `rename_fieldname`: `int(11) NULL default=NULL` vs `int(11) NOT NULL default=0`) atau posisinya
    /// berbeda, dan tabel baru yang skemanya berbeda, harus memberi baris yang berbeda. Sebelumnya ketiganya memberi
    /// baris yang sama ("kolom … hanya di B", "tabel … hanya di B"), jadi langkah `dbdiff (skema)` lulus.
    #[test]
    fn delta_satu_sisi_membawa_definisi_dan_posisi() {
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
        let ikut = || col(0, "custom_e2e_ikut", "int(11)");
        let oracle = with_col(ikut(), None);
        let mut not_null = ikut();
        not_null.nullable = false;
        not_null.default = Some("0".into());
        let karat = with_col(not_null, None);
        // Sisi sama: baris sama (skenario lulus).
        assert_eq!(lines_of(&oracle), lines_of(&with_col(ikut(), None)));
        // Definisi beda (NULL/default): baris beda.
        assert_ne!(lines_of(&oracle), lines_of(&karat));
        assert_eq!(
            lines_of(&karat),
            [
                "kolom `tabKT Simple`.`custom_e2e_ikut` hanya di B, posisi 3 sesudah `qty`: int(11) NOT NULL \
              default=0 charset=utf8mb4 collation=utf8mb4_unicode_ci key= extra= comment="
            ]
        );
        // Posisi beda (insert_after/AFTER vs di akhir): baris beda walau definisinya sama.
        let middle = with_col(ikut(), Some(1));
        assert_ne!(lines_of(&oracle), lines_of(&middle));
        assert!(
            lines_of(&middle)[0].contains("posisi 2 sesudah `name`"),
            "{:?}",
            lines_of(&middle)
        );
        let first = with_col(ikut(), Some(0));
        assert!(lines_of(&first)[0].contains("posisi 1 awal tabel"));
        // Kolom lama berpindah di tabel yang juga mendapat kolom baru: urutan kolom bersama dilaporkan.
        let mut moved = with_col(ikut(), None);
        moved
            .tables
            .get_mut("tabKT Simple")
            .unwrap()
            .columns
            .swap(0, 1);
        assert!(
            lines_of(&moved)
                .iter()
                .any(|l| l == "urutan kolom `tabKT Simple`: A [name, qty], B [qty, name]"),
            "{:?}",
            lines_of(&moved)
        );
        // Kolom yang dihapus di satu sisi membawa definisi pristine-nya.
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
                "kolom `tabKT Simple`.`qty` hanya di A, posisi 2 sesudah `name`: int(11) NULL default=NULL \
              charset=utf8mb4 collation=utf8mb4_unicode_ci key= extra= comment="
            ]
        );
        // Tabel baru (TableOnly) dengan skema berbeda antar-sisi: sidik dan rincian beda.
        let mut ta = pristine.clone();
        ta.tables.insert("tabKT Baru".into(), table());
        let mut tb = pristine.clone();
        let mut t = table();
        t.columns[1].nullable = false;
        tb.tables.insert("tabKT Baru".into(), t);
        assert_ne!(lines_of(&ta), lines_of(&tb));
        assert_ne!(lines_of(&ta)[0], lines_of(&tb)[0], "sidik di baris utama");
        let mut tc = pristine.clone();
        tc.tables.insert("tabKT Baru".into(), table());
        assert_eq!(lines_of(&ta), lines_of(&tc));
    }

    #[test]
    fn diff_urutan_dan_atribut_tabel() {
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
                "tabel `tabZ` engine: A `InnoDB`, B `Aria`",
                "urutan kolom `tabZ`: A [name, qty], B [qty, name]",
                "foreign key `tabZ` fk1 qty -> tabKT Simple.name hanya di B",
            ]
        );
    }

    #[test]
    fn baris_dump() {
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
