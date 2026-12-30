//! RQ Worker (`core/doctype/rq_worker/rq_worker.py`), a virtual DocType: the `karat worker` processes that serve this
//! site (K-M7-5).
//!
//! Differences from upstream (DEV-124): one Karat worker runs several jobs at a time, and `current_job_id` is the one
//! that has been running longest.

use crate::pyval::cstr;
use crate::rq_job::{job_queue, local_time, page};
use karat_core::jobs::{JobId, WorkerInfo};
use karat_core::{BoxFuture, Ctx, Document, FrappeResult, Value};
use karat_db::Row;
use karat_perm::HasPerm;
use serde_json::{Map, Value as Json};

/// DocType name.
pub const DOCTYPE: &str = "RQ Worker";

/// `serialize_worker(worker)`.
fn serialize(ctx: &Ctx, w: &WorkerInfo) -> FrappeResult<Row> {
    let int = |n: u64| Value::Int(i64::try_from(n).unwrap_or(i64::MAX));
    let name = Value::from(w.name.as_str());
    let (seen, birth) = (local_time(ctx, w.seen_ms)?, local_time(ctx, w.birth_ms)?);
    let current = w.current_job.as_ref().map(JobId::as_str);
    Ok([
        ("name", name.clone()),
        ("queue", Value::Str(w.queues.replace(',', ", "))),
        ("queue_type", Value::from(w.queues.as_str())),
        ("worker_name", name),
        ("status", Value::from(if w.busy { "busy" } else { "idle" })),
        ("pid", int(w.pid)),
        ("current_job_id", current.map_or(Value::Null, Value::from)),
        ("last_heartbeat", seen.clone()),
        ("birth_date", birth.clone()),
        ("successful_job_count", int(w.finished_jobs)),
        ("failed_job_count", int(w.failed_jobs)),
        (
            "total_working_time",
            Value::Float(w.busy_ms as f64 / 1000.0),
        ),
        ("_comment_count", Value::Int(0)),
        ("modified", seen),
        ("creation", birth),
        ("utilization_percent", Value::Float(w.utilization)),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v))
    .collect())
}

async fn workers(ctx: &mut Ctx) -> FrappeResult<Vec<WorkerInfo>> {
    karat_perm::errors::has_permission_or_throw(ctx, HasPerm::new(DOCTYPE, "read")).await?;
    job_queue(ctx)?.workers(ctx).await
}

/// `RQWorker.get_list(start=0, page_length=0)`: no `page_length` = all workers.
pub fn get_list<'a>(
    ctx: &'a mut Ctx,
    args: &'a Map<String, Json>,
) -> BoxFuture<'a, FrappeResult<Vec<Row>>> {
    Box::pin(async move {
        let rows = workers(ctx)
            .await?
            .iter()
            .map(|w| serialize(ctx, w))
            .collect::<FrappeResult<Vec<Row>>>()?;
        let mut args = args.clone();
        args.retain(|k, v| k != "page_length" || karat_core::pystr::truthy(v));
        Ok(page(rows, &args, i64::MAX))
    })
}

/// `RQWorker.get_count()`.
pub fn get_count<'a>(
    ctx: &'a mut Ctx,
    _args: &'a Map<String, Json>,
) -> BoxFuture<'a, FrappeResult<usize>> {
    Box::pin(async move { Ok(workers(ctx).await?.len()) })
}

/// `RQWorker.load_from_db`. The caller checks the permission.
pub fn load_from_db<'a>(
    ctx: &'a mut Ctx,
    name: &'a Value,
) -> BoxFuture<'a, FrappeResult<Option<Document>>> {
    Box::pin(async move {
        let name = cstr(name);
        let workers = job_queue(ctx)?.workers(ctx).await?;
        let Some(worker) = workers.iter().find(|w| w.name == name) else {
            return Ok(None);
        };
        let mut doc = Document::new(DOCTYPE);
        for (k, v) in serialize(ctx, worker)? {
            doc.set(&k, v);
        }
        Ok(Some(doc))
    })
}

/// `RQWorker.delete`: `pass`.
pub fn delete<'a>(_ctx: &'a mut Ctx, _doc: &'a Document) -> BoxFuture<'a, FrappeResult<()>> {
    Box::pin(async { Ok(()) })
}
