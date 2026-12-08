//! Uji integrasi DB dbdiff dan reset (tahap S4, docs/m3/suite.md H6/H8) terhadap MariaDB nyata.
//!
//! Membuat dua DB kecil sementara di server DB site uji: `<db_name>_s4t` (target) dan `<db_name>_s4p` (pristine),
//! lalu menghapusnya lagi. Butuh user dengan hak CREATE/DROP DATABASE (bawaan root oracle):
//!
//! ```text
//! KARAT_TEST_SITES=$PWD/var/sites-karat_m3s04 cargo test -p karat-difftest --test dbdiff_db
//! ```
//!
//! `KARAT_TEST_ADMIN_DB` (bawaan `mysql://root:karat-oracle@<db_host>:<db_port>`) menimpa koneksi admin. Tanpa
//! `KARAT_TEST_SITES` uji dilewati.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_difftest::db::{self, database_name, options_from_site, options_from_url};
use karat_difftest::dbdiff::{self, Snapshot, checksum_all, load_pristine, reset_db};
use karat_difftest::diff::Labels;
use karat_difftest::normalize::SideNorm;
use serde_json::json;
use sqlx::mysql::{MySqlConnectOptions, MySqlConnection};
use std::path::PathBuf;

const SITE: &str = "karat.localhost";

/// Koneksi admin dan nama dasar DB uji; `None` = dilewati.
fn admin() -> Option<(MySqlConnectOptions, String)> {
    let sites = PathBuf::from(std::env::var("KARAT_TEST_SITES").ok()?);
    let site = options_from_site(&sites, SITE).unwrap();
    let base = database_name(&site).unwrap();
    let opts = match std::env::var("KARAT_TEST_ADMIN_DB") {
        Ok(url) => options_from_url(&url).unwrap(),
        Err(_) => options_from_url(&format!(
            "mysql://root:karat-oracle@{}:{}",
            site.get_host(),
            site.get_port()
        ))
        .unwrap(),
    };
    Some((opts, base))
}

async fn exec(conn: &mut MySqlConnection, sql: &str) {
    sqlx::raw_sql(sqlx::AssertSqlSafe(sql.to_owned()))
        .execute(&mut *conn)
        .await
        .unwrap_or_else(|e| panic!("{sql}: {e}"));
}

/// Skema kecil: tabel dengan FK, tabel tanpa perubahan, dan SEQUENCE.
async fn create(conn: &mut MySqlConnection, db: &str) {
    exec(conn, &format!("DROP DATABASE IF EXISTS `{db}`")).await;
    exec(conn, &format!("CREATE DATABASE `{db}`")).await;
    exec(
        conn,
        &format!(
            "CREATE TABLE `{db}`.`tabParent` (name VARCHAR(40) PRIMARY KEY, qty INT, creation DATETIME(6)) \
             ENGINE=InnoDB; \
             CREATE TABLE `{db}`.`tabChild` (name VARCHAR(40) PRIMARY KEY, parent VARCHAR(40), idx INT, \
             FOREIGN KEY (parent) REFERENCES `{db}`.`tabParent` (name)) ENGINE=InnoDB; \
             CREATE TABLE `{db}`.`tabSeries` (name VARCHAR(100) PRIMARY KEY, current INT NOT NULL DEFAULT 0) \
             ENGINE=InnoDB; \
             CREATE TABLE `{db}`.`tabQuiet` (name VARCHAR(40) PRIMARY KEY) ENGINE=InnoDB; \
             CREATE SEQUENCE `{db}`.`kt_seq` START WITH 1 INCREMENT BY 1 CACHE 0 ENGINE=InnoDB; \
             INSERT INTO `{db}`.`tabParent` VALUES ('p1', 1, '2026-12-08 10:00:00'), ('p2', 2, '2026-12-08 10:00:01'); \
             INSERT INTO `{db}`.`tabChild` VALUES ('c1', 'p1', 1); \
             INSERT INTO `{db}`.`tabSeries` VALUES ('KT-', 2); \
             INSERT INTO `{db}`.`tabQuiet` VALUES ('q');"
        ),
    )
    .await;
}

