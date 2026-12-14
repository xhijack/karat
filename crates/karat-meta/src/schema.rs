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

use crate::MetaError;
use karat_core::cache::{CacheKind, EpochMap, Invalidation};
use karat_core::{Ctx, DocMeta, ExcType, FrappeError, FrappeResult, MetaRow, Value};
use karat_db::schema::{ColumnSpec, DbTable, TableSpec};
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

/// Buang `table_columns::tab<doctype>` L1 proses ini (`frappe.client_cache.delete_value(f"table_columns::{table}")`,
/// `DBTable.sync` dan `meta.py:trim_table`).
pub fn delete_table_columns(ctx: &Ctx, doctype: &str) {
    cache(ctx).columns.remove(&karat_db::table_name(doctype));
}

/// Umumkan perubahan skema `doctype` ke semua proses Karat site ini sesudah DDL ter-commit: epoch `Meta` naik di
/// proses ini dan pesan `Meta` dikirim ke `<db>|karat:invalidate`. Upstream cukup menghapus kunci
/// `table_columns::tab<dt>` di `client_cache` (L2 Redis + L1 per proses lewat `CLIENT TRACKING`); L1 skema Karat
/// tanpa TTL dan tanpa L2, jadi pembuangannya lewat bus yang sama dengan meta (lebih luas dari upstream, hanya
/// berarti dimuat ulang).
async fn announce_schema_change(ctx: &mut Ctx, doctype: &str) -> Result<(), MetaError> {
    delete_table_columns(ctx, doctype);
    let site = ctx.site.clone();
    site.epochs.bump(CacheKind::Meta);
    site.cache
        .publish_invalidate(&Invalidation::doctype(CacheKind::Meta, doctype))
        .await
        .map_err(|e| MetaError::Frappe(FrappeError::from(e)))
}

/// `frappe.db.exists("DocType", options) and frappe.get_meta(options).autoname == "UUID"` (`database/schema.py:
/// get_definition` 427-436).
async fn link_target_is_uuid(ctx: &mut Ctx, options: &str) -> Result<bool, MetaError> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "select `name` from `tabDocType` where `name` = ? limit 1",
        &[Value::from(options)],
    )
    .await?;
    if rows.is_empty() {
        return Ok(false);
    }
    let meta = crate::get_meta(ctx, options).await?;
    Ok(meta.get_str("autoname") == Some("UUID"))
}

/// Atribut teks DocField apa adanya (`Int` menjadi teks desimal); None/NULL = None.
fn text_attr(df: &MetaRow, key: &str) -> Option<String> {
    match df.get(key) {
        Some(Value::Str(s)) => Some(s.clone()),
        Some(Value::Int(i)) => Some(i.to_string()),
        Some(Value::Float(f)) => Some(karat_core::pyrepr::py_float_repr(*f)),
        Some(Value::Json(serde_json::Value::String(s))) => Some(s.clone()),
        _ => None,
    }
}

/// `DbColumn(...)` dari satu field meta (`DBTable.get_columns_from_docfields`, `schema.py:83-117`). Baris Custom Field
/// tidak punya `not_nullable` (kolom diisi None oleh `init_valid_columns`), jadi `not_nullable` None.
pub fn column_spec(df: &MetaRow, link_is_uuid: bool) -> ColumnSpec {
    ColumnSpec {
        fieldname: df.fieldname().unwrap_or_default().to_owned(),
        fieldtype: df.fieldtype().to_owned(),
        length: match df.get("length") {
            None | Some(Value::Null) => None,
            v => Some(karat_core::meta::value_cint(v)),
        },
        default: text_attr(df, "default"),
        search_index: df.truthy("search_index"),
        options: df.options().map(str::to_owned),
        unique: df.truthy("unique"),
        precision: text_attr(df, "precision"),
        not_nullable: match df.get("not_nullable") {
            None | Some(Value::Null) => None,
            v => Some(karat_core::meta::value_truthy(v)),
        },
        link_is_uuid,
    }
}

/// Bahan `DBTable(doctype, meta)` dari meta efektif: `get_fieldnames_with_value(with_field_meta=True)` (field
/// ber-nilai bukan virtual), `istable`, `track_seen`, `is_virtual`, `sort_field`, `autoname`; Link ke DocType UUID
/// diresolusi di sini (karat-db tanpa meta, M5-D10 a). `doctype` = `meta.name`; [`updatedb`] menggantinya dengan nama
/// yang diminta (tabel `tab<doctype>` upstream).
pub async fn table_spec(ctx: &mut Ctx, meta: &DocMeta) -> Result<TableSpec, MetaError> {
    let mut fields = Vec::new();
    for df in meta.fieldnames_with_value(false) {
        let link_is_uuid = match df.options() {
            Some(o) if df.fieldtype() == "Link" && !o.is_empty() => {
                link_target_is_uuid(ctx, o).await?
            }
            _ => false,
        };
        fields.push(column_spec(df, link_is_uuid));
    }
    Ok(TableSpec {
        doctype: meta.name.clone(),
        istable: meta.istable(),
        track_seen: meta.truthy("track_seen"),
        is_virtual: meta.is_virtual(),
        sort_field: meta.get_str("sort_field").map(str::to_owned),
        autoname: meta.get_str("autoname").map(str::to_owned),
        fields,
    })
}

