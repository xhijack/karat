//! Acceptance 4 of M6 (`SPEC.md:571`, docs/m6/plan.md section 2.1): `karat doctor` reports active Server Scripts on a
//! site made by `karat restore` from a backup that Frappe made (`fixtures/doctor-v1`), without writing anything.
//!
//! - `server_script_is_reported` (`database.sql.gz`): exit 3 with DR-SS-01..05, the Activity Log warning at the very
//!   top, script contents are not leaked, and the DB, Redis, and site files are the same before and after; its restore
//!   SQL works. Then missing tables and columns, a broken site, a dead Redis, and another `db_type`
//!   ([`unreadable_parts`]).
//! - `fresh_site` (`fresh.sql.gz`, `bench new-site`): exit 0 with the exact list of findings. Then every kind of login
//!   blocker is installed and undone with the SQL in its warning ([`blocked_login`], K-M6-14), and every entry of
//!   `CODES` is made to appear with the expected class and item ([`all_codes`], R0B-5).
//!
//! ```text
//! KARAT_TEST_SITES=$PWD/var/sites-karat_m6s08 KARAT_TEST_DB_ROOT_PASSWORD=... \
//!   cargo test -p karat-cli --test doctor_acceptance4
//! ```
//!
//! The DB `<source db>_fx`, its user, and its Redis keys are deleted at the start and the end.

#![allow(clippy::unwrap_used)]

mod m6s08_common;

use karat_cli::doctor::codes::CODES;
use karat_cli::mariadb::{DbParams, run_sql};
use karat_core::SystemClock;
use karat_core::jobs::{JobEnvelope, JobId, QueueName};
use karat_jobs::queue::{RedisClients, SiteQueue, now_ms, redis_queue_url};
use m6s08_common::{Out, SITE, Work, output, test_site, workspace};
use serde_json::{Map, Value as Json, json};
use std::collections::BTreeSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, MutexGuard};

/// Marker of script contents in the fixture (`seed.py`) and in the seed of [`all_codes`].
const CONTENT: &str = "RAHASIA_KARAT";

/// All tests use the same DB.
static DB: Mutex<()> = Mutex::new(());

struct Env {
    work: Work,
    root: DbParams,
    db: String,
    common: Map<String, Json>,
    conf: Map<String, Json>,
    _lock: MutexGuard<'static, ()>,
}

fn fixture(name: &str) -> PathBuf {
    workspace().join("fixtures/doctor-v1").join(name)
}

impl Env {
    /// Restores `file` to the test DB through `karat restore`; `None` if DB tests are not requested.
    fn restored(tag: &str, file: &str) -> Option<Env> {
        let (common, mut conf) = test_site()?;
        let Some(password) = std::env::var("KARAT_TEST_DB_ROOT_PASSWORD")
            .or_else(|_| std::env::var("ORACLE_DB_ROOT_PASSWORD"))
            .ok()
        else {
            eprintln!("skipped: KARAT_TEST_DB_ROOT_PASSWORD/ORACLE_DB_ROOT_PASSWORD is not set");
            return None;
        };
        let lock = DB.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let db = format!("{}_fx", conf["db_name"].as_str().unwrap());
        conf.insert("db_name".into(), json!(db));
        conf.insert("db_user".into(), json!(db));
        conf.insert(
            "db_password".into(),
            json!(karat_core::random::generate_hash(16).unwrap()),
        );
        let work = Work::new(tag);
        work.write_common(&common);
        work.write_site(SITE, &conf);
        let site_config = karat_core::config::site_config(&work.sites(), Some(SITE)).unwrap();
        let env = Env {
            work,
            root: DbParams {
                user: "root".into(),
                password: Some(password.clone()),
                ..DbParams::server(&site_config)
            },
            db,
            common,
            conf,
            _lock: lock,
        };
        env.clean();
        let path = fixture(file);
        let o = env.work.karat(&[
            "--site",
            SITE,
            "restore",
            path.to_str().unwrap(),
            "--db-root-password",
            &password,
        ]);
        assert_eq!(o.code, 0, "{}{}", o.stdout, o.stderr);
        env.flush_redis();
        Some(env)
    }

    fn root_sql(&self, db: Option<&str>, sql: &str) -> String {
        run_sql(&self.root, db, sql).unwrap()
    }

    fn sql(&self, sql: &str) -> String {
        self.root_sql(Some(&self.db), sql)
    }

    fn clean(&self) {
        let who = self.root_sql(None, "select user();\n");
        let host = who.trim().rsplit_once('@').map_or("%", |(_, h)| h);
        self.root_sql(
            None,
            &format!(
                "DROP DATABASE IF EXISTS `{db}`;\nDROP USER IF EXISTS '{db}'@'%';\nDROP USER IF EXISTS \
                 '{db}'@'{host}';\n",
                db = self.db
            ),
        );
    }

    /// Runs `f` with the test site and its cache.
    fn with_site<T>(&self, f: impl AsyncFnOnce(&karat_core::Site) -> T) -> T {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let sites = karat_db::Sites::new(self.work.sites());
                let site = sites.get(SITE).await.unwrap();
                f(&site).await
            })
    }

    /// Drops the Redis keys with the test DB prefix (rule A9).
    fn flush_redis(&self) {
        self.with_site(async |site| site.cache.delete_pattern("*").await.unwrap());
    }

    fn doctor(&self, args: &[&str]) -> Out {
        self.work.karat(&[&["doctor"], args].concat())
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        self.flush_redis();
        self.clean();
    }
}

fn doc(o: &Out) -> Json {
    serde_json::from_str(&o.stdout).unwrap_or_else(|e| panic!("{e}: {}{}", o.stdout, o.stderr))
}

