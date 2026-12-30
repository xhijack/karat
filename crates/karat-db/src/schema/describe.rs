//! Read-only schema helpers (FR-DB-8): port of `frappe/database/mariadb/mysqlclient.py`
//! (`get_table_columns_description` 371-397, `get_column_type` 399-413, `has_index` 415-419, `get_column_index`
//! 421-448, `get_row_size` 534-585).
//!
//! Upstream puts the table/column names into `SHOW INDEX ... WHERE Column_name = BINARY "<f>"` and `Key_name = "<k>"`.
//! Karat reads `information_schema.STATISTICS` with parameter binding (FR-DB-4): the same rows (the same server source
//! code as `SHOW INDEX`, index order), with a `BINARY` comparison for columns and the default collation comparison for
//! index names, like `SHOW INDEX ... WHERE`.

use crate::{DbError, Row, Tx};
use karat_core::Value;

/// One row of `get_table_columns_description` (`frappe._dict`): `name`, `type`, `default`, `index`, `unique`,
/// `not_nullable`, `is_generated`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CurrentColumn {
    pub name: String,
    /// `column_type`, e.g. `varchar(140)`, `decimal(21,9)`.
    pub column_type: String,
    /// `column_default` as it is (`'A'`, `NULL`, `0`, or None if SQL NULL).
    pub default: Option<String>,
    /// First column of a non-unique index (including composite indexes).
    pub index: bool,
    /// `column_key = 'UNI'`.
    pub unique: bool,
    /// `is_nullable = 'NO'`.
    pub not_nullable: bool,
    /// `is_generated = 'ALWAYS'`.
    pub is_generated: bool,
}

/// One index row (`SHOW INDEX`): upstream only uses `Key_name`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexRow {
    pub key_name: String,
    pub column_name: String,
    pub non_unique: bool,
}

fn text(row: &Row, key: &str) -> Option<String> {
    match row.get(key) {
        Some(Value::Str(s)) => Some(s.clone()),
        Some(Value::Int(i)) => Some(i.to_string()),
        Some(Value::Json(serde_json::Value::String(s))) => Some(s.clone()),
        _ => None,
    }
}

fn flag(row: &Row, key: &str) -> bool {
    karat_core::meta::value_truthy(row.get(key))
}

/// `frappe.db.get_table_columns_description(table_name)`: upstream's query as it is (schema = `DATABASE()`).
pub async fn table_columns_description(
    tx: &mut Tx,
    table_name: &str,
) -> Result<Vec<CurrentColumn>, DbError> {
    let rows = crate::sql(
        tx,
        "select \
         column_name as 'name', \
         column_type as 'type', \
         column_default as 'default', \
         COALESCE( \
           (select 1 \
            from information_schema.statistics \
            where table_name=? \
              and column_name=columns.column_name \
              and NON_UNIQUE=1 \
              and Seq_in_index = 1 \
              and table_schema = DATABASE() \
              limit 1 \
         ), 0) as 'index', \
         column_key = 'UNI' as 'unique', \
         (is_nullable = 'NO') AS 'not_nullable', \
         (is_generated = 'ALWAYS') AS 'is_generated' \
         from information_schema.columns as columns \
         where table_name = ? \
         and table_schema = DATABASE()",
        &[Value::from(table_name), Value::from(table_name)],
    )
    .await?;
    Ok(rows
        .iter()
        .map(|r| CurrentColumn {
            name: text(r, "name").unwrap_or_default(),
            column_type: text(r, "type").unwrap_or_default(),
            default: text(r, "default"),
            index: flag(r, "index"),
            unique: flag(r, "unique"),
            not_nullable: flag(r, "not_nullable"),
            is_generated: flag(r, "is_generated"),
        })
        .collect())
}

