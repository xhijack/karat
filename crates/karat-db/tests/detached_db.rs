//! `karat_db::detached` and the `Tx` statement recorder (M3-D5, gaps G2) against a real DB.
//!
//! Needs a private DB that holds the snapshot (not `karat_dev`); the table `karat_detached_probe` is created at the
//! start of a test that uses it and dropped at its end, also if the test fails ([`with_probe`], K-M5-17):
//!
//! ```text
//! FORCE=1 KARAT_DB=karat_m3s01 KARAT_SITES_DIR=var/sites-karat_m3s01 scripts/karat-env.sh
//! KARAT_TEST_SITES=$PWD/var/sites-karat_m3s01 cargo test -p karat-db --test detached_db
//! ```
//!
//! Without `KARAT_TEST_SITES` the tests are skipped.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::tx::TxEvent;
use karat_core::{Site, Tx, Value};
use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

const SITE: &str = "karat.localhost";

async fn site_with(max_connections: u32) -> Option<Arc<Site>> {
    let sites = std::env::var("KARAT_TEST_SITES").ok()?;
    let sites = karat_db::Sites::with_max_connections(PathBuf::from(sites), max_connections);
    Some(sites.get(SITE).await.unwrap())
}

/// Tests of this binary that use the probe table take turns, so that the `DROP` of one test does not cut into another.
static PROBE_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// K-M5-17 (`docs/m5/decisions.md`): `karat_detached_probe` only exists while `body` runs. The table is created through
/// a detached connection before `body` and dropped afterwards, also if `body` panics (`body` runs as a separate task;
/// its panic is passed on after the `DROP`). That way the test DB (`karat_citest` in the `rust` stage of
/// `scripts/ci.sh`) keeps no table outside the pristine set, which would make `plan_reset` fall back to a full import
/// (`restore:fallback`). The DDL session's `lock_wait_timeout` is 30 seconds: a transaction left behind by a panic
/// makes the `DROP` fail instead of hang.
async fn with_probe<F>(site: &Site, body: F)
where
    F: Future<Output = ()> + Send + 'static,
{
    let _turn = PROBE_LOCK.lock().await;
    let mut ddl = karat_db::detached::pool(site)
        .acquire()
        .await
        .unwrap()
        .detach();
    for sql in [
        "set session lock_wait_timeout = 30",
        "create table if not exists karat_detached_probe (id varchar(140) primary key)",
    ] {
        karat_db::execute_conn(&mut ddl, sql, &[]).await.unwrap();
    }
    let outcome = tokio::spawn(body).await;
    let dropped =
        karat_db::execute_conn(&mut ddl, "drop table if exists karat_detached_probe", &[]).await;
    if let Err(e) = outcome {
        if let Err(d) = &dropped {
            eprintln!("karat_detached_probe was not dropped after the test failed: {d}");
        }
        match e.try_into_panic() {
            Ok(panic) => std::panic::resume_unwind(panic),
            Err(e) => panic!("{e}"),
        }
    }
    dropped.unwrap();
}

fn unique(tag: &str) -> String {
    format!(
        "{tag}-{}-{}",
        std::process::id(),
        karat_core::random::generate_hash(8).unwrap()
    )
}

/// A detached read does not open the request transaction and is only recorded as `Detached`.
#[tokio::test]
async fn detached_does_not_open_request_transaction() {
    let Some(site) = site_with(4).await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let mut tx = Tx::new(site.pool.clone());
    tx.start_recording();
    let rows = karat_db::detached::sql(&site, &mut tx, "select @@autocommit as a", &[])
        .await
        .unwrap();
    assert_eq!(
        rows[0]["a"],
        Value::Int(1),
        "a detached connection must be autocommit"
    );
    assert!(!tx.in_transaction());
    assert_eq!(tx.query_count(), 0);
    assert_eq!(
        tx.stop_recording(),
        [TxEvent::Detached {
            sql: "select @@autocommit as a".into()
        }]
    );
    let pool = karat_db::detached::pool(&site);
    assert_eq!(
        pool.options().get_max_connections(),
        karat_db::detached::MAX_CONNECTIONS
    );
}

/// No snapshot is left behind: a row that another connection commits between two detached reads is visible, while a
/// request transaction that has already read (consistent read) does not see it.
#[tokio::test]
async fn detached_sees_latest_commit() {
    let Some(site) = site_with(4).await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let site2 = site.clone();
    with_probe(&site, async move {
        let site = site2;
        let id = unique("lepas");
        let count = "select count(*) as n from karat_detached_probe where id = ?";
        let mut req = Tx::new(site.pool.clone());
        // The request transaction creates its snapshot first.
        let before = karat_db::sql(&mut req, count, &[Value::from(id.as_str())])
            .await
            .unwrap();
        assert_eq!(before[0]["n"], Value::Int(0));
        let first = karat_db::detached::sql(&site, &mut req, count, &[Value::from(id.as_str())])
            .await
            .unwrap();
        assert_eq!(first[0]["n"], Value::Int(0));

        let mut other = Tx::new(site.pool.clone());
        karat_db::execute(
            &mut other,
            "insert into karat_detached_probe (id) values (?)",
            &[Value::from(id.as_str())],
        )
        .await
        .unwrap();
        other.commit_and_chain().await.unwrap();

        let second = karat_db::detached::sql(&site, &mut req, count, &[Value::from(id.as_str())])
            .await
            .unwrap();
        assert_eq!(
            second[0]["n"],
            Value::Int(1),
            "a detached read sees the new commit"
        );
        let in_tx = karat_db::sql(&mut req, count, &[Value::from(id.as_str())])
            .await
            .unwrap();
        assert_eq!(
            in_tx[0]["n"],
            Value::Int(0),
            "the snapshot of the request transaction stays the same"
        );
        req.rollback_and_chain().await.unwrap();
    })
    .await;
}

