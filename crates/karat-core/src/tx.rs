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
//!
//! Sejak M2 (tahap S7, FR-DB-6/7) `Tx` memegang `Database.value_cache` (cache nilai per transaksi yang dibersihkan
//! saat commit, rollback, dan rollback ke savepoint) serta savepoint (`Database.savepoint`, `rollback(save_point=)`,
//! `release_savepoint`).
//!
//! Sejak M3 (tahap S1) `Tx` juga memegang antrean after-commit ([`crate::after_commit`], M3-D4) dan perekam statement
//! untuk uji ([`TxEvent`], M3-D5, gaps G2) yang tidak beralokasi selama mati.
//!
//! Sejak M5 (tahap S21, S-HTTP-05, FR-CLI-10) `Tx` punya mode baca-saja ([`Tx::set_read_only`]) untuk mode maintenance
//! (`frappe/app.py:setup_read_only_mode` -> `frappe.db.begin(read_only=True)`): setiap transaksi yang dibuka sesudahnya
//! memakai `START TRANSACTION READ ONLY`, juga sesudah commit/rollback di tengah request, karena
//! `database/database.py:Database.begin` membaca `read_only or frappe.flags.read_only` setiap kali (`commit()` tanpa
//! `chain` memanggil `begin()` lagi; `commit and chain` mewarisi mode akses transaksi). Tulisan apa pun di transaksi itu
//! dijawab MariaDB 1792 yang dipetakan [`crate::FrappeError::from_db_error`] ke `InReadOnlyMode` 503.
//!
//! Koneksi dan state sesi (catatan B5 review G2 bagian 4.4): upstream memegang satu koneksi mysqlclient untuk seluruh
//! request, jadi variabel sesi (`SET SESSION ...`) bertahan melewati `commit()`. Di sini [`Tx::commit_and_chain`] dan
//! [`Tx::rollback_and_chain`] mengembalikan koneksi ke pool (RF2-1: request memegang paling banyak satu koneksi
//! transaksi, dan hanya selama transaksinya terbuka), dan transaksi berikutnya boleh mendapat koneksi pool lain. Akibatnya:
//! (a) mode baca-saja disimpan di `Tx` dan diterapkan per transaksi (`START TRANSACTION READ ONLY`), bukan sebagai
//! `SET SESSION TRANSACTION READ ONLY`, supaya tidak hilang saat koneksi berganti dan tidak bocor ke request lain lewat
//! pool; (b) pemanggil yang mengubah variabel sesi (mis. `execution_timeout` di `karat-desk` `get_open_count`) wajib
//! memulihkannya di dalam transaksi yang sama sebelum commit/rollback, karena koneksi itu dipakai ulang request lain;
//! (c) DDL sesudah `commit_and_chain` (`karat_db::schema::ddl`, padanan `sql_ddl`) berjalan di koneksi yang diberikan
//! pool untuk transaksi berikutnya, tanpa state sesi transaksi sebelumnya. Tidak ada pemanggil yang bergantung pada state
//! sesi lintas commit; perbedaan ini tidak terlihat dari HTTP maupun DB.

use crate::after_commit::{AfterCommit, AfterCommitQueue, AfterRollback};
use sqlx::{Executor, MySql, MySqlConnection, MySqlPool, Transaction};
use std::any::Any;
use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Ambang query lambat NFR-4.
pub const SLOW_QUERY: Duration = Duration::from_millis(200);

/// `database.py:Database.begin(read_only=True)`: `START TRANSACTION READ ONLY` (mode maintenance, [`Tx::set_read_only`]).
pub const BEGIN_READ_ONLY: &str = "START TRANSACTION READ ONLY";

/// `Database.value_cache` (`recursive_defaultdict`): nilai hasil `get_values(cache=True)`,
/// `get_single_value`, dan `count(cache=True)` selama satu transaksi. Kunci dibentuk pemanggil (karat-db
/// `query::dbutil`); nilai bertipe bebas (`Arc<dyn Any>`) karena tipe hasil query ada di karat-db.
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
    /// Nilai `key` bila ada dan bertipe `T`.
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

