//! `db_check`: dump tables from the databases of both sides in a stable order.
//!
//! Read through the MariaDB text protocol (`raw_sql`), so every value appears exactly as the server's
//! text (`decimal(21,9)` → `1000.500000000`, `datetime(6)` → `… 10:59:03.005858`).
//!
//! Row order (H1, docs/m3/suite.md G1): `ORDER BY creation, parenttype, parentfield, idx, name` (the columns that
//! exist), then a stable re-sort with the key `(creation, parenttype, parentfield, idx, row without hashes)`. Child
//! rows share the `creation` of their parent and `idx` can be duplicated (`frappe.client.insert`), so the last
//! tie-breaker must not be a hash name that is random per side: "row without hashes" is the column values with
//! every token shaped like a hash name replaced by `<H>` (after the side mask). The name only separates rows that
//! are otherwise identical. Tables without `creation` and `name` (`tabSeries`, `tabSingles`, `__Auth`) are sorted
//! by all columns.

use serde_json::{Map, Value};
use sqlx::mysql::{MySqlConnectOptions, MySqlConnection};
use sqlx::{Connection, Row};
use std::cmp::Ordering;
use std::path::Path;
use std::str::FromStr;

#[derive(Debug, thiserror::Error)]
pub enum DbError {
    #[error("invalid database URL: {0}")]
    Url(sqlx::Error),
    #[error("config site {path}: {msg}")]
    SiteConfig { path: String, msg: String },
    #[error("database: {0}")]
    Sql(#[from] sqlx::Error),
    #[error("table `{0}` does not exist")]
    NoTable(String),
    #[error("invalid table name `{0}`")]
    BadTable(String),
    #[error("table `{0}` has no column `{1}`")]
    NoColumn(String, String),
}

/// Connection options from the URL `mysql://user:pass@host:port/db`.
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
        _ => Err(err("not a JSON object".into())),
    }
}

