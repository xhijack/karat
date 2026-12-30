//! DB integration tests of dbdiff and reset (stage S4, docs/m3/suite.md H6/H8) against a real MariaDB.
//!
//! They create two small temporary DBs on the DB server of the test site: `<db_name>_s4t` (target) and
//! `<db_name>_s4p` (pristine), and drop them afterwards. They need a user with CREATE/DROP DATABASE rights
//! (default: oracle root):
//!
//! ```text
//! KARAT_TEST_SITES=$PWD/var/sites-karat_m3s04 cargo test -p karat-difftest --test dbdiff_db
//! ```
//!
//! `KARAT_TEST_ADMIN_DB` (default `mysql://root:karat-oracle@<db_host>:<db_port>`) overrides the admin connection.
//! Without `KARAT_TEST_SITES` the tests are skipped.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_difftest::db::{self, database_name, options_from_site, options_from_url};
use karat_difftest::dbdiff::{
    self, DbFacts, ResetError, Snapshot, TableAction, check_fresh_pristine, checksum_all,
    execute_reset, insert_seed, load_pristine, plan_reset, refresh_stats, reset_db, verify_reset,
};
use karat_difftest::diff::Labels;
use karat_difftest::normalize::SideNorm;
use karat_difftest::scenario::SeedRow;
use serde_json::json;
use sqlx::mysql::{MySqlConnectOptions, MySqlConnection};
use std::path::PathBuf;

const SITE: &str = "karat.localhost";

/// Admin connection and base name of the test DBs; `None` = skipped.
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

/// Small schema: a table with an FK, a table without changes, and a SEQUENCE.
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
        eprintln!("KARAT_TEST_SITES is not set, skipped");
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

    // Exactly equal: nothing is restored.
    let st = reset_db(&mut conn, &target, &p).await.unwrap();
    assert!(st.tables.is_empty() && st.sequences.is_empty(), "{st:?}");

    // Change the contents (including child rows with an FK and a counter) and advance the sequence.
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
    assert_eq!(next, 1, "sequence restarts from the pristine value");

    // A new table that does not belong to a DocType is rejected; target = pristine is rejected.
    exec(
        &mut conn,
        &format!("CREATE TABLE `{target}`.`__kt_new` (name VARCHAR(10)) ENGINE=InnoDB"),
    )
    .await;
    let e = reset_db(&mut conn, &target, &p)
        .await
        .unwrap_err()
        .to_string();
    assert!(e.contains("__kt_new"), "{e}");
    assert!(reset_db(&mut conn, &pristine, &p).await.is_err());

    exec(&mut conn, &format!("DROP DATABASE `{target}`")).await;
    exec(&mut conn, &format!("DROP DATABASE `{pristine}`")).await;
}

/// K-M6-147: statistics that do not describe the content of a table are calculated again, the others are left alone.
/// `STATS_AUTO_RECALC=0` keeps the stored estimate of `tabStale` at the empty table, so the test does not depend on
/// the background thread of InnoDB; a MyISAM table has no stored statistics.
#[tokio::test]
async fn refresh_stats_analyzes_only_stale_tables() {
    let Some((opts, base)) = admin() else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let target = format!("{base}_s4st");
    let mut conn = db::connect(&opts).await.unwrap();
    exec(
        &mut conn,
        &format!(
            "DROP DATABASE IF EXISTS `{target}`; CREATE DATABASE `{target}`; \
             CREATE TABLE `{target}`.`tabStale` (name VARCHAR(40) PRIMARY KEY) ENGINE=InnoDB STATS_AUTO_RECALC=0; \
             CREATE TABLE `{target}`.`tabRight` (name VARCHAR(40) PRIMARY KEY) ENGINE=InnoDB STATS_AUTO_RECALC=0; \
             CREATE TABLE `{target}`.`tabOther` (name VARCHAR(40) PRIMARY KEY) ENGINE=MyISAM; \
             INSERT INTO `{target}`.`tabStale` VALUES ('a'), ('b'), ('c'); \
             INSERT INTO `{target}`.`tabOther` VALUES ('a'), ('b'), ('c');"
        ),
    )
    .await;
    let tables = ["tabStale", "tabRight", "tabOther", "tabMissing"].map(str::to_owned);
    let first = refresh_stats(&mut conn, &target, &tables).await.unwrap();
    assert_eq!(first, ["tabStale"]);
    let stored: i64 = sqlx::query_scalar(
        "SELECT CAST(n_rows AS SIGNED) FROM mysql.innodb_table_stats WHERE database_name = ? AND table_name = 'tabStale'",
    )
    .bind(&target)
    .fetch_one(&mut conn)
    .await
    .unwrap();
    assert_eq!(stored, 3);
    let again = refresh_stats(&mut conn, &target, &tables).await.unwrap();
    assert!(again.is_empty(), "{again:?}");
    exec(&mut conn, &format!("DROP DATABASE `{target}`")).await;
}

