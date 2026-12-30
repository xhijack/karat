//! Oracle lock of `scripts/harness.sh` (M4-D21 a, docs/m4/plan.md stage S2): two-process tests. The exclusive
//! window lock (`oracle_window_begin`) blocks the shared lock (`oracle_lock_shared`) and vice versa; two shared
//! locks may be held concurrently; a command that carries the window token does not wait for its own window.
//!
//! Since M5 (docs/m5/plan.md M5-D5 k, M5-D18 h item 1): the dirty marker `<lock>.dirty`, written by
//! `oracle_window_begin` and removed only by `oracle_dirty_clear`, rejects shared locks even when the window holder
//! is dead, and `restore_oracle`/`reset_oracle_files`/`flush_oracle_cache` outside a window fail with `NOT-RUN`
//! without calling `docker`.
//!
//! Uses a temporary lock file (`KARAT_ORACLE_LOCK`), not `/tmp/karat-oracle.lock`, so it is safe to run while
//! another agent holds the real oracle lock. Needs `bash`, `flock`, and `setsid` (util-linux).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

struct Env {
    dir: PathBuf,
    lock: PathBuf,
}

impl Env {
    fn new(tag: &str) -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "karat-oracle-lock-{tag}-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let lock = dir.join("oracle.lock");
        Env { dir, lock }
    }

    fn cmd(&self, script: &str) -> Command {
        let mut c = Command::new("bash");
        c.arg("-c")
            .arg(format!("set -u; source scripts/harness.sh; {script}"))
            .current_dir(repo_root())
            .env("KARAT_ORACLE_LOCK", &self.lock)
            .env_remove("KARAT_ORACLE_WINDOW")
            .env_remove("ORACLE_LOCK_WAIT")
            .env_remove("ORACLE_WINDOW_WAIT");
        c
    }

    fn run(&self, script: &str) -> Output {
        self.cmd(script).output().unwrap()
    }

    /// Background process that holds the shared lock until the `release` file is removed; waits until the lock is
    /// obtained.
    fn hold_shared(&self, name: &str) -> (Child, PathBuf) {
        let ready = self.dir.join(format!("{name}.ready"));
        let hold = self.dir.join(format!("{name}.hold"));
        std::fs::write(&hold, "").unwrap();
        let child = self
            .cmd(&format!(
                "ORACLE_LOCK_WAIT=0 oracle_lock_shared || exit 7; : > '{}'; \
                 while [ -e '{}' ]; do sleep 0.05; done",
                ready.display(),
                hold.display()
            ))
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        wait_for(|| ready.exists(), "shared lock holder ready");
        (child, hold)
    }

    fn dirty(&self) -> PathBuf {
        let mut p = self.lock.as_os_str().to_owned();
        p.push(".dirty");
        PathBuf::from(p)
    }

    fn token(&self) -> String {
        let out = self.run("oracle_window_token");
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        // Close a leftover window (setsid holder) before the directory is removed.
        let t = self.token();
        if !t.is_empty() {
            let _ = self
                .cmd("oracle_window_end")
                .env("KARAT_ORACLE_WINDOW", &t)
                .output();
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn wait_for(mut f: impl FnMut() -> bool, what: &str) {
    let start = Instant::now();
    while !f() {
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "did not happen: {what}"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

#[test]
fn window_blocks_shared_lock() {
    let env = Env::new("excl");
    // Process 1 opens a window; its holder lives on after the opening shell exits.
    let open = env.run("oracle_window_begin test-excl");
    assert!(open.status.success(), "{}", stderr(&open));
    let token = env.token();
    assert!(token.starts_with('w'), "token: {token:?}");
    assert_eq!(
        String::from_utf8(open.stdout).unwrap().trim(),
        format!("export KARAT_ORACLE_WINDOW={token}")
    );

    // Process 2 without a token: fails fast, or fails after the wait limit.
    let fast = env.run("ORACLE_LOCK_WAIT=0 oracle_lock_shared");
    assert_eq!(fast.status.code(), Some(1));
    assert!(
        stderr(&fast).contains("oracle window active"),
        "{}",
        stderr(&fast)
    );
    assert!(stderr(&fast).contains("test-excl"), "{}", stderr(&fast));
    let t0 = Instant::now();
    let slow = env.run("ORACLE_LOCK_WAIT=1 oracle_lock_shared");
    assert_eq!(slow.status.code(), Some(1));
    assert!(t0.elapsed() >= Duration::from_millis(900));
    assert!(
        stderr(&slow).contains("not acquired within 1 seconds"),
        "{}",
        stderr(&slow)
    );

    // Process 3 with the window token: does not wait for itself; a second window inside it is a no-op.
    let inside = env
        .cmd("ORACLE_LOCK_WAIT=0 oracle_lock_shared && oracle_window_begin again && inside_oracle_window")
        .env("KARAT_ORACLE_WINDOW", &token)
        .output()
        .unwrap();
    assert!(inside.status.success(), "{}", stderr(&inside));
    assert!(stderr(&inside).contains("the oracle shared lock is not taken"));

    // M5-D5 k: the dirty marker is written when the window opens; removing it needs the window token.
    let dirty = env.dirty();
    let text = std::fs::read_to_string(&dirty).unwrap();
    assert!(text.contains("label=test-excl\n"), "{text}");
    assert!(text.contains(&format!("token={token}\n")), "{text}");
    let clear = env.run("oracle_dirty_clear");
    assert_eq!(clear.status.code(), Some(1));
    assert!(stderr(&clear).contains("NOT-RUN"), "{}", stderr(&clear));
    assert!(dirty.exists());

    // A wrong token must not close the window.
    let wrong = env
        .cmd("oracle_window_end")
        .env("KARAT_ORACLE_WINDOW", "w-fake")
        .output()
        .unwrap();
    assert_eq!(wrong.status.code(), Some(1));
    assert_eq!(env.token(), token);

    // The final step of the window passes: the marker is removed, then the window closes; the shared lock is available
    // at once.
    let close = env
        .cmd("oracle_dirty_clear && oracle_window_end")
        .env("KARAT_ORACLE_WINDOW", &token)
        .output()
        .unwrap();
    assert!(close.status.success(), "{}", stderr(&close));
    assert!(!stderr(&close).contains("WARNING"), "{}", stderr(&close));
    assert!(!dirty.exists());
    assert_eq!(env.token(), "");
    let after = env.run("ORACLE_LOCK_WAIT=0 oracle_lock_shared && ! inside_oracle_window");
    assert!(after.status.success(), "{}", stderr(&after));
}

/// M5-D5 k: a window closed without `oracle_dirty_clear` leaves the marker; shared locks (with or without
/// waiting) are rejected until the next window completes the restore.
#[test]
fn dirty_marker_rejects_shared_lock() {
    let env = Env::new("dirty");
    let open = env.run("oracle_window_begin test-dirty");
    assert!(open.status.success(), "{}", stderr(&open));
    let token = env.token();
    let close = env
        .cmd("oracle_window_end")
        .env("KARAT_ORACLE_WINDOW", &token)
        .output()
        .unwrap();
    assert!(close.status.success(), "{}", stderr(&close));
    assert!(
        stderr(&close).contains("WARNING: window closed with dirty marker"),
        "{}",
        stderr(&close)
    );
    assert!(env.dirty().exists());
    for wait in ["0", "2"] {
        let t0 = Instant::now();
        let o = env.run(&format!("ORACLE_LOCK_WAIT={wait} oracle_lock_shared"));
        assert_eq!(o.status.code(), Some(1), "wait {wait}: {}", stderr(&o));
        assert!(stderr(&o).contains("oracle is dirty"), "{}", stderr(&o));
        assert!(stderr(&o).contains("'test-dirty'"), "{}", stderr(&o));
        assert!(
            t0.elapsed() < Duration::from_secs(2),
            "a dirty marker must fail without waiting"
        );
    }
    // A rejected shared lock is not left behind: the next window opens at once and notes the old marker.
    let open = env.run("ORACLE_WINDOW_WAIT=1 oracle_window_begin test-recover");
    assert!(open.status.success(), "{}", stderr(&open));
    assert!(
        stderr(&open).contains("still exists; start from the restore step"),
        "{}",
        stderr(&open)
    );
    let text = std::fs::read_to_string(env.dirty()).unwrap();
    assert!(text.contains("label=test-recover\n"), "{text}");
    assert!(text.contains("prev=test-dirty\n"), "{text}");
    let token = env.token();
    let done = env
        .cmd("oracle_dirty_clear && oracle_window_end")
        .env("KARAT_ORACLE_WINDOW", &token)
        .output()
        .unwrap();
    assert!(done.status.success(), "{}", stderr(&done));
    assert!(!env.dirty().exists());
    let after = env.run("ORACLE_LOCK_WAIT=0 oracle_lock_shared");
    assert!(after.status.success(), "{}", stderr(&after));
}

/// M5-D18 h item 1: without a window token, the oracle restore, file reset, and FLUSHALL fail with `NOT-RUN`
/// before `docker` is called (a fake `docker` program in PATH records every call).
#[test]
fn live_oracle_fence_without_token() {
    let env = Env::new("guard");
    let bin = env.dir.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let calls = env.dir.join("docker-calls");
    let docker = bin.join("docker");
    std::fs::write(
        &docker,
        format!(
            "#!/bin/sh\nprintf '%s\\n' \"$*\" >>'{}'\nexit 0\n",
            calls.display()
        ),
    )
    .unwrap();
    assert!(
        Command::new("chmod")
            .arg("+x")
            .arg(&docker)
            .status()
            .unwrap()
            .success()
    );
    let path = format!(
        "{}:{}",
        bin.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    for f in ["restore_oracle", "reset_oracle_files", "flush_oracle_cache"] {
        // A false token and no token: both rejected.
        for token in [None, Some("w-fake")] {
            let mut c = env.cmd(&format!("{f}; echo rc=$?"));
            c.env("PATH", &path);
            if let Some(t) = token {
                c.env("KARAT_ORACLE_WINDOW", t);
            }
            let o = c.output().unwrap();
            let out = String::from_utf8_lossy(&o.stdout).into_owned();
            assert!(out.contains("rc=1"), "{f} {token:?}: {out} {}", stderr(&o));
            assert!(stderr(&o).contains("NOT-RUN"), "{f}: {}", stderr(&o));
        }
    }
    assert!(
        !calls.exists(),
        "docker was called without a window: {}",
        std::fs::read_to_string(&calls).unwrap_or_default()
    );
    // Inside its own window the guard is open: flush_oracle_cache reaches the (fake) docker.
    let open = env.run("oracle_window_begin test-guard");
    assert!(open.status.success(), "{}", stderr(&open));
    let token = env.token();
    let o = env
        .cmd("flush_oracle_cache && oracle_dirty_clear && oracle_window_end")
        .env("PATH", &path)
        .env("KARAT_ORACLE_WINDOW", &token)
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", stderr(&o));
    let log = std::fs::read_to_string(&calls).unwrap();
    assert!(
        log.contains("exec -T redis-cache redis-cli FLUSHALL"),
        "{log}"
    );
}

#[test]
fn shared_lock_blocks_window() {
    let env = Env::new("shared");
    // Two concurrent shared holders.
    let (mut a, hold_a) = env.hold_shared("a");
    let (mut b, hold_b) = env.hold_shared("b");

    // The window waits until all shared locks are released; with a limit of 1 second it fails.
    let t0 = Instant::now();
    let fail = env.run("ORACLE_WINDOW_WAIT=1 oracle_window_begin test-shared");
    assert_eq!(fail.status.code(), Some(1), "{}", stderr(&fail));
    assert!(t0.elapsed() >= Duration::from_millis(900));
    assert!(stderr(&fail).contains("still held"), "{}", stderr(&fail));
    assert_eq!(env.token(), "");

    // One holder releases: still blocked by the second holder.
    std::fs::remove_file(&hold_a).unwrap();
    assert!(a.wait().unwrap().success());
    let fail = env.run("ORACLE_WINDOW_WAIT=1 oracle_window_begin test-shared");
    assert_eq!(fail.status.code(), Some(1));

    // A waiting window gets the lock as soon as the last holder releases.
    let waiting = env
        .cmd("ORACLE_WINDOW_WAIT=20 oracle_window_begin test-shared")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(
        env.token(),
        "",
        "the window must not open while the shared lock is held"
    );
    std::fs::remove_file(&hold_b).unwrap();
    assert!(b.wait().unwrap().success());
    let out = waiting.wait_with_output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    let token = env.token();
    assert!(!token.is_empty());

    // While the window is open, new shared locks are rejected.
    let fast = env.run("ORACLE_LOCK_WAIT=0 oracle_lock_shared");
    assert_eq!(fast.status.code(), Some(1));
    let close = env
        .cmd("oracle_dirty_clear && oracle_window_end")
        .env("KARAT_ORACLE_WINDOW", &token)
        .output()
        .unwrap();
    assert!(close.status.success(), "{}", stderr(&close));
}

#[test]
fn window_holder_has_limited_lifetime() {
    let env = Env::new("max");
    let open = env.run("ORACLE_WINDOW_MAX=1 oracle_window_begin test-max");
    assert!(open.status.success(), "{}", stderr(&open));
    // The holder exits by itself after the maximum age (a guard for a gate agent that dies without oracle_window_end).
    wait_for(
        || env.token().is_empty(),
        "the window holder exits by itself",
    );
    // The exclusive lock is released, but the dirty marker stays (M5-D5 k): shared locks are rejected, not "available
    // again".
    let o = env.run("ORACLE_LOCK_WAIT=0 oracle_lock_shared");
    assert_eq!(o.status.code(), Some(1), "{}", stderr(&o));
    assert!(stderr(&o).contains("oracle is dirty"), "{}", stderr(&o));
    assert!(env.dirty().exists());
}
