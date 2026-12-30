//! Setup wizard on a new site (M6 S17, FR-DESK-1, DEV-87) through the `karat` binary: a language
//! other than English, masking of secrets, the submit lock across two processes, submit through `GET`, and the users
//! that are touched. Then `sync_dashboards` once more after `install_app`: it writes nothing (K-M6-42). `karat migrate`
//! after the wizard: no DDL, and the wizard's result stays.
//!
//! ```text
//! KARAT_TEST_SITES=$PWD/var/sites-karat_m6s17 KARAT_TEST_DB_ROOT_PASSWORD=... \
//!   cargo test -p karat-cli --test m6s17_setup_wizard_db
//! ```
//!
//! Skipped without both env variables. This test creates and drops the DB and user `karat_m6s17_uji_<site DB>` and its
//! Redis keys.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_cli::GlobalOpts;
use karat_cli::install::{InstallOpts, install_app};
use karat_cli::mariadb::{DbParams, run_sql};
use karat_cli::post_schema_updates::sync_dashboards;
use karat_cli::sites::SiteRunner;
use karat_core::config::{ConfigError, FileLock};
use karat_sdk::app::{AppCallables, AppDef, AppSet, install_apps};
use karat_sdk::report::ReportRegistry;
use serde_json::{Value as Json, json};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Barrier};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

const SITE: &str = "m6s17.localhost";
const APP: &str = "s17app";
const WEB: &str = "s17-web@example.com";
const DESK: &str = "s17-desk@example.com";
/// Values that must not appear in any log.
const SECRET: &str = "S17-Rahasia#Kuat-91x";
const PY: &str = "frappe.desk.page.setup_wizard.setup_wizard";
const FRAPPE_DONE: &str =
    "SELECT `is_setup_complete` FROM `tabInstalled Application` WHERE `app_name` = 'frappe'";
const RESET_DONE: &str = "UPDATE `tabInstalled Application` SET `is_setup_complete` = 0";
/// Time zone written by the `set_timezone` job.
const STANDARD_ZONES: &str =
    "SELECT DISTINCT `time_zone` FROM `tabUser` WHERE `name` IN ('Administrator', 'Guest')";

/// Work site: test DB, sites directory, and the `karat` binary.
struct Work {
    dir: PathBuf,
    root: DbParams,
    password: String,
    db: String,
}

impl Work {
    fn new() -> Option<Work> {
        let src = PathBuf::from(std::env::var_os("KARAT_TEST_SITES")?);
        let password = std::env::var("KARAT_TEST_DB_ROOT_PASSWORD")
            .or_else(|_| std::env::var("ORACLE_DB_ROOT_PASSWORD"))
            .ok()?;
        let conf = karat_core::config::site_config(&src, Some("karat.localhost")).unwrap();
        let site_db = conf.db_name().unwrap().trim_start_matches("karat_");
        let w = Work {
            dir: Path::new(env!("CARGO_TARGET_TMPDIR"))
                .join(format!("s17-wizard-{}", std::process::id())),
            root: DbParams {
                user: "root".into(),
                password: Some(password.clone()),
                ..DbParams::server(&conf)
            },
            password,
            db: format!("karat_m6s17_uji_{site_db}"),
        };
        w.drop_db();
        std::fs::create_dir_all(w.dir.join("sites")).unwrap();
        let common = "common_site_config.json";
        std::fs::copy(src.join(common), w.dir.join("sites").join(common)).unwrap();
        w.flush_redis();
        w.write_app();
        Some(w)
    }

    /// App with one document in `<module>_dashboard`, the folder that `sync_dashboards` reads.
    fn write_app(&self) {
        let app = self.dir.join("apps").join(APP).join(APP);
        let doc = app.join("uji_dasbor/uji_dasbor_dashboard/s17_dasbor");
        std::fs::create_dir_all(&doc).unwrap();
        std::fs::write(app.join("__init__.py"), "").unwrap();
        std::fs::write(app.join("modules.txt"), "Uji Dasbor\n").unwrap();
        let text = json!({
            "doctype": "Role", "name": "S17 Dasbor", "role_name": "S17 Dasbor", "desk_access": 1,
            "modified": "2026-01-02 10:00:00.000000",
        });
        std::fs::write(doc.join("s17_dasbor.json"), text.to_string()).unwrap();
    }

    /// Raw reply (RESP) of one Redis command on the test `redis_cache` server.
    fn redis(&self, command: &[&str]) -> String {
        let sites = self.dir.join("sites");
        let conf = karat_core::config::site_config(&sites, None).unwrap();
        let addr = conf
            .str("redis_cache")
            .unwrap()
            .trim_start_matches("redis://");
        let mut stream = TcpStream::connect(addr).unwrap();
        for parts in [command, &["QUIT"]] {
            write!(stream, "*{}\r\n", parts.len()).unwrap();
            for part in parts {
                write!(stream, "${}\r\n{part}\r\n", part.len()).unwrap();
            }
        }
        let mut answer = Vec::new();
        stream.read_to_end(&mut answer).unwrap();
        String::from_utf8_lossy(&answer).into_owned()
    }