/// Nama savepoint `^\w+$` (ASCII): teks dirangkai ke SQL, jadi nama lain ditolak sebelum dikirim (D-6). Upstream
/// (`database/database.py:savepoint`) tidak memvalidasi; pemanggilnya selalu kode, bukan klien.
fn check_savepoint(name: &str) -> Result<(), sqlx::Error> {
    if !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        Ok(())
    } else {
        Err(sqlx::Error::InvalidArgument(format!(
            "nama savepoint tidak sah: {name:?} (harus ^\\w+$)"
        )))
    }
}

/// Satu kejadian yang direkam [`Tx::start_recording`] (uji "statement pertama", M3-D5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TxEvent {
    /// Transaksi baru dibuka (`BEGIN` sqlx); statement berikutnya adalah statement pertama transaksi itu.
    Begin,
    /// Statement di dalam transaksi request (helper `karat-db` dan kendali savepoint).
    Statement { sql: String, write: bool },
    /// Statement lewat koneksi lepas `karat_db::detached` (di luar transaksi).
    Detached { sql: String },
    /// `commit_and_chain` dengan transaksi terbuka.
    Commit,
    /// `rollback_and_chain` dengan transaksi terbuka.
    Rollback,
}

#[derive(Debug)]
pub struct Tx {
    pool: MySqlPool,
    tx: Option<Transaction<'static, MySql>>,
    queries: u64,
    writes: bool,
    value_cache: ValueCache,
    after_commit: AfterCommitQueue,
    recording: Option<Vec<TxEvent>>,
    read_only: bool,
}

impl Tx {
    pub fn new(pool: MySqlPool) -> Self {
        Self {
            pool,
            tx: None,
            queries: 0,
            writes: false,
            value_cache: ValueCache::default(),
            after_commit: AfterCommitQueue::default(),
            recording: None,
            read_only: false,
        }
    }

    /// Mode baca-saja (`frappe.flags.read_only`, mode maintenance `app.py:setup_read_only_mode`): transaksi yang dibuka
    /// sesudahnya memakai [`BEGIN_READ_ONLY`], termasuk sesudah commit/rollback di tengah request
    /// (`database.py:Database.begin` membaca `frappe.flags.read_only` setiap kali). Transaksi yang sudah terbuka tidak
    /// diubah: upstream memanggil `begin(read_only=True)` di `init_request` sebelum query pertama request, dan pemanggil
    /// Karat (`karat_http::pipeline::setup_read_only_mode`) juga memasangnya sebelum query pertama.
    pub fn set_read_only(&mut self, read_only: bool) {
        self.read_only = read_only;
    }

    /// Transaksi berikutnya dibuka baca-saja ([`Tx::set_read_only`]).
    pub fn is_read_only(&self) -> bool {
        self.read_only
    }

    /// `frappe.db.after_commit.add(..)` / `enqueue_after_commit`: dijalankan runner setelah commit berikutnya,
    /// dibuang bila transaksi di-rollback (M3-D4).
    pub fn after_commit(&mut self, item: AfterCommit) {
        self.after_commit.push(item);
    }

    /// `frappe.db.after_rollback.add(..)`: dijalankan runner setelah rollback berikutnya, dibuang saat commit.
    pub fn after_rollback(&mut self, item: AfterRollback) {
        self.after_commit.push_rollback(item);
    }

    /// Item yang siap dijalankan (sudah melewati commit/rollback-nya), FIFO. Dipakai runner `karat-http`.
    pub fn take_ready(&mut self) -> Vec<AfterCommit> {
        self.after_commit.take_ready()
    }

    pub fn after_commit_queue(&self) -> &AfterCommitQueue {
        &self.after_commit
    }

    /// Mulai merekam kejadian transaksi (rekaman lama dibuang). Hanya untuk uji dan diagnosis.
    pub fn start_recording(&mut self) {
        self.recording = Some(Vec::new());
    }

    /// Berhenti merekam dan kembalikan rekaman.
    pub fn stop_recording(&mut self) -> Vec<TxEvent> {
        self.recording.take().unwrap_or_default()
    }

    /// Rekaman sejauh ini (kosong bila perekam mati).
    pub fn recorded(&self) -> &[TxEvent] {
        self.recording.as_deref().unwrap_or(&[])
    }

