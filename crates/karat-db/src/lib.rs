//! Pool per site, transactions, query engine, DDL and schema sync.
//!
//! M1: site registry (one pool per site, FR-SITE-3), decoding MariaDB rows to [`Value`] with the same types as
//! mysqlclient (`MySQLdb`) in the oracle, running parameterised SQL inside the request transaction
//! ([`karat_core::Tx`], D-13), the Single DocType cache per site (System Settings, OAuth Settings), and the global
//! `installed_apps`. The list query engine (`frappe.qb.get_query`, `DatabaseQuery.execute`) is in [`query`].

pub mod cache;
mod counter;
mod decode;
pub mod detached;
pub mod globals;
pub mod manager;
pub mod qb;
pub mod query;
pub mod report_sql;
pub mod schema;
pub mod sequence;
pub mod singles;
mod sites;
mod touched;

pub use counter::QueryCounter;
pub use decode::{Row, decode_row};
pub use karat_core::Tx;
pub use sites::{
    ACQUIRE_TIMEOUT, CONFIG_TTL, DEFAULT_MAX_CONNECTIONS, Sites, refuse_tls, site_exists,
    with_config,
};
pub use touched::TouchedTables;

use karat_core::limits::QUERY_PARTS;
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
    #[error("cannot read column {column} of type {ty}: {source}")]
    Decode {
        column: String,
        ty: String,
        source: sqlx::Error,
    },
    #[error("site {0} has no db_name in its config")]
    NoDbName(String),
    /// The TLS key that is filled in the config ([`refuse_tls`]).
    #[error(
        "{0} is set in the config, but Karat does not support TLS to MariaDB yet. The connection is refused because the \
         password and data would be sent without encryption"
    )]
    TlsUnsupported(&'static str),
    #[error("unsupported sea-query bind value: {0}")]
    UnsupportedBind(String),
    /// `MySQLdb/converters.py:Float2Str`: `inf`, `-inf`, and `nan` are rejected before the query is sent
    /// (`ProgrammingError("%s can not be used with MySQL" % repr(o))`). Content = `repr(float)`.
    #[error("{0} can not be used with MySQL")]
    NonFiniteFloat(&'static str),
    /// The mysqlclient text statement (`query % args` with escaped literals) is larger than `max_allowed_packet`:
    /// MariaDB rejects the packet and drops the connection (1153/2006), then `frappe/app.py:application` fails again in
    /// `db.rollback(chain=True)`, so the exception escapes to gunicorn (review findings L1e-41, L1e-42, DEV-30).
    #[error("(1153, \"Got a packet bigger than 'max_allowed_packet' bytes\")")]
    PacketTooLarge { len: u64, max: u64 },
    /// More bind values than the parameters of one MariaDB prepared statement (1390, K-M6-36, DEV-83).
    #[error("{0}")]
    TooManyParams(String),
}

pub type Result<T, E = DbError> = std::result::Result<T, E>;

impl DbError {
    /// `is_missing_column(e) or is_table_missing(e)` (`database/mariadb/database.py`): MariaDB 1054
    /// (`ER_BAD_FIELD_ERROR`) or 1146 (`ER_NO_SUCH_TABLE`), which `frappe.db.sql(..., ignore_ddl=True)` swallows.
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

/// A DB error on the request path becomes a non-Frappe exception, 500 (in the oracle: `MySQLdb.*Error`).
impl From<DbError> for FrappeError {
    fn from(err: DbError) -> Self {
        tracing::error!(error = %err, "database error");
        match err {
            DbError::NonFiniteFloat(_) => {
                FrappeError::new(ExcType::ProgrammingError, err.to_string())
            }
            DbError::PacketTooLarge { .. } => {
                FrappeError::uncaught(ExcType::OperationalError, err.to_string())
            }
            DbError::TooManyParams(message) => {
                FrappeError::throw(ExcType::ValidationError, message)
            }
            // A MariaDB server error becomes a MySQLdb class; deadlock and lock wait timeout as in `Database.sql`
            // (`From<sqlx::Error>`, M2-D8).
            DbError::Sqlx(e) => e.into(),
            // A failure on Karat's side (config, decode, bind) has no counterpart in the oracle.
            other => FrappeError::internal(other),
        }
    }
}

/// `repr(float)` for a value that `Float2Str` rejects, None if the value is finite.
fn non_finite_repr(v: &Value) -> Option<&'static str> {
    match v {
        Value::Float(f) if f.is_nan() => Some("nan"),
        Value::Float(f) if f.is_infinite() && *f > 0.0 => Some("inf"),
        Value::Float(f) if f.is_infinite() => Some("-inf"),
        _ => None,
    }
}

/// Bind one [`Value`] to a sqlx query.
pub fn bind_value<'q>(
    q: Query<'q, MySql, MySqlArguments>,
    v: &'q Value,
) -> Query<'q, MySql, MySqlArguments> {
    match v {
        Value::Null => q.bind(None::<String>),
        // mysqlclient renders `int` as a text literal; MariaDB gives a literal of at most 9 characters (including `-`)
        // the `int` handler, anything longer `bigint` (`Item_int::type_handler`, `MY_INT32_NUM_DECIMAL_DIGITS - 2`).
        // That type name is visible in error messages (4078 `Cannot cast 'int' as 'uuid'`), so the binary parameter is
        // bound as `LONG` or `LONGLONG` by the same rule (review finding L1c-42).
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
        // Integer literals 2^63..2^64-1 (pypika filter): a `BIGINT UNSIGNED` parameter, compared numerically by MariaDB
        // like the literal in the oracle's SQL (QRY-5).
        Value::Json(serde_json::Value::Number(n))
            if n.as_i64().is_none() && n.as_u64().is_some() =>
        {
            q.bind(n.as_u64())
        }
        Value::Json(j) => q.bind(j.to_string()),
    }
}

