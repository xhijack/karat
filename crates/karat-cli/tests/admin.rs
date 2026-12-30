//! Integration tests of the admin commands of CLI II (FR-CLI-10, M5 S22; cli.md 2.3, golden [C] 3.4-3.6) through the
//! `karat` binary.
//!
//! - `golden_without_db`: `version` in four formats ([C] 3.6, apps from `var/apps`), `set-config` (coercion of `"1"`/
//!   `"true"`/`"2"`, `-p` with an object and a float, `"None"` deletes, `-g` to `common_site_config.json`; files with
//!   indent 1, sorted keys, no trailing newline; [C] 3.4), `set-maintenance-mode on|off` (int 1/0, the key stays),
//!   usage errors (without a site: `Please specify --site sitename` exit 2; missing site exit 2; `-p` with a
//!   non-literal exit 1).
//! - `admin_db` (needs `KARAT_TEST_SITES`, the MariaDB root password `KARAT_TEST_DB_ROOT_PASSWORD` or
//!   `ORACLE_DB_ROOT_PASSWORD`, the MariaDB client binary, and `tar`): the source site is backed up and restored to the
//!   DB `<source db>_a5ad`; on that DB `set-admin-password --logout-all-sessions` ([C] 3.4: `__Auth` pbkdf2 29000,
//!   Administrator sessions deleted with an Activity Log "Force Logged out by the user" per session,
//!   `last_password_reset_date` today), `add-system-manager` (username from first_name, `time_zone`/`language`, Has
//!   Role = all Roles except `AUTOMATIC_ROLES` in `creation desc` order, `__Auth`; the second time
//!   `DuplicateEntryError` exit 1), `clear-cache` ([C] 3.5: persistent keys stay, other keys are gone, a new
//!   `metadata_version`), `drop-site` (backup with files + summary, the DB and the users `@'%'`/`@<host>` are gone, the
//!   site directory moves to the archive, the second archive gets the suffix `1`). The DB, users, Redis keys with the
//!   test DB prefix, and working directory are deleted at the start and the end (rule A9).
//!
//! ```text
//! KARAT_TEST_SITES=$PWD/var/sites-karat_m5s22 KARAT_TEST_DB_ROOT_PASSWORD=... cargo test -p karat-cli --test admin
//! ```

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_cli::mariadb::{DbParams, run_sql};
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
            .join(format!("s22-admin-{tag}-{}", std::process::id()));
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

fn karat(sites: &Path, site: Option<&str>, args: &[&str]) -> Out {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_karat"));
    cmd.arg("--sites").arg(sites);
    if let Some(a) = apps() {
        cmd.arg("--apps").arg(a);
    }
    if let Some(s) = site {
        cmd.arg("--site").arg(s);
    }
    let out = cmd
        .args(args)
        .env("KARAT_DB_MAX_CONNECTIONS", "4")
        .env("RUST_LOG", "warn")
        .env_remove("FRAPPE_SITE")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    Out {
        code: out.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
    }
}