/// (id, class, item) of all findings of one site.
fn findings(site: &Json) -> Vec<(String, String, Vec<String>)> {
    let s = |v: &Json| v.as_str().unwrap().to_owned();
    site["findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| {
            let items = f["items"].as_array().unwrap().iter().map(s).collect();
            (s(&f["id"]), s(&f["class"]), items)
        })
        .collect()
}

/// (DocType, blocked DocType, name) of all login blockers of one site.
fn blockers(site: &Json) -> Vec<(&str, &str, &str)> {
    let list = site["login_blockers"].as_array().unwrap();
    list.iter()
        .map(|b| {
            (
                b["doctype"].as_str().unwrap(),
                b["on"].as_str().unwrap(),
                b["name"].as_str().unwrap(),
            )
        })
        .collect()
}

/// Runs the restore SQL of the warnings as it is through `db-console`; the result is the site report after that.
fn recover(env: &Env, alarm: &str) -> Json {
    let sql: Vec<&str> = alarm
        .lines()
        .map(str::trim)
        .filter(|l| l.starts_with("UPDATE "))
        .collect();
    assert!(!sql.is_empty(), "{alarm}");
    let sql = sql.join("\n");
    let o = env.work.karat(&["--site", SITE, "db-console", "-e", &sql]);
    assert_eq!(o.code, 0, "{sql}: {}", o.stderr);
    doc(&env.doctor(&["--json"]))["sites"][0].clone()
}

/// Path, size, and mtime of all files below `dir`.
fn files(dir: &Path) -> BTreeSet<(PathBuf, u64, std::time::SystemTime)> {
    let mut out = BTreeSet::new();
    let mut todo = vec![dir.to_owned()];
    while let Some(d) = todo.pop() {
        for e in std::fs::read_dir(&d).unwrap() {
            let e = e.unwrap();
            let m = e.metadata().unwrap();
            out.insert((e.path(), m.len(), m.modified().unwrap()));
            if m.is_dir() {
                todo.push(e.path());
            }
        }
    }
    out
}

/// Everything that `karat doctor` must not change: `CHECKSUM TABLE` of every table, the Redis keys, and the site files.
#[derive(Debug, PartialEq)]
struct State {
    tables: String,
    redis: BTreeSet<String>,
    files: BTreeSet<(PathBuf, u64, std::time::SystemTime)>,
}

fn state(env: &Env) -> State {
    let names = env.sql(
        "select concat('`', table_name, '`') from information_schema.tables where table_schema = database() \
         and table_type = 'BASE TABLE' order by table_name;\n",
    );
    let list: Vec<&str> = names.lines().collect();
    assert!(list.len() > 200, "{}", list.len());
    State {
        tables: env.sql(&format!("CHECKSUM TABLE {};\n", list.join(", "))),
        redis: env.with_site(async |site| {
            let keys = site.cache.get_keys("").await.unwrap();
            keys.into_iter().collect()
        }),
        files: files(&env.work.sites()),
    }
}

/// The evidence `4 log doctor_acceptance4 rust-db` of `scripts/ci-acceptance-map-m6.tsv`, written at the end of a test
/// that passes. Directly to stdout because libtest holds back `println!`; an empty line first because a test name may
/// still be waiting on the same line.
fn evidence(fixture: &str) {
    let entry = format!("\nacceptance-m6:4\tdoctor_acceptance4\tok\t{fixture}\n");
    std::io::stdout().write_all(entry.as_bytes()).unwrap();
}

