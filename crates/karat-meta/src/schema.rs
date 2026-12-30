//! Schema information that the meta loader reads, cached per site (D-1: in-process).
//!
//! - `frappe.db.get_tables()` (`database/mariadb/database.py:get_tables`, cache `db_tables`) for
//!   `table_exists`.
//! - `frappe.db.get_table_columns(doctype)` (cache `table_columns::tab<X>`).
//! - `frappe.db.estimate_count(doctype)` (`database/database.py:estimate_count`, cached for 60 minutes).
//!
//! An L1 per process with the [`CacheKind::Meta`] epoch, like [`crate::cache`] (FR-META-3): upstream deletes
//! `table_columns::tab<dt>` and `estimate_count::tab<dt>` through the pattern `*{dt}*` in `clear_doctype_cache`, and
//! `db_tables` through `clear_global_cache`; Karat drops all of them when the `Meta` epoch goes up (more often than
//! upstream, which only means a reload). `estimate_count` stays per process with a TTL of 3600 seconds (infra.md 2.2).

use crate::MetaError;
use karat_core::cache::{CacheKind, EpochMap, Invalidation};
use karat_core::{Ctx, DocMeta, ExcType, FrappeError, FrappeResult, MetaRow, Value};
use karat_db::schema::{ColumnSpec, DbTable, TableSpec};
use std::collections::HashSet;
use std::sync::Arc;
use time::OffsetDateTime;

/// TTL `estimate_count::tab<X>` (`expires_in_sec=60 * 60`).
const ESTIMATE_TTL_SECS: i64 = 60 * 60;

/// The single key of the table list (`db_tables`).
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

/// `frappe.db.table_exists(doctype)`: `tab<doctype>` is in the table list of the site database.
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

/// `frappe.db.get_table_columns(doctype)`: the columns of `tab<doctype>` in ordinal order. Empty when the table does
/// not exist (upstream raises `TableMissingError`; Karat's callers treat it as "no columns").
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

/// `frappe.db.estimate_count(doctype)`: `information_schema.tables.table_rows`, cached for 60 minutes.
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

/// Drop `table_columns::tab<doctype>` from the L1 of this process
/// (`frappe.client_cache.delete_value(f"table_columns::{table}")`, `DBTable.sync` and `meta.py:trim_table`).
pub fn delete_table_columns(ctx: &Ctx, doctype: &str) {
    cache(ctx).columns.remove(&karat_db::table_name(doctype));
}

/// Announce a schema change of `doctype` to all Karat processes of this site after its DDL is committed: the `Meta`
/// epoch goes up in this process and a `Meta` message is sent to `<db>|karat:invalidate`. Upstream only needs to delete
/// the key `table_columns::tab<dt>` in `client_cache` (L2 Redis + L1 per process through `CLIENT TRACKING`); Karat's
/// schema L1 has no TTL and no L2, so it is dropped through the same bus as meta (broader than upstream, which only
/// means a reload).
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

/// Text attribute of a DocField as it is (`Int` becomes decimal text); None/NULL = None.
fn text_attr(df: &MetaRow, key: &str) -> Option<String> {
    match df.get(key) {
        Some(Value::Str(s)) => Some(s.clone()),
        Some(Value::Int(i)) => Some(i.to_string()),
        Some(Value::Float(f)) => Some(karat_core::pyrepr::py_float_repr(*f)),
        Some(Value::Json(serde_json::Value::String(s))) => Some(s.clone()),
        _ => None,
    }
}

/// `DbColumn(...)` from one meta field (`DBTable.get_columns_from_docfields`, `schema.py:83-117`). Custom Field rows
/// have no `not_nullable` (the column is filled with None by `init_valid_columns`), so `not_nullable` is None.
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

/// Material for `DBTable(doctype, meta)` from the effective meta: `get_fieldnames_with_value(with_field_meta=True)`
/// (non-virtual fields with a value), `istable`, `track_seen`, `is_virtual`, `sort_field`, `autoname`; a Link to a UUID
/// DocType is resolved here (karat-db has no meta, M5-D10 a). `doctype` = `meta.name`; [`updatedb`] replaces it with
/// the requested name (table `tab<doctype>` upstream).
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
        engine: meta.get_str("engine").map(str::to_owned),
        row_format: meta.get_str("row_format").map(str::to_owned),
        fields,
    })
}