/// Connection options from `<sites>/common_site_config.json` + `<sites>/<site>/site_config.json`
/// (the shape that `scripts/karat-env.sh` writes; site keys override shared keys).
pub fn options_from_site(sites: &Path, site: &str) -> Result<MySqlConnectOptions, DbError> {
    let mut conf = read_json(&sites.join("common_site_config.json")).unwrap_or_default();
    conf.extend(read_json(&sites.join(site).join("site_config.json"))?);
    let s = |k: &str| conf.get(k).and_then(Value::as_str).map(str::to_owned);
    let db_name = s("db_name").ok_or_else(|| DbError::SiteConfig {
        path: sites.join(site).display().to_string(),
        msg: "db_name is missing".into(),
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

/// Ids of the connections to the database of `conn` that belong to other DB users and are still working: running a
/// query, or asleep for less than `idle`. Seen from the runner (root) on the oracle DB, these are web requests that
/// have not finished, including their work after the response, and running jobs. Frappe opens one connection per
/// request and closes it in `frappe.destroy`, after all `after_response` callbacks (`frappe/app.py:
/// after_response_wrapper`).
///
/// A connection asleep for `idle` is abandoned: an exception that escapes to gunicorn (HTML 500) skips
/// `frappe.destroy`, and the connection closes only when its object is garbage collected. `TIME_MS` of a `Sleep`
/// connection counts from the end of its last query, so a query that waited long for a lock still counts as working.
///
/// A user without the PROCESS privilege sees only its own connections, so the result is always empty.
pub async fn busy_connections(
    conn: &mut MySqlConnection,
    idle: std::time::Duration,
) -> Result<Vec<u64>, DbError> {
    let ids: Vec<i64> = sqlx::query_scalar(
        "SELECT ID FROM information_schema.PROCESSLIST \
         WHERE DB = DATABASE() AND USER <> SUBSTRING_INDEX(USER(), '@', 1) \
         AND NOT (COMMAND = 'Sleep' AND TIME_MS >= ?)",
    )
    .bind(u64::try_from(idle.as_millis()).unwrap_or(u64::MAX))
    .fetch_all(conn)
    .await?;
    Ok(ids
        .into_iter()
        .filter_map(|id| u64::try_from(id).ok())
        .collect())
}

fn quote_ident(name: &str) -> Result<String, DbError> {
    if name.is_empty() || name.contains('`') {
        return Err(DbError::BadTable(name.to_owned()));
    }
    Ok(format!("`{name}`"))
}

/// The DB name used by the connection options (the `<DB>` mask in MariaDB messages, M3-D9).
pub fn database_name(opts: &MySqlConnectOptions) -> Option<String> {
    opts.get_database().map(str::to_owned)
}

/// `encryption_key` of the site (`<sites>/common_site_config.json` + `<sites>/<site>/site_config.json`, site keys
/// override), for `db_check.decrypt` (H7). `Ok(None)` when the config exists but has no key.
pub fn encryption_key_from_site(sites: &Path, site: &str) -> Result<Option<String>, DbError> {
    let mut conf = read_json(&sites.join("common_site_config.json")).unwrap_or_default();
    conf.extend(read_json(&sites.join(site).join("site_config.json"))?);
    Ok(conf
        .get("encryption_key")
        .and_then(Value::as_str)
        .filter(|k| !k.is_empty())
        .map(str::to_owned))
}

/// H1 sort key columns (when the table has them), before the `name` tie-breaker.
const ORDER_KEYS: [&str; 4] = ["creation", "parenttype", "parentfield", "idx"];

/// H1 sort key of one row: the raw values of `creation`, `parenttype`, `parentfield`, and `idx` (a number).
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct OrderKey {
    pub creation: Option<String>,
    pub parenttype: Option<String>,
    pub parentfield: Option<String>,
    pub idx: Option<i64>,
}

/// One dump row before the re-sort: the H1 key (from the table columns, even when `columns` does not select them)
/// and the values of the selected columns.
#[derive(Debug, Clone, PartialEq)]
pub struct DumpRow {
    pub key: OrderKey,
    pub values: Map<String, Value>,
}

/// Dump `table` as an array of objects `{column: text|null}` in table column order, or only the
/// columns in `columns` (table order) when given. H1 row order (see the module documentation), without masks.
pub async fn dump_table(
    conn: &mut MySqlConnection,
    table: &str,
    where_clause: Option<&str>,
    columns: Option<&[String]>,
) -> Result<Value, DbError> {
    let mut rows = fetch_rows(conn, table, where_clause, columns).await?;
    Ok(finish(&mut rows, &|s: &str| s.to_owned()))
}

/// Re-sort the rows (stable) by the H1 key, then turn them into an array of objects. `key_mask` is applied to every
/// text before hash tokens are replaced by `<H>` (the runner passes the side mask, e.g. `<SID_HASH>`, so that
/// values that are random per side do not decide the order).
pub fn finish(rows: &mut [DumpRow], key_mask: &dyn Fn(&str) -> String) -> Value {
    finish_neutral(rows, key_mask, &[])
}

/// [`finish`] with `neutral` columns that do not take part in the order (values random per side that are mapped to
/// numbered placeholders after sorting, e.g. `tabSessions.sid` in the full dbdiff, K14).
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

/// Fetch the rows of `table` in the H1 SQL order (see the module documentation), not yet re-sorted.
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
    // The H1 keys that the table has; selected as extra columns at the end of the SELECT (even when not in `columns`).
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

/// Dump SQL: the selected columns, then the H1 key columns, `ORDER BY` H1 keys + `name`, or all columns when the
/// table has neither `creation` nor `name`.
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
        // Child: the H1 keys are selected at the end even when `columns` limits the list, ORDER BY keys, then name.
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
        // Without creation but with name (`__Auth`, `tabSeries`): name only.
        let auth = cols(&["doctype", "name", "fieldname", "password", "encrypted"]);
        let sql = select_sql("__Auth", &auth, &auth, &[], None).unwrap();
        assert!(sql.ends_with("FROM `__Auth` ORDER BY `name`"), "{sql}");
        // Without creation and name (`tabSingles`): all columns.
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
        // Two sides: child rows that share the parent's creation, duplicate idx (frappe.client.insert), random hash
        // names with opposite SQL order (`name`). The sorted result must be equal once the names are removed.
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
        // creation and idx are still the main keys (before the row content).
        let mut d = vec![
            row("2026-12-08 10:00:00.000002", 1, "a1", "a"),
            row(c, 3, "a2", "b"),
            row(c, 2, "a3", "c"),
        ];
        assert_eq!(
            items(&finish(&mut d, &|s: &str| s.to_owned())),
            ["c", "b", "a"]
        );
        // The side mask applies to the key too: masked values that are random per side do not decide the order.
        let mut e = vec![row(c, 1, "n", "sid-zzz"), row(c, 1, "n", "lain")];
        let masked = finish(&mut e, &|s: &str| s.replace("sid-zzz", "<SID>"));
        assert_eq!(items(&masked), ["sid-zzz", "lain"]);
    }
}
