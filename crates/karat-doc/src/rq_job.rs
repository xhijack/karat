//! RQ Job (`core/doctype/rq_job/rq_job.py`), a virtual DocType: the jobs of this site in Karat's queue (K-M7-5).
//!
//! Difference from upstream (DEV-124): the jobs come from Karat's queue, not RQ, so there are no deferred, scheduled, or
//! canceled jobs.

use crate::pyval::{cstr, from_json};
use indexmap::IndexMap;
use karat_core::jobs::{JobId, JobQueue, JobStatus, JobView, QueueName};
use karat_core::pystr::truthy;
use karat_core::{BoxFuture, Ctx, Document, ExcType, FrappeError, FrappeResult, MsgPrint, Value};
use karat_db::Row;
use karat_perm::HasPerm;
use serde_json::{Map, Value as Json, json};
use std::sync::Arc;
use time::OffsetDateTime;

/// DocType name.
pub const DOCTYPE: &str = "RQ Job";
/// `MAX_MATCHED_JOBS`.
const MAX_MATCHED_JOBS: usize = 5000;
/// The `JOB_STATUSES` with a registry in Karat's queue.
const STATUSES: [JobStatus; 4] = [
    JobStatus::Queued,
    JobStatus::Started,
    JobStatus::Failed,
    JobStatus::Finished,
];
/// `queue_args["method"]` of a queued document method (`utils/background_jobs.py:run_doc_method`).
const RUN_DOC_METHOD: &str = "frappe.utils.background_jobs.run_doc_method";

/// The operator and operand per field.
type Filters = IndexMap<String, (String, Json)>;

pub(crate) fn job_queue(ctx: &Ctx) -> FrappeResult<Arc<dyn JobQueue>> {
    ctx.ext
        .get::<Arc<dyn JobQueue>>()
        .cloned()
        .ok_or_else(|| FrappeError::internal("the job queue is not installed"))
}

/// `convert_utc_to_system_timezone(datetime)` as the text in a response; `""` for 0 (not reported).
pub(crate) fn local_time(ctx: &Ctx, ms: u64) -> FrappeResult<Value> {
    if ms == 0 {
        return Ok(Value::from(""));
    }
    let at = OffsetDateTime::from_unix_timestamp_nanos(i128::from(ms) * 1_000_000)
        .map_err(FrappeError::internal)?;
    karat_core::clock::utc_to_zone_text(at, ctx.system_settings.time_zone())
        .map(Value::Str)
        .map_err(FrappeError::internal)
}

/// `rows[start : start + page_length]` with the `start` and `page_length` of the request.
pub(crate) fn page(rows: Vec<Row>, args: &Map<String, Json>, page_length: i64) -> Vec<Row> {
    let int = |key: &str, default| args.get(key).map_or(default, karat_core::pystr::cint);
    let start = int("start", 0);
    let end = start.saturating_add(int("page_length", page_length));
    let len = i64::try_from(rows.len()).unwrap_or(i64::MAX);
    // Python slice bounds: a negative bound counts from the end.
    let bound = |i: i64| usize::try_from(if i < 0 { i + len } else { i }).unwrap_or(0);
    let (start, end) = (bound(start), bound(end));
    rows.into_iter().take(end).skip(start).collect()
}

/// `make_filter_dict(filters or [])`: `[[doctype, field, operator, value], ..]`. A dict is read by its keys as in
/// upstream, one character per item, so it never filters.
fn filter_dict(filters: Option<&Json>) -> FrappeResult<Filters> {
    let index_error =
        |what: &str| FrappeError::new(ExcType::IndexError, format!("{what} index out of range"));
    let mut out = Filters::new();
    match filters {
        Some(Json::Array(items)) => {
            for item in items {
                let Json::Array(f) = item else {
                    return Err(index_error("list"));
                };
                let [_, field, operator, operand, ..] = f.as_slice() else {
                    return Err(index_error("list"));
                };
                let text = |v: &Json| v.as_str().unwrap_or_default().to_owned();
                out.insert(text(field), (text(operator), operand.clone()));
            }
        }
        Some(Json::Object(m)) if m.keys().any(|k| k.chars().count() < 4) => {
            return Err(index_error("string"));
        }
        _ => {}
    }
    Ok(out)
}

