//! Runs the SQL of a Query Report (FR-DESK-12, M6-D14, DEV-67): `core/doctype/report/report.py:execute_query_report` ->
//! `frappe.db.sql(self.query, filters)` and `frappe.db.get_description()`.
//!
//! The SQL comes from the Report document, not from Karat's code, so:
//! - it is sent as a prepared statement (one statement; filter values are always bound) that does not enter the
//!   statement cache of the connection;
//! - the MariaDB session state it leaves behind (user variables, `GET_LOCK`, temporary tables) must not be visible to
//!   other requests (V4). sqlx has no `COM_RESET_CONNECTION`, so the connection is marked here before the SQL runs, and
//!   [`reusable`] (the pool's `after_release`, `sites.rs`) closes it when it returns to the pool. The mark is kept in
//!   the process, not in the MariaDB session, so that the SQL itself cannot remove it;
//! - the session's `max_statement_time` is set during that statement and restored afterwards, also on an error, because
//!   the Error Log and the rest of the request use the same connection. The limit belongs to the caller (HTTP request,
//!   DEV-67).
//!
//! [`StatementLimit`], the time limit for several statements of the request transaction, uses the same mark.

use crate::{
    DbError, Result, Tx, build, check_text_packet, counter, decode, text_packet_len, tx_error,
};
use futures_util::TryStreamExt as _;
use karat_core::Value;
use karat_core::busy::Pace;
use regex::Regex;
use sqlx::mysql::{MySqlConnectOptions, MySqlRow, MySqlTypeInfo};
use sqlx::{
    Column, Executor, MySqlConnection, Row as _, SqlSafeStr, Statement, Type, TypeInfo, ValueRef,
};
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// Longest lifetime of a pool connection (the same as sqlx's default, written explicitly because [`reusable`] relies on
/// it).
pub const MAX_LIFETIME: Duration = Duration::from_secs(30 * 60);

/// Lifetime of a mark. sqlx closes a connection that the server dropped or that is older than [`MAX_LIFETIME`] without
/// taking its mark. sqlx checks that age just before `after_release`; a margin of one minute keeps the mark of a
/// connection that passes right at the limit.
const MARK_LIFETIME: Duration = Duration::from_secs(MAX_LIFETIME.as_secs() + 60);

/// MariaDB server and its connection number (`connection_id()` is unique per server, not per pool).
type Key = (String, u64);

type Marks = Vec<(Key, Instant)>;

/// Connections that other requests must not use: they ran report SQL, or [`StatementLimit`] currently has its time
/// limit set on them. One connection can have more than one mark.
static USED: Mutex<Marks> = Mutex::new(Vec::new());

/// Marks that have not expired.
fn used() -> MutexGuard<'static, Marks> {
    let mut used = USED.lock().unwrap_or_else(PoisonError::into_inner);
    drop_expired(&mut used, Instant::now());
    used
}

fn drop_expired(marks: &mut Marks, now: Instant) {
    marks.retain(|(_, at)| now.saturating_duration_since(*at) <= MARK_LIFETIME);
}

/// Server key for [`reusable`].
pub fn server_key(opts: &MySqlConnectOptions) -> String {
    match opts.get_socket() {
        Some(s) => s.display().to_string(),
        None => format!("{}:{}", opts.get_host(), opts.get_port()),
    }
}

fn mark(server: &str, id: u64) {
    used().push(((server.to_owned(), id), Instant::now()));
}

/// Take all marks of `id`; true if there were any.
fn unmark(server: &str, id: u64) -> bool {
    let mut used = used();
    let before = used.len();
    used.retain(|((s, i), _)| !(*i == id && s == server));
    used.len() != before
}

/// Take one mark of `id`; other marks of that connection stay.
fn unmark_one(server: &str, id: u64) {
    let mut used = used();
    if let Some(at) = used.iter().position(|((s, i), _)| *i == id && s == server) {
        used.swap_remove(at);
    }
}

/// The pool's `after_release`: false (the connection is closed) if this connection is marked. Without marked
/// connections in this process there is no extra query.
pub async fn reusable(server: &str, conn: &mut MySqlConnection) -> Result<bool, sqlx::Error> {
    if used().is_empty() {
        return Ok(true);
    }
    let id: u64 = sqlx::query_scalar("select cast(connection_id() as unsigned)")
        .fetch_one(conn)
        .await?;
    Ok(!unmark(server, id))
}

/// Query text as `Database.sql` formats and sends it: `IFNULL_PATTERN.sub("coalesce(", query.strip())`.
pub fn normalized(query: &str) -> String {
    static IFNULL: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"(?i)ifnull\(").ok());
    let query = karat_core::pystr::py_strip(query);
    match IFNULL.as_ref() {
        Some(re) => re.replace_all(query, "coalesce(").into_owned(),
        None => query.to_owned(),
    }
}

