//! Pool per site, transaksi, query engine, DDL dan schema sync.
//!
//! M1: registry site (satu pool per site, FR-SITE-3), dekode baris MariaDB ke [`Value`] dengan tipe
//! yang sama seperti pymysql di oracle, dan eksekusi SQL berparameter.

mod decode;
mod sites;

pub use decode::{Row, decode_row};
pub use sites::{Sites, site_exists};

use karat_core::Value;
use sqlx::mysql::MySqlArguments;
use sqlx::query::Query;
use sqlx::{MySql, MySqlConnection};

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
}

pub type Result<T, E = DbError> = std::result::Result<T, E>;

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

/// `frappe.db.sql(query, values, as_dict=True)`: placeholder `?`, hasil berupa baris dinamis.
pub async fn sql(conn: &mut MySqlConnection, query: &str, params: &[Value]) -> Result<Vec<Row>> {
    // Teks SQL hanya dirangkai dari identifier yang sudah dicocokkan ke meta; nilai selalu lewat bind (NFR-1).
    let mut q = sqlx::query(sqlx::AssertSqlSafe(query.to_owned()));
    for p in params {
        q = bind_value(q, p);
    }
    let rows = q.fetch_all(conn).await?;
    rows.iter().map(decode_row).collect()
}

/// Jalankan pernyataan tanpa hasil; kembalikan jumlah baris terdampak.
pub async fn execute(conn: &mut MySqlConnection, query: &str, params: &[Value]) -> Result<u64> {
    let mut q = sqlx::query(sqlx::AssertSqlSafe(query.to_owned()));
    for p in params {
        q = bind_value(q, p);
    }
    Ok(q.execute(conn).await?.rows_affected())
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
        let mut conn = site.pool.acquire().await.unwrap();
        let rows = sql(
            &mut conn,
            "select name, qty, rate, creation, docstatus from `tabKT Simple` where name = ?",
            &[Value::from("kt-simple-seed-1")],
        )
        .await
        .unwrap();
        let row = &rows[0];
        assert_eq!(row["qty"], Value::Int(1));
        assert_eq!(row["rate"], Value::Float(1000.5));
        assert_eq!(row["docstatus"], Value::Int(0));
        assert!(matches!(row["creation"], Value::Datetime(_)));
    }
}