/// Schema-aware reset (S2, customize.md H-C1, ci.md 7.2 O1): inserted rows, ADD COLUMN, ADD INDEX, and MODIFY are
/// restored (DML or a `CREATE TABLE … LIKE` rebuild), objects that do not belong to a DocType fail with `Plan` (the
/// caller falls back to a full restore); mutation test: an execution that skips one table fails verification and
/// `verify_reset` (`--verify-only`) rejects that DB.
#[tokio::test]
async fn reset_schema_aware_rebuild_and_mutation() {
    let Some((opts, base)) = admin() else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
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
    // Mutation test: an executor that skips tabQuiet fails the final verification, and --verify-only rejects the
    // result.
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

    // An extra table next to the table of a new DocType: Plan, the DB is not touched (nor partially DROPped).
    exec(
        &mut conn,
        &format!(
            "CREATE TABLE `{target}`.`extra` (name VARCHAR(10)) ENGINE=InnoDB; \
             CREATE TABLE `{target}`.`tabKT6 Baru` (name VARCHAR(10)) ENGINE=InnoDB; \
             UPDATE `{target}`.`tabParent` SET qty = 8 WHERE name = 'p2';"
        ),
    )
    .await;
    let e = reset_db(&mut conn, &target, &p).await.unwrap_err();
    assert!(matches!(e, ResetError::Plan { .. }), "{e}");
    assert!(
        e.to_string().contains("extra: table outside pristine") && !e.to_string().contains("KT6"),
        "{e}"
    );
    let now = DbFacts::load(&mut conn, &target).await.unwrap();
    assert!(now.schema.tables.contains_key("tabKT6 Baru"));
    let qty: i32 = sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        "SELECT qty FROM `{target}`.`tabParent` WHERE name = 'p2'"
    )))
    .fetch_one(&mut conn)
    .await
    .map(|r| sqlx::Row::get::<i32, _>(&r, 0))
    .unwrap();
    assert_eq!(qty, 8, "Plan fails before anything is written");
    // Live oracle guard: a DB that is not karat_* without a window token.
    let e = reset_db(&mut conn, "_3e18feedbeef0000", &p)
        .await
        .unwrap_err();
    assert!(e.to_string().starts_with("NOT-RUN"), "{e}");

    exec(&mut conn, &format!("DROP DATABASE `{target}`")).await;
    exec(&mut conn, &format!("DROP DATABASE `{pristine}`")).await;
}

