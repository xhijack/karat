//! FR-CLI-5 (`SPEC.md:392`, M5-D9 f; padanan `bench start` dengan Procfile `web`, `socketio`, `schedule`, `worker`):
//! `karat dev` menjalankan web, worker, dan scheduler dalam satu proses (docs/m5/plan.md bagian 3.2 S20 "`karat dev`").
//!
//! Uji hitam bergerbang DB (`KARAT_TEST_SITES`, DB pribadi dari pristine; DB `karat_dev`, `karat_difftest`, dan
//! `karat_pristine` ditolak), di atas salinan direktori sites ber-`scheduler_tick_interval` 1:
//!
//! 1. `karat dev --port P` (bawaan port bebas dari OS, `KARAT_DEV_SMOKE_PORT` menimpa, mis. 19320 di tahap S20); login
//!    HTTP Administrator lulus (`auth.py:LoginManager.login`, `{"message": "Logged In"}`);
//! 2. `execute_event` SJT `frappe.deferred_insert.save_to_db` (`scheduled_job_type.py:execute_event` ->
//!    `ScheduledJobType.enqueue(force=True)`) menghasilkan Scheduled Job Log `Complete` yang dikerjakan worker di proses
//!    yang sama (baris log `job selesai` `job_id` `<site>||scheduled_job||<sjt>` di log proses itu);
//! 3. `karat scheduler enable` dengan SJT itu Cron `* * * * * */2`: satu slot ter-enqueue lalu dikerjakan
//!    (`utils/scheduler.py:enqueue_events_for_site` -> `ScheduledJobType.enqueue`), lalu `karat scheduler disable`;
//! 4. nol baris `Karat M1:` (D-4) di log; SIGTERM berhenti hangat (exit 0, log "sinyal berhenti diterima") dalam
//!    `--grace` + toleransi.
//!
//! SJT lain dihentikan selama uji (scheduler hanya menjalankan SJT uji); semua SJT, SJL uji, dan kunci Redis
//! `<db>|karat:sched:*`/`<db>|karat:jobs:*` dipulihkan atau dibuang sesudahnya, juga saat uji gagal.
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
/// DB yang tidak boleh diubah uji ini (scheduler di-enable, SJT lain dihentikan sementara).
const REFUSED_DBS: [&str; 3] = ["karat_dev", "karat_difftest", "karat_pristine"];
/// `karat dev --grace` uji ini (detik).
const GRACE: u64 = 10;

/// Proses `karat dev`; dibunuh bila uji berhenti sebelum SIGTERM.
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

/// Satu baris log JSON `tracing-subscriber` (hanya field yang dibaca uji).
#[derive(Debug, Default)]
struct Line {
    message: String,
    fields: std::collections::BTreeMap<String, String>,
}

/// Field string yang dibaca uji.
const FIELDS: [&str; 5] = ["addr", "sites", "job_id", "status", "sjt"];

/// Baris log JSON `tracing-subscriber` sebagai [`Line`].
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

/// `curl` ke `karat dev`: (kode HTTP, body).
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
        .expect("koneksi DB");
    karat_db::sql_conn(&mut c, sql, params).await.expect(sql)
}

async fn exec_sql(site: &karat_core::Site, sql: &str, params: &[karat_core::Value]) {
    let mut c = karat_db::detached::pool(site)
        .acquire()
        .await
        .expect("koneksi DB");
    karat_db::execute_conn(&mut c, sql, params)
        .await
        .expect(sql);
}

/// `now_datetime()` zona sistem site (System Settings `time_zone`, kosong = Asia/Kolkata) sebagai teks DB.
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
    let local = karat_core::clock::utc_to_zone(utc, &tz).expect("zona waktu sistem");
    karat_core::value::py_str_datetime(&local)
}

/// Tunggu `cond` benar paling lama `secs` detik.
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
            // DB CI `karat_citest` (dipulihkan dari snapshot tiap run) termasuk DB yang dijaga worker/schedule/dev.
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
                "karat {args:?} gagal: {text}{}",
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

