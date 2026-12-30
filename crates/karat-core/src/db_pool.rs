//! What to do when MariaDB refuses a new connection because a limit is reached (NFR-8, K-M7-2).
//!
//! Frappe opens one connection per request or job and closes it at the end (`database/database.py:Database.connect`,
//! `__init__.py:destroy`, called by `app.py:application` and `utils/background_jobs.py:execute_job`), so it holds no
//! idle connections, and a refused connection becomes a 500 right away. Karat keeps a pool per site. With many sites
//! the idle connections of all pools together can fill `max_connections`, and sqlx passes the refusal on to the request
//! even if that request's own pool has connections that are about to be free. So here:
//!
//! - a pool closes connections that were idle for [`IDLE_TIMEOUT`], which also makes room for other processes;
//! - [`with_room`] answers a refusal by closing an idle connection of another pool of this process ([`share`]) and
//!   trying again, until its wait limit has passed. Every try takes a free connection of the own pool first.

use sqlx::MySqlPool;
use sqlx::mysql::{MySqlConnectOptions, MySqlDatabaseError};
use std::future::Future;
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::{Duration, Instant};

/// Idle time after which a pool closes a connection. sqlx looks once per this time, so a connection is gone after at
/// most about twice as long. That is shorter than the wait limit of a request transaction: a process that finds the
/// server full of idle connections of another Karat process gets one in time.
pub const IDLE_TIMEOUT: Duration = Duration::from_secs(10);

/// Pause before the first new try, doubled up to [`MAX_PAUSE`]. The server needs a moment to end a closed connection.
const FIRST_PAUSE: Duration = Duration::from_millis(1);
const MAX_PAUSE: Duration = Duration::from_millis(50);

/// Shortest time between two log lines about refusals.
const LOG_EVERY: Duration = Duration::from_secs(60);

/// Pools of this process that give up idle connections. Weak: the registry does not keep a pool open.
static SHARED: Mutex<Vec<Weak<MySqlPool>>> = Mutex::new(Vec::new());

/// Let [`with_room`] close idle connections of `pool` for another pool, for as long as the result is held.
pub fn share(pool: MySqlPool) -> Arc<MySqlPool> {
    let pool = Arc::new(pool);
    let mut shared = SHARED.lock().unwrap_or_else(PoisonError::into_inner);
    shared.retain(|p| p.strong_count() > 0);
    shared.push(Arc::downgrade(&pool));
    pool
}

/// Whose limit refused the connection.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Limit {
    Server,
    User,
}

fn limit_reached(err: &sqlx::Error) -> Option<Limit> {
    let sqlx::Error::Database(db) = err else {
        return None;
    };
    let e = db.try_downcast_ref::<MySqlDatabaseError>()?;
    match e.number() {
        1040 => Some(Limit::Server), // ER_CON_COUNT_ERROR, `max_connections`
        1203 => Some(Limit::User), // ER_TOO_MANY_USER_CONNECTIONS, the global `max_user_connections`
        // ER_USER_LIMIT_REACHED: `MAX_USER_CONNECTIONS` of the account, but also its limits per hour, which do not pass
        // by waiting.
        1226 if e.message().contains("max_user_connections") => Some(Limit::User),
        _ => None,
    }
}

/// Run `open`, which takes a connection from `pool`, again while MariaDB refuses to open one. The refusal is returned
/// once `wait` has passed. Other errors are returned as they are.
pub async fn with_room<T, F>(
    pool: &MySqlPool,
    wait: Duration,
    open: impl Fn() -> F,
) -> Result<T, sqlx::Error>
where
    F: Future<Output = Result<T, sqlx::Error>>,
{
    let started = Instant::now();
    let mut pause = FIRST_PAUSE;
    loop {
        let refused = match open().await {
            Err(e) => e,
            done => return done,
        };
        let Some(limit) = limit_reached(&refused) else {
            return Err(refused);
        };
        log_refusal(&refused);
        if started.elapsed() + pause > wait {
            return Err(refused);
        }
        close_idle(pool, limit).await;
        tokio::time::sleep(pause).await;
        pause = (pause * 2).min(MAX_PAUSE);
    }
}

