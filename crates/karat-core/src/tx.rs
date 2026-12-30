//! One transaction per request (FR-SITE-3, D-13), opened lazily at the first query.
//!
//! Upstream (`database/database.py`, mysqlclient `autocommit=False`) starts an implicit InnoDB transaction at the first
//! query, and then `sync_database` in `app.py` closes it with `COMMIT AND CHAIN` or `ROLLBACK AND CHAIN`. Here the sqlx
//! transaction is opened at the first [`Tx::conn`]; `commit`/`rollback` closes it and the next query opens a new
//! transaction (equivalent to the effect of `AND CHAIN`, because the InnoDB snapshot is only created at the first
//! read). [`Tx::commit_and_chain`] is used at the points where upstream commits in the middle of a request (CSRF in
//! `/desk`, `Session.update`, gaps G8).
//!
//! `Tx` also counts queries for the NFR-4 span and logs queries above 200 ms.
//!
//! Since M2 (stage S7, FR-DB-6/7) `Tx` holds `Database.value_cache` (a value cache per transaction that is cleared
//! on commit, rollback, and rollback to a savepoint) and savepoints (`Database.savepoint`, `rollback(save_point=)`,
//! `release_savepoint`).
//!
//! Since M3 (stage S1) `Tx` also holds the after-commit queue ([`crate::after_commit`], M3-D4) and the statement
//! recorder for tests ([`TxEvent`], M3-D5, gaps G2), which does not allocate while it is off.
//!
//! Since M5 (stage S21, S-HTTP-05, FR-CLI-10) `Tx` has a read-only mode ([`Tx::set_read_only`]) for maintenance mode
//! (`frappe/app.py:setup_read_only_mode` -> `frappe.db.begin(read_only=True)`): every transaction opened after that
//! uses `START TRANSACTION READ ONLY`, also after a commit/rollback in the middle of a request, because
//! `database/database.py:Database.begin` reads `read_only or frappe.flags.read_only` every time (`commit()` without
//! `chain` calls `begin()` again; `commit and chain` inherits the transaction access mode). MariaDB answers any write
//! in that transaction with 1792, which [`crate::FrappeError::from_db_error`] maps to `InReadOnlyMode` 503.
//!
//! Connections and session state (note B5 of review G2 section 4.4): upstream holds one mysqlclient connection for the
//! whole request, so session variables (`SET SESSION ...`) survive a `commit()`. Here [`Tx::commit_and_chain`] and
//! [`Tx::rollback_and_chain`] return the connection to the pool (RF2-1: a request holds at most one transaction
//! connection, and only while its transaction is open), and the next transaction may get another pool connection. As a
//! result: (a) the read-only mode is kept in `Tx` and applied per transaction (`START TRANSACTION READ ONLY`), not as
//! `SET SESSION TRANSACTION READ ONLY`, so that it is not lost when the connection changes and does not leak to another
//! request through the pool; (b) a caller that changes a session variable must restore it on the same connection, and
//! mark that connection while the variable is changed, because the transaction can release it earlier (commit,
//! rollback, [`Tx::ended_by_server`]). The pool closes a marked connection and does not reuse it for another request
//! (`karat_db::report_sql`: SQL Query Report, and `StatementLimit` for `execution_timeout` in `get_open_count`); (c)
//! DDL after `commit_and_chain` (`karat_db::schema::ddl`, the counterpart of `sql_ddl`) runs on the connection that the
//! pool gives for the next transaction, without the session state of the previous transaction. One caller depends on
//! that state: the 1 second limit of `get_open_count` no longer applies to counts after an app hook closes the
//! transaction (DEV-92).
//!
//! Errors 1213 (`ER_LOCK_DEADLOCK`) and 1020 (`ER_CHECKREAD`, `innodb_snapshot_isolation`): MariaDB has already rolled
//! back the whole transaction with its savepoints. Upstream (`autocommit=False`) opens a new transaction at the next
//! statement; a sqlx connection has `autocommit=1`, so without [`Tx::ended_by_server`] writes after a swallowed error
//! are permanent at once and are not rolled back with the request. 1205 (`innodb_rollback_on_timeout` off) only rolls
//! back its statement.