    /// Catat statement koneksi lepas (`karat_db::detached`) bila perekam hidup.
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

    /// `frappe.db.value_cache` transaksi ini.
    pub fn value_cache(&self) -> &ValueCache {
        &self.value_cache
    }

    pub fn value_cache_mut(&mut self) -> &mut ValueCache {
        &mut self.value_cache
    }

    /// Statement kendali transaksi lewat protokol teks (bukan prepared statement), di dalam transaksi request.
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

    /// `frappe.db.savepoint(name)`: `savepoint <name>` di dalam transaksi request (dibuka bila belum ada).
    pub async fn savepoint(&mut self, name: &str) -> Result<(), sqlx::Error> {
        check_savepoint(name)?;
        self.control(format!("savepoint {name}")).await
    }

    /// `frappe.db.rollback(save_point=name)`: `rollback to savepoint <name>` lalu `value_cache.clear()`. Callback
    /// before/after rollback tidak dijalankan (seperti upstream). Tanpa transaksi terbuka MariaDB menjawab 1305
    /// (`SAVEPOINT ... does not exist`) seperti oracle.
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

    /// Koneksi di dalam transaksi request; transaksi dibuka bila belum ada (`BEGIN`, atau [`BEGIN_READ_ONLY`] dalam
    /// mode baca-saja [`Tx::set_read_only`]).
    pub async fn conn(&mut self) -> Result<&mut MySqlConnection, sqlx::Error> {
        let tx = match self.tx.take() {
            Some(tx) => tx,
            None => {
                let tx = if self.read_only {
                    self.pool.begin_with(BEGIN_READ_ONLY).await?
                } else {
                    self.pool.begin().await?
                };
                self.record(|| TxEvent::Begin);
                tx
            }
        };
        let tx = self.tx.insert(tx);
        Ok(&mut **tx)
    }

    /// Dipanggil helper query `karat-db` setelah setiap statement: hitung dan log query lambat.
    pub fn record_query(&mut self, sql: &str, elapsed: Duration, is_write: bool) {
        self.queries += 1;
        self.writes |= is_write;
        log_slow_query(sql, elapsed);
        self.record(|| TxEvent::Statement {
            sql: sql.to_owned(),
            write: is_write,
        });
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

    /// `frappe.db.commit(chain=True)` (termasuk `value_cache.clear()`). Tanpa transaksi terbuka: no-op di DB,
    /// tetapi antrean after-commit tetap disiapkan (upstream menjalankan `after_commit` walau tanpa statement).
    /// Commit yang gagal diperlakukan sebagai rollback untuk antrean. Koneksi kembali ke pool; transaksi berikutnya
    /// boleh mendapat koneksi lain tanpa state sesi koneksi ini (catatan B5 di dokumen modul). Mode baca-saja tetap
    /// berlaku untuk transaksi berikutnya.
    pub async fn commit_and_chain(&mut self) -> Result<(), sqlx::Error> {
        self.writes = false;
        let res = match self.tx.take() {
            Some(tx) => {
                self.record(|| TxEvent::Commit);
                tx.commit().await
            }
            None => Ok(()),
        };
        self.value_cache.clear();
        if res.is_ok() {
            self.after_commit.on_commit();
        } else {
            self.after_commit.on_rollback();
        }
        res
    }

    /// `frappe.db.rollback(chain=True)` (termasuk `value_cache.clear()`). Tanpa transaksi terbuka: no-op di DB;
    /// antrean after-commit tertunda selalu dibuang.
    pub async fn rollback_and_chain(&mut self) -> Result<(), sqlx::Error> {
        self.writes = false;
        let res = match self.tx.take() {
            Some(tx) => {
                self.record(|| TxEvent::Rollback);
                tx.rollback().await
            }
            None => Ok(()),
        };
        self.value_cache.clear();
        self.after_commit.on_rollback();
        res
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

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn nama_savepoint_hanya_word() {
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
    fn value_cache_bertipe() {
        let mut c = ValueCache::default();
        c.insert("a".into(), 5i64);
        assert_eq!(c.get::<i64>("a").as_deref(), Some(&5));
        assert!(c.get::<String>("a").is_none());
        assert!(c.contains("a"));
        c.clear();
        assert!(c.is_empty());
    }
}
