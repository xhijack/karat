//! Integration tests of `karat backup`/`restore`/`partial-restore` (FR-CLI-9, M5-D15, S21; cli.md 7.3) through the
//! `karat` binary.
//!
//! - `golden_restore_validation` (without a DB): the rejections `[C]` of cli.md 3.7 (a newer header version without a
//!   TTY
//!   -> `Aborted!`, the old header `Frappe 17.0.0`, no `__Auth`, partial, empty file, missing file) with the message
//!   and exit 1 exactly as `bench restore`; `--force` skips the confirmation and the `__Auth` error and goes on to the
//!   DB step (the server is unreachable on purpose); `partial-restore` rejects a full backup and a missing path.
//! - `round_trip_db` (needs `KARAT_TEST_SITES`, the MariaDB root password `KARAT_TEST_DB_ROOT_PASSWORD` or
//!   `ORACLE_DB_ROOT_PASSWORD`, the MariaDB client binary, `tar`, `gpg`): backup of the source site `--with-files` ->
//!   restore to the DB `<source db>_a5rt` -> `CHECKSUM TABLE` of all tables is equal except `tabSingles` (cli.md 2.2
//!   item 5.7), the tar files are extracted with `--strip 2`; `encrypt_backup` on the resulting DB -> a `--compress`
//!   backup encrypted with `gpg` (`-enc`, OpenPGP packet, `backup_encryption_key` written to the config) -> an
//!   encrypted restore uses the config key -> same content; a backup with `--include` -> `partial-restore` passes and
//!   `restore` rejects it; an encrypted restore and `partial-restore` drop `<db>|karat:sched:slot:*` without touching
//!   other `karat:sched:*` keys (G3D-1, K-M5-53). The DB, users (`@'%'` and `@<host>`), Redis keys with the test DB
//!   prefix, and working directory are deleted at the start and the end (rule A9).
//!
//! ```text
//! KARAT_TEST_SITES=$PWD/var/sites-karat_m5s21 KARAT_TEST_DB_ROOT_PASSWORD=... \
//!   cargo test -p karat-cli --test backup_restore
//! ```

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_cli::mariadb::{DbParams, run_sql};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn apps() -> Option<PathBuf> {
    let p = workspace().join("var/apps");
    p.join("frappe/frappe/__init__.py").is_file().then_some(p)
}

fn have(bin: &str) -> bool {
    karat_cli::mariadb::which(bin).is_some()
}

/// A temporary working directory below `target/` (not the root disk), deleted on drop.
struct Work(PathBuf);