/// Close one idle connection that counts for `limit`, from the pool that has the most of them. Not when `pool` itself
/// has one by now: the next try takes it.
async fn close_idle(pool: &MySqlPool, limit: Limit) {
    if pool.num_idle() > 0 {
        return;
    }
    let own = pool.connect_options();
    let idle = {
        let shared = SHARED.lock().unwrap_or_else(PoisonError::into_inner);
        shared
            .iter()
            .filter_map(Weak::upgrade)
            .filter(|p| p.num_idle() > 0 && counts_for(limit, &own, &p.connect_options()))
            .max_by_key(|p| p.num_idle())
            .and_then(|p| p.try_acquire())
    };
    if let Some(conn) = idle
        && let Err(e) = conn.close().await
    {
        tracing::debug!(error = %e, "failed to close an idle DB connection");
    }
}

/// The connections of `other` count for the same limit as those of `own`.
fn counts_for(limit: Limit, own: &MySqlConnectOptions, other: &MySqlConnectOptions) -> bool {
    let server = match (own.get_socket(), other.get_socket()) {
        (None, None) => own.get_host() == other.get_host() && own.get_port() == other.get_port(),
        (a, b) => a == b,
    };
    server && (limit == Limit::Server || own.get_username() == other.get_username())
}

/// One line per [`LOG_EVERY`]: under load every request can meet the limit.
fn log_refusal(refused: &sqlx::Error) {
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(PoisonError::into_inner);
    if last.is_some_and(|at| at.elapsed() < LOG_EVERY) {
        return;
    }
    *last = Some(Instant::now());
    drop(last);
    tracing::warn!(
        error = %refused,
        "MariaDB refuses new connections: closing idle ones and waiting. Raise its connection limit or lower --db-max-connections"
    );
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn opts() -> MySqlConnectOptions {
        MySqlConnectOptions::new().host("db").username("_a")
    }

    #[test]
    fn connections_that_count_for_a_limit() {
        let counts = |limit, other: MySqlConnectOptions| counts_for(limit, &opts(), &other);
        assert!(counts(Limit::Server, opts().username("_b")));
        assert!(!counts(Limit::User, opts().username("_b")));
        assert!(counts(Limit::User, opts()));
        for other in [opts().host("db2"), opts().port(3307), opts().socket("/s")] {
            assert!(!counts(Limit::Server, other));
        }
        // With a socket, host and port are not used.
        let a = opts().socket("/s");
        assert!(counts_for(Limit::Server, &a, &a.clone().host("db2")));
        assert!(!counts_for(Limit::Server, &a, &opts().socket("/s2")));
    }

    #[tokio::test]
    async fn other_errors_are_not_tried_again() {
        let pool = sqlx::mysql::MySqlPoolOptions::new().connect_lazy_with(opts());
        let tries = std::sync::atomic::AtomicU32::new(0);
        let out: Result<(), _> = with_room(&pool, Duration::from_secs(5), || {
            tries.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            async { Err(sqlx::Error::PoolTimedOut) }
        })
        .await;
        assert!(matches!(out, Err(sqlx::Error::PoolTimedOut)));
        assert_eq!(tries.into_inner(), 1);
    }

    #[tokio::test]
    async fn registry_drops_pools_that_are_gone() {
        let pool = || sqlx::mysql::MySqlPoolOptions::new().connect_lazy_with(opts());
        let kept = share(pool());
        let gone = Arc::downgrade(&share(pool()));
        let _next = share(pool());
        let shared = SHARED.lock().unwrap();
        assert!(!shared.iter().any(|p| p.ptr_eq(&gone)));
        assert!(shared.iter().any(|p| p.ptr_eq(&Arc::downgrade(&kept))));
    }
}
