//! `karat_db::detached` dan perekam statement `Tx` (M3-D5, gaps G2) terhadap DB nyata.
//!
//! Butuh DB pribadi berisi snapshot (bukan `karat_dev`); tabel `karat_detached_probe` dibuat di awal uji yang
//! memakainya dan dibuang di akhirnya, juga bila uji gagal ([`with_probe`], K-M5-17):
//!
//! ```text
//! FORCE=1 KARAT_DB=karat_m3s01 KARAT_SITES_DIR=var/sites-karat_m3s01 scripts/karat-env.sh
//! KARAT_TEST_SITES=$PWD/var/sites-karat_m3s01 cargo test -p karat-db --test detached_db
//! ```
//!
//! Tanpa `KARAT_TEST_SITES` uji dilewati.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::tx::TxEvent;
use karat_core::{Site, Tx, Value};
use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

const SITE: &str = "karat.localhost";

async fn site_with(max_connections: u32) -> Option<Arc<Site>> {
    let sites = std::env::var("KARAT_TEST_SITES").ok()?;
    let sites = karat_db::Sites::with_max_connections(PathBuf::from(sites), max_connections);
    Some(sites.get(SITE).await.unwrap())
}

/// Uji biner ini yang memakai tabel probe berjalan bergantian, supaya `DROP` satu uji tidak memotong uji lain.
static PROBE_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// K-M5-17 (`docs/m5/decisions.md`): `karat_detached_probe` hanya ada selama `body` berjalan. Tabel dibuat lewat
/// koneksi lepas sebelum `body`, lalu dibuang sesudahnya, juga bila `body` panik (`body` berjalan sebagai task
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
        "create table if not exists karat_detached_probe (id varchar(140) primary key)",
    ] {
        karat_db::execute_conn(&mut ddl, sql, &[]).await.unwrap();
    }
    let outcome = tokio::spawn(body).await;
    let dropped =
        karat_db::execute_conn(&mut ddl, "drop table if exists karat_detached_probe", &[]).await;
    if let Err(e) = outcome {
        if let Err(d) = &dropped {
            eprintln!("karat_detached_probe tidak terbuang sesudah uji gagal: {d}");
        }
        match e.try_into_panic() {
            Ok(panic) => std::panic::resume_unwind(panic),
            Err(e) => panic!("{e}"),
        }
    }
    dropped.unwrap();
}

fn unique(tag: &str) -> String {
    format!(
        "{tag}-{}-{}",
        std::process::id(),
        karat_core::random::generate_hash(8).unwrap()
    )
}

/// Bacaan lepas tidak membuka transaksi request dan hanya tercatat sebagai `Detached`.
#[tokio::test]
async fn lepas_tidak_membuka_transaksi_request() {
    let Some(site) = site_with(4).await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    let mut tx = Tx::new(site.pool.clone());
    tx.start_recording();
    let rows = karat_db::detached::sql(&site, &mut tx, "select @@autocommit as a", &[])
        .await
        .unwrap();
    assert_eq!(
        rows[0]["a"],
        Value::Int(1),
        "koneksi lepas harus autocommit"
    );
    assert!(!tx.in_transaction());
    assert_eq!(tx.query_count(), 0);
    assert_eq!(
        tx.stop_recording(),
        [TxEvent::Detached {
            sql: "select @@autocommit as a".into()
        }]
    );
    let pool = karat_db::detached::pool(&site);
    assert_eq!(
        pool.options().get_max_connections(),
        karat_db::detached::MAX_CONNECTIONS
    );
}

