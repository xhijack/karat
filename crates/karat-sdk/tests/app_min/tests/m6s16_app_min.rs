//! App life cycle through the binary `karat-app-min` (FR-CLI-8, DEV-72; M6 S16):
//!
//! - running `serve`, `worker`, and `schedule` processes see `install-app` and `uninstall-app` without a restart;
//! - a binary that no longer contains an installed app answers 503, until `remove-from-installed-apps`;
//! - `cli_functions` writes are undone when the function fails (FR-CLI-13), except those before `karat::db::sql_ddl`;
//! - the `karat` facade checks the permissions of the request user, except through functions whose name says otherwise.
//!
//! The site config is copied to a temporary directory because the app commands write it; the DB is the
//! `KARAT_TEST_SITES` DB and is restored at the end, also when a check fails. Skipped without that env.
//!
//! ```text
//! KARAT_TEST_SITES=$PWD/var/sites-karat_m6s16 cargo test -p app_min --test m6s16_app_min
//! ```

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat::{Json, Value, json};
use karat_core::Site;
use std::io::{Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

const SITE: &str = "karat.localhost";
const LIMITED: &str = "ktlimitedkey001:ktlimitedsec001";
const APP: &str = "app_min";
const JOB: &str = "app_min.hooks.daily";
const NOTE: &str = "/api/resource/Min%20Note";
const SIMPLE: &str = "/api/resource/KT%20Simple";
const METHOD: &str = "/api/method/app_min.api.summarize";

async fn sql(site: &Site, query: &str, params: &[Value]) -> Vec<karat_db::Row> {
    let mut c = karat_db::detached::pool(site).acquire().await.unwrap();
    karat_db::sql_conn(&mut c, query, params)
        .await
        .expect(query)
}

async fn execute(site: &Site, query: &str, params: &[Value]) {
    let mut c = karat_db::detached::pool(site).acquire().await.unwrap();
    karat_db::execute_conn(&mut c, query, params)
        .await
        .expect(query);
}

async fn installed(site: &Site) -> String {
    let query = "SELECT `defvalue` FROM `tabDefaultValue` WHERE `parent` = '__global' AND `defkey` = 'installed_apps'";
    match sql(site, query, &[]).await[0].get("defvalue") {
        Some(Value::Str(s)) => s.clone(),
        other => panic!("installed_apps: {other:?}"),
    }
}

/// Child process that lives for the whole test. Ended with SIGTERM so that the scheduler lease and the worker
/// registration are released.
struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = Command::new("kill")
            .args(["-TERM", &self.0.id().to_string()])
            .status();
        let started = Instant::now();
        while matches!(self.0.try_wait(), Ok(None)) && started.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

struct Env {
    dir: PathBuf,
}

impl Env {
    /// `with_app` = the binary that contains app_min.
    fn command(&self, with_app: bool, args: &[&str]) -> Command {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../..");
        let mut c = Command::new(env!("CARGO_BIN_EXE_karat-app-min"));
        c.arg("--sites")
            .arg(self.dir.join("sites"))
            // Source of karat_fixtures, which is installed on the fixture site.
            .arg("--apps")
            .arg(repo.join("oracle/apps"))
            .arg("--assets")
            .arg(repo.join("var/assets"))
            .args(["--site", SITE])
            .args(args)
            .env("RUST_LOG", "warn")
            .env("KARAT_JOBS_BACKEND", "redis")
            .env("ALLOW_KARAT_DEV", "1");
        if !with_app {
            c.env("APP_MIN_WITHOUT", "1");
        }
        c
    }

    fn output(&self, with_app: bool, args: &[&str]) -> Output {
        self.command(with_app, args).output().unwrap()
    }

    /// Stdout of a command that must succeed.
    fn run(&self, with_app: bool, args: &[&str]) -> String {
        let out = self.output(with_app, args);
        let stdout = String::from_utf8(out.stdout).unwrap();
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "{args:?}: {stdout}{stderr}");
        stdout
    }

    fn spawn(&self, with_app: bool, args: &[&str]) -> Running {
        let mut c = self.command(with_app, args);
        Running(c.stdout(Stdio::null()).spawn().unwrap())
    }

    fn serve(&self, with_app: bool) -> Server {
        let port = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let bind = format!("127.0.0.1:{port}");
        let args = ["serve", "--bind", &bind, "--db-max-connections", "4"];
        let process = self.spawn(with_app, &args);
        let started = Instant::now();
        while TcpStream::connect(("127.0.0.1", port)).is_err() {
            assert!(
                started.elapsed() < Duration::from_secs(60),
                "the server did not start"
            );
            std::thread::sleep(Duration::from_millis(100));
        }
        Server {
            _process: process,
            port,
        }
    }
}

