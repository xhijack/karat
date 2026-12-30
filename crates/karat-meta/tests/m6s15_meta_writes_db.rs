//! K-M6-77: a transaction that has already written still fills the process meta cache, unless what it wrote is a meta
//! source. K-M6-98: loading meta never waits for the request transaction itself, also when an ALTER is already queued
//! on its document table.
//!
//! ```sh
//! KARAT_TEST_SITES=$PWD/var/sites-karat_m6s15 cargo test -p karat-meta --test m6s15_meta_writes_db
//! ```
//!
//! Without `KARAT_TEST_SITES` the tests are skipped. The permission revocation test commits one Custom DocPerm row and
//! restores it; the large table test fills `tabKT Sub Hash` with 150,000 rows and deletes them again.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::after_commit::{AfterCommit, Invalidate, Job};
use karat_core::cache::CacheKind;
use karat_core::{AppFiles, Ctx, DocMeta, RequestHead, Site, SystemClock, Value};
use karat_http::ServerPaths;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// One Karat "process": its own `Sites` registry with its own L1 cache and Redis subscription.
struct Process {
    _sites: karat_db::Sites,
    site: Arc<Site>,
}

impl Process {
    async fn new() -> Option<Self> {
        Self::with_pool(karat_db::DEFAULT_MAX_CONNECTIONS).await
    }

    async fn with_pool(connections: u32) -> Option<Self> {
        let dir = std::env::var("KARAT_TEST_SITES").ok()?;
        let sites = karat_db::Sites::with_max_connections(PathBuf::from(dir), connections);
        let site = sites.get("karat.localhost").await.unwrap();
        // The first subscription raises the epochs of all caches: wait for it so that it does not drop the L1 in the
        // middle of a test.
        let url = site.config.str("redis_cache").unwrap().to_owned();
        let hub = sites.cache_hub(&url);
        until(|| hub.stats().connects.load(Ordering::Acquire) > 0).await;
        Some(Self {
            _sites: sites,
            site,
        })
    }

    async fn ctx(&self) -> Ctx {
        let ss = karat_db::singles::get_detached(&self.site, "System Settings")
            .await
            .unwrap();
        let mut ctx = Ctx::new(
            self.site.clone(),
            RequestHead::for_test("POST", "/api/method/x", &[]),
            Arc::new(SystemClock),
            ss,
        );
        ctx.set_user("Administrator", Some("System User".into()));
        ctx.ext
            .insert(Arc::new(karat_perm::Bridge) as Arc<dyn karat_http::PermBridge>);
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        ctx.ext.insert(Arc::new(ServerPaths {
            apps: AppFiles::new(root.join("var/apps")),
            assets: root.join("var/assets").into(),
            sites: PathBuf::new(),
        }));
        ctx
    }
}

macro_rules! open_process {
    () => {
        match Process::new().await {
            Some(p) => p,
            None => {
                eprintln!("KARAT_TEST_SITES is not set, skipped");
                return;
            }
        }
    };
}

