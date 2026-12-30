//! `frappe/deferred_insert.py`: records that are inserted later (Route History, Access Log, Error Log, etc.).
//!
//! - `deferred_insert(doctype, records)`: `json.dumps(records)` (or the string as it is) goes through `RPUSH` to
//!   Karat's Redis list `<db_name>|insert_queue_for_<doctype>` without a length limit, as upstream; the request itself
//!   does not write to the DB. Redis unreachable: `insert_record` per element of `records` (M5 S20, before that D-4
//!   S-MISC-04).
//! - Scheduler job `frappe.deferred_insert.save_to_db` (cron every 15 minutes, `hooks.py:scheduler_events`; M5 S20):
//!   for each `insert_queue_for_*` key, `LPOP` until empty or more than 10,000 records, `insert_record` per record, a
//!   commit every 100 records; deadlock/timeout: rollback, the records that are not committed yet go back to the front
//!   of the queue (`LPUSH`), the error is passed on (the executor retries the job, `execute_job`). Records for a
//!   DocType whose insert is not ported yet (D-4) go back too, with a warning, then the next key is processed (K-M6-45
//!   d).
//!
//! The `insert_queue_for_*` keys are among upstream's `persistent_cache_keys` (not deleted by `clear_cache()`), but
//! they are deleted by the `*{doctype}*` pattern of `clear_doctype_cache`, as upstream. The writer of the Error Log
//! queue (`Document.deferred_insert`, `karat_doc::error_log::deferred_insert`) uses the same keys, and the same job
//! moves them to the DB; the two port different upstream functions, so they are not merged.

use karat_core::cache::{CacheError, SiteCache};
use karat_core::json::py_json_dumps;
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, Site};
use karat_http::registry::{JobSpec, Registry};
use serde_json::{Map, Value as Json};
use std::sync::{Arc, OnceLock};

/// `queue_prefix` upstream.
pub const QUEUE_PREFIX: &str = "insert_queue_for_";

/// Dotted path of the `save_to_db` job.
pub const SAVE_TO_DB: &str = "frappe.deferred_insert.save_to_db";

/// Limit of records per key per job (`record_count <= 10000`).
const MAX_RECORDS_PER_KEY: u64 = 10_000;

/// Raw `redis_cache` Redis commands that `SiteCache` does not have (`LPOP` for `save_to_db`, `SISMEMBER` for the boot's
/// `has_app_update_notifications`). Installed by the composition (`karat_cli::registry`, an implementation on top of
/// the Redis client of `karat-jobs`), because `karat-desk` does not depend on `karat-jobs` outside tests.
pub trait RawCache: Send + Sync + 'static {
    /// `frappe.cache.lpop(key)`.
    fn lpop<'a>(
        &'a self,
        site: &'a Site,
        key: &'a str,
    ) -> BoxFuture<'a, FrappeResult<Option<String>>>;
    /// `frappe.cache.sismember(key, member)`.
    fn sismember<'a>(
        &'a self,
        site: &'a Site,
        key: &'a str,
        member: &'a str,
    ) -> BoxFuture<'a, FrappeResult<bool>>;
}

static RAW_CACHE: OnceLock<Arc<dyn RawCache>> = OnceLock::new();

/// Install the process's [`RawCache`] (once; later calls are ignored).
pub fn install_raw_cache(ops: Arc<dyn RawCache>) {
    let _ = RAW_CACHE.set(ops);
}

fn raw_cache() -> Option<&'static Arc<dyn RawCache>> {
    RAW_CACHE.get()
}

/// `frappe.cache.lpop(key)` through [`RawCache`]; an error without the bridge (incomplete composition).
async fn lpop(site: &Site, key: &str) -> FrappeResult<Option<String>> {
    match raw_cache() {
        Some(ops) => ops.lpop(site, key).await,
        None => Err(FrappeError::internal(
            "deferred_insert.save_to_db: RawCache is not installed (karat_cli::registry composition)",
        )),
    }
}

