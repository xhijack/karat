//! RQ Job and RQ Worker (K-M7-5): the lists, the form, delete, and stop, read from the job queue of the test site.
//!
//! ```text
//! KARAT_TEST_SITES=$PWD/var/sites-karat_x cargo test -p karat-cli --test m7_rq_job_db
//! ```

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::jobs::{JobEnvelope, JobId, JobQueue, QueueName};
use karat_core::{Ctx, ExcType, RequestHead, SystemClock, Value};
use karat_db::Row;
use karat_doc::delete::{DeleteOpts, delete_doc};
use karat_doc::pyval::cstr;
use karat_doc::{rq_job, rq_worker};
use karat_http::Registry;
use karat_jobs::queue::{Lease, RedisJobQueue, STOPPED_EXC_INFO, SiteQueue, now_ms};
use serde_json::{Map, Value as Json, json};
use std::path::PathBuf;
use std::sync::Arc;

const SITE: &str = "karat.localhost";

async fn ctx(user: &str) -> Option<(Ctx, SiteQueue)> {
    let Ok(sites) = std::env::var("KARAT_TEST_SITES") else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return None;
    };
    let sites = karat_db::Sites::new(PathBuf::from(sites));
    let site = sites.get(SITE).await.unwrap();
    let settings = karat_db::singles::get_detached(&site, "System Settings")
        .await
        .unwrap();
    let head = RequestHead::for_test("POST", "/api/method/x", &[]);
    let queue = Arc::new(RedisJobQueue::from_registry(&Registry::default(), 1));
    let jobs = queue.site_queue(&site);
    let mut ctx = Ctx::new(site, head, Arc::new(SystemClock), settings);
    ctx.set_user(user, Some("System User".into()));
    ctx.ext.insert::<Arc<dyn JobQueue>>(queue);
    Some((ctx, jobs))
}

fn args(v: Json) -> Map<String, Json> {
    match v {
        Json::Object(m) => m,
        other => panic!("not a dict: {other}"),
    }
}

fn col(rows: &[Row], field: &str) -> Vec<String> {
    rows.iter().map(|r| cstr(&r[field])).collect()
}

/// The status and `exc_info` of the form, `None` when the job is gone.
async fn form(ctx: &mut Ctx, id: &str) -> Option<(String, String)> {
    let doc = karat_doc::get_doc(ctx, "RQ Job", id, false)
        .await
        .unwrap()?;
    let text = |f: &str| doc.doc.get(f).map(cstr).unwrap_or_default();
    Some((text("status"), text("exc_info")))
}