    /// Drop the Redis keys prefixed with the test DB.
    fn flush_redis(&self) {
        let prefix = format!("{}|", self.db);
        let keys = self.redis(&["KEYS", &format!("{prefix}*")]);
        for key in keys.lines().filter(|k| k.starts_with(&prefix)) {
            self.redis(&["DEL", key]);
        }
    }

    fn drop_db(&self) {
        let db = &self.db;
        let users = format!("SELECT `host` FROM `mysql`.`user` WHERE `user` = '{db}';\n");
        let mut sql = format!("DROP DATABASE IF EXISTS `{db}`;\n");
        for host in run_sql(&self.root, None, &users).unwrap().lines() {
            sql.push_str(&format!("DROP USER '{db}'@'{host}';\n"));
        }
        run_sql(&self.root, None, &sql).unwrap();
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_karat"));
        c.arg("--sites")
            .arg(self.dir.join("sites"))
            .arg("--apps")
            .arg(self.dir.join("apps"))
            .args(["--assets", "/tidak/ada"])
            .args(args)
            .env("RUST_LOG", "debug")
            .env("KARAT_JOBS_BACKEND", "redis")
            .env("KARAT_DB_MAX_CONNECTIONS", "4")
            .env_remove("FRAPPE_SITE")
            .stdin(Stdio::null());
        c
    }

    fn karat(&self, args: &[&str]) -> String {
        let out = self.command(args).output().unwrap();
        let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
        let all = text(&out.stdout) + &text(&out.stderr);
        assert!(out.status.success(), "{args:?}: {all}");
        all
    }

    /// Result rows as tab-separated text.
    fn rows(&self, sql: &str) -> Vec<String> {
        run_sql(&self.root, Some(&self.db), &format!("{sql};\n"))
            .unwrap()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    /// Rows of `sql`, waiting until there are any. The pause is above 100 ms: MariaDB does not refresh the content of
    /// `innodb_trx` while that table is read more often than that.
    fn wait_rows(&self, sql: &str) -> Vec<String> {
        let started = Instant::now();
        loop {
            let rows = self.rows(sql);
            if !rows.is_empty() {
                return rows;
            }
            assert!(started.elapsed() < Duration::from_secs(30), "{sql}");
            std::thread::sleep(Duration::from_millis(200));
        }
    }

    /// Lock the System Settings rows in `tabSingles` from another connection, until the returned value is dropped.
    fn hold_system_settings(&self) -> Hold<'_> {
        let (root, db) = (self.root.clone(), self.db.clone());
        let thread = std::thread::spawn(move || {
            let sql = "START TRANSACTION;\nSELECT `field` FROM `tabSingles` WHERE `doctype` = 'System Settings' FOR \
                       UPDATE;\nSELECT SLEEP(60);\n";
            // The connection is closed by `Hold::drop`.
            let _ = run_sql(&root, Some(&db), sql);
        });
        let id = self.wait_rows(
            "SELECT `id` FROM `information_schema`.`processlist` WHERE `db` = DATABASE() AND `info` = 'SELECT SLEEP(60)'",
        );
        Hold {
            work: self,
            id: id[0].clone(),
            thread: Some(thread),
        }
    }

    /// Value of one System Settings field.
    fn setting(&self, field: &str) -> Vec<String> {
        self.rows(&format!(
            "SELECT `value` FROM `tabSingles` WHERE `doctype` = 'System Settings' AND `field` = '{field}'"
        ))
    }

    /// Checksum of every table except what `Session.update` writes after the response is sent: `tabSessions`, and
    /// `last_ip` and `last_active` in `tabUser`. The `tabUser` rows are compared without those two columns.
    fn digest(&self) -> BTreeMap<String, String> {
        let tables = self.rows("SHOW TABLES");
        let list: Vec<String> = tables
            .iter()
            .filter(|t| *t != "tabSessions" && *t != "tabUser")
            .map(|t| format!("`{t}`"))
            .collect();
        assert!(list.len() > 200, "{}", list.len());
        let mut out: BTreeMap<String, String> = self
            .rows(&format!("CHECKSUM TABLE {}", list.join(", ")))
            .iter()
            .map(|r| {
                let (table, sum) = r.split_once('\t').unwrap();
                (table.rsplit('.').next().unwrap().to_owned(), sum.to_owned())
            })
            .collect();
        let columns = self.user_columns("'last_ip', 'last_active'");
        let users = self.rows(&format!("SELECT {columns} FROM `tabUser` ORDER BY `name`"));
        assert!(users.len() > 1, "{users:?}");
        out.insert("tabUser".to_owned(), users.join("\n"));
        out
    }

    /// Columns of `tabUser` except `skip`, for `SELECT`.
    fn user_columns(&self, skip: &str) -> String {
        let columns = self.rows(&format!(
            "SELECT `column_name` FROM `information_schema`.`columns` WHERE `table_schema` = DATABASE() AND `table_name` \
             = 'tabUser' AND `column_name` NOT IN ({skip}) ORDER BY `ordinal_position`"
        ));
        format!("`{}`", columns.join("`, `"))
    }