use crate::after_commit::{AfterCommit, AfterCommitQueue, AfterRollback};
use crate::db_pool::with_room;
use sqlx::{Executor, MySql, MySqlConnection, MySqlPool, Transaction};
use std::any::Any;
use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// NFR-4 slow query threshold.
pub const SLOW_QUERY: Duration = Duration::from_millis(200);

/// `database.py:Database.begin(read_only=True)`: `START TRANSACTION READ ONLY` (maintenance mode,
/// [`Tx::set_read_only`]).
pub const BEGIN_READ_ONLY: &str = "START TRANSACTION READ ONLY";

/// `Database.value_cache` (`recursive_defaultdict`): results of `get_values(cache=True)`,
/// `get_single_value`, and `count(cache=True)` during one transaction. The caller builds the key (karat-db
/// `query::dbutil`); values have any type (`Arc<dyn Any>`) because the query result types are in karat-db.
#[derive(Default)]
pub struct ValueCache {
    map: HashMap<String, Arc<dyn Any + Send + Sync>>,
}

impl fmt::Debug for ValueCache {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ValueCache")
            .field("len", &self.map.len())
            .finish()
    }
}

impl ValueCache {
    /// The value of `key` if it exists and has type `T`.
    pub fn get<T: Any + Send + Sync>(&self, key: &str) -> Option<Arc<T>> {
        self.map.get(key).cloned()?.downcast::<T>().ok()
    }

    pub fn insert<T: Any + Send + Sync>(&mut self, key: String, value: T) {
        self.map.insert(key, Arc::new(value));
    }

    pub fn contains(&self, key: &str) -> bool {
        self.map.contains_key(key)
    }

    /// `value_cache.clear()`.
    pub fn clear(&mut self) {
        self.map.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
}

/// Savepoint name `^\w+$` (ASCII): the text is concatenated into SQL, so any other name is rejected before it is sent
/// (D-6). Upstream (`database/database.py:savepoint`) does not validate; its callers are always code, not clients.
fn check_savepoint(name: &str) -> Result<(), sqlx::Error> {
    if !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        Ok(())
    } else {
        Err(sqlx::Error::InvalidArgument(format!(
            "invalid savepoint name: {name:?} (must match ^\\w+$)"
        )))
    }
}

/// Errors that make MariaDB roll back the whole transaction: 1213 and 1020 (`mysqlclient.py:is_deadlocked`).
fn cancels_transaction(err: &sqlx::Error) -> bool {
    let sqlx::Error::Database(db) = err else {
        return false;
    };
    db.try_downcast_ref::<sqlx::mysql::MySqlDatabaseError>()
        .is_some_and(|e| matches!(e.number(), 1213 | 1020))
}

/// Tables that the meta loader reads (`karat_meta::loader::load_meta`, `karat_meta::is_table`). The test in
/// `karat_meta::cache` records its SELECTs and fails if there is a table outside this list (K-M6-77).
pub const META_TABLES: [&str; 9] = [
    "tabDocType",
    "tabDocField",
    "tabDocPerm",
    "tabDocType Action",
    "tabDocType Link",
    "tabDocType State",
    "tabCustom Field",
    "tabProperty Setter",
    "tabCustom DocPerm",
];

/// Per-DocType configuration tables that `karat_doc::guard::active_config` and `karat_doc::workflow::active` read; both
/// are cached with the same epoch as the meta (K-M6-77 e).
pub const CONFIG_TABLES: [&str; 10] = [
    "tabNotification",
    "tabWebhook",
    "tabAutomation Flow",
    "tabAssignment Rule",
    "tabMilestone Tracker",
    "tabWorkflow",
    "tabWorkflow Document State",
    "tabWorkflow Transition",
    "tabFlow Trigger",
    "tabUser Type",
];