#[test]
fn server_script_is_reported() {
    let Some(env) = Env::restored("acc4", "database.sql.gz") else {
        return;
    };
    let sums = Command::new("sha256sum")
        .args(["-c", "--quiet", "SHA256SUMS"])
        .current_dir(fixture(""))
        .status()
        .unwrap();
    assert!(sums.success(), "fixtures/doctor-v1/SHA256SUMS");
    // One queued job and one worker with a heartbeat, so that the scheduler section has content.
    env.with_site(async |site| {
        let queue = SiteQueue::new(RedisClients::default().get(redis_queue_url(site)), &env.db);
        let job = JobEnvelope {
            id: JobId("doctor-1".into()),
            site: SITE.into(),
            method: "frappe.ping".into(),
            queue: QueueName::Long,
            timeout: 1500,
            event: None,
            job_name: None,
            is_async: true,
            at_front: false,
            user: "Administrator".into(),
            max_attempts: None,
            kwargs: Map::new(),
        };
        let now = now_ms(&SystemClock);
        queue.push(&job, now, 600, 600).await.unwrap();
        // Two workers: the count is reported, not only whether there are any.
        for worker in ["doctor-uji-1", "doctor-uji-2"] {
            let beat = queue.worker_heartbeat(worker, now, &[], 600);
            beat.await.unwrap();
        }
    });

    let before = state(&env);
    assert!(!before.redis.is_empty());
    let text = env.doctor(&["--site", SITE, "--verbose"]);
    let json = env.doctor(&["--json"]);
    assert_eq!(before, state(&env), "doctor only reads");

    assert_eq!((text.code, json.code), (3, 3), "{}", text.stdout);
    let t = &text.stdout;
    assert!(
        t.starts_with(&format!(
            "WARNING {SITE}: every login will fail, and logout does not end the session.\n    Causes:\n    - Server \
             Script active on Activity Log (DR-SS-01): Doctor Activity Log\n"
        )),
        "{t}"
    );
    for line in [
        "[INFO] DR-SS-00 Server Script settings (1): 1 disabled Server Script",
        "[UNSUPPORTED] DR-SS-01 Active Server Script DocType Event (2): Doctor Activity Log (Activity Log, Before \
         Insert); Doctor Event (Note, Before Save)",
        "[UNSUPPORTED] DR-SS-02 Active Server Script API (1): Doctor API (doctor_api, Guest)",
        "[UNSUPPORTED] DR-SS-03 Active Server Script Permission Query (1): Doctor Permission Query (Note)",
        "[UNSUPPORTED] DR-SS-04 Server Script Scheduler Event active or still scheduled (1): Doctor Scheduler (Hourly)",
        "[UNSUPPORTED] DR-SS-05 Active Server Script Workflow Task (1): Doctor Workflow Task",
        "[UNSUPPORTED] DR-PY-01 Site-defined Script Report (Python) (1): Doctor Script Report (Note)",
        "[UNSUPPORTED] DR-NOTIF Active Notification (1): Doctor Notification (Note, New, System Notification)",
        "[UNSUPPORTED] DR-EV-02 Active Webhook (1): Doctor Webhook (Note, on_update)",
        "[UNSUPPORTED] DR-EV-04 Active Workflow not fully supported yet (1): Doctor Workflow (ToDo)",
        "[UNSUPPORTED] DR-EV-05 Workflow transition condition (Python expression) (1): Doctor Workflow (Pending -> Approved)",
        "[UNSUPPORTED] DR-WF-TASK Active Workflow transition task (1): Doctor Workflow / Approve (Server Script: Doctor \
         Workflow Task)",
        "[WARNING] DR-PR-01 Jinja Print Format or Print Format Builder (1): Doctor Print Format (Note)",
        "[INFO] DR-CS-01 Active Client Script (1): Doctor Client Script (Note)",
        // `frappe/utils/doctor.py:doctor`.
        "-----Checking scheduler status-----\nScheduler disabled for karat.localhost\nScheduler inactive for \
         karat.localhost\nWorkers online: 2\n-----karat.localhost Jobs-----\nQueue: long\nNumber of Jobs:  1\n\
         Methods:\nfrappe.ping : 1\n------------",
    ] {
        assert!(t.contains(&format!("\n{line}\n")), "{line}\n---\n{t}");
    }
    assert!(t.contains(", 0 ERROR\n") && !t.contains("Skipped"), "{t}");

    let d = doc(&json);
    let site = &d["sites"][0];
    assert_eq!(d["exit_code"], 3);
    assert_eq!(
        blockers(site),
        [("Server Script", "Activity Log", "Doctor Activity Log")]
    );
    assert_eq!(site["alarms"].as_array().unwrap().len(), 1);
    assert_eq!(site["scheduler"]["workers_online"], 2);
    assert_eq!(
        site["scheduler"]["queues"],
        json!([{"queue": "long", "count": 1, "methods": {"frappe.ping": 1}}])
    );

    // Script contents, conditions, webhook URLs, and templates are never printed.
    let marked = env.sql(&format!(
        "select count(*) from `tabServer Script` where script like '%{CONTENT}%';\n"
    ));
    assert_eq!(marked.trim(), "7");
    for o in [&text, &json] {
        assert!(!o.stdout.contains(CONTENT) && !o.stderr.contains(CONTENT));
    }

    let site = recover(&env, t.split_once("\n\n").unwrap().0);
    assert_eq!(
        (&site["login_blockers"], &site["alarms"]),
        (&json!([]), &json!([]))
    );
    unreadable_parts(&env);
    evidence("server_script_is_reported");
}

