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
use karat_difftest::dbdiff::{
    self, DbFacts, ResetError, Snapshot, TableAction, checksum_all, execute_reset, load_pristine,
    plan_reset, reset_db, verify_reset,
};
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

/// Reset sadar-skema (S2, customize.md H-C1, ci.md 7.2 O1): sisip baris, ADD COLUMN, ADD INDEX, dan MODIFY dipulihkan
/// (DML atau rebuild `CREATE TABLE … LIKE`), tabel ekstra gagal `Plan` (pemanggil jatuh ke pemulihan penuh); uji mutasi:
/// eksekusi yang melewatkan satu tabel gagal verifikasi dan `verify_reset` (`--verify-only`) menolak DB itu.
#[tokio::test]
async fn reset_schema_aware_rebuild_and_mutation() {
    let Some((opts, base)) = admin() else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    let (target, pristine) = (format!("{base}_s2rt"), format!("{base}_s2rp"));
    let mut conn = db::connect(&opts).await.unwrap();
    create(&mut conn, &pristine).await;
    create(&mut conn, &target).await;
    let p = load_pristine(&mut conn, &pristine).await.unwrap();
    verify_reset(&mut conn, &target, &p).await.unwrap();

    exec(
        &mut conn,
        &format!(
            "INSERT INTO `{target}`.`tabQuiet` VALUES ('q2'); \
             ALTER TABLE `{target}`.`tabQuiet` ADD COLUMN custom_x VARCHAR(140); \
             ALTER TABLE `{target}`.`tabSeries` ADD INDEX `current` (current); \
             ALTER TABLE `{target}`.`tabSeries` MODIFY name VARCHAR(140) NOT NULL; \
             UPDATE `{target}`.`tabParent` SET qty = 7 WHERE name = 'p2';"
        ),
    )
    .await;
    let e = verify_reset(&mut conn, &target, &p)
        .await
        .unwrap_err()
        .to_string();
    assert!(
        e.contains("tabQuiet: Rebuild") && e.contains("tabParent: Dml"),
        "{e}"
    );
    let now = DbFacts::load(&mut conn, &target).await.unwrap();
    let plan: Vec<(String, TableAction)> = plan_reset(&now, &p.facts())
        .into_iter()
        .filter(|(_, a)| *a != TableAction::Skip)
        .collect();
    assert_eq!(
        plan,
        [
            ("tabParent".to_owned(), TableAction::Dml),
            ("tabQuiet".to_owned(), TableAction::Rebuild),
            ("tabSeries".to_owned(), TableAction::Rebuild),
        ]
    );
    // Uji mutasi: eksekutor yang melewatkan tabQuiet gagal verifikasi akhir, dan --verify-only menolak hasilnya.
    let skip_one: Vec<(String, TableAction)> = plan
        .iter()
        .filter(|(t, _)| t != "tabQuiet")
        .cloned()
        .collect();
    let e = execute_reset(&mut conn, &target, &p, &skip_one)
        .await
        .unwrap_err();
    assert!(matches!(e, ResetError::Verify { .. }), "{e}");
    assert!(e.to_string().contains("tabQuiet"), "{e}");
    assert!(verify_reset(&mut conn, &target, &p).await.is_err());

    let mut st = reset_db(&mut conn, &target, &p).await.unwrap();
    st.rebuilt.sort();
    assert_eq!(st.rebuilt, ["tabQuiet"]);
    assert!(st.tables.is_empty(), "{st:?}");
    verify_reset(&mut conn, &target, &p).await.unwrap();
    let after = DbFacts::load(&mut conn, &target).await.unwrap();
    assert_eq!(after.schema, p.schema);
    assert_eq!(after.sums.tables, p.sums.tables);

    // Tabel ekstra (DocType baru = M6): Plan, DB tidak disentuh.
    exec(
        &mut conn,
        &format!(
            "CREATE TABLE `{target}`.`tabExtra` (name VARCHAR(10)) ENGINE=InnoDB; \
             UPDATE `{target}`.`tabParent` SET qty = 8 WHERE name = 'p2';"
        ),
    )
    .await;
    let e = reset_db(&mut conn, &target, &p).await.unwrap_err();
    assert!(matches!(e, ResetError::Plan { .. }), "{e}");
    assert!(
        e.to_string().contains("tabExtra: tabel di luar pristine"),
        "{e}"
    );
    let qty: i32 = sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        "SELECT qty FROM `{target}`.`tabParent` WHERE name = 'p2'"
    )))
    .fetch_one(&mut conn)
    .await
    .map(|r| sqlx::Row::get::<i32, _>(&r, 0))
    .unwrap();
    assert_eq!(qty, 8, "Plan gagal sebelum menulis apa pun");
    // Pagar oracle hidup: DB bukan karat_* tanpa token jendela.
    let e = reset_db(&mut conn, "_3e18feedbeef0000", &p)
        .await
        .unwrap_err();
    assert!(e.to_string().starts_with("TIDAK-DIJALANKAN"), "{e}");

    exec(&mut conn, &format!("DROP DATABASE `{target}`")).await;
    exec(&mut conn, &format!("DROP DATABASE `{pristine}`")).await;
}

