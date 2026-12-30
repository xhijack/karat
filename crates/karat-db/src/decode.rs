//! Decodes MariaDB rows to [`Value`], replicating the oracle's mysqlclient conversion (MySQLdb +
//! MariaDBDatabase.CONVERSION_MAP): integer -> int, DECIMAL -> `Decimal` (then `float` in JSON), DATE -> date,
//! DATETIME -> datetime, TIME -> timedelta, text/JSON/BLOB -> str. A MariaDB JSON column is LONGTEXT, so it stays a
//! string.

use crate::DbError;
use indexmap::IndexMap;
use karat_core::Value;
use sqlx::mysql::MySqlRow;
use sqlx::mysql::types::MySqlTime;
use sqlx::{Column, Row as _, TypeInfo, ValueRef};
use time::{Date, Duration, PrimitiveDateTime};

pub type Row = IndexMap<String, Value>;

/// Positional query result (`cursor.description` + row tuples): duplicate column names stay separate, unlike
/// [`Row`] (`_dict(zip(...))`, duplicate names become one key).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Table {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Value>>,
}

impl Table {
    /// `fetch_as_dict`: `_dict(zip(keys, row))`; a duplicate key keeps the first position with the last value.
    ///
    /// B11 (K-G1-1): the hash of a column name is computed once per query, not once per cell. All rows use one
    /// `RandomState` (copies), so that hash is valid for every map; later key lookups stay ordinary.
    pub fn into_dicts(self) -> Vec<Row> {
        use indexmap::map::{RawEntryApiV1, raw_entry_v1::RawEntryMut};
        use std::hash::BuildHasher;
        let Table { columns, rows } = self;
        let state = std::hash::RandomState::new();
        let hashes: Vec<u64> = columns.iter().map(|c| state.hash_one(c)).collect();
        rows.into_iter()
            .map(|r| {
                let mut row = Row::with_capacity_and_hasher(columns.len(), state.clone());
                for ((col, &hash), value) in columns.iter().zip(&hashes).zip(r) {
                    match row.raw_entry_mut_v1().from_hash(hash, |k| k == col) {
                        RawEntryMut::Occupied(mut e) => {
                            *e.get_mut() = value;
                        }
                        RawEntryMut::Vacant(e) => {
                            e.insert_hashed_nocheck(hash, col.clone(), value);
                        }
                    }
                }
                row
            })
            .collect()
    }
}

/// [`crate::sql`] with a positional result ([`Table`]): `frappe.db.sql(..., as_dict=False)`.
pub async fn sql_table(
    tx: &mut crate::Tx,
    query: &str,
    params: &[Value],
) -> Result<Table, DbError> {
    let started = std::time::Instant::now();
    let q = crate::build(query, params)?;
    let rows = q.fetch_all(tx.conn().await?).await;
    tx.record_query(query, started.elapsed(), false);
    crate::counter::note_query();
    let rows = match rows {
        Ok(rows) => rows,
        Err(e) => return Err(crate::tx_error(tx, e).await),
    };
    let columns = rows
        .first()
        .map(|r| r.columns().iter().map(|c| c.name().to_owned()).collect())
        .unwrap_or_default();
    let rows = rows
        .iter()
        .map(decode_row_values)
        .collect::<Result<_, _>>()?;
    Ok(Table { columns, rows })
}

/// Values of one row in column order.
///
/// B11 (K-G1-1): the column type name is borrowed (`&str`), not copied per cell; a copy is only made for an error.
fn decode_row_values(row: &MySqlRow) -> Result<Vec<Value>, DbError> {
    let mut out = Vec::with_capacity(row.columns().len());
    for (i, col) in row.columns().iter().enumerate() {
        let ty = col.type_info().name();
        let err = |source| DbError::Decode {
            column: col.name().to_owned(),
            ty: ty.to_owned(),
            source,
        };
        let raw = row.try_get_raw(i).map_err(err)?;
        out.push(if raw.is_null() {
            Value::Null
        } else {
            decode_cell(row, i, ty).map_err(err)?
        });
    }
    Ok(out)
}