/// `compare(value, operator, operand)` (`utils/data.py`) for text.
fn compare(value: &str, operator: &str, operand: &Json) -> FrappeResult<bool> {
    let type_error = |message: String| FrappeError::new(ExcType::TypeError, message);
    let type_name = || crate::pyval::py_type_name(&from_json(operand));
    let text = operand.as_str();
    let ordered = |op: &str| {
        text.map(|t| value.cmp(t)).ok_or_else(|| {
            type_error(format!(
                "'{op}' not supported between instances of 'str' and '{}'",
                type_name()
            ))
        })
    };
    let contains = || match operand {
        Json::Array(items) => Ok(items.iter().any(|i| i.as_str() == Some(value))),
        Json::Object(m) => Ok(m.contains_key(value)),
        Json::String(s) => Ok(s.contains(value)),
        _ => Err(type_error(format!(
            "argument of type '{}' is not a container or iterable",
            type_name()
        ))),
    };
    let like = || {
        text.is_some_and(|p| match (p.starts_with('%'), p.ends_with('%')) {
            (true, true) => value.contains(p.trim_matches('%')),
            (true, false) => value.ends_with(p.trim_start_matches('%')),
            (false, true) => value.starts_with(p.trim_end_matches('%')),
            (false, false) => value.contains(p),
        })
    };
    Ok(match operator {
        "=" => text == Some(value),
        "!=" => text != Some(value),
        ">" => ordered(">")?.is_gt(),
        "<" => ordered("<")?.is_lt(),
        ">=" => ordered(">=")?.is_ge(),
        "<=" => ordered("<=")?.is_le(),
        "in" => contains()?,
        "not in" => !contains()?,
        "like" => like(),
        "not like" => !like(),
        "^" => value.starts_with(text.ok_or_else(|| {
            type_error(format!(
                "startswith first arg must be str or a tuple of str, not {}",
                type_name()
            ))
        })?),
        "is" => match text.unwrap_or_default().to_lowercase().as_str() {
            "set" => !value.is_empty(),
            "not set" => value.is_empty(),
            other => {
                return Err(FrappeError::throw(
                    ExcType::ValidationError,
                    format!("Invalid argument for operator 'IS': {other}"),
                ));
            }
        },
        "not None" => true,
        "None" => false,
        "Timespan" | "between" | "Between" => {
            // STUB S-QUERY-03: date operators on the text fields of RQ Job.
            return Err(FrappeError::not_implemented(format!(
                "filter operator {operator} on RQ Job"
            )));
        }
        _ => false,
    })
}

/// `serialize_job`: `job_type` of the arguments, else the job name; a document method is `<DocType>.<method>`.
fn job_name(job: &JobView) -> String {
    let env = &job.envelope;
    let arg = |key: &str| {
        let v = env.kwargs.get(key).filter(|v| truthy(v))?;
        Some(cstr(&from_json(v)))
    };
    let name = arg("job_type")
        .or_else(|| env.job_name.clone().filter(|n| !n.is_empty()))
        .unwrap_or_else(|| env.method.clone());
    match (arg("doctype"), arg("doc_method")) {
        (Some(doctype), Some(method)) if name == RUN_DOC_METHOD => format!("{doctype}.{method}"),
        _ => name,
    }
}

