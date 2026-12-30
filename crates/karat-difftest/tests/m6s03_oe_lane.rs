//! R0B-3 (M6 S3): `oracle: oe` scenarios through the `karat-difftest` binary against a fake oracle (a local TCP
//! listener that records request paths). Against a live oracle a run that includes them exits 2 without a single
//! connection, `--without-oe` takes them out of a full run, `--list-oe` lists them, and `DIFFTEST_SUMMARY_OUT`
//! records `ran` only for scenarios that really ran. The oracle lock is in a temporary directory, so the live
//! oracle is not touched.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::{Arc, Mutex};

/// Fake server: answers with fixed JSON and records the path of every request.
struct Fake {
    url: String,
    paths: Arc<Mutex<Vec<String>>>,
}

impl Fake {
    fn start() -> Fake {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", l.local_addr().unwrap());
        let paths = Arc::new(Mutex::new(Vec::new()));
        let log = paths.clone();
        std::thread::spawn(move || {
            for s in l.incoming() {
                let Ok(mut s) = s else { continue };
                let (mut got, mut buf) = (Vec::new(), [0u8; 4096]);
                while !got.windows(4).any(|w| w == b"\r\n\r\n") {
                    match s.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => got.extend_from_slice(&buf[..n]),
                    }
                }
                let head = String::from_utf8_lossy(&got);
                let path = head.split(' ').nth(1).unwrap_or("?").to_owned();
                log.lock().unwrap().push(path);
                let body = br#"{"message":"pong"}"#;
                let _ = write!(
                    s,
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = s.write_all(body);
            }
        });
        Fake { url, paths }
    }

    /// Paths received since the last call.
    fn take(&self) -> Vec<String> {
        std::mem::take(&mut *self.paths.lock().unwrap())
    }
}

struct Dir(PathBuf);

