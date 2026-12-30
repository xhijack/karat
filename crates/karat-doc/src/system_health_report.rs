//! System Health Report (`desk/doctype/system_health_report/system_health_report.py`), a virtual Single DocType that
//! is computed every time it is loaded (K-M6-128).
//!
//! [`load_from_db`] = `SystemHealthReport.load_from_db`: `frappe.only_for("System Manager")`, then the eight
//! `@health_check` steps. A failing step does not fail the document: fields already filled stay, the rest is empty, and
//! the message "System Health check step ... failed" is sent as a red alert. The Socket.IO check is done by the client
//! (`system_health_report.js`).
//!
//! Difference from upstream (DEV-119): workers, queues, and the scheduler are read from Karat's queue, not RQ.

use crate::file::store::{SiteFiles, io_error, pathlib_str};
use crate::pyval::cstr;
use crate::rq_job::job_queue;
use karat_core::jobs::{EnqueueRequest, JobId, QueueName};
use karat_core::{BoxFuture, Ctx, Document, ExcType, FrappeError, FrappeResult, MsgPrint, Value};
use std::path::Path;
use std::time::Duration as StdDuration;
use time::{Duration, PrimitiveDateTime};

/// DocType name.
pub const DOCTYPE: &str = "System Health Report";
/// The job that proves that the queue and the workers are running (`fetch_background_jobs`).
const PING: &str = "frappe.ping";
/// `@redis_cache(ttl=5 * 60)` `get_directory_size`.
const DIR_SIZE_TTL: StdDuration = StdDuration::from_secs(300);
const MB: f64 = 1024.0 * 1024.0;

/// `SystemHealthReport.load_from_db`.
pub fn load_from_db<'a>(
    ctx: &'a mut Ctx,
    name: &'a Value,
) -> BoxFuture<'a, FrappeResult<Option<Document>>> {
    Box::pin(async move {
        karat_perm::roles::only_for(ctx, &["System Manager"], false).await?;
        let mut doc = Document::new(DOCTYPE);
        doc.set("name", name.clone());
        let r = background_jobs(ctx, &mut doc).await;
        health_check(ctx, "Background Jobs", r)?;
        let r = scheduler(ctx, &mut doc).await;
        health_check(ctx, "Scheduler", r)?;
        let r = email_stats(ctx, &mut doc).await;
        health_check(ctx, "Emails", r)?;
        let r = errors(ctx, &mut doc).await;
        health_check(ctx, "Errors", r)?;
        let r = database(ctx, &mut doc).await;
        health_check(ctx, "Database", r)?;
        let r = cache(ctx, &mut doc).await;
        health_check(ctx, "Cache", r)?;
        let r = storage(ctx, &mut doc).await;
        health_check(ctx, "Storage", r)?;
        let r = users(ctx, &mut doc).await;
        health_check(ctx, "Users", r)?;
        Ok(Some(doc))
    })
}

/// `@health_check(step)`: an error of the step becomes a red alert.
fn health_check(ctx: &mut Ctx, step: &str, result: FrappeResult<()>) -> FrappeResult<()> {
    let Err(e) = result else {
        return Ok(());
    };
    tracing::warn!(step, error = %e, "System Health Report step failed");
    ctx.msgprint(
        MsgPrint::new(format!(
            "System Health check step <strong>{step}</strong> failed: {}",
            e.message
        ))
        .alert()
        .indicator("red"),
    )
}

/// `self.append(parentfield, {...})`.
fn append(
    doc: &mut Document,
    parentfield: &str,
    child_doctype: &str,
    values: &[(&str, Value)],
) -> FrappeResult<()> {
    let mut row = Document::new(child_doctype);
    for (k, v) in values {
        row.set(*k, v.clone());
    }
    let parent = doc.get("name").cloned().unwrap_or(Value::Null);
    crate::child::adopt(&mut row, parent, DOCTYPE, parentfield)?;
    crate::child::push_row(doc.children.entry(parentfield.to_owned()).or_default(), row);
    Ok(())
}

fn int(n: usize) -> Value {
    Value::Int(i64::try_from(n).unwrap_or(i64::MAX))
}