async fn until(check: impl Fn() -> bool) {
    let limit = Instant::now() + Duration::from_secs(10);
    while !check() {
        assert!(Instant::now() < limit, "not reached within 10 seconds");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

async fn run(ctx: &mut Ctx, sql: &str) {
    karat_db::execute(&mut ctx.db, sql, &[]).await.unwrap();
}

/// Ordinary document write; the changed row does not exist, so no row lock stays behind.
async fn plain_write(ctx: &mut Ctx) {
    run(
        ctx,
        "UPDATE `tabToDo` SET `description` = 'x' WHERE `name` = 's15-tidak-ada'",
    )
    .await;
    assert!(ctx.db.has_writes());
}

fn drop_l1(p: &Process) {
    p.site.epochs.bump(CacheKind::Meta);
}

fn label(meta: &DocMeta, field: &str) -> String {
    let df = meta
        .fields
        .iter()
        .find(|f| f.fieldname() == Some(field))
        .unwrap();
    df.get_str("label").unwrap_or_default().to_owned()
}

/// Meta loaded after an ordinary write is reused by the next request without a query. The form is not: part of its
/// contents is read through the request transaction, so it may contain uncommitted writes.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn plain_write_still_fills_l1() {
    let _g = SERIAL.lock().await;
    let p = open_process!();
    let mut ctx = p.ctx().await;
    drop_l1(&p);
    plain_write(&mut ctx).await;
    let first = karat_meta::get_meta(&mut ctx, "KT Simple").await.unwrap();
    assert!(karat_meta::is_table(&mut ctx, "KT Child").await.unwrap());
    // The request transaction is restored after a fresh load.
    assert!(ctx.db.in_transaction() && ctx.db.has_writes());

    let mut another = p.ctx().await;
    another.db.start_recording();
    let second = karat_meta::get_meta(&mut another, "KT Simple")
        .await
        .unwrap();
    assert!(
        karat_meta::is_table(&mut another, "KT Child")
            .await
            .unwrap()
    );
    assert!(Arc::ptr_eq(&first, &second));
    assert_eq!(another.db.stop_recording(), []);

    // Client Script is not a meta source, but the form reads it through the request transaction: the writer's form must
    // not be shared.
    run(
        &mut ctx,
        "INSERT INTO `tabClient Script` (`name`, `creation`, `modified`, `dt`, `view`, `enabled`, `script`) \
         VALUES ('s15-skrip', NOW(6), NOW(6), 'KT Simple', 'Form', 1, '// s15')",
    )
    .await;
    assert!(!ctx.db.has_meta_writes());
    for (ctx, present) in [(&mut ctx, true), (&mut another, false)] {
        let form = karat_meta::get_form_meta(ctx, "KT Simple").await.unwrap();
        assert_eq!(format!("{form:?}").contains("s15-skrip"), present);
    }
    ctx.db.rollback_and_chain().await.unwrap();
}

/// A transaction that writes meta sources sees its own writes and does not share them, also after going back to a
/// savepoint. The same for writes through `karat_db::sql`, which an app's `karat::db::sql` also uses (K-M6-98).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn meta_source_write_does_not_fill_l1() {
    const SETTER: &str = "INSERT INTO `tabProperty Setter` (`name`, `creation`, `modified`, `doctype_or_field`, \
         `doc_type`, `field_name`, `property`, `property_type`, `value`) VALUES ('s15-label', NOW(6), NOW(6), 'DocField', \
         'KT Simple', 'title', 'label', 'Data', 'Label S15')";
    let _g = SERIAL.lock().await;
    let p = open_process!();
    let mut ctx = p.ctx().await;
    let original = label(
        &karat_meta::get_meta(&mut ctx, "KT Simple").await.unwrap(),
        "title",
    );
    for through_sql in [false, true] {
        drop_l1(&p);
        ctx.db.savepoint("s15").await.unwrap();
        if through_sql {
            karat_db::sql(&mut ctx.db, SETTER, &[]).await.unwrap();
        } else {
            run(&mut ctx, SETTER).await;
        }
        assert!(
            ctx.db.has_writes() && ctx.db.has_meta_writes(),
            "write not marked, through karat_db::sql: {through_sql}"
        );
        let own_meta = karat_meta::get_meta(&mut ctx, "KT Simple").await.unwrap();
        assert_eq!(label(&own_meta, "title"), "Label S15");
        let mut another = p.ctx().await;
        let shared_meta = karat_meta::get_meta(&mut another, "KT Simple")
            .await
            .unwrap();
        assert_eq!(label(&shared_meta, "title"), original);

        // Going back to a savepoint does not clear the marker: `karat_core::tx` does not know which writes were undone.
        ctx.db.rollback_to("s15").await.unwrap();
        assert!(ctx.db.has_meta_writes());
        ctx.db.rollback_and_chain().await.unwrap();
        assert!(!ctx.db.has_meta_writes());
        let after = karat_meta::get_meta(&mut ctx, "KT Simple").await.unwrap();
        assert_eq!(label(&after, "title"), original);
    }
}

const LARGE: &str = "KT Sub Hash";

/// Also called at the start: an interrupted run leaves its rows behind.
async fn clean_up_large(ctx: &mut Ctx) {
    run(
        ctx,
        "DELETE FROM `tabKT Sub Hash` WHERE `name` LIKE 's15-besar-%'",
    )
    .await;
    for ddl in [
        "ALTER TABLE `tabKT Sub Hash` COMMENT = ''",
        "ANALYZE TABLE `tabKT Sub Hash`",
    ] {
        karat_db::schema::sql_ddl(ctx, ddl).await.unwrap();
    }
    ctx.db.commit_and_chain().await.unwrap();
}

