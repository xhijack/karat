//! FR-CLI-5 (`SPEC.md:392`, M5-D9 f; the equivalent of `bench start` with the Procfile entries `web`, `socketio`,
//! `schedule`, `worker`): `karat dev` runs web, worker, and scheduler in one process (docs/m5/plan.md section 3.2 S20
//! "`karat dev`").
//!
//! A black-box test gated on a DB (`KARAT_TEST_SITES`, a private DB from pristine; the DBs `karat_dev`,
//! `karat_difftest`, and `karat_pristine` are rejected), on a copy of the sites directory with
//! `scheduler_tick_interval` 1:
//!
//! 1. `karat dev --port P` (default a free port from the OS, `KARAT_DEV_SMOKE_PORT` overrides it, e.g. 19320 in stage
//!    S20); the HTTP login of Administrator passes (`auth.py:LoginManager.login`, `{"message": "Logged In"}`);
//! 2. `execute_event` of the SJT `frappe.deferred_insert.save_to_db` (`scheduled_job_type.py:execute_event` ->
//!    `ScheduledJobType.enqueue(force=True)`) produces a Scheduled Job Log `Complete`, done by the worker in the same
//!    process (the log line `job finished` with `job_id` `<site>||scheduled_job||<sjt>` in the log of that process);
//! 3. `karat scheduler enable` with that SJT as Cron `* * * * * */2`: one slot is enqueued and then processed
//!    (`utils/scheduler.py:enqueue_events_for_site` -> `ScheduledJobType.enqueue`), then `karat scheduler disable`;
//! 4. no `Karat M1:` lines (D-4) in the log; SIGTERM gives a warm stop (exit 0, log "stop signal received") within
//!    `--grace` + a tolerance.
//!
//! The other SJTs are stopped during the test (the scheduler only runs the test's SJT); all SJTs, the test's SJLs, and
//! the Redis keys `<db>|karat:sched:*`/`<db>|karat:jobs:*` are restored or dropped afterwards, also when the test
//! fails.
//!
//! ```text
//! KARAT_DB=karat_m5s20 KARAT_SITES_DIR=var/sites-karat_m5s20 scripts/karat-env.sh
//! KARAT_DEV_SMOKE_PORT=19320 KARAT_TEST_SITES=$PWD/var/sites-karat_m5s20 cargo test -p karat-cli --test dev_smoke
//! ```
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const SAVE_TO_DB: &str = "frappe.deferred_insert.save_to_db";
const EXECUTE_EVENT: &str =
    "frappe.core.doctype.scheduled_job_type.scheduled_job_type.execute_event";
/// DBs that this test must not change (the scheduler is enabled, other SJTs are stopped temporarily).
const REFUSED_DBS: [&str; 3] = ["karat_dev", "karat_difftest", "karat_pristine"];
/// `karat dev --grace` of this test (seconds).
const GRACE: u64 = 10;

/// The `karat dev` process; killed if the test stops before SIGTERM.
struct Dev {
    child: Option<Child>,
    log: PathBuf,
}

impl Dev {
    fn text(&self) -> String {
        std::fs::read_to_string(&self.log).unwrap_or_default()
    }

    fn pid(&self) -> u32 {
        self.child.as_ref().map_or(0, Child::id)
    }
}

impl Drop for Dev {
    fn drop(&mut self) {
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

/// One JSON log line of `tracing-subscriber` (only the fields that the test reads).
#[derive(Debug, Default)]
struct Line {
    message: String,
    fields: std::collections::BTreeMap<String, String>,
}

/// String fields that the test reads.
const FIELDS: [&str; 5] = ["addr", "sites", "job_id", "status", "sjt"];

/// JSON log lines of `tracing-subscriber` as [`Line`].
fn events(text: &str) -> Vec<Line> {
    text.lines()
        .filter_map(|l| {
            let v = karat_core::json::orjson_loads(l).ok()?;
            let f = v.get("fields")?;
            let fields = FIELDS
                .iter()
                .filter_map(|k| Some(((*k).to_owned(), f.get(*k)?.as_str()?.to_owned())))
                .collect();
            Some(Line {
                message: f.get("message")?.as_str()?.to_owned(),
                fields,
            })
        })
        .collect()
}

fn field<'a>(l: &'a Line, k: &str) -> Option<&'a str> {
    l.fields.get(k).map(String::as_str)
}