fn uint(n: u64) -> Value {
    Value::Int(i64::try_from(n).unwrap_or(i64::MAX))
}

/// `add_to_date(None, ..., as_datetime=True)`: `now_datetime()` minus `by`.
fn ago(ctx: &Ctx, by: Duration) -> FrappeResult<PrimitiveDateTime> {
    ctx.now()?
        .checked_sub(by)
        .ok_or_else(|| FrappeError::new(ExcType::OverflowError, "date value out of range"))
}

/// First column of the first row.
async fn scalar(ctx: &mut Ctx, sql: &str, args: &[Value]) -> FrappeResult<Value> {
    let rows = karat_db::sql(&mut ctx.db, sql, args).await?;
    Ok(rows
        .into_iter()
        .next()
        .and_then(|r| r.into_iter().next())
        .map_or(Value::Null, |(_, v)| v))
}

/// `fetch_background_jobs`: one test job at the front of the queue, the workers per queue group, and the queue lengths.
async fn background_jobs(ctx: &mut Ctx, doc: &mut Document) -> FrappeResult<()> {
    doc.set("background_jobs_check", Value::from("failed"));
    let queue = job_queue(ctx)?;
    let mut req = EnqueueRequest::new(PING);
    req.at_front = true;
    if let Some(JobId(id)) = queue.enqueue(ctx, req).await? {
        doc.set("test_job_id", Value::from(id));
    }
    doc.set("background_jobs_check", Value::from("queued"));

    let workers = queue.workers(ctx).await?;
    doc.set("total_background_workers", int(workers.len()));
    let mut kinds: Vec<&str> = Vec::new();
    for w in &workers {
        if !kinds.contains(&w.queues.as_str()) {
            kinds.push(&w.queues);
        }
    }
    for kind in kinds {
        let group: Vec<_> = workers.iter().filter(|w| w.queues == kind).collect();
        let utilization = crate::num::sum(group.iter().map(|w| w.utilization)) / group.len() as f64;
        append(
            doc,
            "background_workers",
            "System Health Report Workers",
            &[
                ("count", int(group.len())),
                ("queues", Value::from(kind)),
                (
                    "failed_jobs",
                    uint(group.iter().map(|w| w.failed_jobs).sum()),
                ),
                ("utilization", Value::Float(utilization)),
            ],
        )?;
    }
    for name in QueueName::ALL {
        let pending = queue.queue_len(ctx, name).await?;
        append(
            doc,
            "queue_status",
            "System Health Report Queue",
            &[
                ("queue", Value::from(name.as_str())),
                ("pending_jobs", uint(pending)),
            ],
        )?;
    }
    Ok(())
}

/// `fetch_scheduler`. `is_dormant()` only applies on Frappe Cloud, so it is always false here.
async fn scheduler(ctx: &mut Ctx, doc: &mut Document) -> FrappeResult<()> {
    let enabled = !crate::workflow::apply::is_scheduler_inactive(ctx)
        && karat_http::gate_state(ctx).await? == karat_http::GateState::Open;
    let running = job_queue(ctx)?.scheduler_running(ctx).await?;
    let status = match (running, enabled) {
        (false, _) => "Process Not Found",
        (true, true) => "Active",
        (true, false) => "Inactive",
    };
    doc.set("scheduler_status", Value::from(status));

    let lower = ago(ctx, Duration::days(7))?;
    // "Exclude 'maybe' currently executing job".
    let upper = ago(ctx, Duration::minutes(30))?;
    let failing = karat_db::sql(
        &mut ctx.db,
        "SELECT scheduled_job_type, \
         CAST(AVG(CASE WHEN status != 'Complete' THEN 1 ELSE 0 END) * 100 AS DOUBLE) AS failure_rate \
         FROM `tabScheduled Job Log` \
         WHERE creation > ? AND modified > ? AND creation < ? \
         GROUP BY scheduled_job_type HAVING failure_rate > 0 ORDER BY failure_rate DESC LIMIT 5",
        &[
            Value::Datetime(lower),
            Value::Datetime(lower),
            Value::Datetime(upper),
        ],
    )
    .await?;
    for row in failing {
        let get = |k: &str| row.get(k).cloned().unwrap_or(Value::Null);
        append(
            doc,
            "failing_scheduled_jobs",
            "System Health Report Failing Jobs",
            &[
                ("scheduled_job_type", get("scheduled_job_type")),
                ("failure_rate", get("failure_rate")),
            ],
        )?;
    }

    let tick = karat_jobs::scheduler::get_scheduler_tick(&ctx.site.config)
        .map_err(|e| FrappeError::new(ExcType::ValueError, e.to_string()))?;
    let tick = i64::try_from(tick).unwrap_or(i64::MAX);
    let threshold = ago(ctx, Duration::seconds(tick.saturating_mul(30)))?;
    // Jobs that have never run are selected too: `<` on a NULL column is wrapped in `IFNULL` (`_should_apply_ifnull`).
    let types = karat_db::sql(
        &mut ctx.db,
        "SELECT * FROM `tabScheduled Job Type` \
         WHERE `stopped` = 0 AND IFNULL(`last_execution`, '0001-01-01') < ? \
         ORDER BY `last_execution` ASC",
        &[Value::Datetime(threshold)],
    )
    .await?;
    for row in types {
        let mut job = Document::new(crate::scheduled_job_type::DOCTYPE);
        job.fields = row;
        if crate::scheduled_job_type::is_event_due(ctx, &job).await? {
            let name = job.get("name").cloned().unwrap_or(Value::Null);
            doc.set("oldest_unscheduled_job", name);
            break;
        }
    }
    Ok(())
}