    /// Tables that changed since `before`.
    fn changed(&self, before: &BTreeMap<String, String>) -> Vec<String> {
        self.digest()
            .into_iter()
            .filter(|(table, sum)| before.get(table) != Some(sum))
            .map(|(table, _)| table)
            .collect()
    }

    /// User and Has Role rows except `except`, without the columns filled by login and the `set_timezone` job.
    fn users_except(&self, except: &str) -> Vec<String> {
        let columns = self.user_columns(
            "'time_zone', 'last_login', 'last_ip', 'last_active', 'last_known_versions'",
        );
        let mut out = self.rows(&format!(
            "SELECT {columns} FROM `tabUser` WHERE `name` <> '{except}' ORDER BY `name`"
        ));
        out.extend(self.rows(&format!(
            "SELECT * FROM `tabHas Role` WHERE `parent` <> '{except}' ORDER BY `name`"
        )));
        out.extend(self.rows(&format!(
            "SELECT * FROM `__Auth` WHERE `name` <> '{except}' ORDER BY `doctype`, `name`, `fieldname`"
        )));
        out
    }

    fn serve(&self) -> Server {
        let mut child = self
            .command(&["serve", "--bind", "127.0.0.1:0"])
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
            log: Some(reader),
        }
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        self.drop_db();
        self.flush_redis();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

struct Hold<'a> {
    work: &'a Work,
    id: String,
    thread: Option<JoinHandle<()>>,
}

impl Drop for Hold<'_> {
    fn drop(&mut self) {
        let _ = run_sql(&self.work.root, None, &format!("KILL {};\n", self.id));
        let _ = self.thread.take().map(JoinHandle::join);
    }
}

struct Server {
    child: Child,
    addr: String,
    log: Option<JoinHandle<String>>,
}

impl Server {
    fn session(&self) -> Session {
        Session {
            addr: self.addr.clone(),
            cookies: BTreeMap::new(),
        }
    }

    fn login(&self, user: &str, password: &str) -> Session {
        let mut s = self.session();
        let (status, body) = s.post("login", &json!({ "usr": user, "pwd": password }));
        assert_eq!(status, 200, "{user}: {body}");
        s
    }

    /// Stop the server; return its log.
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

/// One browser session.
#[derive(Clone)]
struct Session {
    addr: String,
    cookies: BTreeMap<String, String>,
}

impl Session {
    /// `POST /api/method/<method>` with a JSON body: status and JSON response.
    fn post(&mut self, method: &str, body: &Json) -> (u16, Json) {
        self.post_path(&format!("/api/method/{method}"), body)
    }

    fn post_path(&mut self, path: &str, body: &Json) -> (u16, Json) {
        let (status, body) = self.request("POST", path, &body.to_string());
        (status, serde_json::from_str(&body).unwrap_or(Json::Null))
    }

    fn request(&mut self, verb: &str, path: &str, body: &str) -> (u16, String) {
        let mut stream = TcpStream::connect(&self.addr).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(60)))
            .unwrap();
        let cookies: Vec<String> = self
            .cookies
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect();
        write!(
            stream,
            "{verb} {path} HTTP/1.0\r\nHost: {SITE}\r\nCookie: {}\r\nContent-Length: {}\r\nAccept: application/json\r\n\
             Content-Type: application/json\r\n\r\n{body}",
            cookies.join("; "),
            body.len()
        )
        .unwrap();
        let mut raw = Vec::new();
        stream.read_to_end(&mut raw).unwrap();
        let text = String::from_utf8_lossy(&raw);
        let (head, body) = text.split_once("\r\n\r\n").unwrap();
        for line in head.lines() {
            if let Some((name, value)) = line.split_once(": ")
                && name.eq_ignore_ascii_case("set-cookie")
                && let Some((k, v)) = value.split(';').next().unwrap().split_once('=')
            {
                self.cookies.insert(k.to_owned(), v.to_owned());
            }
        }
        let status = head.split(' ').nth(1).unwrap().parse().unwrap();
        (status, body.to_owned())
    }

    /// Method wizard.
    fn wizard(&mut self, method: &str, body: &Json) -> (u16, Json) {
        self.post(&format!("{PY}.{method}"), body)
    }
}

fn region(country: &str, currency: &str, timezone: &str) -> Json {
    json!({ "country": country, "currency": currency, "timezone": timezone, "language": "English" })
}

fn ok() -> Json {
    json!({ "message": { "status": "ok" } })
}