/// `frappe.cache.sismember(key, member)` through [`RawCache`]. Without the bridge (tests of this crate without the
/// composition): a missing key = `False` like `SISMEMBER`; an existing key cannot be checked: an error.
pub async fn sismember(site: &Site, key: &str, member: &str) -> FrappeResult<bool> {
    if let Some(ops) = raw_cache() {
        return ops.sismember(site, key, member).await;
    }
    if !site.cache.exists(key).await.map_err(FrappeError::from)? {
        return Ok(false);
    }
    Err(FrappeError::internal(format!(
        "sismember {key}: RawCache is not installed (karat_cli::registry composition)"
    )))
}

/// List key (without the DB prefix) for `doctype`.
pub fn queue_key(doctype: &str) -> String {
    format!("{QUEUE_PREFIX}{doctype}")
}

/// Result of [`push`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pushed {
    /// Went into the Redis queue.
    Queued,
    /// Redis unreachable (`redis.exceptions.ConnectionError`): the caller falls back to `insert_record` per element.
    Unreachable,
}

/// `deferred_insert(doctype, records)`: list/dict -> `json.dumps(records)` (default separators `", "`/`": "`,
/// `ensure_ascii`), a string as it is; then `frappe.cache.rpush(f"{queue_prefix}{doctype}", _records)`.
///
/// Unreachable Redis: `for record in records: insert_record(record, doctype)`. A string is iterated per character and a
/// dict per key (both fail in `record.update` and are only logged), list elements that are dicts are inserted into the
/// DB. Other Redis errors are passed on (500).
pub async fn deferred_insert(ctx: &mut Ctx, doctype: &str, records: &Json) -> FrappeResult<()> {
    match push(&ctx.site.cache, doctype, records)
        .await
        .map_err(FrappeError::from)?
    {
        Pushed::Queued => Ok(()),
        Pushed::Unreachable => {
            for mut record in iter_records(records)? {
                insert_record(ctx, &mut record, doctype).await?;
            }
            Ok(())
        }
    }
}

/// The part of `deferred_insert` on top of the site cache: `RPUSH` of the text.
pub async fn push(cache: &SiteCache, doctype: &str, records: &Json) -> Result<Pushed, CacheError> {
    let text = match records {
        Json::String(s) => s.clone(),
        // `json.dumps` for list/dict; other types do not occur through Karat's callers (always a list or a string).
        other => py_json_dumps(other),
    };
    match cache.rpush_raw(&queue_key(doctype), &text).await {
        Ok(_) => Ok(Pushed::Queued),
        Err(CacheError::Connection(e)) => {
            tracing::warn!(doctype, error = %e, "Karat Redis is unreachable during deferred_insert");
            Ok(Pushed::Unreachable)
        }
        Err(e) => Err(e),
    }
}

/// Python's `for record in records`: a list per element, a dict per key, a string per character; other types
/// `TypeError` ("'int' object is not iterable").
fn iter_records(records: &Json) -> FrappeResult<Vec<Json>> {
    match records {
        Json::Array(items) => Ok(items.clone()),
        Json::Object(m) => Ok(m.keys().map(|k| Json::from(k.clone())).collect()),
        Json::String(s) => Ok(s.chars().map(|c| Json::from(c.to_string())).collect()),
        other => Err(FrappeError::new(
            ExcType::TypeError,
            format!("'{}' object is not iterable", py_type_name(other)),
        )),
    }
}

/// Python type name of a `json.loads` value.
fn py_type_name(v: &Json) -> &'static str {
    match v {
        Json::Null => "NoneType",
        Json::Bool(_) => "bool",
        Json::Number(n) if n.is_f64() => "float",
        Json::Number(_) => "int",
        Json::String(_) => "str",
        Json::Array(_) => "list",
        Json::Object(_) => "dict",
    }
}

/// `QueryDeadlockError`/`QueryTimeoutError` (passed on by `insert_record` and `save_to_db`).
fn is_deadlock_or_timeout(e: &FrappeError) -> bool {
    matches!(
        e.exc,
        ExcType::QueryDeadlockError | ExcType::QueryTimeoutError
    )
}

