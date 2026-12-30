//! Scheduler and job queue state of one site (`frappe/utils/doctor.py:doctor`, `get_jobs_by_queue`), read from
//! `tabSingles`, the config, and Karat's Redis queue (DEV-47). A dead Redis does not fail doctor.

use super::checks::text;
use karat_core::jobs::QueueName;
use karat_core::{Site, SystemClock, Tx};
use karat_jobs::queue::{RedisClients, SiteQueue, now_ms, redis_queue_url};
use karat_jobs::worker::WORKER_SEEN_WINDOW;
use std::collections::BTreeMap;

/// Jobs per queue that are read for the count per method; the number of jobs is always complete.
const MAX_JOBS_READ: usize = 1000;

/// Content of one queue.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Queue {
    pub name: &'static str,
    pub count: u64,
    pub methods: BTreeMap<String, u64>,
}

/// The scheduler part of the report.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Scheduler {
    /// `is_scheduler_disabled` (`frappe/utils/scheduler.py`).
    pub disabled: bool,
    pub maintenance_mode: bool,
    pub paused: bool,
    /// Number of Karat workers with a heartbeat; `None` if Redis cannot be read.
    pub workers_online: Option<u64>,
    pub queues: Vec<Queue>,
    pub error: Option<String>,
}

impl Scheduler {
    /// `is_scheduler_inactive`.
    pub fn inactive(&self) -> bool {
        self.disabled || self.maintenance_mode || self.paused
    }
}

/// `System Settings.enable_scheduler`.
pub(super) async fn enabled(db: &mut Tx) -> karat_db::Result<bool> {
    let rows = karat_db::sql(
        db,
        "SELECT value AS name FROM tabSingles WHERE doctype = 'System Settings' AND field = 'enable_scheduler'",
        &[],
    )
    .await?;
    Ok(rows.first().is_some_and(|r| text(r, "name") == "1"))
}

pub(super) async fn read(site: &Site, enabled: bool) -> Scheduler {
    let conf = &site.config;
    let mut out = Scheduler {
        disabled: !enabled || conf.truthy("disable_scheduler"),
        maintenance_mode: conf.truthy("maintenance_mode"),
        paused: conf.truthy("pause_scheduler"),
        ..Scheduler::default()
    };
    let client = RedisClients::default().get(redis_queue_url(site));
    let queue = SiteQueue::new(client, site.cache.db_name());
    if let Err(e) = read_queues(&queue, &mut out).await {
        out.workers_online = None;
        out.queues.clear();
        out.error = Some(format!("cannot read the job queue: {e}"));
    }
    out
}

async fn read_queues(
    q: &SiteQueue,
    out: &mut Scheduler,
) -> Result<(), karat_jobs::queue::JobsError> {
    let window = u64::try_from(WORKER_SEEN_WINDOW.as_millis()).unwrap_or(0);
    let since = now_ms(&SystemClock).saturating_sub(window);
    out.workers_online = Some(q.workers_seen_since(since).await?);
    for name in QueueName::ALL {
        let ids = q.ids(name).await?;
        if ids.is_empty() {
            continue;
        }
        let mut methods = BTreeMap::new();
        for id in ids.iter().take(MAX_JOBS_READ) {
            let record = q.record(&karat_core::jobs::JobId(id.clone())).await?;
            if let Some(envelope) = record.envelope {
                *methods.entry(envelope.method).or_insert(0) += 1;
            }
        }
        out.queues.push(Queue {
            name: name.as_str(),
            count: ids.len() as u64,
            methods,
        });
    }
    Ok(())
}