/// One site for the whole file: installing it takes the longest.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn setup_wizard() {
    let Some(w) = Work::new() else {
        eprintln!("KARAT_TEST_SITES/KARAT_TEST_DB_ROOT_PASSWORD is not set, skipped");
        return;
    };
    let admin = karat_core::random::generate_hash(20).unwrap();
    w.karat(&[
        "new-site",
        SITE,
        "--db-name",
        &w.db,
        "--db-root-password",
        &w.password,
        "--admin-password",
        &admin,
        "--mariadb-user-host-login-scope",
        "%",
    ]);
    // Two processes serving the same site.
    let (a, b) = (w.serve(), w.serve());
    let mut root = a.login("Administrator", &admin);
    for (email, user_type) in [(WEB, "Website User"), (DESK, "System User")] {
        let mut doc = json!({
            "email": email, "first_name": "S17", "user_type": user_type, "send_welcome_email": 0,
            "new_password": SECRET,
        });
        if email == DESK {
            doc["roles"] = json!([{ "role": "Desk User" }]);
        }
        let (status, body) = root.post_path("/api/resource/User", &doc);
        assert_eq!(status, 200, "{email}: {body}");
    }
    w.karat(&["worker", "--burst"]);

    load_messages(&w, &mut root);
    secrets_are_not_logged(&w, &mut root);
    exception_email_is_ignored(&w, &admin);
    only_that_user(&w, &mut root);
    lock_held_by_another_submit(&w, &mut root);
    lock_held_during_stages(&w, &mut root);
    concurrent_submit(&w, &a, &b, &admin);
    after_completion(&w, &mut a.login("Administrator", &admin));
    let mut root = a.login("Administrator", &admin);
    migrate_after_wizard(&w, &mut root);
    submit_through_get(&w, &mut root);

    for log in [a.stop(), b.stop()] {
        assert!(!log.is_empty() && !log.contains(SECRET) && !log.contains(&admin));
    }
    let runner = runner(&w).await;
    commit_before_lock_release(&w, &runner).await;
    old_read_view(&w, &runner).await;
    dashboard_once_more(&w, &runner).await;
}

/// Job `save_to_db`: the Error Log of a 500 error moves from the Redis queue to the table.
fn save_to_db(w: &Work, root: &mut Session) {
    let job = "SELECT `name` FROM `tabScheduled Job Type` WHERE `method` = 'frappe.deferred_insert.save_to_db'";
    let job = json!({ "name": w.rows(job)[0] }).to_string();
    let module = "frappe.core.doctype.scheduled_job_type.scheduled_job_type";
    let (status, answer) = root.post(&format!("{module}.execute_event"), &json!({ "doc": job }));
    assert_eq!(status, 200, "{answer}");
    w.karat(&["worker", "--burst"]);
    let queue = format!("{}|insert_queue_for_Error Log", w.db);
    assert_eq!(w.redis(&["LLEN", &queue]).lines().next(), Some(":0"));
}

/// `load_messages`: the site's default language changes. Translations for languages other than English are empty
/// (S-DESK-07); the ones for English are country names.
fn load_messages(w: &Work, root: &mut Session) {
    let site = "SELECT `defvalue` FROM `tabDefaultValue` WHERE `defkey` = 'lang' AND `parent` = '__default'";
    for (language, code, country) in [
        ("Deutsch", "de", Json::Null),
        ("English", "en", json!("Czechia")),
    ] {
        let (status, answer) = root.wizard("load_messages", &json!({ "language": language }));
        assert_eq!(
            (status, &answer["message"]),
            (200, &json!(code)),
            "{answer}"
        );
        assert_eq!(answer["__messages"]["Czech Republic"], country, "{answer}");
        assert_eq!(w.rows(site), [code]);
    }
}

/// Calls that fail, both inside and before the handler: Error Log and `logs/setup-wizard.log` are written without the
/// secret values, the rest intact.
fn secrets_are_not_logged(w: &Work, root: &mut Session) {
    let before = w.digest();
    let mut args = region("Atlantis", "INR", "Asia/Kolkata");
    args["email"] = json!("s17-baru@example.com");
    args["password"] = json!(SECRET);
    args["app"] = json!({ "api_secret": SECRET });
    for body in [json!({ "args": args }), json!({ "args": args.to_string() })] {
        let (status, answer) = root.wizard("setup_complete", &body);
        assert_eq!(status, 417, "{answer}");
        assert!(
            answer["setup_wizard_failure_message"].is_string(),
            "{answer}"
        );
    }
    // The 500 path: the arguments cannot be read.
    let (status, answer) = root.wizard(
        "setup_complete",
        &json!({ "args": format!("{{\"password\": \"{SECRET}\"") }),
    );
    assert_eq!(status, 500, "{answer}");
    // A required argument that is not sent is rejected before the handler runs, in both API versions.
    let initialize = format!("{PY}.initialize_system_settings_and_user");
    let user = json!({ "email": "s17-baru@example.com", "full_name": null, "password": SECRET });
    for (prefix, user) in [
        ("/api/method", user.clone()),
        ("/api/v2/method", json!(user.to_string())),
    ] {
        let path = format!("{prefix}/{initialize}");
        let (status, answer) = root.post_path(&path, &json!({ "user_data": user }));
        assert_eq!(status, 500, "{path}: {answer}");
    }
    // Fails at the first user, after both arguments are read.
    let settings = json!({
        "country": "India", "language": "en", "currency": "INR", "time_zone": "Asia/Kolkata", "api_token": SECRET,
    });
    let (status, answer) = root.post(
        &initialize,
        &json!({ "system_settings_data": settings.to_string(), "user_data": user }),
    );
    assert_eq!(status, 500, "{answer}");
    assert_eq!(w.changed(&before), ["tabError Log"]);
    let mut logs = w.rows("SELECT `method`, `error`, `metadata` FROM `tabError Log`");
    assert_eq!(logs.len(), 2, "{logs:?}");
    // The 500 errors wait in the Redis queue until the `save_to_db` job.
    let queue = format!("{}|insert_queue_for_Error Log", w.db);
    let queued = w.redis(&["LRANGE", &queue, "0", "-1"]);
    // One from the text that is not JSON, one per missing argument, two from the failures inside the handler.
    assert_eq!(queued.matches("********").count(), 5, "{queued}");
    logs.push(queued);
    // Then that job moves them to the table.
    save_to_db(w, root);
    let moved = w.rows("SELECT * FROM `tabError Log`");
    assert_eq!(moved.len(), 6, "{moved:?}");
    logs.extend(moved);
    assert!(logs.iter().all(|l| !l.contains(SECRET)), "{logs:?}");
    assert!(
        logs.iter()
            .any(|l| l.contains("********") && l.contains("Atlantis"))
    );
    let file = std::fs::read_to_string(w.dir.join("logs/setup-wizard.log")).unwrap();
    assert!(
        file.contains("Atlantis") && file.contains("********"),
        "{file}"
    );
    assert!(!file.contains(SECRET), "{file}");
}