/// Golden [C] cli.md 3.6 and 3.4 without a DB.
#[test]
fn golden_without_db() {
    let w = Work::new("golden");
    let sites = w.0.join("sites");
    let site = "rt2.localhost";
    std::fs::create_dir_all(sites.join(site)).unwrap();
    let conf = sites.join(site).join("site_config.json");
    std::fs::write(
        &conf,
        "{\n \"db_name\": \"_x\",\n \"db_password\": \"p\"\n}",
    )
    .unwrap();

    if apps().is_some() {
        let o = karat(&sites, None, &["version"]);
        assert_eq!(
            (o.code, o.stdout.as_str()),
            (0, "frappe 16.63.1  ()\nkarat_fixtures 0.0.1  ()\n")
        );
        let o = karat(&sites, None, &["version", "-f", "legacy"]);
        assert_eq!(o.stdout, "frappe 16.63.1\nkarat_fixtures 0.0.1\n");
        let o = karat(&sites, None, &["version", "-f", "json"]);
        assert!(
            o.stdout.starts_with(
                "[\n    {\n        \"commit\": \"\",\n        \"app\": \"frappe\",\n        \"branch\": \"\",\n        \
                 \"version\": \"16.63.1\"\n    },\n"
            ),
            "{}",
            o.stdout
        );
        let o = karat(&sites, None, &["version", "-f", "table"]);
        assert!(
            o.stdout.starts_with(
                "+----------------+---------+--------+--------+\n| App            | Version |"
            ),
            "{}",
            o.stdout
        );
    }

    let set = |args: &[&str]| {
        let mut a = vec!["set-config"];
        a.extend_from_slice(args);
        let o = karat(&sites, Some(site), &a);
        assert_eq!(o.code, 0, "{args:?}: {}{}", o.stdout, o.stderr);
    };
    set(&["research_a", "1"]);
    set(&["research_b", "true"]);
    set(&["research_c", "2"]);
    set(&["-p", "research_d", "{\"x\": [1, 2], 'y': {}, 'z': ()}"]);
    set(&["research_e", "caf\u{e9}"]);
    set(&["research_f", "false"]);
    set(&["-p", "research_g", "1.5"]);
    set(&["research_h", "None"]);
    set(&["research_a", "None"]);
    let o = karat(&sites, Some(site), &["set-maintenance-mode", "on"]);
    assert_eq!(o.code, 0, "{}", o.stderr);
    let o = karat(&sites, Some(site), &["set-maintenance-mode", "off"]);
    assert_eq!(o.code, 0, "{}", o.stderr);
    assert_eq!(
        std::fs::read_to_string(&conf).unwrap(),
        "{\n \"db_name\": \"_x\",\n \"db_password\": \"p\",\n \"maintenance_mode\": 0,\n \"research_b\": true,\n \
         \"research_c\": \"2\",\n \"research_d\": {\n  \"x\": [\n   1,\n   2\n  ],\n  \"y\": {},\n  \"z\": []\n },\n \
         \"research_e\": \"caf\\u00e9\",\n \"research_f\": false,\n \"research_g\": 1.5\n}"
    );
    // `common_site_config.json` always exists in a bench (upstream's `open()` fails without the file, like Karat).
    std::fs::write(sites.join("common_site_config.json"), "{}").unwrap();
    let o = karat(&sites, None, &["set-config", "-g", "research_glob", "0"]);
    assert_eq!(o.code, 0, "{}", o.stderr);
    assert_eq!(
        std::fs::read_to_string(sites.join("common_site_config.json")).unwrap(),
        "{\n \"research_glob\": 0\n}"
    );

    // Errors: `-p` with a non-literal (ValueError traceback, exit 1), without a site (exit 2), missing site (exit 2).
    let o = karat(&sites, Some(site), &["set-config", "-p", "k", "abc"]);
    assert_eq!(o.code, 1);
    assert!(
        o.stderr.contains("ValueError: malformed node or string"),
        "{}",
        o.stderr
    );
    for cmd in [
        &["set-config", "k", "v"][..],
        &["clear-cache"][..],
        &["set-admin-password", "x"][..],
        &["add-system-manager", "a@example.com"][..],
        &["set-maintenance-mode", "on"][..],
    ] {
        let o = karat(&sites, None, cmd);
        assert_eq!(o.code, 2, "{cmd:?}: {}{}", o.stdout, o.stderr);
        assert!(
            o.stderr.contains("Please specify --site sitename"),
            "{cmd:?}: {}",
            o.stderr
        );
    }
    let o = karat(
        &sites,
        Some("tidak-ada.localhost"),
        &["set-config", "k", "v"],
    );
    assert_eq!(o.code, 2);
    assert!(
        o.stderr.contains("tidak-ada.localhost does not exist."),
        "{}",
        o.stderr
    );
    let o = karat(
        &sites,
        None,
        &["drop-site", "tidak-ada.localhost", "--no-backup"],
    );
    assert_eq!(o.code, 2);
}

/// MariaDB root for the DB tests.
struct DbEnv {
    root: DbParams,
    db: String,
}

impl DbEnv {
    fn sql(&self, db: Option<&str>, sql: &str) -> String {
        run_sql(&self.root, db, sql).unwrap()
    }

    fn one(&self, sql: &str) -> String {
        self.sql(Some(&self.db), sql).trim_end().to_owned()
    }