/// Message of the [`QUERY_PARTS`] limit, the same for the guard in the query engine and the bind count of a whole
/// statement.
pub(crate) fn too_large_message() -> String {
    format!("Query is too large: more than {QUERY_PARTS} conditions, values, or fields")
}

fn build<'q>(query: &str, params: &'q [Value]) -> Result<Query<'q, MySql, MySqlArguments>> {
    // MySQLdb escapes all parameters before the query is sent; an infinite/NaN float fails there
    // (`cursors.py:_mogrify` -> `converters.py:Float2Str`), so no statement reaches MariaDB.
    if let Some(repr) = params.iter().find_map(non_finite_repr) {
        return Err(DbError::NonFiniteFloat(repr));
    }
    if params.len() > QUERY_PARTS {
        return Err(DbError::TooManyParams(too_large_message()));
    }
    // SQL text is only assembled from identifiers already matched against meta; values always go through a bind
    // (NFR-1).
    let mut q = sqlx::query(sqlx::AssertSqlSafe(query.to_owned()));
    for p in params {
        q = bind_value(q, p);
    }
    Ok(q)
}

/// `@@max_allowed_packet` of the MariaDB server, read once per process (session value = global when the connection is
/// opened; all Karat sites and the oracle share the server).
static MAX_ALLOWED_PACKET: AtomicU64 = AtomicU64::new(0);

/// Lower bound of MariaDB's `max_allowed_packet`: a packet this small is always accepted, so its value need not be
/// read.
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

/// The `COM_QUERY` packet of `payload` bytes (1 command byte + statement text) that mysqlclient would send:
/// MariaDB rejects it if it exceeds `max_allowed_packet` ([`DbError::PacketTooLarge`]). Karat itself binds values
/// (binary protocol, FR-DB-4), so the limit is enforced from the length of upstream's text statement.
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

/// Length of the `MySQLdb.connections.Connection.literal` literal for one bind value: a string is escaped by
/// `escape_string` (`\0 \n \r \\ ' " \x1a` become two bytes) and quoted, `NULL`, numbers as `repr`, dates/times
/// quoted. JSON values are rendered the way Karat binds them (JSON text), an estimate for list/dict (DEV-30).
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
        // `converters.py:Float2Str`: `repr(o)`, plus `e0` if there is no exponent.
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

