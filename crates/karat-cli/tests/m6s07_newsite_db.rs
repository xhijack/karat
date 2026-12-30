//! `karat new-site` (M6 S7a, FR-CLI-2, DEV-59, DEV-60) through the `karat` binary.
//!
//! ```text
//! KARAT_TEST_SITES=$PWD/var/sites-karat_m6s07 KARAT_TEST_DB_ROOT_PASSWORD=... \
//!   cargo test -p karat-cli --test m6s07_newsite_db
//! ```
//!
//! The parts with a DB are skipped without both env variables. The DBs and users `karat_m6s07_<test>_<DB site>` are
//! created and dropped by this test.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_cli::mariadb::{DbParams, run_sql};
use karat_core::clock::SystemClock;
use karat_core::config::FileLock;
use karat_core::jobs::{JobEnvelope, JobId, QueueName};
use karat_jobs::queue::{RedisClients, SiteQueue, now_ms};
use serde_json::json;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// A common config without a DB server and Redis. A socket that does not exist fails immediately; a closed port is
/// retried by the pool for up to 30 seconds.
const NO_SERVER: &str = r#"{"db_socket": "/tidak/ada.sock", "redis_cache": "redis://127.0.0.1:1",
    "redis_queue": "redis://127.0.0.1:1"}"#;

/// A temporary sites directory in the cargo target directory, deleted on drop.
struct Work(PathBuf);

