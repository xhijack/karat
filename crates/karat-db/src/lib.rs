//! Pool per site, transaksi, query engine, DDL dan schema sync.
//!
//! M1: registry site (satu pool per site, FR-SITE-3), dekode baris MariaDB ke [`Value`] dengan tipe
//! yang sama seperti mysqlclient (`MySQLdb`) di oracle, eksekusi SQL berparameter di dalam transaksi request
//! ([`karat_core::Tx`], D-13), cache Single DocType per site (System Settings, OAuth Settings), dan global
//! `installed_apps`. Mesin query list (`frappe.qb.get_query`, `DatabaseQuery.execute`) ada di [`query`].

pub mod cache;
mod counter;
mod decode;
pub mod detached;
pub mod globals;
pub mod qb;
pub mod query;
pub mod schema;
pub mod sequence;
pub mod singles;
mod sites;

pub use counter::QueryCounter;
pub use decode::{Row, decode_row};
pub use karat_core::Tx;
pub use sites::{ACQUIRE_TIMEOUT, CONFIG_TTL, DEFAULT_MAX_CONNECTIONS, Sites, site_exists};

use karat_core::{ExcType, FrappeError, Value};
use sqlx::mysql::MySqlArguments;
use sqlx::query::Query;
use sqlx::{MySql, MySqlConnection};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

#[derive(Debug, thiserror::Error)]
pub enum DbError {
    #[error(transparent)]
    Config(#[from] karat_core::config::ConfigError),
    #[error(transparent)]
    Sqlx(#[from] sqlx::Error),
    #[error("kolom {column} bertipe {ty} tidak bisa dibaca: {source}")]
    Decode {
        column: String,
        ty: String,
        source: sqlx::Error,
    },
    #[error("site {0} tidak punya db_name di config")]
    NoDbName(String),
    #[error("nilai bind sea-query tidak didukung: {0}")]
    UnsupportedBind(String),
    /// `MySQLdb/converters.py:Float2Str`: `inf`, `-inf`, dan `nan` ditolak sebelum query dikirim
    /// (`ProgrammingError("%s can not be used with MySQL" % repr(o))`). Isi = `repr(float)`.
    #[error("{0} can not be used with MySQL")]
    NonFiniteFloat(&'static str),
    /// Statement teks mysqlclient (`query % args` dengan literal ter-escape) lebih besar dari `max_allowed_packet`:
    /// MariaDB menolak paketnya dan memutus koneksi (1153/2006), lalu `frappe/app.py:application` gagal lagi di
    /// `db.rollback(chain=True)` sehingga exception lolos ke gunicorn (temuan review L1e-41, L1e-42, DEV-30).
    #[error("(1153, \"Got a packet bigger than 'max_allowed_packet' bytes\")")]
    PacketTooLarge { len: u64, max: u64 },
}

pub type Result<T, E = DbError> = std::result::Result<T, E>;

impl DbError {
    /// `is_missing_column(e) or is_table_missing(e)` (`database/mariadb/database.py`): MariaDB 1054
    /// (`ER_BAD_FIELD_ERROR`) atau 1146 (`ER_NO_SUCH_TABLE`), yang ditelan `frappe.db.sql(..., ignore_ddl=True)`.
    pub fn is_missing_table_or_column(&self) -> bool {
        match self {
            DbError::Sqlx(sqlx::Error::Database(e)) => e
                .try_downcast_ref::<sqlx::mysql::MySqlDatabaseError>()
                .is_some_and(|e| matches!(e.number(), 1054 | 1146)),
            _ => false,
        }
    }

    /// `frappe.db.is_statement_timeout(e)` (`database/mariadb/database.py`): MariaDB 1969
    /// (`ER_STATEMENT_TIMEOUT`, `SET STATEMENT max_statement_time=... FOR`).
    pub fn is_statement_timeout(&self) -> bool {
        match self {
            DbError::Sqlx(sqlx::Error::Database(e)) => e
                .try_downcast_ref::<sqlx::mysql::MySqlDatabaseError>()
                .is_some_and(|e| e.number() == 1969),
            _ => false,
        }
    }
}

/// Error DB di jalur request menjadi exception non-Frappe 500 (di oracle: `MySQLdb.*Error`).
impl From<DbError> for FrappeError {
    fn from(err: DbError) -> Self {
        tracing::error!(error = %err, "error database");
        match err {
            DbError::NonFiniteFloat(_) => {
                FrappeError::new(ExcType::ProgrammingError, err.to_string())
            }
            DbError::PacketTooLarge { .. } => {
                FrappeError::uncaught(ExcType::OperationalError, err.to_string())
            }
            // Error server MariaDB menjadi kelas MySQLdb, deadlock dan lock wait timeout seperti `Database.sql`
            // (`From<sqlx::Error>`, M2-D8).
            DbError::Sqlx(e) => e.into(),
            // Kegagalan sisi Karat (config, decode, bind) tidak punya padanan di oracle.
            other => FrappeError::internal(other),
        }
    }
}

/// `repr(float)` untuk nilai yang ditolak `Float2Str`, None bila nilainya hingga.
fn non_finite_repr(v: &Value) -> Option<&'static str> {
    match v {
        Value::Float(f) if f.is_nan() => Some("nan"),
        Value::Float(f) if f.is_infinite() && *f > 0.0 => Some("inf"),
        Value::Float(f) if f.is_infinite() => Some("-inf"),
        _ => None,
    }
}

/// Ikat satu [`Value`] ke query sqlx.
pub fn bind_value<'q>(
    q: Query<'q, MySql, MySqlArguments>,
    v: &'q Value,
) -> Query<'q, MySql, MySqlArguments> {
    match v {
        Value::Null => q.bind(None::<String>),
        // mysqlclient merender `int` sebagai literal teks; MariaDB memberi literal paling panjang 9 karakter (termasuk
        // `-`) handler `int`, selebihnya `bigint` (`Item_int::type_handler`, `MY_INT32_NUM_DECIMAL_DIGITS - 2`). Nama
        // tipe itu terlihat di pesan error (4078 `Cannot cast 'int' as 'uuid'`), jadi parameter biner diikat `LONG`
        // atau `LONGLONG` mengikuti aturan yang sama (temuan review L1c-42).
        Value::Int(i) if (-99_999_999..=999_999_999).contains(i) => match i32::try_from(*i) {
            Ok(small) => q.bind(small),
            Err(_) => q.bind(*i),
        },
        Value::Int(i) => q.bind(*i),
        Value::Float(f) => q.bind(*f),
        Value::Str(s) => q.bind(s.as_str()),
        Value::Date(d) => q.bind(*d),
        Value::Datetime(dt) => q.bind(*dt),
        Value::Time(td) => q.bind(karat_core::value::format_timedelta(*td)),
        // Literal integer 2^63..2^64-1 (filter pypika): parameter `BIGINT UNSIGNED`, dibandingkan numerik oleh
        // MariaDB seperti literal di SQL oracle (QRY-5).
        Value::Json(serde_json::Value::Number(n))
            if n.as_i64().is_none() && n.as_u64().is_some() =>
        {
            q.bind(n.as_u64())
        }
        Value::Json(j) => q.bind(j.to_string()),
    }
}

