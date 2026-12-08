//! `karat_db::detached` dan perekam statement `Tx` (M3-D5, gaps G2) terhadap DB nyata.
//!
//! Butuh DB pribadi berisi snapshot (bukan `karat_dev`); tabel `karat_detached_probe` dibuat bila belum ada:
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
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

const SITE: &str = "karat.localhost";

async fn site_with(max_connections: u32) -> Option<Arc<Site>> {
    let sites = std::env::var("KARAT_TEST_SITES").ok()?;
    let sites = karat_db::Sites::with_max_connections(PathBuf::from(sites), max_connections);
    let site = sites.get(SITE).await.unwrap();
    let mut tx = Tx::new(site.pool.clone());
    karat_db::execute(
        &mut tx,
        "create table if not exists karat_detached_probe (id varchar(140) primary key)",
        &[],
    )
    .await
    .unwrap();
    tx.commit_and_chain().await.unwrap();
    Some(site)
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
    let mut tx = Tx::new(site.pool.clone());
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
}