/// The config `setup_wizard_exception_email` does not change the response of a failed submit (DEV-98): the original
/// error is still returned, `setup_wizard_failure_message`, Error Log and `setup-wizard.log` are still written, and no
/// email is queued, with or without an outgoing email account.
fn exception_email_is_ignored(w: &Work, admin: &str) {
    let path = w.dir.join("sites").join(SITE).join("site_config.json");
    let text = std::fs::read_to_string(&path).unwrap();
    let mut conf: Json = serde_json::from_str(&text).unwrap();
    conf["setup_wizard_exception_email"] = json!("s17-galat@example.com");
    std::fs::write(&path, conf.to_string()).unwrap();
    let server = w.serve();
    let mut root = server.login("Administrator", admin);
    let log = w.dir.join("logs/setup-wizard.log");
    let args = region("Atlantis", "INR", "Asia/Kolkata");
    for account in [false, true] {
        if account {
            w.rows(
                "INSERT INTO `tabEmail Account` (`name`, `email_id`, `enable_outgoing`, `default_outgoing`, \
                 `smtp_server`, `smtp_port`) VALUES ('S17', 's17@example.com', 1, 1, '127.0.0.1', '9')",
            );
        }
        std::fs::remove_file(&log).unwrap();
        let before = w.digest();
        let count = w.rows("SELECT `name` FROM `tabError Log`").len();
        let (status, answer) = root.wizard("setup_complete", &json!({ "args": args }));
        assert_eq!(
            (status, &answer["exc_type"]),
            (417, &json!("LinkValidationError")),
            "account {account}: {answer}"
        );
        assert_eq!(
            answer["setup_wizard_failure_message"],
            json!("We couldn't save your language and region"),
            "account {account}"
        );
        assert_eq!(w.changed(&before), ["tabError Log"], "account {account}");
        let logs = w.rows("SELECT `method`, `error` FROM `tabError Log` ORDER BY `creation` DESC");
        assert_eq!(logs.len(), count + 1);
        assert!(
            logs[0].starts_with("Setup failed: ") && logs[0].contains("Atlantis"),
            "{logs:?}"
        );
        assert!(std::fs::read_to_string(&log).unwrap().contains("Atlantis"));
        assert!(w.rows("SELECT `name` FROM `tabEmail Queue`").is_empty());
    }
    w.rows("DELETE FROM `tabEmail Account` WHERE `name` = 'S17'");
    std::fs::write(&path, text).unwrap();
    server.stop();
}

/// An existing user changes only if its email is named.
fn only_that_user(w: &Work, root: &mut Session) {
    let before = w.users_except(DESK);
    let settings = json!({ "country": "India", "language": "en", "currency": "INR", "time_zone": "Asia/Kolkata" });
    for user in [
        json!({ "full_name": "Tanpa Email" }),
        json!({ "email": DESK, "full_name": "Nama Baru Sekali" }),
    ] {
        let (status, answer) = root.wizard(
            "initialize_system_settings_and_user",
            &json!({ "system_settings_data": settings, "user_data": user }),
        );
        assert_eq!(status, 200, "{answer}");
        assert_eq!(w.users_except(DESK), before);
    }
    assert_eq!(
        w.rows(&format!(
            "SELECT `first_name`, `last_name`, `full_name` FROM `tabUser` WHERE `name` = '{DESK}'"
        )),
        ["Nama\tBaru Sekali\tNama Baru Sekali"]
    );
}