/// The first word after whitespace, opening parentheses, and comments. Empty if a comment is not closed, or for
/// `/*! ... */` and `/*M! ... */`, whose content MariaDB executes.
pub fn first_word(query: &str) -> &str {
    let mut rest = query;
    loop {
        rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == '(');
        let after = if rest.starts_with("/*!") || rest.starts_with("/*M!") {
            None
        } else if let Some(comment) = rest.strip_prefix("/*") {
            comment.split_once("*/")
        } else if rest.starts_with("--") || rest.starts_with('#') {
            rest.split_once('\n')
        } else {
            let end = rest
                .find(|c: char| !c.is_ascii_alphabetic())
                .unwrap_or(rest.len());
            return &rest[..end];
        };
        match after {
            Some((_, after)) => rest = after,
            None => return "",
        }
    }
}

/// The statement writes rows according to its first word. If the first word cannot be read, it counts as writing.
fn is_dml(sql: &str) -> bool {
    let first = first_word(sql);
    first.is_empty()
        || ["INSERT", "UPDATE", "DELETE", "REPLACE"]
            .iter()
            .any(|w| first.eq_ignore_ascii_case(w))
}

/// This write statement may change meta or per-DocType configuration. `false` only for DML on a backticked table whose
/// text mentions none of [`META_TABLES`] and [`CONFIG_TABLES`] and no table without backticks; DDL
/// and other forms count as changing it.
fn may_change_meta(sql: &str) -> bool {
    const DML: [&str; 5] = [
        "INSERT INTO `",
        "INSERT IGNORE INTO `",
        "REPLACE INTO `",
        "UPDATE `",
        "DELETE FROM `",
    ];
    let sql = sql.trim_start();
    let known = DML.iter().any(|head| {
        sql.get(..head.len())
            .is_some_and(|s| s.eq_ignore_ascii_case(head))
    });
    !known
        || sql.split('`').enumerate().any(|(i, part)| {
            META_TABLES.contains(&part)
                || CONFIG_TABLES.contains(&part)
                || (i % 2 == 0
                    && part
                        .split(|c: char| !c.is_alphanumeric())
                        .any(|word| word.starts_with("tab")))
        })
}

/// One event recorded by [`Tx::start_recording`] ("first statement" tests, M3-D5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TxEvent {
    /// A new transaction was opened (sqlx `BEGIN`); the next statement is the first statement of that transaction.
    Begin,
    /// A statement inside the request transaction (`karat-db` helpers and savepoint control).
    Statement { sql: String, write: bool },
    /// A statement through the detached connection `karat_db::detached` (outside the transaction).
    Detached { sql: String },
    /// `commit_and_chain` with an open transaction.
    Commit,
    /// `rollback_and_chain` with an open transaction, or a transaction that the server rolled back
    /// ([`Tx::ended_by_server`]).
    Rollback,
}

/// The MariaDB connection that a [`Tx`] holds ([`Tx::watch_connection`]). The owner of the task that runs the `Tx` can
/// end its query with `KILL` as long as it does not poll that task: then the connection cannot go to someone else.
#[derive(Debug, Clone, Default)]
pub struct HeldConnection(Arc<AtomicU64>);

impl HeldConnection {
    /// `connection_id()`; `None` without an open transaction.
    pub fn id(&self) -> Option<u64> {
        Some(self.0.load(Ordering::Relaxed)).filter(|id| *id != 0)
    }

    fn set(&self, id: u64) {
        self.0.store(id, Ordering::Relaxed);
    }
}

#[derive(Debug)]
pub struct Tx {
    pool: MySqlPool,
    tx: Option<Transaction<'static, MySql>>,
    /// [`crate::cache::tick`] before the `BEGIN` of the open transaction.
    opened: u64,
    queries: u64,
    writes: bool,
    meta_writes: bool,
    value_cache: ValueCache,
    after_commit: AfterCommitQueue,
    recording: Option<Vec<TxEvent>>,
    read_only: bool,
    /// [`Tx::with_refused_wait`].
    refused_wait: Option<Duration>,
    /// [`Tx::watch_connection`].
    held: Option<HeldConnection>,
}

