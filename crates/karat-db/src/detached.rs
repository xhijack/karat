//! Reads configuration outside the request transaction (M3-D5, FR-DOC-8).
//!
//! Upstream takes hooks, `installed_apps`, defaults, roles, user permissions, the Document Naming Rule map,
//! `masked_fields`, and meta from the Redis cache, so the request transaction has no consistent read (InnoDB snapshot)
//! yet when `getseries` locks `tabSeries ... FOR UPDATE`. If Karat read that data through `ctx.db`, the snapshot would
//! be created earlier and parallel inserts into the same series would answer 1020 (gaps V7). Cache misses for it are
//! read here: a detached pool connection in autocommit (each SELECT is its own transaction, no snapshot is left
//! behind), returned to the pool right away. The isolation level of the request transaction is not changed.
//!
//! The detached pool is separate from `site.pool`: one request holds at most one transaction connection (RF2-1), so a
//! detached read in the middle of a transaction must not wait for a second connection from the same pool (it could
//! deadlock if every connection is held by a request that is also waiting). A detached connection is only used briefly
//! and never waits for a resource of another pool.
//!
//! What can still hold it up is the metadata lock. A queued ALTER holds back every new read of its table; if that ALTER
//! waits for the same request transaction, the request waits for itself and MariaDB does not see it. That is why the
//! meta loader does not read document tables here (K-M6-98). Other readers (`tabUser`, `tabUser Group`, `tabHas Role`,
//! `tabUser Permission`, `tabDefaultValue`, `tabDocument Naming Rule`) can still be hit if the schema of that table is
//! changed while the request transaction holds it and its cache is empty. The read then fails with 1205 after
//! [`LOCK_WAIT_TIMEOUT`], the request transaction is rolled back, and the ALTER continues (K-M6-100).

use crate::sites::{lock_wait_timeout, pool_options};
use crate::{Result, Row, build, decode_row, detached_query};
use karat_core::{Site, Tx, Value, db_pool};
use sqlx::pool::PoolConnection;
use sqlx::{Executor, MySql, MySqlPool};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

/// Size of the detached pool per site per process.
pub const MAX_CONNECTIONS: u32 = 4;

/// `lock_wait_timeout` of detached connections if the process does not set its own
/// ([`crate::Sites::set_lock_wait_timeout`]). The MariaDB default is 86,400 seconds.
pub const LOCK_WAIT_TIMEOUT: Duration = Duration::from_secs(50);

/// Wait limit when MariaDB refuses a detached connection ([`db_pool::with_room`]). Shorter than that of a transaction:
/// the request often holds a transaction connection meanwhile, and if such requests fill the server's limit, they wait
/// for each other until one gives up.
pub const REFUSED_WAIT: Duration = Duration::from_secs(5);

/// Holder of the detached pool in `site.ext` (created once per [`Site`]).
#[derive(Default)]
struct DetachedPool(OnceLock<Arc<MySqlPool>>);

/// The detached pool of this site: the connection options of `site.pool` (session like mysqlclient,
/// `sites.rs:connect_options`), the server's default autocommit, at most [`MAX_CONNECTIONS`] connections, opened
/// lazily, with the same `lock_wait_timeout` or [`LOCK_WAIT_TIMEOUT`].
pub fn pool(site: &Site) -> MySqlPool {
    let holder = site.ext.get_or_default::<DetachedPool>();
    let pool = holder.0.get_or_init(|| {
        let opts = (*site.pool.connect_options()).clone();
        let timeout = lock_wait_timeout(site).unwrap_or(LOCK_WAIT_TIMEOUT);
        db_pool::share(pool_options(MAX_CONNECTIONS, Some(timeout)).connect_lazy_with(opts))
    });
    (**pool).clone()
}

/// A connection of the detached [`pool`], also if MariaDB refuses to open one at first.
pub async fn acquire(site: &Site) -> Result<PoolConnection<MySql>> {
    let pool = pool(site);
    // Boxed: configuration reads run inside document hooks, whose futures lie on one stack.
    Ok(Box::pin(db_pool::with_room(&pool, REFUSED_WAIT, || pool.acquire())).await?)
}

/// End `connection` ([`karat_core::tx::HeldConnection`]) and the query that runs on it. MariaDB rolls its transaction back.
/// An account may do this to its own connections without a privilege.
pub async fn kill(site: &Site, connection: u64) -> Result<()> {
    let mut conn = acquire(site).await?;
    let sql = sqlx::AssertSqlSafe(format!("KILL {connection}"));
    conn.execute(sqlx::raw_sql(sql)).await?;
    Ok(())
}

/// Configuration SELECT through the detached pool (outside the request transaction). `tx` is only for the statement
/// recorder ([`karat_core::tx::TxEvent::Detached`]); its connection is not used and its transaction is not opened.
pub async fn sql(site: &Site, tx: &mut Tx, query: &str, params: &[Value]) -> Result<Vec<Row>> {
    let q = build(query, params)?;
    let mut conn = acquire(site).await?;
    let started = Instant::now();
    let rows = q.fetch_all(&mut *conn).await;
    drop(conn);
    detached_query(query, started);
    tx.record_detached(query);
    rows?.iter().map(decode_row).collect()
}
