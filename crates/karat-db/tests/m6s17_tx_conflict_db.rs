//! Request transactions that the server cancels (1020 `ER_CHECKREAD`, 1213 `ER_LOCK_DEADLOCK`): `Tx::ended_by_server`.
//! After the error is swallowed, later writes in the same request are in a new transaction, so they are cancelled too
//! if the request is rolled back and permanent if it is committed, like upstream's `autocommit=False` connection.
//!
//! Needs a private DB that holds the snapshot (not `karat_dev`); the table `karat_tx_probe` only exists during a test:
//!
//! ```text
//! KARAT_DB=karat_fx KARAT_SITES_DIR=var/sites-karat_fx scripts/karat-env.sh
//! KARAT_TEST_SITES=$PWD/var/sites-karat_fx cargo test -p karat-db --test m6s17_tx_conflict_db
//! ```
//!
//! Without `KARAT_TEST_SITES` the tests are skipped.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::after_commit::{AfterCommit, Invalidate};
use karat_core::tx::TxEvent;
use karat_core::{ExcType, FrappeError, Site, Tx, Value};
use karat_db::report_sql::{self, StatementLimit};
use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

const LIMIT: Option<Duration> = Some(Duration::from_secs(1));

static PROBE_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Table `karat_tx_probe` (rows 1-4, `n` = 0) during `body`, dropped also if `body` panics (the `lock_db.rs` pattern).
async fn with_probe<F, Fut>(body: F)
where
    F: FnOnce(Arc<Site>) -> Fut,
    Fut: Future<Output = ()> + Send + 'static,
{
    let Ok(sites) = std::env::var("KARAT_TEST_SITES") else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let site = karat_db::Sites::new(PathBuf::from(sites))
        .get("karat.localhost")
        .await
        .unwrap();
    let _turn = PROBE_LOCK.lock().await;
    let mut ddl = karat_db::detached::pool(&site)
        .acquire()
        .await
        .unwrap()
        .detach();
    for sql in [
        "set session lock_wait_timeout = 30",
        "drop table if exists karat_tx_probe",
        "create table karat_tx_probe (id int primary key, n int not null default 0) engine=innodb",
        "insert into karat_tx_probe (id) values (1), (2), (3), (4)",
    ] {
        karat_db::execute_conn(&mut ddl, sql, &[]).await.unwrap();
    }
    let outcome = tokio::spawn(body(site.clone())).await;
    let dropped =
        karat_db::execute_conn(&mut ddl, "drop table if exists karat_tx_probe", &[]).await;
    if let Err(e) = outcome {
        std::panic::resume_unwind(e.into_panic());
    }
    dropped.unwrap();
}

async fn set(tx: &mut Tx, id: i64, n: i64) -> Result<u64, FrappeError> {
    Ok(karat_db::execute(
        tx,
        "update karat_tx_probe set n = ? where id = ?",
        &[Value::Int(n), Value::Int(id)],
    )
    .await?)
}

/// Committed `n` of rows 1-4, through another transaction.
async fn committed(site: &Site) -> Vec<i64> {
    let mut other = Tx::new(site.pool.clone());
    let rows = karat_db::sql(&mut other, "select n from karat_tx_probe order by id", &[])
        .await
        .unwrap();
    other.rollback_and_chain().await.unwrap();
    rows.iter().map(|r| r["n"].as_i64().unwrap()).collect()
}

/// The snapshot of `tx` is already open and row 2 is written in it, then another transaction changes row 1 and commits.
async fn conflicted(site: &Site, other_n: i64) -> Tx {
    let mut tx = Tx::new(site.pool.clone());
    karat_db::sql(&mut tx, "select n from karat_tx_probe", &[])
        .await
        .unwrap();
    set(&mut tx, 2, 22).await.unwrap();
    let mut other = Tx::new(site.pool.clone());
    set(&mut other, 1, other_n).await.unwrap();
    other.commit_and_chain().await.unwrap();
    tx
}