#[tokio::test]
async fn reset_restores_changed_tables_and_sequences() {
    let Some((opts, base)) = admin() else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    let (target, pristine) = (format!("{base}_s4t"), format!("{base}_s4p"));
    let mut conn = db::connect(&opts).await.unwrap();
    create(&mut conn, &pristine).await;
    create(&mut conn, &target).await;
    let p = load_pristine(&mut conn, &pristine).await.unwrap();
    assert_eq!(p.sums.tables.len(), 5);
    assert!(p.sums.sequences.contains("kt_seq"));
    assert_eq!(p.seq_next.get("kt_seq").map(String::as_str), Some("1"));

    // Sama persis: tidak ada yang dipulihkan.
    let st = reset_db(&mut conn, &target, &p).await.unwrap();
    assert!(st.tables.is_empty() && st.sequences.is_empty(), "{st:?}");

    // Ubah isi (termasuk baris anak ber-FK dan counter) dan majukan sequence.
    exec(
        &mut conn,
        &format!(
            "UPDATE `{target}`.`tabSeries` SET current = 9; \
             DELETE FROM `{target}`.`tabChild`; DELETE FROM `{target}`.`tabParent` WHERE name = 'p1'; \
             INSERT INTO `{target}`.`tabParent` VALUES ('p3', 3, NOW(6)); \
             SELECT NEXTVAL(`{target}`.`kt_seq`); SELECT NEXTVAL(`{target}`.`kt_seq`);"
        ),
    )
    .await;
    let mut st = reset_db(&mut conn, &target, &p).await.unwrap();
    st.tables.sort();
    assert_eq!(st.tables, ["tabChild", "tabParent", "tabSeries"]);
    assert_eq!(st.sequences, ["kt_seq"]);
    let after = checksum_all(&mut conn, Some(&target)).await.unwrap();
    assert_eq!(after.tables, p.sums.tables);
    let next: i64 = sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        "SELECT NEXTVAL(`{target}`.`kt_seq`)"
    )))
    .fetch_one(&mut conn)
    .await
    .map(|r| sqlx::Row::get::<i64, _>(&r, 0))
    .unwrap();
    assert_eq!(next, 1, "sequence dimulai ulang dari nilai pristine");

    // DDL (tabel baru) ditolak; target = pristine ditolak.
    exec(
        &mut conn,
        &format!("CREATE TABLE `{target}`.`tabNew` (name VARCHAR(10)) ENGINE=InnoDB"),
    )
    .await;
    let e = reset_db(&mut conn, &target, &p)
        .await
        .unwrap_err()
        .to_string();
    assert!(e.contains("tabNew"), "{e}");
    assert!(reset_db(&mut conn, &pristine, &p).await.is_err());

    exec(&mut conn, &format!("DROP DATABASE `{target}`")).await;
    exec(&mut conn, &format!("DROP DATABASE `{pristine}`")).await;
}

#[tokio::test]
async fn snapshot_delta_sees_only_changes_since_begin() {
    let Some((opts, base)) = admin() else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    let db_name = format!("{base}_s4d");
    let mut admin = db::connect(&opts).await.unwrap();
    create(&mut admin, &db_name).await;
    let target = opts.clone().database(&db_name);
    let snap = Snapshot::begin(&target).await.unwrap();
    let mut conn = db::connect(&target).await.unwrap();
    exec(
        &mut conn,
        "UPDATE `tabSeries` SET current = current + 1; \
         INSERT INTO `tabParent` VALUES ('p3', 3, '2026-12-08 10:00:02'); \
         SELECT NEXTVAL(`kt_seq`);",
    )
    .await;
    let d = snap.finish(&mut conn).await.unwrap();
    let mut changed: Vec<&str> = d.tables.keys().map(String::as_str).collect();
    changed.sort_unstable();
    assert_eq!(changed, ["kt_seq", "tabParent", "tabSeries"]);
    let p = &d.tables["tabParent"];
    assert!(p.removed.is_empty());
    assert_eq!(p.added.len(), 1);
    assert_eq!(p.added[0].values["name"], json!("p3"));
    let s = &d.tables["tabSeries"];
    assert_eq!(s.removed[0].values["current"], json!("2"));
    assert_eq!(s.added[0].values["current"], json!("3"));
    assert!(!d.tables.contains_key("tabQuiet"));

    // dbdiff penuh: DB uji vs DB segar dari skema yang sama. Yang berbeda hanya tabel yang diubah di atas.
    let fresh = format!("{base}_s4e");
    create(&mut admin, &fresh).await;
    let mut other = db::connect(&opts.clone().database(&fresh)).await.unwrap();
    let labels = Labels {
        a: "uji",
        b: "segar",
    };
    let cfg = dbdiff::Config::default();
    let rep = dbdiff::full(
        [&mut conn, &mut other],
        &cfg,
        [SideNorm::default(), SideNorm::default()],
        None,
        labels,
    )
    .await
    .unwrap();
    assert_eq!(rep.tables, 5);
    assert_eq!(rep.differing, ["kt_seq", "tabParent", "tabSeries"]);
    let text = rep.lines.join("\n");
    assert!(text.contains("dbdiff[tabSeries]"), "{text}");
    // Tabel `exclude` tidak dibandingkan isinya, tetapi dicatat.
    let cfg: dbdiff::Config = serde_yaml_ng::from_str(
        "tables: { kt_seq: { exclude: true, reason: r }, tabParent: { exclude: true, reason: r }, \
         tabSeries: { exclude_columns: [current], reason: r } }",
    )
    .unwrap();
    let rep = dbdiff::full(
        [&mut conn, &mut other],
        &cfg,
        [SideNorm::default(), SideNorm::default()],
        None,
        labels,
    )
    .await
    .unwrap();
    assert!(rep.ok(), "{:?}", rep.lines);
    assert_eq!(rep.excluded, ["kt_seq", "tabParent"]);
    exec(&mut admin, &format!("DROP DATABASE `{fresh}`")).await;

    exec(&mut admin, &format!("DROP DATABASE `{db_name}`")).await;
}