/// Every code: class, expected item, and its seed on a fresh site. DR-CFG-01 and DR-CFG-05 are tested in
/// [`unreadable_parts`], because the site's DB is not read for them.
const SEEDS: &[(&str, &str, &str, &str)] = &[
    // server_script_enabled in common_site_config.json.
    (
        "DR-SS-00",
        "UNSUPPORTED",
        "server_script_enabled is on in common_site_config.json",
        "",
    ),
    (
        "DR-SS-01",
        "UNSUPPORTED",
        "skrip-1 (Note, Before Save)",
        "INSERT INTO `tabServer Script` (name, script_type, reference_doctype, doctype_event, script, disabled) VALUES \
         ('skrip-1', 'DocType Event', 'Note', 'Before Save', 'RAHASIA_KARAT', 0)",
    ),
    (
        "DR-SS-02",
        "UNSUPPORTED",
        "skrip-2 (toko.api)",
        "INSERT INTO `tabServer Script` (name, script_type, api_method, allow_guest, script, disabled) VALUES \
         ('skrip-2', 'API', 'toko.api', 0, 'RAHASIA_KARAT', 0)",
    ),
    (
        "DR-SS-03",
        "UNSUPPORTED",
        "skrip-3 (ToDo)",
        "INSERT INTO `tabServer Script` (name, script_type, reference_doctype, script, disabled) VALUES \
         ('skrip-3', 'Permission Query', 'ToDo', 'RAHASIA_KARAT', 0)",
    ),
    (
        "DR-SS-04",
        "UNSUPPORTED",
        "skrip-4 (Cron, 5 4 * * *, no active schedule)",
        "INSERT INTO `tabServer Script` (name, script_type, event_frequency, cron_format, script, disabled) VALUES \
         ('skrip-4', 'Scheduler Event', 'Cron', '5 4 * * *', 'RAHASIA_KARAT', 0)",
    ),
    // A disabled script with an active schedule is still run by the schedule; skrip-7 is really off.
    (
        "DR-SS-04",
        "UNSUPPORTED",
        "skrip-6 (Daily, script disabled, its schedule stays active)",
        "INSERT INTO `tabServer Script` (name, script_type, event_frequency, script, disabled) VALUES \
         ('skrip-6', 'Scheduler Event', 'Daily', 'RAHASIA_KARAT', 1), \
         ('skrip-7', 'Scheduler Event', 'Daily', 'RAHASIA_KARAT', 1); \
         INSERT INTO `tabScheduled Job Type` (name, method, frequency, server_script, stopped) VALUES \
         ('sjt-6', 'skrip-6', 'Daily', 'skrip-6', 0), ('sjt-7', 'skrip-7', 'Daily', 'skrip-7', 1)",
    ),
    (
        "DR-SS-05",
        "UNSUPPORTED",
        "skrip-5",
        "INSERT INTO `tabServer Script` (name, script_type, script, disabled) VALUES \
         ('skrip-5', 'Workflow Task', 'RAHASIA_KARAT', 0)",
    ),
    (
        "DR-APP-01",
        "UNSUPPORTED",
        "toko (1.2.3)",
        "INSERT INTO `tabInstalled Application` (name, app_name, app_version, idx) VALUES ('ia-toko', 'toko', '1.2.3', 2); \
         UPDATE `tabDefaultValue` SET defvalue = '[\"frappe\", \"toko\"]' \
         WHERE parent = '__global' AND defkey = 'installed_apps'",
    ),
    // Table rows of an app that is not in `installed_apps`: the app has already been removed.
    (
        "DR-APP-01",
        "INFO",
        "bekas (2): already removed",
        "INSERT INTO `tabInstalled Application` (name, app_name, app_version, idx) VALUES ('ia-bekas', 'bekas', '2', 3)",
    ),
    (
        "DR-APP-02",
        "UNSUPPORTED",
        "Nota Toko (toko)",
        "INSERT INTO `tabModule Def` (name, module_name, app_name) VALUES ('Toko', 'Toko', 'toko'); \
         INSERT INTO `tabDocType` (name, module, custom) VALUES ('Nota Toko', 'Toko', 0)",
    ),
    (
        "DR-APP-03",
        "M7",
        "Maya (Custom)",
        "INSERT INTO `tabDocType` (name, module, custom, is_virtual) VALUES ('Maya', 'Custom', 1, 1)",
    ),
    ("DR-APP-05", "INFO", "Auto Repeat", ""),
    (
        "DR-PY-01",
        "UNSUPPORTED",
        "Lap Python (Note)",
        "INSERT INTO `tabReport` (name, ref_doctype, is_standard, report_type, report_script, disabled) VALUES \
         ('Lap Python', 'Note', 'No', 'Script Report', 'RAHASIA_KARAT', 0)",
    ),
    (
        "DR-PY-02",
        "WARNING",
        "Lap SQL (Note)",
        "INSERT INTO `tabReport` (name, ref_doctype, is_standard, report_type, query, disabled) VALUES \
         ('Lap SQL', 'Note', 'No', 'Query Report', 'RAHASIA_KARAT', 0)",
    ),
    (
        "DR-PY-03",
        "INFO",
        "Lap Toko (toko)",
        "INSERT INTO `tabReport` (name, module, is_standard, report_type, disabled) VALUES \
         ('Lap Toko', 'Toko', 'Yes', 'Script Report', 0)",
    ),
    (
        "DR-PY-04",
        "PERMANENT",
        "halaman-1 (halaman-1)",
        "INSERT INTO `tabWeb Page` (name, route, published, context_script) VALUES \
         ('halaman-1', 'halaman-1', 1, 'RAHASIA_KARAT')",
    ),
    (
        "DR-PY-05",
        "UNSUPPORTED",
        "Lap Latar (Report Builder)",
        "INSERT INTO `tabReport` (name, is_standard, report_type, prepared_report, disabled) VALUES \
         ('Lap Latar', 'No', 'Report Builder', 1, 0)",
    ),
    (
        "DR-NOTIF",
        "UNSUPPORTED",
        "Kabar (Note, New, Email)",
        "INSERT INTO `tabNotification` (name, document_type, event, channel, enabled, message) VALUES \
         ('Kabar', 'Note', 'New', 'Email', 1, 'RAHASIA_KARAT')",
    ),
    (
        "DR-EV-02",
        "UNSUPPORTED",
        "Kait (Note, on_update)",
        "INSERT INTO `tabWebhook` (name, webhook_doctype, webhook_docevent, request_url, enabled) VALUES \
         ('Kait', 'Note', 'on_update', 'https://example.com/RAHASIA_KARAT', 1)",
    ),
    (
        "DR-EV-03",
        "UNSUPPORTED",
        "Tugas (ToDo)",
        "INSERT INTO `tabAssignment Rule` (name, document_type, disabled, assign_condition) VALUES \
         ('Tugas', 'ToDo', 0, 'RAHASIA_KARAT')",
    ),
    (
        "DR-EV-04",
        "UNSUPPORTED",
        "Alur (ToDo)",
        "INSERT INTO `tabWorkflow` (name, document_type, is_active) VALUES ('Alur', 'ToDo', 1)",
    ),
    (
        "DR-EV-05",
        "UNSUPPORTED",
        "Alur (Pending -> Approved)",
        "INSERT INTO `tabWorkflow Transition` (name, parent, parenttype, idx, state, next_state, action, `condition`, \
         transition_tasks) VALUES ('wt-1', 'Alur', 'Workflow', 1, 'Pending', 'Approved', 'Approve', 'RAHASIA_KARAT', \
         'Rangkaian')",
    ),
    (
        "DR-EV-07",
        "M7",
        "Note.maya (Data)",
        "INSERT INTO `tabCustom Field` (name, dt, fieldname, fieldtype, is_virtual) VALUES \
         ('Note-maya', 'Note', 'maya', 'Data', 1)",
    ),
    // A DocType made on the site in the module Custom, whose `app_name` is frappe.
    (
        "DR-EV-07",
        "M7",
        "Nota.total (Currency)",
        "INSERT INTO `tabDocType` (name, module, custom) VALUES ('Nota', 'Custom', 1); \
         INSERT INTO `tabDocField` (name, parent, parenttype, parentfield, fieldname, fieldtype, options, is_virtual) \
         VALUES ('df-total', 'Nota', 'DocType', 'fields', 'total', 'Currency', 'RAHASIA_KARAT', 1)",
    ),
    (
        "DR-WF-TASK",
        "UNSUPPORTED",
        "Alur / Approve (Webhook: Kait)",
        "INSERT INTO `tabWorkflow Transition Task` (name, parent, parenttype, task, link, enabled) VALUES \
         ('wtt-1', 'Rangkaian', 'Workflow Transition Tasks', 'Webhook', 'Kait', 1)",
    ),
    (
        "DR-SCHED-EVENT",
        "UNSUPPORTED",
        "acara-1 (Process Subscription, toko.acara)",
        "INSERT INTO `tabScheduler Event` (name, scheduled_against, method) VALUES \
         ('acara-1', 'Process Subscription', 'toko.acara')",
    ),
    (
        "DR-ATTQ",
        "UNSUPPORTED",
        "antre-1 (queue Note)",
        "INSERT INTO `tabAttachment Queue` (name, document_type) VALUES ('antre-1', 'Note')",
    ),
    // A flag from the DocType, one from Customize Form, and a DocType flag that Customize Form turns off
    // (`Berkas Lama`).
    (
        "DR-ATTQ",
        "UNSUPPORTED",
        "Berkas Masuk (enable_upload_first_workflow)",
        "INSERT INTO `tabDocType` (name, module, custom, enable_upload_first_workflow) VALUES \
         ('Berkas Masuk', 'Custom', 1, 1), ('Berkas Lama', 'Custom', 1, 1)",
    ),
    (
        "DR-ATTQ",
        "UNSUPPORTED",
        "ToDo (enable_upload_first_workflow)",
        "INSERT INTO `tabProperty Setter` (name, doctype_or_field, doc_type, property, property_type, value) VALUES \
         ('ps-1', 'DocType', 'ToDo', 'enable_upload_first_workflow', 'Check', '1'), \
         ('ps-2', 'DocType', 'Berkas Lama', 'enable_upload_first_workflow', 'Check', '0')",
    ),
    (
        "DR-AU-01",
        "UNSUPPORTED",
        "ulang-1 (Note nota-1)",
        "INSERT INTO `tabAuto Repeat` (name, reference_doctype, reference_document, status, disabled) VALUES \
         ('ulang-1', 'Note', 'nota-1', 'Active', 0)",
    ),
    (
        "DR-AU-02",
        "UNSUPPORTED",
        "tonggak-1 (ToDo)",
        "INSERT INTO `tabMilestone Tracker` (name, document_type, disabled) VALUES ('tonggak-1', 'ToDo', 0)",
    ),
    (
        "DR-AU-03",
        "UNSUPPORTED",
        "kirim-1 (Lap SQL, Daily)",
        "INSERT INTO `tabAuto Email Report` (name, report, frequency, enabled) VALUES \
         ('kirim-1', 'Lap SQL', 'Daily', 1)",
    ),
    (
        "DR-AU-04",
        "PERMANENT",
        "otomasi-1 (Automation Flow, Note)",
        "INSERT INTO `tabAutomation Flow` (name, document_type, enabled) VALUES ('otomasi-1', 'Note', 1)",
    ),
    (
        "DR-AU-05",
        "UNSUPPORTED",
        "Kasir (Peran Kasir)",
        "INSERT INTO `tabUser Type` (name, role, is_standard) VALUES ('Kasir', 'Peran Kasir', 0)",
    ),
    (
        "DR-JOB-01",
        "WARNING",
        "toko.tugas (Daily)",
        "INSERT INTO `tabScheduled Job Type` (name, method, frequency, stopped) VALUES \
         ('sjt-1', 'toko.tugas', 'Daily', 0)",
    ),
    (
        "DR-PR-01",
        "WARNING",
        "Cetak Jinja (Note)",
        "INSERT INTO `tabPrint Format` (name, doc_type, custom_format, print_format_type, html, disabled) VALUES \
         ('Cetak Jinja', 'Note', 1, 'Jinja', 'RAHASIA_KARAT', 0)",
    ),
    (
        "DR-PR-01",
        "UNSUPPORTED",
        "Cetak Susun (Note, Print Format Builder)",
        "INSERT INTO `tabPrint Format` (name, doc_type, print_format_builder_beta, format_data, disabled) VALUES \
         ('Cetak Susun', 'Note', 1, '{\"sections\": [\"RAHASIA_KARAT\"]}', 0)",
    ),
    (
        "DR-PR-02",
        "UNSUPPORTED",
        "Cetak Mentah (Note)",
        "INSERT INTO `tabPrint Format` (name, doc_type, raw_printing, raw_commands, disabled) VALUES \
         ('Cetak Mentah', 'Note', 1, 'RAHASIA_KARAT', 0)",
    ),
    (
        "DR-PR-03",
        "WARNING",
        "Kop",
        "INSERT INTO `tabLetter Head` (name, content, disabled) VALUES ('Kop', '{{ RAHASIA_KARAT }}', 0)",
    ),
    (
        "DR-PR-04",
        "WARNING",
        "Note.summary",
        "INSERT INTO `tabCustom Field` (name, dt, fieldname, fieldtype, options) VALUES \
         ('Note-summary', 'Note', 'summary', 'HTML', '{% if RAHASIA_KARAT %}{% endif %}')",
    ),
    // Through Customize Form; the second field is never printed.
    (
        "DR-PR-04",
        "WARNING",
        "Module Profile.module_html",
        "INSERT INTO `tabProperty Setter` (name, doc_type, field_name, doctype_or_field, property, value) VALUES \
         ('Module Profile-module_html-options', 'Module Profile', 'module_html', 'DocField', 'options', \
         '{{ RAHASIA_KARAT }}');\n\
         INSERT INTO `tabCustom Field` (name, dt, fieldname, fieldtype, options, print_hide) VALUES \
         ('Note-tersembunyi', 'Note', 'tersembunyi', 'HTML', '{{ RAHASIA_KARAT }}', 1)",
    ),
    (
        "DR-WWW-01",
        "PERMANENT",
        "formulir-1 (Note)",
        "INSERT INTO `tabWeb Form` (name, doc_type, published, is_standard) VALUES ('formulir-1', 'Note', 1, 0)",
    ),
    ("DR-WWW-02", "PERMANENT", "halaman-1 (halaman-1)", ""),
    (
        "DR-WWW-03",
        "PERMANENT",
        "Tema",
        "INSERT INTO `tabWebsite Theme` (name, custom) VALUES ('Tema', 1)",
    ),
    (
        "DR-DSH-01",
        "UNSUPPORTED",
        "Grafik (Dashboard Chart)",
        "INSERT INTO `tabDashboard Chart` (name, chart_type) VALUES ('Grafik', 'Custom')",
    ),
    (
        "DR-M7-01",
        "M7",
        "Aplikasi (OAuth Client)",
        "INSERT INTO `tabOAuth Client` (name, app_name, client_secret) VALUES ('oc-1', 'Aplikasi', 'RAHASIA_KARAT')",
    ),
    (
        "DR-M7-02",
        "M7",
        "LDAP Settings",
        "DELETE FROM tabSingles WHERE doctype = 'LDAP Settings' AND field = 'enabled'; \
         INSERT INTO tabSingles (doctype, field, value) VALUES ('LDAP Settings', 'enabled', '1')",
    ),
    (
        "DR-M7-03",
        "M7",
        "System Settings",
        "DELETE FROM tabSingles WHERE doctype = 'System Settings' AND field IN ('enable_two_factor_auth', 'language'); \
         INSERT INTO tabSingles (doctype, field, value) VALUES ('System Settings', 'enable_two_factor_auth', '1')",
    ),
    (
        "DR-M7-04",
        "M7",
        "surat@example.com",
        "INSERT INTO `tabEmail Account` (name, enable_incoming, enable_outgoing) VALUES ('surat@example.com', 1, 1)",
    ),
    (
        "DR-M7-05",
        "M7",
        "id (System Settings)",
        "INSERT INTO tabSingles (doctype, field, value) VALUES ('System Settings', 'language', 'id')",
    ),
    ("DR-EM-01", "INFO", "surat@example.com", ""),
    (
        "DR-CS-01",
        "INFO",
        "klien-1 (Note)",
        "INSERT INTO `tabClient Script` (name, dt, script, enabled) VALUES ('klien-1', 'Note', 'RAHASIA_KARAT', 1)",
    ),
    (
        "DR-AUTH-01",
        "WARNING",
        "lama@example.com",
        "INSERT INTO __Auth (doctype, name, fieldname, password, encrypted) VALUES \
         ('User', 'lama@example.com', 'password', '*RAHASIA_KARAT', 0)",
    ),
    // developer_mode in site_config.json.
    ("DR-CFG-02", "WARNING", "developer_mode is on", ""),
    // encryption_key is removed from site_config.json.
    (
        "DR-CFG-03",
        "WARNING",
        "1 encrypted value(s)",
        "DELETE FROM __Auth WHERE encrypted = 1; INSERT INTO __Auth (doctype, name, fieldname, password, encrypted) \
         VALUES ('Email Account', 'surat@example.com', 'password', 'RAHASIA_KARAT', 1)",
    ),
    // redis_cache is removed from common_site_config.json.
    ("DR-CFG-04", "WARNING", "redis_cache is not set", ""),
    // KARAT_ASSETS points to an empty directory.
    ("DR-BUNDLE", "WARNING", "assets.json not found in", ""),
];

