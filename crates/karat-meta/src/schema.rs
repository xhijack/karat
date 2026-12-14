//! Informasi skema yang dibaca loader meta, di-cache per site (D-1: in-process).
//!
//! - `frappe.db.get_tables()` (`database/mariadb/database.py:get_tables`, cache `db_tables`) untuk
//!   `table_exists`.
//! - `frappe.db.get_table_columns(doctype)` (cache `table_columns::tab<X>`).
//! - `frappe.db.estimate_count(doctype)` (`database/database.py:estimate_count`, cache 60 menit).
//!
//! L1 per proses ber-epoch [`CacheKind::Meta`] seperti [`crate::cache`] (FR-META-3): upstream menghapus
//! `table_columns::tab<dt>` dan `estimate_count::tab<dt>` lewat pola `*{dt}*` di `clear_doctype_cache`, dan
//! `db_tables` lewat `clear_global_cache`; Karat membuang semuanya saat epoch `Meta` naik (lebih sering dari
//! upstream, hanya berarti dimuat ulang). `estimate_count` tetap per proses dengan TTL 3600 detik (infra.md 2.2).

use karat_core::cache::{CacheKind, EpochMap};
use karat_core::{Ctx, Value};
use std::collections::HashSet;
use std::sync::Arc;
use time::OffsetDateTime;

/// TTL `estimate_count::tab<X>` (`expires_in_sec=60 * 60`).
const ESTIMATE_TTL_SECS: i64 = 60 * 60;

/// Key tunggal daftar tabel (`db_tables`).
const DB_TABLES: &str = "db_tables";

struct SchemaCache {
    tables: EpochMap<Arc<HashSet<String>>>,
    columns: EpochMap<Arc<Vec<String>>>,
    estimates: EpochMap<(i64, OffsetDateTime)>,
}

impl Default for SchemaCache {
    fn default() -> Self {
        Self {
            tables: EpochMap::new(CacheKind::Meta),
            columns: EpochMap::new(CacheKind::Meta),
            estimates: EpochMap::new(CacheKind::Meta),
        }
    }
}

fn cache(ctx: &Ctx) -> Arc<SchemaCache> {
    ctx.site.ext.get_or_default::<SchemaCache>()
}

/// `frappe.db.table_exists(doctype)`: `tab<doctype>` ada di daftar tabel database site.
pub async fn table_exists(ctx: &mut Ctx, doctype: &str) -> Result<bool, karat_db::DbError> {
    let table = karat_db::table_name(doctype);
    let c = cache(ctx);
    let epochs = ctx.site.epochs.clone();
    if let Some(t) = c.tables.get(&epochs, DB_TABLES) {
        return Ok(t.contains(&table));
    }
    let stamp = epochs.stamp(CacheKind::Meta);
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
    c.tables
        .insert(&epochs, stamp, DB_TABLES.to_owned(), Arc::new(set));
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
    let epochs = ctx.site.epochs.clone();
    if let Some(cols) = c.columns.get(&epochs, &table) {
        return Ok(cols);
    }
    let stamp = epochs.stamp(CacheKind::Meta);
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
        c.columns.insert(&epochs, stamp, table, cols.clone());
    }
    Ok(cols)
}

/// `frappe.db.estimate_count(doctype)`: `information_schema.tables.table_rows`, di-cache 60 menit.
pub async fn estimate_count(ctx: &mut Ctx, doctype: &str) -> Result<i64, karat_db::DbError> {
    let table = karat_db::table_name(doctype);
    let now = ctx.clock.now_utc();
    let c = cache(ctx);
    let epochs = ctx.site.epochs.clone();
    if let Some((count, at)) = c.estimates.get(&epochs, &table)
        && (now - at).whole_seconds() < ESTIMATE_TTL_SECS
    {
        return Ok(count);
    }
    let stamp = epochs.stamp(CacheKind::Meta);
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
    c.estimates.insert(&epochs, stamp, table, (count, now));
    Ok(count)
}

fn text(v: Value) -> Option<String> {
    match v {
        Value::Str(s) => Some(s),
        _ => None,
    }
}

/// `frappe.db.updatedb(doctype)` (`frappe/database/mariadb/mysqlclient.py:MariaDBDatabase.updatedb` 492-508): sinkron
/// tabel DocType dengan meta (kolom, index, unique), lalu commit (M5-D10 b, FR-DB-8).
///
/// Badan sementara commit pertama S12 (interfaces.md bagian 10, M5-D7 a): galat bertipe sampai badan
/// `validate`/`sync` masuk di commit berikutnya tahap S12. Belum ada pemanggil (S16 Custom Field/Property Setter).
pub async fn updatedb(ctx: &mut Ctx, doctype: &str) -> karat_core::FrappeResult<()> {
    let _ = ctx;
    Err(karat_core::FrappeError::not_implemented(format!(
        "updatedb {doctype} (badan S12 belum masuk)"
    )))
}