/// The `setup_wizard` lock is held by another process: `setup_complete` answers ok without running any stage,
/// `complete_app_setup` refuses. An Error Log is recorded when the lock is not obtained.
fn lock_held_by_another_submit(w: &Work, root: &mut Session) {
    let site = w.dir.join("sites").join(SITE);
    let lock = FileLock::acquire(&site, "setup_wizard", Duration::from_secs(5)).unwrap();
    let before = w.digest();
    let args = region("India", "INR", "Asia/Kolkata");
    assert_eq!(
        root.wizard("setup_complete", &json!({ "args": args })),
        (200, ok())
    );
    let (status, answer) = root.wizard("complete_app_setup", &args);
    assert_eq!(status, 417, "{answer}");
    assert!(
        answer.to_string().contains("Setup is already in progress"),
        "{answer}"
    );
    drop(lock);
    assert_eq!(w.changed(&before), ["tabError Log"]);
}

/// The lock is held while the stages run: the submit is blocked at its first write, and during that time another holder
/// does not get the lock. The submit itself is made to fail after the release, so setup stays incomplete.
fn lock_held_during_stages(w: &Work, root: &mut Session) {
    let site = w.dir.join("sites").join(SITE);
    let args = region("India", "INR", "Asia/Kolkata");
    let mut broken = args.clone();
    broken["email"] = json!("s17-baru@example.com");
    broken["full_name"] = Json::Null;
    let hold = w.hold_system_settings();
    let mut session = root.clone();
    let submit =
        std::thread::spawn(move || session.wizard("setup_complete", &json!({ "args": broken })));
    w.wait_rows(
        "SELECT t.`trx_mysql_thread_id` FROM `information_schema`.`innodb_trx` t JOIN `information_schema`.`processlist` \
         p ON p.`id` = t.`trx_mysql_thread_id` WHERE t.`trx_state` = 'LOCK WAIT' AND p.`db` = DATABASE()",
    );
    let short = Duration::from_millis(100);
    let other = FileLock::acquire(&site, "setup_wizard", short);
    assert!(
        matches!(other, Err(ConfigError::LockTimeout { .. })),
        "{other:?}"
    );
    let (status, answer) = root.wizard("complete_app_setup", &args);
    assert_eq!(status, 417, "{answer}");
    assert!(
        answer.to_string().contains("Setup is already in progress"),
        "{answer}"
    );
    assert!(!submit.is_finished());
    drop(hold);
    let (status, answer) = submit.join().unwrap();
    assert_eq!(
        (status, &answer["exc_type"]),
        (500, &json!("TypeError")),
        "{answer}"
    );
    FileLock::acquire(&site, "setup_wizard", short).unwrap();
    // `karat migrate` also moves that queue (`migrate.py:post_schema_updates`).
    save_to_db(w, root);
}

/// Two concurrent submits in two processes: both ok, the stages run once.
fn concurrent_submit(w: &Work, a: &Server, b: &Server, admin: &str) {
    let before = w.users_except("");
    let sessions = [
        (a, "India", "INR", "Asia/Kolkata", "s17-satu@example.com"),
        (b, "Japan", "JPY", "Asia/Tokyo", "s17-dua@example.com"),
    ]
    .map(|(server, country, currency, timezone, email)| {
        let mut args = region(country, currency, timezone);
        args["language"] = json!("Deutsch");
        args["full_name"] = json!("Budi Pemilik");
        args["email"] = json!(email);
        args["password"] = json!(SECRET);
        (server.login("Administrator", admin), args)
    });
    let start = Arc::new(Barrier::new(sessions.len()));
    let submits = sessions.map(|(mut session, args)| {
        let start = start.clone();
        std::thread::spawn(move || {
            start.wait();
            let answer = session.wizard("setup_complete", &json!({ "args": args }));
            let (_, user) = session.post("frappe.auth.get_logged_user", &json!({}));
            (answer, user["message"].as_str().unwrap().to_owned())
        })
    });
    let answers = submits.map(|t| t.join().unwrap());
    for ((status, answer), _) in &answers {
        assert_eq!((*status, &answer["message"]), (200, &ok()["message"]));
    }
    // Only the winning submit carries the login key of the new user.
    let logins = answers
        .iter()
        .filter(|((_, a), _)| a["home_page"] == "desk");
    assert_eq!(logins.count(), 1, "{answers:?}");
    let made = w.rows("SELECT `name` FROM `tabUser` WHERE `name` IN ('s17-satu@example.com', 's17-dua@example.com')");
    assert_eq!(made.len(), 1, "{made:?}");
    let first = &made[0];
    assert_eq!(w.users_except(first), before);
    // The session of the winning submit switches to the first user; the losing one stays.
    let mut users: Vec<&str> = answers.iter().map(|(_, user)| user.as_str()).collect();
    users.sort_unstable();
    assert_eq!(users, ["Administrator", first]);
    let want = if first == "s17-satu@example.com" {
        ["India", "INR", "Asia/Kolkata"]
    } else {
        ["Japan", "JPY", "Asia/Tokyo"]
    };
    for (field, value) in ["country", "currency", "time_zone"].into_iter().zip(want) {
        assert_eq!(w.setting(field), [value], "{field}");
    }
    assert_eq!(w.setting("language"), ["de"]);
    assert_eq!(w.setting("setup_complete"), ["1"]);
    assert_eq!(w.rows(FRAPPE_DONE), ["1"]);
    w.karat(&["worker", "--burst"]);
    assert_eq!(w.rows(STANDARD_ZONES), [want[2]]);
}