/// `frappe.db.get_column_type(doctype, column)`: `information_schema.columns.column_type`. None if the column does not
/// exist (upstream `.run(pluck=True)[0]` -> `IndexError`; the caller maps it).
pub async fn column_type(
    tx: &mut Tx,
    doctype: &str,
    column: &str,
) -> Result<Option<String>, DbError> {
    let rows = crate::sql(
        tx,
        "SELECT `column_type` AS `column_type` FROM `information_schema`.`columns` \
         WHERE `table_name` = ? AND `column_name` = ? AND `table_schema` = DATABASE()",
        &[Value::from(crate::table_name(doctype)), Value::from(column)],
    )
    .await?;
    Ok(rows.first().and_then(|r| text(r, "column_type")))
}

fn index_rows(rows: &[Row]) -> Vec<IndexRow> {
    rows.iter()
        .map(|r| IndexRow {
            key_name: text(r, "Key_name").unwrap_or_default(),
            column_name: text(r, "Column_name").unwrap_or_default(),
            non_unique: flag(r, "Non_unique"),
        })
        .collect()
}

/// `frappe.db.has_index(table_name, index_name)`: rows of `SHOW INDEX ... WHERE Key_name='<index>'`.
pub async fn has_index(tx: &mut Tx, table_name: &str, index_name: &str) -> Result<bool, DbError> {
    let rows = crate::sql(
        tx,
        "SELECT `INDEX_NAME` AS `Key_name` FROM `information_schema`.`STATISTICS` \
         WHERE `TABLE_SCHEMA` = DATABASE() AND `TABLE_NAME` = ? AND `INDEX_NAME` = ?",
        &[Value::from(table_name), Value::from(index_name)],
    )
    .await?;
    Ok(!rows.is_empty())
}

/// `frappe.db.get_column_index(table_name, fieldname, unique)` (`mysqlclient.py:421-448`): the first index (in
/// `SHOW INDEX` order) whose first column is `fieldname` (`BINARY`), `Non_unique = not unique`, not FULLTEXT, and not a
/// composite index (has no `Seq_in_index = 2`).
pub async fn column_index(
    tx: &mut Tx,
    table_name: &str,
    fieldname: &str,
    unique: bool,
) -> Result<Option<IndexRow>, DbError> {
    let rows = crate::sql(
        tx,
        "SELECT `INDEX_NAME` AS `Key_name`, `COLUMN_NAME` AS `Column_name`, `NON_UNIQUE` AS `Non_unique` \
         FROM `information_schema`.`STATISTICS` \
         WHERE `TABLE_SCHEMA` = DATABASE() AND `TABLE_NAME` = ? AND `COLUMN_NAME` = BINARY ? \
           AND `SEQ_IN_INDEX` = 1 AND `NON_UNIQUE` = ? AND `INDEX_TYPE` != 'FULLTEXT'",
        &[
            Value::from(table_name),
            Value::from(fieldname),
            Value::Int(i64::from(!unique)),
        ],
    )
    .await?;
    for index in index_rows(&rows) {
        let clustered = crate::sql(
            tx,
            "SELECT `INDEX_NAME` FROM `information_schema`.`STATISTICS` \
             WHERE `TABLE_SCHEMA` = DATABASE() AND `TABLE_NAME` = ? AND `INDEX_NAME` = ? AND `SEQ_IN_INDEX` = 2",
            &[Value::from(table_name), Value::from(index.key_name.as_str())],
        )
        .await?;
        if clustered.is_empty() {
            return Ok(Some(index));
        }
    }
    Ok(None)
}

/// Names of the table's non-unique indexes (`MariaDBTable.alter`: `information_schema.statistics` `DISTINCT index_name`
/// `non_unique = 1`).
pub async fn plain_index_names(tx: &mut Tx, table_name: &str) -> Result<Vec<String>, DbError> {
    let rows = crate::sql(
        tx,
        "SELECT DISTINCT `index_name` AS `index_name` FROM `information_schema`.`statistics` \
         WHERE `table_schema` = DATABASE() AND `table_name` = ? AND `non_unique` = 1",
        &[Value::from(table_name)],
    )
    .await?;
    Ok(rows.iter().filter_map(|r| text(r, "index_name")).collect())
}