/// `frappe.db.count(doctype, {**filters, "creation": (">", t), "modified": (">", t)})`.
async fn count_since(
    ctx: &mut Ctx,
    doctype: &str,
    filters: &[(&str, &str)],
    since: PrimitiveDateTime,
) -> FrappeResult<Value> {
    let mut sql = format!(
        "SELECT COUNT(*) FROM {} WHERE `creation` > ? AND `modified` > ?",
        karat_db::quote_ident(&karat_db::table_name(doctype))
    );
    let mut args = vec![Value::Datetime(since), Value::Datetime(since)];
    for (field, value) in filters {
        sql += &format!(" AND {} = ?", karat_db::quote_ident(field));
        args.push(Value::from(*value));
    }
    scalar(ctx, &sql, &args).await
}

/// `fetch_email_stats`.
async fn email_stats(ctx: &mut Ctx, doc: &mut Document) -> FrappeResult<()> {
    let since = ago(ctx, Duration::days(7))?;
    for (field, doctype, filters) in [
        ("total_outgoing_emails", "Email Queue", &[][..]),
        ("pending_emails", "Email Queue", &[("status", "Not Sent")]),
        ("failed_emails", "Email Queue", &[("status", "Error")]),
        ("unhandled_emails", "Unhandled Email", &[]),
        (
            "handled_emails",
            "Communication",
            &[
                ("sent_or_received", "Received"),
                ("communication_type", "Communication"),
            ],
        ),
    ] {
        let n = count_since(ctx, doctype, filters, since).await?;
        doc.set(field, n);
    }
    Ok(())
}

/// `fetch_errors`.
async fn errors(ctx: &mut Ctx, doc: &mut Document) -> FrappeResult<()> {
    let since = ago(ctx, Duration::days(1))?;
    let total = count_since(ctx, "Error Log", &[], since).await?;
    doc.set("total_errors", total);
    let top = karat_db::sql(
        &mut ctx.db,
        "SELECT method AS title, COUNT(*) AS occurrences FROM `tabError Log` \
         WHERE modified > ? AND creation > ? GROUP BY method ORDER BY occurrences DESC LIMIT 5",
        &[Value::Datetime(since), Value::Datetime(since)],
    )
    .await?;
    for row in top {
        let get = |k: &str| row.get(k).cloned().unwrap_or(Value::Null);
        append(
            doc,
            "top_errors",
            "System Health Report Errors",
            &[("title", get("title")), ("occurrences", get("occurrences"))],
        )?;
    }
    Ok(())
}