/// Setup already complete: the answer is ok and nothing is written.
fn after_completion(w: &Work, root: &mut Session) {
    let before = w.digest();
    let args = region("France", "EUR", "Europe/Paris");
    assert_eq!(
        root.wizard("setup_complete", &json!({ "args": args })),
        (200, ok())
    );
    let (status, answer) = root.wizard(
        "initialize_system_settings_and_user",
        &json!({ "system_settings_data": args, "user_data": { "full_name": "Budi" } }),
    );
    assert_eq!(status, 200, "{answer}");
    assert_eq!(root.wizard("complete_app_setup", &args), (200, ok()));
    assert_eq!(w.changed(&before), Vec::<String>::new());
}

/// `karat migrate` after the wizard and the first Desk boot: no DDL, and what both wrote stays. The tables that change
/// are the same as in a Frappe migrate without changes (docs/m6/migrate.md 2.3); in the three tables that the wizard
/// also fills, the rows are compared. Control: one missing column is created again, so DDL really does show up in the
/// log.
fn migrate_after_wizard(w: &Work, root: &mut Session) {
    let desk = |root: &mut Session| {
        let (status, page) = root.request("GET", "/desk", "");
        assert_eq!(status, 200, "{page}");
        assert!(page.contains(r#""setup_complete":true"#), "{page}");
    };
    desk(root);
    let versions = "SELECT COUNT(*) FROM `tabUser` WHERE `name` = 'Administrator' AND `last_known_versions` <> ''";
    assert_eq!(w.rows(versions), ["1"]);
    let kept = || {
        [
            "SELECT * FROM `tabSingles` WHERE `doctype` NOT IN ('Navbar Settings', 'Installed Applications') AND NOT \
             (`doctype` = 'System Settings' AND `field` IN ('modified', 'modified_by')) ORDER BY `doctype`, `field`",
            "SELECT * FROM `tabHas Role` WHERE `parenttype` = 'User' ORDER BY `name`",
            "SELECT `idx`, `app_name`, `app_version`, `has_setup_wizard`, `is_setup_complete` FROM `tabInstalled \
             Application` ORDER BY `idx`",
        ]
        .map(|sql| w.rows(sql))
    };
    let (tables, rows) = (w.digest(), kept());
    let migrate = || {
        let log = w.karat(&["--site", SITE, "migrate"]);
        let ddl = log
            .lines()
            .filter(|l| l.contains(r#""target":"karat_db::ddl""#));
        ddl.map(str::to_owned).collect::<Vec<_>>()
    };
    assert_eq!(migrate(), Vec::<String>::new());
    assert_eq!(kept(), rows);
    assert_eq!(
        w.changed(&tables),
        [
            "tabHas Role",
            "tabInstalled Application",
            "tabNavbar Item",
            "tabSingles",
            "tabWorkspace",
            "tabWorkspace Link",
            "tabWorkspace Shortcut",
        ]
    );
    desk(root);

    w.rows("ALTER TABLE `tabToDo` DROP COLUMN `priority`");
    w.rows("UPDATE `tabDocType` SET `migration_hash` = NULL, `modified` = '2000-01-01' WHERE `name` = 'ToDo'");
    let ddl = migrate();
    assert!(
        !ddl.is_empty() && ddl.iter().all(|l| l.contains("`priority`")),
        "{ddl:?}"
    );
    assert_eq!(kept(), rows);
}

/// Submit through `GET` with an email: the commit of the first user's session saves the wizard's result, writes after
/// it are rolled back at the end of the request, and the `set_timezone` job is still enqueued (DEV-87).
fn submit_through_get(w: &Work, root: &mut Session) {
    w.rows(RESET_DONE);
    let mut args = region("Nepal", "NPR", "Asia/Kathmandu");
    args["email"] = json!("s17-tiga@example.com");
    args["full_name"] = json!("Budi Ketiga");
    args["enable_telemetry"] = json!(1);
    let args: String = args
        .to_string()
        .bytes()
        .map(|b| format!("%{b:02X}"))
        .collect();
    let path = format!("/api/method/{PY}.setup_complete?args={args}");
    let (status, answer) = root.request("GET", &path, "");
    assert_eq!(status, 200, "{answer}");
    assert_eq!(w.rows(FRAPPE_DONE), ["1"]);
    assert_eq!(w.setting("country"), ["Nepal"]);
    assert_eq!(w.setting("enable_telemetry"), ["0"]);
    let user = "SELECT `full_name` FROM `tabUser` WHERE `name` = 's17-tiga@example.com'";
    assert_eq!(w.rows(user), ["Budi Ketiga"]);
    w.karat(&["worker", "--burst"]);
    assert_eq!(w.rows(STANDARD_ZONES), ["Asia/Kathmandu"]);
}

/// Wizard methods to be called directly in this test process.
fn spec(method: &str) -> std::sync::Arc<karat_http::MethodSpec> {
    let mut registry = karat_http::Registry::default();
    karat_desk::setup_wizard::register(&mut registry);
    registry.get(&format!("{PY}.{method}")).unwrap().clone()
}

/// A request whose first read precedes the commit of another submit: once the lock is obtained, the status is re-read
/// from the latest data, so the answer is ok and no stage runs.
async fn old_read_view(w: &Work, runner: &SiteRunner) {
    let country = w.setting("country");
    let args = region("Ghana", "GHS", "Africa/Accra");
    for (method, args) in [
        ("setup_complete", json!({ "args": args })),
        ("complete_app_setup", args.clone()),
    ] {
        w.rows(RESET_DONE);
        let spec = spec(method);
        let args = karat_http::Args(args.as_object().unwrap().clone());
        let (root, db) = (w.root.clone(), w.db.clone());
        let answer = runner
            .run(SITE, move |ctx| {
                Box::pin(async move {
                    ctx.request.method = "POST".into();
                    assert!(!karat_auth::hooks::is_setup_complete(ctx).await?);
                    let sql = "UPDATE `tabInstalled Application` SET `is_setup_complete` = 1;\n";
                    run_sql(&root, Some(&db), sql).unwrap();
                    assert!(!karat_auth::hooks::is_setup_complete(ctx).await?);
                    (spec.handler)(ctx, args).await
                })
            })
            .await
            .unwrap();
        assert_eq!(answer, Some(json!({ "status": "ok" })), "{method}");
        assert_eq!(w.setting("country"), country, "{method}");
    }
}

/// The wizard's result is already committed when the method finishes and its lock is released, before the commit at the
/// end of the request: another connection reads it at once.
async fn commit_before_lock_release(w: &Work, runner: &SiteRunner) {
    w.rows(RESET_DONE);
    w.rows("UPDATE `tabSingles` SET `value` = '0' WHERE `field` = 'setup_complete'");
    w.flush_redis();
    let spec = spec("setup_complete");
    let args = json!({ "args": region("Kenya", "KES", "Africa/Nairobi") });
    let args = karat_http::Args(args.as_object().unwrap().clone());
    let (root, db) = (w.root.clone(), w.db.clone());
    let seen = runner
        .run(SITE, move |ctx| {
            Box::pin(async move {
                ctx.request.method = "POST".into();
                (spec.handler)(ctx, args).await?;
                let sql = "SELECT `value` FROM `tabSingles` WHERE `field` = 'country' AND `doctype` = 'System \
                           Settings' UNION ALL SELECT `is_setup_complete` FROM `tabInstalled Application`;\n";
                Ok(run_sql(&root, Some(&db), sql).unwrap())
            })
        })
        .await
        .unwrap();
    assert_eq!(seen.lines().collect::<Vec<_>>(), ["Kenya", "1"]);
}

/// Karat does not call the `sync_dashboards` that upstream runs at the end of the wizard: `install_app` has already run
/// it, and another call for all installed apps does not change a single row. Control: a row older than its file is
/// imported again, so the files really are checked.
async fn dashboard_once_more(w: &Work, runner: &SiteRunner) {
    let sync = || async {
        runner
            .run(SITE, |ctx| {
                Box::pin(async move { Ok(sync_dashboards(ctx, None).await) })
            })
            .await
            .unwrap()
    };
    runner
        .run(SITE, |ctx| {
            Box::pin(async move { Ok(install_app(ctx, APP, &InstallOpts::default()).await) })
        })
        .await
        .unwrap()
        .unwrap();
    let role = "SELECT `modified` FROM `tabRole` WHERE `name` = 'S17 Dasbor'";
    let stamp = ["2026-01-02 10:00:00.000000"];
    assert_eq!(w.rows(role), stamp);

    let before = w.digest();
    sync().await.unwrap();
    assert_eq!(w.changed(&before), Vec::<String>::new());

    w.rows("UPDATE `tabRole` SET `modified` = '2020-01-01' WHERE `name` = 'S17 Dasbor'");
    sync().await.unwrap();
    assert_eq!(w.rows(role), stamp);
    let card = "SELECT `label` FROM `tabNumber Card` WHERE `name` = 'Users'";
    let label = w.rows(card);
    w.rows(
        "UPDATE `tabNumber Card` SET `modified` = '2000-01-01', `label` = 'lama' WHERE `name` = 'Users'",
    );
    sync().await.unwrap();
    assert_eq!(w.rows(card), label);
}

/// Test site inside this process, with the app [`APP`] in the binary.
async fn runner(w: &Work) -> SiteRunner {
    let mut set = AppSet::default();
    set.insert(AppDef {
        name: APP,
        title: "Uji",
        version: "0.0.1",
        files: karat_upstream::frappe_app(),
        hooks: json!({}),
        patches: Vec::new(),
        dashboards: Vec::new(),
        form_grid_templates: Vec::new(),
        callables: AppCallables::default(),
        reports: ReportRegistry::default(),
    })
    .unwrap();
    assert!(install_apps(set).is_ok());
    SiteRunner::new(&GlobalOpts {
        site: Some(SITE.to_owned()),
        sites: w.dir.join("sites"),
        apps: w.dir.join("apps"),
        assets: PathBuf::from("/tidak/ada"),
        verbose: false,
        force: false,
    })
    .await
    .unwrap()
}