/// Positional result of `frappe.db.sql(query, filters)` and the column names of `cursor.description` (None: a statement
/// without a result).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ReportTable {
    pub columns: Option<Vec<String>>,
    pub rows: Vec<Vec<Value>>,
}

/// Run the report's `query` in the request transaction with the values `params` bound, for at most `limit`.
pub async fn run(
    tx: &mut Tx,
    query: &str,
    params: &[Value],
    limit: Option<Duration>,
) -> Result<ReportTable> {
    let server = server_key(&tx.pool().connect_options());
    let started = Instant::now();
    let conn = tx.conn().await?;
    let (id, previous) = session(conn).await?;
    mark(&server, id);
    if let Some(limit) = limit {
        set_limit(conn, limit.as_secs_f64()).await?;
    }
    let out = fetch(conn, query, params).await;
    if limit.is_some() {
        let restored = set_limit(conn, previous).await;
        if out.is_ok() {
            restored?;
        }
    }
    tx.record_query(query, started.elapsed(), false);
    counter::note_query();
    // After the limit is restored: 1213 and 1020 (`for update`) close the transaction, which releases this connection
    // to the pool.
    match out {
        Err(DbError::Sqlx(e)) => Err(tx_error(tx, e).await),
        out => out,
    }
}

/// `with frappe.db.execution_timeout(seconds)` (`database/database.py:Database.execution_timeout`): the time limit of
/// every statement of the request transaction between [`StatementLimit::set`] and [`StatementLimit::restore`].
///
/// During that time the connection is marked, so [`reusable`] closes it if the transaction releases it before the limit
/// is restored: commit, rollback, error 1213/1020 ([`Tx::ended_by_server`]), or a cancelled request. Later statements
/// run on another connection without this limit; upstream keeps using the same connection and limit.
#[must_use = "the limit is put back by `restore`"]
#[derive(Debug)]
pub struct StatementLimit {
    key: String,
    id: u64,
    previous: f64,
}

impl StatementLimit {
    pub async fn set(tx: &mut Tx, limit: Duration) -> Result<Self> {
        let key = server_key(&tx.pool().connect_options());
        let started = Instant::now();
        let conn = tx.conn().await?;
        let (id, previous) = session(conn).await?;
        // Before the limit is set, so that a connection with an error here is not used again either.
        mark(&key, id);
        let done = set_limit(conn, limit.as_secs_f64()).await;
        tx.record_query(SET_LIMIT, started.elapsed(), false);
        counter::note_query();
        done?;
        Ok(Self { key, id, previous })
    }

    /// Restore the previous limit. Does nothing if the transaction has already released that connection.
    pub async fn restore(self, tx: &mut Tx) -> Result<()> {
        if !tx.in_transaction() {
            return Ok(());
        }
        let started = Instant::now();
        let conn = tx.conn().await?;
        if session(conn).await?.0 != self.id {
            return Ok(());
        }
        set_limit(conn, self.previous).await?;
        unmark_one(&self.key, self.id);
        tx.record_query(SET_LIMIT, started.elapsed(), false);
        counter::note_query();
        Ok(())
    }
}

/// Connection number and the `max_statement_time` of its session (seconds; 0 = no limit).
async fn session(conn: &mut MySqlConnection) -> Result<(u64, f64)> {
    let row = sqlx::query_as(
        "select cast(connection_id() as unsigned), cast(@@session.max_statement_time as double)",
    )
    .fetch_one(conn)
    .await?;
    Ok(row)
}

const SET_LIMIT: &str = "set session max_statement_time = ?";

async fn set_limit(conn: &mut MySqlConnection, seconds: f64) -> Result<()> {
    sqlx::query(SET_LIMIT).bind(seconds).execute(conn).await?;
    Ok(())
}

async fn fetch(conn: &mut MySqlConnection, query: &str, params: &[Value]) -> Result<ReportTable> {
    check_text_packet(conn, text_packet_len(query, params)).await?;
    let q = build(query, params)?.persistent(false);
    let mut rows = Vec::new();
    let mut columns = None;
    {
        // Rows are parsed one by one, so the raw result and the parsed result are not alive at the same time. As long
        // as MariaDB sends faster than rows are parsed, `try_next` never waits.
        let mut pace = Pace::default();
        let mut stream = q.fetch(&mut *conn);
        while let Some(row) = stream.try_next().await? {
            pace.step().await;
            columns.get_or_insert_with(|| names(row.columns()));
            rows.push(row_values(&row)?);
        }
    }
    let columns = match columns {
        Some(c) => c,
        // sqlx does not give column names for a result without rows.
        None => {
            let sql = sqlx::AssertSqlSafe(query.to_owned()).into_sql_str();
            names(conn.prepare(sql).await?.columns())
        }
    };
    Ok(ReportTable {
        columns: (!columns.is_empty()).then_some(columns),
        rows,
    })
}