/// `serialize_job(job)`.
fn serialize(ctx: &Ctx, job: &JobView) -> FrappeResult<Row> {
    let env = &job.envelope;
    let id = env.id.as_str();
    let user = Value::from(env.user.as_str());
    let arguments = json!({
        "site": env.site,
        "user": env.user,
        "method": env.method,
        "event": env.event,
        "job_name": env.job_name.as_deref().unwrap_or(&env.method),
        "is_async": env.is_async,
        "kwargs": env.kwargs,
    });
    let time_taken = match (job.started_ms, job.ended_ms) {
        (Some(start), Some(end)) => Value::Float(end.saturating_sub(start) as f64 / 1000.0),
        _ => Value::from(""),
    };
    let modified = job.ended_ms.or(job.started_ms).unwrap_or(job.created_ms);
    let timeout = i64::try_from(env.timeout).unwrap_or(i64::MAX);
    Ok([
        ("name", Value::from(id)),
        ("job_id", Value::from(id)),
        ("queue", Value::from(env.queue.as_str())),
        ("job_name", Value::Str(job_name(job))),
        ("status", Value::from(job.status.as_str())),
        ("started_at", local_time(ctx, job.started_ms.unwrap_or(0))?),
        ("ended_at", local_time(ctx, job.ended_ms.unwrap_or(0))?),
        ("time_taken", time_taken),
        (
            "exc_info",
            job.exc_info.as_deref().map_or(Value::Null, Value::from),
        ),
        (
            "arguments",
            Value::Str(karat_core::json::as_json(&arguments)),
        ),
        ("timeout", Value::Int(timeout)),
        ("creation", local_time(ctx, job.created_ms)?),
        ("modified", local_time(ctx, modified)?),
        ("_comment_count", Value::Int(0)),
        ("owner", user.clone()),
        ("modified_by", user),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v))
    .collect())
}

/// `RQJob.get_matching_job_ids(filters)`. Every caller needs read permission: upstream checks it in
/// `get_custom_queues`.
async fn matching(ctx: &mut Ctx, filters: Option<&Json>) -> FrappeResult<Vec<JobId>> {
    let filters = filter_dict(filters)?;
    karat_perm::errors::has_permission_or_throw(ctx, HasPerm::new(DOCTYPE, "read")).await?;
    let matches = |field: &str, value: &str| match filters.get(field) {
        Some((op, operand)) => compare(value, op, operand),
        None => Ok(true),
    };
    // `has_filter_value`: without an operand the filter is ignored.
    let given = |field: &str| {
        filters
            .get(field)
            .is_some_and(|(_, v)| !v.is_null() && v.as_str() != Some(""))
    };
    let jobs = job_queue(ctx)?;
    let mut ids: IndexMap<String, ()> = IndexMap::new();
    for queue in QueueName::ALL {
        if !matches("queue", queue.as_str())? {
            continue;
        }
        for status in STATUSES {
            for JobId(id) in jobs.job_ids(ctx, queue, status).await? {
                if !given("name") || matches("name", &id)? {
                    ids.insert(id, ());
                }
            }
        }
    }
    let mut ids: Vec<JobId> = ids.into_keys().map(JobId).collect();
    if given("job_name") || given("status") {
        let mut kept = Vec::new();
        for job in jobs.fetch_jobs(ctx, &ids).await? {
            if (!given("job_name") || matches("job_name", &job_name(&job))?)
                && (!given("status") || matches("status", job.status.as_str())?)
            {
                kept.push(job.envelope.id);
            }
        }
        ids = kept;
    }
    ids.truncate(MAX_MATCHED_JOBS);
    Ok(ids)
}

/// `RQJob.get_list(args=args, **args)`.
pub fn get_list<'a>(
    ctx: &'a mut Ctx,
    args: &'a Map<String, Json>,
) -> BoxFuture<'a, FrappeResult<Vec<Row>>> {
    Box::pin(async move {
        if args.get("as_list").is_some_and(truthy) {
            // STUB S-QUERY-03: rows as lists of the requested fields.
            return Err(FrappeError::not_implemented("RQ Job list with as_list"));
        }
        let ids = matching(ctx, args.get("filters")).await?;
        let mut jobs = job_queue(ctx)?.fetch_jobs(ctx, &ids).await?;
        // `"desc" in order_by`, default `creation desc`; the order is stable in both directions.
        let descending = args
            .get("order_by")
            .is_none_or(|o| o.as_str().is_some_and(|o| o.contains("desc")));
        if descending {
            jobs.sort_by_key(|j| std::cmp::Reverse(j.created_ms));
        } else {
            jobs.sort_by_key(|j| j.created_ms);
        }
        let rows = jobs
            .iter()
            .map(|j| serialize(ctx, j))
            .collect::<FrappeResult<Vec<Row>>>()?;
        Ok(page(rows, args, 20))
    })
}