/// `frappe.get_doc(record)` + `doc.flags.keep_user_and_timestamp = True` + `doc.insert()` (permissions are checked as
/// upstream; the job runs as Administrator).
async fn insert_doc(ctx: &mut Ctx, record: Map<String, Json>) -> FrappeResult<()> {
    let mut st = karat_doc::DocState::from_dict(ctx, record).await?;
    st.from_client = false;
    st.flags.keep_user_and_timestamp = true;
    karat_doc::lifecycle::insert(ctx, &mut st).await
}

/// `insert_record(record, doctype)`: `record.update({"doctype": doctype})` (the dict is changed in place, and keeps the
/// change if it goes back to the queue), insert; `true` if stored. Deadlock/timeout is passed on; other errors are
/// logged `frappe.logger().error("Error while inserting deferred {doctype} record: {e}")`, then `false`.
pub async fn insert_record(ctx: &mut Ctx, record: &mut Json, doctype: &str) -> FrappeResult<bool> {
    match insert_ported(ctx, record, doctype).await {
        Err(e) if e.exc == ExcType::NotImplementedError => {
            log_insert_error(doctype, &e.message);
            Ok(false)
        }
        result => result,
    }
}

/// [`insert_record`] that also passes on D-4.
async fn insert_ported(ctx: &mut Ctx, record: &mut Json, doctype: &str) -> FrappeResult<bool> {
    let Json::Object(m) = record else {
        let name = py_type_name(record);
        log_insert_error(
            doctype,
            &format!("'{name}' object has no attribute 'update'"),
        );
        return Ok(false);
    };
    m.insert("doctype".into(), Json::from(doctype));
    match insert_doc(ctx, m.clone()).await {
        Ok(()) => Ok(true),
        Err(e) if is_deadlock_or_timeout(&e) || e.exc == ExcType::NotImplementedError => Err(e),
        Err(e) => {
            log_insert_error(doctype, &e.message);
            Ok(false)
        }
    }
}

fn log_insert_error(doctype: &str, error: &str) {
    tracing::error!("Error while inserting deferred {doctype} record: {error}");
}

/// Put records that were already taken back at the front of the queue.
async fn put_back(site: &Site, queue_key: &str, records: Vec<Json>) -> FrappeResult<()> {
    site.cache
        .lpush_raw(queue_key, &py_json_dumps(&Json::Array(records)))
        .await
        .map_err(FrappeError::from)?;
    Ok(())
}

/// `get_key_name(key)`: `cstr(key).split("|")[1]`.
fn get_key_name(key: &str) -> Option<&str> {
    key.split('|').nth(1)
}

/// `get_doctype_name(key)`: `cstr(key).split(queue_prefix)[1]`.
fn get_doctype_name(key: &str) -> Option<&str> {
    key.split(QUEUE_PREFIX).nth(1)
}

/// `frappe.db.commit()` in the middle of a job (after-commit items that are ready run too).
async fn commit(ctx: &mut Ctx) -> FrappeResult<()> {
    ctx.db.commit_and_chain().await?;
    ctx.flush_after_commit().await;
    Ok(())
}

