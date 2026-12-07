//! Satu transaksi per request (FR-SITE-3, D-13), dibuka lazy saat query pertama.
//!
//! Upstream (`database/database.py`, mysqlclient `autocommit=False`) memulai transaksi InnoDB implisit pada
//! query pertama, lalu `sync_database` di `app.py` menutupnya dengan `COMMIT AND CHAIN` atau
//! `ROLLBACK AND CHAIN`. Di sini transaksi sqlx dibuka saat [`Tx::conn`] pertama; `commit`/`rollback` menutupnya
//! dan query berikutnya membuka transaksi baru (setara efek `AND CHAIN`, karena snapshot InnoDB baru dibuat
//! pada baca pertama). [`Tx::commit_and_chain`] dipakai titik upstream yang commit di tengah request (CSRF di
//! `/desk`, `Session.update`, gaps G8).
//!
//! `Tx` juga menghitung query untuk span NFR-4 dan mencatat query di atas 200 ms.

use sqlx::{MySql, MySqlConnection, MySqlPool, Transaction};
use std::time::Duration;

/// Ambang query lambat NFR-4.
pub const SLOW_QUERY: Duration = Duration::from_millis(200);

#[derive(Debug)]
pub struct Tx {
    pool: MySqlPool,
    tx: Option<Transaction<'static, MySql>>,
    queries: u64,
    writes: bool,
}

impl Tx {
    pub fn new(pool: MySqlPool) -> Self {
        Self {
            pool,
            tx: None,
            queries: 0,
            writes: false,
        }
    }

    /// Koneksi di dalam transaksi request; transaksi dibuka bila belum ada.
    pub async fn conn(&mut self) -> Result<&mut MySqlConnection, sqlx::Error> {
        let tx = match self.tx.take() {
            Some(tx) => tx,
            None => self.pool.begin().await?,
        };
        let tx = self.tx.insert(tx);
        Ok(&mut **tx)
    }

    /// Dipanggil helper query `karat-db` setelah setiap statement: hitung dan log query lambat.
    pub fn record_query(&mut self, sql: &str, elapsed: Duration, is_write: bool) {
        self.queries += 1;
        self.writes |= is_write;
        log_slow_query(sql, elapsed);
    }

    /// Jumlah query sejak request dimulai (NFR-4).
    pub fn query_count(&self) -> u64 {
        self.queries
    }

    /// Ada transaksi terbuka.
    pub fn in_transaction(&self) -> bool {
        self.tx.is_some()
    }

    /// Ada statement tulis sejak commit/rollback terakhir (hanya dari helper yang menandai tulis).
    pub fn has_writes(&self) -> bool {
        self.writes
    }

    /// `frappe.db.commit(chain=True)`. Tanpa transaksi terbuka: no-op.
    pub async fn commit_and_chain(&mut self) -> Result<(), sqlx::Error> {
        self.writes = false;
        match self.tx.take() {
            Some(tx) => tx.commit().await,
            None => Ok(()),
        }
    }

    /// `frappe.db.rollback(chain=True)`. Tanpa transaksi terbuka: no-op.
    pub async fn rollback_and_chain(&mut self) -> Result<(), sqlx::Error> {
        self.writes = false;
        match self.tx.take() {
            Some(tx) => tx.rollback().await,
            None => Ok(()),
        }
    }

    /// Pool site, untuk pekerjaan di luar transaksi request (mis. setelah respons terkirim).
    pub fn pool(&self) -> &MySqlPool {
        &self.pool
    }
}

/// NFR-4: catat statement yang makan waktu `elapsed` >= [`SLOW_QUERY`] (WARN `query lambat`, SQL dipotong 500
/// karakter; nilai bind tidak pernah ikut). Dipakai [`Tx::record_query`] dan query di luar transaksi request
/// (`karat_db::sql_conn`/`execute_conn`).
pub fn log_slow_query(sql: &str, elapsed: Duration) {
    if elapsed >= SLOW_QUERY {
        tracing::warn!(
            elapsed_ms = elapsed.as_secs_f64() * 1000.0,
            sql = %truncate(sql, 500),
            "query lambat"
        );
    }
}

fn truncate(s: &str, max: usize) -> &str {
    match s.char_indices().nth(max) {
        Some((i, _)) => &s[..i],
        None => s,
    }
}