/// Seeds that must not be reported: (code, start of the item).
const NOT_REPORTED: &[(&str, &str)] = &[
    ("DR-SS-04", "skrip-7"),
    ("DR-ATTQ", "Berkas Lama"),
    ("DR-PR-04", "Note.tersembunyi"),
];

#[test]
fn fresh_site() {
    let Some(env) = Env::restored("segar", "fresh.sql.gz") else {
        return;
    };
    // The stale copy in site_config.json (`installer.py:_sync_installed_apps_to_site_config`) is not read.
    let mut conf = env.conf.clone();
    conf.insert("installed_apps".into(), json!(["frappe", "app_lepas"]));
    env.work.write_site(SITE, &conf);
    let o = env.doctor(&["--site", SITE, "--json"]);
    let d = doc(&o);
    let site = &d["sites"][0];
    assert_eq!((o.code, &d["exit_code"]), (0, &json!(0)), "{}", o.stdout);
    let found: Vec<(String, String)> = findings(site)
        .into_iter()
        .map(|(id, class, _)| (id, class))
        .collect();
    let info = |id: &str| (id.to_owned(), "INFO".to_owned());
    assert_eq!(
        found,
        [info("DR-APP-05"), info("DR-JOB-01")],
        "{}",
        o.stdout
    );
    assert_eq!(
        (&site["errors"], &site["skipped"], &site["alarms"]),
        (&json!([]), &json!([]), &json!([]))
    );
    blocked_login(&env);
    all_codes(&env);
    evidence("fresh_site");
}