fn build<'q>(query: &str, params: &'q [Value]) -> Result<Query<'q, MySql, MySqlArguments>> {
    // MySQLdb meng-escape semua parameter sebelum query dikirim; float tak hingga/NaN gagal di sana
    // (`cursors.py:_mogrify` -> `converters.py:Float2Str`), jadi tidak ada statement yang sampai ke MariaDB.
    if let Some(repr) = params.iter().find_map(non_finite_repr) {
        return Err(DbError::NonFiniteFloat(repr));
    }
    // Teks SQL hanya dirangkai dari identifier yang sudah dicocokkan ke meta; nilai selalu lewat bind (NFR-1).
    let mut q = sqlx::query(sqlx::AssertSqlSafe(query.to_owned()));
    for p in params {
        q = bind_value(q, p);
    }
    Ok(q)
}

/// `@@max_allowed_packet` server MariaDB, dibaca sekali per proses (nilai sesi = global saat koneksi dibuka; server
/// dipakai bersama semua site Karat dan oracle).
static MAX_ALLOWED_PACKET: AtomicU64 = AtomicU64::new(0);

/// Batas bawah `max_allowed_packet` MariaDB: paket sekecil ini selalu diterima, jadi tidak perlu membaca nilainya.
const MIN_ALLOWED_PACKET: u64 = 1024;

async fn max_allowed_packet(conn: &mut MySqlConnection) -> Result<u64> {
    let cached = MAX_ALLOWED_PACKET.load(Ordering::Relaxed);
    if cached != 0 {
        return Ok(cached);
    }
    let v: i64 = sqlx::query_scalar("select cast(@@max_allowed_packet as signed)")
        .fetch_one(conn)
        .await?;
    let v = u64::try_from(v).unwrap_or(0).max(MIN_ALLOWED_PACKET);
    MAX_ALLOWED_PACKET.store(v, Ordering::Relaxed);
    Ok(v)
}

