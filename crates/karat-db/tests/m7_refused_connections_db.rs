//! MariaDB refuses new connections because a limit is reached (NFR-8, K-M7-2, `karat_core::db_pool`).
//!
//! The limit is `MAX_USER_CONNECTIONS` of an account made for the test, so the server and its other users are not
//! touched. `scripts/nfr8.sh` tests the limit of the server itself. Needs `KARAT_TEST_SITES` (site `karat.localhost`)
//! and `KARAT_TEST_DB_ROOT_PASSWORD`; without both the tests are skipped.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::{Site, Tx, Value};
use karat_db::Sites;
use sqlx::mysql::MySqlConnectOptions;
use sqlx::{AssertSqlSafe, ConnectOptions, Executor};
use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Connections that the account of one test may have.
const LIMIT: usize = 3;

struct Pair {
    a: Arc<Site>,
    b: Arc<Site>,
}

/// Run `body` with two sites that share one DB account with [`LIMIT`] connections. The account and the sites folder are
/// removed afterwards, also if `body` panics.
async fn with_sites<F, Fut>(tag: &str, body: F)
where
    F: FnOnce(Pair) -> Fut,
    Fut: Future<Output = ()> + Send + 'static,
{
    let (Some(sites), Ok(root)) = (
        std::env::var_os("KARAT_TEST_SITES"),
        std::env::var("KARAT_TEST_DB_ROOT_PASSWORD"),
    ) else {
        eprintln!("KARAT_TEST_SITES/KARAT_TEST_DB_ROOT_PASSWORD is not set, skipped");
        return;
    };
    let sites = PathBuf::from(sites);
    let config = karat_core::config::site_config(&sites, Some("karat.localhost")).unwrap();
    let db = config.db_name().unwrap();
    let account = format!("karat_m7_{}_{tag}", db.trim_start_matches("karat_"));
    let mut admin = MySqlConnectOptions::new()
        .host(config.db_host())
        .port(config.db_port())
        .username("root")
        .password(&root)
        .connect()
        .await
        .unwrap();
    for sql in [
        format!(
            "create or replace user '{account}'@'%' identified by 'x' with max_user_connections {LIMIT}"
        ),
        format!("grant select on `{db}`.* to '{account}'@'%'"),
    ] {
        admin
            .execute(sqlx::raw_sql(AssertSqlSafe(sql)))
            .await
            .unwrap();
    }

    let dir = std::env::temp_dir().join(format!("karat-m7-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for site in ["a.localhost", "b.localhost"] {
        std::fs::create_dir_all(dir.join(site)).unwrap();
        let config = serde_json::json!({
            "db_host": config.db_host(), "db_port": config.db_port(),
            "db_name": db, "db_user": account, "db_password": "x",
        });
        std::fs::write(dir.join(site).join("site_config.json"), config.to_string()).unwrap();
    }
    std::fs::write(
        dir.join("common_site_config.json"),
        r#"{"redis_cache": "redis://127.0.0.1:1"}"#,
    )
    .unwrap();
    let sites = Sites::new(&dir);
    let pair = Pair {
        a: sites.get("a.localhost").await.unwrap(),
        b: sites.get("b.localhost").await.unwrap(),
    };
    let outcome = tokio::spawn(body(pair)).await;
    drop(sites);
    let _ = std::fs::remove_dir_all(&dir);
    admin
        .execute(sqlx::raw_sql(AssertSqlSafe(format!(
            "drop user '{account}'@'%'"
        ))))
        .await
        .unwrap();
    if let Err(e) = outcome {
        std::panic::resume_unwind(e.into_panic());
    }
}

/// `n` transactions of `site`, all open at the same time.
async fn open(site: &Site, n: usize) -> Vec<Tx> {
    let mut all = Vec::new();
    for _ in 0..n {
        let mut tx = Tx::new(site.pool.clone());
        one(&mut tx).await.unwrap();
        all.push(tx);
    }
    all
}

async fn one(tx: &mut Tx) -> karat_db::Result<()> {
    karat_db::sql(tx, "select 1", &[]).await.map(drop)
}

/// Fill the limit with idle connections of `site`.
async fn leave_idle(site: &Site) {
    for mut tx in open(site, LIMIT).await {
        tx.rollback_and_chain().await.unwrap();
    }
    // A connection goes back to its pool in a task of its own.
    while site.pool.num_idle() < LIMIT {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

#[tokio::test]
async fn idle_connections_of_another_site_make_room() {
    with_sites("idle", |Pair { a, b }| async move {
        leave_idle(&a).await;
        let mut tx = Tx::new(b.pool.clone());
        one(&mut tx).await.unwrap();
        // The request transaction stays open while configuration is read next to it.
        karat_db::detached::sql(&b, &mut tx, "select 1", &[])
            .await
            .unwrap();
        assert!(a.pool.num_idle() < LIMIT);
        one(&mut tx).await.unwrap();
    })
    .await;
}

/// A site that asks for more connections than it can get uses the ones that it has.
#[tokio::test]
async fn requests_take_turns_on_the_connections_of_their_site() {
    with_sites("turns", |Pair { a, .. }| async move {
        let tasks: Vec<_> = (0..12)
            .map(|_| {
                let pool = a.pool.clone();
                tokio::spawn(async move {
                    for _ in 0..3 {
                        let mut tx = Tx::new(pool.clone());
                        karat_db::sql(&mut tx, "select sleep(0.02)", &[]).await?;
                        tx.commit_and_chain().await?;
                    }
                    Ok::<_, karat_db::DbError>(())
                })
            })
            .collect();
        for task in tasks {
            task.await.unwrap().unwrap();
        }
    })
    .await;
}

/// The refusal itself is the error when nothing becomes free, and it does not take a connection with it.
#[tokio::test]
async fn refusal_is_returned_after_the_wait_limit() {
    with_sites("wait", |Pair { a, b }| async move {
        let mut held = open(&a, LIMIT).await;
        let mut tx = Tx::new(b.pool.clone());
        let started = Instant::now();
        let refused = karat_db::detached::sql(&b, &mut tx, "select ?", &[Value::Int(1)]).await;
        let waited = started.elapsed();
        let refused = refused.unwrap_err().to_string();
        assert!(refused.contains("max_user_connections"), "{refused}");
        let limit = karat_db::detached::REFUSED_WAIT;
        assert!(
            waited + Duration::from_millis(100) > limit && waited < limit * 2,
            "{waited:?}"
        );

        // A transaction waits longer, and goes on as soon as one of the others ends.
        let waiting = tokio::spawn(async move {
            one(&mut tx).await?;
            Ok::<_, karat_db::DbError>(tx)
        });
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(!waiting.is_finished());
        held.pop().unwrap().rollback_and_chain().await.unwrap();
        waiting.await.unwrap().unwrap();
    })
    .await;
}