/// The connection goes back to the pool together with the transaction, so nobody may `KILL` it any more.
impl Drop for Tx {
    fn drop(&mut self) {
        self.released();
    }
}

impl Tx {
    pub fn new(pool: MySqlPool) -> Self {
        Self {
            pool,
            tx: None,
            opened: 0,
            queries: 0,
            writes: false,
            meta_writes: false,
            value_cache: ValueCache::default(),
            after_commit: AfterCommitQueue::default(),
            recording: None,
            read_only: false,
            refused_wait: None,
            held: None,
        }
    }

    /// Keep `held` up to date with the connection of the open transaction. One small query more per transaction: sqlx
    /// does not tell the number of a connection.
    pub fn watch_connection(&mut self, held: HeldConnection) {
        self.held = Some(held);
    }

    fn released(&self) {
        if let Some(held) = &self.held {
            held.set(0);
        }
    }

    /// Wait limit when MariaDB refuses to open a connection ([`with_room`]), instead of the wait limit of the pool.
    pub fn with_refused_wait(mut self, wait: Duration) -> Self {
        self.refused_wait = Some(wait);
        self
    }

    /// Read-only mode (`frappe.flags.read_only`, maintenance mode `app.py:setup_read_only_mode`): transactions opened
    /// after this use [`BEGIN_READ_ONLY`], also after a commit/rollback in the middle of a request
    /// (`database.py:Database.begin` reads `frappe.flags.read_only` every time). A transaction that is already open is
    /// not changed: upstream calls `begin(read_only=True)` in `init_request` before the first query of the request, and
    /// Karat's caller (`karat_http::pipeline::setup_read_only_mode`) also sets it before the first query.
    pub fn set_read_only(&mut self, read_only: bool) {
        self.read_only = read_only;
    }

    /// The next transaction is opened read-only ([`Tx::set_read_only`]).
    pub fn is_read_only(&self) -> bool {
        self.read_only
    }

    /// `frappe.db.after_commit.add(..)` / `enqueue_after_commit`: executed by the runner after the next commit,
    /// discarded if the transaction is rolled back (M3-D4).
    pub fn after_commit(&mut self, item: AfterCommit) {
        self.after_commit.push(item);
    }

    /// `frappe.db.after_rollback.add(..)`: executed by the runner after the next rollback, discarded on commit.
    pub fn after_rollback(&mut self, item: AfterRollback) {
        self.after_commit.push_rollback(item);
    }

    /// Items ready to run (their commit/rollback has passed), FIFO. Used by the runner in `karat-http`.
    pub fn take_ready(&mut self) -> Vec<AfterCommit> {
        self.after_commit.take_ready()
    }

    pub fn after_commit_queue(&self) -> &AfterCommitQueue {
        &self.after_commit
    }

    /// Start recording transaction events (an old recording is discarded). Only for tests and diagnosis.
    pub fn start_recording(&mut self) {
        self.recording = Some(Vec::new());
    }

    /// Stop recording and return the recording.
    pub fn stop_recording(&mut self) -> Vec<TxEvent> {
        self.recording.take().unwrap_or_default()
    }

    /// The recording so far (empty if the recorder is off).
    pub fn recorded(&self) -> &[TxEvent] {
        self.recording.as_deref().unwrap_or(&[])
    }

    /// Record a statement of the detached connection (`karat_db::detached`) if the recorder is on.
    pub fn record_detached(&mut self, sql: &str) {
        if let Some(rec) = self.recording.as_mut() {
            rec.push(TxEvent::Detached {
                sql: sql.to_owned(),
            });
        }
    }

    fn record(&mut self, event: impl FnOnce() -> TxEvent) {
        if let Some(rec) = self.recording.as_mut() {
            rec.push(event());
        }
    }

    /// `frappe.db.value_cache` of this transaction.
    pub fn value_cache(&self) -> &ValueCache {
        &self.value_cache
    }

    pub fn value_cache_mut(&mut self) -> &mut ValueCache {
        &mut self.value_cache
    }