/// `kill_idle_trx` (S2, plan 3.2 O1): koneksi lain yang tidur dengan transaksi terbuka memegang kunci baris tabel yang
/// akan dipulihkan; reset memutusnya lebih dulu, jadi `DELETE` tidak menunggu `innodb_lock_wait_timeout`.
#[tokio::test]
async fn reset_kills_idle_transaction_holding_locks() {
    let Some((opts, base)) = admin() else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    let (target, pristine) = (format!("{base}_s2kt"), format!("{base}_s2kp"));
    let mut conn = db::connect(&opts).await.unwrap();
    create(&mut conn, &pristine).await;
    create(&mut conn, &target).await;
    let p = load_pristine(&mut conn, &pristine).await.unwrap();
    // Perubahan ter-commit (checksum beda -> Dml), lalu koneksi lain mengunci baris lain tabel yang sama dan tidur.
    exec(
        &mut conn,
        &format!("INSERT INTO `{target}`.`tabQuiet` VALUES ('q2')"),
    )
    .await;
    let mut idle = db::connect(&opts.clone().database(&target)).await.unwrap();
    exec(
        &mut idle,
        "START TRANSACTION; UPDATE `tabQuiet` SET name = 'q-terkunci' WHERE name = 'q';",
    )
    .await;
    // `information_schema.INNODB_TRX` dibaca dari cache InnoDB yang tidak diperbarui bila pembacaan sebelumnya baru
    // ±100 ms lalu (terukur G3 di MariaDB 11.8 oracle: transaksi berumur 48-79 ms belum terlihat, 200 ms terlihat).
    // Uji lain di berkas ini memanggil `reset_db` -> `kill_idle_trx` serentak, jadi cache bisa diisi tepat sebelum
    // transaksi di atas dimulai dan `kill_idle_trx` tidak melihatnya (run `ci.sh full` G3 20261218T165509Z: DELETE
    // menunggu 1205). Transaksi bocor yang sungguhan berumur paling tidak satu langkah skenario.
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    let t0 = std::time::Instant::now();
    let st = reset_db(&mut conn, &target, &p).await.unwrap();
    assert_eq!(st.tables, ["tabQuiet"], "{st:?}");
    assert!(
        t0.elapsed() < std::time::Duration::from_secs(20),
        "reset menunggu kunci {:?}",
        t0.elapsed()
    );
    // Koneksi yang diputus tidak bisa dipakai lagi.
    assert!(sqlx::raw_sql("SELECT 1").execute(&mut idle).await.is_err());
    verify_reset(&mut conn, &target, &p).await.unwrap();
    exec(&mut conn, &format!("DROP DATABASE `{target}`")).await;
    exec(&mut conn, &format!("DROP DATABASE `{pristine}`")).await;
}

