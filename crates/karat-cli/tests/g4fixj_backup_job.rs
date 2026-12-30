//! G4C-1 (K-M5-76 b, lane G4-fix-j): `schedule_files_backup` uses the queue registry, not a marker in the site cache.
//! Upstream `frappe/desk/page/backups/backups.py:schedule_files_backup` checks `get_jobs(site, queue="long")`
//! (`utils/background_jobs.py`: `q.job_ids` plus `get_running_jobs_in_queue`), which `frappe.clear_cache` does not
//! touch. Before G4-fix-j Karat kept the id of the running job in the site cache key `karat:backups:files_job`,
//! which the job body wrote and `clear_site_cache` (`karat clear-cache`) deleted too, so a second job was enqueued
//! while the first was still started (evidence of review G4 on `karat_m5r43`).
//!
//! This test pushes a `backup_files_and_notify_user` envelope to the Redis queue of the test site, takes it itself
//! (status `started`, without the job body), and then checks [`files_backup_pending`] before and after
//! `clear_site_cache`, and after the job is done. The site name is random (a temporary sites directory that uses the DB
//! and Redis of the source site), so a job taken by another worker fails to find the site and never runs a backup; the
//! job key is deleted at the end. `clear_site_cache` deletes the non-persistent cache keys `<db>|*` of the source site,
//! so this binary holds only one test (serial, rule A9, K-M5-9).
//!
//! ```sh
//! KARAT_TEST_SITES=$PWD/var/sites-karat_m5g42 cargo test -p karat-cli --test g4fixj_backup_job
//! ```
//!
//! Without `KARAT_TEST_SITES` (or with `KARAT_JOBS_BACKEND=inline`) the test is skipped. Do not run it while
//! `karat worker` serves the same DB (the worker may take the test's job first).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_cli::admin::backups_page::{BACKUP_FILES_AND_NOTIFY_USER, files_backup_pending};
use karat_core::jobs::{JobEnvelope, JobId, QueueName};
use karat_core::{Ctx, RequestHead, SystemClock};
use karat_jobs::queue::{Outcome, RedisClients, SiteQueue, redis_queue_url};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// A temporary sites directory below `target/` (not the root disk), deleted on drop.
struct Work(PathBuf);

impl Drop for Work {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[tokio::test]
async fn backup_job_marker_from_queue_registry() {
    let Ok(src) = std::env::var("KARAT_TEST_SITES") else {
        eprintln!("skipped: KARAT_TEST_SITES is not set");
        return;
    };
    if !matches!(
        karat_jobs::JobsBackend::from_env(),
        Ok(karat_jobs::JobsBackend::Redis)
    ) {
        eprintln!("skipped: KARAT_JOBS_BACKEND is not redis");
        return;
    }
    let src = PathBuf::from(src);
    let tag = karat_core::random::generate_hash(10).unwrap();
    let site_name = format!("g4fixj-{tag}.localhost");
    let w = Work(
        workspace()
            .join("target")
            .join(format!("g4fixj-backup-job-{}", std::process::id())),
    );
    let _ = std::fs::remove_dir_all(&w.0);
    std::fs::create_dir_all(w.0.join(&site_name)).unwrap();
    std::fs::copy(
        src.join("karat.localhost/site_config.json"),
        w.0.join(&site_name).join("site_config.json"),
    )
    .unwrap();
    if src.join("common_site_config.json").exists() {
        std::fs::copy(
            src.join("common_site_config.json"),
            w.0.join("common_site_config.json"),
        )
        .unwrap();
    }
    let site = karat_db::Sites::new(w.0.clone())
        .get(&site_name)
        .await
        .unwrap();
    let ss = karat_db::singles::get_detached(&site, "System Settings")
        .await
        .unwrap();
    let mut ctx = Ctx::new(
        site,
        RequestHead::for_test("POST", "/api/method/x", &[]),
        Arc::new(SystemClock),
        ss,
    );
    ctx.set_user("Administrator", Some("System User".into()));
    let clients = RedisClients::default();
    let q = SiteQueue::new(
        clients.get(redis_queue_url(&ctx.site)),
        ctx.site.cache.db_name(),
    );
    let id = JobId(format!("g4fixj-{tag}"));
    let env = JobEnvelope {
        id: id.clone(),
        site: site_name.clone(),
        method: BACKUP_FILES_AND_NOTIFY_USER.to_owned(),
        queue: QueueName::Long,
        timeout: QueueName::Long.default_timeout(),
        event: None,
        job_name: None,
        is_async: true,
        at_front: true,
        user: "Administrator".to_owned(),
        max_attempts: None,
        kwargs: Default::default(),
    };

    assert!(!files_backup_pending(&ctx).await.unwrap(), "awal");
    let now = karat_jobs::queue::now_ms(&SystemClock);
    q.push(&env, now, 60, 60).await.unwrap();
    let check = async |ctx: &Ctx, what: &str| -> bool {
        files_backup_pending(ctx)
            .await
            .unwrap_or_else(|e| panic!("{what}: {e:?}"))
    };
    assert!(check(&ctx, "queued").await, "job queued in q:long");

    // Takes the job (status started) without running its body. Other jobs at the front of the queue (not expected in
    // the test DB) are put back at the front.
    let token = format!("tok-{tag}");
    let mut taken = Vec::new();
    loop {
        let d = q
            .dequeue(&[QueueName::Long], now, 600_000, &token, "g4fixj-uji")
            .await
            .unwrap()
            .expect("the test job is not in q:long");
        if d.env.id == id {
            break;
        }
        taken.push(d.env);
    }
    for other in taken.into_iter().rev() {
        let _ = q.push(&other, now, 60, 60).await;
    }
    assert!(
        q.ids(QueueName::Long)
            .await
            .unwrap()
            .iter()
            .all(|i| *i != id.0)
    );
    assert!(
        q.started_ids(QueueName::Long)
            .await
            .unwrap()
            .contains(&id.0)
    );
    assert!(
        check(&ctx, "started").await,
        "job running (started registry)"
    );

    // `karat clear-cache` = `clear_site_cache`: the queue registry is persistent, the answer stays "already queued".
    karat_meta::cache::clear_site_cache(&mut ctx).await.unwrap();
    assert!(
        check(&ctx, "after clear-cache").await,
        "job running after clear-cache"
    );

    // Done: not queued any more.
    assert!(
        q.finish(&id, QueueName::Long, &token, &Outcome::Finished, now)
            .await
            .unwrap()
    );
    assert!(!check(&ctx, "selesai").await, "job finished");
    q.delete(&id).await.unwrap();
}