    /// Transaction control statement through the text protocol (not a prepared statement), inside the request
    /// transaction.
    async fn control(&mut self, sql: String) -> Result<(), sqlx::Error> {
        let started = Instant::now();
        let res = self
            .conn()
            .await?
            .execute(sqlx::raw_sql(sqlx::AssertSqlSafe(sql.clone())))
            .await;
        self.record_query(&sql, started.elapsed(), false);
        res.map(|_| ())
    }

    /// `frappe.db.savepoint(name)`: `savepoint <name>` inside the request transaction (opened if there is none yet).
    pub async fn savepoint(&mut self, name: &str) -> Result<(), sqlx::Error> {
        check_savepoint(name)?;
        self.control(format!("savepoint {name}")).await
    }

    /// `frappe.db.rollback(save_point=name)`: `rollback to savepoint <name>` and then `value_cache.clear()`. The
    /// before/after rollback callbacks are not run (like upstream). Without an open transaction MariaDB answers 1305
    /// (`SAVEPOINT ... does not exist`) like the oracle.
    pub async fn rollback_to(&mut self, name: &str) -> Result<(), sqlx::Error> {
        check_savepoint(name)?;
        let res = self.control(format!("rollback to savepoint {name}")).await;
        if res.is_ok() {
            self.value_cache.clear();
        }
        res
    }

    /// `frappe.db.release_savepoint(name)`: `release savepoint <name>`.
    pub async fn release_savepoint(&mut self, name: &str) -> Result<(), sqlx::Error> {
        check_savepoint(name)?;
        self.control(format!("release savepoint {name}")).await
    }

    /// The connection inside the request transaction; the transaction is opened if there is none yet (`BEGIN`, or
    /// [`BEGIN_READ_ONLY`] in read-only mode [`Tx::set_read_only`]). An error of a statement that writes or locks and
    /// is run directly on this connection, not through a `karat-db` helper, must be passed on to
    /// [`Tx::ended_by_server`].
    pub async fn conn(&mut self) -> Result<&mut MySqlConnection, sqlx::Error> {
        let tx = match self.tx.take() {
            Some(tx) => tx,
            None => {
                self.opened = crate::cache::tick();
                // Boxed: this future is part of the future of every query, and those of nested document hooks lie on
                // one stack.
                Box::pin(self.open()).await?
            }
        };
        let tx = self.tx.insert(tx);
        Ok(&mut **tx)
    }