/// K-M6-14: every kind of configuration that blocks login is reported at the very top, and the SQL in its warning
/// restores all of them except User Type, which gets no SQL. The script names contain characters that cannot be printed
/// as they are.
fn blocked_login(env: &Env) {
    env.sql(
        "INSERT INTO `tabServer Script` (name, script_type, reference_doctype, doctype_event, disabled) VALUES \
         ('a it\\'s', 'DocType Event', 'Activity Log', 'Before Insert', 0), \
         (_utf8mb4 0x62E2808F, 'DocType Event', 'Activity Log', 'After Save', 0), \
         (_utf8mb4 0x63C3A9, 'DocType Event', 'Activity Log', 'Before Validate', 0), \
         ('d', 'DocType Event', 'Activity Log', 'Before Save', 0), \
         ('e', 'DocType Event', 'Activity Log', 'After Insert', 0), \
         ('jaga-hapus', 'DocType Event', 'Activity Log', 'Before Delete', 0), \
         ('jaga-cetak', 'DocType Event', 'Activity Log', 'Before Print', 0), \
         ('mati', 'DocType Event', 'Activity Log', 'Before Insert', 1), \
         ('lain', 'DocType Event', 'Note', 'Before Insert', 0);\n\
         INSERT INTO `tabNotification` (name, document_type, event, enabled) VALUES \
         ('n-log', 'Activity Log', 'New', 1), ('n-user', 'User', 'New', 1), ('n-note', 'Note', 'New', 1);\n\
         INSERT INTO `tabWebhook` (name, webhook_doctype, enabled) VALUES ('w-log', 'Activity Log', 1);\n\
         INSERT INTO `tabAutomation Flow` (name, document_type, enabled) VALUES ('f-log', 'Activity Log', 1);\n\
         INSERT INTO `tabAssignment Rule` (name, document_type, disabled) VALUES ('r-log', 'Activity Log', 0);\n\
         INSERT INTO `tabMilestone Tracker` (name, document_type, disabled) VALUES ('m-log', 'Activity Log', 0);\n\
         INSERT INTO `tabWorkflow` (name, document_type, is_active, send_email_alert) VALUES \
         ('k-log', 'Activity Log', 1, 1), ('k-didukung', 'Activity Log', 1, 0);\n\
         INSERT INTO `tabWorkflow Document State` (name, parent, parenttype, state, send_email) VALUES \
         ('k-1', 'k-log', 'Workflow', 'Buka', 1), ('k-2', 'k-didukung', 'Workflow', 'Buka', 1);\n\
         INSERT INTO `tabFlow Trigger` (name, `event`, target_doctype, enabled) VALUES \
         ('t-log', 'DocType Event', 'Activity Log', 1);\n\
         INSERT INTO `tabUser Type` (name, is_standard) VALUES ('Jenis Login', 0);\n",
    );
    let o = env.doctor(&["--json"]);
    let d = doc(&o);
    let site = &d["sites"][0];
    assert_eq!((o.code, &site["errors"]), (3, &json!([])));
    let log = "Activity Log";
    assert_eq!(
        blockers(site),
        [
            ("Server Script", log, "a it's"),
            ("Server Script", log, "b\u{200f}"),
            ("Server Script", log, "c\u{e9}"),
            ("Server Script", log, "d"),
            ("Server Script", log, "e"),
            ("Notification", log, "n-log"),
            ("Webhook", log, "w-log"),
            ("Automation Flow", log, "f-log"),
            ("Assignment Rule", log, "r-log"),
            ("Milestone Tracker", log, "m-log"),
            ("Workflow", log, "k-log"),
            ("Flow Trigger", log, "t-log"),
            ("User Type", log, "Jenis Login"),
            ("Notification", "User", "n-user"),
        ]
    );
    let alarm = site["alarms"][0].as_str().unwrap();
    assert!(!alarm.contains("tabUser Type"), "{alarm}");
    let site = recover(env, alarm);
    assert_eq!(blockers(&site), [("User Type", log, "Jenis Login")]);
    // Only User Type is left: its warning stays, without SQL.
    let text = env.doctor(&[]).stdout;
    let json = site["alarms"][0].as_str().unwrap();
    for out in [text.as_str(), json] {
        assert!(out.contains("(DR-AU-05): Jenis Login\n"), "{out}");
        assert!(!out.contains("UPDATE"), "{out}");
    }
    env.sql("DELETE FROM `tabUser Type` WHERE name = 'Jenis Login';\n");
    let d = doc(&env.doctor(&["--json"]));
    assert_eq!(d["sites"][0]["alarms"], json!([]));
    // What does not block login is not turned off along with it.
    let rest = env.sql(
        "select concat(name, disabled) from `tabServer Script` where name in ('jaga-hapus', 'jaga-cetak', 'lain') \
         order by name;\nselect concat(name, enabled) from tabNotification where name like 'n-%' order by name;\n",
    );
    assert_eq!(
        rest.lines().collect::<Vec<_>>(),
        [
            "jaga-cetak0",
            "jaga-hapus0",
            "lain0",
            "n-log0",
            "n-note1",
            "n-user0"
        ]
    );
}

