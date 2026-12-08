//! `db_check`: dump tabel dari database kedua sisi dengan urutan stabil.
//!
//! Dibaca lewat protokol teks MariaDB (`raw_sql`), jadi setiap nilai tampil persis seperti
//! teks server (`decimal(21,9)` → `1000.500000000`, `datetime(6)` → `… 10:59:03.005858`).
//!
//! Urutan baris (H1, docs/m3/suite.md G1): `ORDER BY creation, parenttype, parentfield, idx, name` (kolom yang ada),
//! lalu diurutkan ulang secara stabil dengan kunci `(creation, parenttype, parentfield, idx, baris tanpa hash)`.
//! Baris child berbagi `creation` induknya dan `idx` bisa ganda (`frappe.client.insert`), jadi pemecah seri terakhir
//! tidak boleh nama hash yang acak per sisi: "baris tanpa hash" adalah nilai kolom dengan setiap token berbentuk nama
//! hash diganti `<H>` (setelah masker sisi). Nama hanya memecah baris yang selain itu identik. Tabel tanpa `creation`
//! dan `name` (`tabSeries`, `tabSingles`, `__Auth`) diurutkan menurut semua kolom.

use serde_json::{Map, Value};
use sqlx::mysql::{MySqlConnectOptions, MySqlConnection};
use sqlx::{Connection, Row};
use std::cmp::Ordering;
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

/// Nama DB yang dipakai opsi koneksi (masker `<DB>` di pesan MariaDB, M3-D9).
pub fn database_name(opts: &MySqlConnectOptions) -> Option<String> {
    opts.get_database().map(str::to_owned)
}

/// `encryption_key` site (`<sites>/common_site_config.json` + `<sites>/<site>/site_config.json`, key site menimpa),
/// untuk `db_check.decrypt` (H7). `Ok(None)` bila config ada tetapi tanpa key.
pub fn encryption_key_from_site(sites: &Path, site: &str) -> Result<Option<String>, DbError> {
    let mut conf = read_json(&sites.join("common_site_config.json")).unwrap_or_default();
    conf.extend(read_json(&sites.join(site).join("site_config.json"))?);
    Ok(conf
        .get("encryption_key")
        .and_then(Value::as_str)
        .filter(|k| !k.is_empty())
        .map(str::to_owned))
}

/// Kolom kunci urut H1 (bila ada di tabel), sebelum pemecah `name`.
const ORDER_KEYS: [&str; 4] = ["creation", "parenttype", "parentfield", "idx"];

/// Kunci urut H1 satu baris: nilai mentah `creation`, `parenttype`, `parentfield`, dan `idx` (angka).
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct OrderKey {
    pub creation: Option<String>,
    pub parenttype: Option<String>,
    pub parentfield: Option<String>,
    pub idx: Option<i64>,
}

/// Satu baris dump sebelum diurutkan ulang: kunci H1 (dari kolom tabel, walau tidak dipilih `columns`) dan nilai
/// kolom terpilih.
#[derive(Debug, Clone, PartialEq)]
pub struct DumpRow {
    pub key: OrderKey,
    pub values: Map<String, Value>,
}

/// Dump `table` sebagai array objek `{kolom: teks|null}` dengan urutan kolom tabel, atau hanya
/// kolom `columns` (urutan tabel) bila diisi. Urutan baris H1 (lihat dokumentasi modul), tanpa masker.
pub async fn dump_table(
    conn: &mut MySqlConnection,
    table: &str,
    where_clause: Option<&str>,
    columns: Option<&[String]>,
) -> Result<Value, DbError> {
    let mut rows = fetch_rows(conn, table, where_clause, columns).await?;
    Ok(finish(&mut rows, &|s: &str| s.to_owned()))
}

/// Urutkan ulang baris (stabil) dengan kunci H1, lalu jadikan array objek. `key_mask` diterapkan pada setiap teks
/// sebelum token hash diganti `<H>` (runner memberi masker sisi, mis. `<SID_HASH>`, supaya nilai acak per sisi tidak
/// menentukan urutan).
pub fn finish(rows: &mut [DumpRow], key_mask: &dyn Fn(&str) -> String) -> Value {
    finish_neutral(rows, key_mask, &[])
}