fn names(columns: &[sqlx::mysql::MySqlColumn]) -> Vec<String> {
    columns.iter().map(|c| c.name().to_owned()).collect()
}

fn row_values(row: &MySqlRow) -> Result<Vec<Value>> {
    let cells = row.columns().iter().enumerate().map(|(i, col)| {
        let ty = col.type_info();
        let cell = match row.try_get_raw(i) {
            Ok(raw) if raw.is_null() => Ok(Value::Null),
            Ok(_) => cell(row, i, ty),
            Err(e) => Err(e),
        };
        cell.map_err(|source| DbError::Decode {
            column: col.name().to_owned(),
            ty: ty.name().to_owned(),
            source,
        })
    });
    cells.collect()
}

/// A cell as the response JSON receives it from MySQLdb. Report SQL may produce types that DocType columns do not use:
/// `int` above 2^63, `FLOAT` (6-digit text), and `bytes` (a list of numbers in JSON).
fn cell(row: &MySqlRow, i: usize, ty: &MySqlTypeInfo) -> Result<Value, sqlx::Error> {
    let bytes = |b: Vec<u8>| Value::Json(b.into());
    match ty.name() {
        "BIGINT UNSIGNED" => {
            let n: u64 = row.try_get_unchecked(i)?;
            Ok(i64::try_from(n).map_or(Value::Json(n.into()), Value::Int))
        }
        // `TINYINT(1)`: the number, not a bool.
        "BOOLEAN" => Ok(Value::Int(row.try_get_unchecked(i)?)),
        "FLOAT" => Ok(Value::Float(float_text(row.try_get_unchecked(i)?))),
        "BIT" => Ok(bytes(row.try_get_unchecked(i)?)),
        // Text with a `_bin` collation also has the BINARY flag; the charset decides.
        "BINARY" | "VARBINARY" | "TINYBLOB" | "BLOB" | "MEDIUMBLOB" | "LONGBLOB" | "GEOMETRY"
            if !<str as Type<sqlx::MySql>>::compatible(ty) =>
        {
            Ok(bytes(row.try_get_unchecked(i)?))
        }
        name => decode::decode_cell(row, i, name),
    }
}

/// MariaDB's text protocol sends FLOAT with `FLT_DIG` (6) significant digits.
fn float_text(f: f32) -> f64 {
    format!("{f:.5e}").parse().unwrap_or(f64::from(f))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn six_digit_float() {
        assert_eq!(float_text(1.1), 1.1);
        assert_eq!(float_text(16_777_216.0), 16_777_200.0);
        assert_eq!(float_text(-0.000_123_456_78), -0.000_123_457);
        assert_eq!(float_text(0.0), 0.0);
    }

    #[test]
    fn sent_text() {
        assert_eq!(
            normalized("\n select IfNull(a, ifnull(b, 1)), 'ifnull (' "),
            "select coalesce(a, coalesce(b, 1)), 'ifnull ('"
        );
    }

    #[test]
    fn connection_marks_per_server() {
        mark("uji-a", 7);
        assert!(!unmark("uji-b", 7));
        assert!(!unmark("uji-a", 8));
        assert!(unmark("uji-a", 7));
        assert!(!unmark("uji-a", 7));
    }

    /// A restored time limit does not remove the report SQL mark on the same connection.
    #[test]
    fn one_mark_taken_other_marks_stay() {
        mark("uji-c", 7);
        mark("uji-c", 7);
        unmark_one("uji-c", 8);
        unmark_one("uji-c", 7);
        assert!(unmark("uji-c", 7));
        mark("uji-c", 7);
        unmark_one("uji-c", 7);
        assert!(!unmark("uji-c", 7));
    }

    /// The mark of a connection that never returns through `after_release` disappears by itself, but not before a
    /// connection that is still alive is certain to be closed.
    #[test]
    fn marks_expire_after_connection_lifetime() {
        let now = Instant::now();
        let left = |later: Duration| {
            let mut marks = vec![(("uji".to_owned(), 7), now)];
            drop_expired(&mut marks, now + later);
            marks.len()
        };
        assert_eq!(left(Duration::ZERO), 1);
        assert_eq!(left(MAX_LIFETIME + Duration::from_secs(30)), 1);
        assert_eq!(left(MAX_LIFETIME + Duration::from_secs(61)), 0);

        // `reusable` and `mark` read the list through `used`.
        let Some(old) = now.checked_sub(MARK_LIFETIME + Duration::from_secs(1)) else {
            return;
        };
        let mut marks = USED.lock().unwrap_or_else(PoisonError::into_inner);
        marks.push((("uji-lama".to_owned(), 7), old));
        drop(marks);
        assert!(!used().iter().any(|((server, _), _)| server == "uji-lama"));
    }
}