    async fn open(&mut self) -> Result<Transaction<'static, MySql>, sqlx::Error> {
        let wait = self
            .refused_wait
            .unwrap_or_else(|| self.pool.options().get_acquire_timeout());
        let mut tx = if self.read_only {
            with_room(&self.pool, wait, || self.pool.begin_with(BEGIN_READ_ONLY)).await?
        } else {
            with_room(&self.pool, wait, || self.pool.begin()).await?
        };
        self.record(|| TxEvent::Begin);
        if let Some(held) = &self.held {
            let id = sqlx::query_scalar("select cast(connection_id() as unsigned)");
            held.set(id.fetch_one(&mut *tx).await?);
        }
        Ok(tx)
    }

    /// Called by the `karat-db` query helpers for every statement error. If the server rolled back the transaction
    /// (1213, 1020; module documentation), the transaction here is closed too, so the next statement opens a new
    /// transaction and [`Tx::in_transaction`] becomes false. The after-commit and after-rollback queues are not
    /// touched: upstream only processes them at the next commit or rollback. Other errors change nothing.
    pub async fn ended_by_server(&mut self, err: &sqlx::Error) {
        if !cancels_transaction(err) {
            return;
        }
        self.writes = false;
        self.meta_writes = false;
        self.value_cache.clear();
        if let Some(tx) = self.tx.take() {
            self.record(|| TxEvent::Rollback);
            // There is nothing left to roll back on the server; ROLLBACK returns the connection to the pool in a clean
            // state.
            if let Err(e) = tx.rollback().await {
                tracing::warn!(error = %e, "ROLLBACK after the server cancelled the transaction failed");
            }
            self.released();
        }
    }

    /// Called by the `karat-db` query helpers after every statement: count it and log a slow query. DML is also
    /// recognised from its text, because it can come through a helper that returns rows (`karat_db::sql`, K-M6-98).
    pub fn record_query(&mut self, sql: &str, elapsed: Duration, is_write: bool) {
        let is_write = is_write || is_dml(sql);
        self.queries += 1;
        self.writes |= is_write;
        self.meta_writes |= is_write && may_change_meta(sql);
        log_slow_query(sql, elapsed);
        self.record(|| TxEvent::Statement {
            sql: sql.to_owned(),
            write: is_write,
        });
    }

    /// Number of queries since the request started (NFR-4).
    pub fn query_count(&self) -> u64 {
        self.queries
    }

    /// There is an open transaction.
    pub fn in_transaction(&self) -> bool {
        self.tx.is_some()
    }

    /// When the open transaction started, in the order of [`crate::cache::tick`]; its read view is created after that.
    /// `None` without an open transaction. Used by [`crate::cache::CacheEpochs::stamp_for`].
    pub(crate) fn opened_at(&self) -> Option<u64> {
        self.tx.as_ref().map(|_| self.opened)
    }

    /// There was a write statement since the last commit/rollback (DML, or one that its helper marked as a write).
    pub fn has_writes(&self) -> bool {
        self.writes
    }

    /// Like [`Tx::has_writes`], only for writes that may change meta or per-DocType configuration: the tables
    /// [`META_TABLES`] and [`CONFIG_TABLES`], DDL, and statements whose table is not recognised (K-M6-77).
    pub fn has_meta_writes(&self) -> bool {
        self.meta_writes
    }

    /// `frappe.db.commit(chain=True)` (including `value_cache.clear()`). Without an open transaction: a no-op in the
    /// DB, but the after-commit queue is still prepared (upstream runs `after_commit` even without a statement). A
    /// failed commit is treated as a rollback for the queue. The connection returns to the pool; the next transaction
    /// may get another connection without the session state of this one (note B5 in the module documentation).
    /// Read-only mode still applies to the next transaction.
    pub async fn commit_and_chain(&mut self) -> Result<(), sqlx::Error> {
        self.writes = false;
        self.meta_writes = false;
        let res = match self.tx.take() {
            Some(tx) => {
                self.record(|| TxEvent::Commit);
                tx.commit().await
            }
            None => Ok(()),
        };
        self.released();
        self.value_cache.clear();
        if res.is_ok() {
            self.after_commit.on_commit();
        } else {
            self.after_commit.on_rollback();
        }
        res
    }

    /// `frappe.db.rollback(chain=True)` (including `value_cache.clear()`). Without an open transaction: a no-op in the
    /// DB; the pending after-commit queue is always discarded.
    pub async fn rollback_and_chain(&mut self) -> Result<(), sqlx::Error> {
        self.writes = false;
        self.meta_writes = false;
        let res = match self.tx.take() {
            Some(tx) => {
                self.record(|| TxEvent::Rollback);
                tx.rollback().await
            }
            None => Ok(()),
        };
        self.released();
        self.value_cache.clear();
        self.after_commit.on_rollback();
        res
    }

    /// The site's pool, for work outside the request transaction (e.g. after the response has been sent).
    pub fn pool(&self) -> &MySqlPool {
        &self.pool
    }
}

/// NFR-4: log a statement that takes `elapsed` >= [`SLOW_QUERY`] (WARN `slow query`, SQL cut to 500 characters; bind
/// values are never included). Used by [`Tx::record_query`] and queries outside the request transaction
/// (`karat_db::sql_conn`/`execute_conn`).
pub fn log_slow_query(sql: &str, elapsed: Duration) {
    if elapsed >= SLOW_QUERY {
        tracing::warn!(
            elapsed_ms = elapsed.as_secs_f64() * 1000.0,
            sql = %truncate(sql, 500),
            "slow query"
        );
    }
}