/// R0B-5: every check runs and can find something.
fn all_codes(env: &Env) {
    for (id, _, _, sql) in SEEDS.iter().filter(|b| !b.3.is_empty()) {
        run_sql(&env.root, Some(&env.db), &format!("{sql};\n"))
            .unwrap_or_else(|e| panic!("{id}: {e}"));
    }
    let mut common = env.common.clone();
    common.insert("server_script_enabled".into(), json!(1));
    common.remove("redis_cache");
    env.work.write_common(&common);
    let mut conf = env.conf.clone();
    conf.insert("developer_mode".into(), json!(1));
    conf.remove("encryption_key");
    env.work.write_site(SITE, &conf);

    let o = output(
        env.work
            .command(&["--site", SITE, "doctor", "--json"])
            .env("KARAT_ASSETS", env.work.tmp()),
    );
    // Put the config back so that the cleanup finds its Redis.
    env.work.write_common(&env.common);
    env.work.write_site(SITE, &env.conf);
    let d = doc(&o);
    let site = &d["sites"][0];
    assert_eq!(o.code, 3, "{}", o.stdout);
    assert_eq!(
        (&site["errors"], &site["skipped"]),
        (&json!([]), &json!([]))
    );
    assert!(!o.stdout.contains(CONTENT) && !o.stderr.contains(CONTENT));

    let found = findings(site);
    // The embedded bundle replaces the empty assets directory.
    let expected = SEEDS
        .iter()
        .filter(|b| b.0 != "DR-BUNDLE" || !cfg!(feature = "desk-bundle"));
    for (id, class, item, _) in expected {
        assert!(
            found.iter().any(|(i, c, items)| i == id
                && c == class
                && items.iter().any(|x| x.starts_with(item))),
            "{id} {class} {item}: {:?}",
            found.iter().filter(|f| f.0 == *id).collect::<Vec<_>>()
        );
    }
    for (id, item) in NOT_REPORTED {
        assert!(
            !found
                .iter()
                .any(|(i, _, items)| i == id && items.iter().any(|x| x.starts_with(item))),
            "{id} {item}"
        );
    }
    let ids: BTreeSet<&str> = SEEDS
        .iter()
        .map(|b| b.0)
        .chain(["DR-CFG-01", "DR-CFG-05"])
        .collect();
    assert_eq!(
        ids,
        CODES.iter().copied().collect(),
        "every code has a seed"
    );
}

