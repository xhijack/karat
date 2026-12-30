//! O4 (stage S3b, docs/m5/plan.md section 3.2 S3b and M5-D4, docs/m5/ci.md 6.1 item 9 and 7.5): runner tests
//! through the public API against two fake HTTP servers (std threads, random port on 127.0.0.1, without oracle,
//! Karat, or MariaDB).
//!
//! - Concurrent: the side A server holds the n-th request until side B receives the n-th request (and vice versa),
//!   at most `wait`. In O4 every request of both sides (setup login, steps, teardown logout) sees the other; on the
//!   sequential path (`serial_sides`) side A never sees side B, so the step bodies differ and the step fails. This
//!   proves that O4 is really concurrent and the fallback path is really sequential.
//! - The request order per side is exactly the same in both modes (login, steps in order, logout).
//! - A failure of one side does not hide the other side: send errors of both sides are reported, reset errors of
//!   both sides are reported, and the live oracle guard of one side prevents the reset of any side.
//! - A difference injected on one side is still detected while O4 is active (other steps still pass).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_difftest::http::Target;
use karat_difftest::runner::{
    CacheFlush, Config, DbDiffPolicy, JobsProbe, Options, ResetDb, ResetSetup, ResetSide, Runner,
    ScenarioReport, SidesMode, StepStatus, env_flag,
};
use karat_difftest::scenario::Loaded;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// State shared by the two fake servers: the number of requests per side and a log `<METHOD> <target> <+|->` per
/// side (`+` = the n-th request of the other side had already arrived when this request was answered).
struct Shared {
    counts: Mutex<[u64; 2]>,
    cv: Condvar,
    log: Mutex<[Vec<String>; 2]>,
    /// Wait limit for the paired request.
    wait: Duration,
    /// Side B body that differs for this target (the injected difference).
    inject_b: Option<&'static str>,
}

fn read_request(s: &mut TcpStream) -> (String, String) {
    let (mut got, mut buf) = (Vec::new(), [0u8; 4096]);
    loop {
        if let Some(end) = got.windows(4).position(|w| w == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&got[..end]).to_ascii_lowercase();
            let len = head
                .lines()
                .find_map(|l| l.strip_prefix("content-length:"))
                .and_then(|v| v.trim().parse::<usize>().ok())
                .unwrap_or(0);
            if got.len() >= end + 4 + len {
                break;
            }
        }
        match s.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => got.extend_from_slice(&buf[..n]),
        }
    }
    let head = String::from_utf8_lossy(&got).into_owned();
    let mut parts = head.split(' ');
    (
        parts.next().unwrap_or_default().to_owned(),
        parts.next().unwrap_or_default().to_owned(),
    )
}

