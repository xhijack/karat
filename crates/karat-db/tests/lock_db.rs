//! Error kunci MariaDB menjadi exception Frappe seperti `database/database.py:Database.sql` (temuan review M1
//! RF2-3): 1205 lock wait timeout -> `QueryTimeoutError`, 1213 deadlock -> `QueryDeadlockError`, pesan
//! `str(MySQLdb.OperationalError)` = `(errno, 'pesan')`. Desk memilih dialog "Request Timeout"/"Deadlock Occurred"
//! dari `exc_type` itu (`public/js/frappe/request.js`).
//!
//! Butuh DB pribadi berisi snapshot (bukan `karat_dev`); tabel `karat_lock_probe` dibuat di awal setiap uji dan
//! dibuang di akhirnya, juga bila uji gagal ([`with_probe`], K-M5-17):
//!
//! ```text
//! KARAT_DB=karat_fx KARAT_SITES_DIR=var/sites-karat_fx scripts/karat-env.sh
//! KARAT_TEST_SITES=$PWD/var/sites-karat_fx cargo test -p karat-db --test lock_db
//! ```
//!
//! `innodb_lock_wait_timeout` hanya diubah per sesi koneksi uji. Tanpa `KARAT_TEST_SITES` uji dilewati.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::{ExcType, FrappeError, Site, Tx, Value};
use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;

const SITE: &str = "karat.localhost";

async fn site() -> Option<Arc<Site>> {
    let sites = std::env::var("KARAT_TEST_SITES").ok()?;
    let sites = karat_db::Sites::new(PathBuf::from(sites));
    Some(sites.get(SITE).await.unwrap())
}

/// Uji biner ini yang memakai tabel probe berjalan bergantian, supaya `DROP` satu uji tidak memotong uji lain.
static PROBE_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// K-M5-17 (`docs/m5/decisions.md`): `karat_lock_probe` (baris 1-3) hanya ada selama `body` berjalan. Tabel dibuat
/// lewat koneksi lepas sebelum `body`, lalu dibuang sesudahnya, juga bila `body` panik (`body` berjalan sebagai task
/// tersendiri; paniknya diteruskan sesudah `DROP`). Dengan begitu DB uji (`karat_citest` di tahap `rust`
/// `scripts/ci.sh`) tidak menyisakan tabel di luar pristine, yang membuat `plan_reset` jatuh ke impor penuh
/// (`restore:cadangan`). `lock_wait_timeout` sesi DDL 30 detik: transaksi yang tertinggal karena panik menggagalkan
/// `DROP`, bukan membuatnya macet.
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
        "create table if not exists karat_lock_probe (id int primary key, n int not null default 0)",
        "insert ignore into karat_lock_probe (id) values (1), (2), (3)",
    ] {
        karat_db::execute_conn(&mut ddl, sql, &[]).await.unwrap();
    }
    let outcome = tokio::spawn(body).await;
    let dropped =
        karat_db::execute_conn(&mut ddl, "drop table if exists karat_lock_probe", &[]).await;
    if let Err(e) = outcome {
        if let Err(d) = &dropped {
            eprintln!("karat_lock_probe tidak terbuang sesudah uji gagal: {d}");
        }
        match e.try_into_panic() {
            Ok(panic) => std::panic::resume_unwind(panic),
            Err(e) => panic!("{e}"),
        }
    }
    dropped.unwrap();
}

async fn lock_row(tx: &mut Tx, id: i64) -> Result<(), FrappeError> {
    karat_db::sql(
        tx,
        "select id from karat_lock_probe where id = ? for update",
        &[Value::Int(id)],
    )
    .await?;
    Ok(())
}

async fn short_lock_wait(tx: &mut Tx) {
    karat_db::execute(tx, "set session innodb_lock_wait_timeout = 1", &[])
        .await
        .unwrap();
}

#[tokio::test]
async fn lock_wait_timeout_menjadi_query_timeout_error() {
    let Some(site) = site().await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    let pool = site.pool.clone();
    with_probe(&site, async move {
        let mut holder = Tx::new(pool.clone());
        lock_row(&mut holder, 3).await.unwrap();

        let mut waiter = Tx::new(pool.clone());
        short_lock_wait(&mut waiter).await;
        let err = lock_row(&mut waiter, 3).await.unwrap_err();
        waiter.rollback_and_chain().await.unwrap();
        holder.rollback_and_chain().await.unwrap();

        assert_eq!(err.exc, ExcType::QueryTimeoutError);
        assert_eq!(err.http_status_code(), 500);
        assert_eq!(
            err.exception_line(),
            "frappe.exceptions.QueryTimeoutError: (1205, 'Lock wait timeout exceeded; try restarting transaction')"
        );
    })
    .await;
}

#[tokio::test]
async fn deadlock_menjadi_query_deadlock_error() {
    let Some(site) = site().await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    let pool = site.pool.clone();
    with_probe(&site, async move {
        let mut a = Tx::new(pool.clone());
        let mut b = Tx::new(pool.clone());
        short_lock_wait(&mut a).await;
        short_lock_wait(&mut b).await;
        lock_row(&mut a, 1).await.unwrap();
        lock_row(&mut b, 2).await.unwrap();
        // A menunggu baris 2 milik B; B lalu meminta baris 1 milik A: InnoDB memilih satu korban (1213).
        let wait_a = tokio::spawn(async move {
            let r = lock_row(&mut a, 2).await;
            a.rollback_and_chain().await.unwrap();
            r
        });
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        let rb = lock_row(&mut b, 1).await;
        b.rollback_and_chain().await.unwrap();
        let ra = wait_a.await.unwrap();

        let err = [ra, rb]
            .into_iter()
            .find_map(|r| r.err().filter(|e| e.exc == ExcType::QueryDeadlockError))
            .expect("salah satu transaksi menjadi korban deadlock");
        assert_eq!(
            err.exception_line(),
            "frappe.exceptions.QueryDeadlockError: (1213, 'Deadlock found when trying to get lock; try restarting transaction')"
        );
    })
    .await;
}

/// K-M5-17: tabel probe dibuang juga bila badan uji panik, dan panik itu tetap menggagalkan uji.
#[tokio::test]
async fn tabel_probe_dibuang_walau_uji_panik() {
    let Some(site) = site().await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    let pool = site.pool.clone();
    let run = tokio::spawn({
        let site = site.clone();
        async move {
            with_probe(&site, async move {
                let mut tx = Tx::new(pool);
                lock_row(&mut tx, 1).await.unwrap();
                tx.rollback_and_chain().await.unwrap();
                panic!("panik uji K-M5-17");
            })
            .await;
        }
    })
    .await;
    let panic = run.unwrap_err().into_panic();
    assert_eq!(panic.downcast_ref::<&str>(), Some(&"panik uji K-M5-17"));
    let mut conn = karat_db::detached::pool(&site).acquire().await.unwrap();
    let rows = karat_db::sql_conn(
        &mut conn,
        "select count(*) as n from information_schema.tables where table_schema = database() \
         and table_name = 'karat_lock_probe'",
        &[],
    )
    .await
    .unwrap();
    assert_eq!(rows[0]["n"], Value::Int(0));
}