/// `fetch_database_details`; table sizes from `database_storage_usage_by_tables.py:execute`.
async fn database(ctx: &mut Ctx, doc: &mut Document) -> FrappeResult<()> {
    let tables = karat_db::sql(
        &mut ctx.db,
        "SELECT table_name AS `table`, \
         CAST(ROUND(((data_length + index_length) / 1024 / 1024), 2) AS DOUBLE) AS `size` \
         FROM information_schema.TABLES WHERE table_schema = DATABASE() \
         ORDER BY (data_length + index_length) DESC",
        &[],
    )
    .await?;
    doc.set("database", Value::from("mariadb"));
    let sizes = tables.iter().filter_map(|row| match row.get("size") {
        Some(Value::Float(size)) => Some(*size),
        _ => None,
    });
    doc.set("db_storage_usage", Value::Float(crate::num::sum(sizes)));
    for row in tables.into_iter().take(5) {
        let get = |k: &str| row.get(k).cloned().unwrap_or(Value::Null);
        append(
            doc,
            "top_db_tables",
            "System Health Report Tables",
            &[("table", get("table")), ("size", get("size"))],
        )?;
    }
    let version = scalar(ctx, "SELECT VERSION()", &[]).await?;
    doc.set("database_version", version);
    for (field, variable) in [
        ("bufferpool_size", "innodb_buffer_pool_size"),
        ("binary_logging", "log_bin"),
    ] {
        let rows = karat_db::sql(
            &mut ctx.db,
            &format!("SHOW VARIABLES LIKE '{variable}'"),
            &[],
        )
        .await?;
        let value = rows.first().and_then(|r| r.get("Value")).cloned();
        doc.set(field, value.unwrap_or(Value::Null));
    }
    Ok(())
}

/// `fetch_cache_details`.
async fn cache(ctx: &mut Ctx, doc: &mut Document) -> FrappeResult<()> {
    let keys = ctx.site.cache.get_keys("").await?;
    doc.set("cache_keys", int(keys.len()));
    if let Some(used) = ctx.site.cache.memory_used().await? {
        doc.set("cache_memory_usage", Value::from(used));
    }
    Ok(())
}

/// `fetch_storage_details`.
async fn storage(ctx: &mut Ctx, doc: &mut Document) -> FrappeResult<()> {
    for (field, parts) in [
        ("backups_size", ["private", "backups"]),
        ("private_files_size", ["private", "files"]),
        ("public_files_size", ["public", "files"]),
    ] {
        let bytes = directory_size(ctx, parts).await?;
        doc.set(field, Value::Float(bytes as f64 / MB));
    }
    let backups = onsite_backups(ctx).await?;
    doc.set("onsite_backups", int(backups));
    Ok(())
}

/// `get_directory_size(*path)`, cached for five minutes per site.
async fn directory_size(ctx: &Ctx, parts: [&str; 2]) -> FrappeResult<u64> {
    let key = format!("karat:directory_size:{}", parts.join("/"));
    if let Some(size) = ctx.site.cache.get::<u64>(&key).await? {
        return Ok(size);
    }
    let files = SiteFiles::of(ctx)?;
    let shown = files.site_path(&parts);
    let dir = files.real(&shown);
    let size = karat_http::tasks::blocking(move || tree_size(&dir))
        .await?
        .map_err(|e| io_error(&pathlib_str(&shown), &e))?;
    ctx.site.cache.set(&key, &size, Some(DIR_SIZE_TTL)).await?;
    Ok(size)
}

/// `_get_directory_size`: the size of a directory and its content, without following symlinks.
fn tree_size(dir: &Path) -> std::io::Result<u64> {
    let mut total = std::fs::metadata(dir)?.len();
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let meta = entry.metadata()?;
        if meta.is_file() {
            total += meta.len();
        } else if meta.is_dir() {
            total += tree_size(&entry.path())?;
        }
    }
    Ok(total)
}

/// `len(get_backup_files())` (`desk/page/backups/backups.py`): the `*sql.gz` files, cut with `[:backup_limit]`.
async fn onsite_backups(ctx: &Ctx) -> FrappeResult<usize> {
    let files = SiteFiles::of(ctx)?;
    let shown = files.site_path(&["private", "backups"]);
    let dir = files.real(&shown);
    let n = karat_http::tasks::blocking(move || count_backups(&dir))
        .await?
        .map_err(|e| io_error(&pathlib_str(&shown), &e))?;
    Ok(py_head_len(n, ctx.system_settings.get_int("backup_limit")))
}