/// Wait until `n` statements in this DB are queued on a metadata lock; `false` when that is not reached.
async fn queued_for_lock(ctx: &mut Ctx, n: i64) -> bool {
    let limit = Instant::now() + Duration::from_secs(5);
    while Instant::now() < limit {
        let rows = karat_db::sql(
            &mut ctx.db,
            "SELECT COUNT(*) AS `n` FROM `information_schema`.`processlist` \
             WHERE `db` = DATABASE() AND `state` = 'Waiting for table metadata lock'",
            &[],
        )
        .await
        .unwrap();
        if rows[0]["n"] == Value::Int(n) {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    false
}

/// Transaction A holds the metadata lock of `tabKT Sub Hash` (a large table) through the statement `hold_sql`, an ALTER
/// queues behind it, then `readers` requests without a transaction load the same meta and queue behind the ALTER. A
/// loads that meta again. `Err` says who did not finish or whose `is_large_table` is wrong.
async fn load_behind_alter(
    p: &Process,
    hold_sql: &str,
    readers: usize,
) -> Result<(), &'static str> {
    let mut a = p.ctx().await;
    let mut monitor = p.ctx().await;
    karat_db::sql(&mut a.db, hold_sql, &[]).await.unwrap();
    let mut b = p.ctx().await;
    let alter = tokio::spawn(async move {
        karat_db::schema::sql_ddl(&mut b, "ALTER TABLE `tabKT Sub Hash` COMMENT = 's15'")
            .await
            .unwrap();
    });
    let mut queued = queued_for_lock(&mut monitor, 1).await;
    drop_l1(p);
    let mut waiting = Vec::new();
    for _ in 0..readers {
        let mut c = p.ctx().await;
        waiting.push(tokio::spawn(async move {
            let meta = karat_meta::get_meta(&mut c, LARGE).await.unwrap();
            (meta.is_large_table, c.db.in_transaction())
        }));
    }
    queued &= queued_for_lock(&mut monitor, 1 + readers as i64).await;
    let limit = Duration::from_secs(5);
    let outcome = tokio::time::timeout(limit, karat_meta::get_meta(&mut a, LARGE)).await;
    a.db.rollback_and_chain().await.unwrap();
    alter.await.unwrap();
    let mut from_readers = Vec::new();
    for c in waiting {
        from_readers.push(c.await.unwrap());
    }
    match outcome {
        Err(_) => Err("the transaction waits for itself"),
        Ok(_) if !queued => Err("the ALTER or a reader is not queued"),
        Ok(meta) if meta.as_ref().unwrap().is_large_table != Some(true) => {
            Err("age in the transaction")
        }
        // The request transaction of a reader is still not opened (snapshot, M3-D5).
        Ok(_) if from_readers.iter().any(|r| *r != (Some(true), false)) => Err("readers"),
        Ok(_) => Ok(()),
    }
}

/// K-M6-98: a transaction that has already written to or read a large table finishes loading its meta even when an
/// ALTER queues behind it, also when four requests without a transaction (as many as the detached pool) queue behind
/// that ALTER.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn large_table_behind_alter() {
    let _g = SERIAL.lock().await;
    let p = open_process!();
    let mut admin = p.ctx().await;
    clean_up_large(&mut admin).await;
    // Only one row is new, so that the age case below only needs to change a few rows.
    run(
        &mut admin,
        "INSERT INTO `tabKT Sub Hash` (`name`, `creation`, `modified`) \
         SELECT CONCAT('s15-besar-', `seq`), NOW(6) - INTERVAL IF(`seq` = 1, 0, 1) YEAR, NOW(6) FROM `seq_1_to_150000`",
    )
    .await;
    karat_db::schema::sql_ddl(&mut admin, "ANALYZE TABLE `tabKT Sub Hash`")
        .await
        .unwrap();
    admin.db.rollback_and_chain().await.unwrap();
    const WRITE: &str = "UPDATE `tabKT Sub Hash` SET `title` = 'x' WHERE `name` = 's15-tidak-ada'";
    const READ: &str = "SELECT `name` FROM `tabKT Sub Hash` LIMIT 1";
    let mut failed = Vec::new();
    for (case, hold_sql, readers) in [
        ("writes", WRITE, 0),
        ("reads", READ, 0),
        (
            "four readers",
            WRITE,
            karat_db::detached::MAX_CONNECTIONS as usize,
        ),
    ] {
        // A new process per case: connections still waiting do not affect the next case.
        let p = open_process!();
        if let Err(e) = load_behind_alter(&p, hold_sql, readers).await {
            failed.push((case, e));
        }
    }
    // The newest row is older than 30 days, not committed yet: the transaction itself reads it, and its table does not
    // count as large.
    run(
        &mut admin,
        "UPDATE `tabKT Sub Hash` SET `creation` = `creation` - INTERVAL 1 YEAR \
         WHERE `creation` > NOW(6) - INTERVAL 40 DAY",
    )
    .await;
    drop_l1(&p);
    let old = karat_meta::get_meta(&mut admin, LARGE).await.unwrap();
    admin.db.rollback_and_chain().await.unwrap();

    clean_up_large(&mut admin).await;
    assert_eq!(failed, []);
    assert_eq!(old.is_large_table, Some(false));
}