/// Paket `COM_QUERY` sepanjang `payload` byte (1 byte perintah + teks statement) yang akan dikirim mysqlclient:
/// ditolak MariaDB bila melewati `max_allowed_packet` ([`DbError::PacketTooLarge`]). Karat sendiri mengikat nilai
/// (protokol biner, FR-DB-4), jadi batasnya ditegakkan dari panjang statement teks upstream.
pub async fn check_text_packet(conn: &mut MySqlConnection, payload: u64) -> Result<()> {
    if payload <= MIN_ALLOWED_PACKET {
        return Ok(());
    }
    let max = max_allowed_packet(conn).await?;
    if payload > max {
        return Err(DbError::PacketTooLarge { len: payload, max });
    }
    Ok(())
}

/// Panjang literal `MySQLdb.connections.Connection.literal` untuk satu nilai bind: string di-escape
/// `escape_string` (`\0 \n \r \\ ' " \x1a` menjadi dua byte) dan dikutip, `NULL`, angka `repr`, tanggal/waktu
/// dikutip. Nilai JSON dirender seperti yang Karat ikat (teks JSON), perkiraan untuk list/dict (DEV-30).
fn literal_len(v: &Value) -> u64 {
    let quoted = |s: &str| {
        let esc = s
            .bytes()
            .filter(|b| matches!(b, 0 | b'\n' | b'\r' | b'\\' | b'\'' | b'"' | 0x1a))
            .count();
        2 + s.len() as u64 + esc as u64
    };
    match v {
        Value::Null => 4,
        Value::Int(i) => i.to_string().len() as u64,
        // `converters.py:Float2Str`: `repr(o)`, ditambah `e0` bila tanpa eksponen.
        Value::Float(f) => {
            let r = karat_core::json::py_float_repr(*f);
            r.len() as u64 + if r.contains('e') { 0 } else { 2 }
        }
        Value::Str(s) => quoted(s),
        Value::Date(_) => 12,
        Value::Datetime(dt) => {
            if dt.nanosecond() == 0 {
                21
            } else {
                28
            }
        }
        Value::Time(td) => quoted(&karat_core::value::format_timedelta(*td)),
        Value::Json(serde_json::Value::Bool(_)) => 1,
        Value::Json(serde_json::Value::Number(n)) => n.to_string().len() as u64,
        Value::Json(serde_json::Value::String(s)) => quoted(s),
        Value::Json(j) => quoted(&j.to_string()),
    }
}

/// Panjang paket `COM_QUERY` statement teks mysqlclient untuk `query` Karat (placeholder `?` = `%s` upstream) dengan
/// `params` (temuan review L1e-42): 1 + panjang teks query tanpa placeholder + jumlah panjang literal. Teks SQL Karat
/// bisa berbeda beberapa byte dari teks upstream (spasi, backtick), jadi batasnya perkiraan (DEV-30).
pub fn text_packet_len(query: &str, params: &[Value]) -> u64 {
    let lits: u64 = params.iter().map(literal_len).sum();
    1 + (query.len() as u64).saturating_sub(params.len() as u64) + lits
}

/// `frappe.db.sql(query, values, as_dict=True)` di dalam transaksi request: placeholder `?`, hasil berupa baris
/// dinamis. Dihitung untuk span NFR-4 ([`Tx::record_query`] dan [`QueryCounter`]).
pub async fn sql(tx: &mut Tx, query: &str, params: &[Value]) -> Result<Vec<Row>> {
    let started = Instant::now();
    let q = build(query, params)?;
    check_text_packet(tx.conn().await?, text_packet_len(query, params)).await?;
    let rows = q.fetch_all(tx.conn().await?).await;
    tx.record_query(query, started.elapsed(), false);
    counter::note_query();
    rows?.iter().map(decode_row).collect()
}

/// Statement tanpa hasil di dalam transaksi request; jumlah baris terdampak.
pub async fn execute(tx: &mut Tx, query: &str, params: &[Value]) -> Result<u64> {
    let started = Instant::now();
    let q = build(query, params)?;
    check_text_packet(tx.conn().await?, text_packet_len(query, params)).await?;
    let res = q.execute(tx.conn().await?).await;
    tx.record_query(query, started.elapsed(), true);
    counter::note_query();
    Ok(res?.rows_affected())
}

/// [`sql`] pada koneksi lepas (di luar transaksi request, mis. pekerjaan setelah respons). Tetap dihitung
/// [`QueryCounter`] yang aktif dan dicatat bila lambat (NFR-4, DOC-8).
pub async fn sql_conn(
    conn: &mut MySqlConnection,
    query: &str,
    params: &[Value],
) -> Result<Vec<Row>> {
    let q = build(query, params)?;
    check_text_packet(conn, text_packet_len(query, params)).await?;
    let started = Instant::now();
    let rows = q.fetch_all(conn).await;
    detached_query(query, started);
    rows?.iter().map(decode_row).collect()
}