/// Isi uji (tanpa pembersihan); galat pertama dikembalikan.
async fn body(env: &Env, site: &karat_core::Site, sjt: &str, dev: &mut Dev) -> Result<(), String> {
    let jar = env.dir.join("cookies.txt");
    // 1. Siap: alamat dari log "karat dev", lalu ping.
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
        "karat dev tidak siap dalam 60 detik:\n{}",
        dev.text()
    );
    let first = events(&dev.text());
    ensure!(
        first
            .first()
            .is_some_and(|l| l.message == "karat dev mulai (web, worker, scheduler)"
                && field(l, "sites").is_some_and(|s| s.contains(&env.site))),
        "baris log pertama bukan daftar site karat dev: {:?}",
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

    // 2. execute_event: SJL `Complete` dari worker proses yang sama.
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
                l.message == "job selesai"
                    && field(l, "job_id") == Some(job_id.as_str())
                    && field(l, "status") == Some("finished")
            })
            .count()
    };
    ensure!(
        wait_for(30, || done(&dev.text()) >= 1).await,
        "worker karat dev tidak menyelesaikan job execute_event {job_id}:\n{}",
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
        "SJL execute_event {statuses:?}, harus satu Complete"
    );

    // 3. Scheduler: enable, satu slot ter-enqueue dan dikerjakan, disable.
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
            .filter(|l| l.message == "slot di-enqueue" && field(l, "sjt") == Some(sjt))
            .count()
    };
    let slot = wait_for(20, || enq(&dev.text()) >= 1).await;
    let disabled = env.run(&["scheduler", "disable"])?;
    ensure!(
        slot,
        "scheduler karat dev tidak meng-enqueue slot:\n{}",
        dev.text()
    );
    ensure!(disabled.contains("Scheduler is disabled"), "{disabled}");
    ensure!(
        wait_for(30, || done(&dev.text()) > enq(&dev.text())).await,
        "job slot terjadwal tidak selesai:\n{}",
        dev.text()
    );

    // Logout sebelum berhenti (sesi uji tidak tertinggal).
    let (code, out) = curl(port, &env.site, &jar, "/api/method/logout", &[("x", "1")]);
    ensure!(code == 200, "logout HTTP {code}: {out}");

    // 4. Tanpa D-4, lalu SIGTERM berhenti hangat.
    let log = dev.text();
    let d4: Vec<&str> = log.lines().filter(|l| l.contains("Karat M1:")).collect();
    ensure!(
        d4.is_empty(),
        "baris `Karat M1:` di log karat dev:\n{}",
        d4.join("\n")
    );
    let pid = dev.pid();
    let st = Command::new("kill")
        .args(["-TERM", &pid.to_string()])
        .status()
        .map_err(|e| e.to_string())?;
    ensure!(st.success(), "kill -TERM {pid} gagal");
    let t = Instant::now();
    let mut child = dev.child.take().ok_or("proses karat dev hilang")?;
    let status = loop {
        if let Some(s) = child.try_wait().map_err(|e| e.to_string())? {
            break s;
        }
        if t.elapsed() > Duration::from_secs(GRACE + 5) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!(
                "karat dev belum berhenti {} detik sesudah SIGTERM (--grace {GRACE}):\n{}",
                t.elapsed().as_secs(),
                dev.text()
            ));
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    };
    ensure!(
        status.success(),
        "karat dev keluar {status} sesudah SIGTERM:\n{}",
        dev.text()
    );
    ensure!(
        events(&dev.text())
            .iter()
            .any(|l| l.message.starts_with("sinyal berhenti diterima")),
        "log berhenti hangat tidak ada:\n{}",
        dev.text()
    );
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn karat_dev_web_worker_scheduler_satu_proses() {
    let Ok(src) = std::env::var("KARAT_TEST_SITES") else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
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

    // Direktori sites sementara: config site disalin, `scheduler_tick_interval` 1 hanya di salinan.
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
        "dev_smoke mengubah DB {db}; pakai DB pribadi dari pristine (scripts/karat-env.sh)"
    );

    // SJT uji `save_to_db` ber-log, belum jatuh tempo; SJT lain dihentikan sementara.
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
    // Baris `tabSingles` System Settings apa adanya (urutan baca tanpa ORDER BY, `modified`): `karat scheduler
    // enable/disable` menulis ulang `enable_scheduler` dan `modified` (`utils/scheduler.py:toggle_scheduler` ->
    // `frappe.db.set_single_value`), sehingga uji DB lain di DB yang sama (`karat-meta --test dbutil_db`
    // `get_singles_dict`) melihat urutan dan `modified` berbeda dari oracle bila baris tidak dikembalikan (G3 M5).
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
        "SJL {sjt} sudah ada sebelum uji: DB bukan dari pristine"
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
    // Scheduler mati saat `karat dev` mulai (pristine `enable_scheduler` 0; DB yang pernah di-enable ditertibkan).
    let disabled = env
        .run(&["scheduler", "disable"])
        .expect("scheduler disable");
    assert!(disabled.contains("Scheduler is disabled"), "{disabled}");
    let mut dev = env.spawn_dev(port);
    let res = body(&env, &site, &sjt, &mut dev).await;
    let log = dev.text();
    drop(dev);

    // Pemulihan: scheduler mati, SJT seperti semula, SJL uji dan kunci Redis DB ini dibuang.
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
    // System Settings kembali ke baris semula dalam urutan semula (hapus lalu sisip ulang satu per satu), lalu L1
    // Single proses lain dibuang lewat bus invalidasi.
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
        "dev_smoke gagal: {}\nlog: {}\n(isi log {} byte)",
        res.err().unwrap_or_default(),
        dir.join("dev.log").display(),
        log.len()
    );
}
