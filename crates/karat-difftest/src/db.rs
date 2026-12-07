//! `db_check`: dump tabel dari database kedua sisi dengan urutan stabil.
//!
//! Dibaca lewat protokol teks MariaDB (`raw_sql`), jadi setiap nilai tampil persis seperti
//! teks server (`decimal(21,9)` → `1000.500000000`, `datetime(6)` → `… 10:59:03.005858`).
//! Baris diurutkan menurut `creation` lalu `name` bila kolomnya ada: urutan insert sama di
//! kedua sisi walau nama hash berbeda.

use serde_json::{Map, Value};
use sqlx::mysql::{MySqlConnectOptions, MySqlConnection};
use sqlx::{Connection, Row};
use std::path::Path;
use std::str::FromStr;

#[derive(Debug, thiserror::Error)]
pub enum DbError {
    #[error("URL database tidak valid: {0}")]
    Url(sqlx::Error),
    #[error("config site {path}: {msg}")]
    SiteConfig { path: String, msg: String },
    #[error("database: {0}")]
    Sql(#[from] sqlx::Error),
    #[error("tabel `{0}` tidak ada")]
    NoTable(String),
    #[error("nama tabel tidak valid `{0}`")]
    BadTable(String),
    #[error("tabel `{0}` tidak punya kolom `{1}`")]
    NoColumn(String, String),
}

/// Opsi koneksi dari URL `mysql://user:pass@host:port/db`.
pub fn options_from_url(url: &str) -> Result<MySqlConnectOptions, DbError> {
    MySqlConnectOptions::from_str(url).map_err(DbError::Url)
}

fn read_json(path: &Path) -> Result<Map<String, Value>, DbError> {
    let err = |msg: String| DbError::SiteConfig {
        path: path.display().to_string(),
        msg,
    };
    let text = std::fs::read_to_string(path).map_err(|e| err(e.to_string()))?;
    match serde_json::from_str(&text).map_err(|e| err(e.to_string()))? {
        Value::Object(m) => Ok(m),
        _ => Err(err("bukan objek JSON".into())),
    }
}

/// Opsi koneksi dari `<sites>/common_site_config.json` + `<sites>/<site>/site_config.json`
/// (bentuk yang ditulis `scripts/karat-env.sh`; key site menimpa key bersama).
pub fn options_from_site(sites: &Path, site: &str) -> Result<MySqlConnectOptions, DbError> {
    let mut conf = read_json(&sites.join("common_site_config.json")).unwrap_or_default();
    conf.extend(read_json(&sites.join(site).join("site_config.json"))?);
    let s = |k: &str| conf.get(k).and_then(Value::as_str).map(str::to_owned);
    let db_name = s("db_name").ok_or_else(|| DbError::SiteConfig {
        path: sites.join(site).display().to_string(),
        msg: "db_name tidak ada".into(),
    })?;
    let port = conf
        .get("db_port")
        .and_then(|v| {
            v.as_u64()
                .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
        })
        .and_then(|p| u16::try_from(p).ok())
        .unwrap_or(3306);
    Ok(MySqlConnectOptions::new()
        .host(&s("db_host").unwrap_or_else(|| "127.0.0.1".into()))
        .port(port)
        .username(&s("db_user").unwrap_or_else(|| db_name.clone()))
        .password(&s("db_password").unwrap_or_default())
        .database(&db_name))
}

pub async fn connect(opts: &MySqlConnectOptions) -> Result<MySqlConnection, DbError> {
    Ok(MySqlConnection::connect_with(opts).await?)
}

fn quote_ident(name: &str) -> Result<String, DbError> {
    if name.is_empty() || name.contains('`') {
        return Err(DbError::BadTable(name.to_owned()));
    }
    Ok(format!("`{name}`"))
}

/// Dump `table` sebagai array objek `{kolom: teks|null}` dengan urutan kolom tabel, atau hanya
/// kolom `columns` (urutan tabel) bila diisi.
pub async fn dump_table(
    conn: &mut MySqlConnection,
    table: &str,
    where_clause: Option<&str>,
    columns: Option<&[String]>,
) -> Result<Value, DbError> {
    let all_cols: Vec<String> = sqlx::query_scalar(
        "SELECT COLUMN_NAME FROM information_schema.COLUMNS \
         WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = ? ORDER BY ORDINAL_POSITION",
    )
    .bind(table)
    .fetch_all(&mut *conn)
    .await?;
    if all_cols.is_empty() {
        return Err(DbError::NoTable(table.to_owned()));
    }
    let cols: Vec<String> = match columns {
        None => all_cols.clone(),
        Some(wanted) => {
            if let Some(missing) = wanted.iter().find(|c| !all_cols.contains(c)) {
                return Err(DbError::NoColumn(table.to_owned(), missing.clone()));
            }
            all_cols
                .iter()
                .filter(|c| wanted.contains(c))
                .cloned()
                .collect()
        }
    };
    let mut order: Vec<String> = ["creation", "name"]
        .iter()
        .filter(|c| all_cols.iter().any(|x| x == *c))
        .map(|c| quote_ident(c))
        .collect::<Result<_, _>>()?;
    if order.is_empty() {
        order = cols
            .iter()
            .map(|c| quote_ident(c))
            .collect::<Result<_, _>>()?;
    }
    let select = cols
        .iter()
        .map(|c| quote_ident(c))
        .collect::<Result<Vec<_>, _>>()?
        .join(", ");
    let mut sql = format!("SELECT {select} FROM {}", quote_ident(table)?);
    if let Some(w) = where_clause {
        sql.push_str(" WHERE ");
        sql.push_str(w);
    }
    sql.push_str(" ORDER BY ");
    sql.push_str(&order.join(", "));
    let rows = sqlx::raw_sql(sqlx::AssertSqlSafe(sql))
        .fetch_all(&mut *conn)
        .await?;
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let mut obj = Map::new();
        for (i, col) in cols.iter().enumerate() {
            let v: Option<Vec<u8>> = row.try_get_unchecked(i)?;
            obj.insert(
                col.clone(),
                v.map_or(Value::Null, |b| {
                    Value::String(String::from_utf8_lossy(&b).into_owned())
                }),
            );
        }
        out.push(Value::Object(obj));
    }
    Ok(Value::Array(out))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn site_options_merge_common_and_site() {
        let dir = std::env::temp_dir().join(format!("karat-difftest-db-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("karat.localhost")).unwrap();
        std::fs::write(
            dir.join("common_site_config.json"),
            r#"{"db_host":"127.0.0.1","db_port":3320}"#,
        )
        .unwrap();
        std::fs::write(
            dir.join("karat.localhost/site_config.json"),
            r#"{"db_name":"karat_difftest","db_password":"pw","db_user":"karat_difftest"}"#,
        )
        .unwrap();
        let o = options_from_site(&dir, "karat.localhost").unwrap();
        assert_eq!(o.get_port(), 3320);
        assert_eq!(o.get_database(), Some("karat_difftest"));
        assert_eq!(o.get_username(), "karat_difftest");
        assert!(options_from_site(&dir, "nope.localhost").is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn quote_rejects_backtick() {
        assert_eq!(quote_ident("tabKT Simple").unwrap(), "`tabKT Simple`");
        assert!(quote_ident("a`b").is_err());
    }
}