/// 1 > 3 > 0, and a section that fails does not hide the others.
fn unreadable_parts(env: &Env) {
    // A missing table (site not migrated yet): the check is skipped. A missing column: an error of that check, the
    // other checks still run.
    env.sql(
        "DROP TABLE `tabMilestone Tracker`;\nALTER TABLE `tabWebhook` DROP COLUMN webhook_docevent;\n",
    );
    let o = env.doctor(&["--json"]);
    let d = doc(&o);
    let site = &d["sites"][0];
    assert_eq!((o.code, &d["exit_code"]), (1, &json!(1)));
    assert_eq!(
        site["skipped"],
        json!(["DR-AU-02: table tabMilestone Tracker does not exist"])
    );
    assert_eq!(
        site["errors"],
        json!(["DR-EV-02: column tabWebhook.webhook_docevent does not exist"])
    );
    assert!(findings(site).iter().any(|f| f.0 == "DR-CS-01"));
    env.sql("ALTER TABLE `tabWebhook` ADD COLUMN webhook_docevent varchar(140);\n");

    // A dead Redis is not an error and does not break the JSON document.
    let mut common = env.common.clone();
    common.insert("redis_cache".into(), json!("redis://127.0.0.1:1"));
    common.insert("redis_queue".into(), json!("redis://127.0.0.1:1"));
    env.work.write_common(&common);
    let o = env.doctor(&["--json"]);
    env.work.write_common(&env.common);
    let d = doc(&o);
    assert!(o.logged(), "no log on stderr");
    let s = &d["sites"][0]["scheduler"];
    assert_eq!(
        (o.code, &s["workers_online"]),
        (3, &Json::Null),
        "{}",
        o.stdout
    );
    assert!(
        s["error"]
            .as_str()
            .unwrap()
            .starts_with("cannot read the job queue:"),
        "{s}"
    );

    // One site cannot be read: exit 1, the other sites are still reported.
    let mut bad = env.conf.clone();
    bad.insert("db_password".into(), json!("sandi-salah"));
    env.work.write_site("rusak.localhost", &bad);
    let mut pg = env.conf.clone();
    pg.insert("db_type".into(), json!("postgres"));
    env.work.write_site("pg.localhost", &pg);
    let o = env.doctor(&["--json"]);
    let d = doc(&o);
    assert_eq!(o.code, 1);
    let site = |name: &str| {
        let sites = d["sites"].as_array().unwrap();
        assert_eq!(sites.len(), 3);
        sites.iter().find(|s| s["site"] == name).unwrap().clone()
    };
    assert_eq!(site(SITE)["errors"], json!([]));
    assert!(
        site("rusak.localhost")["error"]
            .as_str()
            .unwrap()
            .contains("Access denied")
    );
    assert!(!o.stdout.contains("sandi-salah") && !o.stderr.contains("sandi-salah"));
    let pg = site("pg.localhost");
    assert_eq!(
        findings(&pg),
        [(
            "DR-CFG-01".to_owned(),
            "UNSUPPORTED".to_owned(),
            vec!["db_type postgres".to_owned()]
        )]
    );
    assert_eq!(pg["errors"].as_array().unwrap().len(), 1);

    // `db_ssl_*`: the database is not connected to (port 1 would answer with a connection error), and it is an M7
    // finding, not an error.
    let mut tls = env.conf.clone();
    tls.insert("db_ssl_ca".into(), json!("/ca.pem"));
    tls.insert("db_host".into(), json!("127.0.0.1"));
    tls.insert("db_port".into(), json!(1));
    env.work.write_site("tls.localhost", &tls);
    let o = env.doctor(&["--site", "tls.localhost", "--json"]);
    let d = doc(&o);
    assert_eq!((o.code, &d["exit_code"]), (3, &json!(3)), "{}", o.stdout);
    assert_eq!(d["sites"][0]["errors"], json!([]));
    let expected = (
        "DR-CFG-05".to_owned(),
        "M7".to_owned(),
        vec!["db_ssl_ca is set".to_owned()],
    );
    assert_eq!(findings(&d["sites"][0]), [expected]);

    // `--site` selects one site; a name that does not exist is an error.
    assert_eq!(env.doctor(&["--site", SITE]).code, 3);
    let o = env.doctor(&["--site", "tidak.ada"]);
    assert_eq!(o.code, 1);
    assert!(
        o.stdout.contains("ERROR tidak.ada does not exist."),
        "{}",
        o.stdout
    );
}