/// `frappe.db.updatedb(doctype)` (`frappe/database/mariadb/mysqlclient.py:MariaDBDatabase.updatedb` 492-508,
/// FR-DB-8, M5-D10 b): `select issingle from tabDocType where name=%s` (not there -> `Exception("Wrong doctype
/// {doctype} in updatedb")`, 500); a Single is not touched; otherwise `MariaDBTable(doctype, get_meta(doctype,
/// cached=False))`, `validate()`, `sync()` (`schema.py:46-54`: virtual is skipped; new table ->
/// `create()`; otherwise `table_columns::tab<dt>` is dropped and then `alter()`), then `commit()` (with after-commit).
///
/// Every `ALTER TABLE` in `alter()` is preceded by a commit (`sql_ddl`), so the caller's writes before `updatedb` are
/// already committed even when `alter()` fails (the orphan Custom Field of upstream is replicated). After the final
/// commit the schema L1 of all processes is dropped ([`announce_schema_change`]). When `alter()` fails after part of
/// the DDL is committed (e.g. ADD COLUMN succeeded and then ADD INDEX 1059), the schema change is still announced
/// before the error is passed on (G2B-3 review G2): upstream drops `table_columns::tab<dt>` across processes before
/// `alter()` (`DBTable.sync` line 52, `ClientCache.delete_value` + client tracking), so other processes do not hold the
/// old column list.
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
        let synced = if table.is_new {
            table.create(ctx).await
        } else {
            delete_table_columns(ctx, doctype);
            table.alter(ctx).await
        };
        if let Err(e) = synced {
            // Error of `create()`/`alter()` that is passed on. A failed publish (Redis connection lost) does not hide
            // it: the epoch and L1 of this process are dropped before the publish, and a disconnected pub/sub bus in
            // another process raises all epochs when it reconnects (`karat_core::cache`, M2-D4).
            let _announced = announce_schema_change(ctx, doctype).await;
            return Err(e);
        }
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