/// M6 V8: tables and sequences of a DocType born after pristine are DROPped, together with DML and rebuilds of
/// other tables; the final checksums and fingerprints equal pristine. A new table with a foreign key to a pristine
/// table goes too.
#[tokio::test]
async fn reset_drops_born_doctype_tables() {
    let Some((opts, base)) = admin() else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let (target, pristine) = (format!("{base}_v8t"), format!("{base}_v8p"));
    let mut conn = db::connect(&opts).await.unwrap();
    create(&mut conn, &pristine).await;
    create(&mut conn, &target).await;
    let p = load_pristine(&mut conn, &pristine).await.unwrap();
    let snap = Snapshot::begin(&opts.clone().database(&target))
        .await
        .unwrap();
    exec(
        &mut conn,
        &format!(
            "CREATE TABLE `{target}`.`tabKT6 Baru` (name VARCHAR(40) PRIMARY KEY, parent VARCHAR(40), \
             FOREIGN KEY (parent) REFERENCES `{target}`.`tabParent` (name)) ENGINE=InnoDB; \
             INSERT INTO `{target}`.`tabKT6 Baru` VALUES ('b1', 'p1'); \
             CREATE TABLE `{target}`.`tabKT6 Kosong` (name VARCHAR(40) PRIMARY KEY) ENGINE=InnoDB; \
             CREATE SEQUENCE `{target}`.`kt6_baru_id_seq` CACHE 0 ENGINE=InnoDB; \
             SELECT NEXTVAL(`{target}`.`kt6_baru_id_seq`); \
             UPDATE `{target}`.`tabSeries` SET current = 9;"
        ),
    )
    .await;
    // Scenario dbdiff without `ddl: true`: a new table is only `added`, without a snapshot error.
    let mut after = db::connect(&opts.clone().database(&target)).await.unwrap();
    let d = snap.finish(&mut after).await.unwrap();
    let born = &d.tables["tabKT6 Baru"];
    assert_eq!((born.removed.len(), born.added.len()), (0, 1), "{born:?}");
    assert_eq!(
        d.lifecycle.iter().collect::<Vec<_>>(),
        [
            "new kt6_baru_id_seq",
            "new tabKT6 Baru",
            "new tabKT6 Kosong"
        ]
    );

    exec(
        &mut conn,
        &format!("ALTER TABLE `{target}`.`tabQuiet` ADD COLUMN custom_x INT"),
    )
    .await;
    let e = verify_reset(&mut conn, &target, &p)
        .await
        .unwrap_err()
        .to_string();
    assert!(e.contains("tabKT6 Baru: Drop"), "{e}");
    let st = reset_db(&mut conn, &target, &p).await.unwrap();
    assert_eq!(
        st.dropped,
        ["kt6_baru_id_seq", "tabKT6 Baru", "tabKT6 Kosong"]
    );
    assert_eq!(st.tables, ["tabSeries"]);
    assert_eq!(st.rebuilt, ["tabQuiet"]);
    verify_reset(&mut conn, &target, &p).await.unwrap();
    let after = DbFacts::load(&mut conn, &target).await.unwrap();
    assert_eq!(after.schema, p.schema);
    assert_eq!(after.sums, p.sums);
    exec(&mut conn, &format!("DROP DATABASE `{target}`")).await;
    exec(&mut conn, &format!("DROP DATABASE `{pristine}`")).await;
}

/// Guard for `--site fresh` runs (M6-D11): a pristine DB without `tabDocType` or with fixture DocTypes is rejected.
#[tokio::test]
async fn fresh_pristine_rejects_fixture_snapshot() {
    let Some((opts, base)) = admin() else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let db = format!("{base}_v8f");
    let mut conn = db::connect(&opts).await.unwrap();
    create(&mut conn, &db).await;
    let e = check_fresh_pristine(&mut conn, &db).await.unwrap_err();
    assert!(e.contains("`tabDocType` does not exist"), "{e}");
    exec(
        &mut conn,
        &format!("CREATE TABLE `{db}`.`tabDocType` (name VARCHAR(40) PRIMARY KEY)"),
    )
    .await;
    assert_eq!(check_fresh_pristine(&mut conn, &db).await, Ok(()));
    exec(
        &mut conn,
        &format!("CREATE TABLE `{db}`.`tabKT Simple` (name VARCHAR(40) PRIMARY KEY)"),
    )
    .await;
    let e = check_fresh_pristine(&mut conn, &db).await.unwrap_err();
    assert!(e.contains("1 fixture DocType tables"), "{e}");
    exec(&mut conn, &format!("DROP DATABASE `{db}`")).await;
}

/// `kill_idle_trx` (S2, plan 3.2 O1): another connection that sleeps with an open transaction holds a row lock on a
/// table that is to be restored; reset kills it first, so `DELETE` does not wait for `innodb_lock_wait_timeout`.
#[tokio::test]
async fn reset_kills_idle_transaction_holding_locks() {
    let Some((opts, base)) = admin() else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let (target, pristine) = (format!("{base}_s2kt"), format!("{base}_s2kp"));
    let mut conn = db::connect(&opts).await.unwrap();
    create(&mut conn, &pristine).await;
    create(&mut conn, &target).await;
    let p = load_pristine(&mut conn, &pristine).await.unwrap();
    // A committed change (different checksum -> Dml), then another connection locks another row of the same table and
    // sleeps.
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
    // `information_schema.INNODB_TRX` is read from an InnoDB cache that is not refreshed when the previous read was
    // only ±100 ms ago (measured in G3 on the oracle's MariaDB 11.8: a transaction 48-79 ms old is not visible yet, at
    // 200 ms it is). Other tests in this file call `reset_db` -> `kill_idle_trx` concurrently, so the cache can be
    // filled right before the transaction above starts and `kill_idle_trx` does not see it (run `ci.sh full` G3
    // 20261218T165509Z: DELETE waited, 1205). A real leaked transaction is at least one scenario step old.
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    let t0 = std::time::Instant::now();
    let st = reset_db(&mut conn, &target, &p).await.unwrap();
    assert_eq!(st.tables, ["tabQuiet"], "{st:?}");
    assert!(
        t0.elapsed() < std::time::Duration::from_secs(20),
        "reset waited for a lock {:?}",
        t0.elapsed()
    );
    // The killed connection can no longer be used.
    assert!(sqlx::raw_sql("SELECT 1").execute(&mut idle).await.is_err());
    verify_reset(&mut conn, &target, &p).await.unwrap();
    exec(&mut conn, &format!("DROP DATABASE `{target}`")).await;
    exec(&mut conn, &format!("DROP DATABASE `{pristine}`")).await;
}

