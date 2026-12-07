//! Informasi skema yang dibaca loader meta, di-cache per site (D-1: in-process).
//!
//! - `frappe.db.get_tables()` (`database/mariadb/database.py:get_tables`, cache `db_tables`) untuk
//!   `table_exists`.
//! - `frappe.db.get_table_columns(doctype)` (cache `table_columns::tab<X>`).
//! - `frappe.db.estimate_count(doctype)` (`database/database.py:estimate_count`, cache 60 menit).
//!
//! STUB S-META-01: cache tanpa invalidasi lintas proses; Karat di-restart setelah DB dipulihkan (G7).

use karat_core::{Ctx, Value};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, RwLock};
use time::OffsetDateTime;

/// TTL `estimate_count::tab<X>` (`expires_in_sec=60 * 60`).
const ESTIMATE_TTL_SECS: i64 = 60 * 60;

#[derive(Default)]
struct SchemaCache {
    tables: RwLock<Option<Arc<HashSet<String>>>>,
    columns: RwLock<HashMap<String, Arc<Vec<String>>>>,
    estimates: RwLock<HashMap<String, (i64, OffsetDateTime)>>,
}

fn cache(ctx: &Ctx) -> Arc<SchemaCache> {
    ctx.site.ext.get_or_default::<SchemaCache>()
}

/// `frappe.db.table_exists(doctype)`: `tab<doctype>` ada di daftar tabel database site.
pub async fn table_exists(ctx: &mut Ctx, doctype: &str) -> Result<bool, karat_db::DbError> {
    let table = karat_db::table_name(doctype);
    let c = cache(ctx);
    if let Ok(guard) = c.tables.read()
        && let Some(t) = guard.as_ref()
    {
        return Ok(t.contains(&table));
    }
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `table_name` FROM `information_schema`.`tables` WHERE `table_schema` = DATABASE()",
        &[],
    )
    .await?;
    let set: HashSet<String> = rows
        .into_iter()
        .filter_map(|r| r.into_iter().next().and_then(|(_, v)| text(v)))
        .collect();
    let exists = set.contains(&table);
    let set = Arc::new(set);
    match c.tables.write() {
        Ok(mut g) => *g = Some(set),
        Err(p) => *p.into_inner() = Some(set),
    }
    Ok(exists)
}

/// `frappe.db.get_table_columns(doctype)`: kolom `tab<doctype>` dalam urutan ordinal. Kosong bila tabel tidak
/// ada (upstream melempar `TableMissingError`; pemanggil Karat memperlakukannya sebagai "tanpa kolom").
pub async fn table_columns(
    ctx: &mut Ctx,
    doctype: &str,
) -> Result<Arc<Vec<String>>, karat_db::DbError> {
    let table = karat_db::table_name(doctype);
    let c = cache(ctx);
    if let Ok(guard) = c.columns.read()
        && let Some(cols) = guard.get(&table)
    {
        return Ok(cols.clone());
    }
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `column_name` FROM `information_schema`.`columns` \
         WHERE `table_schema` = DATABASE() AND `table_name` = ? ORDER BY `ordinal_position`",
        &[Value::from(table.as_str())],
    )
    .await?;
    let cols: Vec<String> = rows
        .into_iter()
        .filter_map(|r| r.into_iter().next().and_then(|(_, v)| text(v)))
        .collect();
    let cols = Arc::new(cols);
    if !cols.is_empty() {
        match c.columns.write() {
            Ok(mut g) => {
                g.insert(table, cols.clone());
            }
            Err(p) => {
                p.into_inner().insert(table, cols.clone());
            }
        }
    }
    Ok(cols)
}

/// `frappe.db.estimate_count(doctype)`: `information_schema.tables.table_rows`, di-cache 60 menit.
pub async fn estimate_count(ctx: &mut Ctx, doctype: &str) -> Result<i64, karat_db::DbError> {
    let table = karat_db::table_name(doctype);
    let now = ctx.clock.now_utc();
    let c = cache(ctx);
    if let Ok(guard) = c.estimates.read()
        && let Some((count, at)) = guard.get(&table)
        && (now - *at).whole_seconds() < ESTIMATE_TTL_SECS
    {
        return Ok(*count);
    }
    let rows = karat_db::sql(
        &mut ctx.db,
        "select table_rows from information_schema.tables where table_name = ? and table_schema = DATABASE()",
        &[Value::from(table.as_str())],
    )
    .await?;
    let count = rows
        .first()
        .and_then(|r| r.values().next())
        .map_or(0, |v| karat_core::meta::value_cint(Some(v)));
    match c.estimates.write() {
        Ok(mut g) => {
            g.insert(table, (count, now));
        }
        Err(p) => {
            p.into_inner().insert(table, (count, now));
        }
    }
    Ok(count)
}

fn text(v: Value) -> Option<String> {
    match v {
        Value::Str(s) => Some(s),
        _ => None,
    }
}