/// `RQJob.get_count(filters)`.
pub fn get_count<'a>(
    ctx: &'a mut Ctx,
    args: &'a Map<String, Json>,
) -> BoxFuture<'a, FrappeResult<usize>> {
    Box::pin(async move { Ok(matching(ctx, args.get("filters")).await?.len()) })
}

async fn fetch(ctx: &Ctx, id: &str) -> FrappeResult<Option<JobView>> {
    let ids = [JobId(id.to_owned())];
    Ok(job_queue(ctx)?.fetch_jobs(ctx, &ids).await?.pop())
}

/// `RQJob.load_from_db`.
pub fn load_from_db<'a>(
    ctx: &'a mut Ctx,
    name: &'a Value,
) -> BoxFuture<'a, FrappeResult<Option<Document>>> {
    Box::pin(async move {
        let Some(job) = fetch(ctx, &cstr(name)).await? else {
            return Ok(None);
        };
        let mut doc = Document::new(DOCTYPE);
        for (k, v) in serialize(ctx, &job)? {
            doc.set(&k, v);
        }
        Ok(Some(doc))
    })
}

/// `RQJob.delete` (`@check_permissions`).
pub fn delete<'a>(ctx: &'a mut Ctx, doc: &'a Document) -> BoxFuture<'a, FrappeResult<()>> {
    Box::pin(async move {
        karat_perm::roles::only_for(ctx, &["System Manager"], false).await?;
        let id = JobId(doc.get("name").map(cstr).unwrap_or_default());
        job_queue(ctx)?.delete_job(ctx, &id).await
    })
}

/// `stop_job(job_id)`: `frappe.get_doc("RQ Job", job_id).stop_job()`.
pub async fn stop_job(ctx: &mut Ctx, job_id: &str) -> FrappeResult<()> {
    let Some(job) = fetch(ctx, job_id).await? else {
        return Err(FrappeError::new(ExcType::DoesNotExistError, ""));
    };
    karat_perm::roles::only_for(ctx, &["System Manager"], false).await?;
    if job_queue(ctx)?.stop_job(ctx, &job.envelope.id).await? {
        return Ok(());
    }
    ctx.msgprint(MsgPrint::new("Job is not running.").title("Invalid Operation"))
}