/// Tanpa snapshot yang tertinggal: baris yang di-commit koneksi lain di antara dua bacaan lepas terlihat, padahal
/// transaksi request yang sudah membaca (consistent read) tidak melihatnya.
#[tokio::test]
async fn lepas_melihat_commit_terbaru() {
    let Some(site) = site_with(4).await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    let site2 = site.clone();
    with_probe(&site, async move {
        let site = site2;
        let id = unique("lepas");
        let count = "select count(*) as n from karat_detached_probe where id = ?";
        let mut req = Tx::new(site.pool.clone());
        // Transaksi request membuat snapshot lebih dulu.
        let before = karat_db::sql(&mut req, count, &[Value::from(id.as_str())])
            .await
            .unwrap();
        assert_eq!(before[0]["n"], Value::Int(0));
        let first = karat_db::detached::sql(&site, &mut req, count, &[Value::from(id.as_str())])
            .await
            .unwrap();
        assert_eq!(first[0]["n"], Value::Int(0));

        let mut other = Tx::new(site.pool.clone());
        karat_db::execute(
            &mut other,
            "insert into karat_detached_probe (id) values (?)",
            &[Value::from(id.as_str())],
        )
        .await
        .unwrap();
        other.commit_and_chain().await.unwrap();

        let second = karat_db::detached::sql(&site, &mut req, count, &[Value::from(id.as_str())])
            .await
            .unwrap();
        assert_eq!(
            second[0]["n"],
            Value::Int(1),
            "bacaan lepas melihat commit baru"
        );
        let in_tx = karat_db::sql(&mut req, count, &[Value::from(id.as_str())])
            .await
            .unwrap();
        assert_eq!(
            in_tx[0]["n"],
            Value::Int(0),
            "snapshot transaksi request tetap"
        );
        req.rollback_and_chain().await.unwrap();
    })
    .await;
}

/// Pool transaksi berukuran 1 dan sedang dipegang transaksi request: bacaan lepas tetap jalan (pool terpisah,
/// tanpa tunggu melingkar).
#[tokio::test]
async fn lepas_tidak_menunggu_pool_request() {
    let Some(site) = site_with(1).await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    let mut req = Tx::new(site.pool.clone());
    karat_db::sql(&mut req, "select 1 as x", &[]).await.unwrap();
    assert!(req.in_transaction());
    let rows = tokio::time::timeout(
        Duration::from_secs(10),
        karat_db::detached::sql(&site, &mut req, "select 2 as x", &[]),
    )
    .await
    .expect("bacaan lepas tidak boleh menunggu pool request")
    .unwrap();
    assert_eq!(rows[0]["x"], Value::Int(2));
    req.rollback_and_chain().await.unwrap();
}

/// Perekam: `Begin` sebelum statement pertama transaksi, statement tulis ditandai, `Commit`/`Rollback` hanya bila
/// ada transaksi terbuka; mati = tanpa rekaman.
#[tokio::test]
async fn perekam_urutan_transaksi() {
    let Some(site) = site_with(4).await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    let pool = site.pool.clone();
    with_probe(&site, async move {
        let mut tx = Tx::new(pool);
        karat_db::sql(&mut tx, "select 0 as x", &[]).await.unwrap();
        assert!(tx.recorded().is_empty(), "perekam mati tidak mencatat");
        tx.rollback_and_chain().await.unwrap();

        tx.start_recording();
        let id = unique("rekam");
        karat_db::sql(&mut tx, "select 1 as x", &[]).await.unwrap();
        karat_db::execute(
            &mut tx,
            "insert into karat_detached_probe (id) values (?)",
            &[Value::from(id.as_str())],
        )
        .await
        .unwrap();
        tx.savepoint("sp_rekam").await.unwrap();
        tx.rollback_and_chain().await.unwrap();
        tx.commit_and_chain().await.unwrap();
        karat_db::sql(&mut tx, "select 2 as x", &[]).await.unwrap();
        tx.commit_and_chain().await.unwrap();
        let events = tx.stop_recording();
        assert_eq!(
            events,
            [
                TxEvent::Begin,
                TxEvent::Statement {
                    sql: "select 1 as x".into(),
                    write: false
                },
                TxEvent::Statement {
                    sql: "insert into karat_detached_probe (id) values (?)".into(),
                    write: true
                },
                TxEvent::Statement {
                    sql: "savepoint sp_rekam".into(),
                    write: false
                },
                TxEvent::Rollback,
                TxEvent::Begin,
                TxEvent::Statement {
                    sql: "select 2 as x".into(),
                    write: false
                },
                TxEvent::Commit,
            ]
        );
        assert!(tx.recorded().is_empty());
    })
    .await;
}