fn count_backups(dir: &Path) -> std::io::Result<usize> {
    let mut n = 0;
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        let named = path.to_string_lossy().ends_with("sql.gz");
        if named && path.is_file() {
            n += 1;
        }
    }
    Ok(n)
}

/// `len(rows[:limit])` for `len` rows.
fn py_head_len(len: usize, limit: i64) -> usize {
    match usize::try_from(limit) {
        Ok(limit) => len.min(limit),
        Err(_) => len.saturating_sub(usize::try_from(limit.unsigned_abs()).unwrap_or(usize::MAX)),
    }
}

/// `fetch_user_stats`.
async fn users(ctx: &mut Ctx, doc: &mut Document) -> FrappeResult<()> {
    let since = ago(ctx, Duration::days(30))?;
    let total = scalar(
        ctx,
        "SELECT COUNT(*) FROM `tabUser` WHERE `enabled` = 1",
        &[],
    )
    .await?;
    doc.set("total_users", total);
    let new = scalar(
        ctx,
        "SELECT COUNT(*) FROM `tabUser` WHERE `enabled` = 1 AND `creation` > ?",
        &[Value::Datetime(since)],
    )
    .await?;
    doc.set("new_users", new);
    let failed = count_since(
        ctx,
        "Activity Log",
        &[("operation", "login"), ("status", "Failed")],
        since,
    )
    .await?;
    doc.set("failed_logins", failed);
    let sessions = scalar(ctx, "SELECT COUNT(*) FROM `tabSessions`", &[]).await?;
    doc.set("active_sessions", sessions);
    let active = karat_db::sql(
        &mut ctx.db,
        "SELECT `name` FROM `tabUser` WHERE `enabled` = 1 ORDER BY `last_active` DESC LIMIT 10",
        &[],
    )
    .await?;
    let names: Vec<String> = active
        .iter()
        .filter_map(|r| r.get("name").map(cstr))
        .collect();
    doc.set("last_10_active_users", Value::from(names.join("\n")));
    Ok(())
}

/// `get_job_status(job_id)` after `frappe.only_for("System Manager")`: the job status, or `None` when the job does not
/// exist or the queue cannot be read (`except Exception: frappe.clear_messages()`).
pub async fn get_job_status(ctx: &mut Ctx, job_id: Option<&str>) -> Option<&'static str> {
    let queue = job_queue(ctx).ok()?;
    let id = JobId(job_id?.to_owned());
    match queue.job_status(ctx, &id).await {
        Ok(status) => status.map(karat_core::jobs::JobStatus::as_str),
        Err(e) => {
            tracing::warn!(error = %e, "cannot read the System Health Report job status");
            ctx.clear_messages();
            None
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn backup_list_slice() {
        assert_eq!(py_head_len(5, 3), 3);
        assert_eq!(py_head_len(2, 3), 2);
        assert_eq!(py_head_len(5, 0), 0);
        assert_eq!(py_head_len(5, -2), 3);
        assert_eq!(py_head_len(1, -2), 0);
    }

    #[test]
    fn directory_size_without_symlinks() {
        let root = std::env::temp_dir().join(format!("karat-health-{}", std::process::id()));
        let sub = root.join("sub");
        std::fs::create_dir_all(&sub).unwrap();
        let dirs = std::fs::metadata(&root).unwrap().len() + std::fs::metadata(&sub).unwrap().len();
        std::fs::write(root.join("a-sql.gz"), [0u8; 10]).unwrap();
        std::fs::write(sub.join("b"), [0u8; 7]).unwrap();
        std::os::unix::fs::symlink(root.join("a-sql.gz"), root.join("tautan")).unwrap();
        let (size, backups) = (tree_size(&root).unwrap(), count_backups(&root).unwrap());
        let missing = tree_size(&root.join("tidak-ada"));
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(size, dirs + 17);
        assert_eq!(backups, 1);
        assert_eq!(missing.unwrap_err().kind(), std::io::ErrorKind::NotFound);
    }
}
