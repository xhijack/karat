//! Pool per site, transaksi, query engine, DDL dan schema sync.
//!
//! M1: registry site (satu pool per site, FR-SITE-3), dekode baris MariaDB ke [`Value`] dengan tipe
//! yang sama seperti mysqlclient (`MySQLdb`) di oracle, eksekusi SQL berparameter di dalam transaksi request
//! ([`karat_core::Tx`], D-13), cache Single DocType per site (System Settings, OAuth Settings), dan global
//! `installed_apps`. Mesin query list (`frappe.qb.get_query`, `DatabaseQuery.execute`) ada di [`query`].

mod decode;
pub mod globals;
pub mod qb;
pub mod query;
pub mod singles;
mod sites;

pub use decode::{Row, decode_row};
pub use karat_core::Tx;
pub use sites::{ACQUIRE_TIMEOUT, DEFAULT_MAX_CONNECTIONS, Sites, site_exists};

use karat_core::{FrappeError, Value};
use sqlx::mysql::MySqlArguments;
use sqlx::query::Query;
use sqlx::{MySql, MySqlConnection};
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
        FrappeError::internal(err)
    }
}

/// Ikat satu [`Value`] ke query sqlx.
pub fn bind_value<'q>(
    q: Query<'q, MySql, MySqlArguments>,
    v: &'q Value,
) -> Query<'q, MySql, MySqlArguments> {
    match v {
        Value::Null => q.bind(None::<String>),
        Value::Int(i) => q.bind(*i),
        Value::Float(f) => q.bind(*f),
        Value::Str(s) => q.bind(s.as_str()),
        Value::Date(d) => q.bind(*d),
        Value::Datetime(dt) => q.bind(*dt),
        Value::Time(td) => q.bind(karat_core::value::format_timedelta(*td)),
        Value::Json(j) => q.bind(j.to_string()),
    }
}

fn build<'q>(query: &str, params: &'q [Value]) -> Query<'q, MySql, MySqlArguments> {
    // Teks SQL hanya dirangkai dari identifier yang sudah dicocokkan ke meta; nilai selalu lewat bind (NFR-1).
    let mut q = sqlx::query(sqlx::AssertSqlSafe(query.to_owned()));
    for p in params {
        q = bind_value(q, p);
    }
    q
}

/// `frappe.db.sql(query, values, as_dict=True)` di dalam transaksi request: placeholder `?`, hasil berupa baris
/// dinamis. Dihitung untuk span NFR-4.
pub async fn sql(tx: &mut Tx, query: &str, params: &[Value]) -> Result<Vec<Row>> {
    let started = Instant::now();
    let rows = build(query, params).fetch_all(tx.conn().await?).await;
    tx.record_query(query, started.elapsed(), false);
    rows?.iter().map(decode_row).collect()
}

/// Statement tanpa hasil di dalam transaksi request; jumlah baris terdampak.
pub async fn execute(tx: &mut Tx, query: &str, params: &[Value]) -> Result<u64> {
    let started = Instant::now();
    let res = build(query, params).execute(tx.conn().await?).await;
    tx.record_query(query, started.elapsed(), true);
    Ok(res?.rows_affected())
}

/// [`sql`] pada koneksi lepas (di luar transaksi request, mis. pekerjaan setelah respons).
pub async fn sql_conn(
    conn: &mut MySqlConnection,
    query: &str,
    params: &[Value],
) -> Result<Vec<Row>> {
    let rows = build(query, params).fetch_all(conn).await?;
    rows.iter().map(decode_row).collect()
}

/// [`execute`] pada koneksi lepas.
pub async fn execute_conn(
    conn: &mut MySqlConnection,
    query: &str,
    params: &[Value],
) -> Result<u64> {
    Ok(build(query, params).execute(conn).await?.rows_affected())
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