/// `execute`, `sql`, and Query Report SQL all close the transaction (`sql_table`: unit test in `src/decode.rs`).
#[tokio::test]
async fn writes_after_swallowed_1020_are_also_rolled_back() {
    with_probe(|site| async move {
        for (round, helper) in ["execute", "sql", "report"].into_iter().enumerate() {
            let other_n = round as i64 + 1;
            let mut tx = conflicted(&site, other_n).await;
            tx.value_cache_mut().insert("k".into(), 1_i64);
            tx.after_commit(AfterCommit::Invalidate(Invalidate::UserCache(None)));
            assert!(tx.has_writes());
            let lock = "select n from karat_tx_probe where id = 1 for update";
            let err: FrappeError = match helper {
                "execute" => set(&mut tx, 1, 11).await.unwrap_err(),
                "sql" => karat_db::sql(&mut tx, lock, &[]).await.unwrap_err().into(),
                _ => report_sql::run(&mut tx, lock, &[], LIMIT)
                    .await
                    .unwrap_err()
                    .into(),
            };
            assert_eq!(err.exc, ExcType::QueryDeadlockError, "{helper}: {err}");
            assert!(!tx.in_transaction(), "{helper}");
            assert!(!tx.has_writes(), "{helper}");
            assert!(tx.value_cache().is_empty(), "{helper}");
            // The queue waits for the next commit or rollback, as upstream.
            assert_eq!(tx.after_commit_queue().pending_len(), 1, "{helper}");

            set(&mut tx, 3, 33).await.unwrap();
            assert!(tx.in_transaction() && tx.has_writes(), "{helper}");
            tx.rollback_and_chain().await.unwrap();
            assert_eq!(tx.after_commit_queue().pending_len(), 0, "{helper}");
            assert_eq!(committed(&site).await, [other_n, 0, 0, 0], "{helper}");
        }
    })
    .await;
}

#[tokio::test]
async fn writes_after_1020_join_next_commit() {
    with_probe(|site| async move {
        let mut tx = conflicted(&site, 5).await;
        tx.start_recording();
        assert!(set(&mut tx, 1, 11).await.is_err());
        // The new transaction reads the last committed value, so the row that conflicted can be written.
        set(&mut tx, 1, 12).await.unwrap();
        set(&mut tx, 4, 44).await.unwrap();
        tx.commit_and_chain().await.unwrap();
        let kinds: Vec<&str> = tx
            .stop_recording()
            .iter()
            .map(|e| match e {
                TxEvent::Begin => "begin",
                TxEvent::Statement { .. } => "statement",
                TxEvent::Detached { .. } => "detached",
                TxEvent::Commit => "commit",
                TxEvent::Rollback => "rollback",
            })
            .collect();
        assert_eq!(
            kinds,
            [
                "statement",
                "rollback",
                "begin",
                "statement",
                "statement",
                "commit"
            ]
        );
        // The write before the error (row 2) was already cancelled by the server.
        assert_eq!(committed(&site).await, [12, 0, 0, 44]);
    })
    .await;
}

#[tokio::test]
async fn deadlock_closes_only_victim_transaction() {
    with_probe(|site| async move {
        let mut a = Tx::new(site.pool.clone());
        let mut b = Tx::new(site.pool.clone());
        set(&mut a, 1, 1).await.unwrap();
        set(&mut b, 2, 2).await.unwrap();
        // A waits for row 2, held by B; B asks for row 1, held by A: InnoDB picks one victim.
        let (ra, rb) = tokio::join!(set(&mut a, 2, 1), set(&mut b, 1, 2));
        let (victim, winner, err, n) = match (ra, rb) {
            (Err(e), Ok(_)) => (&mut a, &mut b, e, 2),
            (Ok(_), Err(e)) => (&mut b, &mut a, e, 1),
            other => panic!("not exactly one victim: {other:?}"),
        };
        assert_eq!(err.exc, ExcType::QueryDeadlockError, "{err}");
        assert!(!victim.in_transaction() && winner.in_transaction());
        winner.commit_and_chain().await.unwrap();
        set(victim, 3, 33).await.unwrap();
        victim.rollback_and_chain().await.unwrap();
        assert_eq!(committed(&site).await, [n, n, 0, 0]);
    })
    .await;
}

