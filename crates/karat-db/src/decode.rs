//! Dekode baris MariaDB ke [`Value`], meniru konversi mysqlclient (MySQLdb + MariaDBDatabase.CONVERSION_MAP) di oracle:
//! integer -> int, DECIMAL -> `Decimal` (lalu `float` saat JSON), DATE -> date, DATETIME -> datetime,
//! TIME -> timedelta, teks/JSON/BLOB -> str. Kolom JSON MariaDB adalah LONGTEXT, jadi tetap string.

use crate::DbError;
use indexmap::IndexMap;
use karat_core::Value;
use sqlx::mysql::MySqlRow;
use sqlx::mysql::types::MySqlTime;
use sqlx::{Column, Row as _, TypeInfo, ValueRef};
use time::{Date, Duration, PrimitiveDateTime};

pub type Row = IndexMap<String, Value>;

/// Hasil query posisional (`cursor.description` + tuple baris): nama kolom ganda tetap terpisah, berbeda dari
/// [`Row`] (`_dict(zip(...))`, nama ganda menjadi satu key).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Table {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Value>>,
}

impl Table {
    /// `fetch_as_dict`: `_dict(zip(keys, row))`; key ganda di posisi pertama dengan nilai terakhir.
    ///
    /// B11 (K-G1-1): hash nama kolom dihitung sekali per query, bukan sekali per sel. Semua baris memakai satu
    /// `RandomState` (salinan), sehingga hash itu sah untuk setiap map; pencarian key sesudahnya tetap biasa.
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

/// [`crate::sql`] dengan hasil posisional ([`Table`]): `frappe.db.sql(..., as_dict=False)`.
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
    let rows = rows?;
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

/// Nilai satu baris dalam urutan kolom.
///
/// B11 (K-G1-1): nama tipe kolom dipinjam (`&str`), tidak disalin per sel; salinan hanya dibuat untuk error.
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

fn decode_cell(row: &MySqlRow, i: usize, ty: &str) -> Result<Value, sqlx::Error> {
    // B11 (K-G1-1): `strip_suffix` membandingkan ekor saja; `trim_end_matches` dengan pola `&str` membangun pencari
    // two-way per sel (±5% CPU titik T3 menurut profil S17).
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
        // Protokol biner MySQL mengirim DECIMAL sebagai teks; parse ke f64 sama dengan float(Decimal).
        "DECIMAL" => {
            let s: &str = row.try_get_unchecked(i)?;
            s.parse::<f64>()
                .map(Value::Float)
                .unwrap_or_else(|_| Value::Str(s.to_owned()))
        }
        "FLOAT" => Value::Float(f64::from(row.try_get_unchecked::<f32, _>(i)?)),
        "DOUBLE" => Value::Float(row.try_get_unchecked(i)?),
        "DATE" => Value::Date(row.try_get_unchecked::<Date, _>(i)?),
        // `database/mariadb/mysqlclient.py:MariaDBDatabase.CONVERSION_MAP` (driver oracle, gaps M1 C3)
        // `FIELD_TYPE.DATETIME: get_datetime`: teks berawalan `0001-01-01` -> None (`utils/data.py:
        // is_invalid_date_string`, temuan review M2 QRY2-2). TIMESTAMP memakai konverter bawaan MySQLdb
        // (rentangnya mulai 1970).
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

/// Nama tipe sqlx tanpa akhiran ` UNSIGNED` dan apakah akhiran itu ada (`BIGINT UNSIGNED` -> `BIGINT`, true).
fn split_unsigned(ty: &str) -> (&str, bool) {
    match ty.strip_suffix(" UNSIGNED") {
        Some(base) => (base, true),
        None => (ty, false),
    }
}

/// `get_datetime(str)` -> None: tanggal `0001-01-01` jam berapa pun (`0000-00-00` sudah NULL dari driver).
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

    /// `_dict(zip(keys, row))`: key ganda tetap di posisi pertama dengan nilai terakhir; lookup biasa menemukan key
    /// yang disisip dengan hash yang dihitung di muka.
    #[test]
    fn into_dicts_seperti_dict_zip() {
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
    fn akhiran_unsigned() {
        assert_eq!(split_unsigned("BIGINT UNSIGNED"), ("BIGINT", true));
        assert_eq!(split_unsigned("INT"), ("INT", false));
        assert_eq!(split_unsigned("VARCHAR"), ("VARCHAR", false));
        assert_eq!(split_unsigned("UNSIGNED"), ("UNSIGNED", false));
    }

    #[test]
    fn datetime_0001_01_01_tidak_sah() {
        assert!(is_invalid_datetime(datetime!(0001-01-01 00:00)));
        assert!(is_invalid_datetime(datetime!(0001-01-01 23:59:59.999999)));
        assert!(!is_invalid_datetime(datetime!(0001-01-02 00:00)));
        assert!(!is_invalid_datetime(datetime!(0002-01-01 00:00)));
        assert!(!is_invalid_datetime(datetime!(2026-01-01 00:00)));
    }
}