/// [`execute`] pada koneksi lepas.
pub async fn execute_conn(
    conn: &mut MySqlConnection,
    query: &str,
    params: &[Value],
) -> Result<u64> {
    let q = build(query, params)?;
    check_text_packet(conn, text_packet_len(query, params)).await?;
    let started = Instant::now();
    let res = q.execute(conn).await;
    detached_query(query, started);
    Ok(res?.rows_affected())
}

/// Statement di luar [`Tx`]: hitung di span yang aktif dan catat bila di atas ambang NFR-4.
fn detached_query(query: &str, started: Instant) {
    karat_core::tx::log_slow_query(query, started.elapsed());
    counter::note_query();
}

/// Kutip identifier MariaDB dengan backtick. Pemanggil tetap wajib mencocokkan nama ke meta (FR-DB-4).
pub fn quote_ident(ident: &str) -> String {
    format!("`{}`", ident.replace('`', "``"))
}

/// Nama tabel untuk DocType: `tab<DocType>`.
pub fn table_name(doctype: &str) -> String {
    format!("tab{doctype}")
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    /// Temuan review L1e-42: panjang statement teks mysqlclient (`escape_string` menggandakan `'`), bukan panjang
    /// nilai mentah yang dikirim protokol biner.
    #[test]
    fn panjang_paket_statement_teks() {
        let q = "insert into `tabKT Types` (`name`, `body`) values (?, ?)";
        let quotes = Value::Str("'".repeat(9_000_000));
        let letters = Value::Str("a".repeat(9_000_000));
        let name = Value::from("x");
        let base = 1 + q.len() as u64 - 2 + 3;
        assert_eq!(
            text_packet_len(q, &[name.clone(), quotes]),
            base + 18_000_002
        );
        assert_eq!(text_packet_len(q, &[name, letters]), base + 9_000_002);
        assert_eq!(
            literal_len(&Value::Str("a\0b\n\\\"\u{1a}".into())),
            2 + 7 + 5
        );
        assert_eq!(literal_len(&Value::Null), 4);
        assert_eq!(literal_len(&Value::Int(-12)), 3);
        assert_eq!(literal_len(&Value::Float(1.5)), 5);
        assert_eq!(literal_len(&Value::Float(1e300)), 6);
        assert_eq!(
            literal_len(&Value::Date(time::macros::date!(2026 - 12 - 01))),
            12
        );
    }

    /// DOC-1: `MySQLdb.ProgrammingError: inf can not be used with MySQL` (500), sebelum query dikirim.
    #[test]
    fn float_tak_hingga_ditolak_seperti_mysqldb() {
        for (f, repr) in [
            (f64::INFINITY, "inf"),
            (f64::NEG_INFINITY, "-inf"),
            (f64::NAN, "nan"),
        ] {
            let params = [Value::Int(1), Value::Float(f)];
            let err = build("select ?, ?", &params).err().unwrap();
            assert!(matches!(err, DbError::NonFiniteFloat(r) if r == repr));
            let e = FrappeError::from(DbError::NonFiniteFloat(repr));
            assert_eq!(e.exc, ExcType::ProgrammingError);
            assert_eq!(e.http_status_code(), 500);
            assert_eq!(
                e.exception_line(),
                format!("MySQLdb.ProgrammingError: {repr} can not be used with MySQL")
            );
        }
        assert!(build("select ?", &[Value::Float(1e308)]).is_ok());
    }

    /// Butuh DB dev (`make karat-env`); dilewati bila KARAT_SITES tidak diset.
    #[tokio::test]
    async fn baca_kt_simple_dari_db_dev() {
        let Ok(sites_path) = std::env::var("KARAT_SITES") else {
            eprintln!("KARAT_SITES tidak diset, dilewati");
            return;
        };
        let sites = Sites::new(sites_path);
        let site = sites.get("karat.localhost").await.unwrap();
        let mut tx = Tx::new(site.pool.clone());
        let rows = sql(
            &mut tx,
            "select name, qty, rate, creation, docstatus from `tabKT Simple` where name = ?",
            &[Value::from("kt-simple-seed-1")],
        )
        .await
        .unwrap();
        assert_eq!(tx.query_count(), 1);
        let row = &rows[0];
        assert_eq!(row["qty"], Value::Int(1));
        assert_eq!(row["rate"], Value::Float(1000.5));
        assert_eq!(row["docstatus"], Value::Int(0));
        assert!(matches!(row["creation"], Value::Datetime(_)));
        tx.rollback_and_chain().await.unwrap();

        let ss = singles::get(&site, &mut tx, "System Settings")
            .await
            .unwrap();
        assert_eq!(ss.time_zone(), "Asia/Jakarta");
        let apps = globals::installed_apps(&site, &mut tx).await.unwrap();
        assert_eq!(apps.as_slice(), ["frappe", "karat_fixtures"]);
        tx.rollback_and_chain().await.unwrap();
    }
}