/// `SchemaDump::load` (S2, M5-D18): dua DB berskema sama memberi dump sama; index baru, `MODIFY`, dan `ADD COLUMN`
/// terlihat di skema walau `CHECKSUM TABLE` index tidak berubah (customize.md H-C2); MyISAM terdeteksi (W4).
#[tokio::test]
async fn schema_dump_detects_index_modify_add_column() {
    use karat_difftest::schema::SchemaDump;
    let Some((opts, base)) = admin() else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    let (a, b) = (format!("{base}_s2sa"), format!("{base}_s2sb"));
    let mut conn = db::connect(&opts).await.unwrap();
    create(&mut conn, &a).await;
    create(&mut conn, &b).await;
    let da = SchemaDump::load(&mut conn, &a).await.unwrap();
    let db_ = SchemaDump::load(&mut conn, &b).await.unwrap();
    assert_eq!(da, db_, "nama DB tidak ikut dump");
    assert_eq!(da.tables.len(), 5);
    assert_eq!(da.tables["kt_seq"].table_type, "SEQUENCE");
    assert!(da.objects.is_empty());
    assert!(da.non_transactional().is_empty());
    let parent = &da.tables["tabParent"];
    assert_eq!(parent.columns.len(), 3);
    assert_eq!(parent.columns[0].name, "name");
    assert_eq!(parent.columns[0].key, "PRI");
    assert!(!parent.columns[0].nullable);
    assert_eq!(parent.indexes["PRIMARY"][0].column, "name");
    assert_eq!(da.tables["tabChild"].foreign_keys.len(), 1);

    let sums = checksum_all(&mut conn, Some(&b)).await.unwrap();
    exec(
        &mut conn,
        &format!(
            "ALTER TABLE `{b}`.`tabQuiet` ADD INDEX `qi` (name); \
             ALTER TABLE `{b}`.`tabSeries` MODIFY current BIGINT NOT NULL DEFAULT 0;"
        ),
    )
    .await;
    // Index saja: checksum tabQuiet tetap, skema berubah.
    let sums2 = checksum_all(&mut conn, Some(&b)).await.unwrap();
    assert_eq!(sums.tables["tabQuiet"], sums2.tables["tabQuiet"]);
    exec(
        &mut conn,
        &format!("ALTER TABLE `{b}`.`tabQuiet` ENGINE=MyISAM"),
    )
    .await;
    let d2 = SchemaDump::load(&mut conn, &b).await.unwrap();
    let text: Vec<String> = da.diff(&d2).iter().map(ToString::to_string).collect();
    assert!(
        text.iter().any(|t| t == "index `tabQuiet`.`qi` hanya di B"),
        "{text:?}"
    );
    assert!(
        text.iter().any(
            |t| t.starts_with("kolom `tabSeries`.`current`: A `int(11) NOT NULL")
                && t.contains("B `bigint(20) NOT NULL")
        ),
        "{text:?}"
    );
    assert!(
        text.iter()
            .any(|t| t.starts_with("tabel `tabQuiet` engine: A `InnoDB`, B `MyISAM`")),
        "{text:?}"
    );
    assert_eq!(
        d2.non_transactional().into_iter().collect::<Vec<_>>(),
        ["tabQuiet"]
    );
    assert_ne!(da.fingerprints()["tabQuiet"], d2.fingerprints()["tabQuiet"]);
    assert_eq!(
        da.fingerprints()["tabParent"],
        d2.fingerprints()["tabParent"]
    );
    exec(&mut conn, &format!("DROP DATABASE `{a}`")).await;
    exec(&mut conn, &format!("DROP DATABASE `{b}`")).await;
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
        karat_difftest::runner::DEFAULT_TS_TOLERANCE as f64,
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
        karat_difftest::runner::DEFAULT_TS_TOLERANCE as f64,
    )
    .await
    .unwrap();
    assert!(rep.ok(), "{:?}", rep.lines);
    assert_eq!(rep.excluded, ["kt_seq", "tabParent"]);
    // M5 S2: index saja (checksum sama) tetap terlihat di dbdiff penuh lewat skema.
    exec(
        &mut admin,
        &format!("ALTER TABLE `{fresh}`.`tabQuiet` ADD INDEX `qi` (name)"),
    )
    .await;
    let rep = dbdiff::full(
        [&mut conn, &mut other],
        &cfg,
        [SideNorm::default(), SideNorm::default()],
        None,
        labels,
        karat_difftest::runner::DEFAULT_TS_TOLERANCE as f64,
    )
    .await
    .unwrap();
    assert_eq!(
        rep.lines,
        ["dbdiff skema (A = uji, B = segar): index `tabQuiet`.`qi` hanya di B"]
    );
    exec(&mut admin, &format!("DROP DATABASE `{fresh}`")).await;

    exec(&mut admin, &format!("DROP DATABASE `{db_name}`")).await;
}