/// `remove_failed_jobs()`.
pub async fn remove_failed_jobs(ctx: &mut Ctx) -> FrappeResult<()> {
    karat_perm::roles::only_for(ctx, &["System Manager"], false).await?;
    let jobs = job_queue(ctx)?;
    for queue in QueueName::ALL {
        for id in jobs.job_ids(ctx, queue, JobStatus::Failed).await? {
            jobs.delete_job(ctx, &id).await?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use karat_core::jobs::JobEnvelope;

    fn job(method: &str, job_name: Option<&str>, kwargs: Json) -> JobView {
        let Json::Object(kwargs) = kwargs else {
            panic!("kwargs is not a dict");
        };
        JobView {
            envelope: JobEnvelope {
                id: JobId("site||a".into()),
                site: "site".into(),
                method: method.into(),
                queue: QueueName::Short,
                timeout: 300,
                event: None,
                job_name: job_name.map(str::to_owned),
                is_async: true,
                at_front: false,
                user: "Administrator".into(),
                max_attempts: None,
                kwargs,
            },
            status: JobStatus::Queued,
            created_ms: 1,
            started_ms: None,
            ended_ms: None,
            exc_info: None,
        }
    }

    #[test]
    fn names_of_jobs() {
        assert_eq!(job_name(&job("a.b", None, json!({}))), "a.b");
        assert_eq!(job_name(&job("a.b", Some("mine"), json!({}))), "mine");
        let typed = json!({"job_type": "all", "doctype": "ToDo", "doc_method": "x"});
        assert_eq!(job_name(&job("a.b", Some("mine"), typed)), "all");
        let method = json!({"doctype": "ToDo", "name": "1", "doc_method": "notify"});
        assert_eq!(
            job_name(&job(RUN_DOC_METHOD, None, method.clone())),
            "ToDo.notify"
        );
        assert_eq!(job_name(&job("a.b", None, method)), "a.b");
    }

    #[test]
    fn filters_as_upstream_reads_them() {
        let list = json!([
            ["RQ Job", "status", "=", "failed"],
            ["RQ Job", "status", "in", ["x"]]
        ]);
        let f = filter_dict(Some(&list)).unwrap();
        assert_eq!(f["status"], ("in".to_owned(), json!(["x"])));
        for empty in [
            json!([]),
            json!(""),
            json!({"status": "failed"}),
            Json::Null,
        ] {
            assert!(filter_dict(Some(&empty)).unwrap().is_empty(), "{empty}");
        }
        for (bad, message) in [
            (
                json!([["status", "=", "failed"]]),
                "list index out of range",
            ),
            (json!({"idx": 1}), "string index out of range"),
        ] {
            let e = filter_dict(Some(&bad)).unwrap_err();
            assert_eq!((e.exc, e.message.as_str()), (ExcType::IndexError, message));
        }
    }

    #[test]
    fn compare_text() {
        for (operator, operand, expected) in [
            ("=", json!("failed"), true),
            ("=", json!(1), false),
            ("!=", json!("failed"), false),
            ("!=", json!(1), true),
            ("in", json!(["failed", "queued"]), true),
            ("in", json!("failed,queued"), true),
            ("not in", json!(["queued"]), true),
            ("like", json!("%ail%"), true),
            ("like", json!("ail%"), false),
            ("like", json!("%led"), true),
            ("like", json!("ile"), true),
            ("not like", json!("%x%"), true),
            ("like", json!(1), false),
            ("^", json!("fa"), true),
            (">", json!("a"), true),
            ("<=", json!("a"), false),
            ("is", json!("set"), true),
            ("is", json!("Not Set"), false),
            ("unknown", json!("failed"), false),
        ] {
            assert_eq!(
                compare("failed", operator, &operand).unwrap(),
                expected,
                "{operator} {operand}"
            );
        }
        for (operator, operand) in [(">", json!(1)), ("in", json!(1)), ("^", json!(1))] {
            let e = compare("failed", operator, &operand).unwrap_err();
            assert_eq!(e.exc, ExcType::TypeError, "{operator}");
        }
        assert!(compare("failed", "is", &json!("x")).is_err());
    }

    #[test]
    fn pages() {
        let rows = |ns: &[i64]| -> Vec<Row> {
            ns.iter()
                .map(|n| Row::from([("n".to_owned(), Value::Int(*n))]))
                .collect()
        };
        let all = [1, 2, 3, 4, 5];
        for (args, expected) in [
            (json!({}), &all[..2]),
            (json!({"start": 1, "page_length": 3}), &all[1..4]),
            (json!({"start": 4, "page_length": 3}), &all[4..]),
            (json!({"start": 9, "page_length": 3}), &[][..]),
            (json!({"start": 0, "page_length": 0}), &[][..]),
            (json!({"start": -2, "page_length": 1}), &all[3..4]),
        ] {
            let Json::Object(a) = &args else {
                panic!("not a dict");
            };
            assert_eq!(page(rows(&all), a, 2), rows(expected), "{args}");
        }
    }
}