fn truncate(s: &str, max: usize) -> &str {
    match s.char_indices().nth(max) {
        Some((i, _)) => &s[..i],
        None => s,
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn savepoint_name_only_word() {
        for ok in ["sp1", "save_point", "A9_"] {
            assert!(check_savepoint(ok).is_ok(), "{ok}");
        }
        for bad in ["", "sp 1", "sp;drop", "sp`", "spé", "sp-1"] {
            assert!(
                matches!(check_savepoint(bad), Err(sqlx::Error::InvalidArgument(_))),
                "{bad}"
            );
        }
    }

    #[test]
    fn dml_recognized_by_first_word() {
        for sql in [
            "INSERT INTO `tabX` VALUES (1)",
            "\n  update tabX set a = 1",
            "DELETE FROM `tabX`",
            "Replace into `tabX` values (1)",
            "UPDATE`tabX` SET a = 1",
            "/* a */ -- b\n# c\nUPDATE tabX SET a = 1",
            "(DELETE FROM `tabX`)",
            "/*! SELECT 1 */",
            "/* SELECT 1",
        ] {
            assert!(is_dml(sql), "{sql}");
        }
        for sql in [
            "SELECT 'DELETE'",
            "select `update` from `tabX`",
            "savepoint x",
            "updates",
            "(SELECT 1) UNION (SELECT 2)",
            "/* UPDATE */ SELECT 1",
        ] {
            assert!(!is_dml(sql), "{sql}");
        }
    }

    #[test]
    fn meta_source_writes() {
        for sql in [
            "UPDATE `tabKT Simple` SET `title` = ? WHERE `name` = ?",
            "INSERT INTO `tabVersion` (`name`) VALUES (?)",
            "\n insert ignore into `tabSeries` values (?)",
            "replace into `tabSingles` values (?)",
            "delete from `__Auth` where `name` = ?",
            "INSERT INTO `tabWorkflow Action` (`name`) VALUES (?)",
        ] {
            assert!(!may_change_meta(sql), "{sql}");
        }
        for table in META_TABLES.into_iter().chain(CONFIG_TABLES) {
            for sql in [
                format!("INSERT INTO `{table}` (`name`) VALUES (?)"),
                format!("update `{table}` set `modified` = ?"),
                format!("DELETE FROM `{table}` WHERE `name` = ?"),
                format!("UPDATE `tabKT Simple` a JOIN `{table}` b ON a.x = b.y SET b.z = 1"),
            ] {
                assert!(may_change_meta(&sql), "{sql}");
            }
        }
        for sql in [
            "ALTER TABLE `tabKT Simple` ADD COLUMN `x` int",
            "CREATE TABLE `tabKT Baru` (`name` varchar(140))",
            "TRUNCATE `tabKT Simple`",
            "RENAME TABLE `tabA` TO `tabB`",
            "UPDATE tabUser SET enabled = 0",
            "DELETE a FROM `tabKT Simple` a",
            "UPDATE `tabModule Def` m JOIN tabDocType d ON d.module = m.name SET d.custom = 1",
            "UPDATE `tabModule Def` m, tabDocType d SET d.custom = 1 WHERE d.module = m.name",
            "WITH x AS (SELECT 1) UPDATE `tabKT Simple` SET y = 1",
            "",
        ] {
            assert!(may_change_meta(sql), "{sql}");
        }
    }

    /// `conn` is awaited by every query, so its future is part of the futures of all document hooks. If it grows, a
    /// chain of nested hooks overflows the thread stack in a debug build.
    #[tokio::test]
    async fn conn_future_stays_small() {
        let pool = sqlx::mysql::MySqlPoolOptions::new()
            .connect_lazy_with(sqlx::mysql::MySqlConnectOptions::new().port(1));
        let mut tx = Tx::new(pool);
        let size = std::mem::size_of_val(&tx.conn());
        assert!(size <= 512, "{size} bytes");
    }

    #[test]
    fn typed_value_cache() {
        let mut c = ValueCache::default();
        c.insert("a".into(), 5i64);
        assert_eq!(c.get::<i64>("a").as_deref(), Some(&5));
        assert!(c.get::<String>("a").is_none());
        assert!(c.contains("a"));
        c.clear();
        assert!(c.is_empty());
    }
}