pub fn decode_row(row: &MySqlRow) -> Result<Row, DbError> {
    let mut out = IndexMap::with_capacity(row.columns().len());
    for (i, col) in row.columns().iter().enumerate() {
        let ty = col.type_info().name();
        let err = |source| DbError::Decode {
            column: col.name().to_owned(),
            ty: ty.to_owned(),
            source,
        };
        let raw = row.try_get_raw(i).map_err(err)?;
        let value = if raw.is_null() {
            Value::Null
        } else {
            decode_cell(row, i, ty).map_err(err)?
        };
        out.insert(col.name().to_owned(), value);
    }
    Ok(out)
}

pub(crate) fn decode_cell(row: &MySqlRow, i: usize, ty: &str) -> Result<Value, sqlx::Error> {
    // B11 (K-G1-1): `strip_suffix` compares only the tail; `trim_end_matches` with a `&str` pattern builds a two-way
    // searcher per cell (±5% CPU at point T3 according to the S17 profile).
    let (base, unsigned) = split_unsigned(ty);
    Ok(match base {
        "TINYINT" | "SMALLINT" | "MEDIUMINT" | "INT" | "BIGINT" | "YEAR" => {
            if unsigned {
                let u: u64 = row.try_get_unchecked(i)?;
                i64::try_from(u).map_or(Value::Float(u as f64), Value::Int)
            } else {
                Value::Int(row.try_get_unchecked(i)?)
            }
        }
        "BOOLEAN" => Value::Int(i64::from(row.try_get_unchecked::<bool, _>(i)?)),
        // The MySQL binary protocol sends DECIMAL as text; parsing it to f64 equals float(Decimal).
        "DECIMAL" => {
            let s: &str = row.try_get_unchecked(i)?;
            s.parse::<f64>()
                .map(Value::Float)
                .unwrap_or_else(|_| Value::Str(s.to_owned()))
        }
        "FLOAT" => Value::Float(f64::from(row.try_get_unchecked::<f32, _>(i)?)),
        "DOUBLE" => Value::Float(row.try_get_unchecked(i)?),
        "DATE" => Value::Date(row.try_get_unchecked::<Date, _>(i)?),
        // `database/mariadb/mysqlclient.py:MariaDBDatabase.CONVERSION_MAP` (the oracle's driver, gaps M1 C3)
        // `FIELD_TYPE.DATETIME: get_datetime`: text that starts with `0001-01-01` -> None (`utils/data.py:
        // is_invalid_date_string`, review M2 finding QRY2-2). TIMESTAMP uses MySQLdb's built-in converter
        // (its range starts at 1970).
        "DATETIME" => {
            let dt = row.try_get_unchecked::<PrimitiveDateTime, _>(i)?;
            if is_invalid_datetime(dt) {
                Value::Null
            } else {
                Value::Datetime(dt)
            }
        }
        "TIMESTAMP" => Value::Datetime(row.try_get_unchecked::<PrimitiveDateTime, _>(i)?),
        "TIME" => {
            let t: MySqlTime = row.try_get_unchecked(i)?;
            Value::Time(mysql_time_to_delta(&t))
        }
        "BIT" => Value::Int(row.try_get_unchecked::<u64, _>(i)? as i64),
        "BINARY" | "VARBINARY" | "TINYBLOB" | "BLOB" | "MEDIUMBLOB" | "LONGBLOB" => {
            let b: Vec<u8> = row.try_get_unchecked(i)?;
            Value::Str(String::from_utf8_lossy(&b).into_owned())
        }
        _ => Value::Str(row.try_get_unchecked::<String, _>(i)?),
    })
}

/// The sqlx type name without the ` UNSIGNED` suffix, and whether the suffix was there (`BIGINT UNSIGNED` -> `BIGINT`,
/// true).
fn split_unsigned(ty: &str) -> (&str, bool) {
    match ty.strip_suffix(" UNSIGNED") {
        Some(base) => (base, true),
        None => (ty, false),
    }
}

/// `get_datetime(str)` -> None: date `0001-01-01` at any time (`0000-00-00` is already NULL from the driver).
fn is_invalid_datetime(dt: PrimitiveDateTime) -> bool {
    let d = dt.date();
    d.year() == 1 && d.ordinal() == 1
}