#[tokio::test]
async fn jobs_and_workers_of_the_site() {
    let Some((mut ctx, jobs)) = self::ctx("Administrator").await else {
        return;
    };
    let tag = format!("m7-{}", karat_core::random::generate_hash(10).unwrap());
    let ids: Vec<String> = ["a", "b", "c"]
        .iter()
        .map(|n| format!("{SITE}||{tag}-{n}"))
        .collect();
    let now = now_ms(&SystemClock);
    // Created in the order a, b, c; `a` is first in the queue.
    for (i, id) in ids.iter().enumerate().rev() {
        let job = JobEnvelope {
            id: JobId(id.clone()),
            site: SITE.to_owned(),
            method: "frappe.ping".to_owned(),
            queue: QueueName::Short,
            timeout: 300,
            event: None,
            job_name: Some(tag.clone()),
            is_async: true,
            at_front: true,
            user: "Administrator".to_owned(),
            max_attempts: None,
            kwargs: args(json!({"n": i})),
        };
        jobs.push(&job, now + i as u64 * 1000, 600, 600)
            .await
            .unwrap();
    }

    let mine = json!(["RQ Job", "job_name", "=", tag]);
    let list = |extra: Json| {
        let mut a =
            args(json!({"filters": [mine.clone()], "order_by": "`tabRQ Job`.`creation` desc"}));
        a.extend(args(extra));
        a
    };
    let by_status =
        |status: &str| args(json!({"filters": [mine, ["RQ Job", "status", "=", status]]}));
    let rows = rq_job::get_list(&mut ctx, &list(json!({}))).await.unwrap();
    assert_eq!(col(&rows, "name"), [&*ids[2], &*ids[1], &*ids[0]]);
    assert_eq!(col(&rows, "status"), ["queued"; 3]);
    assert_eq!(col(&rows, "started_at"), [""; 3]);
    let arguments: Json = serde_json::from_str(&cstr(&rows[0]["arguments"])).unwrap();
    assert_eq!(arguments["kwargs"], json!({"n": 2}));
    let second = list(json!({"order_by": "creation asc", "start": 1, "page_length": 1}));
    let rows = rq_job::get_list(&mut ctx, &second).await.unwrap();
    assert_eq!(col(&rows, "name"), [&*ids[1]]);
    for (status, n) in [("queued", 3), ("failed", 0)] {
        let count = rq_job::get_count(&mut ctx, &by_status(status))
            .await
            .unwrap();
        assert_eq!(count, n, "{status}");
    }

    // A worker takes `a`.
    let worker = format!("{tag}-worker");
    let info = [
        ("queues", "short,default".to_owned()),
        ("pid", "42".to_owned()),
        ("birth_ms", now.to_string()),
        ("seen_ms", now.to_string()),
    ];
    jobs.worker_heartbeat(&worker, now, &info, 60)
        .await
        .unwrap();
    let taken = jobs
        .dequeue(&[QueueName::Short], now, 60_000, "token", &worker)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(taken.env.id.as_str(), ids[0]);
    let rows = rq_worker::get_list(&mut ctx, &args(json!({})))
        .await
        .unwrap();
    let row = rows.iter().find(|r| cstr(&r["name"]) == worker).unwrap();
    assert_eq!(cstr(&row["current_job_id"]), ids[0]);
    assert_eq!(cstr(&row["status"]), "busy");
    assert_eq!(cstr(&row["queue"]), "short, default");
    let n = rq_worker::get_count(&mut ctx, &args(json!({})))
        .await
        .unwrap();
    assert_eq!(n, rows.len());
    let doc = karat_doc::get_doc(&mut ctx, "RQ Worker", &worker, false)
        .await
        .unwrap();
    assert_eq!(doc.unwrap().doc.get("pid"), Some(&Value::Int(42)));
    let gone = karat_doc::get_doc(&mut ctx, "RQ Worker", "none", false)
        .await
        .unwrap();
    assert!(gone.is_none());

    // Only a running job can be stopped.
    rq_job::stop_job(&mut ctx, &ids[1]).await.unwrap();
    let message = ctx.message_log.pop().unwrap();
    assert_eq!(message.message, json!("Job is not running."));
    assert_eq!(form(&mut ctx, &ids[1]).await.unwrap().0, "queued");
    rq_job::stop_job(&mut ctx, &ids[0]).await.unwrap();
    assert!(ctx.message_log.is_empty());
    let stopped = ("stopped".to_owned(), STOPPED_EXC_INFO.to_owned());
    assert_eq!(form(&mut ctx, &ids[0]).await, Some(stopped));
    let lease = jobs
        .heartbeat(&taken.env.id, taken.queue, "token", now, 60_000)
        .await
        .unwrap();
    assert_eq!(lease, Lease::Stopped);

    // Without the role: no list, no form buttons, no delete. Every job is still there.
    let (mut limited, _) = self::ctx("user_limited@example.com").await.unwrap();
    let none = args(json!({}));
    let opts = DeleteOpts::default();
    for (what, result) in [
        ("jobs", rq_job::get_list(&mut limited, &none).await.err()),
        ("count", rq_job::get_count(&mut limited, &none).await.err()),
        (
            "workers",
            rq_worker::get_list(&mut limited, &none).await.err(),
        ),
        (
            "worker count",
            rq_worker::get_count(&mut limited, &none).await.err(),
        ),
        ("stop", rq_job::stop_job(&mut limited, &ids[1]).await.err()),
        (
            "remove",
            rq_job::remove_failed_jobs(&mut limited).await.err(),
        ),
        (
            "delete",
            delete_doc(&mut limited, "RQ Job", &ids[1].as_str().into(), &opts)
                .await
                .err(),
        ),
    ] {
        assert_eq!(
            result.map(|e| e.exc),
            Some(ExcType::PermissionError),
            "{what}"
        );
    }
    let count = rq_job::get_count(&mut ctx, &list(json!({}))).await.unwrap();
    assert_eq!(count, 3);

    let delete = |id: &str| Value::from(id);
    delete_doc(&mut ctx, "RQ Job", &delete(&ids[1]), &opts)
        .await
        .unwrap();
    assert_eq!(form(&mut ctx, &ids[1]).await, None);
    let e = delete_doc(&mut ctx, "RQ Job", &delete(&ids[1]), &opts)
        .await
        .unwrap_err();
    assert_eq!(e.exc, ExcType::DoesNotExistError);
    let e = rq_job::stop_job(&mut ctx, &ids[1]).await.unwrap_err();
    assert_eq!(e.exc, ExcType::DoesNotExistError);
    rq_job::remove_failed_jobs(&mut ctx).await.unwrap();
    let rows = rq_job::get_list(&mut ctx, &list(json!({}))).await.unwrap();
    assert_eq!(col(&rows, "name"), [&*ids[2]]);

    jobs.delete(&JobId(ids[2].clone())).await.unwrap();
    jobs.worker_gone(&worker).await.unwrap();
}
