//! Rust app end to end (FR-SDK-1, FR-SDK-3; M6 S6): the binary `karat-app-min` serves a site with the installed apps
//! `{frappe, app_min}`. Checked: method `<app>.<module>.<function>` v1/v2, DocType controller, `run_doc_method`, the
//! hooks `doc_events`, `has_permission`, `permission_query_conditions`, `on_login`, `extend_bootinfo`, dashboard,
//! `scheduler_events` jobs in the worker, and `/desk` 200 for a new app and after its version goes up (V9, M6-D9). The
//! tests after that lock in the findings of review G1 (`docs/m6/review-g1.md`).
//!
//! The test itself plants what `install-app` writes (which `m6s16_app_min.rs` tests): Module Def, DocType from the app
//! JSON, table, `installed_apps`, app version, and Scheduled Job Type. All of it is deleted at the end, also when a
//! check fails. Without `KARAT_TEST_SITES` the test is skipped.
//!
//! ```text
//! KARAT_TEST_SITES=$PWD/var/sites-karat_x cargo test -p app_min --test m6s06_app_min
//! ```

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat::{App as _, Json, Value, json};
use karat_core::Site;
use std::io::{Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

const SITE: &str = "karat.localhost";
const LIMITED: &str = "authorization: token ktlimitedkey001:ktlimitedsec001";
const PERM: &str = "authorization: token ktpermkey000001:ktpermsec000001";
const SYSMGR: &str = "authorization: token ktsysmgrkey0001:ktsysmgrsec0001";
const PASSWORD: &str = "Karat#Test1";
const JOB: &str = "app_min.hooks.daily";
const ICON: &str = "app-min-icon";
/// Error Log title of `frappe/apps.py:get_apps` for an `add_to_apps_screen` entry whose hook fails.
const ARCHIVE: &str = "Failed to call has_permission hook (app_min.hooks.archive) for app_min";
const SCREEN: &str = "Failed to call has_permission hook (app_min.hooks.screen) for app_min";
const DOCTYPE_JSON: &str = "app_min/doctype/min_note/min_note.json";

// ---------------------------------------------------------------------------------------------------------------
// DB
// ---------------------------------------------------------------------------------------------------------------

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

async fn columns(site: &Site, table: &str) -> Vec<String> {
    sql(
        site,
        "SELECT CAST(COLUMN_NAME AS CHAR) AS c FROM information_schema.COLUMNS \
         WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = ?",
        &[Value::from(table)],
    )
    .await
    .iter()
    .map(|r| match r.get("c") {
        Some(Value::Str(s)) => s.clone(),
        other => panic!("{other:?}"),
    })
    .collect()
}

/// One row; keys that are not columns (child tables, `doctype`) are dropped.
async fn insert(site: &Site, table: &str, row: &Json) {
    let columns = columns(site, table).await;
    let mut names = vec!["`creation`", "`modified`", "`owner`", "`modified_by`"]
        .into_iter()
        .map(str::to_owned)
        .collect::<Vec<_>>();
    let mut values = vec![
        Value::from("2026-12-22 00:00:00.000000"),
        Value::from("2026-12-22 00:00:00.000000"),
        Value::from("Administrator"),
        Value::from("Administrator"),
    ];
    for (key, value) in row.as_object().unwrap() {
        let name = format!("`{key}`");
        if !columns.contains(key) || names.contains(&name) {
            continue;
        }
        names.push(name);
        values.push(match value {
            Json::String(s) => Value::from(s.as_str()),
            Json::Number(n) => Value::Int(n.as_i64().unwrap()),
            other => panic!("{key}: {other}"),
        });
    }
    let marks = vec!["?"; values.len()].join(", ");
    let query = format!(
        "INSERT INTO `{table}` ({}) VALUES ({marks})",
        names.join(", ")
    );
    execute(site, &query, &values).await;
}

/// What `install-app` writes.
async fn seed(site: &Site) {
    let files = app_min::AppMin.files();
    let mut doctype: Json = serde_json::from_slice(&files.read(DOCTYPE_JSON).unwrap()).unwrap();
    // This hash and the version below make the site up to date; without them the DEV-74 gate holds it read-only.
    doctype["migration_hash"] = json!(files.md5_hex(DOCTYPE_JSON).unwrap());
    insert(
        site,
        "tabModule Def",
        &json!({ "name": "App Min", "module_name": "App Min", "app_name": "app_min" }),
    )
    .await;
    insert(site, "tabDocType", &doctype).await;
    // Without `parentfield`, so `frappe/apps.py:get_apps` does not see it: tests that need it plant their own rows.
    insert(
        site,
        "tabInstalled Application",
        &json!({
            "name": "app-min-version", "app_name": "app_min", "app_version": app_min::AppMin.version(),
            "parent": "Installed Applications", "parenttype": "Installed Applications", "idx": 3,
        }),
    )
    .await;
    for (key, table) in [("fields", "tabDocField"), ("permissions", "tabDocPerm")] {
        for (i, row) in doctype[key].as_array().unwrap().iter().enumerate() {
            let mut row = row.clone();
            row["name"] = json!(format!("app-min-{key}-{i}"));
            row["parent"] = json!("Min Note");
            row["parenttype"] = json!("DocType");
            row["parentfield"] = json!(key);
            row["idx"] = json!(i + 1);
            insert(site, table, &row).await;
        }
    }
    execute(
        site,
        "CREATE TABLE `tabMin Note` (`name` varchar(140) NOT NULL PRIMARY KEY, `creation` datetime(6), \
         `modified` datetime(6), `modified_by` varchar(140), `owner` varchar(140), \
         `docstatus` tinyint(4) NOT NULL DEFAULT 0, `idx` int(11) NOT NULL DEFAULT 0, `title` varchar(140), \
         `title_length` int(11) NOT NULL DEFAULT 0, `_user_tags` text, `_comments` text, `_assign` text, \
         `_liked_by` text, KEY `creation` (`creation`)) ROW_FORMAT=DYNAMIC",
        &[],
    )
    .await;
    insert(
        site,
        "tabScheduled Job Type",
        &json!({ "name": JOB, "method": JOB, "frequency": "Daily", "create_log": 1, "stopped": 0 }),
    )
    .await;
    set_installed(site, &json!(["frappe", "app_min"]).to_string()).await;
}

async fn set_installed(site: &Site, value: &str) {
    execute(
        site,
        "UPDATE `tabDefaultValue` SET `defvalue` = ? WHERE `parent` = '__global' AND `defkey` = 'installed_apps'",
        &[Value::from(value)],
    )
    .await;
}

async fn installed(site: &Site) -> String {
    let rows = sql(
        site,
        "SELECT `defvalue` FROM `tabDefaultValue` WHERE `parent` = '__global' AND `defkey` = 'installed_apps'",
        &[],
    )
    .await;
    match rows.first().and_then(|r| r.get("defvalue")) {
        Some(Value::Str(s)) => s.clone(),
        other => panic!("installed_apps: {other:?}"),
    }
}

async fn clean(site: &Site) {
    for query in [
        "DELETE FROM `tabModule Def` WHERE `name` = 'App Min'",
        "DELETE FROM `tabDocType` WHERE `name` = 'Min Note'",
        "DELETE FROM `tabDocField` WHERE `parent` = 'Min Note'",
        "DELETE FROM `tabDocPerm` WHERE `parent` = 'Min Note'",
        "DELETE FROM `tabKT Simple` WHERE `title` LIKE 'app_min%'",
        "DELETE FROM `tabDesktop Icon` WHERE `app` = 'app_min'",
        "DELETE FROM `tabError Log` WHERE `method` LIKE 'Failed to call has_permission hook (app_min.%'",
        "UPDATE `tabSingles` SET `value` = 'Apps' WHERE `doctype` = 'Desktop Settings' AND `field` = 'desktop_page'",
        "UPDATE `tabUser` SET `default_app` = NULL WHERE `default_app` = 'app_min'",
        "UPDATE `tabNotification` SET `enabled` = 0 WHERE `name` = 'Error Log'",
        "DELETE FROM `tabInstalled Application` WHERE `app_name` = 'app_min'",
        "DROP TABLE IF EXISTS `tabMin Note`",
    ] {
        execute(site, query, &[]).await;
    }
    for query in [
        "DELETE FROM `tabScheduled Job Type` WHERE `name` = ?",
        "DELETE FROM `tabScheduled Job Log` WHERE `scheduled_job_type` = ?",
    ] {
        execute(site, query, &[Value::from(JOB)]).await;
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Binary and HTTP
// ---------------------------------------------------------------------------------------------------------------

struct Env {
    sites: PathBuf,
    /// Empty app root: the frappe and app_min files only come from the embedded package.
    apps: PathBuf,
}

impl Env {
    fn command(&self, args: &[&str]) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_karat-app-min"));
        c.arg("--sites")
            .arg(&self.sites)
            .arg("--apps")
            .arg(&self.apps)
            .arg("--assets")
            .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../var/assets"))
            .args(["--site", SITE])
            .args(args)
            .env("RUST_LOG", "warn")
            .env("KARAT_JOBS_BACKEND", "redis")
            // The CI DB `karat_citest` (restored from the snapshot on every run) is among the DBs guarded in
            // worker/schedule.
            .env("ALLOW_KARAT_DEV", "1");
        c
    }

    fn run(&self, args: &[&str]) {
        let out = self.command(args).output().unwrap();
        assert!(
            out.status.success(),
            "{args:?}: {}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    }

    fn serve(&self, next: bool) -> Server {
        let port = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let bind = format!("127.0.0.1:{port}");
        let mut c = self.command(&["serve", "--bind", &bind, "--db-max-connections", "4"]);
        if next {
            c.env("APP_MIN_NEXT", "1");
        }
        let server = Server {
            child: c.stdout(Stdio::null()).spawn().unwrap(),
            port,
        };
        let started = Instant::now();
        while TcpStream::connect(("127.0.0.1", port)).is_err() {
            assert!(
                started.elapsed() < Duration::from_secs(60),
                "the server did not start"
            );
            std::thread::sleep(Duration::from_millis(100));
        }
        server
    }
}

struct Server {
    child: Child,
    port: u16,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct Reply {
    status: u16,
    head: String,
    body: String,
}

impl Reply {
    fn json(&self) -> Json {
        serde_json::from_str(&self.body).unwrap_or_else(|e| panic!("{e}: {}", self.body))
    }

    fn cookie(&self) -> String {
        let sid = self
            .head
            .lines()
            .filter_map(|l| l.split_once(": "))
            .filter(|(k, _)| k.eq_ignore_ascii_case("set-cookie"))
            .find_map(|(_, v)| v.split(';').next().filter(|c| c.starts_with("sid=")))
            .expect("cookie sid");
        format!("cookie: {sid}")
    }
}

impl Server {
    fn send(&self, method: &str, path: &str, header: &str, body: &Json) -> Reply {
        let body = if body.is_null() {
            String::new()
        } else {
            body.to_string()
        };
        let mut s = TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(60))).unwrap();
        let header = if header.is_empty() {
            String::new()
        } else {
            format!("{header}\r\n")
        };
        write!(
            s,
            "{method} {path} HTTP/1.1\r\nhost: {SITE}\r\nconnection: close\r\naccept: application/json\r\n\
             content-type: application/json\r\ncontent-length: {}\r\n{header}\r\n{body}",
            body.len()
        )
        .unwrap();
        let mut raw = Vec::new();
        s.read_to_end(&mut raw).unwrap();
        let raw = String::from_utf8_lossy(&raw);
        let (head, body) = raw.split_once("\r\n\r\n").unwrap();
        assert!(
            !head.to_ascii_lowercase().contains("transfer-encoding"),
            "{head}"
        );
        Reply {
            status: head[9..12].parse().unwrap(),
            head: head.to_owned(),
            body: body.to_owned(),
        }
    }

    fn get(&self, path: &str, header: &str) -> Reply {
        self.send("GET", path, header, &Json::Null)
    }

    fn post(&self, path: &str, header: &str, body: Json) -> Reply {
        self.send("POST", path, header, &body)
    }

    /// A 200 reply as JSON.
    fn ok(&self, path: &str, header: &str, body: Json) -> Json {
        let r = self.post(path, header, body);
        assert_eq!(r.status, 200, "{path}: {}", r.body);
        r.json()
    }

    fn login(&self, user: &str) -> Reply {
        self.post(
            "/api/method/login",
            "",
            json!({ "usr": user, "pwd": PASSWORD }),
        )
    }

    /// `/desk` 200 with the `app_min` version in boot and the `extend_bootinfo` addition.
    fn desk(&self, cookie: &str, version: &str) {
        let r = self.get("/desk", cookie);
        assert_eq!(r.status, 200, "{}", r.body);
        for part in [
            format!("\"app_min\":\"{version}\""),
            "\"app_min\":{\"user\":\"user_limited@example.com\"}".to_owned(),
        ] {
            let compact = r.body.replace("\": ", "\":");
            assert!(compact.contains(&part), "{part} is not in boot");
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Checks
// ---------------------------------------------------------------------------------------------------------------

fn method(s: &Server) {
    let v1 = s.ok(
        "/api/method/app_min.api.summarize",
        LIMITED,
        json!({ "title": "a", "times": "3" }),
    );
    let expected = json!({ "title": "a", "times": 3, "user": "user_limited@example.com" });
    assert_eq!(v1["message"], expected);
    let v2 = s.ok(
        "/api/v2/method/app_min.api.summarize",
        LIMITED,
        json!({ "title": "b" }),
    );
    assert_eq!(v2["data"]["times"], json!(1));
    let guest = s.post(
        "/api/method/app_min.api.summarize",
        "",
        json!({ "title": "a" }),
    );
    assert_eq!(guest.status, 403, "{}", guest.body);
    let kind = s.post(
        "/api/method/app_min.api.summarize",
        LIMITED,
        json!({ "title": "a", "times": "three" }),
    );
    assert_eq!(kind.status, 417, "{}", kind.body);
    let missing = s.get("/api/method/app_min.api.missing", LIMITED);
    assert_eq!(missing.status, 417, "{}", missing.body);
    assert!(missing.body.contains("missing"), "{}", missing.body);
}

fn document(s: &Server) {
    let new = |title: &str| json!({ "title": title });
    let doc = s.ok("/api/resource/Min%20Note", LIMITED, new("note"));
    assert_eq!(doc["data"]["title_length"], json!(4), "controller validate");
    let name = doc["data"]["name"].as_str().unwrap().to_owned();
    let refused = s.post("/api/resource/Min%20Note", LIMITED, new("reject"));
    assert_eq!(refused.status, 417, "{}", refused.body);
    assert!(refused.body.contains("Title rejected"), "{}", refused.body);

    let call = |method: &str| json!({ "dt": "Min Note", "dn": name, "method": method, "args": { "person": "Budi" } });
    let said = s.ok("/api/method/run_doc_method", LIMITED, call("greet"));
    assert_eq!(said["message"], json!("Budi: note"));
    let said = s.ok(
        &format!("/api/v2/document/Min%20Note/{name}/method/greet"),
        LIMITED,
        json!({ "person": "Ani" }),
    );
    assert_eq!(said["data"], json!("Ani: note"));
    let hidden = s.post("/api/method/run_doc_method", LIMITED, call("validate"));
    assert_eq!(hidden.status, 403, "{}", hidden.body);

    // has_permission: the document "secret" is only for its owner.
    let secret = s.ok("/api/resource/Min%20Note", LIMITED, new("secret"));
    let secret = secret["data"]["name"].as_str().unwrap();
    let read = |name: &str, who| {
        s.get(&format!("/api/resource/Min%20Note/{name}"), who)
            .status
    };
    assert_eq!(read(&name, PERM), 200);
    assert_eq!(read(secret, LIMITED), 200);
    assert_eq!(read(secret, PERM), 403);
    // permission_query_conditions: the list only contains the user's own documents.
    let list = |who| {
        s.get("/api/resource/Min%20Note", who).json()["data"]
            .as_array()
            .unwrap()
            .len()
    };
    assert_eq!((list(LIMITED), list(PERM)), (2, 0));

    // app_min doc_events on a DocType of another app.
    let simple = |title: &str| {
        let r = s.ok("/api/resource/KT%20Simple", LIMITED, new(title));
        r["data"]["qty"].clone()
    };
    assert_eq!(simple("app_min: marked"), json!(42));

    let meta = s.get(
        "/api/method/frappe.desk.form.load.getdoctype?doctype=Min%20Note",
        LIMITED,
    );
    assert_eq!(
        meta.json()["docs"][0]["__dashboard"]["fieldname"],
        json!("min_note"),
        "{}",
        meta.body
    );
}

async fn job(env: &Env, site: &Site, s: &Server) {
    s.ok(
        "/api/method/frappe.core.doctype.scheduled_job_type.scheduled_job_type.execute_event",
        SYSMGR,
        json!({ "doc": json!({ "name": JOB }).to_string() }),
    );
    env.run(&["worker", "--burst"]);
    let log = sql(
        site,
        "SELECT `status` FROM `tabScheduled Job Log` WHERE `scheduled_job_type` = ?",
        &[Value::from(JOB)],
    )
    .await;
    let status: Vec<_> = log.iter().map(|r| r.get("status").cloned()).collect();
    assert_eq!(status, [Some(Value::from("Complete"))]);
}

async fn checks(env: &Env, site: &Site) {
    let server = env.serve(false);
    method(&server);
    document(&server);
    job(env, site, &server).await;
    let refused = server.login("user_nonotif@example.com");
    assert_eq!(refused.status, 417, "{}", refused.body);
    assert!(refused.body.contains("app_min refuses login"));
    let login = server.login("user_limited@example.com");
    assert_eq!(login.status, 200, "{}", login.body);
    let cookie = login.cookie();
    server.desk(&cookie, "0.1.0");
    drop(server);

    // The user's boot stays in the cache (`frappe/sessions.py:get`) until the cache is cleared, as after
    // `bench migrate`.
    let server = env.serve(true);
    assert_eq!(server.get("/desk", &cookie).status, 200);
    env.run(&["clear-cache"]);
    server.desk(&cookie, "0.2.0");
    server.post("/api/method/logout", &cookie, json!({}));
}

/// `checks` on a site with app_min. The tests in this file use the same DB, so they take turns.
async fn with_app<F>(checks: impl FnOnce(Arc<Env>, Arc<Site>) -> F)
where
    F: Future<Output = ()> + Send + 'static,
{
    static DB: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _turn = DB.lock().await;
    let Ok(sites) = std::env::var("KARAT_TEST_SITES") else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let sites = PathBuf::from(sites);
    let site = karat_db::Sites::new(sites.clone()).get(SITE).await.unwrap();
    let apps = std::env::temp_dir().join(format!("karat-m6s06-apps-{}", std::process::id()));
    std::fs::create_dir_all(&apps).unwrap();
    let env = Arc::new(Env { sites, apps });

    let before = installed(&site).await;
    clean(&site).await;
    let run = checks(env.clone(), site.clone());
    let result = tokio::spawn({
        let (env, site) = (env.clone(), site.clone());
        async move {
            seed(&site).await;
            env.run(&["clear-cache"]);
            run.await;
        }
    })
    .await;
    clean(&site).await;
    set_installed(&site, &before).await;
    env.run(&["clear-cache"]);
    std::fs::remove_dir_all(&env.apps).unwrap();
    if let Err(e) = result {
        std::panic::resume_unwind(e.into_panic());
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn app_min_end_to_end() {
    with_app(|env, site| async move { checks(&env, &site).await }).await;
}

async fn error_logs(site: &Site, title: &str) -> usize {
    let query = "SELECT `name` FROM `tabError Log` WHERE `method` = ?";
    sql(site, query, &[Value::from(title)]).await.len()
}

/// G1A-1, `frappe/apps.py:get_apps` (54-72): `has_permission` errors are caught per entry. The failing second entry
/// becomes one Error Log per request; the login of a user with a `default_app` (`frappe/auth.py:set_user_info` 211-216)
/// and `/desk` still give 200. `frappe/boot.py:get_app_data` (310-317) only calls the hook of the first entry and does
/// not catch its error, so that user's `/desk` fails.
#[tokio::test(flavor = "multi_thread")]
async fn has_permission_error_on_apps_screen() {
    with_app(|env, site| async move {
        execute(
            &site,
            "UPDATE `tabUser` SET `default_app` = 'app_min' WHERE `name` = 'user_sysmgr@example.com'",
            &[],
        )
        .await;
        env.run(&["clear-cache"]);
        let server = env.serve(false);
        let login = server.login("user_sysmgr@example.com");
        assert_eq!(login.status, 200, "{}", login.body);
        assert_eq!(login.json()["home_page"], json!("/desk/min-note"));
        assert_eq!(error_logs(&site, ARCHIVE).await, 1);
        let desk = server.get("/desk", &login.cookie());
        assert_eq!(desk.status, 200, "{}", desk.body);
        assert_eq!(error_logs(&site, ARCHIVE).await, 2);
        let apps = server.get("/api/method/frappe.apps.get_apps", SYSMGR);
        assert_eq!(apps.status, 200, "{}", apps.body);
        let apps = apps.json();
        let titles: Vec<_> = apps["message"].as_array().unwrap().iter().collect();
        assert_eq!(titles.len(), 1, "{apps}");
        assert_eq!(titles[0]["title"], json!("App Min"));

        let login = server.login("user_follow@example.com");
        assert_eq!(login.status, 200, "{}", login.body);
        assert_eq!(server.get("/desk", &login.cookie()).status, 500);
        assert_eq!(error_logs(&site, SCREEN).await, 0);
    })
    .await;
}

async fn sids(site: &Site) -> Vec<String> {
    let rows = sql(site, "SELECT `sid` FROM `tabSessions` ORDER BY `sid`", &[]).await;
    rows.iter().map(|r| format!("{:?}", r.get("sid"))).collect()
}

/// V-A1 (ADR 0003, the K-M5-70 extension): an enabled Notification on Error Log makes the `frappe.log_error` insert in
/// `frappe/apps.py:get_apps` answer D-4 (S-DOC-08). `get_apps` is called after `Session.start`, `delete_session`, or
/// `_update_password` has committed, so its D-4 must fall before that: `tabSessions` does not change. The login of a
/// System User without a `default_app` does not call `get_apps` (`frappe/auth.py:set_user_info` 211-216), so it stays
/// 200.
#[tokio::test(flavor = "multi_thread")]
async fn error_log_guarded_before_session() {
    with_app(|env, site| async move {
        insert(
            &site,
            "tabInstalled Application",
            &json!({
                "name": "app-min-installed", "app_name": "app_min", "has_setup_wizard": 0, "is_setup_complete": 0,
                "parent": "Installed Applications", "parenttype": "Installed Applications",
                "parentfield": "installed_applications", "idx": 3,
            }),
        )
        .await;
        for query in [
            "UPDATE `tabUser` SET `default_app` = 'app_min' WHERE `name` = 'user_sysmgr@example.com'",
            "UPDATE `tabNotification` SET `enabled` = 1 WHERE `name` = 'Error Log'",
        ] {
            execute(&site, query, &[]).await;
        }
        env.run(&["clear-cache"]);
        let server = env.serve(false);
        let limited = || server.login("user_limited@example.com");
        let mut seen = Vec::new();
        for user in ["user_sysmgr@example.com", "user_website@example.com"] {
            let before = sids(&site).await;
            let status = server.login(user).status;
            seen.push((user, status, sids(&site).await == before));
        }
        for (path, body) in [
            ("/api/method/logout", json!({})),
            (
                "/api/method/frappe.core.doctype.user.user.update_password",
                json!({ "new_password": PASSWORD, "old_password": PASSWORD }),
            ),
        ] {
            let login = limited();
            assert_eq!(login.status, 200, "{}", login.body);
            let before = sids(&site).await;
            let status = server.post(path, &login.cookie(), body).status;
            seen.push((path, status, sids(&site).await == before));
        }
        assert_eq!(
            seen,
            [
                ("user_sysmgr@example.com", 501, true),
                ("user_website@example.com", 501, true),
                ("/api/method/logout", 501, true),
                ("/api/method/frappe.core.doctype.user.user.update_password", 501, true),
            ],
            "(path, status, tabSessions unchanged)"
        );
        assert_eq!(limited().status, 200);
    })
    .await;
}

/// G1A-2: `frappe.get_attr` for the `query` of a Link field (`frappe/desk/search.py:search_widget` 202-229) and RPC per
/// DocType (`frappe/api/v2.py:handle_rpc_call` 32-49).
#[tokio::test(flavor = "multi_thread")]
async fn link_query_and_doctype_rpc() {
    with_app(|env, _site| async move {
        let server = env.serve(false);
        let search = |method: &str, query: &str| {
            server.post(
                &format!("/api/method/frappe.desk.search.{method}"),
                LIMITED,
                json!({ "doctype": "Min Note", "txt": "find", "query": query }),
            )
        };
        let rows = search("search_widget", "app_min.api.search");
        assert_eq!(rows.status, 200, "{}", rows.body);
        assert_eq!(rows.json()["message"], json!([["find-1", "Min Note"]]));
        let rows = search("search_link", "app_min.api.search");
        assert_eq!(rows.status, 200, "{}", rows.body);
        assert_eq!(rows.json()["message"][0]["value"], json!("find-1"));
        // The module exists, so `AttributeError` (not caught), not the 404 page.
        let missing = search("search_widget", "app_min.api.missing");
        assert_eq!(missing.status, 500, "{}", missing.body);
        assert!(missing.body.contains("no attribute 'missing'"));
        // V-A2: the same `try` wraps the call (`frappe/desk/search.py:search_widget` 202-229); only
        // `PermissionError`, `AppNotInstalledError`, and `ImportError` become the 404 page.
        let failing = |txt: &str| {
            let body = json!({ "doctype": "Min Note", "txt": txt, "query": "app_min.api.search" });
            server.post("/api/method/frappe.desk.search.search_link", LIMITED, body)
        };
        let refused = failing("forbidden");
        assert_eq!(refused.status, 404, "{}", refused.body);
        assert!(refused.head.contains("text/html"), "{}", refused.head);
        assert!(refused.body.contains("Method not found"));
        let other = failing("broken");
        assert_eq!(other.status, 417, "{}", other.body);
        assert!(
            other.body.contains("app_min search failed"),
            "{}",
            other.body
        );

        let rpc = |method: &str| {
            let path = format!("/api/v2/method/Min%20Note/{method}");
            server.post(&path, LIMITED, json!({ "title": "seven" }))
        };
        let count = rpc("tally");
        assert_eq!(count.status, 200, "{}", count.body);
        assert_eq!(count.json()["data"], json!(5));
        let missing = rpc("missing");
        assert_eq!(missing.status, 417, "{}", missing.body);
        assert!(missing.body.contains("no attribute 'missing'"));
    })
    .await;
}

/// G1A-4, `frappe/model/document.py:Document.run_method` (1562-1584): a key of the client's document named after an
/// event hides the controller method; the order of calls inside an app method is unknown, so D-4.
#[tokio::test(flavor = "multi_thread")]
async fn document_key_named_like_event() {
    with_app(|env, _site| async move {
        let server = env.serve(false);
        let doc = server.ok("/api/resource/Min%20Note", LIMITED, json!({ "title": "x" }));
        let call = |extra: Json| {
            let mut doc = doc["data"].clone();
            let extra = extra.as_object().unwrap().clone();
            doc.as_object_mut().unwrap().extend(extra);
            server.post(
                "/api/method/run_doc_method",
                LIMITED,
                json!({ "docs": doc.to_string(), "method": "greet", "args": { "person": "Budi" } }),
            )
        };
        let plain = call(json!({ "remark": 1 }));
        assert_eq!(plain.status, 200, "{}", plain.body);
        let shadowed = call(json!({ "validate": 1 }));
        assert_eq!(shadowed.status, 501, "{}", shadowed.body);
    })
    .await;
}

/// G1A-5, `frappe/desk/doctype/desktop_icon/desktop_icon.py:_has_app_permission` (162-182): an App icon runs the
/// `has_permission` of the app's first entry; its error is not caught.
#[tokio::test(flavor = "multi_thread")]
async fn app_icon_in_desktop_icons() {
    with_app(|env, site| async move {
        insert(
            &site,
            "tabDesktop Icon",
            &json!({
                "name": ICON, "label": "Icon", "icon_type": "App", "app": "app_min", "standard": 1, "hidden": 0,
            }),
        )
        .await;
        execute(
            &site,
            "UPDATE `tabSingles` SET `value` = 'Desktop Icons' WHERE `doctype` = 'Desktop Settings' \
             AND `field` = 'desktop_page'",
            &[],
        )
        .await;
        env.run(&["clear-cache"]);
        let server = env.serve(false);
        let desk = |user: &str| server.get("/desk", &server.login(user).cookie());
        for (user, shown) in [
            ("user_limited@example.com", true),
            ("user_perm@example.com", false),
        ] {
            let r = desk(user);
            assert_eq!(r.status, 200, "{user}: {}", r.body);
            assert_eq!(r.body.contains(ICON), shown, "{user}");
        }
        assert_eq!(desk("user_follow@example.com").status, 500);
    })
    .await;
}

/// G1B-2: a Scheduled Job Type is left behind after its app is removed (`docs/m6/sdk.md` J7). `frappe.get_attr` in
/// `scheduled_job_type.py:ScheduledJobType.execute` fails with `AppNotInstalledError`, so its log is `Failed`.
#[tokio::test(flavor = "multi_thread")]
async fn job_of_uninstalled_app() {
    with_app(|env, site| async move {
        // Without karat_fixtures: its source is not in `Env::apps`, so a site that has it installed is answered with
        // 503 (DEV-72).
        set_installed(&site, "[\"frappe\"]").await;
        env.run(&["clear-cache"]);
        let server = env.serve(false);
        server.ok(
            "/api/method/frappe.core.doctype.scheduled_job_type.scheduled_job_type.execute_event",
            SYSMGR,
            json!({ "doc": json!({ "name": JOB }).to_string() }),
        );
        env.run(&["worker", "--burst"]);
        let log = sql(
            &site,
            "SELECT `status`, `details` FROM `tabScheduled Job Log` WHERE `scheduled_job_type` = ?",
            &[Value::from(JOB)],
        )
        .await;
        assert_eq!(log.len(), 1);
        assert_eq!(log[0].get("status"), Some(&Value::from("Failed")));
        let details = format!("{:?}", log[0].get("details"));
        assert!(
            details.contains("App app_min is not installed"),
            "{details}"
        );
    })
    .await;
}

/// `karat execute` on app functions (FR-CLI-13, DEV-63; M6 S8). Undoing writes when a function fails:
/// `m6s16_app_min.rs`.
#[tokio::test(flavor = "multi_thread")]
async fn execute_cli_function() {
    with_app(|env, site| async move {
        let check = |args: &[&str], code: i32, stdout: &str, stderr: &str| {
            let out = env
                .command(&[&["execute"], args].concat())
                .env("RUST_LOG", "debug")
                .output()
                .unwrap();
            let text = String::from_utf8_lossy(&out.stderr);
            assert_eq!(
                (out.status.code(), &*String::from_utf8_lossy(&out.stdout)),
                (Some(code), stdout),
                "{args:?}: {text}"
            );
            assert!(text.contains(stderr), "{args:?}: {text}");
        };
        let greeting = "app_min.api.greeting";
        let item_name = "{'person': 'Ani'}";
        let outcome = "{\"person\": \"Ani\", \"user\": \"Administrator\"}\n";
        check(&[greeting, "--kwargs", item_name], 0, outcome, "");
        let positional = "accepts only named arguments";
        check(&[greeting, "--args", "['Ani']"], 1, "", positional);
        check(&[greeting], 1, "", "person is required");
        // Typed method: arguments are converted according to its signature (DEV-63 c).
        let summarize = "app_min.api.summarize";
        let outcome = "{\"title\": \"a\", \"times\": 3, \"user\": \"Administrator\"}\n";
        let times = |v: &str| format!("{{'title': 'a', 'times': '{v}'}}");
        check(&[summarize, "--kwargs", &times("3")], 0, outcome, "");
        check(&[summarize, "--kwargs", &times("three")], 1, "", "times");
        // The app is in the binary, but not installed on the site.
        set_installed(&site, "[\"frappe\"]").await;
        env.run(&["clear-cache"]);
        let message = "App app_min is not installed";
        check(&[greeting, "--kwargs", item_name], 1, "", message);
    })
    .await;
}