fn mysql_time_to_delta(t: &MySqlTime) -> Duration {
    let micros = i64::from(t.hours()) * 3_600_000_000
        + i64::from(t.minutes()) * 60_000_000
        + i64::from(t.seconds()) * 1_000_000
        + i64::from(t.microseconds());
    let micros = if t.sign().is_negative() {
        -micros
    } else {
        micros
    };
    Duration::microseconds(micros)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use time::macros::datetime;

    /// `_dict(zip(keys, row))`: a duplicate key keeps the first position with the last value; an ordinary lookup finds
    /// a key that was inserted with a precomputed hash.
    #[test]
    fn into_dicts_like_dict_zip() {
        let t = Table {
            columns: vec!["a".into(), "b".into(), "a".into(), "c".into()],
            rows: vec![
                vec![Value::Int(1), Value::from("x"), Value::Int(3), Value::Null],
                vec![
                    Value::Int(4),
                    Value::from("y"),
                    Value::Int(6),
                    Value::Int(7),
                ],
            ],
        };
        let rows = t.into_dicts();
        assert_eq!(rows.len(), 2);
        let keys: Vec<&str> = rows[0].keys().map(String::as_str).collect();
        assert_eq!(keys, ["a", "b", "c"]);
        assert_eq!(rows[0].get("a"), Some(&Value::Int(3)));
        assert_eq!(rows[1].get("c"), Some(&Value::Int(7)));
        assert_eq!(rows[1].get("b"), Some(&Value::from("y")));
        assert_eq!(rows[1].get("z"), None);
        let expected: Row = [
            ("a", Value::Int(6)),
            ("b", Value::from("y")),
            ("c", Value::Int(7)),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v))
        .collect();
        assert_eq!(rows[1], expected);
        let mut r = rows[0].clone();
        r.shift_remove("a");
        r.insert("d".into(), Value::Int(9));
        assert_eq!(r.get("d"), Some(&Value::Int(9)));
        assert!(Table::default().into_dicts().is_empty());
    }

    #[test]
    fn unsigned_suffix() {
        assert_eq!(split_unsigned("BIGINT UNSIGNED"), ("BIGINT", true));
        assert_eq!(split_unsigned("INT"), ("INT", false));
        assert_eq!(split_unsigned("VARCHAR"), ("VARCHAR", false));
        assert_eq!(split_unsigned("UNSIGNED"), ("UNSIGNED", false));
    }

    #[test]
    fn datetime_0001_01_01_is_invalid() {
        assert!(is_invalid_datetime(datetime!(0001-01-01 00:00)));
        assert!(is_invalid_datetime(datetime!(0001-01-01 23:59:59.999999)));
        assert!(!is_invalid_datetime(datetime!(0001-01-02 00:00)));
        assert!(!is_invalid_datetime(datetime!(0002-01-01 00:00)));
        assert!(!is_invalid_datetime(datetime!(2026-01-01 00:00)));
    }

    /// [`sql_table`] closes a transaction that the server cancelled, like `sql` and `execute`
    /// (`tests/m6s17_tx_conflict_db.rs`). Private DB `KARAT_TEST_SITES`; None = skipped.
    #[tokio::test]
    async fn sql_table_closes_cancelled_transaction() {
        let Ok(sites) = std::env::var("KARAT_TEST_SITES") else {
            return;
        };
        let site = crate::Sites::new(sites)
            .get("karat.localhost")
            .await
            .unwrap();
        let mut ddl = crate::detached::pool(&site)
            .acquire()
            .await
            .unwrap()
            .detach();
        for sql in [
            "drop table if exists karat_tx_probe_table",
            "create table karat_tx_probe_table (id int primary key, n int not null) engine=innodb",
            "insert into karat_tx_probe_table values (1, 0)",
        ] {
            crate::execute_conn(&mut ddl, sql, &[]).await.unwrap();
        }
        let read = "select n from karat_tx_probe_table";
        let mut tx = crate::Tx::new(site.pool.clone());
        sql_table(&mut tx, read, &[]).await.unwrap();
        let write = "update karat_tx_probe_table set n = 1";
        crate::execute_conn(&mut ddl, write, &[]).await.unwrap();
        let err = sql_table(&mut tx, &format!("{read} for update"), &[]).await;
        let open = tx.in_transaction();
        tx.rollback_and_chain().await.unwrap();
        crate::execute_conn(&mut ddl, "drop table karat_tx_probe_table", &[])
            .await
            .unwrap();
        assert!(err.unwrap_err().to_string().contains("1020"));
        assert!(!open);
    }
}
