//! Query Report SQL (`karat_db::report_sql`): the statement time limit (DEV-67), session state that does not carry over
//! to another request (V4), and cell types. Needs `KARAT_TEST_SITES` (see `query_db.rs`); skipped without it. Writes no
//! tables.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::{ExcType, FrappeError, Site, Tx, Value};
use karat_db::report_sql::{self, ReportTable};
use serde_json::json;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Site with a pool of one connection, so the next transaction certainly uses the same connection unless it is closed.
async fn site() -> Option<Arc<Site>> {
    let Ok(sites) = std::env::var("KARAT_TEST_SITES") else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return None;
    };
    let sites = karat_db::Sites::with_max_connections(PathBuf::from(sites), 1);
    Some(sites.get("karat.localhost").await.unwrap())
}

async fn report(
    tx: &mut Tx,
    sql: &str,
    limit: Option<Duration>,
) -> Result<ReportTable, FrappeError> {
    report_sql::run(tx, sql, &[], limit)
        .await
        .map_err(FrappeError::from)
}

async fn scalar(tx: &mut Tx, expr: &str) -> Value {
    let rows = karat_db::sql(tx, &format!("select {expr} as v"), &[])
        .await
        .unwrap();
    rows[0].get("v").cloned().unwrap()
}

const LIMIT: Option<Duration> = Some(Duration::from_millis(400));

/// Without a helpful index: tens of seconds if it is not stopped.
const HEAVY: &str = "select count(*) from `tabDocField` a join `tabDocField` b join `tabDocField` c \
     where a.idx + b.idx * c.idx = -1";

#[tokio::test]
async fn time_limit_stops_statement_then_is_restored() {
    let Some(site) = site().await else { return };
    let mut tx = Tx::new(site.pool.clone());
    karat_db::execute(&mut tx, "set session max_statement_time = 77.5", &[])
        .await
        .unwrap();
    for sql in ["select sleep(20)", HEAVY] {
        let started = Instant::now();
        let err = report(&mut tx, sql, LIMIT).await.unwrap_err();
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "{sql}: {:?}",
            started.elapsed()
        );
        assert_eq!(err.exc, ExcType::OperationalError, "{sql}: {}", err.message);
        assert!(err.message.starts_with("(1969, "), "{sql}: {}", err.message);
        // The rest of the request on the same connection: the old limit, and ordinary statements work.
        assert_eq!(
            scalar(&mut tx, "cast(@@max_statement_time as double)").await,
            Value::Float(77.5)
        );
        assert_eq!(scalar(&mut tx, "sleep(0.6)").await, Value::Int(0));
    }
    // Other errors restore the limit too.
    let err = report(&mut tx, "select tidak_ada", LIMIT)
        .await
        .unwrap_err();
    assert!(err.message.starts_with("(1054, "), "{}", err.message);
    assert_eq!(
        scalar(&mut tx, "cast(@@max_statement_time as double)").await,
        Value::Float(77.5)
    );
    let ok = report(&mut tx, "select 1 as a", LIMIT).await.unwrap();
    assert_eq!(ok.rows, [[Value::Int(1)]]);
    assert_eq!(
        scalar(&mut tx, "cast(@@max_statement_time as double)").await,
        Value::Float(77.5)
    );
    tx.rollback_and_chain().await.unwrap();
}

#[tokio::test]
async fn no_limit_follows_session() {
    let Some(site) = site().await else { return };
    let mut tx = Tx::new(site.pool.clone());
    karat_db::execute(&mut tx, "set session max_statement_time = 77", &[])
        .await
        .unwrap();
    let sql = "select cast(@@max_statement_time as double)";
    for (limit, seconds) in [(None, 77.0), (LIMIT, 0.4), (None, 77.0)] {
        let out = report(&mut tx, sql, limit).await.unwrap();
        assert_eq!(out.rows, [[Value::Float(seconds)]], "{limit:?}");
    }
    tx.rollback_and_chain().await.unwrap();
}

#[tokio::test]
async fn session_state_not_carried_to_next_transaction() {
    let Some(site) = site().await else { return };
    let id = "cast(connection_id() as signed)";
    // Comparison: without report SQL the connection is reused.
    let mut tx = Tx::new(site.pool.clone());
    let first = scalar(&mut tx, id).await;
    tx.commit_and_chain().await.unwrap();
    drop(tx);
    let mut tx = Tx::new(site.pool.clone());
    assert_eq!(scalar(&mut tx, id).await, first);

    let sql = "select get_lock('karat_uji_m6s13', 0), @rahasia := 'x'";
    let out = report(&mut tx, sql, LIMIT).await.unwrap();
    assert_eq!(out.rows, [[Value::Int(1), Value::from("x")]]);
    assert_eq!(scalar(&mut tx, "@rahasia").await, Value::from("x"));
    tx.commit_and_chain().await.unwrap();
    drop(tx);

    let mut tx = Tx::new(site.pool.clone());
    assert_ne!(scalar(&mut tx, id).await, first);
    assert_eq!(scalar(&mut tx, "@rahasia").await, Value::Null);
    assert_eq!(
        scalar(&mut tx, "is_free_lock('karat_uji_m6s13')").await,
        Value::Int(1)
    );

    // Also after an error.
    let second = scalar(&mut tx, id).await;
    report(&mut tx, "select tidak_ada", LIMIT)
        .await
        .unwrap_err();
    tx.rollback_and_chain().await.unwrap();
    drop(tx);
    let mut tx = Tx::new(site.pool.clone());
    assert_ne!(scalar(&mut tx, id).await, second);
}

#[tokio::test]
async fn cell_types_and_column_names() {
    let Some(site) = site().await else { return };
    let mut tx = Tx::new(site.pool.clone());
    let table = report(
        &mut tx,
        "select cast(18446744073709551615 as unsigned) as a, cast(7 as unsigned) as b, true as c, 1.50 as d, \
         cast(1.1 as float) as e, x'4142' as f, b'101' as g, 'teks' collate utf8mb4_bin as h, null as i, \
         max(`check_enabled`) as j, '' as k from (select cast(1 as signed) as check_enabled) t",
        None,
    )
    .await
    .unwrap();
    assert_eq!(
        table.columns.unwrap(),
        ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k"]
    );
    let cells: Vec<_> = table.rows[0].iter().map(Value::to_json).collect();
    assert_eq!(
        json!(cells),
        json!([
            18_446_744_073_709_551_615_u64,
            7,
            1,
            1.5,
            1.1,
            [65, 66],
            [5],
            "teks",
            null,
            1,
            ""
        ])
    );
    // No rows: the column names are still there.
    let empty = report(
        &mut tx,
        "select name, 1 as satu from `tabUser` where 1 = 0",
        None,
    )
    .await
    .unwrap();
    assert_eq!(empty.columns.unwrap(), ["name", "satu"]);
    assert!(empty.rows.is_empty());
    tx.rollback_and_chain().await.unwrap();
}