/// Length of the `COM_QUERY` packet of the mysqlclient text statement for Karat's `query` (placeholder `?` = upstream's
/// `%s`) with `params` (review finding L1e-42): 1 + length of the query text without placeholders + the sum of the
/// literal lengths. Karat's SQL text can differ by a few bytes from upstream's (spaces, backticks), so the limit is an
/// estimate (DEV-30).
pub fn text_packet_len(query: &str, params: &[Value]) -> u64 {
    let lits: u64 = params.iter().map(literal_len).sum();
    1 + (query.len() as u64).saturating_sub(params.len() as u64) + lits
}

/// `frappe.db.sql(query, values, as_dict=True)` inside the request transaction: `?` placeholders, the result is
/// dynamic rows. Counted for the NFR-4 span ([`Tx::record_query`] and [`QueryCounter`]).
pub async fn sql(tx: &mut Tx, query: &str, params: &[Value]) -> Result<Vec<Row>> {
    let started = Instant::now();
    let q = build(query, params)?;
    check_text_packet(tx.conn().await?, text_packet_len(query, params)).await?;
    let rows = q.fetch_all(tx.conn().await?).await;
    tx.record_query(query, started.elapsed(), false);
    counter::note_query();
    let rows = match rows {
        Ok(rows) => rows,
        Err(e) => return Err(tx_error(tx, e).await),
    };
    touched::note(query, params);
    rows.iter().map(decode_row).collect()
}

/// Statement error in the request transaction. A transaction that the server cancelled is closed in [`Tx`] too
/// ([`Tx::ended_by_server`]), so a caller that swallows the error continues in a new transaction, like upstream.
pub(crate) async fn tx_error(tx: &mut Tx, err: sqlx::Error) -> DbError {
    tx.ended_by_server(&err).await;
    err.into()
}

/// Statement without a result inside the request transaction; the number of affected rows.
pub async fn execute(tx: &mut Tx, query: &str, params: &[Value]) -> Result<u64> {
    let started = Instant::now();
    let q = build(query, params)?;
    check_text_packet(tx.conn().await?, text_packet_len(query, params)).await?;
    let res = q.execute(tx.conn().await?).await;
    tx.record_query(query, started.elapsed(), true);
    counter::note_query();
    let affected = match res {
        Ok(done) => done.rows_affected(),
        Err(e) => return Err(tx_error(tx, e).await),
    };
    touched::note(query, params);
    Ok(affected)
}

/// [`sql`] on a detached connection (outside the request transaction, e.g. work after the response). Still counted by
/// the active [`QueryCounter`] and logged if slow (NFR-4, DOC-8).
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

/// [`execute`] on a detached connection.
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
    let affected = res?.rows_affected();
    touched::note(query, params);
    Ok(affected)
}

/// Statement outside [`Tx`]: count it in the active span and log it if it is above the NFR-4 threshold.
fn detached_query(query: &str, started: Instant) {
    karat_core::tx::log_slow_query(query, started.elapsed());
    counter::note_query();
}

/// Quote a MariaDB identifier with backticks. The caller must still match the name against meta (FR-DB-4).
pub fn quote_ident(ident: &str) -> String {
    format!("`{}`", ident.replace('`', "``"))
}

/// Table name of a DocType: `tab<DocType>`.
pub fn table_name(doctype: &str) -> String {
    format!("tab{doctype}")
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    /// Review finding L1e-42: the length of the mysqlclient text statement (`escape_string` doubles `'`), not the
    /// length of the raw value that the binary protocol sends.
    #[test]
    fn text_statement_packet_length() {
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

    /// DOC-1: `MySQLdb.ProgrammingError: inf can not be used with MySQL` (500), before the query is sent.
    #[test]
    fn infinite_float_rejected_like_mysqldb() {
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

    /// Needs the dev DB (`make karat-env`); skipped if KARAT_SITES is not set.
    #[tokio::test]
    async fn read_kt_simple_from_dev_db() {
        let Ok(sites_path) = std::env::var("KARAT_SITES") else {
            eprintln!("KARAT_SITES is not set, skipped");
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