fn respond(s: &mut TcpStream, extra: &str, body: &str) {
    let _ = write!(
        s,
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
}

/// Fake server of side `side` (0 = oracle, 1 = karat). Its URL is returned.
fn server(side: usize, shared: Arc<Shared>) -> String {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    std::thread::spawn(move || {
        for s in l.incoming() {
            let Ok(mut s) = s else { continue };
            let shared = shared.clone();
            std::thread::spawn(move || {
                let (method, target) = read_request(&mut s);
                let n = {
                    let mut c = shared.counts.lock().unwrap();
                    c[side] += 1;
                    shared.cv.notify_all();
                    c[side]
                };
                let deadline = Instant::now() + shared.wait;
                let mut c = shared.counts.lock().unwrap();
                while c[1 - side] < n && Instant::now() < deadline {
                    let left = deadline.saturating_duration_since(Instant::now());
                    c = shared.cv.wait_timeout(c, left).unwrap().0;
                }
                let saw = c[1 - side] >= n;
                drop(c);
                shared.log.lock().unwrap()[side]
                    .push(format!("{method} {target} {}", if saw { '+' } else { '-' }));
                if target.starts_with("/api/method/login") {
                    respond(
                        &mut s,
                        &format!("Set-Cookie: sid=sid{side}x{n}; Path=/\r\n"),
                        r#"{"message":"Logged In"}"#,
                    );
                } else if target.starts_with("/api/method/logout") {
                    respond(&mut s, "", "{}");
                } else if side == 1 && shared.inject_b.is_some_and(|t| target.starts_with(t)) {
                    respond(&mut s, "", r#"{"message":"injected-difference"}"#);
                } else {
                    respond(&mut s, "", &format!(r#"{{"saw_other":{saw}}}"#));
                }
            });
        }
    });
    url
}

/// Local port that nobody listens on (a listener is opened and then closed).
fn closed_url() -> String {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    drop(l);
    url
}

const TWO_STEPS: &str = r#"
name: read/o4/dua_langkah
as: user_limited@example.com
steps:
  - name: one
    request: { method: GET, path: /api/method/satu }
    expect_same: [status, body]
  - name: two
    request: { method: GET, path: /api/method/dua }
    expect_same: [status, body]
"#;

const GUEST_ONE: &str = r#"
name: read/o4/guest
as: Guest
steps:
  - name: one
    request: { method: GET, path: /api/method/satu }
    expect_same: [status, body]
"#;

const RESET_ONE: &str = r#"
name: write/o4/reset
as: Guest
isolation: reset
steps:
  - name: one
    request: { method: GET, path: /api/method/satu }
    expect_same: [status]
"#;

fn opts(serial: bool) -> Options {
    let mut o = Options::from_env("1765180000");
    o.jobs = JobsProbe::Off;
    o.oracle_compose = None;
    o.db_diff = DbDiffPolicy::Off;
    o.karat_log = None;
    o.reset = None;
    o.encryption_key = Some("AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8=".into());
    // Without a window token (the live oracle guard M5-D18 h is active).
    o.inside_window = || false;
    o.serial_sides = serial;
    o
}

fn run(
    a: &str,
    b: &str,
    yaml: &str,
    rel: &str,
    o: Options,
    timeout: Duration,
) -> (ScenarioReport, SidesMode) {
    let cfg = Config {
        a: Target::new("oracle", a, "oracle.localhost").unwrap(),
        b: Target::new("karat", b, "karat.localhost").unwrap(),
        a_db: None,
        b_db: None,
        dump_dir: None,
        run_id: "1765180000".into(),
        timeout,
        self_check: false,
    };
    let l = Loaded {
        path: PathBuf::from(format!("scenarios/{rel}.yaml")),
        rel: rel.into(),
        scenario: serde_yaml_ng::from_str(yaml).unwrap(),
        generated: false,
    };
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let mut r = Runner::with_options(cfg, o);
        let mode = r.sides_mode();
        (r.run(&l).await, mode)
    })
}

fn pair(wait: Duration, inject_b: Option<&'static str>) -> (Arc<Shared>, String, String) {
    let shared = Arc::new(Shared {
        counts: Mutex::new([0, 0]),
        cv: Condvar::new(),
        log: Mutex::new([Vec::new(), Vec::new()]),
        wait,
        inject_b,
    });
    let a = server(0, shared.clone());
    let b = server(1, shared.clone());
    (shared, a, b)
}

fn statuses(r: &ScenarioReport) -> Vec<StepStatus> {
    r.steps.iter().map(|s| s.status).collect()
}

/// Log of one side without the `+`/`-` markers (request order).
fn order(log: &[String]) -> Vec<String> {
    log.iter()
        .map(|l| l.rsplit_once(' ').map_or(l.clone(), |(a, _)| a.to_owned()))
        .collect()
}

#[test]
fn concurrent_and_order_per_side_kept() {
    let expected = [
        "POST /api/method/login",
        "GET /api/method/satu",
        "GET /api/method/dua",
        "POST /api/method/logout",
    ];
    // O4: every request of side A waits for its pair on side B (and vice versa); all of them see each other.
    let (shared, a, b) = pair(Duration::from_secs(10), None);
    let (r, mode) = run(
        &a,
        &b,
        TWO_STEPS,
        "read/o4/dua_langkah",
        opts(false),
        Duration::from_secs(20),
    );
    assert_eq!(mode, SidesMode::Concurrent);
    assert!(r.setup_error.is_none(), "{:?}", r.setup_error);
    assert_eq!(statuses(&r), [StepStatus::Pass; 2], "{:#?}", r.steps);
    let log = shared.log.lock().unwrap().clone();
    for side in &log {
        assert_eq!(order(side), expected, "{log:?}");
        assert!(
            side.iter().all(|l| l.ends_with('+')),
            "not concurrent: {log:?}"
        );
    }

    // Sequential fallback path: side A is answered before side B is sent, so side A never sees side B and the step
    // bodies differ (`saw_other` false vs true); the order per side stays the same.
    let (shared, a, b) = pair(Duration::from_millis(300), None);
    let (r, mode) = run(
        &a,
        &b,
        TWO_STEPS,
        "read/o4/dua_langkah",
        opts(true),
        Duration::from_secs(20),
    );
    assert_eq!(mode, SidesMode::Serial);
    assert!(r.setup_error.is_none(), "{:?}", r.setup_error);
    assert_eq!(statuses(&r), [StepStatus::Fail; 2], "{:#?}", r.steps);
    let log = shared.log.lock().unwrap().clone();
    assert_eq!(order(&log[0]), expected);
    assert_eq!(order(&log[1]), expected);
    assert!(log[0].iter().all(|l| l.ends_with('-')), "{log:?}");
    assert!(log[1].iter().all(|l| l.ends_with('+')), "{log:?}");
}

#[test]
fn failure_of_one_side_does_not_hide_the_other() {
    // Both sides unreachable: O4 reports both, the sequential path only side A (side B is never sent).
    let (a, b) = (closed_url(), closed_url());
    let (r, _) = run(
        &a,
        &b,
        GUEST_ONE,
        "read/o4/guest",
        opts(false),
        Duration::from_secs(5),
    );
    assert_eq!(statuses(&r), [StepStatus::Fail]);
    let lines = &r.steps[0].lines;
    assert!(lines.iter().any(|l| l.starts_with("oracle: ")), "{lines:?}");
    assert!(lines.iter().any(|l| l.starts_with("karat: ")), "{lines:?}");
    let (r, _) = run(
        &a,
        &b,
        GUEST_ONE,
        "read/o4/guest",
        opts(true),
        Duration::from_secs(5),
    );
    let lines = &r.steps[0].lines;
    assert!(lines.iter().any(|l| l.starts_with("oracle: ")), "{lines:?}");
    assert!(!lines.iter().any(|l| l.starts_with("karat: ")), "{lines:?}");

    // Side A down, side B up: O4 still sends the side B requests (the order of side B does not depend on side A), the
    // step fails with the side A error.
    let (shared, _, b) = pair(Duration::from_millis(50), None);
    let (r, _) = run(
        &closed_url(),
        &b,
        GUEST_ONE,
        "read/o4/guest",
        opts(false),
        Duration::from_secs(5),
    );
    assert_eq!(statuses(&r), [StepStatus::Fail]);
    assert!(
        r.steps[0].lines[0].starts_with("oracle: "),
        "{:?}",
        r.steps[0].lines
    );
    assert_eq!(
        order(&shared.log.lock().unwrap()[1]),
        ["GET /api/method/satu"]
    );
}

/// Fake reset: records `reset-<what> <side>`, then fails for the sides in `fail`.
fn fake_reset(
    log: Arc<Mutex<Vec<String>>>,
    what: &'static str,
    fail: &'static [usize],
) -> karat_difftest::runner::FakeReset {
    Arc::new(move |i| {
        log.lock().unwrap().push(format!("reset-{what} {i}"));
        if fail.contains(&i) {
            Err(format!("{what} {i} broken"))
        } else {
            Ok(())
        }
    })
}

fn reset_setup(log: &Arc<Mutex<Vec<String>>>, fail: &'static [usize], a_db: &str) -> ResetSetup {
    let side = |db: &str| ResetSide {
        db: db.to_owned(),
        flush: CacheFlush::Fake(fake_reset(log.clone(), "cache", &[])),
        files: None,
        live_oracle: false,
    };
    ResetSetup {
        admin: ResetDb::Fake(fake_reset(log.clone(), "db", fail), Arc::new(|_, _| Ok(()))),
        pristine: "karat_m5s27_pristine".into(),
        sides: [Ok(side(a_db)), Ok(side("karat_m5s27"))],
    }
}

#[test]
fn o4_reset_errors_of_both_sides_and_fence_before_effects() {
    let (_, a, b) = pair(Duration::from_millis(50), None);
    // Both DB resets fail: O4 tries both and reports both; the sequential path stops at side A.
    let log = Arc::new(Mutex::new(Vec::new()));
    let mut o = opts(false);
    o.reset = Some(reset_setup(&log, &[0, 1], "karat_m5s27_oe"));
    let (r, _) = run(
        &a,
        &b,
        RESET_ONE,
        "write/o4/reset",
        o,
        Duration::from_secs(5),
    );
    let e = r.setup_error.unwrap_or_default();
    assert!(
        e.contains("reset oracle: db 0 broken") && e.contains("reset karat: db 1 broken"),
        "{e}"
    );
    assert!(r.steps.is_empty());
    let log2 = Arc::new(Mutex::new(Vec::new()));
    let mut o = opts(true);
    o.reset = Some(reset_setup(&log2, &[0, 1], "karat_m5s27_oe"));
    let (r, _) = run(
        &a,
        &b,
        RESET_ONE,
        "write/o4/reset",
        o,
        Duration::from_secs(5),
    );
    assert_eq!(r.setup_error.as_deref(), Some("reset oracle: db 0 broken"));
    assert_eq!(*log2.lock().unwrap(), ["reset-db 0"]);

    // Live oracle guard on side A (a DB without the `karat_` prefix, without a window token): no side is reset.
    let log3 = Arc::new(Mutex::new(Vec::new()));
    let mut o = opts(false);
    o.reset = Some(reset_setup(&log3, &[], "_3e181f3821d6dfc2"));
    let (r, _) = run(
        &a,
        &b,
        RESET_ONE,
        "write/o4/reset",
        o,
        Duration::from_secs(5),
    );
    let e = r.setup_error.unwrap_or_default();
    assert!(e.starts_with("reset oracle: NOT-RUN"), "{e}");
    assert!(
        log3.lock().unwrap().is_empty(),
        "{:?}",
        log3.lock().unwrap()
    );

    // Reset passes: both sides are reset (DB, then cache per side) before the first request.
    let log4 = Arc::new(Mutex::new(Vec::new()));
    let mut o = opts(false);
    o.reset = Some(reset_setup(&log4, &[], "karat_m5s27_oe"));
    let (r, _) = run(
        &a,
        &b,
        RESET_ONE,
        "write/o4/reset",
        o,
        Duration::from_secs(5),
    );
    assert!(r.setup_error.is_none(), "{:?}", r.setup_error);
    let log4 = log4.lock().unwrap().clone();
    for i in ["0", "1"] {
        let db = log4
            .iter()
            .position(|l| *l == format!("reset-db {i}"))
            .unwrap();
        let cache = log4
            .iter()
            .position(|l| *l == format!("reset-cache {i}"))
            .unwrap();
        assert!(db < cache, "{log4:?}");
    }
    assert_eq!(log4.len(), 4, "{log4:?}");
}

#[test]
fn injected_one_sided_difference_detected_under_o4() {
    let (_, a, b) = pair(Duration::from_secs(10), Some("/api/method/dua"));
    let (r, mode) = run(
        &a,
        &b,
        TWO_STEPS,
        "read/o4/dua_langkah",
        opts(false),
        Duration::from_secs(20),
    );
    assert_eq!(mode, SidesMode::Concurrent);
    assert_eq!(
        statuses(&r),
        [StepStatus::Pass, StepStatus::Fail],
        "{:#?}",
        r.steps
    );
    assert!(
        r.steps[1]
            .lines
            .iter()
            .any(|l| l.contains("injected-difference")),
        "{:?}",
        r.steps[1].lines
    );
}

#[test]
fn clap_style_env_flags() {
    for v in [
        None,
        Some(""),
        Some("0"),
        Some("false"),
        Some("No"),
        Some("off"),
    ] {
        assert!(!env_flag(v), "{v:?}");
    }
    for v in [Some("1"), Some("true"), Some("yes"), Some("ON")] {
        assert!(env_flag(v), "{v:?}");
    }
}

/// O4 regression (S3b, 15 Dec): `DIFFTEST_SERIAL_SIDES=1` is the fallback path that `scripts/difftest.sh` and
/// `scripts/ci.sh` use, so the `karat-difftest` binary must accept it. With clap's built-in `bool` parser, values
/// other than `true`/`false` are rejected (`invalid value '1' for '--serial-sides'`, code 2) before any run,
/// including the `--fence-check` in `scripts/difftest.sh`. The `--fence-check` path is used because it stops before
/// the oracle lock and any request (temporary `read/` scenario, empty child env).
#[test]
fn env_serial_sides_accepted_by_binary() {
    let root = std::env::temp_dir().join(format!(
        "karat-o4-env-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    std::fs::create_dir_all(root.join("read/o4")).unwrap();
    std::fs::write(
        root.join("read/o4/env_parse.yaml"),
        "name: read/o4/env_parse\nas: Administrator\nmilestone: M4\nsteps:\n  - name: ping\n    request:\n      \
         method: GET\n      path: /api/method/ping\n    expect_same: [status, body]\n",
    )
    .unwrap();
    let run = |env: Option<&str>, flag: bool| {
        let mut cmd = std::process::Command::new(env!("CARGO_BIN_EXE_karat-difftest"));
        cmd.env_clear().arg("--fence-check");
        if flag {
            cmd.arg("--serial-sides");
        }
        if let Some(v) = env {
            cmd.env("DIFFTEST_SERIAL_SIDES", v);
        }
        cmd.arg("--deviations")
            .arg(root.join("tidak-ada.md"))
            .arg(&root);
        cmd.output().unwrap()
    };
    let mut cases: Vec<(Option<&str>, bool)> =
        ["1", "0", "", "yes", "no", "true", "false", "ON", "off"]
            .into_iter()
            .map(|v| (Some(v), false))
            .collect();
    cases.extend([(None, false), (None, true), (Some("0"), true)]);
    for (env, flag) in cases {
        let out = run(env, flag);
        let stdout = String::from_utf8_lossy(&out.stdout);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            out.status.success() && stdout.contains("live oracle guard"),
            "DIFFTEST_SERIAL_SIDES={env:?} --serial-sides={flag}: {:?}\n{stdout}\n{stderr}",
            out.status.code()
        );
    }
    std::fs::remove_dir_all(&root).unwrap();
}