struct Server {
    _process: Running,
    port: u16,
}

impl Server {
    /// Status and JSON contents; body `null` = GET.
    fn send(&self, path: &str, body: &Json) -> (u16, Json) {
        let (method, body) = match body {
            Json::Null => ("GET", String::new()),
            body => ("POST", body.to_string()),
        };
        let mut s = TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(60))).unwrap();
        write!(
            s,
            "{method} {path} HTTP/1.1\r\nhost: {SITE}\r\nconnection: close\r\naccept: application/json\r\n\
             authorization: token {LIMITED}\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{body}",
            body.len()
        )
        .unwrap();
        let mut raw = Vec::new();
        s.read_to_end(&mut raw).unwrap();
        let raw = String::from_utf8_lossy(&raw);
        let (head, body) = raw.split_once("\r\n\r\n").unwrap();
        let status = head[9..12].parse().unwrap();
        (status, serde_json::from_str(body).unwrap_or_default())
    }

    /// Wait for the invalidation across processes until `path` has the status `want`.
    fn wait(&self, path: &str, body: &Json, want: u16) -> Json {
        let started = Instant::now();
        loop {
            let (status, reply) = self.send(path, body);
            if status == want {
                return reply;
            }
            assert!(
                started.elapsed() < Duration::from_secs(10),
                "{path}: {status}, not {want}: {reply}"
            );
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// `qty` of a new KT Simple document: 42 while app_min's `doc_events` run.
    fn qty(&self) -> Json {
        let (status, reply) = self.send(SIMPLE, &json!({ "title": "app_min: cycle" }));
        assert_eq!(status, 200, "{reply}");
        reply["data"]["qty"].clone()
    }
}

/// Make the app's daily job due, then wait until the running `schedule` and `worker` finish it.
async fn job_status(site: &Site) -> (Value, String) {
    // A Scheduled Job Type named by a hash.
    let query = "SELECT `name` FROM `tabScheduled Job Type` WHERE `method` = ?";
    let rows = sql(site, query, &[Value::from(JOB)]).await;
    assert_eq!(rows.len(), 1, "Scheduled Job Type {JOB}");
    let name = [rows[0].get("name").cloned().unwrap()];
    for query in [
        "DELETE FROM `tabScheduled Job Log` WHERE `scheduled_job_type` = ?",
        "UPDATE `tabScheduled Job Type` SET `last_execution` = '2026-01-01 00:00:00' WHERE `name` = ?",
    ] {
        execute(site, query, &name).await;
    }
    let query = "SELECT `status`, `details` FROM `tabScheduled Job Log` WHERE `scheduled_job_type` = ? \
                 AND `status` IN ('Complete', 'Failed')";
    let started = Instant::now();
    loop {
        if let Some(log) = sql(site, query, &name).await.first() {
            let status = log.get("status").cloned().unwrap();
            return (status, format!("{:?}", log.get("details")));
        }
        assert!(
            started.elapsed() < Duration::from_secs(60),
            "job {JOB} did not run"
        );
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

async fn live_process(env: &Env, site: &Site) {
    env.run(true, &["scheduler", "enable"]);
    let server = env.serve(true);
    let _worker = env.spawn(true, &["worker"]);
    let _schedule = env.spawn(true, &["schedule"]);
    let args = json!({ "title": "a" });

    // The app is in the binary but not installed yet.
    let (status, reply) = server.send(METHOD, &args);
    assert_eq!(status, 417, "{reply}");
    assert!(
        reply.to_string().contains("App app_min is not installed"),
        "{reply}"
    );
    no_doctype(&server.wait(NOTE, &Json::Null, 403));
    assert_ne!(server.qty(), json!(42));

    let out = env.run(true, &["install-app", APP]);
    assert!(out.starts_with("\nInstalling app_min...\n"), "{out}");
    server.wait(METHOD, &args, 200);
    let note = server.wait(NOTE, &json!({ "title": "note" }), 200);
    assert_eq!(
        note["data"]["title_length"],
        json!(4),
        "controller validate"
    );
    assert_eq!(server.qty(), json!(42), "doc_events");
    let (status, details) = job_status(site).await;
    assert_eq!(status, Value::from("Complete"), "{details}");
    assert_eq!(
        env.run(true, &["install-app", APP]),
        "App app_min already installed\n"
    );
    let apps: Json =
        serde_json::from_str(&env.run(true, &["list-apps", "--format", "json"])).unwrap();
    assert_eq!(apps, json!({ SITE: ["frappe", "karat_fixtures", APP] }));

    facade_permission(&server, site).await;

    env.run(true, &["uninstall-app", APP, "--yes", "--no-backup"]);
    no_doctype(&server.wait(NOTE, &Json::Null, 403));
    server.wait(METHOD, &args, 417);
    assert_ne!(server.qty(), json!(42), "doc_events");
    // G1B-2: the Scheduled Job Type is left behind as in a bench, and its job fails.
    let (status, details) = job_status(site).await;
    assert_eq!(status, Value::from("Failed"), "{details}");
    assert!(
        details.contains("App app_min is not installed"),
        "{details}"
    );
}

/// Answer for a DocType that does not exist, to a user without read permission on DocType: 403, not 404
/// (`frappe/permissions.py:handle_does_not_exist_error`; scenario `read/perm/limited_not_found`).
fn no_doctype(reply: &Json) {
    assert_eq!(
        reply["_error_message"],
        json!("No permission for DocType"),
        "{reply}"
    );
}

/// User_limited may read KT Read Only but not create or change it.
async fn facade_permission(server: &Server, site: &Site) {
    let create = "/api/method/app_min.api.create";
    let count = "SELECT `name` FROM `tabKT Read Only` WHERE `title` = 'app_min: permission'";
    let (status, reply) = server.send(create, &json!({ "title": "app_min: permission" }));
    assert_eq!(status, 403, "{reply}");
    assert_eq!(sql(site, count, &[]).await.len(), 0);

    // Writes from a GET request are undone without a message, as in Frappe.
    let get = format!("{create}?title=app_min%3A%20permission&forced=1");
    let (status, reply) = server.send(&get, &Json::Null);
    assert_eq!(status, 200, "{reply}");
    assert_eq!(sql(site, count, &[]).await.len(), 0);

    let (status, reply) = server.send(
        create,
        &json!({ "title": "app_min: permission", "forced": 1 }),
    );
    assert_eq!(status, 200, "{reply}");
    assert_eq!(sql(site, count, &[]).await.len(), 1);
    for (name, ptype, want) in [
        (&reply["message"], "read", 200),
        (&reply["message"], "write", 403),
        (&json!("app_min is missing"), "read", 404),
    ] {
        let body = json!({ "name": name, "ptype": ptype });
        let (status, reply) = server.send("/api/method/app_min.api.check", &body);
        assert_eq!(status, want, "{ptype}: {reply}");
    }
}

/// DEV-72: a site with app_min is served by a binary that does not contain it.
async fn missing_app(env: &Env, site: &Site) {
    env.run(true, &["install-app", APP]);
    let server = env.serve(false);
    let reply = server.wait(SIMPLE, &Json::Null, 503);
    assert_eq!(reply["exc_type"], json!("SessionStopped"));
    assert!(!reply.to_string().contains(APP), "{reply}");

    // Uninstall needs the app's hooks; the message names the way out.
    let out = env.output(false, &["uninstall-app", APP, "--yes", "--no-backup"]);
    assert_eq!(out.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("remove-from-installed-apps app_min"),
        "{stderr}"
    );
    assert_eq!(server.send(SIMPLE, &Json::Null).0, 503);

    env.run(false, &["remove-from-installed-apps", APP]);
    server.wait(SIMPLE, &Json::Null, 200);
    assert!(!installed(site).await.contains(APP));
    // Its DocType and table stay behind and its list is still readable, as in a bench (sdk.md 2.6).
    let (status, reply) = server.send(NOTE, &Json::Null);
    assert_eq!((status, &reply["data"]), (200, &json!([])), "{reply}");
    // DEV-93: in a bench 404 `Module App Min not found`.
    let (status, reply) = server.send(NOTE, &json!({ "title": "leftover" }));
    assert_eq!(status, 501, "{reply}");
    let left = "SELECT `name` FROM `tabDocType` WHERE `name` = 'Min Note'";
    assert_eq!(sql(site, left, &[]).await.len(), 1);
}

/// An install or uninstall hook that panics is treated like one that returns an error: its writes are undone, the app
/// is not recorded as changed, and the command can be repeated.
async fn panicking_hook(env: &Env, site: &Site) {
    execute(
        site,
        "INSERT INTO `tabKT Simple` (`name`, `title`, `status`) VALUES ('app-min-panic', 'app_min: panic', 'Open')",
        &[],
    )
    .await;
    let status = "SELECT `status` FROM `tabKT Simple` WHERE `name` = 'app-min-panic'";
    let failed = |args: &[&str]| {
        let out = env
            .command(true, args)
            .env("APP_MIN_PANIC", "1")
            .output()
            .unwrap();
        // `install-app` prints its error to stdout, `uninstall-app` to stderr.
        let text = [out.stdout, out.stderr].concat();
        let text = String::from_utf8_lossy(&text);
        assert_eq!(out.status.code(), Some(1), "{args:?}: {text}");
        assert!(text.contains("panic: app_min setup failed"), "{text}");
    };
    failed(&["install-app", APP]);
    assert!(!installed(site).await.contains(APP));
    let rows = "SELECT `name` FROM `tabInstalled Application` WHERE `app_name` = 'app_min'";
    assert_eq!(sql(site, rows, &[]).await.len(), 0);

    let out = env.run(true, &["install-app", APP]);
    assert!(out.starts_with("\nInstalling app_min...\n"), "{out}");
    failed(&["uninstall-app", APP, "--yes", "--no-backup"]);
    assert!(installed(site).await.contains(APP));
    let open = Value::from("Open");
    assert_eq!(sql(site, status, &[]).await[0].get("status"), Some(&open));
    env.run(true, &["uninstall-app", APP, "--yes", "--no-backup"]);
    assert!(!installed(site).await.contains(APP));
}

/// A `karat execute` function receives `--kwargs` as it is; one that fails or is rejected leaves no writes (FR-CLI-13).
async fn cli_function_writes(env: &Env, site: &Site) {
    env.run(true, &["install-app", APP]);
    let count = "SELECT `name` FROM `tabKT Simple` WHERE `title` = 'app_min: record'";
    let kwargs = "{'title': 'app_min: record'}";
    let failing = "{'title': 'app_min: record', 'failed': 1}";
    let refused: [(&[&str], &str); 2] = [
        (&["--kwargs", failing], "app_min record failed"),
        (
            &["--args", "['x']", "--kwargs", kwargs],
            "accepts only named arguments",
        ),
    ];
    for (args, message) in refused {
        let out = env.output(true, &[&["execute", "app_min.api.record"], args].concat());
        assert_eq!(out.status.code(), Some(1), "{args:?}");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(stderr.contains(message), "{args:?}: {stderr}");
        assert_eq!(sql(site, count, &[]).await.len(), 0, "{args:?}");
    }

    let out = env.run(true, &["execute", "app_min.api.record", "--kwargs", kwargs]);
    assert_eq!(out, "[1, 1, {\"title\": \"app_min: record\"}]\n");
    assert_eq!(sql(site, count, &[]).await.len(), 1);

    let titles = "SELECT `title` FROM `tabKT Simple` WHERE `title` LIKE 'app_min: % ddl'";
    let table = "SHOW TABLES LIKE 'app_min_ddl'";
    let ddl = |through: &str| {
        let kwargs = format!("{{'through': '{through}'}}");
        let out = env.output(true, &["execute", "app_min.api.ddl", "--kwargs", &kwargs]);
        assert_eq!(out.status.code(), Some(1), "{through}");
        String::from_utf8(out.stderr).unwrap()
    };
    // Rejected before it runs, so the transaction is still whole and the earlier write is undone too.
    for through in ["sql", "execute"] {
        let stderr = ddl(through);
        assert!(stderr.contains("karat::db::sql_ddl"), "{stderr}");
        assert_eq!(sql(site, titles, &[]).await.len(), 0, "{through}");
        assert_eq!(sql(site, table, &[]).await.len(), 0, "{through}");
    }
    // An ordinary write through `sql_ddl` would be permanent even when the function fails.
    let closed = "SELECT `name` FROM `tabKT Simple` WHERE `title` = 'app_min: record' AND `status` = 'Closed'";
    execute(
        site,
        "UPDATE `tabKT Simple` SET `status` = 'Open' WHERE `title` = 'app_min: record'",
        &[],
    )
    .await;
    let stderr = ddl("write");
    assert!(stderr.contains("karat::db::execute"), "{stderr}");
    assert_eq!(sql(site, titles, &[]).await.len(), 0, "write");
    let stderr = ddl("duplicate");
    assert!(stderr.contains("1064"), "{stderr}");
    assert_eq!(sql(site, table, &[]).await.len(), 0, "duplicate");
    assert_eq!(sql(site, closed, &[]).await.len(), 0);
    let delete = "DELETE FROM `tabKT Simple` WHERE `title` LIKE 'app_min: % ddl'";
    execute(site, delete, &[]).await;

    let stderr = ddl("sql_ddl");
    assert!(stderr.contains("app_min ddl failed"), "{stderr}");
    let left = sql(site, titles, &[]).await;
    let left: Vec<_> = left.iter().map(|row| row.get("title")).collect();
    assert_eq!(left, [Some(&Value::from("app_min: before ddl"))]);
    assert_eq!(sql(site, table, &[]).await.len(), 1);
}

/// Remove everything that `install-app` and the checks leave behind.
async fn clean(site: &Site, apps: &str) {
    for query in [
        "DELETE FROM `tabModule Def` WHERE `name` = 'App Min'",
        "DELETE FROM `tabDocType` WHERE `name` = 'Min Note'",
        "DELETE FROM `tabDocField` WHERE `parent` = 'Min Note'",
        "DELETE FROM `tabDocPerm` WHERE `parent` = 'Min Note'",
        "DELETE FROM `tabKT Simple` WHERE `title` LIKE 'app_min%'",
        "DELETE FROM `tabKT Read Only` WHERE `title` LIKE 'app_min%'",
        "DELETE FROM `tabInstalled Application` WHERE `app_name` = 'app_min'",
        "DELETE FROM `tabDeleted Document` WHERE `deleted_name` IN ('Min Note', 'App Min')",
        "DELETE FROM `tabScheduled Job Log` WHERE `scheduled_job_type` IN \
         (SELECT `name` FROM `tabScheduled Job Type` WHERE `method` = 'app_min.hooks.daily')",
        "DELETE FROM `tabScheduled Job Type` WHERE `method` = 'app_min.hooks.daily'",
        "DROP TABLE IF EXISTS `tabMin Note`",
        "DROP TABLE IF EXISTS `app_min_ddl`",
    ] {
        execute(site, query, &[]).await;
    }
    execute(
        site,
        "UPDATE `tabDefaultValue` SET `defvalue` = ? WHERE `parent` = '__global' AND `defkey` = 'installed_apps'",
        &[Value::from(apps)],
    )
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn app_cycle() {
    let Ok(sites) = std::env::var("KARAT_TEST_SITES") else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let src = PathBuf::from(sites);
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("m6s16-{}", std::process::id()));
    let copy = dir.join("sites");
    std::fs::create_dir_all(copy.join(SITE)).unwrap();
    let config = Path::new(SITE).join("site_config.json");
    std::fs::copy(src.join(&config), copy.join(&config)).unwrap();
    let common = "common_site_config.json";
    let text = std::fs::read(src.join(common)).unwrap();
    let mut conf: Json = serde_json::from_slice(&text).unwrap();
    conf["scheduler_tick_interval"] = json!(1);
    std::fs::write(copy.join(common), conf.to_string()).unwrap();

    let site = karat_db::Sites::new(copy).get(SITE).await.unwrap();
    let env = Arc::new(Env { dir: dir.clone() });
    let apps = installed(&site).await;
    let running = "SELECT `name` FROM `tabScheduled Job Type` WHERE `stopped` = 0";
    let running = sql(&site, running, &[]).await;
    let settings = "SELECT `field`, `value` FROM `tabSingles` WHERE `doctype` = 'System Settings' \
                    AND `field` IN ('enable_scheduler', 'modified', 'setup_complete')";
    let settings = sql(&site, settings, &[]).await;
    clean(&site, &apps).await;
    execute(
        &site,
        "UPDATE `tabScheduled Job Type` SET `stopped` = 1",
        &[],
    )
    .await;

    let result = tokio::spawn({
        let (env, site, apps) = (env.clone(), site.clone(), apps.clone());
        async move {
            env.run(true, &["clear-cache"]);
            live_process(&env, &site).await;
            missing_app(&env, &site).await;
            clean(&site, &apps).await;
            env.run(true, &["clear-cache"]);
            panicking_hook(&env, &site).await;
            clean(&site, &apps).await;
            env.run(true, &["clear-cache"]);
            cli_function_writes(&env, &site).await;
        }
    })
    .await;

    clean(&site, &apps).await;
    for row in &running {
        let query = "UPDATE `tabScheduled Job Type` SET `stopped` = 0 WHERE `name` = ?";
        execute(&site, query, &[row.get("name").cloned().unwrap()]).await;
    }
    for row in &settings {
        let query = "UPDATE `tabSingles` SET `value` = ? WHERE `doctype` = 'System Settings' AND `field` = ?";
        let values = ["value", "field"].map(|c| row.get(c).cloned().unwrap());
        execute(&site, query, &values).await;
    }
    env.run(true, &["clear-cache"]);
    std::fs::remove_dir_all(&dir).unwrap();
    if let Err(e) = result {
        std::panic::resume_unwind(e.into_panic());
    }
}