impl Dir {
    fn new(tag: &str) -> Dir {
        let d = std::env::temp_dir().join(format!("karat-oe-lane-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("scenarios")).unwrap();
        Dir(d)
    }

    fn scenario(&self, name: &str, head: &str) {
        let p = self.0.join("scenarios").join(format!("{name}.yaml"));
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(
            &p,
            format!(
                "name: {name}\n{head}steps:\n  - name: ping\n    request: {{ method: GET, path: \"/{name}\" }}\n    \
                 expect_same: [status, body]\n"
            ),
        )
        .unwrap();
    }

    fn root(&self) -> PathBuf {
        self.0.join("scenarios")
    }

    fn summary(&self) -> String {
        std::fs::read_to_string(self.0.join("summary.tsv")).unwrap_or_default()
    }

    /// Names in the `ran` lines of the summary.
    fn ran(&self) -> Vec<String> {
        self.summary()
            .lines()
            .filter_map(|l| l.strip_prefix("ran\t"))
            .map(str::to_owned)
            .collect()
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn cmd(dir: &Path) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_karat-difftest"));
    for (k, _) in std::env::vars() {
        if k.starts_with("DIFFTEST_") || k == "KARAT_ORACLE_WINDOW" {
            c.env_remove(k);
        }
    }
    c.env("KARAT_ORACLE_LOCK", dir.join("oracle.lock"))
        .env("DIFFTEST_ORACLE_JOBS", "off")
        .env("DIFFTEST_DBDIFF", "off")
        .env("DIFFTEST_SUMMARY_OUT", dir.join("summary.tsv"));
    c
}

/// Self-check against `oracle` as a live oracle (the default of `DIFFTEST_ORACLE_KIND`).
fn live(dir: &Dir, oracle: &Fake, args: &[&str]) -> Output {
    let _ = std::fs::remove_file(dir.0.join("summary.tsv"));
    cmd(&dir.0)
        .env("DIFFTEST_ORACLE_URL", &oracle.url)
        .arg(dir.root())
        .args(["--deviations", "/nonexistent", "--timeout", "10"])
        .arg("--self-check")
        .args(args)
        .output()
        .unwrap()
}

fn text(o: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

#[test]
fn live_oracle_rejects_oe_scenarios_and_ran_records_what_ran() {
    let dir = Dir::new("live");
    dir.scenario("read/a", "");
    dir.scenario("read/oe", "oracle: oe\n");
    dir.scenario("read/reset", "isolation: reset\n");
    let oracle = Fake::start();

    // Full and explicit selection: exit 2 with the scenario names, without a connection, without a summary.
    for args in [
        &["--only", "read/"][..],
        &["--only-exact", "read/oe"],
        &["--fence-check"],
        &[],
        // `--without-oe` does not remove an explicit request.
        &["--without-oe", "--only-exact", "read/oe"],
        &["--without-oe", "--only", "read/"],
        &["--without-oe", "--fence-check", "--only-exact", "read/oe"],
    ] {
        let o = live(&dir, &oracle, args);
        let t = text(&o);
        assert_eq!(o.status.code(), Some(2), "{args:?}: {t}");
        assert!(
            t.contains("1 scenarios marked `oracle: oe`") && t.contains("read/oe"),
            "{args:?}: {t}"
        );
        assert_eq!(oracle.take(), Vec::<String>::new(), "{args:?}");
        assert_eq!(dir.summary(), "", "{args:?}");
    }

    // Full run with `--without-oe`: marked scenarios are taken out and counted on one line. `read/reset` is selected
    // but never runs (reset is not configured), so the run fails and its name is not in `ran`.
    let o = live(&dir, &oracle, &["--without-oe"]);
    let t = text(&o);
    assert_eq!(o.status.code(), Some(1), "{t}");
    let marked: Vec<&str> = t.lines().filter(|l| l.starts_with("oracle: oe:")).collect();
    assert_eq!(
        marked,
        ["oracle: oe: 1 scenarios are run in the OE lane"],
        "{t}"
    );
    assert!(t.contains("NOT-RUN: isolation: reset"), "{t}");
    let paths = oracle.take();
    assert!(paths.contains(&"/read/a".to_owned()), "{paths:?}");
    assert!(
        !paths
            .iter()
            .any(|p| p.contains("oe") || p.contains("reset")),
        "{paths:?}"
    );
    assert_eq!(dir.ran(), ["read/a"], "{}", dir.summary());
    assert!(dir.summary().starts_with("ok\t0\n"), "{}", dir.summary());

    // Without marked scenarios the option still prints its count; `--repeat` does not duplicate `ran`.
    std::fs::remove_file(dir.root().join("read/oe.yaml")).unwrap();
    let o = live(
        &dir,
        &oracle,
        &["--without-oe", "--only-exact", "read/a", "--repeat", "2"],
    );
    let t = text(&o);
    assert_eq!(o.status.code(), Some(0), "{t}");
    assert!(
        t.contains("oracle: oe: 0 scenarios are run in the OE lane"),
        "{t}"
    );
    assert_eq!(dir.ran(), ["read/a"]);
}

/// A scenario that runs and then fails is still `ran` (verdict FAILED): side B answers differently.
#[test]
fn ran_contains_failed_scenarios() {
    let dir = Dir::new("failed");
    dir.scenario("read/a", "");
    let oracle = Fake::start();
    // Nobody listens on the Karat side: its step runs and fails.
    let dead = TcpListener::bind("127.0.0.1:0")
        .and_then(|l| l.local_addr())
        .unwrap();
    let o = cmd(&dir.0)
        .env("DIFFTEST_ORACLE_URL", &oracle.url)
        .env("DIFFTEST_KARAT_URL", format!("http://{dead}"))
        .arg(dir.root())
        .args(["--deviations", "/nonexistent", "--timeout", "5"])
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(1), "{}", text(&o));
    assert_eq!(dir.ran(), ["read/a"], "{}", dir.summary());
    assert!(
        dir.summary().contains("failed_gating\t1\n"),
        "{}",
        dir.summary()
    );
}

/// Against OE and in Karat vs Karat the marked scenarios run, and `--without-oe` is rejected before a connection.
#[test]
fn without_oe_rejected_outside_live_oracle() {
    let dir = Dir::new("oe");
    dir.scenario("read/oe", "oracle: oe\n");
    let files = dir.0.to_string_lossy().into_owned();
    let oe = |args: &[&str]| {
        cmd(&dir.0)
            .env("DIFFTEST_ORACLE_KIND", "oe")
            // Port of stage S3 (M6-D6); the run is rejected before any connection.
            .env("DIFFTEST_ORACLE_URL", "http://127.0.0.1:20703")
            .env("DIFFTEST_ORACLE_REDIS", "127.0.0.1:20803")
            .env("DIFFTEST_ORACLE_FILES", &files)
            .env(
                "DIFFTEST_ORACLE_DB",
                "mysql://u:x@127.0.0.1:1/karat_m6s03_oe",
            )
            .arg(dir.root())
            .args(["--deviations", "/nonexistent", "--self-check"])
            .args(args)
            .output()
            .unwrap()
    };
    let o = oe(&["--without-oe"]);
    assert_eq!(o.status.code(), Some(2), "{}", text(&o));
    assert!(
        text(&o).contains("--without-oe is only for the live oracle"),
        "{}",
        text(&o)
    );
    // Without that option the same selection is allowed (guard only, without a connection).
    let o = oe(&["--fence-check"]);
    assert_eq!(o.status.code(), Some(0), "{}", text(&o));
    assert!(text(&o).contains("1 scenarios selected"), "{}", text(&o));

    // Karat vs Karat (fake server): the marked scenario runs and is recorded.
    let karat = Fake::start();
    let run = |args: &[&str]| {
        cmd(&dir.0)
            .env("DIFFTEST_KARAT_URL", &karat.url)
            .arg(dir.root())
            .args(["--deviations", "/nonexistent", "--self-check"])
            .args(["--self-check-target", "karat"])
            .args(args)
            .output()
            .unwrap()
    };
    let o = run(&[]);
    assert_eq!(o.status.code(), Some(0), "{}", text(&o));
    assert_eq!(dir.ran(), ["read/oe"]);
    assert_eq!(run(&["--without-oe"]).status.code(), Some(2));
}

#[test]
fn list_oe_without_server() {
    let dir = Dir::new("list");
    dir.scenario("read/a", "");
    let list = |args: &[&str]| {
        cmd(&dir.0)
            .arg("--list-oe")
            .arg(dir.root())
            .args(args)
            .output()
            .unwrap()
    };
    // Empty is still valid.
    let o = list(&[]);
    assert_eq!(
        (o.status.code(), String::from_utf8_lossy(&o.stdout).as_ref()),
        (Some(0), "")
    );
    dir.scenario("write/server_script/b", "oracle: oe\n");
    dir.scenario("newsite/boot", "site: fresh\n");
    dir.scenario("write/server_script/a", "oracle: oe\n");
    let o = list(&[]);
    assert_eq!(o.status.code(), Some(0), "{}", text(&o));
    assert_eq!(
        String::from_utf8_lossy(&o.stdout),
        "newsite/boot\tfresh\nwrite/server_script/a\t-\nwrite/server_script/b\t-\n"
    );
    // Combined with a selection: rejected by clap, so that the list is never filtered silently.
    assert_eq!(list(&["--only", "write/"]).status.code(), Some(2));
    // Broken file: exit is not 0 and there is no partial list.
    std::fs::write(dir.root().join("read/rusak.yaml"), "name: [\n").unwrap();
    let o = list(&[]);
    assert_eq!(o.status.code(), Some(2), "{}", text(&o));
    assert!(o.stdout.is_empty(), "{}", text(&o));
    assert!(text(&o).contains("read/rusak.yaml"), "{}", text(&o));
    // A misspelled marker is a broken file too, not "without a marker".
    std::fs::remove_file(dir.root().join("read/rusak.yaml")).unwrap();
    dir.scenario("write/server_script/c", "oracle: OE\n");
    assert_eq!(list(&[]).status.code(), Some(2));
}

/// Karat vs Karat self-check against the fake server.
fn karat_vs_karat(dir: &Dir, karat: &Fake, args: &[&str]) -> Output {
    cmd(&dir.0)
        .env("DIFFTEST_KARAT_URL", &karat.url)
        .env("DIFFTEST_KARAT_DB", "mysql://u:x@127.0.0.1:1/karat_m6s03")
        .env_remove("DIFFTEST_RESET")
        .arg(dir.root())
        .args(["--deviations", "/nonexistent", "--self-check"])
        .args(["--self-check-target", "karat"])
        .args(args)
        .output()
        .unwrap()
}

/// `--site fresh` (M6-D11): rejected against the live oracle, without an explicit newsite snapshot, and when the
/// selection is not a fresh scenario; a run with the fixture rejects fresh scenarios. All of it before any
/// connection.
#[test]
fn fresh_site_rejected_before_connection() {
    let dir = Dir::new("fresh");
    dir.scenario("read/a", "");
    dir.scenario("newsite/boot", "site: fresh\n");
    let srv = Fake::start();
    let o = live(&dir, &srv, &["--site", "fresh", "--without-oe"]);
    assert_eq!(o.status.code(), Some(2), "{}", text(&o));
    assert!(text(&o).contains("only runs against OE"), "{}", text(&o));
    for (args, why) in [
        (&["--site", "fresh"][..], "requires DIFFTEST_RESET=all"),
        (
            &["--site", "fresh", "--only-exact", "read/a"],
            "no scenario with `site: fresh`",
        ),
        (
            &["--site", "fresh", "--only", "a", "--only", "newsite/"],
            "1 selected scenarios are not `site: fresh`: read/a",
        ),
        (
            &["--site", "fresh", "--property", "5"],
            "does not run the property test",
        ),
        (&[], "need a site made by `new-site`: newsite/boot"),
    ] {
        let o = karat_vs_karat(&dir, &srv, args);
        assert_eq!(o.status.code(), Some(2), "{args:?}: {}", text(&o));
        assert!(text(&o).contains(why), "{args:?}: {}", text(&o));
    }
    // The default pristine DB (fixture snapshot) is never used silently.
    let o = cmd(&dir.0)
        .env("DIFFTEST_KARAT_URL", &srv.url)
        .env("DIFFTEST_KARAT_DB", "mysql://u:x@127.0.0.1:1/karat_m6s03")
        .env("DIFFTEST_ADMIN_DB", "mysql://u:x@127.0.0.1:1/x")
        .env("DIFFTEST_RESET", "karat")
        .arg(dir.root())
        .args(["--deviations", "/nonexistent", "--self-check"])
        .args(["--self-check-target", "karat", "--site", "fresh"])
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(2), "{}", text(&o));
    assert!(
        text(&o).contains("requires DIFFTEST_PRISTINE_DB"),
        "{}",
        text(&o)
    );
    assert_eq!(srv.take(), Vec::<String>::new());
}

/// `--without-fresh`: a full run with the fixture outside the live oracle takes out the fresh scenarios, prints
/// their number, and does not record them as `ran`; an explicit selection, `--site fresh`, and the live oracle are
/// rejected before a connection.
#[test]
fn without_fresh_through_binary() {
    let dir = Dir::new("without-fresh");
    dir.scenario("read/a", "");
    dir.scenario("read/b", "oracle: oe\n");
    dir.scenario("newsite/boot", "site: fresh\n");
    let srv = Fake::start();
    let o = karat_vs_karat(&dir, &srv, &["--without-fresh"]);
    assert_eq!(o.status.code(), Some(0), "{}", text(&o));
    assert!(
        text(&o).contains("site: fresh: 1 scenarios are run in the newsite lane"),
        "{}",
        text(&o)
    );
    assert_eq!(dir.ran(), ["read/a", "read/b"]);
    let paths = srv.take();
    assert!(paths.iter().any(|p| p == "/read/b"), "{paths:?}");
    assert!(!paths.iter().any(|p| p.contains("newsite")), "{paths:?}");

    for (args, why) in [
        (
            &["--without-fresh", "--only-exact", "newsite/boot"][..],
            "--without-fresh does not exclude",
        ),
        (
            &["--without-fresh", "--site", "fresh"],
            "conflicts with --site fresh",
        ),
    ] {
        let o = karat_vs_karat(&dir, &srv, args);
        assert_eq!(o.status.code(), Some(2), "{args:?}: {}", text(&o));
        assert!(text(&o).contains(why), "{args:?}: {}", text(&o));
    }
    let o = live(&dir, &srv, &["--without-oe", "--without-fresh"]);
    assert_eq!(o.status.code(), Some(2), "{}", text(&o));
    assert!(
        text(&o).contains("--without-fresh is only for OE"),
        "{}",
        text(&o)
    );
    assert_eq!(srv.take(), Vec::<String>::new());
}

/// `${smtp_*}` without a sink: the scenario is not sent and the run fails; with a sink its values reach the
/// requests of both sides. `gen --check` rejects a literal sink in the scenario tree.
#[test]
fn smtp_sink_through_binary() {
    let dir = Dir::new("sink");
    dir.scenario("read/a", "vars: { p: \"${smtp_port}\" }\n");
    let y = dir.root().join("read/a.yaml");
    let body = std::fs::read_to_string(&y).unwrap().replace(
        "path: \"/read/a\"",
        "path: \"/read/a\", query: { h: \"${smtp_host}\", p: \"${smtp_port}\" }",
    );
    std::fs::write(&y, body).unwrap();
    let karat = Fake::start();
    let o = karat_vs_karat(&dir, &karat, &[]);
    assert_eq!(o.status.code(), Some(1), "{}", text(&o));
    assert!(
        text(&o).contains("requires the run's SMTP sink"),
        "{}",
        text(&o)
    );
    assert_eq!(karat.take(), Vec::<String>::new());
    let o = karat_vs_karat(
        &dir,
        &karat,
        &["--smtp-host", "127.0.0.1", "--smtp-port", "20461"],
    );
    assert_eq!(o.status.code(), Some(0), "{}", text(&o));
    let paths = karat.take();
    assert_eq!(paths.len(), 2, "{paths:?}");
    assert!(
        paths.iter().all(|p| p == "/read/a?h=127.0.0.1&p=20461"),
        "{paths:?}"
    );
    let o = karat_vs_karat(
        &dir,
        &karat,
        &["--smtp-host", "smtp.example.com", "--smtp-port", "20461"],
    );
    assert_eq!(o.status.code(), Some(2), "{}", text(&o));
    assert_eq!(karat.take(), Vec::<String>::new());

    let run_gen = || {
        cmd(&dir.0)
            .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
            .args(["gen", "--check", "--root"])
            .arg(dir.root())
            .output()
            .unwrap()
    };
    assert!(!text(&run_gen()).contains("is a literal"));
    let y = dir.root().join("read/b.yaml");
    std::fs::write(
        &y,
        "name: read/b\nsteps:\n  - name: x\n    request: { method: POST, path: /x, json: { smtp_port: \"20083\" } }\n    \
         expect_same: [status]\n",
    )
    .unwrap();
    let o = run_gen();
    assert_eq!(o.status.code(), Some(2), "{}", text(&o));
    assert!(
        text(&o).contains("smtp_port `20083` is a literal"),
        "{}",
        text(&o)
    );
}