impl Work {
    fn new(tag: &str, common: &str) -> Work {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("s07-newsite-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sites")).unwrap();
        std::fs::write(dir.join("sites/common_site_config.json"), common).unwrap();
        Work(dir)
    }

    fn sites(&self) -> PathBuf {
        self.0.join("sites")
    }

    /// `karat <args>` without a terminal: exit code, stdout, stderr.
    fn karat(&self, args: &[&str]) -> (i32, String, String) {
        self.karat_stdin(args, "")
    }

    /// `setsid` detaches the controlling terminal so that the password prompt reads stdin; its PID stays the PID of
    /// `karat`.
    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new("setsid");
        command
            .arg("-w")
            .arg(env!("CARGO_BIN_EXE_karat"))
            .arg("--sites")
            .arg(self.sites())
            .arg("--apps")
            .arg(self.0.join("apps"))
            .args(["--assets", "/tidak/ada"])
            .args(args)
            .env("RUST_LOG", "debug")
            .env("KARAT_JOBS_BACKEND", "redis")
            .env("ALLOW_KARAT_DEV", "1")
            .env_remove("FRAPPE_SITE")
            .env_remove("MYSQL_UNIX_PORT");
        command
    }

    /// [`Work::karat`] with stdin content.
    fn karat_stdin(&self, args: &[&str], stdin: &str) -> (i32, String, String) {
        let mut child = self
            .command(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        // A command that stops earlier closes its pipe.
        let _ = child.stdin.take().unwrap().write_all(stdin.as_bytes());
        let out = child.wait_with_output().unwrap();
        let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
        (
            out.status.code().unwrap_or(-1),
            text(&out.stdout),
            text(&out.stderr),
        )
    }

    /// A `karat <args>` that keeps running: SIGTERM is sent after one stdout line satisfies `ready` (at most 60
    /// seconds). Exit code and stdout.
    fn karat_until(&self, args: &[&str], ready: fn(&str) -> bool) -> (i32, String) {
        let mut child = self
            .command(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        let (tx, rx) = mpsc::channel();
        let reader = std::thread::spawn(move || {
            let mut text = String::new();
            for line in stdout.lines().map_while(Result::ok) {
                if ready(&line) {
                    let _ = tx.send(());
                }
                text.push_str(&line);
                text.push('\n');
            }
            text
        });
        // An error also means that the process has stopped: its pipe is closed.
        let found = rx.recv_timeout(Duration::from_secs(60)).is_ok();
        let pid = child.id().to_string();
        let _ = Command::new("kill").args(["-TERM", &pid]).status();
        let deadline = Instant::now() + Duration::from_secs(40);
        while child.try_wait().unwrap().is_none() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = child.kill();
        let code = child.wait().unwrap().code().unwrap_or(-1);
        let out = reader.join().unwrap();
        assert!(found, "{args:?} ({code}): {out}");
        (code, out)
    }

    /// `karat serve` on a port that the kernel picks, until it is ready to accept connections (at most 60 seconds).
    fn serve(&self) -> Server {
        let mut child = self
            .command(&["serve", "--bind", "127.0.0.1:0"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
        let mut log = String::new();
        let addr = lines.by_ref().map_while(Result::ok).find_map(|line| {
            let rest = line.split_once(r#""message":"karat serve","addr":""#);
            let addr = rest.map(|(_, a)| a.split('"').next().unwrap().to_owned());
            log.push_str(&line);
            log.push('\n');
            addr
        });
        let reader = std::thread::spawn(move || {
            lines.map_while(Result::ok).for_each(|line| {
                log.push_str(&line);
                log.push('\n');
            });
            log
        });
        Server {
            child,
            addr: addr.expect("karat serve is not ready"),
            cookies: String::new(),
            log: Some(reader),
        }
    }

    /// Content of the sites directory: relative paths and file contents.
    fn tree(&self) -> Vec<(PathBuf, String)> {
        let sites = self.sites();
        let (mut out, mut dirs) = (Vec::new(), vec![sites.clone()]);
        while let Some(dir) = dirs.pop() {
            for entry in std::fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                let mut text = String::new();
                if path.is_dir() {
                    dirs.push(path.clone());
                } else {
                    text = std::fs::read_to_string(&path).unwrap();
                }
                out.push((path.strip_prefix(&sites).unwrap().to_owned(), text));
            }
        }
        out.sort();
        out
    }

    /// The site `ada.localhost`, which already has a `site_config.json`.
    fn existing(&self, config: &serde_json::Value) {
        self.site("ada.localhost", config);
    }

    fn site(&self, name: &str, config: &serde_json::Value) {
        let dir = self.sites().join(name);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("site_config.json"), config.to_string()).unwrap();
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A `karat serve` process and one browser session.
struct Server {
    child: Child,
    addr: String,
    cookies: String,
    log: Option<JoinHandle<String>>,
}

impl Server {
    /// Status and body of the response; the response cookies are used by the next request.
    fn request(&mut self, site: &str, method: &str, path: &str, form: &str) -> (u16, String) {
        let mut stream = TcpStream::connect(&self.addr).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(60)))
            .unwrap();
        write!(
            stream,
            "{method} {path} HTTP/1.0\r\nHost: {site}\r\nCookie: {}\r\nContent-Length: {}\r\n\
             Content-Type: application/x-www-form-urlencoded\r\n\r\n{form}",
            self.cookies,
            form.len()
        )
        .unwrap();
        let mut raw = Vec::new();
        stream.read_to_end(&mut raw).unwrap();
        let text = String::from_utf8_lossy(&raw);
        let (head, body) = text.split_once("\r\n\r\n").unwrap();
        for line in head.lines() {
            if let Some((name, value)) = line.split_once(": ")
                && name.eq_ignore_ascii_case("set-cookie")
            {
                self.cookies.push_str(value.split(';').next().unwrap());
                self.cookies.push_str("; ");
            }
        }
        let status = head.split(' ').nth(1).unwrap().parse().unwrap();
        (status, body.to_owned())
    }

    fn login(&mut self, site: &str, password: &str) -> (u16, String) {
        self.cookies.clear();
        let form = format!("usr=Administrator&pwd={password}");
        self.request(site, "POST", "/api/method/login", &form)
    }

    /// `frappe.boot` of the page `/desk`.
    fn boot(&mut self, site: &str) -> serde_json::Value {
        let (status, page) = self.request(site, "GET", "/desk", "");
        assert_eq!(status, 200, "{page}");
        let (_, boot) = page.split_once("frappe.boot = ").unwrap();
        let mut values = serde_json::Deserializer::from_str(boot).into_iter();
        values.next().unwrap().unwrap()
    }

    /// Stops the server; returns its log.
    fn stop(mut self) -> String {
        let pid = self.child.id().to_string();
        let _ = Command::new("kill").args(["-TERM", &pid]).status();
        self.child.wait().unwrap();
        self.log.take().unwrap().join().unwrap()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Rejections before any DB connection.
#[test]
fn rejected_without_db() {
    let w = Work::new("tolak", "{}");
    let (code, out, _) = w.karat(&["new-site", "frappe"]);
    assert_eq!(
        (code, out.as_str()),
        (
            1,
            "Your bench has an app called frappe, please choose another name for the site.\n"
        )
    );
    std::fs::create_dir_all(w.sites().join("ada.localhost")).unwrap();
    let (code, out, _) = w.karat(&["new-site", "ada.localhost"]);
    assert_eq!(
        (code, out.as_str()),
        (
            1,
            "Site ada.localhost already exists, use `--force` to proceed anyway\n"
        )
    );
    assert_eq!(
        std::fs::read_dir(w.sites().join("ada.localhost"))
            .unwrap()
            .count(),
        0
    );
    // MariaDB only; `--source-sql` does not exist; the site name is required.
    for args in [
        &["new-site", "x.localhost", "--db-type", "postgres"][..],
        &["new-site", "x.localhost", "--source-sql", "x.sql"][..],
        &["new-site"][..],
    ] {
        assert_eq!(w.karat(args).0, 2, "{args:?}");
    }
    assert!(!w.sites().join("x.localhost").exists());
}

/// Names that `frappe.init` rejects, also with `--force`: the existing site files are unchanged.
#[test]
fn invalid_names() {
    let w = Work::new("nama", NO_SERVER);
    w.existing(&json!({"db_name": "x"}));
    let before = w.tree();
    for name in [
        "",
        ".",
        "..",
        "...",
        "toko..localhost",
        "foo/bar",
        "ada.localhost/",
        "situs saya",
        "a:8000",
    ] {
        let (code, out, err) = w.karat(&["new-site", name, "--force", "--db-root-password", "x"]);
        assert_eq!((code, out.as_str()), (1, ""), "{name}: {err}");
        assert!(
            err.ends_with(&format!("Invalid site name `{name}`\n")),
            "{err}"
        );
        assert_eq!(w.tree(), before, "{name}");
    }
}

/// An unusable config is rejected by `new-site` and `restore` before the root password prompt (without a terminal that
/// prompt fails) and before the first connection. An empty DB name is tested only without a server, on purpose: wrong
/// code would create an anonymous user, which disturbs the login of all other users on that server.
#[test]
fn invalid_config() {
    let name = "db_name in the site config is missing or is not text";
    let user = "db_user in the site config is missing or is not text";
    for (config, expected) in [
        (json!({"developer_mode": 1}), name),
        (json!({"db_name": ""}), name),
        (json!({"db_name": 7}), name),
        (json!({"db_name": "x", "db_user": 7}), user),
        (
            json!({"db_name": "x", "db_password": 12345}),
            "db_password in the site config is not text",
        ),
        (
            json!({"db_name": "x", "db_ssl_ca": "/x.pem"}),
            "db_ssl_ca is set",
        ),
        (
            json!({"db_name": "x", "db_ssl_cert": "/x.pem"}),
            "db_ssl_cert is set",
        ),
        (
            json!({"db_name": "x", "db_ssl_key": "/x.pem"}),
            "db_ssl_key is set",
        ),
    ] {
        let w = Work::new("config", NO_SERVER);
        w.existing(&config);
        let before = w.tree();
        let sql = w.0.join("x.sql");
        std::fs::write(&sql, "").unwrap();
        let sql = sql.to_str().unwrap();
        for args in [
            &["new-site", "ada.localhost", "--force"][..],
            &["new-site", "ada.localhost", "--force", "--no-setup-db"][..],
            &["--site", "ada.localhost", "--force", "restore", sql][..],
            &["--site", "ada.localhost", "partial-restore", sql][..],
        ] {
            let (code, out, err) = w.karat(args);
            assert_eq!(code, 1, "{args:?} {config}");
            // The message of `restore` is on stdout, the message of `new-site` on stderr.
            assert!(
                (out.clone() + &err).contains(expected),
                "{args:?} {config}: {out}{err}"
            );
            // Nothing has been created yet, so `new-site` does not offer a rollback that deletes the old site
            // directory.
            assert_eq!(w.tree(), before, "{args:?} {config}");
        }
    }
}

/// A new site with `db_ssl_*` in the common config is rejected without leaving a site directory behind.
#[test]
fn tls_in_common_config() {
    let w = Work::new("tls", r#"{"db_ssl_ca": "/x.pem"}"#);
    let before = w.tree();
    let (code, _, err) = w.karat(&["new-site", "baru.localhost"]);
    assert_eq!(code, 1);
    assert!(err.contains("db_ssl_ca is set"), "{err}");
    assert_eq!(w.tree(), before);
}

/// A background process that only has sites with `db_ssl_*` fails at start with a message that names the site.
#[test]
fn background_process_with_no_site_left() {
    let w = Work::new("latar", NO_SERVER);
    w.existing(&json!({"db_name": "x", "db_ssl_ca": "/x.pem"}));
    for args in [
        &["worker"][..],
        &["schedule"][..],
        &["dev", "--port", "0"][..],
    ] {
        let (code, out, err) = w.karat(args);
        assert_eq!(code, 1, "{args:?}: {out}{err}");
        assert!(
            err.contains("site ada.localhost: db_ssl_ca is set"),
            "{args:?}: {err}"
        );
    }
}

struct Db {
    root: DbParams,
    password: String,
    name: String,
}

impl Db {
    /// A test DB and user `karat_m6s07_<tag>_<DB site>` that do not exist yet, and the common config of the test site;
    /// `None` without the env.
    fn new(tag: &str) -> Option<(Db, String)> {
        let (Some(src), Ok(password)) = (
            std::env::var_os("KARAT_TEST_SITES").map(PathBuf::from),
            std::env::var("KARAT_TEST_DB_ROOT_PASSWORD")
                .or_else(|_| std::env::var("ORACLE_DB_ROOT_PASSWORD")),
        ) else {
            eprintln!("KARAT_TEST_SITES/KARAT_TEST_DB_ROOT_PASSWORD is not set, skipped");
            return None;
        };
        let conf = karat_core::config::site_config(&src, Some("karat.localhost")).unwrap();
        let site_db = conf.db_name().unwrap().trim_start_matches("karat_");
        let db = Db {
            root: DbParams {
                user: "root".into(),
                password: Some(password.clone()),
                ..DbParams::server(&conf)
            },
            password,
            name: format!("karat_m6s07_{tag}_{site_db}"),
        };
        db.drop_all();
        let common = std::fs::read_to_string(src.join("common_site_config.json")).unwrap();
        Some((db, common))
    }

    /// The client host according to the server (`select user()`).
    fn host(&self) -> String {
        let user = self.sql("select user();\n");
        user.trim().split_once('@').unwrap().1.to_owned()
    }

    /// Hosts of the test user on the server; empty if the user does not exist.
    fn hosts(&self) -> String {
        let out = self.sql(&format!(
            "SELECT `Host` FROM `mysql`.`user` WHERE `User` = '{}';\n",
            self.name
        ));
        out.trim().to_owned()
    }

    /// An old DB with one row.
    fn marked(&self) {
        self.sql(&format!(
            "CREATE DATABASE `{0}`;\nCREATE TABLE `{0}`.`penanda` (`id` int);\n\
             INSERT INTO `{0}`.`penanda` VALUES (7);\n",
            self.name
        ));
    }

    fn count(&self, table: &str) -> String {
        let out = self.sql(&format!(
            "SELECT COUNT(*) FROM `{}`.`{table}`;\n",
            self.name
        ));
        out.trim().to_owned()
    }

    fn password_rows(&self) -> String {
        let out = self.sql(&format!(
            "SELECT `name`, `encrypted` FROM `{}`.`__Auth` WHERE `doctype` = 'User';\n",
            self.name
        ));
        out.trim().to_owned()
    }

    fn sql(&self, sql: &str) -> String {
        run_sql(&self.root, None, sql).unwrap()
    }

    fn drop_all(&self) {
        self.sql(&format!(
            "DROP DATABASE IF EXISTS `{0}`;\nDROP USER IF EXISTS '{0}'@'%';\nDROP USER IF EXISTS '{0}'@'{1}';\n",
            self.name,
            self.host()
        ));
    }
}

impl Drop for Db {
    fn drop(&mut self) {
        self.drop_all();
    }
}

/// One site with `db_ssl_*` does not stop the background processes for the other sites: that site is tried again, with
/// an error log that names it, `worker` keeps checking the other site, and `schedule` and `dev` hold the lease of the
/// other site. The DB of that other site is not created, on purpose, so that the Redis keys touched belong only to this
/// test. Its gate can therefore not be computed, and `worker` leaves the job in the queue without using up a single
/// attempt (DEV-74).
#[tokio::test]
async fn background_process_skips_tls_site() {
    let Some((db, common)) = Db::new("latar") else {
        return;
    };
    let mut common: serde_json::Value = serde_json::from_str(&common).unwrap();
    common["scheduler_tick_interval"] = json!(1);
    let w = Work::new("latar-db", &common.to_string());
    w.existing(&json!({"db_name": "x", "db_ssl_ca": "/x.pem"}));
    w.site(
        "baik.localhost",
        &json!({"db_name": db.name, "db_password": "x"}),
    );
    let skipped = |out: &str| {
        out.lines().any(|l| {
            l.contains("\"ERROR\"")
                && l.contains("cannot open the site yet; retrying")
                && l.contains("ada.localhost")
                && l.contains("db_ssl_ca is set")
        })
    };
    let redis = RedisClients::default().get(common["redis_queue"].as_str().unwrap());
    let queue = SiteQueue::new(redis, &db.name);
    let job = JobEnvelope {
        id: JobId("baik.localhost||s07".into()),
        site: "baik.localhost".into(),
        method: "frappe.ping".into(),
        queue: QueueName::Short,
        timeout: 30,
        event: None,
        job_name: None,
        is_async: true,
        at_front: false,
        user: "Administrator".into(),
        max_attempts: None,
        kwargs: serde_json::Map::new(),
    };
    queue
        .push(&job, now_ms(&SystemClock), 600, 600)
        .await
        .unwrap();
    let (code, out, err) = w.karat(&["worker", "--burst"]);
    let record = queue.record(&job.id).await.unwrap();
    let queued = queue.ids(QueueName::Short).await.unwrap();
    queue.delete(&job.id).await.unwrap();
    assert_eq!(code, 0, "{out}{err}");
    assert!(skipped(&out), "{out}");
    assert_eq!(record.attempts, 0, "{record:?}: {out}");
    assert_eq!(queued, [job.id.0], "{out}");
    let left = |l: &str| {
        l.contains("\"WARN\"")
            && l.contains("the site's jobs stay in the queue until the site opens")
            && l.contains("baik.localhost")
    };
    assert!(out.lines().any(left), "{out}");
    for args in [&["schedule"][..], &["dev", "--port", "0"][..]] {
        let (code, out) = w.karat_until(args, |l| {
            l.contains("leader lease taken") && l.contains("baik.localhost")
        });
        assert_eq!(code, 0, "{args:?}: {out}");
        assert!(skipped(&out), "{args:?}: {out}");
        assert!(out.contains("leader lease released"), "{args:?}: {out}");
    }
}

/// A command that replaces the whole DB content refuses while `karat migrate` or an app command holds the site.
#[test]
fn db_being_migrated_stays_intact() {
    let Some((db, common)) = Db::new("migrasi") else {
        return;
    };
    let w = Work::new("migrasi", &common);
    db.marked();
    w.existing(&json!({"db_name": db.name, "db_password": "x"}));
    let sql = w.0.join("x.sql");
    std::fs::write(&sql, "CREATE TABLE `__Auth` (`name` int);\n").unwrap();
    let sql = sql.to_str().unwrap();
    for name in [
        "uninstall_app",
        "install_app",
        "migrate_all_sites",
        "bench_migrate",
    ] {
        let dir = w.sites().join("ada.localhost");
        let _lock = FileLock::acquire(&dir, name, Duration::ZERO).unwrap();
        for args in [
            &["new-site", "ada.localhost", "--force"][..],
            &["--site", "ada.localhost", "--force", "restore", sql][..],
        ] {
            let root = ["--db-root-password", db.password.as_str()];
            let (code, out, err) = w.karat(&[args, &root].concat());
            assert_eq!(db.count("penanda"), "1", "{name}: {args:?}");
            assert_eq!(db.hosts(), "", "{name}: {args:?}");
            assert_eq!(code, 1, "{name}: {args:?}");
            assert!((out.clone() + &err).contains(name), "{args:?}: {out}{err}");
        }
    }
}

/// DEV-91: the `<f>.gpg` next to `<f>` may be the only intact backup. The restore stops before changing anything,
/// also with `--force`, and both files are untouched.
#[test]
fn decryption_leftover_rejected() {
    let Some((db, common)) = Db::new("sisa") else {
        return;
    };
    let w = Work::new("sisa", &common);
    db.marked();
    w.existing(&json!({"db_name": db.name, "db_password": "x"}));
    let file = |name: &str| w.0.join(name).to_str().unwrap().to_owned();
    let (sql, public, private) = (file("x.sql"), file("f.tar"), file("p.tar"));
    let site = &["--site", "ada.localhost"][..];
    let root = ["--db-root-password", db.password.as_str()];
    let restore = [
        &["restore", sql.as_str(), "--encryption-key", "k"][..],
        &["--with-public-files", public.as_str()],
        &["--with-private-files", private.as_str()],
        &root,
    ]
    .concat();
    let partial = &["partial-restore", sql.as_str(), "--encryption-key", "k"][..];
    let plain = &b"CREATE TABLE `__Auth` (`name` int);\n"[..];
    let encrypted = &b"\x8c\x0d\x04\x09"[..];
    for content in [plain, encrypted] {
        for path in [&sql, &public, &private] {
            std::fs::write(path, content).unwrap();
        }
        for (path, command) in [
            (&sql, restore.as_slice()),
            (&public, restore.as_slice()),
            (&private, restore.as_slice()),
            (&sql, partial),
        ] {
            let gpg = format!("{path}.gpg");
            std::fs::write(&gpg, "asli").unwrap();
            for force in [&[][..], &["--force"][..]] {
                let args = [site, force, command].concat();
                let (code, out, err) = w.karat(&args);
                assert_eq!(db.count("penanda"), "1", "{args:?}");
                assert_eq!(db.hosts(), "", "{args:?}");
                assert_eq!(code, 1, "{args:?}: {out}{err}");
                let want = format!("{gpg} already exists next to {path}");
                assert!(out.contains(&want), "{args:?}: {out}{err}");
                assert_eq!(std::fs::read(path).unwrap(), content, "{args:?}");
                assert_eq!(std::fs::read(&gpg).unwrap(), b"asli", "{args:?}");
            }
            std::fs::remove_file(&gpg).unwrap();
        }
    }
}

/// A slash after the name of an existing site (shell completion) does not touch its DB or files.
#[test]
fn slash_does_not_drop_db() {
    let Some((db, common)) = Db::new("miring") else {
        return;
    };
    let w = Work::new("miring", &common);
    db.marked();
    w.existing(&json!({"db_name": db.name, "db_password": "x"}));
    let sql = w.0.join("x.sql");
    std::fs::write(&sql, "CREATE TABLE `__Auth` (`name` int);\n").unwrap();
    let before = w.tree();
    for args in [
        &["new-site", "ada.localhost/", "--force"][..],
        &["drop-site", "ada.localhost/", "--force"][..],
        &["drop-site", "ada.localhost/", "--no-backup"][..],
        &[
            "--site",
            "ada.localhost/",
            "--force",
            "restore",
            sql.to_str().unwrap(),
        ][..],
    ] {
        let mut args = args.to_vec();
        args.extend_from_slice(&["--db-root-password", &db.password]);
        let (code, out, err) = w.karat(&args);
        assert_eq!(db.count("penanda"), "1", "{args:?}");
        assert_eq!(code, 1, "{args:?}");
        assert!(
            (out.clone() + &err).contains("Invalid site name `ada.localhost/`"),
            "{args:?}: {out}{err}"
        );
        assert_eq!(w.tree(), before, "{args:?}");
    }
}

/// `drop-site --force` continues even if the backup fails, but its error is printed.
#[test]
fn drop_force_prints_backup_error() {
    let Some((db, common)) = Db::new("buang") else {
        return;
    };
    let w = Work::new("buang", &common);
    db.marked();
    w.existing(&json!({"db_name": db.name, "db_password": "x"}));
    let root = ["--db-root-password", db.password.as_str()];
    let (code, out, err) = w.karat(&["drop-site", "ada.localhost", "--force", root[0], root[1]]);
    assert_eq!(code, 0, "{out}{err}");
    assert!(
        err.contains("Warning: backup of ada.localhost's database failed, dropping it anyway: "),
        "{err}"
    );
}

/// Commands that drop the DB reject an unusable config while the old DB, user, and site directory are still intact.
#[test]
fn old_db_stays_intact() {
    let Some((db, common)) = Db::new("utuh") else {
        return;
    };
    let w = Work::new("utuh", &common);
    db.marked();
    let sql = w.0.join("x.sql");
    std::fs::write(&sql, "CREATE TABLE `__Auth` (`name` int);\n").unwrap();
    let sql = sql.to_str().unwrap();
    let new_site = &["new-site", "ada.localhost", "--force"][..];
    let restore = &["--site", "ada.localhost", "--force", "restore", sql][..];
    let drop_site = &["drop-site", "ada.localhost", "--no-backup"][..];
    let drop_force = &["drop-site", "ada.localhost", "--force"][..];
    let number = (
        json!(12345),
        "",
        "db_password in the site config is not text",
    );
    let tls = (json!("x"), "/x.pem", "db_ssl_ca is set");
    for (args, (password, ca, expected)) in [
        (new_site, &number),
        (new_site, &tls),
        (restore, &number),
        (restore, &tls),
        (drop_site, &tls),
        (drop_force, &tls),
    ] {
        w.existing(&json!({"db_name": db.name, "db_password": password, "db_ssl_ca": ca}));
        let mut args = args.to_vec();
        args.extend_from_slice(&["--db-root-password", &db.password]);
        let before = w.tree();
        let (code, out, err) = w.karat(&args);
        assert_eq!(db.count("penanda"), "1", "{args:?}");
        assert_eq!(db.hosts(), "", "{args:?}");
        assert_eq!(code, 1, "{args:?}");
        assert!(
            (out.clone() + &err).contains(expected),
            "{args:?}: {out}{err}"
        );
        assert_eq!(w.tree(), before, "{args:?}");
    }
}

/// The Administrator password is already stored when an app after frappe fails (`utils/install.py:after_install` 44 and
/// 65), and an empty host scope means the connection host. The password is asked once even if `--install-app` names
/// frappe again: stdin has only one line. The initial DB is replaced by a small script that records frappe as
/// installed, so that this test does not repeat a full install.
#[test]
fn password_saved_before_next_app() {
    let Some((db, common)) = Db::new("app2") else {
        return;
    };
    let w = Work::new("app2", &common);
    let dir = w.0.join("apps/frappe/frappe/database/mariadb");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("framework_mariadb.sql"),
        "CREATE TABLE `tabSingles` (`doctype` varchar(255), `field` varchar(255), `value` longtext);\n\
         CREATE TABLE `tabDefaultValue` (`parent` varchar(140), `defkey` varchar(140), `defvalue` text);\n\
         INSERT INTO `tabDefaultValue` VALUES ('__global', 'installed_apps', '[\"frappe\"]');\n",
    )
    .unwrap();
    let args = [
        "new-site",
        "m6s07c.localhost",
        "--db-name",
        &db.name,
        "--db-root-password",
        &db.password,
        "--mariadb-user-host-login-scope",
        "",
        "--install-app",
        "frappe",
        "--install-app",
        "s07_tidak_ada",
    ];
    let (code, out, err) = w.karat_stdin(&args, "AdminUjiS07\n");
    assert_eq!(code, 1, "{out}\n{err}");
    assert!(
        out.contains("App frappe already installed\n"),
        "{out}\n{err}"
    );
    assert!(err.contains("App s07_tidak_ada not in apps.txt"), "{err}");
    assert_eq!(db.password_rows(), "Administrator\t0");
    assert_eq!(db.hosts(), db.host());
}

#[test]
fn new_site_db() {
    let Some((db, common)) = Db::new("ns") else {
        return;
    };
    let w = Work::new("db", &common);
    let admin = karat_core::random::generate_hash(20).unwrap();
    let create = |site: &str, extra: &[&str]| {
        let mut args = vec![
            "new-site",
            site,
            "--db-name",
            &db.name,
            "--db-password",
            "UjiS07'\\`x",
            "--db-root-password",
            &db.password,
            "--admin-password",
            &admin,
            "--mariadb-user-host-login-scope",
            "%",
            "--verbose",
        ];
        args.extend_from_slice(extra);
        w.karat(&args)
    };
    let name = &db.name;

    // Without `--force`: the old DB and its content are intact.
    db.marked();
    let (code, out, _) = create("m6s07b.localhost", &[]);
    assert_eq!(code, 1);
    assert!(
        out.ends_with(&format!(
            "Database {name} already exists, please drop it manually or pass `--force`.\n"
        )),
        "{out}"
    );
    assert_eq!(db.count("penanda"), "1");

    // `--force` creates that DB again. What an interrupted migrate and restore left behind does not hold the new site.
    let site = "m6s07.localhost";
    let left =
        ["migrate_unfinished", "restore_unfinished.json"].map(|n| w.sites().join(site).join(n));
    std::fs::create_dir_all(w.sites().join(site)).unwrap();
    for path in &left {
        std::fs::write(path, "{}").unwrap();
    }
    let started = std::time::Instant::now();
    let (code, out, err) = create(site, &["--force", "--set-default"]);
    println!("new-site: {:.1} seconds", started.elapsed().as_secs_f64());
    assert_eq!(code, 0, "{out}\n{err}");
    for path in &left {
        assert!(!path.exists(), "{}", path.display());
    }
    let head = format!(
        "Created or updated user {name}\nCreated database {name}\nGranted privileges to user {name} and database \
         {name}\nStarting database import...\nImported from database "
    );
    assert!(out.starts_with(&head), "{out}");
    assert!(out.contains("\nInstalling frappe...\n"), "{out}");
    assert!(
        out.ends_with(&format!(
            "*** Scheduler is disabled ***\nCurrent Site set to {site}\n"
        )),
        "{out}"
    );
    for secret in ["UjiS07", admin.as_str(), db.password.as_str()] {
        assert!(
            !out.contains(secret) && !err.contains(secret),
            "secret in the output:\n{out}\n{err}"
        );
    }

    let dir = w.sites().join(site);
    let config = dir.join("site_config.json");
    let mode = std::fs::metadata(&config).unwrap().permissions().mode();
    assert_eq!(
        mode & 0o777,
        0o600,
        "{}: mode 0777 means that its file system does not store modes (NTFS); point target/tmp to ext4",
        config.display()
    );
    let mut conf: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&config).unwrap()).unwrap();
    // `flow/daemon/lifecycle.py:provision_site`.
    let flow = conf.as_object_mut().unwrap().remove("flow_server_secret");
    let flow = flow.unwrap().as_str().unwrap().to_owned();
    assert!(flow.len() == 48 && !out.contains(&flow) && !err.contains(&flow));
    assert_eq!(
        conf,
        json!({
            "db_name": name, "db_password": "UjiS07'\\`x", "db_type": "mariadb", "db_user": name,
            "installed_apps": ["frappe"],
        })
    );
    for d in ["public/files", "private/backups", "private/files", "logs"] {
        assert!(dir.join(d).is_dir(), "{d}");
    }
    let common = std::fs::read_to_string(w.sites().join("common_site_config.json")).unwrap();
    assert!(common.contains(&format!("\"default_site\": \"{site}\"")));
    assert_eq!(db.count("tabDocType"), "333");
    assert_eq!(db.password_rows(), "Administrator\t0");
    let tables = db.sql(&format!("SHOW TABLES FROM `{name}`;\n"));
    assert!(!tables.contains("penanda"));

    // An app in `--apps` that is not installed on this site.
    let another = w.0.join("apps/s07lain/s07lain");
    std::fs::create_dir_all(&another).unwrap();
    std::fs::write(another.join("__init__.py"), "").unwrap();
    std::fs::write(another.join("modules.txt"), "S07 Lain\n").unwrap();

    // The site is usable: login, then Desk opens in the setup wizard.
    let mut server = w.serve();
    let (status, body) = server.login(site, "salah");
    assert_eq!(status, 401, "{body}");
    assert_eq!(server.request(site, "GET", "/desk", "").0, 301);
    let (status, body) = server.login(site, &admin);
    assert!(status == 200 && body.contains("\"Logged In\""), "{body}");
    let boot = server.boot(site);
    let keys: Vec<&str> = boot
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    let after = |key: &str| keys[keys.iter().position(|k| *k == key).unwrap() + 1];
    assert_eq!(after("sysdefaults"), "setup_wizard_url");
    assert_eq!(after("setup_wizard_url"), "server_date");
    assert_eq!(after("setup_wizard_requires"), "home_page");
    assert_eq!(boot["setup_wizard_url"], "/app/setup-wizard");
    assert_eq!(boot["setup_wizard_requires"], json!([]));
    assert_eq!(boot["home_page"], "setup-wizard");
    assert_eq!(boot["sysdefaults"]["setup_complete"], false);
    assert_eq!(boot["user"]["name"], "Administrator");
    assert_eq!(boot["module_app"]["core"], "frappe");
    assert_eq!(boot["module_app"].get("s07_lain"), None);
    let log = server.stop();
    assert!(!log.contains(&admin) && !log.contains("UjiS07"), "{log}");

    // Without the default `desktop:home_page` (`skip_setup_wizard`): `frappe.get_doc("Page", None)` is not found.
    db.sql(&format!(
        "DELETE FROM `{name}`.`tabDefaultValue` WHERE `defkey` = 'desktop:home_page';\n"
    ));
    assert_eq!(w.karat(&["clear-cache", "--site", site]).0, 0);
    let mut server = w.serve();
    assert_eq!(server.login(site, &admin).0, 200);
    assert_eq!(server.boot(site)["home_page"], "desktop");
    server.stop();
}