/// W4 (ci.md 2.4/7.6): tabel MyISAM tidak tunduk ke snapshot konsisten, jadi isi "sebelum"-nya dibaca saat `begin`.
/// Mode `Report`: selisihnya benar tetapi di `Delta::report` (compare_report memberi baris laporan); mode `Gate`: ikut
/// `Delta::tables`. Tanpa pembacaan saat `begin` selisih MyISAM selalu kosong (ci.md 3.6).
#[tokio::test]
async fn snapshot_myisam_report_and_gate() {
    use karat_difftest::dbdiff::{Delta, MyisamMode, compare_report};
    let Some((opts, base)) = admin() else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    let db_name = format!("{base}_s2my");
    let mut admin = db::connect(&opts).await.unwrap();
    create(&mut admin, &db_name).await;
    exec(
        &mut admin,
        &format!(
            "CREATE TABLE `{db_name}`.`tabError Log` (name VARCHAR(40) PRIMARY KEY, error TEXT) ENGINE=MyISAM"
        ),
    )
    .await;
    let target = opts.clone().database(&db_name);
    let mut deltas: Vec<Delta> = Vec::new();
    for (mode, n) in [(MyisamMode::Report, "e1"), (MyisamMode::Gate, "e2")] {
        let snap = dbdiff::Snapshot::begin_with(&target, mode).await.unwrap();
        assert!(snap.non_transactional().contains("tabError Log"));
        let mut conn = db::connect(&target).await.unwrap();
        exec(
            &mut conn,
            &format!(
                "INSERT INTO `tabError Log` VALUES ('{n}', 'x'); INSERT INTO `tabQuiet` VALUES ('{n}');"
            ),
        )
        .await;
        let d = snap.finish(&mut conn).await.unwrap();
        assert!(d.tables.contains_key("tabQuiet"));
        let (inside, other) = match mode {
            MyisamMode::Report => (&d.report, &d.tables),
            MyisamMode::Gate => (&d.tables, &d.report),
        };
        let e = &inside["tabError Log"];
        assert!(e.removed.is_empty(), "{mode:?}");
        assert_eq!(e.added.len(), 1, "{mode:?}: baris MyISAM terlihat");
        assert_eq!(e.added[0].values["name"], json!(n));
        assert!(!other.contains_key("tabError Log"), "{mode:?}");
        deltas.push(d);
    }
    // Laporan: dua sisi dengan baris MyISAM berbeda memberi baris `myisam laporan`, sisi sama tidak.
    let mut report = Delta::default();
    report.report = deltas[0].report.clone();
    let mut report_b = Delta::default();
    report_b.report.insert(
        "tabError Log".into(),
        deltas[1].tables["tabError Log"].clone(),
    );
    let labels = Labels { a: "A", b: "B" };
    let cfg = dbdiff::Config::default();
    let (mut na, mut nb) = (SideNorm::default(), SideNorm::default());
    let lines = compare_report(
        [&report, &report_b],
        &cfg,
        [&mut na, &mut nb],
        None,
        labels,
        karat_difftest::runner::DEFAULT_TS_TOLERANCE as f64,
    );
    assert!(
        !lines.is_empty() && lines.iter().all(|l| l.starts_with("myisam laporan: ")),
        "{lines:?}"
    );
    let (mut na, mut nb) = (SideNorm::default(), SideNorm::default());
    assert!(
        compare_report(
            [&report, &report],
            &cfg,
            [&mut na, &mut nb],
            None,
            labels,
            karat_difftest::runner::DEFAULT_TS_TOLERANCE as f64,
        )
        .is_empty()
    );
    exec(&mut admin, &format!("DROP DATABASE `{db_name}`")).await;
}

