//! Error kunci MariaDB menjadi exception Frappe seperti `database/database.py:Database.sql` (temuan review M1
//! RF2-3): 1205 lock wait timeout -> `QueryTimeoutError`, 1213 deadlock -> `QueryDeadlockError`, pesan
//! `str(MySQLdb.OperationalError)` = `(errno, 'pesan')`. Desk memilih dialog "Request Timeout"/"Deadlock Occurred"
//! dari `exc_type` itu (`public/js/frappe/request.js`).
//!
//! Butuh DB pribadi berisi snapshot (bukan `karat_dev`); tabel `karat_lock_probe` dibuat bila belum ada:
//!
//! ```text
//! KARAT_DB=karat_fx KARAT_SITES_DIR=var/sites-karat_fx scripts/karat-env.sh
//! KARAT_TEST_SITES=$PWD/var/sites-karat_fx cargo test -p karat-db --test lock_db
//! ```
//!
//! `innodb_lock_wait_timeout` hanya diubah per sesi koneksi uji. Tanpa `KARAT_TEST_SITES` uji dilewati.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::{ExcType, FrappeError, Tx, Value};
use std::path::PathBuf;
use std::sync::Arc;

const SITE: &str = "karat.localhost";

async fn site() -> Option<Arc<karat_core::Site>> {
    let sites = std::env::var("KARAT_TEST_SITES").ok()?;
    let sites = karat_db::Sites::new(PathBuf::from(sites));
    let site = sites.get(SITE).await.unwrap();
    let mut tx = Tx::new(site.pool.clone());
    karat_db::execute(
        &mut tx,
        "create table if not exists karat_lock_probe (id int primary key, n int not null default 0)",
        &[],
    )
    .await
    .unwrap();
    karat_db::execute(
        &mut tx,
        "insert ignore into karat_lock_probe (id) values (1), (2), (3)",
        &[],
    )
    .await
    .unwrap();
    tx.commit_and_chain().await.unwrap();
    Some(site)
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
    let mut holder = Tx::new(site.pool.clone());
    lock_row(&mut holder, 3).await.unwrap();

    let mut waiter = Tx::new(site.pool.clone());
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
}

#[tokio::test]
async fn deadlock_menjadi_query_deadlock_error() {
    let Some(site) = site().await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    let mut a = Tx::new(site.pool.clone());
    let mut b = Tx::new(site.pool.clone());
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
}