/// `frappe.db.updatedb(doctype)` (`frappe/database/mariadb/mysqlclient.py:MariaDBDatabase.updatedb` 492-508,
/// FR-DB-8, M5-D10 b): `select issingle from tabDocType where name=%s` (tidak ada -> `Exception("Wrong doctype
/// {doctype} in updatedb")`, 500); Single tidak disentuh; selain itu `MariaDBTable(doctype, get_meta(doctype,
/// cached=False))`, `validate()`, `sync()` (`schema.py:46-54`: virtual dilewati; tabel baru -> `create()` D-4
/// S-META-10; selain itu `table_columns::tab<dt>` dibuang lalu `alter()`), lalu `commit()` (dengan after-commit).
///
/// Setiap `ALTER TABLE` di `alter()` didahului commit (`sql_ddl`), jadi tulisan pemanggil sebelum `updatedb` sudah
/// ter-commit walau `alter()` gagal (Custom Field yatim upstream ditiru). Sesudah commit akhir L1 skema semua proses
/// dibuang ([`announce_schema_change`]).
pub async fn updatedb(ctx: &mut Ctx, doctype: &str) -> FrappeResult<()> {
    let rows = karat_db::sql(
        &mut ctx.db,
        "select issingle from `tabDocType` where name=?",
        &[Value::from(doctype)],
    )
    .await?;
    let Some(row) = rows.first() else {
        return Err(FrappeError::new(
            ExcType::Exception,
            format!("Wrong doctype {doctype} in updatedb"),
        ));
    };
    if karat_core::meta::value_truthy(row.values().next()) {
        return Ok(());
    }
    let meta = crate::get_meta_uncached(ctx, doctype).await?;
    let mut spec = table_spec(ctx, &meta).await?;
    spec.doctype = doctype.to_owned();
    let is_new = !table_exists(ctx, doctype).await?;
    let mut table = DbTable::new(spec, is_new);
    table.validate(ctx).await?;
    if !table.spec.is_virtual {
        if table.is_new {
            // STUB S-META-10: `MariaDBTable.create` (tabel baru untuk DocType non-Single) belum di-port (FR-DESK-10 M6).
            return Err(ctx.not_implemented(format!(
                "DbTable.create (tabel {} belum ada)",
                table.table_name
            )));
        }
        delete_table_columns(ctx, doctype);
        table.alter(ctx).await?;
    }
    ctx.db
        .commit_and_chain()
        .await
        .map_err(karat_db::DbError::from)?;
    ctx.flush_after_commit().await;
    announce_schema_change(ctx, doctype).await?;
    Ok(())
}

/// `frappe.model.default_fields + optional_fields + child_table_fields` (`model/__init__.py:86-100`).
const TRIM_IGNORE_FIELDS: [&str; 15] = [
    "doctype",
    "name",
    "owner",
    "creation",
    "modified",
    "modified_by",
    "docstatus",
    "idx",
    "_user_tags",
    "_assign",
    "_liked_by",
    "_seen",
    "parent",
    "parentfield",
    "parenttype",
];

/// `frappe/model/meta.py:trim_table(doctype, dry_run=True)` (1015-1038): kolom tabel yang bukan field ber-nilai meta
/// segar (`get_meta(doctype, cached=False)`), bukan kolom generated, bukan `default_fields`/`optional_fields`/
/// `child_table_fields`, dan tidak berawalan `_`; tanpa `dry_run` dibuang dengan satu `drop_columns`. Tabel tidak ada
/// -> `TableMissingError("DocType", doctype)` (`MySQLdb.ProgrammingError`, `get_table_columns`). Upstream menyusun
/// daftar dari `set` (urutan acak per proses); Karat memakai urutan kolom tabel.
pub async fn trim_table(ctx: &mut Ctx, doctype: &str, dry_run: bool) -> FrappeResult<Vec<String>> {
    delete_table_columns(ctx, doctype);
    let columns = table_columns(ctx, doctype).await?;
    if columns.is_empty() {
        return Err(FrappeError::new(
            ExcType::ProgrammingError,
            format!("('DocType', {})", karat_core::pystr::repr_str(doctype)),
        ));
    }
    let meta = crate::get_meta_uncached(ctx, doctype).await?;
    let fields: HashSet<&str> = meta
        .fieldnames_with_value(false)
        .into_iter()
        .filter_map(MetaRow::fieldname)
        .collect();
    let generated: HashSet<String> = karat_db::schema::describe::table_columns_description(
        &mut ctx.db,
        &karat_db::table_name(doctype),
    )
    .await?
    .into_iter()
    .filter(|c| c.is_generated)
    .map(|c| c.name)
    .collect();
    let mut seen = HashSet::new();
    let columns_to_remove: Vec<String> = columns
        .iter()
        .filter(|c| seen.insert(c.as_str()))
        .filter(|c| !fields.contains(c.as_str()) && !generated.contains(c.as_str()))
        .filter(|c| !TRIM_IGNORE_FIELDS.contains(&c.as_str()) && !c.starts_with('_'))
        .cloned()
        .collect();
    if !columns_to_remove.is_empty() && !dry_run {
        karat_db::schema::drop_columns(ctx, doctype, &columns_to_remove).await?;
        delete_table_columns(ctx, doctype);
    }
    Ok(columns_to_remove)
}