/// `SchemaDump::load` (S2, M5-D18): two DBs with the same schema give the same dump; a new index, `MODIFY`, and
/// `ADD COLUMN` are visible in the schema although `CHECKSUM TABLE` does not change for an index (customize.md
/// H-C2); MyISAM is detected (W4).
#[tokio::test]
async fn schema_dump_detects_index_modify_add_column() {
    use karat_difftest::schema::SchemaDump;
    let Some((opts, base)) = admin() else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let (a, b) = (format!("{base}_s2sa"), format!("{base}_s2sb"));
    let mut conn = db::connect(&opts).await.unwrap();
    create(&mut conn, &a).await;
    create(&mut conn, &b).await;
    let da = SchemaDump::load(&mut conn, &a).await.unwrap();
    let db_ = SchemaDump::load(&mut conn, &b).await.unwrap();
    assert_eq!(da, db_, "the DB name is not part of the dump");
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
    // Index only: the tabQuiet checksum stays, the schema changes.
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
        text.iter().any(|t| t == "index `tabQuiet`.`qi` only in B"),
        "{text:?}"
    );
    assert!(
        text.iter().any(
            |t| t.starts_with("column `tabSeries`.`current`: A `int(11) NOT NULL")
                && t.contains("B `bigint(20) NOT NULL")
        ),
        "{text:?}"
    );
    assert!(
        text.iter()
            .any(|t| t.starts_with("table `tabQuiet` engine: A `InnoDB`, B `MyISAM`")),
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
        eprintln!("KARAT_TEST_SITES is not set, skipped");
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

    // Full dbdiff: the test DB vs a fresh DB from the same schema. Only the tables changed above differ.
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
    // The contents of `exclude` tables are not compared, but the tables are recorded.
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
    // M5 S2: an index only (same checksum) is still visible in the full dbdiff through the schema.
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
        ["dbdiff schema (A = uji, B = segar): index `tabQuiet`.`qi` only in B"]
    );
    exec(&mut admin, &format!("DROP DATABASE `{fresh}`")).await;

    exec(&mut admin, &format!("DROP DATABASE `{db_name}`")).await;
}

/// W4 (ci.md 2.4/7.6): MyISAM tables do not follow the consistent snapshot, so their "before" contents are read at
/// `begin`. Mode `Report`: the difference is correct but in `Delta::report` (compare_report gives report lines);
/// mode `Gate`: it is part of `Delta::tables`. Without the read at `begin` a MyISAM difference is always empty
/// (ci.md 3.6).
#[tokio::test]
async fn snapshot_myisam_report_and_gate() {
    use karat_difftest::dbdiff::{Delta, MyisamMode, compare_report};
    let Some((opts, base)) = admin() else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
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
        assert_eq!(e.added.len(), 1, "{mode:?}: MyISAM row is visible");
        assert_eq!(e.added[0].values["name"], json!(n));
        assert!(!other.contains_key("tabError Log"), "{mode:?}");
        deltas.push(d);
    }
    // Report: two sides with different MyISAM rows give `myisam report` lines, equal sides do not.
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
        !lines.is_empty() && lines.iter().all(|l| l.starts_with("myisam report: ")),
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

