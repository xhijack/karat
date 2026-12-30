//! K-M5-8, K-M5-14 (M5-D21): the scope guard of the live oracle through the `karat-difftest` binary against a fake
//! oracle (a local TCP listener that counts connections and answers with fixed JSON). Without a window token, a run
//! that includes write/ (also a run without `--only`) exits 2 without a single connection; `--only read/` and a run
//! with a window token send requests; `--fence-check` exits without requests. The oracle lock and window files are
//! in a temporary directory (`KARAT_ORACLE_LOCK`), not `/tmp/karat-oracle.lock`, so these tests touch neither the
//! live oracle nor its lock.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

struct FakeOracle {
    url: String,
    hits: Arc<AtomicUsize>,
}

fn fake_oracle() -> FakeOracle {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    let hits = Arc::new(AtomicUsize::new(0));
    let h = hits.clone();
    std::thread::spawn(move || {
        for s in l.incoming() {
            let Ok(mut s) = s else { continue };
            h.fetch_add(1, Ordering::SeqCst);
            let (mut got, mut buf) = (Vec::new(), [0u8; 4096]);
            while !got.windows(4).any(|w| w == b"\r\n\r\n") {
                match s.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => got.extend_from_slice(&buf[..n]),
                }
            }
            let body = br#"{"message":"pong"}"#;
            let _ = write!(
                s,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = s.write_all(body);
        }
    });
    FakeOracle { url, hits }
}

fn scenario_root(dir: &Path) -> PathBuf {
    let root = dir.join("scenarios");
    for name in ["read/a", "write/x"] {
        let p = root.join(format!("{name}.yaml"));
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(
            &p,
            format!(
                "name: {name}\nsteps:\n  - name: ping\n    request: {{ method: GET, path: /api/method/ping }}\n    \
                 expect_same: [status, body]\n"
            ),
        )
        .unwrap();
    }
    root
}

fn run(dir: &Path, oracle: &FakeOracle, window: Option<&str>, args: &[&str]) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_karat-difftest"));
    for v in [
        "KARAT_ORACLE_WINDOW",
        "DIFFTEST_ORACLE_KIND",
        "DIFFTEST_ORACLE_DB",
        "DIFFTEST_ORACLE_REDIS",
        "DIFFTEST_ORACLE_FILES",
        "DIFFTEST_ORACLE_COMPOSE",
        "DIFFTEST_RESET",
        "DIFFTEST_RESTORE",
        "DIFFTEST_KARAT_LOG",
        "DIFFTEST_SUMMARY_OUT",
        "DIFFTEST_TIMING_OUT",
    ] {
        cmd.env_remove(v);
    }
    cmd.env("KARAT_ORACLE_LOCK", dir.join("oracle.lock"))
        .env("DIFFTEST_ORACLE_URL", &oracle.url)
        .env("DIFFTEST_ORACLE_JOBS", "off")
        .env("DIFFTEST_DBDIFF", "off");
    if let Some(token) = window {
        cmd.env("KARAT_ORACLE_WINDOW", token);
    }
    cmd.arg(dir.join("scenarios"))
        .args([
            "--deviations",
            "/nonexistent",
            "--timeout",
            "10",
            "--self-check",
        ])
        .args(args);
    cmd.output().unwrap()
}

fn text(o: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

#[test]
fn live_oracle_fence_without_token_rejects_write_without_request() {
    let dir = std::env::temp_dir().join(format!("karat-live-fence-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    scenario_root(&dir);
    let oracle = fake_oracle();

    // Run without `--only` (includes write/x): rejected before the lock and any request.
    let o = run(&dir, &oracle, None, &[]);
    let t = text(&o);
    assert_eq!(o.status.code(), Some(2), "{t}");
    assert!(t.contains("NOT-RUN: live oracle guard (M5-D21"), "{t}");
    assert!(t.contains("--only read/"), "{t}");
    assert!(t.contains("write/x"), "{t}");
    // `--only-exact write/x` and `--fence-check` are rejected too; still without a connection.
    let o = run(&dir, &oracle, None, &["--only-exact", "write/x"]);
    assert_eq!(o.status.code(), Some(2), "{}", text(&o));
    let o = run(&dir, &oracle, None, &["--fence-check"]);
    assert_eq!(o.status.code(), Some(2), "{}", text(&o));
    assert_eq!(oracle.hits.load(Ordering::SeqCst), 0, "a request was sent");

    // `--fence-check --only read/`: allowed, without requests.
    let o = run(&dir, &oracle, None, &["--fence-check", "--only", "read/"]);
    let t = text(&o);
    assert_eq!(o.status.code(), Some(0), "{t}");
    assert!(t.contains("allowed (only read/ and www/"), "{t}");
    assert_eq!(oracle.hits.load(Ordering::SeqCst), 0);

    // `--only read/`: runs against the (fake) oracle, both self-check phases send requests.
    let o = run(&dir, &oracle, None, &["--only", "read/"]);
    let t = text(&o);
    assert_eq!(o.status.code(), Some(0), "{t}");
    let after_read = oracle.hits.load(Ordering::SeqCst);
    assert!(after_read >= 2, "{after_read}: {t}");

    // Wrong window token (the holder pid does not match/no file): still rejected.
    let o = run(
        &dir,
        &oracle,
        Some("fake-token"),
        &["--only-exact", "write/x"],
    );
    assert_eq!(o.status.code(), Some(2), "{}", text(&o));
    assert_eq!(oracle.hits.load(Ordering::SeqCst), after_read);

    // Valid window token (`<lock>.window` with the pid of a live process): write/x runs.
    std::fs::write(
        dir.join("oracle.lock.window"),
        format!(
            "pid={}\ntoken=test-window\nlabel=test\n",
            std::process::id()
        ),
    )
    .unwrap();
    let o = run(
        &dir,
        &oracle,
        Some("test-window"),
        &["--only-exact", "write/x"],
    );
    let t = text(&o);
    assert_eq!(o.status.code(), Some(0), "{t}");
    assert!(oracle.hits.load(Ordering::SeqCst) > after_read, "{t}");

    std::fs::remove_dir_all(&dir).unwrap();
}
