//! [`karat_core::limits::QUERY_PARTS`] against a real MariaDB (K-M6-36): that number is the largest parameter count of
//! one prepared statement, and Karat rejects a query above it before sending it.
//!
//! ```text
//! KARAT_TEST_SITES=$PWD/var/sites-<db> cargo test -p karat-db --test limits_db
//! ```
//!
//! Read only. Without `KARAT_TEST_SITES` the tests are skipped.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::limits::QUERY_PARTS;
use karat_core::{ExcType, FrappeError, Tx, Value};
use std::path::PathBuf;

const SITE: &str = "karat.localhost";

async fn tx() -> Option<Tx> {
    let sites = std::env::var("KARAT_TEST_SITES").ok()?;
    let sites = karat_db::Sites::new(PathBuf::from(sites));
    let site = sites.get(SITE).await.unwrap();
    Some(Tx::new(site.pool.clone()))
}

fn query(n: usize) -> String {
    format!(
        "select `name` from `tabDocType` where `name` in ({})",
        vec!["?"; n].join(",")
    )
}

#[tokio::test]
async fn maximum_parameters_in_one_statement() {
    let Some(mut tx) = tx().await else {
        return;
    };
    let values = |n: usize| vec![Value::from("User"); n];
    let rows = karat_db::sql(&mut tx, &query(QUERY_PARTS), &values(QUERY_PARTS))
        .await
        .unwrap();
    assert_eq!(rows.len(), 1);

    // One more: MariaDB itself rejects it (1390) if it is sent, so no valid query is lost.
    let sql = query(QUERY_PARTS + 1);
    let mut q = sqlx::query(sqlx::AssertSqlSafe(sql.clone()));
    for _ in 0..=QUERY_PARTS {
        q = q.bind("User");
    }
    let e = q.fetch_all(tx.conn().await.unwrap()).await.unwrap_err();
    let sqlx::Error::Database(e) = e else {
        panic!("{e}")
    };
    let e = e.downcast_ref::<sqlx::mysql::MySqlDatabaseError>();
    assert_eq!(e.number(), 1390, "{e}");

    let e = karat_db::sql(&mut tx, &sql, &values(QUERY_PARTS + 1))
        .await
        .unwrap_err();
    let e = FrappeError::from(e);
    assert_eq!(e.exc, ExcType::ValidationError);
    assert_eq!(e.http_status_code(), 417);
    tx.rollback_and_chain().await.unwrap();
}