/// [`finish`] dengan kolom `neutral` yang tidak ikut menentukan urutan (nilai acak per sisi yang dipetakan ke
/// placeholder bernomor sesudah diurutkan, mis. `tabSessions.sid` di dbdiff penuh, K14).
pub fn finish_neutral(
    rows: &mut [DumpRow],
    key_mask: &dyn Fn(&str) -> String,
    neutral: &[String],
) -> Value {
    let mut keyed: Vec<(Vec<Option<String>>, &DumpRow)> = rows
        .iter()
        .map(|r| {
            let k = r
                .values
                .iter()
                .map(|(col, v)| match v {
                    _ if neutral.contains(col) => None,
                    Value::Null => None,
                    Value::String(s) => Some(crate::normalize::hashless(&key_mask(s))),
                    other => Some(crate::normalize::hashless(&key_mask(&other.to_string()))),
                })
                .collect();
            (k, r)
        })
        .collect();
    keyed.sort_by(|(ka, a), (kb, b)| match a.key.cmp(&b.key) {
        Ordering::Equal => ka.cmp(kb),
        o => o,
    });
    Value::Array(
        keyed
            .into_iter()
            .map(|(_, r)| Value::Object(r.values.clone()))
            .collect(),
    )
}

/// Ambil baris `table` dalam urutan SQL H1 (lihat dokumentasi modul), belum diurutkan ulang.
pub async fn fetch_rows(
    conn: &mut MySqlConnection,
    table: &str,
    where_clause: Option<&str>,
    columns: Option<&[String]>,
) -> Result<Vec<DumpRow>, DbError> {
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
    // Kunci H1 yang ada di tabel; dipilih sebagai kolom tambahan di akhir SELECT (walau tidak di `columns`).
    let keys: Vec<&str> = ORDER_KEYS
        .iter()
        .copied()
        .filter(|k| all_cols.iter().any(|c| c == k))
        .collect();
    let sql = select_sql(table, &all_cols, &cols, &keys, where_clause)?;
    let rows = sqlx::raw_sql(sqlx::AssertSqlSafe(sql))
        .fetch_all(&mut *conn)
        .await?;
    let text = |row: &sqlx::mysql::MySqlRow, i: usize| -> Result<Option<String>, DbError> {
        let v: Option<Vec<u8>> = row.try_get_unchecked(i)?;
        Ok(v.map(|b| String::from_utf8_lossy(&b).into_owned()))
    };
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let mut values = Map::new();
        for (i, col) in cols.iter().enumerate() {
            values.insert(
                col.clone(),
                text(&row, i)?.map_or(Value::Null, Value::String),
            );
        }
        let mut key = OrderKey::default();
        for (j, k) in keys.iter().enumerate() {
            let v = text(&row, cols.len() + j)?;
            match *k {
                "creation" => key.creation = v,
                "parenttype" => key.parenttype = v,
                "parentfield" => key.parentfield = v,
                _ => key.idx = v.and_then(|s| s.trim().parse().ok()),
            }
        }
        out.push(DumpRow { key, values });
    }
    Ok(out)
}