/// `frappe.db.get_row_size(doctype)` (`mysqlclient.py:534-585`): estimate of the maximum row size from
/// `INFORMATION_SCHEMA.COLUMNS WHERE TABLE_NAME = 'tab<dt>'` **without a `TABLE_SCHEMA` filter**, as upstream (the
/// result depends on the rights of the site DB user; customize.md 2.10, 6.2 item 16). None if `SUM` is NULL (the table
/// is not visible: upstream `int(None)` -> `TypeError`, caught by `get_row_size_utilization`).
pub async fn row_size(tx: &mut Tx, doctype: &str) -> Result<Option<i64>, DbError> {
    let rows = crate::sql(
        tx,
        "SELECT SUM(col_sizes.col_size) AS EST_MAX_ROW_SIZE \
         FROM ( \
           SELECT \
             cols.COLUMN_NAME, \
             CASE cols.DATA_TYPE \
               WHEN 'tinyint' THEN 1 \
               WHEN 'smallint' THEN 2 \
               WHEN 'mediumint' THEN 3 \
               WHEN 'int' THEN 4 \
               WHEN 'bigint' THEN 8 \
               WHEN 'float' THEN IF(cols.NUMERIC_PRECISION > 24, 8, 4) \
               WHEN 'double' THEN 8 \
               WHEN 'decimal' THEN ((cols.NUMERIC_PRECISION - cols.NUMERIC_SCALE) DIV 9)*4  + (cols.NUMERIC_SCALE DIV 9)*4 + CEIL(MOD(cols.NUMERIC_PRECISION - cols.NUMERIC_SCALE,9)/2) + CEIL(MOD(cols.NUMERIC_SCALE,9)/2) \
               WHEN 'bit' THEN (cols.NUMERIC_PRECISION + 7) DIV 8 \
               WHEN 'year' THEN 1 \
               WHEN 'date' THEN 3 \
               WHEN 'time' THEN 3 + CEIL(cols.DATETIME_PRECISION /2) \
               WHEN 'datetime' THEN 5 + CEIL(cols.DATETIME_PRECISION /2) \
               WHEN 'timestamp' THEN 4 + CEIL(cols.DATETIME_PRECISION /2) \
               WHEN 'char' THEN cols.CHARACTER_OCTET_LENGTH \
               WHEN 'binary' THEN cols.CHARACTER_OCTET_LENGTH \
               WHEN 'varchar' THEN IF(cols.CHARACTER_OCTET_LENGTH > 255, 2, 1) + cols.CHARACTER_OCTET_LENGTH \
               WHEN 'varbinary' THEN IF(cols.CHARACTER_OCTET_LENGTH > 255, 2, 1) + cols.CHARACTER_OCTET_LENGTH \
               WHEN 'tinyblob' THEN 9 \
               WHEN 'tinytext' THEN 9 \
               WHEN 'blob' THEN 10 \
               WHEN 'text' THEN 10 \
               WHEN 'mediumblob' THEN 11 \
               WHEN 'mediumtext' THEN 11 \
               WHEN 'longblob' THEN 12 \
               WHEN 'longtext' THEN 12 \
               WHEN 'enum' THEN 2 \
               WHEN 'set' THEN 8 \
               ELSE 0 \
             END AS col_size \
           FROM INFORMATION_SCHEMA.COLUMNS cols \
           WHERE cols.TABLE_NAME = ? \
         ) AS col_sizes",
        &[Value::from(crate::table_name(doctype))],
    )
    .await?;
    Ok(rows.first().and_then(|r| match r.get("EST_MAX_ROW_SIZE") {
        None | Some(Value::Null) => None,
        Some(v) => Some(karat_core::meta::value_cint(Some(v))),
    }))
}