/// `save_to_db()` (see the module docs).
pub async fn save_to_db(ctx: &mut Ctx) -> FrappeResult<()> {
    let keys = ctx
        .site
        .cache
        .get_keys(QUEUE_PREFIX)
        .await
        .map_err(FrappeError::from)?;
    'keys: for key in keys {
        let (Some(queue_key), Some(doctype)) = (get_key_name(&key), get_doctype_name(&key)) else {
            return Err(FrappeError::new(
                ExcType::IndexError,
                "list index out of range",
            ));
        };
        let (queue_key, doctype) = (queue_key.to_owned(), doctype.to_owned());
        // The rollback below may only drop records of this key, which go back to their queue.
        commit(ctx).await?;
        let mut record_count: u64 = 0;
        let mut uncommitted: Vec<Json> = Vec::new();
        while record_count <= MAX_RECORDS_PER_KEY
            && ctx
                .site
                .cache
                .llen(&queue_key)
                .await
                .map_err(FrappeError::from)?
                > 0
        {
            let Some(raw) = lpop(&ctx.site, &queue_key).await? else {
                // `None.decode(...)`: another process emptied the queue between llen and lpop.
                return Err(FrappeError::new(
                    ExcType::AttributeError,
                    "'NoneType' object has no attribute 'decode'",
                ));
            };
            let parsed: Json = serde_json::from_str(&raw)
                .map_err(|e| FrappeError::new(ExcType::JSONDecodeError, e.to_string()))?;
            let mut records = match parsed {
                Json::Object(m) => vec![Json::Object(m)],
                other => iter_records(&other)?,
            };
            for index in 0..records.len() {
                record_count += 1;
                match insert_ported(ctx, &mut records[index], &doctype).await {
                    Ok(true) => uncommitted.push(records[index].clone()),
                    Ok(false) => {}
                    Err(e) => {
                        ctx.db.rollback_and_chain().await?;
                        let mut retry = std::mem::take(&mut uncommitted);
                        retry.extend(records[index..].iter().cloned());
                        put_back(&ctx.site, &queue_key, retry).await?;
                        if e.exc != ExcType::NotImplementedError {
                            return Err(e);
                        }
                        tracing::warn!(
                            doctype,
                            error = %e.message,
                            "deferred_insert record left in the queue: insert of this DocType is not ported yet"
                        );
                        continue 'keys;
                    }
                }
                if record_count.is_multiple_of(100) {
                    commit(ctx).await?;
                    uncommitted.clear();
                }
            }
        }
    }
    Ok(())
}

fn save_to_db_job<'a>(
    ctx: &'a mut Ctx,
    _kwargs: Map<String, Json>,
) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
    Box::pin(async move {
        save_to_db(ctx).await?;
        Ok(None)
    })
}

/// Register the job `frappe.deferred_insert.save_to_db`.
pub fn register(reg: &mut Registry) {
    reg.job(JobSpec::new(SAVE_TO_DB, save_to_db_job));
}