/// SQL dump: kolom terpilih lalu kolom kunci H1, `ORDER BY` kunci H1 + `name`, atau semua kolom bila tabel tidak
/// punya `creation` maupun `name`.
fn select_sql(
    table: &str,
    all_cols: &[String],
    cols: &[String],
    keys: &[&str],
    where_clause: Option<&str>,
) -> Result<String, DbError> {
    let has = |c: &str| all_cols.iter().any(|x| x == c);
    let mut order: Vec<String> = Vec::new();
    if has("creation") || has("name") {
        for c in keys.iter().copied().chain(has("name").then_some("name")) {
            order.push(quote_ident(c)?);
        }
    } else {
        for c in all_cols {
            order.push(quote_ident(c)?);
        }
    }
    let select = cols
        .iter()
        .map(String::as_str)
        .chain(keys.iter().copied())
        .map(quote_ident)
        .collect::<Result<Vec<_>, _>>()?
        .join(", ");
    let mut sql = format!("SELECT {select} FROM {}", quote_ident(table)?);
    if let Some(w) = where_clause {
        sql.push_str(" WHERE ");
        sql.push_str(w);
    }
    sql.push_str(" ORDER BY ");
    sql.push_str(&order.join(", "));
    Ok(sql)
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
        assert_eq!(database_name(&o).as_deref(), Some("karat_difftest"));
        assert_eq!(o.get_username(), "karat_difftest");
        assert!(options_from_site(&dir, "nope.localhost").is_err());
        assert_eq!(
            encryption_key_from_site(&dir, "karat.localhost").unwrap(),
            None
        );
        std::fs::write(
            dir.join("karat.localhost/site_config.json"),
            r#"{"db_name":"x","encryption_key":"a2FyYXQ="}"#,
        )
        .unwrap();
        assert_eq!(
            encryption_key_from_site(&dir, "karat.localhost")
                .unwrap()
                .as_deref(),
            Some("a2FyYXQ=")
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn quote_rejects_backtick() {
        assert_eq!(quote_ident("tabKT Simple").unwrap(), "`tabKT Simple`");
        assert!(quote_ident("a`b").is_err());
    }

    fn cols(c: &[&str]) -> Vec<String> {
        c.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn order_clause_child_regular_and_keyless_tables() {
        // Child: kunci H1 dipilih di akhir walau `columns` membatasi, ORDER BY kunci lalu name.
        let all = cols(&[
            "name",
            "creation",
            "modified",
            "parent",
            "parentfield",
            "parenttype",
            "idx",
            "qty",
        ]);
        let sql = select_sql(
            "tabKT Child",
            &all,
            &cols(&["name", "qty"]),
            &ORDER_KEYS,
            Some("parent = 'x'"),
        )
        .unwrap();
        assert_eq!(
            sql,
            "SELECT `name`, `qty`, `creation`, `parenttype`, `parentfield`, `idx` FROM `tabKT Child` \
             WHERE parent = 'x' ORDER BY `creation`, `parenttype`, `parentfield`, `idx`, `name`"
        );
        // Tanpa creation tetapi ber-name (`__Auth`, `tabSeries`): name saja.
        let auth = cols(&["doctype", "name", "fieldname", "password", "encrypted"]);
        let sql = select_sql("__Auth", &auth, &auth, &[], None).unwrap();
        assert!(sql.ends_with("FROM `__Auth` ORDER BY `name`"), "{sql}");
        // Tanpa creation dan name (`tabSingles`): semua kolom.
        let singles = cols(&["doctype", "field", "value"]);
        let sql = select_sql("tabSingles", &singles, &singles, &[], None).unwrap();
        assert!(
            sql.ends_with("ORDER BY `doctype`, `field`, `value`"),
            "{sql}"
        );
    }

    fn row(creation: &str, idx: i64, name: &str, item: &str) -> DumpRow {
        let mut values = Map::new();
        values.insert("name".into(), Value::String(name.into()));
        values.insert("idx".into(), Value::String(idx.to_string()));
        values.insert("item".into(), Value::String(item.into()));
        DumpRow {
            key: OrderKey {
                creation: Some(creation.into()),
                parenttype: Some("KT Parent".into()),
                parentfield: Some("items".into()),
                idx: Some(idx),
            },
            values,
        }
    }

    #[test]
    fn rows_sorted_without_depending_on_hash_names() {
        // Dua sisi: baris child berbagi creation induk, idx ganda (frappe.client.insert), nama hash acak dengan
        // urutan SQL (`name`) yang berlawanan. Hasil urut harus sama setelah nama dibuang.
        let c = "2026-12-08 10:00:00.000001";
        let mut a = vec![
            row(c, 1, "a0000aaaa1", "y"),
            row(c, 1, "b0000bbbb2", "x"),
            row(c, 2, "c0000cccc3", "z"),
        ];
        let mut b = vec![
            row(c, 1, "d0000dddd4", "x"),
            row(c, 1, "e0000eeee5", "y"),
            row(c, 2, "f0000ffff6", "z"),
        ];
        let items = |v: &Value| -> Vec<String> {
            v.as_array()
                .unwrap()
                .iter()
                .map(|r| r["item"].as_str().unwrap().to_owned())
                .collect()
        };
        let da = finish(&mut a, &|s: &str| s.to_owned());
        let db = finish(&mut b, &|s: &str| s.to_owned());
        assert_eq!(items(&da), ["x", "y", "z"]);
        assert_eq!(items(&db), ["x", "y", "z"]);
        // creation dan idx tetap kunci utama (sebelum isi baris).
        let mut d = vec![
            row("2026-12-08 10:00:00.000002", 1, "a1", "a"),
            row(c, 3, "a2", "b"),
            row(c, 2, "a3", "c"),
        ];
        assert_eq!(
            items(&finish(&mut d, &|s: &str| s.to_owned())),
            ["c", "b", "a"]
        );
        // Masker sisi ikut kunci: nilai acak per sisi yang disamarkan tidak menentukan urutan.
        let mut e = vec![row(c, 1, "n", "sid-zzz"), row(c, 1, "n", "lain")];
        let masked = finish(&mut e, &|s: &str| s.replace("sid-zzz", "<SID>"));
        assert_eq!(items(&masked), ["sid-zzz", "lain"]);
    }
}