/// `curl` to `karat dev`: (HTTP code, body).
fn curl(port: u16, host: &str, jar: &Path, path: &str, form: &[(&str, &str)]) -> (u16, String) {
    let mut c = Command::new("curl");
    c.args(["-sS", "--max-time", "30", "-H"])
        .arg(format!("Host: {host}"))
        .arg("-c")
        .arg(jar)
        .arg("-b")
        .arg(jar)
        .args(["-w", "\n%{http_code}"]);
    for (k, v) in form {
        c.arg("--data-urlencode").arg(format!("{k}={v}"));
    }
    let out = c
        .arg(format!("http://127.0.0.1:{port}{path}"))
        .output()
        .expect("curl");
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let (body, code) = text.rsplit_once('\n').unwrap_or(("", text.as_str()));
    (code.trim().parse().unwrap_or(0), body.to_owned())
}

fn text(v: Option<&karat_core::Value>) -> Option<String> {
    use karat_core::Value;
    match v? {
        Value::Null => None,
        Value::Str(s) => Some(s.clone()),
        Value::Int(n) => Some(n.to_string()),
        Value::Float(f) => Some(f.to_string()),
        other => {
            let j = other.to_json();
            Some(j.as_str().map_or_else(|| j.to_string(), str::to_owned))
        }
    }
}

async fn rows(
    site: &karat_core::Site,
    sql: &str,
    params: &[karat_core::Value],
) -> Vec<karat_db::Row> {
    let mut c = karat_db::detached::pool(site)
        .acquire()
        .await
        .expect("DB connection");
    karat_db::sql_conn(&mut c, sql, params).await.expect(sql)
}

async fn exec_sql(site: &karat_core::Site, sql: &str, params: &[karat_core::Value]) {
    let mut c = karat_db::detached::pool(site)
        .acquire()
        .await
        .expect("DB connection");
    karat_db::execute_conn(&mut c, sql, params)
        .await
        .expect(sql);
}

/// `now_datetime()` in the site's system time zone (System Settings `time_zone`, empty = Asia/Kolkata) as DB text.
async fn local_now(site: &karat_core::Site) -> String {
    let tz = rows(
        site,
        "select `value` from `tabSingles` where `doctype` = 'System Settings' and `field` = 'time_zone'",
        &[],
    )
    .await
    .first()
    .and_then(|r| text(r.get("value")))
    .filter(|t| !t.is_empty())
    .unwrap_or_else(|| "Asia/Kolkata".to_owned());
    let utc = karat_core::Clock::now_utc(&karat_core::SystemClock);
    let local = karat_core::clock::utc_to_zone(utc, &tz).expect("system time zone");
    karat_core::value::py_str_datetime(&local)
}