/// Content of the queue `insert_queue_for_<doctype>` (in `rpush` order), for tests.
pub async fn queued(cache: &SiteCache, doctype: &str) -> Result<Vec<String>, CacheError> {
    cache.lrange_raw(&queue_key(doctype), 0, -1).await
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use karat_core::cache::MemoryBackend;
    use serde_json::json;
    use std::sync::Arc;

    #[tokio::test]
    async fn rpush_json_dumps_text_without_limit() {
        let backend = Arc::new(MemoryBackend::default());
        let cache = SiteCache::new(backend.clone(), "karat_t");
        let records = json!([{"user": "Administrator", "route": "List/KT Simple/List", "creation": "2026-12-07 16:06:01", "x": "é"}]);
        assert_eq!(
            push(&cache, "Route History", &records).await.unwrap(),
            Pushed::Queued
        );
        assert_eq!(
            push(&cache, "Route History", &json!("[]")).await.unwrap(),
            Pushed::Queued
        );
        for _ in 0..10_005 {
            push(&cache, "Error Log", &json!("{}")).await.unwrap();
        }
        assert_eq!(
            queued(&cache, "Route History").await.unwrap(),
            vec![
                r#"[{"user": "Administrator", "route": "List/KT Simple/List", "creation": "2026-12-07 16:06:01", "x": "\u00e9"}]"#,
                "[]"
            ]
        );
        assert_eq!(cache.llen(&queue_key("Error Log")).await.unwrap(), 10_005);
        assert_eq!(
            backend.all_keys(),
            vec![
                "karat_t|insert_queue_for_Error Log",
                "karat_t|insert_queue_for_Route History"
            ]
        );
    }

    #[tokio::test]
    async fn dead_redis_falls_back_to_insert_record() {
        let backend = Arc::new(MemoryBackend::default());
        backend.set_unreachable(true);
        let cache = SiteCache::new(backend, "karat_t");
        assert_eq!(
            push(&cache, "Route History", &json!([{}])).await.unwrap(),
            Pushed::Unreachable
        );
    }

    #[test]
    fn records_iteration_like_python() {
        assert_eq!(
            iter_records(&json!([{"a": 1}, "b"])).unwrap(),
            vec![json!({"a": 1}), json!("b")]
        );
        assert_eq!(
            iter_records(&json!({"route": "x", "user": "y"})).unwrap(),
            vec![json!("route"), json!("user")]
        );
        assert_eq!(
            iter_records(&json!("ab")).unwrap(),
            vec![json!("a"), json!("b")]
        );
        let e = iter_records(&json!(5)).unwrap_err();
        assert_eq!(e.exc, ExcType::TypeError);
        assert_eq!(e.message, "'int' object is not iterable");
    }

    #[test]
    fn key_name_and_doctype() {
        let key = "karat_t|insert_queue_for_Route History";
        assert_eq!(get_key_name(key), Some("insert_queue_for_Route History"));
        assert_eq!(get_doctype_name(key), Some("Route History"));
        assert_eq!(get_key_name("tanpa_pipa"), None);
    }

    /// The three DocTypes of the `deferred_insert` queue in Karat (Route History, Access Log, API Request Log) have
    /// classes without hooks/init in the core controller manifest (only a static `clear_old_logs`), so the S20
    /// promotion to `Plain` is valid (M5-D17).
    #[test]
    fn plain_queue_doctypes_without_manifest_hooks() {
        let m = karat_doc::controller::core_manifest().unwrap();
        for dt in ["Route History", "Access Log", "API Request Log"] {
            let c = m.get(dt).unwrap();
            assert!(c.hooks.is_empty(), "{dt}: {:?}", c.hooks);
            assert!(c.init.is_empty(), "{dt}: {:?}", c.init);
            assert!(c.overrides.is_empty(), "{dt}: {:?}", c.overrides);
            assert_eq!(c.bases, vec!["Document"], "{dt}");
        }
    }

    /// `insert_record` (`deferred_insert.py:insert_record`): `keep_user_and_timestamp` keeps the `owner` and `creation`
    /// of the queue record; a DocType that is not ported yet is logged and gives `false`. The transaction is rolled
    /// back.
    ///
    /// ```text
    /// KARAT_TEST_SITES=$PWD/var/sites-<db> cargo test -p karat-desk --lib deferred_insert
    /// ```
    #[tokio::test]
    async fn insert_record_keeps_owner_and_creation_db() {
        let Ok(sites) = std::env::var("KARAT_TEST_SITES") else {
            eprintln!("KARAT_TEST_SITES is not set, skipped");
            return;
        };
        let sites = karat_db::Sites::new(std::path::PathBuf::from(sites));
        let site = sites.get("karat.localhost").await.unwrap();
        let ss = karat_db::singles::get_detached(&site, "System Settings")
            .await
            .unwrap();
        let mut ctx = Ctx::new(
            site,
            karat_core::RequestHead::none(),
            Arc::new(karat_core::SystemClock),
            ss,
        );
        ctx.set_user("Administrator", Some("System User".into()));
        let route = format!("app/s20-{}", std::process::id());
        let mut rec = json!({
            "route": route,
            "user": "user_limited@example.com",
            "owner": "user_limited@example.com",
            "creation": "2026-12-01 10:00:00.000001",
            "modified": "2026-12-01 10:00:00.000001",
        });
        assert!(
            insert_record(&mut ctx, &mut rec, "Route History")
                .await
                .unwrap()
        );
        assert_eq!(rec["doctype"], json!("Route History"));
        let rows = karat_db::sql(
            &mut ctx.db,
            "select `owner`, cast(`creation` as char) as `c` from `tabRoute History` where `route` = ?",
            &[karat_core::Value::Str(route.clone())],
        )
        .await
        .unwrap();
        let row = rows.first().unwrap();
        assert_eq!(
            row["owner"],
            karat_core::Value::Str("user_limited@example.com".into())
        );
        let karat_core::Value::Str(c) = &row["c"] else {
            panic!("{row:?}");
        };
        assert!(c.starts_with("2026-12-01 10:00:00"), "{c}");
        // A DocType without a Karat controller (D-4) is logged and skipped, like upstream's `except Exception`.
        let mut bad = json!({"subject": "s20"});
        assert!(!insert_record(&mut ctx, &mut bad, "Address").await.unwrap());
        ctx.db.rollback_and_chain().await.unwrap();
    }
}