/// RF2-1: clearing the cache after commit does not open the request transaction again, so a `Job` after it, which has
/// its own `Ctx`, gets a connection. The pool has only one connection.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn job_after_cache_clear_gets_connection() {
    let _g = SERIAL.lock().await;
    let Some(p) = Process::with_pool(1).await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let mut ctx = p.ctx().await;
    karat_meta::cache::clear_doctype_cache(&mut ctx, "KT Simple")
        .await
        .unwrap();
    let run = Arc::new(AtomicBool::new(false));
    let flag = run.clone();
    ctx.db
        .after_commit(AfterCommit::Job(Job::new("s15", "Administrator", {
            move |job: &mut Ctx| {
                Box::pin(async move {
                    karat_db::sql(&mut job.db, "SELECT 1 AS `x`", &[]).await?;
                    flag.store(true, Ordering::Release);
                    Ok(())
                })
            }
        })));
    ctx.db.commit_and_chain().await.unwrap();
    let runner = karat_http::after_commit::run_ready(&mut ctx, &karat_http::after_commit::job_ctx);
    assert!(
        tokio::time::timeout(Duration::from_secs(5), runner)
            .await
            .is_ok(),
        "the job waits for the connection of its own request"
    );
    assert!(run.load(Ordering::Acquire) && !ctx.db.in_transaction());
}

/// A failed read of the parents after commit does not fail the clearing: all DocTypes are dropped.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cache_clear_still_runs_when_detached_pool_fails() {
    let _g = SERIAL.lock().await;
    let p = open_process!();
    let mut ctx = p.ctx().await;
    karat_meta::get_meta(&mut ctx, "KT Simple").await.unwrap();
    ctx.db
        .after_commit(AfterCommit::Invalidate(Invalidate::DoctypeCache(Some(
            "KT Simple".into(),
        ))));
    karat_db::detached::pool(&p.site).close().await;
    let epoch = |kind| p.site.epochs.current(kind);
    let before = [epoch(CacheKind::Meta), epoch(CacheKind::Singles)];
    ctx.db.commit_and_chain().await.unwrap();
    karat_http::after_commit::run_ready(&mut ctx, &karat_http::after_commit::job_ctx).await;
    // `Singles` only goes up when all DocTypes are dropped.
    assert_ne!(epoch(CacheKind::Meta), before[0]);
    assert_ne!(epoch(CacheKind::Singles), before[1]);
}

const PERMISSION: &str =
    "`tabCustom DocPerm` WHERE `parent` = 'KT Series' AND `role` = 'KT User' AND `permlevel` = 0";

/// Process A changes `read` of KT User on KT Series, commits, then tells the other processes.
async fn set_read(a: &mut Ctx, read: i64) {
    run(
        a,
        &format!(
            "UPDATE {}",
            PERMISSION.replacen(" WHERE", &format!(" SET `read` = {read} WHERE"), 1)
        ),
    )
    .await;
    karat_meta::cache::clear_doctype_cache(a, "KT Series")
        .await
        .unwrap();
    a.db.commit_and_chain().await.unwrap();
    a.flush_after_commit().await;
}

fn may_read(meta: &DocMeta) -> bool {
    meta.permissions
        .iter()
        .any(|p| p.get_str("role") == Some("KT User") && p.get_int("read") != 0)
}

/// A permission is revoked in process A while a writing transaction in process B is open: the meta that this
/// transaction loads, and the one left in B's cache, no longer have the permission. The same in the other direction.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn permission_revoked_while_writer_transaction_is_open() {
    let _g = SERIAL.lock().await;
    let (pa, pb) = (open_process!(), open_process!());
    let mut a = pa.ctx().await;
    let present = karat_db::sql(&mut a.db, &format!("SELECT `read` FROM {PERMISSION}"), &[])
        .await
        .unwrap();
    assert_eq!(
        present[0]["read"],
        Value::Int(1),
        "fixture: KT User may read KT Series"
    );
    a.db.rollback_and_chain().await.unwrap();
    let mut stale = Vec::new();
    for read in [0, 1, 0, 1] {
        let mut writer = pb.ctx().await;
        // The read view of transaction B forms before the commit of A.
        karat_db::sql(
            &mut writer.db,
            &format!("SELECT `read` FROM {PERMISSION}"),
            &[],
        )
        .await
        .unwrap();
        plain_write(&mut writer).await;
        let epoch = pb.site.epochs.current(CacheKind::Meta);
        set_read(&mut a, read).await;
        until(|| pb.site.epochs.current(CacheKind::Meta) != epoch).await;
        let writer_meta = karat_meta::get_meta(&mut writer, "KT Series")
            .await
            .unwrap();
        writer.db.commit_and_chain().await.unwrap();
        let next_meta = karat_meta::get_meta(&mut pb.ctx().await, "KT Series")
            .await
            .unwrap();
        for (who, meta) in [("writer", &writer_meta), ("next", &next_meta)] {
            if may_read(meta) != (read == 1) {
                stale.push((read, who));
            }
        }
    }
    // Final `read` 1 = the fixture contents.
    assert_eq!(stale, []);
}