/// 1205 (`innodb_rollback_on_timeout` off) only cancels its own statement, so earlier writes stay.
#[tokio::test]
async fn lock_wait_timeout_does_not_close_transaction() {
    with_probe(|site| async move {
        let mut holder = Tx::new(site.pool.clone());
        set(&mut holder, 1, 1).await.unwrap();
        let mut tx = Tx::new(site.pool.clone());
        let timeout = |n: i64| format!("set session innodb_lock_wait_timeout = {n}");
        let before = karat_db::sql(&mut tx, "select @@innodb_lock_wait_timeout as n", &[])
            .await
            .unwrap()[0]["n"]
            .as_i64()
            .unwrap();
        karat_db::execute(&mut tx, &timeout(1), &[]).await.unwrap();
        set(&mut tx, 2, 22).await.unwrap();
        let err = set(&mut tx, 1, 11).await.unwrap_err();
        assert_eq!(err.exc, ExcType::QueryTimeoutError, "{err}");
        assert!(tx.in_transaction() && tx.has_writes());
        karat_db::execute(&mut tx, &timeout(before), &[])
            .await
            .unwrap();
        tx.commit_and_chain().await.unwrap();
        holder.rollback_and_chain().await.unwrap();
        assert_eq!(committed(&site).await, [0, 22, 0, 0]);
    })
    .await;
}

/// `connection_id()` and the session `max_statement_time` of this transaction.
async fn session(tx: &mut Tx) -> (Value, Value) {
    let sql =
        "select cast(connection_id() as signed) as id, cast(@@max_statement_time as double) as t";
    let rows = karat_db::sql(tx, sql, &[]).await.unwrap();
    (rows[0]["id"].clone(), rows[0]["t"].clone())
}

/// A connection that the transaction released before its time limit was restored is not used again; one whose limit was
/// restored is used again, unless it ran report SQL.
#[tokio::test]
async fn statement_time_limit_not_carried_to_other_transactions() {
    with_probe(|site| async move {
        // Pool of one connection: the next transaction uses it again as long as it is not closed.
        let sites = PathBuf::from(std::env::var("KARAT_TEST_SITES").unwrap());
        let one = karat_db::Sites::with_max_connections(sites, 1)
            .get("karat.localhost")
            .await
            .unwrap();
        let mut tx = Tx::new(one.pool.clone());
        let first = session(&mut tx).await;
        let second = Duration::from_secs(1);
        let limit = StatementLimit::set(&mut tx, second).await.unwrap();
        assert_eq!(session(&mut tx).await, (first.0.clone(), Value::Float(1.0)));
        limit.restore(&mut tx).await.unwrap();
        tx.rollback_and_chain().await.unwrap();
        assert_eq!(session(&mut tx).await, first);

        karat_db::sql(&mut tx, "select n from karat_tx_probe", &[])
            .await
            .unwrap();
        let limit = StatementLimit::set(&mut tx, second).await.unwrap();
        let mut other = Tx::new(site.pool.clone());
        set(&mut other, 1, 7).await.unwrap();
        other.commit_and_chain().await.unwrap();
        let err = set(&mut tx, 1, 11).await.unwrap_err();
        assert_eq!(err.exc, ExcType::QueryDeadlockError, "{err}");
        limit.restore(&mut tx).await.unwrap();
        assert!(!tx.in_transaction());
        let conflicted = session(&mut tx).await;
        assert_ne!(conflicted.0, first.0);
        assert_eq!(conflicted.1, first.1);

        // A new transaction is already open on another connection when the limit is restored.
        let limit = StatementLimit::set(&mut tx, second).await.unwrap();
        tx.commit_and_chain().await.unwrap();
        let committed = session(&mut tx).await;
        limit.restore(&mut tx).await.unwrap();
        assert_ne!(committed.0, conflicted.0);
        assert_eq!(session(&mut tx).await, (committed.0.clone(), first.1));

        let limit = StatementLimit::set(&mut tx, second).await.unwrap();
        report_sql::run(&mut tx, "select 1", &[], None)
            .await
            .unwrap();
        limit.restore(&mut tx).await.unwrap();
        assert_eq!(session(&mut tx).await.0, committed.0);
        tx.rollback_and_chain().await.unwrap();
        assert_ne!(session(&mut tx).await.0, committed.0);
        tx.rollback_and_chain().await.unwrap();
    })
    .await;
}