/// Waits until `cond` is true, for at most `secs` seconds.
async fn wait_for<F: FnMut() -> bool>(secs: u64, mut cond: F) -> bool {
    let until = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < until {
        if cond() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    cond()
}

struct Env {
    bin: PathBuf,
    sites: PathBuf,
    apps: PathBuf,
    assets: PathBuf,
    site: String,
    dir: PathBuf,
}

impl Env {
    fn cmd(&self) -> Command {
        let mut c = Command::new(&self.bin);
        c.arg("--sites")
            .arg(&self.sites)
            .arg("--apps")
            .arg(&self.apps)
            .env("RUST_LOG", "info,scheduler=debug")
            .env("KARAT_DB_MAX_CONNECTIONS", "4")
            .env("KARAT_JOBS_BACKEND", "redis")
            // The CI DB `karat_citest` (restored from the snapshot on every run) is one of the DBs that
            // worker/schedule/dev guard.
            .env("ALLOW_KARAT_DEV", "1");
        c
    }

    fn run(&self, args: &[&str]) -> Result<String, String> {
        let out = self
            .cmd()
            .arg("--site")
            .arg(&self.site)
            .args(args)
            .output()
            .map_err(|e| format!("karat {args:?}: {e}"))?;
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        if !out.status.success() {
            return Err(format!(
                "karat {args:?} failed: {text}{}",
                String::from_utf8_lossy(&out.stderr)
            ));
        }
        Ok(text)
    }

    fn spawn_dev(&self, port: u16) -> Dev {
        let log = self.dir.join("dev.log");
        let out = std::fs::File::create(&log).expect("log");
        let err = out.try_clone().expect("log");
        let child = self
            .cmd()
            .arg("dev")
            .arg("--port")
            .arg(port.to_string())
            .arg("--assets")
            .arg(&self.assets)
            .arg("--grace")
            .arg(GRACE.to_string())
            .stdin(Stdio::null())
            .stdout(out)
            .stderr(err)
            .spawn()
            .expect("spawn karat dev");
        Dev {
            child: Some(child),
            log,
        }
    }
}

macro_rules! ensure {
    ($cond:expr, $($arg:tt)*) => {
        if !$cond {
            return Err(format!($($arg)*));
        }
    };
}

/// The body of the test (without cleanup); the first error is returned.
async fn body(env: &Env, site: &karat_core::Site, sjt: &str, dev: &mut Dev) -> Result<(), String> {
    let jar = env.dir.join("cookies.txt");
    // 1. Ready: the address from the "karat dev" log, then a ping.
    let mut port = 0u16;
    let ready = wait_for(60, || {
        port = events(&dev.text())
            .iter()
            .find(|l| l.message == "karat dev")
            .and_then(|l| field(l, "addr")?.rsplit_once(':')?.1.parse().ok())
            .unwrap_or(0);
        port != 0 && curl(port, &env.site, &jar, "/api/method/ping", &[]).0 == 200
    })
    .await;
    ensure!(
        ready,
        "karat dev not ready within 60 seconds:\n{}",
        dev.text()
    );
    let first = events(&dev.text());
    ensure!(
        first.first().is_some_and(
            |l| l.message == "karat dev started (web, worker, scheduler)"
                && field(l, "sites").is_some_and(|s| s.contains(&env.site))
        ),
        "the first log line is not the site list of karat dev: {:?}",
        first.first()
    );
    let (code, login) = curl(
        port,
        &env.site,
        &jar,
        "/api/method/login",
        &[("usr", "Administrator"), ("pwd", "admin")],
    );
    ensure!(
        code == 200 && login.contains("\"Logged In\""),
        "login HTTP {code}: {login}"
    );

    // 2. execute_event: SJL `Complete` from the worker of the same process.
    let job_id = format!("{}||scheduled_job||{sjt}", env.site);
    let doc = format!("{{\"name\": \"{sjt}\"}}");
    let (code, out) = curl(
        port,
        &env.site,
        &jar,
        &format!("/api/method/{EXECUTE_EVENT}"),
        &[("doc", &doc)],
    );
    ensure!(
        code == 200 && out.contains(sjt),
        "execute_event HTTP {code}: {out}"
    );
    let done = |text: &str| {
        events(text)
            .iter()
            .filter(|l| {
                l.message == "job finished"
                    && field(l, "job_id") == Some(job_id.as_str())
                    && field(l, "status") == Some("finished")
            })
            .count()
    };
    ensure!(
        wait_for(30, || done(&dev.text()) >= 1).await,
        "the karat dev worker did not finish job execute_event {job_id}:\n{}",
        dev.text()
    );
    let sjl = rows(
        site,
        "select `status` from `tabScheduled Job Log` where `scheduled_job_type` = ? order by `creation`",
        &[sjt.into()],
    )
    .await;
    let statuses: Vec<String> = sjl.iter().filter_map(|r| text(r.get("status"))).collect();
    ensure!(
        statuses == ["Complete"],
        "SJL execute_event {statuses:?}, must be one Complete"
    );

    // 3. Scheduler: enable, one slot is enqueued and processed, disable.
    exec_sql(
        site,
        "update `tabScheduled Job Type` set `frequency` = 'Cron', `cron_format` = '* * * * * */2' where `name` = ?",
        &[sjt.into()],
    )
    .await;
    let enabled = env.run(&["scheduler", "enable"])?;
    ensure!(
        enabled.contains(&format!("Scheduler is enabled for site {}", env.site)),
        "{enabled}"
    );
    let enq = |text: &str| {
        events(text)
            .iter()
            .filter(|l| l.message == "slot enqueued" && field(l, "sjt") == Some(sjt))
            .count()
    };
    let slot = wait_for(20, || enq(&dev.text()) >= 1).await;
    let disabled = env.run(&["scheduler", "disable"])?;
    ensure!(
        slot,
        "the karat dev scheduler did not enqueue a slot:\n{}",
        dev.text()
    );
    ensure!(disabled.contains("Scheduler is disabled"), "{disabled}");
    ensure!(
        wait_for(30, || done(&dev.text()) > enq(&dev.text())).await,
        "the scheduled slot job did not finish:\n{}",
        dev.text()
    );

    // Log out before stopping (no test session is left behind).
    let (code, out) = curl(port, &env.site, &jar, "/api/method/logout", &[("x", "1")]);
    ensure!(code == 200, "logout HTTP {code}: {out}");

    // 4. No D-4, then SIGTERM gives a warm stop.
    let log = dev.text();
    let d4: Vec<&str> = log.lines().filter(|l| l.contains("Karat M1:")).collect();
    ensure!(
        d4.is_empty(),
        "`Karat M1:` lines in the karat dev log:\n{}",
        d4.join("\n")
    );
    let pid = dev.pid();
    let st = Command::new("kill")
        .args(["-TERM", &pid.to_string()])
        .status()
        .map_err(|e| e.to_string())?;
    ensure!(st.success(), "kill -TERM {pid} failed");
    let t = Instant::now();
    let mut child = dev.child.take().ok_or("the karat dev process is gone")?;
    let status = loop {
        if let Some(s) = child.try_wait().map_err(|e| e.to_string())? {
            break s;
        }
        if t.elapsed() > Duration::from_secs(GRACE + 5) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!(
                "karat dev has not stopped {} seconds after SIGTERM (--grace {GRACE}):\n{}",
                t.elapsed().as_secs(),
                dev.text()
            ));
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    };
    ensure!(
        status.success(),
        "karat dev exited with {status} after SIGTERM:\n{}",
        dev.text()
    );
    ensure!(
        events(&dev.text())
            .iter()
            .any(|l| l.message.starts_with("stop signal received")),
        "no warm stop log:\n{}",
        dev.text()
    );
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn karat_dev_web_worker_scheduler_in_one_process() {
    let Ok(src) = std::env::var("KARAT_TEST_SITES") else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let src = PathBuf::from(src);
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let common_text = std::fs::read_to_string(src.join("common_site_config.json")).expect("common");
    let mut common = karat_core::json::orjson_loads(&common_text).expect("common json");
    let site_name = common
        .get("default_site")
        .and_then(|v| v.as_str())
        .unwrap_or("karat.localhost")
        .to_owned();

    // A temporary sites directory: the site config is copied, `scheduler_tick_interval` 1 is only in the copy.
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("dev-smoke-{}", std::process::id()));
    let sites_dir = dir.join("sites");
    std::fs::create_dir_all(sites_dir.join(&site_name)).expect("tmp");
    std::fs::copy(
        src.join(&site_name).join("site_config.json"),
        sites_dir.join(&site_name).join("site_config.json"),
    )
    .expect("site_config");
    common["scheduler_tick_interval"] = 1.into();
    std::fs::write(
        sites_dir.join("common_site_config.json"),
        karat_core::json::as_json(&common),
    )
    .expect("common");

    let sites = karat_db::Sites::new(sites_dir.clone());
    let site = sites.get(&site_name).await.expect("site");
    let db = site.config.str("db_name").unwrap_or_default().to_owned();
    assert!(
        !REFUSED_DBS.contains(&db.as_str()),
        "dev_smoke changes DB {db}; use a private DB from pristine (scripts/karat-env.sh)"
    );

    // The test's SJT `save_to_db` with logging, not due yet; the other SJTs are stopped temporarily.
    let sjt_rows = rows(
        &site,
        "select `name`, `method`, `stopped`, `frequency`, `cron_format`, `create_log`, \
         cast(`last_execution` as char) as `last_execution` from `tabScheduled Job Type`",
        &[],
    )
    .await;
    let sjt = sjt_rows
        .iter()
        .find(|r| text(r.get("method")).as_deref() == Some(SAVE_TO_DB))
        .and_then(|r| text(r.get("name")))
        .expect("SJT save_to_db");
    // The `tabSingles` rows of System Settings as they are (read order without ORDER BY, `modified`):
    // `karat scheduler enable/disable` rewrites `enable_scheduler` and `modified`
    // (`utils/scheduler.py:toggle_scheduler` -> `frappe.db.set_single_value`), so other DB tests on the same DB
    // (`karat-meta --test dbutil_db` `get_singles_dict`) see an order and a `modified` that differ from the oracle if
    // the rows are not put back (G3 M5).
    let ss_rows = rows(
        &site,
        "select `field`, `value` from `tabSingles` where `doctype` = 'System Settings'",
        &[],
    )
    .await;
    let started_db = local_now(&site).await;
    let sjl_before = rows(
        &site,
        "select count(*) as `n` from `tabScheduled Job Log` where `scheduled_job_type` = ?",
        &[sjt.clone().into()],
    )
    .await
    .first()
    .and_then(|r| text(r.get("n")))
    .unwrap_or_default();
    assert_eq!(
        sjl_before, "0",
        "SJL {sjt} already exists before the test: the DB is not from pristine"
    );
    exec_sql(
        &site,
        "update `tabScheduled Job Type` set `stopped` = 1 where `name` != ?",
        &[sjt.clone().into()],
    )
    .await;
    exec_sql(
        &site,
        "update `tabScheduled Job Type` set `stopped` = 0, `create_log` = 1, `last_execution` = ? where `name` = ?",
        &[started_db.clone().into(), sjt.clone().into()],
    )
    .await;
    site.cache
        .delete_pattern("karat:sched:*")
        .await
        .expect("redis");
    site.cache
        .delete_pattern("karat:jobs:*")
        .await
        .expect("redis");

    let env = Env {
        bin: PathBuf::from(env!("CARGO_BIN_EXE_karat")),
        sites: sites_dir.clone(),
        apps: repo.join("var/apps"),
        assets: repo.join("var/assets"),
        site: site_name.clone(),
        dir: dir.clone(),
    };
    let port = std::env::var("KARAT_DEV_SMOKE_PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(0u16);
    // The scheduler is off when `karat dev` starts (pristine `enable_scheduler` 0; a DB that was once enabled is set
    // right).
    let disabled = env
        .run(&["scheduler", "disable"])
        .expect("scheduler disable");
    assert!(disabled.contains("Scheduler is disabled"), "{disabled}");
    let mut dev = env.spawn_dev(port);
    let res = body(&env, &site, &sjt, &mut dev).await;
    let log = dev.text();
    drop(dev);

    // Restore: the scheduler is off, the SJTs are as before, the test's SJLs and the Redis keys of this DB are dropped.
    let _ = env.run(&["scheduler", "disable"]);
    for r in &sjt_rows {
        let name = text(r.get("name")).unwrap_or_default();
        let col = |k: &str| r.get(k).cloned().unwrap_or(karat_core::Value::Null);
        exec_sql(
            &site,
            "update `tabScheduled Job Type` set `stopped` = ?, `frequency` = ?, `cron_format` = ?, \
             `create_log` = ?, `last_execution` = ? where `name` = ?",
            &[
                col("stopped"),
                col("frequency"),
                col("cron_format"),
                col("create_log"),
                col("last_execution"),
                name.into(),
            ],
        )
        .await;
    }
    exec_sql(
        &site,
        "delete from `tabScheduled Job Log` where `scheduled_job_type` = ? and `creation` >= ?",
        &[sjt.clone().into(), started_db.into()],
    )
    .await;
    // System Settings goes back to the original rows in the original order (deleted, then inserted again one by one),
    // then the L1 Single cache of other processes is dropped through the invalidation bus.
    exec_sql(
        &site,
        "delete from `tabSingles` where `doctype` = 'System Settings'",
        &[],
    )
    .await;
    for r in &ss_rows {
        exec_sql(
            &site,
            "insert into `tabSingles` (`doctype`, `field`, `value`) values ('System Settings', ?, ?)",
            &[
                r.get("field").cloned().unwrap_or(karat_core::Value::Null),
                r.get("value").cloned().unwrap_or(karat_core::Value::Null),
            ],
        )
        .await;
    }
    let _ = karat_db::singles::clear_cache(&site, "System Settings").await;
    site.cache
        .delete_pattern("karat:sched:*")
        .await
        .expect("redis");
    site.cache
        .delete_pattern("karat:jobs:*")
        .await
        .expect("redis");

    if res.is_ok() {
        let _ = std::fs::remove_dir_all(&dir);
    }
    assert!(
        res.is_ok(),
        "dev_smoke failed: {}\nlog: {}\n(log content {} bytes)",
        res.err().unwrap_or_default(),
        dir.join("dev.log").display(),
        log.len()
    );
}