impl Work {
    fn new(tag: &str) -> Work {
        let d = workspace()
            .join("target")
            .join(format!("s21-backup-restore-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Work(d)
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct Out {
    code: i32,
    stdout: String,
    stderr: String,
}

fn karat(sites: &Path, site: &str, args: &[&str]) -> Out {
    let out = Command::new(env!("CARGO_BIN_EXE_karat"))
        .arg("--sites")
        .arg(sites)
        .arg("--apps")
        .arg(apps().unwrap())
        .arg("--site")
        .arg(site)
        .args(args)
        .env("KARAT_DB_MAX_CONNECTIONS", "4")
        .env("RUST_LOG", "warn")
        .env_remove("FRAPPE_BACKUP_ENCRYPTION_KEY")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    Out {
        code: out.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
    }
}

/// A two-member `.sql.gz` file (header + content), like `take_dump`.
fn gz2(path: &Path, header: &str, body: &str) {
    let mut out = Vec::new();
    for part in [header, body] {
        let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        e.write_all(part.as_bytes()).unwrap();
        out.extend(e.finish().unwrap());
    }
    std::fs::write(path, out).unwrap();
}

const HEADER: &str = "-- begin frappe metadata\n-- [frappe]\n-- version = 16.63.1\n-- branch = N/A\n-- end frappe \
                      metadata\n-- \n";

#[test]
fn golden_restore_validation() {
    if apps().is_none() || !have("mariadb") && !have("mysql") {
        eprintln!("skipped: var/apps or the MariaDB client binaries not found");
        return;
    }
    let w = Work::new("val");
    let sites = w.0.join("sites");
    std::fs::create_dir_all(sites.join("val.localhost")).unwrap();
    // The server is unreachable on purpose: the DB step after the validation fails fast.
    std::fs::write(
        sites.join("val.localhost/site_config.json"),
        r#"{"db_name": "karat_s21_val_x", "db_password": "x", "db_host": "127.0.0.1", "db_port": 1}"#,
    )
    .unwrap();
    let f = |n: &str| w.0.join(n).to_string_lossy().into_owned();
    let body = "CREATE TABLE `__Auth` (x int);\n";
    gz2(
        &w.0.join("newer.sql.gz"),
        &HEADER.replace("16.63.1", "16.99.0"),
        body,
    );
    gz2(
        &w.0.join("old.sql.gz"),
        "-- Backup generated by Frappe 17.0.0 on branch version-17\n-- \n",
        body,
    );
    gz2(
        &w.0.join("noauth.sql.gz"),
        HEADER,
        "CREATE TABLE `tabX` (x int);\n",
    );
    gz2(
        &w.0.join("partial.sql.gz"),
        &format!("{HEADER}-- Partial Backup of Frappe Site x\n-- Backup contains: tabToDo\n-- \n"),
        body,
    );
    std::fs::write(w.0.join("empty.sql"), "").unwrap();

    let run = |args: &[&str]| karat(&sites, "val.localhost", args);
    let confirm = "This is not recommended and may lead to unexpected behaviour. Do you want to continue anyway? \
                   [y/N]: ";
    for (file, ver) in [("newer.sql.gz", "16.99.0"), ("old.sql.gz", "17.0.0")] {
        let o = run(&["restore", &f(file)]);
        assert_eq!(o.code, 1, "{}{}", o.stdout, o.stderr);
        assert!(
            o.stdout.starts_with(&format!(
                "Your site is currently on Frappe 16.63.1 and your backup is {ver}.\n{confirm}"
            )),
            "{}",
            o.stdout
        );
        assert!(o.stdout.trim_end().ends_with("Aborted!"), "{}", o.stdout);
    }
    let o = run(&["restore", &f("noauth.sql.gz")]);
    assert_eq!(
        (o.code, o.stdout.as_str()),
        (1, "Table `__Auth` not found in file.\n")
    );
    assert!(o.stderr.contains("InvalidDatabaseFile"), "{}", o.stderr);
    let o = run(&["restore", &f("partial.sql.gz")]);
    assert_eq!(
        (o.code, o.stdout.as_str()),
        (
            1,
            "Partial Backup file detected. You cannot use a partial file to restore a Frappe site.\nUse `bench \
             partial-restore` to restore a partial backup to an existing site.\n"
        )
    );
    let o = run(&["restore", &f("empty.sql")]);
    assert_eq!(o.code, 1);
    assert_eq!(o.stdout, format!("{} is an empty file!\n", f("empty.sql")));
    let missing = f("nope.sql.gz");
    let o = run(&["restore", &missing]);
    assert_eq!(
        (o.code, o.stdout),
        (
            1,
            format!(
                "File {missing} not found. Trying to check in alternative directories.\nFile {missing} not found.\n"
            )
        )
    );
    // `--force` (global option): no confirmation and no `__Auth` raise, then on to the root connection.
    let o = run(&[
        "restore",
        &f("newer.sql.gz"),
        "--force",
        "--db-root-password",
        "x",
    ]);
    assert_eq!(o.code, 1);
    assert!(
        o.stdout
            .starts_with("Your site is currently on Frappe 16.63.1 and your backup is 16.99.0.\n")
    );
    assert!(!o.stdout.contains("Aborted!"), "{}", o.stdout);
    assert!(
        o.stdout.contains("Can't connect") || o.stdout.contains("Command failed"),
        "{}",
        o.stdout
    );
    let o = run(&[
        "restore",
        &f("noauth.sql.gz"),
        "--force",
        "--db-root-password",
        "x",
    ]);
    assert_eq!(o.code, 1);
    assert!(
        o.stdout.starts_with("Table `__Auth` not found in file.\n"),
        "{}",
        o.stdout
    );
    assert!(!o.stderr.contains("InvalidDatabaseFile"), "{}", o.stderr);
    // The lock `locks/site_restore.lock` and the site directories that `make_site_dirs` creates before the DB step.
    assert!(sites.join("val.localhost/private/backups").is_dir());

    let o = run(&["partial-restore", &missing]);
    assert_eq!((o.code, o.stdout), (1, format!("Invalid path {missing}\n")));
}

/// MariaDB root and source site for the DB tests.
struct DbEnv {
    sites: PathBuf,
    site: String,
    root: DbParams,
    src_db: String,
    dst_db: String,
}

impl DbEnv {
    fn sql(&self, db: Option<&str>, sql: &str) -> String {
        run_sql(&self.root, db, sql).unwrap()
    }

    /// `CHECKSUM TABLE` of all base tables (name -> checksum).
    fn checksums(&self, db: &str) -> Vec<(String, String)> {
        let names = self.sql(
            None,
            &format!(
                "select table_name from information_schema.tables where table_schema = '{db}' and table_type = \
                 'BASE TABLE' order by table_name;\n"
            ),
        );
        let list: Vec<String> = names
            .lines()
            .map(|t| format!("`{db}`.`{}`", t.replace('`', "``")))
            .collect();
        let out = self.sql(None, &format!("CHECKSUM TABLE {};\n", list.join(", ")));
        let mut rows: Vec<(String, String)> = out
            .lines()
            .filter_map(|l| {
                let (t, c) = l.split_once('\t')?;
                Some((
                    t.trim_start_matches(&format!("{db}.")).to_owned(),
                    c.to_owned(),
                ))
            })
            .collect();
        rows.sort();
        rows
    }

    /// Deletes the target DB and the users `@'%'` and `@<host root>`.
    fn drop_dst(&self) {
        let who = self.sql(None, "select user();\n");
        let host = who
            .lines()
            .next()
            .and_then(|l| l.split_once('@'))
            .map(|(_, h)| h.to_owned());
        let mut sql = format!(
            "DROP DATABASE IF EXISTS `{db}`;\nDROP USER IF EXISTS '{db}'@'%';\n",
            db = self.dst_db
        );
        if let Some(h) = host {
            sql.push_str(&format!("DROP USER IF EXISTS '{}'@'{h}';\n", self.dst_db));
        }
        self.sql(None, &sql);
    }
}

fn assert_same_except_singles(a: &[(String, String)], b: &[(String, String)]) {
    assert_eq!(a.len(), b.len(), "number of tables");
    let diff: Vec<&String> = a
        .iter()
        .zip(b)
        .filter(|(x, y)| x != y)
        .map(|(x, _)| &x.0)
        .collect();
    assert!(
        diff.iter().all(|t| t.as_str() == "tabSingles"),
        "tables that differ besides tabSingles: {diff:?}"
    );
}

/// Drops the Redis keys with the target DB prefix (rule A9).
async fn flush_dst_redis(sites: &Path, site: &str) {
    let s = karat_db::Sites::new(sites.to_owned());
    if let Ok(site) = s.get(site).await {
        let _ = site.cache.delete_pattern("*").await;
    }
}

/// G3D-1 (K-M5-53): plants a scheduler slot key and another Karat key under the target DB prefix (through the cache;
/// the test config uses the same Karat Redis for `redis_cache` and `redis_queue`, checked in [`same_slot_queue`]).
async fn plant_slot(sites: &Path, site: &str) {
    let s = karat_db::Sites::new(sites.to_owned());
    let site = s.get(site).await.unwrap();
    site.cache
        .set("karat:sched:slot:kt-g3fixj", "0", None)
        .await
        .unwrap();
    site.cache
        .set("karat:sched:kt-g3fixj-tetap", "0", None)
        .await
        .unwrap();
}

/// (the slot still exists, the other Karat key still exists).
async fn slot_remains(sites: &Path, site: &str) -> (bool, bool) {
    let s = karat_db::Sites::new(sites.to_owned());
    let site = s.get(site).await.unwrap();
    (
        site.cache
            .exists("karat:sched:slot:kt-g3fixj")
            .await
            .unwrap(),
        site.cache
            .exists("karat:sched:kt-g3fixj-tetap")
            .await
            .unwrap(),
    )
}

/// `redis_queue` (where `purge_slots` works) is the same as `redis_cache` (where [`plant_slot`] writes).
fn same_slot_queue(sites: &Path, site: &str) -> bool {
    let c = karat_core::config::site_config(sites, Some(site)).unwrap();
    c.str("redis_queue").is_some() && c.str("redis_queue") == c.str("redis_cache")
}

fn names_in(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

fn find(dir: &Path, suffix: &str) -> String {
    names_in(dir)
        .into_iter()
        .find(|n| n.ends_with(suffix))
        .map(|n| dir.join(n).to_string_lossy().into_owned())
        .unwrap_or_else(|| panic!("no *{suffix} in {}", dir.display()))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn round_trip_db() {
    let Ok(src_sites) = std::env::var("KARAT_TEST_SITES") else {
        eprintln!("skipped: KARAT_TEST_SITES is not set");
        return;
    };
    let Some(root_pw) = std::env::var("KARAT_TEST_DB_ROOT_PASSWORD")
        .or_else(|_| std::env::var("ORACLE_DB_ROOT_PASSWORD"))
        .ok()
    else {
        eprintln!("skipped: KARAT_TEST_DB_ROOT_PASSWORD/ORACLE_DB_ROOT_PASSWORD is not set");
        return;
    };
    if apps().is_none()
        || !have("mariadb-dump") && !have("mysqldump")
        || !have("tar")
        || !have("gpg")
    {
        eprintln!("skipped: var/apps, mariadb-dump, tar, or gpg not found");
        return;
    }
    let site = "karat.localhost".to_owned();
    let src_sites = PathBuf::from(src_sites);
    let conf = karat_core::config::site_config(&src_sites, Some(&site)).unwrap();
    let src_db = conf.db_name().unwrap().to_owned();
    let w = Work::new("db");
    let dst_sites = w.0.join("sites");
    std::fs::create_dir_all(dst_sites.join(&site)).unwrap();
    if src_sites.join("common_site_config.json").exists() {
        std::fs::copy(
            src_sites.join("common_site_config.json"),
            dst_sites.join("common_site_config.json"),
        )
        .unwrap();
    }
    let dst_db = format!("{src_db}_a5rt");
    let site_conf =
        std::fs::read_to_string(src_sites.join(&site).join("site_config.json")).unwrap();
    let mut lines: Vec<String> = Vec::new();
    for l in site_conf.lines() {
        let t = l.trim_start();
        if t.starts_with("\"db_name\"")
            || t.starts_with("\"db_user\"")
            || t.starts_with("\"db_password\"")
        {
            continue;
        }
        lines.push(l.to_owned());
    }
    let text = lines.join("\n").replacen(
        '{',
        &format!(
            "{{\n \"db_name\": \"{dst_db}\",\n \"db_user\": \"{dst_db}\",\n \"db_password\": \"{}\",",
            karat_core::random::generate_hash(16).unwrap()
        ),
        1,
    );
    std::fs::write(dst_sites.join(&site).join("site_config.json"), text).unwrap();
    let env = DbEnv {
        root: DbParams {
            user: "root".into(),
            password: Some(root_pw.clone()),
            ..DbParams::server(&conf)
        },
        sites: dst_sites.clone(),
        site: site.clone(),
        src_db: src_db.clone(),
        dst_db: dst_db.clone(),
    };
    env.drop_dst();

    // 1. Backup of the source.
    let bk = w.0.join("bk");
    let o = karat(
        &src_sites,
        &site,
        &[
            "backup",
            "--with-files",
            "--backup-path",
            bk.to_str().unwrap(),
        ],
    );
    assert_eq!(o.code, 0, "{}{}", o.stdout, o.stderr);
    assert!(
        o.stdout
            .starts_with(&format!("Backup Summary for {site} at ")),
        "{}",
        o.stdout
    );
    assert!(o.stdout.ends_with(&format!(
        "Backup for Site {site} has been successfully completed with files\n"
    )));
    assert_eq!(names_in(&bk).len(), 4, "{:?}", names_in(&bk));
    let db_file = find(&bk, "-database.sql.gz");
    let public = find(&bk, "-files.tar");
    let private = find(&bk, "-private-files.tar");
    let list = Command::new("tar").args(["tf", &public]).output().unwrap();
    assert!(
        String::from_utf8_lossy(&list.stdout).starts_with(&format!("./{site}/public/files/")),
        "{}",
        String::from_utf8_lossy(&list.stdout)
    );
    let header = karat_cli::backup::header::read_dump_header(Path::new(&db_file)).unwrap();
    assert!(header.starts_with(HEADER), "{header}");
    let before = env.checksums(&src_db);

    // 2. Restore to the target DB.
    let o = karat(
        &dst_sites,
        &site,
        &[
            "--verbose",
            "restore",
            &db_file,
            "--with-public-files",
            &public,
            "--with-private-files",
            &private,
            "--db-root-password",
            &root_pw,
        ],
    );
    assert_eq!(o.code, 0, "{}{}", o.stdout, o.stderr);
    assert_eq!(
        o.stdout,
        format!(
            "Created or updated user {dst_db}\nCreated database {dst_db}\nGranted privileges to user {dst_db} and \
             database {dst_db}\nStarting database import...\nImported from database {db_file}\nApp frappe already \
             installed\n*** Scheduler is disabled ***\nSite {site} has been restored with files\n"
        )
    );
    assert_same_except_singles(&before, &env.checksums(&dst_db));
    assert!(
        dst_sites
            .join(&site)
            .join("public/files/kt4-public.txt")
            .is_file()
    );
    assert!(dst_sites.join(&site).join("private/files").is_dir());
    assert!(
        !dst_sites
            .join(&site)
            .join(Path::new(&public).file_name().unwrap())
            .exists()
    );

    // 3. Encrypted backup (`encrypt_backup` on the target DB) + `--compress`, then restore with the config key.
    env.sql(
        Some(&dst_db),
        "update tabSingles set value = '1' where doctype = 'System Settings' and field = 'encrypt_backup';\n",
    );
    flush_dst_redis(&dst_sites, &site).await;
    let ebk = w.0.join("ebk");
    let o = karat(
        &dst_sites,
        &site,
        &[
            "backup",
            "--with-files",
            "--compress",
            "--backup-path",
            ebk.to_str().unwrap(),
        ],
    );
    assert_eq!(o.code, 0, "{}{}", o.stdout, o.stderr);
    assert!(
        o.stdout.starts_with(
            "Backup encryption is turned on. Please note the backup encryption key.\n"
        )
    );
    let edb = find(&ebk, "-database-enc.sql.gz");
    let epub = find(&ebk, "-files-enc.tgz");
    for f in [&edb, &epub] {
        assert!(
            karat_cli::restore::is_encrypted(Path::new(f)).unwrap(),
            "{f}"
        );
    }
    let dst_conf = karat_core::config::site_config(&dst_sites, Some(&site)).unwrap();
    assert_eq!(
        dst_conf.str("backup_encryption_key").map(str::len),
        Some(44),
        "backup_encryption_key is written to site_config.json"
    );
    let enc_before = env.checksums(&dst_db);
    let check_slot = same_slot_queue(&dst_sites, &site);
    if check_slot {
        plant_slot(&dst_sites, &site).await;
    } else {
        eprintln!("slot check G3D-1 skipped: redis_queue differs from redis_cache");
    }
    let o = karat(
        &dst_sites,
        &site,
        &[
            "restore",
            &edb,
            "--with-public-files",
            &epub,
            "--db-root-password",
            &root_pw,
        ],
    );
    assert_eq!(o.code, 0, "{}{}", o.stdout, o.stderr);
    assert!(
        o.stdout
            .starts_with("Encrypted backup file detected. Decrypting using site config.\n"),
        "{}",
        o.stdout
    );
    assert_same_except_singles(&enc_before, &env.checksums(&dst_db));
    assert!(
        karat_cli::restore::is_encrypted(Path::new(&edb)).unwrap(),
        "the original file is put back"
    );
    assert!(!Path::new(&format!("{edb}.gpg")).exists());
    if check_slot {
        assert_eq!(
            slot_remains(&dst_sites, &site).await,
            (false, true),
            "restore drops only <db>|karat:sched:slot:* (G3D-1)"
        );
    }

    // 4. Partial: `--include` -> partial-restore; restore rejects a partial file, partial-restore rejects a full one.
    env.sql(
        Some(&dst_db),
        "update tabSingles set value = '0' where doctype = 'System Settings' and field = 'encrypt_backup';\n",
    );
    flush_dst_redis(&dst_sites, &site).await;
    let pbk = w.0.join("pbk");
    let o = karat(
        &dst_sites,
        &site,
        &[
            "--verbose",
            "backup",
            "--include",
            "ToDo,Note,Nonexistent DT",
            "--backup-path",
            pbk.to_str().unwrap(),
        ],
    );
    assert_eq!(o.code, 0, "{}{}", o.stdout, o.stderr);
    assert!(
        o.stdout
            .contains("Backing Up Tables: tabToDo, tabNote \n\n"),
        "{}",
        o.stdout
    );
    let pdb = find(&pbk, "-partial-database.sql.gz");
    let ph = karat_cli::backup::header::read_dump_header(Path::new(&pdb)).unwrap();
    assert!(
        ph.contains("-- Backup contains: tabToDo, tabNote\n"),
        "{ph}"
    );
    let todo_before = env.checksums(&dst_db);
    if check_slot {
        plant_slot(&dst_sites, &site).await;
    }
    let o = karat(&dst_sites, &site, &["partial-restore", &pdb]);
    assert_eq!((o.code, o.stdout.as_str()), (0, ""), "{}", o.stderr);
    if check_slot {
        assert_eq!(
            slot_remains(&dst_sites, &site).await,
            (false, true),
            "partial-restore drops only <db>|karat:sched:slot:* (G3D-1)"
        );
    }
    assert_same_except_singles(&todo_before, &env.checksums(&dst_db));
    let o = karat(&dst_sites, &site, &["restore", &pdb]);
    assert_eq!(o.code, 1);
    assert!(
        o.stdout.starts_with("Partial Backup file detected."),
        "{}",
        o.stdout
    );
    let o = karat(&dst_sites, &site, &["partial-restore", &db_file]);
    assert_eq!(
        (o.code, o.stdout.as_str()),
        (
            1,
            "Full backup file detected. Use `bench restore` to restore a Frappe Site.\n"
        )
    );

    flush_dst_redis(&dst_sites, &site).await;
    env.drop_dst();
    let _ = (&env.sites, &env.site, &env.src_db);
}