/// `frappe/model/meta.py:trim_table(doctype, dry_run=True)` (1015-1038): table columns that are not value fields of the
/// fresh meta (`get_meta(doctype, cached=False)`), not generated columns, not `default_fields`/`optional_fields`/
/// `child_table_fields`, and do not start with `_`; without `dry_run` they are dropped with one `drop_columns`. No such
/// table -> `TableMissingError("DocType", doctype)` (`MySQLdb.ProgrammingError`, `get_table_columns`). Upstream builds
/// the list from a `set` (random order per process); Karat uses the column order of the table. After the columns are
/// dropped, the schema change is announced to all processes ([`announce_schema_change`], G2B-3 review G2): upstream
/// `client_cache.delete_value(key)` drops the L1 copy of other processes through client tracking, and the caller
/// `customize_form.py:trim_table` (679-689) does not call `clear_cache`.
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
        announce_schema_change(ctx, doctype).await?;
    }
    Ok(columns_to_remove)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;
    use karat_core::cache::CacheEpochs;
    use karat_core::tx::TxEvent;
    use karat_core::{Site, SystemClock};
    use std::sync::Arc;

    /// DocType DDL fixture v5 (F1, M5-D10 f).
    const DT: &str = "KT Customize";
    /// Prefix of the test Custom Fields (dropped at the start and end of the test).
    const PREFIX: &str = "custom_s12_";

    /// DDL tests on `tabKT Customize` run serially (both clean the `custom_s12_*` columns).
    static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

    /// Administrator Ctx on a private DB (`KARAT_TEST_SITES`) with its own Redis prefix and epochs (rule A9,
    /// K-M5-9: the invalidation messages of `updatedb` do not reach other tests); None = skipped.
    async fn db_ctx() -> Option<Ctx> {
        let sites = std::env::var("KARAT_TEST_SITES").ok()?;
        let sites = karat_db::Sites::new(std::path::PathBuf::from(sites));
        let site = sites.get("karat.localhost").await.ok()?;
        let ss = karat_db::singles::get_detached(&site, "System Settings")
            .await
            .ok()?;
        let suffix = karat_core::random::generate_hash(8).ok()?;
        let prefix = format!("{}_ts12{suffix}", site.cache.db_name());
        let isolated = Site::new(
            site.name.clone(),
            site.config.clone(),
            site.pool.clone(),
            karat_core::cache::SiteCache::new(site.cache.backend().clone(), &prefix),
            Arc::new(CacheEpochs::default()),
        );
        let mut ctx = Ctx::new(
            Arc::new(isolated),
            karat_core::RequestHead::for_test("POST", "/api/method/x", &[]),
            Arc::new(SystemClock),
            ss,
        );
        ctx.set_user("Administrator", Some("System User".into()));
        Some(ctx)
    }

    /// One minimal Custom Field directly in `tabCustom Field` (the Custom Field controller path belongs to S16).
    async fn insert_custom_field(ctx: &mut Ctx, idx: i64, f: &[(&str, Value)]) {
        let fieldname = f
            .iter()
            .find(|(k, _)| *k == "fieldname")
            .and_then(|(_, v)| v.as_str())
            .unwrap()
            .to_owned();
        let mut cols = vec![
            "name",
            "dt",
            "idx",
            "creation",
            "modified",
            "owner",
            "modified_by",
        ];
        let mut vals: Vec<Value> = vec![
            Value::from(format!("{DT}-{fieldname}")),
            Value::from(DT),
            Value::Int(idx),
            Value::from("2026-12-14 00:00:00"),
            Value::from("2026-12-14 00:00:00"),
            Value::from("Administrator"),
            Value::from("Administrator"),
        ];
        for (k, v) in f {
            cols.push(k);
            vals.push(v.clone());
        }
        let sql = format!(
            "insert into `tabCustom Field` ({}) values ({})",
            cols.iter()
                .map(|c| karat_db::quote_ident(c))
                .collect::<Vec<_>>()
                .join(", "),
            vec!["?"; vals.len()].join(", ")
        );
        karat_db::execute(&mut ctx.db, &sql, &vals).await.unwrap();
    }

    /// Drop the Custom Fields and `custom_s12_*` columns left by the tests (test DDL, not a product path).
    async fn cleanup(ctx: &mut Ctx) {
        ctx.db.rollback_and_chain().await.unwrap();
        karat_db::execute(
            &mut ctx.db,
            "delete from `tabCustom Field` where dt = ? and fieldname like ?",
            &[Value::from(DT), Value::from(format!("{PREFIX}%"))],
        )
        .await
        .unwrap();
        ctx.db.commit_and_chain().await.unwrap();
        let cols = table_columns(ctx, DT).await.unwrap();
        let drops: Vec<String> = cols
            .iter()
            .filter(|c| c.starts_with(PREFIX))
            .map(|c| format!("DROP {}", karat_db::quote_ident(c)))
            .collect();
        if !drops.is_empty() {
            karat_db::execute(
                &mut ctx.db,
                &format!("ALTER TABLE `tab{DT}` {}", drops.join(", ")),
                &[],
            )
            .await
            .unwrap();
        }
        ctx.db.commit_and_chain().await.unwrap();
        delete_table_columns(ctx, DT);
        ctx.site.epochs.bump(CacheKind::Meta);
    }

    fn alters(events: &[TxEvent]) -> Vec<String> {
        events
            .iter()
            .filter_map(|e| match e {
                TxEvent::Statement { sql, write: true } if sql.starts_with("ALTER") => {
                    Some(sql.clone())
                }
                _ => None,
            })
            .collect()
    }

    async fn column_types(ctx: &mut Ctx) -> Vec<(String, String, Option<String>, String, String)> {
        let rows = karat_db::sql(
            &mut ctx.db,
            "select column_name, column_type, column_default, is_nullable, column_key \
             from information_schema.columns where table_schema = database() and table_name = ? \
             and column_name like ? order by ordinal_position",
            &[
                Value::from(format!("tab{DT}")),
                Value::from(format!("{PREFIX}%")),
            ],
        )
        .await
        .unwrap();
        rows.into_iter()
            .map(|r| {
                let t = |k: &str| match r.get(k) {
                    Some(Value::Str(s)) => Some(s.clone()),
                    _ => None,
                };
                (
                    t("column_name").unwrap_or_default(),
                    t("column_type").unwrap_or_default(),
                    t("column_default"),
                    t("is_nullable").unwrap_or_default(),
                    t("column_key").unwrap_or_default(),
                )
            })
            .collect()
    }

    /// A Custom Field of every `type_map` fieldtype in KT Customize (Link to KT UUID, Int length 15, Currency precision
    /// 2, Check default 1, Data unique, Select with `search_index`) plus one Section Break.
    async fn insert_all_fieldtypes(ctx: &mut Ctx, fieldtypes: &[&str]) {
        for (i, ft) in fieldtypes.iter().enumerate() {
            let fieldname = format!("{PREFIX}{}", ft.to_lowercase().replace(' ', "_"));
            let mut f = vec![
                ("fieldname", Value::from(fieldname.as_str())),
                ("label", Value::from(*ft)),
                ("fieldtype", Value::from(*ft)),
            ];
            match *ft {
                "Link" => f.push(("options", Value::from("KT UUID"))),
                "Int" => f.push(("length", Value::Int(15))),
                "Currency" => f.push(("precision", Value::from("2"))),
                "Check" => f.push(("default", Value::from("1"))),
                "Data" => f.push(("unique", Value::Int(1))),
                "Select" => f.push(("search_index", Value::Int(1))),
                _ => {}
            }
            insert_custom_field(ctx, i64::try_from(i).unwrap() + 100, &f).await;
        }
        insert_custom_field(
            ctx,
            200,
            &[
                (
                    "fieldname",
                    Value::from(format!("{PREFIX}section").as_str()),
                ),
                ("label", Value::from("Section")),
                ("fieldtype", Value::from("Section Break")),
            ],
        )
        .await;
    }

    /// Not an automatic test: leaves the Custom Fields and the columns made by Karat's `updatedb` in the private DB so
    /// that `scripts/roundtrip.sh <db> --copy` runs schema-noop (H-C4) on a schema made by Karat (done criterion of
    /// S12). Cleaned by the `updatedb_kt_customize_db` test (cleanup at the start) or by running this again.
    ///
    /// ```text
    /// KARAT_TEST_SITES=$PWD/var/sites-karat_m5s12 cargo test -p karat-meta --lib schema::tests::leave -- --ignored
    /// ```
    #[tokio::test]
    #[ignore = "manual: leaves a schema behind for the schema-noop roundtrip"]
    async fn leave_schema_for_schema_noop() {
        let _serial = SERIAL.lock().await;
        let Some(mut ctx) = db_ctx().await else {
            eprintln!("KARAT_TEST_SITES is not set, skipped");
            return;
        };
        cleanup(&mut ctx).await;
        let fieldtypes: Vec<&str> = karat_db::schema::type_map::TYPE_MAP
            .iter()
            .map(|(ft, _)| *ft)
            .collect();
        insert_all_fieldtypes(&mut ctx, &fieldtypes).await;
        updatedb(&mut ctx, DT).await.unwrap();
        updatedb(&mut ctx, DT).await.unwrap();
    }

    /// `updatedb` (FR-DB-8): the column of every value fieldtype from Custom Fields is added through `ALTER TABLE`,
    /// each preceded by a commit (earlier writes are not rolled back), a commit at the end, a second call without DDL;
    /// a unique Int on a table with rows fails with 1062 (`ValidationError`) and its Custom Field stays committed (the
    /// orphan Custom Field of upstream, customize.md 2.6); a Single DocType is skipped; an unknown DocType
    /// `Wrong doctype`.
    #[tokio::test]
    async fn updatedb_kt_customize_db() {
        let _serial = SERIAL.lock().await;
        let Some(mut ctx) = db_ctx().await else {
            eprintln!("KARAT_TEST_SITES is not set, skipped");
            return;
        };
        cleanup(&mut ctx).await;
        let fieldtypes: Vec<&str> = karat_db::schema::type_map::TYPE_MAP
            .iter()
            .map(|(ft, _)| *ft)
            .collect();
        ctx.db.start_recording();
        insert_all_fieldtypes(&mut ctx, &fieldtypes).await;
        let res = updatedb(&mut ctx, DT).await;
        let events = ctx.db.stop_recording();
        // A rollback after updatedb does not undo the Custom Field that sql_ddl already committed.
        ctx.db.rollback_and_chain().await.unwrap();
        let types = column_types(&mut ctx).await;
        let cf_count = karat_db::sql(
            &mut ctx.db,
            "select count(*) as n from `tabCustom Field` where dt = ? and fieldname like ?",
            &[Value::from(DT), Value::from(format!("{PREFIX}%"))],
        )
        .await
        .unwrap();

        ctx.db.start_recording();
        let again = updatedb(&mut ctx, DT).await;
        let again_events = ctx.db.stop_recording();

        insert_custom_field(
            &mut ctx,
            300,
            &[
                ("fieldname", Value::from(format!("{PREFIX}intu").as_str())),
                ("label", Value::from("Intu")),
                ("fieldtype", Value::from("Int")),
                ("unique", Value::Int(1)),
            ],
        )
        .await;
        let orphan = updatedb(&mut ctx, DT).await;
        ctx.db.rollback_and_chain().await.unwrap();
        let orphan_rows = karat_db::sql(
            &mut ctx.db,
            "select name from `tabCustom Field` where name = ?",
            &[Value::from(format!("{DT}-{PREFIX}intu"))],
        )
        .await
        .unwrap();
        let single = updatedb(&mut ctx, "KT Single").await;
        let missing = updatedb(&mut ctx, "KT Tidak Ada S12").await;
        cleanup(&mut ctx).await;

        res.unwrap();
        let alter_sql = alters(&events);
        assert_eq!(alter_sql.len(), 3, "{alter_sql:#?}");
        assert!(alter_sql[0].starts_with(&format!("ALTER TABLE `tab{DT}` ADD COLUMN `{PREFIX}currency` decimal(21,2) NOT NULL DEFAULT 0.0")), "{}", alter_sql[0]);
        assert_eq!(
            alter_sql[1],
            format!(
                "ALTER TABLE `tab{DT}` ADD UNIQUE INDEX IF NOT EXISTS `{PREFIX}data` (`{PREFIX}data`)"
            )
        );
        assert_eq!(
            alter_sql[2],
            format!("ALTER TABLE `tab{DT}` ADD INDEX `{PREFIX}select_index`(`{PREFIX}select`)")
        );
        // Every ALTER is preceded by Commit and then Begin; updatedb ends with Commit.
        for (i, e) in events.iter().enumerate() {
            if matches!(e, TxEvent::Statement { sql, .. } if sql.starts_with("ALTER")) {
                assert_eq!(events[i - 1], TxEvent::Begin, "{i}");
                assert_eq!(events[i - 2], TxEvent::Commit, "{i}");
            }
        }
        assert_eq!(events.last(), Some(&TxEvent::Commit));
        assert_eq!(
            karat_core::meta::value_cint(cf_count[0].get("n")),
            i64::try_from(fieldtypes.len()).unwrap() + 1
        );
        let get = |name: &str| {
            types
                .iter()
                .find(|t| t.0 == format!("{PREFIX}{name}"))
                .cloned()
                .unwrap_or_else(|| panic!("column {name} does not exist: {types:#?}"))
        };
        assert_eq!(get("link").1, "uuid");
        assert_eq!(get("int").1, "bigint(20)");
        assert_eq!(get("long_int").1, "bigint(20)");
        assert_eq!(get("currency").1, "decimal(21,2)");
        assert_eq!(
            get("check"),
            (
                format!("{PREFIX}check"),
                "tinyint(4)".into(),
                Some("1".into()),
                "NO".into(),
                String::new()
            )
        );
        assert_eq!(get("data").4, "UNI");
        assert_eq!(get("select").4, "MUL");
        assert_eq!(get("json").1, "longtext");
        assert_eq!(get("datetime").1, "datetime(6)");
        assert_eq!(types.len(), fieldtypes.len(), "Section Break has no column");

        again.unwrap();
        assert!(
            alters(&again_events).is_empty(),
            "the second updatedb runs no DDL: {:#?}",
            alters(&again_events)
        );

        let e = orphan.unwrap_err();
        assert_eq!(e.exc, ExcType::ValidationError);
        assert_eq!(
            e.message,
            format!(
                "{PREFIX}intu field cannot be set as unique in tab{DT}, as there are non-unique existing values"
            )
        );
        assert_eq!(
            orphan_rows.len(),
            1,
            "the orphan Custom Field stays committed"
        );
        single.unwrap();
        let e = missing.unwrap_err();
        assert_eq!(e.exc, ExcType::Exception);
        assert_eq!(e.message, "Wrong doctype KT Tidak Ada S12 in updatedb");
    }

    /// `trim_table`: an orphan column (Custom Field deleted, column stays) shows up in `dry_run`, then is dropped with
    /// one `ALTER TABLE ... DROP`; no such table -> `TableMissingError` (`ProgrammingError`).
    #[tokio::test]
    async fn trim_table_orphan_columns_db() {
        let _serial = SERIAL.lock().await;
        let Some(mut ctx) = db_ctx().await else {
            eprintln!("KARAT_TEST_SITES is not set, skipped");
            return;
        };
        cleanup(&mut ctx).await;
        let before = trim_table(&mut ctx, DT, true).await.unwrap();
        let col = format!("{PREFIX}yatim");
        karat_db::execute(
            &mut ctx.db,
            &format!(
                "ALTER TABLE `tab{DT}` ADD COLUMN `{col}` varchar(140), ADD COLUMN `_{col}` text"
            ),
            &[],
        )
        .await
        .unwrap();
        ctx.db.commit_and_chain().await.unwrap();
        let epoch_dry = ctx.site.epochs.current(CacheKind::Meta);
        let dry = trim_table(&mut ctx, DT, true).await.unwrap();
        let epoch_before = ctx.site.epochs.current(CacheKind::Meta);
        ctx.db.start_recording();
        let dropped = trim_table(&mut ctx, DT, false).await.unwrap();
        let events = ctx.db.stop_recording();
        let epoch_after = ctx.site.epochs.current(CacheKind::Meta);
        ctx.db.commit_and_chain().await.unwrap();
        let after = table_columns(&mut ctx, DT).await.unwrap();
        let missing = trim_table(&mut ctx, "KT Tidak Ada S12", true).await;
        karat_db::execute(
            &mut ctx.db,
            &format!("ALTER TABLE `tab{DT}` DROP COLUMN `_{col}`"),
            &[],
        )
        .await
        .unwrap();
        cleanup(&mut ctx).await;

        assert!(before.is_empty(), "{before:?}");
        // G2B-3: dry_run does not announce; a drop announces the schema change (Meta epoch up + bus message).
        assert_eq!(epoch_dry, epoch_before, "dry_run makes no announcement");
        assert!(
            epoch_after > epoch_before,
            "trim_table did not announce the schema change"
        );
        assert_eq!(dry, std::slice::from_ref(&col));
        assert_eq!(dropped, std::slice::from_ref(&col));
        assert_eq!(
            alters(&events),
            [format!("ALTER TABLE `tab{DT}` DROP `{col}`")]
        );
        assert!(!after.contains(&col));
        assert!(
            after.contains(&format!("_{col}")),
            "a column that starts with _ is not dropped"
        );
        let e = missing.unwrap_err();
        assert_eq!(e.exc, ExcType::ProgrammingError);
        assert_eq!(e.message, "('DocType', 'KT Tidak Ada S12')");
    }

    /// G2B-3 (review G2): an `updatedb` that fails after its first DDL is committed (ADD COLUMN succeeds, ADD INDEX
    /// `<fieldname of 60 characters>_index` fails with 1059) still announces the schema change to other processes (Meta
    /// epoch up), and the `alter()` error is passed on as it is. Before the fix the announcement was only on the
    /// success path.
    #[tokio::test]
    async fn partly_failed_updatedb_still_announces_db() {
        let _serial = SERIAL.lock().await;
        let Some(mut ctx) = db_ctx().await else {
            eprintln!("KARAT_TEST_SITES is not set, skipped");
            return;
        };
        cleanup(&mut ctx).await;
        let fieldname = format!("{PREFIX}{}", "p".repeat(60 - PREFIX.len()));
        assert_eq!(fieldname.len(), 60);
        insert_custom_field(
            &mut ctx,
            400,
            &[
                ("fieldname", Value::from(fieldname.as_str())),
                ("label", Value::from("Panjang")),
                ("fieldtype", Value::from("Data")),
                ("search_index", Value::Int(1)),
            ],
        )
        .await;
        let epoch_before = ctx.site.epochs.current(CacheKind::Meta);
        ctx.db.start_recording();
        let res = updatedb(&mut ctx, DT).await;
        let events = ctx.db.stop_recording();
        let epoch_after = ctx.site.epochs.current(CacheKind::Meta);
        ctx.db.rollback_and_chain().await.unwrap();
        let cols = table_columns(&mut ctx, DT).await.unwrap();
        cleanup(&mut ctx).await;

        let e = res.unwrap_err();
        assert!(e.message.contains("1059"), "{e:?}");
        assert_eq!(
            alters(&events),
            [
                format!("ALTER TABLE `tab{DT}` ADD COLUMN `{fieldname}` varchar(140)"),
                format!("ALTER TABLE `tab{DT}` ADD INDEX `{fieldname}_index`(`{fieldname}`)"),
            ]
        );
        assert!(cols.contains(&fieldname), "ADD COLUMN is committed");
        assert!(
            epoch_after > epoch_before,
            "a partly failed updatedb did not announce the schema change"
        );
    }
}