/// The transaction pool has size 1 and is held by the request transaction: a detached read still works (separate pool,
/// no circular wait).
#[tokio::test]
async fn detached_does_not_wait_for_request_pool() {
    let Some(site) = site_with(1).await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let mut req = Tx::new(site.pool.clone());
    karat_db::sql(&mut req, "select 1 as x", &[]).await.unwrap();
    assert!(req.in_transaction());
    let rows = tokio::time::timeout(
        Duration::from_secs(10),
        karat_db::detached::sql(&site, &mut req, "select 2 as x", &[]),
    )
    .await
    .expect("a detached read must not wait for the request pool")
    .unwrap();
    assert_eq!(rows[0]["x"], Value::Int(2));
    req.rollback_and_chain().await.unwrap();
}

/// K-M6-100: a detached read queues behind an ALTER that waits for the same request transaction. The read fails after
/// `lock_wait_timeout`, and the ALTER continues once the request is rolled back. The ALTER uses another process without
/// that limit.
#[tokio::test]
async fn detached_behind_alter_ends_with_error() {
    let Some(another) = site_with(4).await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let sites = karat_db::Sites::new(PathBuf::from(std::env::var("KARAT_TEST_SITES").unwrap()));
    sites.set_lock_wait_timeout(Duration::from_secs(1)).await;
    let site = sites.get(SITE).await.unwrap();
    let pool = another.pool.clone();
    with_probe(&another, async move {
        let read = "select id from karat_detached_probe";
        let mut req = Tx::new(site.pool.clone());
        karat_db::sql(&mut req, read, &[]).await.unwrap();
        let mut ddl = pool.acquire().await.unwrap();
        let alter = tokio::spawn(async move {
            let sql = "alter table karat_detached_probe comment = 'x'";
            karat_db::execute_conn(&mut ddl, sql, &[]).await
        });
        let queued = "select count(*) as n from information_schema.processlist \
                      where state = 'Waiting for table metadata lock' and info like 'alter table karat_detached_probe%'";
        for _ in 0..250 {
            let rows = karat_db::detached::sql(&site, &mut req, queued, &[])
                .await
                .unwrap();
            if rows[0]["n"] == Value::Int(1) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert!(!alter.is_finished(), "ALTER must wait for the request transaction");
        let res = tokio::time::timeout(
            Duration::from_secs(10),
            karat_db::detached::sql(&site, &mut req, read, &[]),
        )
        .await
        .expect("the detached read hangs");
        let err = res.unwrap_err().to_string();
        assert!(err.contains("Lock wait timeout exceeded"), "{err}");
        assert!(!alter.is_finished());
        req.rollback_and_chain().await.unwrap();
        alter.await.unwrap().unwrap();
    })
    .await;
}

/// Recorder: `Begin` before the first statement of a transaction, write statements are marked, `Commit`/`Rollback` only
/// if there is an open transaction; off = no recording.
#[tokio::test]
async fn transaction_order_recorder() {
    let Some(site) = site_with(4).await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let pool = site.pool.clone();
    with_probe(&site, async move {
        let mut tx = Tx::new(pool);
        karat_db::sql(&mut tx, "select 0 as x", &[]).await.unwrap();
        assert!(
            tx.recorded().is_empty(),
            "a recorder that is off records nothing"
        );
        tx.rollback_and_chain().await.unwrap();

        tx.start_recording();
        let id = unique("rekam");
        karat_db::sql(&mut tx, "select 1 as x", &[]).await.unwrap();
        karat_db::execute(
            &mut tx,
            "insert into karat_detached_probe (id) values (?)",
            &[Value::from(id.as_str())],
        )
        .await
        .unwrap();
        tx.savepoint("sp_rekam").await.unwrap();
        tx.rollback_and_chain().await.unwrap();
        tx.commit_and_chain().await.unwrap();
        karat_db::sql(&mut tx, "select 2 as x", &[]).await.unwrap();
        tx.commit_and_chain().await.unwrap();
        let events = tx.stop_recording();
        assert_eq!(
            events,
            [
                TxEvent::Begin,
                TxEvent::Statement {
                    sql: "select 1 as x".into(),
                    write: false
                },
                TxEvent::Statement {
                    sql: "insert into karat_detached_probe (id) values (?)".into(),
                    write: true
                },
                TxEvent::Statement {
                    sql: "savepoint sp_rekam".into(),
                    write: false
                },
                TxEvent::Rollback,
                TxEvent::Begin,
                TxEvent::Statement {
                    sql: "select 2 as x".into(),
                    write: false
                },
                TxEvent::Commit,
            ]
        );
        assert!(tx.recorded().is_empty());
    })
    .await;
}