/// K14: the `full` rules of tabSessions from `scenarios/write/dbdiff.yaml` through the real full dbdiff path
/// (fetch_rows, checksum). Two DBs with the same sessions except sid (sessions.py: hash_sid), session_ip, and
/// timestamps: pass. An extra session or another user is still detected.
#[tokio::test]
async fn full_dbdiff_tabsessions_rule_from_dbdiff_yaml() {
    let Some((opts, base)) = admin() else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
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
        // Side B is deliberately 90 minutes slower (`<TSn>` normalisation K14), so the drift check L7-05 is switched
        // off here; that check is tested by `dbdiff::tests::full_table_reports_timestamp_drift`.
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
    // Without the dbdiff.yaml rules: sid and IP make the tables differ.
    let rep = run(&mut ca, &mut cb, &dbdiff::Config::default()).await;
    assert_eq!(rep.differing, ["tabSessions"], "{:?}", rep.lines);

    // An extra session on one side is still detected.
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

    // Same number but another user: still detected.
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

/// `seed:` (K-M6-13 items 2 and 4): rows are written exactly; an unknown column, a failed INSERT, and a value
/// changed by the server fail **all** rows; the next reset removes them; the pristine DB and the live oracle are
/// rejected.
#[tokio::test]
async fn seed_planted_exactly_and_gone_on_reset() {
    let Some((opts, base)) = admin() else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let (target, pristine) = (format!("{base}_s3st"), format!("{base}_s3sp"));
    let mut conn = db::connect(&opts).await.unwrap();
    create(&mut conn, &pristine).await;
    create(&mut conn, &target).await;
    let p = load_pristine(&mut conn, &pristine).await.unwrap();
    let rows = |yaml: &str| serde_yaml_ng::from_str::<Vec<SeedRow>>(yaml).unwrap();
    let count = format!(
        "SELECT CAST(COUNT(*) AS SIGNED) FROM `{target}`.`tabParent` WHERE name LIKE 'seed%'"
    );
    let count = || sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(count.clone()));

    let good = rows(
        r#"
- { table: tabParent, values: { name: "seed'; --", qty: -3, creation: "2026-01-02 03:04:05.000006" } }
- { table: tabParent, values: { name: seed-b, qty: null } }
"#,
    );
    assert_eq!(insert_seed(&mut conn, &target, &p, &good).await.unwrap(), 2);
    let got: Vec<(String, Option<i32>, Option<String>)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT name, qty, CAST(creation AS CHAR) FROM `{target}`.`tabParent` WHERE name LIKE 'seed%' ORDER BY qty IS NULL"
    )))
    .fetch_all(&mut conn)
    .await
    .unwrap();
    assert_eq!(
        got,
        [
            (
                "seed'; --".to_owned(),
                Some(-3),
                Some("2026-01-02 03:04:05.000006".to_owned())
            ),
            ("seed-b".to_owned(), None, None),
        ]
    );
    let st = reset_db(&mut conn, &target, &p).await.unwrap();
    assert_eq!(st.tables, ["tabParent"]);
    assert_eq!(count().fetch_one(&mut conn).await.unwrap(), 0);

    // Empty `sql_mode`: a wrong value gives only a warning, and must still be rejected.
    for mode in ["STRICT_ALL_TABLES", ""] {
        exec(&mut conn, &format!("SET SESSION sql_mode = '{mode}'")).await;
        for (bad, want) in [
            (
                "{ name: seed-x, kolom_baru: 1 }",
                "unknown columns: kolom_baru",
            ),
            ("{ name: seed-x, Qty: 1 }", "unknown columns: Qty"),
            ("{ name: seed-a, qty: 1 }", "Duplicate entry"),
            ("{ name: seed-x, qty: abc }", "qty"),
        ] {
            let all = rows(&format!(
                "[{{ table: tabParent, values: {{ name: seed-a }} }}, {{ table: tabParent, values: {bad} }}]"
            ));
            let e = insert_seed(&mut conn, &target, &p, &all)
                .await
                .unwrap_err()
                .to_string();
            assert!(e.contains(want), "{mode} {bad}: {e}");
            assert_eq!(
                count().fetch_one(&mut conn).await.unwrap(),
                0,
                "{mode} {bad}"
            );
        }
    }
    let e = insert_seed(
        &mut conn,
        &target,
        &p,
        &rows("[{ table: tabTidakAda, values: { name: a } }]"),
    )
    .await
    .unwrap_err()
    .to_string();
    assert!(e.contains("table does not exist"), "{e}");
    for (db, want) in [
        (pristine.as_str(), "is the same as the pristine DB"),
        // Not `karat_…` = a live oracle DB according to the guard; this name deliberately does not exist.
        ("bukan_karat_s03", "NOT-RUN"),
    ] {
        let e = insert_seed(&mut conn, db, &p, &good)
            .await
            .unwrap_err()
            .to_string();
        assert!(e.contains(want), "{db}: {e}");
    }

    exec(&mut conn, &format!("DROP DATABASE `{target}`")).await;
    exec(&mut conn, &format!("DROP DATABASE `{pristine}`")).await;
}