    fn host(&self) -> Option<String> {
        self.sql(None, "select user();\n")
            .lines()
            .next()
            .and_then(|l| l.split_once('@'))
            .map(|(_, h)| h.to_owned())
    }

    /// Deletes the test DB and the users `@'%'` and `@<host root>`.
    fn drop_db(&self) {
        let mut sql = format!(
            "DROP DATABASE IF EXISTS `{db}`;\nDROP USER IF EXISTS '{db}'@'%';\n",
            db = self.db
        );
        if let Some(h) = self.host() {
            sql.push_str(&format!("DROP USER IF EXISTS '{}'@'{h}';\n", self.db));
        }
        self.sql(None, &sql);
    }

    fn users(&self) -> String {
        self.sql(
            None,
            &format!(
                "select concat(user, '@', host) from mysql.user where user = '{}' order by host;\n",
                self.db
            ),
        )
    }
}

/// Drops the Redis keys with the test DB prefix (rule A9).
async fn flush_redis(sites: &Path, site: &str) {
    if let Ok(s) = karat_db::Sites::new(sites.to_owned()).get(site).await {
        let _ = s.cache.delete_pattern("*").await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn admin_db() {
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
    if apps().is_none() || !have("mariadb-dump") && !have("mysqldump") || !have("tar") {
        eprintln!("skipped: var/apps, mariadb-dump, or tar not found");
        return;
    }
    let site = "karat.localhost";
    let src_sites = PathBuf::from(src_sites);
    let conf = karat_core::config::site_config(&src_sites, Some(site)).unwrap();
    let src_db = conf.db_name().unwrap().to_owned();
    let db = format!("{src_db}_a5ad");
    let w = Work::new("db");
    let sites = w.0.join("sites");
    std::fs::create_dir_all(sites.join(site)).unwrap();
    if src_sites.join("common_site_config.json").exists() {
        std::fs::copy(
            src_sites.join("common_site_config.json"),
            sites.join("common_site_config.json"),
        )
        .unwrap();
    }
    let src_conf = std::fs::read_to_string(src_sites.join(site).join("site_config.json")).unwrap();
    let kept: Vec<&str> = src_conf
        .lines()
        .filter(|l| {
            let t = l.trim_start();
            !(t.starts_with("\"db_name\"")
                || t.starts_with("\"db_user\"")
                || t.starts_with("\"db_password\""))
        })
        .collect();
    let text = kept.join("\n").replacen(
        '{',
        &format!(
            "{{\n \"db_name\": \"{db}\",\n \"db_user\": \"{db}\",\n \"db_password\": \"{}\",",
            karat_core::random::generate_hash(16).unwrap()
        ),
        1,
    );
    std::fs::write(sites.join(site).join("site_config.json"), text).unwrap();
    let env = DbEnv {
        root: DbParams {
            user: "root".into(),
            password: Some(root_pw.clone()),
            ..DbParams::server(&conf)
        },
        db: db.clone(),
    };
    env.drop_db();
    flush_redis(&sites, site).await;

    // The test DB = the restored backup of the source site.
    let bk = w.0.join("bk");
    let o = karat(
        &src_sites,
        Some(site),
        &["backup", "--backup-path", bk.to_str().unwrap()],
    );
    assert_eq!(o.code, 0, "{}{}", o.stdout, o.stderr);
    let db_file = std::fs::read_dir(&bk)
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| p.to_string_lossy().ends_with("-database.sql.gz"))
        .unwrap();
    let o = karat(
        &sites,
        Some(site),
        &[
            "restore",
            db_file.to_str().unwrap(),
            "--db-root-password",
            &root_pw,
        ],
    );
    assert_eq!(o.code, 0, "{}{}", o.stdout, o.stderr);

    // 1. set-admin-password --logout-all-sessions ([C] 3.4).
    env.one(
        "insert into tabSessions (user, sid, sessiondata, lastupdate, status) values \
         ('Administrator', 's22-a', '{}', now(), 'Active'), ('Administrator', 's22-b', '{}', now(), 'Active'), \
         ('user_limited@example.com', 's22-c', '{}', now(), 'Active');\n",
    );
    let logouts = "select count(*) from `tabActivity Log` where operation = 'Logout' and subject = \
                   'Administrator logged out: <strong>Force Logged out by the user</strong>';\n";
    let before: u64 = env.one(logouts).parse().unwrap();
    // Other Administrator sessions in the source DB (e.g. of the `karat-auth` test auth_db, which runs earlier in
    // `cargo test --workspace` of the rust stage) are part of the backup and are logged out by `clear_sessions` too
    // (frappe/sessions.py:clear_sessions, handoff-s24 open issue 1, K-M5-61 a).
    let admin_sessions: u64 = env
        .one("select count(*) from tabSessions where user = 'Administrator';\n")
        .parse()
        .unwrap();
    assert!(admin_sessions >= 2, "{admin_sessions}");
    let o = karat(
        &sites,
        Some(site),
        &["set-admin-password", "admin", "--logout-all-sessions"],
    );
    assert_eq!((o.code, o.stdout.as_str()), (0, ""), "{}", o.stderr);
    assert_eq!(
        env.one("select user from tabSessions where sid like 's22-%' order by sid;\n"),
        "user_limited@example.com"
    );
    let after: u64 = env.one(logouts).parse().unwrap();
    assert_eq!(after - before, admin_sessions);
    assert_eq!(
        env.one("select count(*) from tabSessions where user = 'Administrator';\n"),
        "0"
    );
    let auth = env.one(
        "select concat(left(password, 21), ' ', encrypted) from __Auth where doctype = 'User' and name = \
         'Administrator' and fieldname = 'password';\n",
    );
    assert_eq!(auth, "$pbkdf2-sha256$29000$ 0");
    let today = env.one(
        "select (select last_password_reset_date from tabUser where name = 'Administrator') = \
         date(convert_tz(utc_timestamp(), '+00:00', '+07:00'));\n",
    );
    assert_eq!(
        today, "1",
        "last_password_reset_date (fixture time zone Asia/Jakarta)"
    );
    // Login with the new password through Karat's hash verification.
    let hash = env.one(
        "select password from __Auth where doctype = 'User' and name = 'Administrator' and fieldname = \
         'password';\n",
    );
    assert_eq!(karat_auth::password::verify("admin", &hash), Ok(true));

    // 2. add-system-manager ([C] 3.4).
    let email = "research-m5-sm@example.com";
    let o = karat(
        &sites,
        Some(site),
        &[
            "add-system-manager",
            email,
            "--first-name",
            "Riset",
            "--password",
            "Karat#Test1",
        ],
    );
    assert_eq!((o.code, o.stdout.as_str()), (0, ""), "{}", o.stderr);
    assert_eq!(
        env.one(&format!(
            "select concat_ws('|', username, user_type, time_zone, language, enabled, first_name, \
             ifnull(last_name, 'NULL')) from tabUser where name = '{email}';\n"
        )),
        "riset|System User|Asia/Jakarta|en|1|Riset|NULL"
    );
    let expected = env.one(
        "select group_concat(name order by creation desc separator ',') from tabRole where name not in \
         ('Guest', 'All', 'Desk User', 'Administrator') and disabled = 0;\n",
    );
    let got = env.one(&format!(
        "select group_concat(role order by idx separator ',') from `tabHas Role` where parent = '{email}' and \
         parenttype = 'User';\n"
    ));
    assert_eq!(got, expected);
    assert!(got.contains("System Manager"), "{got}");
    let hash = env.one(&format!(
        "select password from __Auth where doctype = 'User' and name = '{email}' and fieldname = 'password';\n"
    ));
    assert_eq!(karat_auth::password::verify("Karat#Test1", &hash), Ok(true));
    let o = karat(&sites, Some(site), &["add-system-manager", email]);
    assert_eq!(o.code, 1);
    assert!(o.stderr.contains("DuplicateEntryError"), "{}", o.stderr);

    // 3. clear-cache ([C] 3.5).
    let s = karat_db::Sites::new(sites.clone()).get(site).await.unwrap();
    for k in [
        "changelog-research",
        "rl:research",
        "doctype_meta::KT Simple",
    ] {
        s.cache.set(k, "1", None).await.unwrap();
    }
    s.cache.hset("bootinfo", "uji", "1").await.unwrap();
    s.cache.set("metadata_version", "lama", None).await.unwrap();
    let o = karat(&sites, Some(site), &["clear-cache"]);
    assert_eq!((o.code, o.stdout.as_str()), (0, ""), "{}", o.stderr);
    assert!(s.cache.exists("changelog-research").await.unwrap());
    assert!(s.cache.exists("rl:research").await.unwrap());
    assert!(!s.cache.exists("doctype_meta::KT Simple").await.unwrap());
    assert!(!s.cache.exists("bootinfo").await.unwrap());
    assert!(s.cache.exists("metadata_version").await.unwrap());
    let mv: Option<String> = s.cache.get("metadata_version").await.ok().flatten();
    assert_ne!(mv.as_deref(), Some("lama"));

    // 4. drop-site: backup with files + summary, the DB and users are gone, the site moves to the archive.
    let host = env.host().unwrap_or_default();
    assert!(!env.users().is_empty(), "restore creates the test DB user");
    let archived = w.0.join("archived");
    let o = karat(
        &sites,
        None,
        &[
            "drop-site",
            site,
            "--db-root-password",
            &root_pw,
            "--archived-sites-path",
            archived.to_str().unwrap(),
        ],
    );
    assert_eq!(o.code, 0, "{}{}", o.stdout, o.stderr);
    let lines: Vec<&str> = o.stdout.lines().collect();
    assert_eq!(lines[0], format!("Taking backup of {site}"));
    // `verbose=True`: the dump command (masked password) and an empty line before the summary, like `take_dump`.
    assert!(
        lines[1].contains("mariadb-dump") || lines[1].contains("mysqldump"),
        "{}",
        o.stdout
    );
    assert!(lines[1].contains("--password=**********"), "{}", o.stdout);
    let at = lines
        .iter()
        .position(|l| l.starts_with(&format!("Backup Summary for {site} at ")))
        .unwrap_or_else(|| panic!("{}", o.stdout));
    for (i, title) in ["Config  ", "Database", "Public  ", "Private "]
        .iter()
        .enumerate()
    {
        assert!(
            lines[at + 1 + i].starts_with(&format!("{title}: ")),
            "{}",
            o.stdout
        );
    }
    let lines = &lines[at + 5..];
    let real = std::fs::canonicalize(&archived).unwrap();
    assert_eq!(
        lines,
        [
            "Dropping site database and user".to_owned(),
            format!("Moving site to archive under {}", real.display()),
        ]
    );
    assert_eq!(
        env.sql(
            None,
            &format!(
                "select count(*) from information_schema.schemata where schema_name = '{db}';\n"
            )
        )
        .trim(),
        "0"
    );
    assert_eq!(env.users(), "", "user {db}@% and {db}@{host} must be gone");
    assert!(!sites.join(site).exists());
    let moved = real.join(site);
    let backups: Vec<String> = std::fs::read_dir(moved.join("private/backups"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(backups.len(), 4, "{backups:?}");
    assert!(
        backups.iter().any(|n| n.ends_with("-files.tar")),
        "{backups:?}"
    );
    assert!(
        backups
            .iter()
            .any(|n| n.ends_with("-site_config_backup.json")),
        "{backups:?}"
    );
    // An archive of the same name already exists: `<site>1`; a site that has been moved no longer exists (exit 2).
    std::fs::create_dir_all(sites.join(site)).unwrap();
    std::fs::copy(
        moved.join("site_config.json"),
        sites.join(site).join("site_config.json"),
    )
    .unwrap();
    let o = karat(
        &sites,
        None,
        &[
            "drop-site",
            site,
            "--no-backup",
            "--db-root-password",
            &root_pw,
            "--archived-sites-path",
            archived.to_str().unwrap(),
        ],
    );
    assert_eq!(o.code, 0, "{}{}", o.stdout, o.stderr);
    assert!(real.join(format!("{site}1")).is_dir());
    let o = karat(&sites, None, &["drop-site", site, "--no-backup"]);
    assert_eq!(o.code, 2);

    // Cleanup (A9): Redis keys with the test DB prefix, DB, user.
    let _ = s.cache.delete_pattern("*").await;
    env.drop_db();
}