/// K14: aturan `full` tabSessions dari `scenarios/write/dbdiff.yaml` lewat jalur dbdiff penuh sungguhan (fetch_rows,
/// checksum). Dua DB dengan sesi yang sama kecuali sid (sessions.py: hash_sid), session_ip, dan timestamp: lulus.
/// Sesi tambahan atau user lain tetap terdeteksi.
#[tokio::test]
async fn full_dbdiff_tabsessions_rule_from_dbdiff_yaml() {
    let Some((opts, base)) = admin() else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../scenarios");
    let cfg = dbdiff::Config::load(&root).unwrap();
    let (a, b) = (format!("{base}_s18a"), format!("{base}_s18b"));
    let mut admin = db::connect(&opts).await.unwrap();
    let session = |sid: &str, user: &str, ip: &str, ts: &str| {
        format!(
            "('{user}', '{sid}', '{{\"creation\":\"{ts}.100000\",\"full_name\":null,\"last_updated\":\"{ts}.100000\",\
             \"session_expiry\":\"170:00:00\",\"session_ip\":\"{ip}\",\"user\":\"{user}\",\"user_agent\":\"curl/7.81.0\",\
             \"user_type\":\"System User\"}}', NULL, '{ts}.200000', 'Active')"
        )
    };
    let sid = |c: char| c.to_string().repeat(64);
    for (db, rows) in [
        (
            &a,
            [
                session(
                    &sid('e'),
                    "Administrator",
                    "127.0.0.1",
                    "2026-12-08 10:00:00",
                ),
                session(
                    &sid('1'),
                    "user_limited@example.com",
                    "127.0.0.1",
                    "2026-12-08 10:00:05",
                ),
            ],
        ),
        (
            &b,
            [
                session(
                    &sid('2'),
                    "Administrator",
                    "127.0.0.2",
                    "2026-12-08 11:30:00",
                ),
                session(
                    &sid('f'),
                    "user_limited@example.com",
                    "127.0.0.2",
                    "2026-12-08 11:30:07",
                ),
            ],
        ),
    ] {
        exec(&mut admin, &format!("DROP DATABASE IF EXISTS `{db}`")).await;
        exec(&mut admin, &format!("CREATE DATABASE `{db}`")).await;
        exec(
            &mut admin,
            &format!(
                "CREATE TABLE `{db}`.`tabSessions` (`user` varchar(255) DEFAULT NULL, `sid` varchar(255) DEFAULT NULL, \
                 `sessiondata` longtext DEFAULT NULL, `ipaddress` varchar(16) DEFAULT NULL, \
                 `lastupdate` datetime(6) DEFAULT NULL, `status` varchar(20) DEFAULT NULL, KEY `sid` (`sid`)) \
                 ENGINE=InnoDB; INSERT INTO `{db}`.`tabSessions` VALUES {}",
                rows.join(", ")
            ),
        )
        .await;
    }
    let mut ca = db::connect(&opts.clone().database(&a)).await.unwrap();
    let mut cb = db::connect(&opts.clone().database(&b)).await.unwrap();
    let labels = Labels {
        a: "oracle",
        b: "karat",
    };
    let run = async |ca: &mut MySqlConnection, cb: &mut MySqlConnection, cfg: &dbdiff::Config| {
        // Sisi B sengaja 90 menit lebih lambat (normalisasi `<TSn>` K14), jadi cek pergeseran L7-05 dimatikan di
        // sini; cek itu diuji `dbdiff::tests::full_table_reports_timestamp_drift`.
        dbdiff::full(
            [ca, cb],
            cfg,
            [SideNorm::default(), SideNorm::default()],
            None,
            labels,
            f64::INFINITY,
        )
        .await
        .unwrap()
    };
    let rep = run(&mut ca, &mut cb, &cfg).await;
    assert_eq!(rep.tables, 1);
    assert!(rep.ok(), "{:?}", rep.lines);
    // Tanpa aturan dbdiff.yaml: sid dan IP membuat tabel berbeda.
    let rep = run(&mut ca, &mut cb, &dbdiff::Config::default()).await;
    assert_eq!(rep.differing, ["tabSessions"], "{:?}", rep.lines);

    // Sesi tambahan di satu sisi tetap terdeteksi.
    exec(
        &mut cb,
        &format!(
            "INSERT INTO `tabSessions` VALUES {}",
            session(
                &sid('3'),
                "Administrator",
                "127.0.0.2",
                "2026-12-08 11:31:00"
            )
        ),
    )
    .await;
    let rep = run(&mut ca, &mut cb, &cfg).await;
    assert_eq!(rep.differing, ["tabSessions"], "{:?}", rep.lines);

    // Jumlah sama tetapi user lain: tetap terdeteksi.
    exec(
        &mut cb,
        &format!(
            "DELETE FROM `tabSessions` WHERE sid = '{}'; \
             UPDATE `tabSessions` SET user = 'user_perm@example.com', \
             sessiondata = REPLACE(sessiondata, 'user_limited@', 'user_perm@') WHERE sid = '{}'",
            sid('3'),
            sid('f')
        ),
    )
    .await;
    let rep = run(&mut ca, &mut cb, &cfg).await;
    assert_eq!(rep.differing, ["tabSessions"], "{:?}", rep.lines);
    let text = rep.lines.join("\n");
    assert!(text.contains("user_perm@example.com"), "{text}");

    drop((ca, cb));
    exec(&mut admin, &format!("DROP DATABASE `{a}`")).await;
    exec(&mut admin, &format!("DROP DATABASE `{b}`")).await;
}
