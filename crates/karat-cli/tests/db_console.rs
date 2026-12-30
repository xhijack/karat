//! Tests of `karat db-console` (FR-CLI-13, DEV-51) through the binary.
//!
//! - `arguments_and_exit_code`, `rejected`, `interactive` (need `KARAT_TEST_SITES`): a real MariaDB client;
//!   `interactive` runs in a terminal made by `script(1)`.
//! - `signals_and_password`, `signals_are_forwarded`, `nohup_still_applies` (without a DB): a fake client in `PATH`, so
//!   that the password can be distinctive (on the test site the password equals the DB name). The password is only in
//!   the option file, not in argv, the environment, or the output, and the file is deleted.
//!
//! ```text
//! KARAT_TEST_SITES=$PWD/var/sites-karat_m6s08 cargo test -p karat-cli --test db_console
//! ```

#![allow(clippy::unwrap_used)]

mod m6s08_common;

use karat_cli::mariadb::{DbParams, run_sql};
use m6s08_common::{SITE, Work, output, test_site};
use serde_json::{Map, json};
use std::fs::Permissions;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

fn setup(tag: &str) -> Option<Work> {
    let (common, conf) = test_site()?;
    let work = Work::new(tag);
    work.write_common(&common);
    work.write_site(SITE, &conf);
    Some(work)
}

#[test]
fn arguments_and_exit_code() {
    let Some(w) = setup("dbc-argumen") else {
        return;
    };
    for (args, code, stdout, stderr) in [
        (
            &["db-console", "-N", "-B", "-e", "select 2"][..],
            0,
            "2\n",
            "",
        ),
        (
            &["mariadb", "-e", "select * form x"],
            1,
            "",
            "ERROR 1064 (42000)",
        ),
    ] {
        let o = w.karat(&[&["--site", SITE], args].concat());
        assert_eq!(
            (o.code, o.stdout.as_str()),
            (code, stdout),
            "{args:?}: {}",
            o.stderr
        );
        assert!(o.stderr.contains(stderr), "{args:?}: {}", o.stderr);
        assert!(w.tmp_empty(), "option file left behind");
    }
    // Without a query argument the query is read from stdin.
    let mut c = w
        .command(&["--site", SITE, "db-console", "-N", "-B"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    c.stdin
        .take()
        .unwrap()
        .write_all(b"select database();\n")
        .unwrap();
    let out = c.wait_with_output().unwrap();
    let db = karat_core::config::site_config(&w.sites(), Some(SITE)).unwrap();
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).trim(),
        db.db_name().unwrap()
    );
}

#[test]
fn rejected() {
    let Some(w) = setup("dbc-tolak") else {
        return;
    };
    let o = w.karat(&["--site", "tidak.ada", "db-console", "-e", "select 1"]);
    assert_eq!(o.code, 2, "{}", o.stderr);
    let o = output(
        w.command(&["--site", SITE, "db-console", "-e", "select 1"])
            .env("PATH", w.tmp()),
    );
    assert_eq!(o.code, 1);
    assert!(
        o.stderr
            .contains("mariadb not found in PATH! This is required to access the console."),
        "{}",
        o.stderr
    );
    let (_, mut conf) = test_site().unwrap();
    conf.insert("db_type".into(), "postgres".into());
    w.write_site("pg.localhost", &conf);
    let o = w.karat(&["--site", "pg.localhost", "db-console", "-e", "select 1"]);
    assert_eq!(o.code, 1);
    assert!(
        o.stderr.contains("db_type postgres is not supported"),
        "{}",
        o.stderr
    );
}

/// A `karat` that is killed on drop if the test fails halfway.
struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn wait_for<T>(what: &str, mut f: impl FnMut() -> Option<T>) -> T {
    let start = Instant::now();
    loop {
        if let Some(v) = f() {
            return v;
        }
        assert!(start.elapsed() < Duration::from_secs(60), "{what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn proc_file(pid: u32, name: &str) -> String {
    let raw = std::fs::read(format!("/proc/{pid}/{name}")).unwrap_or_default();
    String::from_utf8_lossy(&raw).replace('\0', " ")
}

fn alive(pid: u32) -> bool {
    let stat = proc_file(pid, "stat");
    stat.rsplit_once(") ")
        .is_some_and(|(_, s)| !s.starts_with(['Z', 'X']))
}

const PASSWORD: &str = "kt\"#pw'#s08";

/// `karat db-console` with a fake client that is already running.
struct Session {
    run: Running,
    /// The first line the client writes to `$KT_MARK`: its pid, then anything.
    marked: String,
    child: u32,
    // Deleted after the process has stopped.
    w: Work,
}

impl Session {
    /// `signals`: `env` arguments for the signal dispositions. A background shell passes on ignored signals, so every
    /// test sets them itself.
    fn start(tag: &str, client: &str, signals: &[&str]) -> Session {
        let w = Work::new(tag);
        let conf = json!({"db_name": "kt_s08_x", "db_password": PASSWORD, "db_host": "127.0.0.1", "db_port": 1});
        w.write_common(&Map::new());
        w.write_site(SITE, conf.as_object().unwrap());
        let bin = w.0.join("bin");
        std::fs::create_dir(&bin).unwrap();
        std::fs::write(bin.join("mariadb"), client).unwrap();
        std::fs::set_permissions(bin.join("mariadb"), Permissions::from_mode(0o755)).unwrap();
        let mark = w.0.join("mark");

        let karat = w.command(&["--site", SITE, "--verbose", "db-console", "-e", "select 1"]);
        let mut cmd = Command::new("env");
        cmd.args(signals)
            .arg(karat.get_program())
            .args(karat.get_args())
            .envs(karat.get_envs().filter_map(|(k, v)| Some((k, v?))))
            .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
            .env("KT_MARK", &mark)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(std::fs::File::create(w.0.join("stderr")).unwrap());
        let run = Running(cmd.spawn().unwrap());
        let marked = wait_for("the client did not start", || {
            std::fs::read_to_string(&mark).ok()
        });
        let child = marked.split_whitespace().next().unwrap().parse().unwrap();
        assert!(
            !w.tmp_empty(),
            "the option file exists while the client is alive"
        );
        Session {
            run,
            marked,
            child,
            w,
        }
    }

    fn pid(&self) -> u32 {
        self.run.0.id()
    }

    /// Exit code of `karat`; the client must be dead and its option file deleted.
    fn finish(&mut self, what: &str) -> Option<i32> {
        let status = wait_for("karat did not exit", || self.run.0.try_wait().unwrap());
        wait_for("the client is still alive", || {
            (!alive(self.child)).then_some(())
        });
        assert!(self.w.tmp_empty(), "option file left behind: {what}");
        status.code()
    }
}

fn kill(sig: &str, pid: u32) {
    let st = Command::new("kill")
        .args([format!("-{sig}"), pid.to_string()])
        .status()
        .unwrap();
    assert!(st.success());
}

const DEFAULTS: &str = "--default-signal=INT,TERM,HUP,QUIT";

/// Fake client: copies its option file, records `<pid> <argv>`, then becomes a `sleep` with the same pid.
const CLIENT: &str = r#"#!/bin/sh
for a in "$@"; do
  case "$a" in --defaults-file=*) cat "${a#--defaults-file=}" >"$KT_MARK.cnf" ;; esac
done
echo "$$ $*" >"$KT_MARK.new" && mv "$KT_MARK.new" "$KT_MARK"
exec sleep 60
"#;

#[test]
fn signals_and_password() {
    for (signal, code) in [("TERM", 143), ("HUP", 129), ("QUIT", 131)] {
        let mut s = Session::start(&format!("dbc-{signal}"), CLIENT, &[DEFAULTS]);
        let (_, argv) = s.marked.trim().split_once(' ').unwrap();
        assert!(argv.ends_with("kt_s08_x -e select 1"), "{argv}");
        let options = std::fs::read_to_string(s.w.0.join("mark.cnf")).unwrap();
        assert!(
            options.contains(r##"password="kt\"#pw'#s08""##),
            "{options}"
        );
        let environ = proc_file(s.child, "environ");
        let printed = std::fs::read_to_string(s.w.0.join("stderr")).unwrap();
        for text in [
            argv,
            &environ,
            &printed,
            &proc_file(s.pid(), "cmdline"),
            &proc_file(s.pid(), "environ"),
        ] {
            assert!(!text.is_empty() && !text.contains("pw'#s08"), "{text}");
        }
        let history = s.w.sites().join(SITE).join("logs/mariadb_console.log");
        assert!(environ.contains(&format!("MYSQL_HISTFILE={}", history.display())));

        // SIGINT belongs to the client: `karat` keeps waiting.
        kill("INT", s.pid());
        std::thread::sleep(Duration::from_millis(500));
        assert!(
            s.run.0.try_wait().unwrap().is_none() && alive(s.child),
            "SIGINT"
        );

        kill(signal, s.pid());
        assert_eq!(s.finish(signal), Some(code), "SIG{signal}");
    }
}

/// A client that cleans up when it receives a signal.
const TIDY: &str = r#"#!/bin/sh
trap 'echo ya >"$KT_MARK.sinyal"; exit 7' HUP QUIT TERM
echo "$$" >"$KT_MARK.new" && mv "$KT_MARK.new" "$KT_MARK"
n=0; while [ $n -lt 600 ]; do sleep 0.1; n=$((n + 1)); done
"#;

/// A client that refuses to stop.
const STUBBORN: &str = r#"#!/bin/sh
trap '' TERM
echo "$$" >"$KT_MARK.new" && mv "$KT_MARK.new" "$KT_MARK"
n=0; while [ $n -lt 600 ]; do sleep 0.1; n=$((n + 1)); done
"#;

/// The client receives the signal itself, not SIGKILL, so it has time to restore the terminal; its exit code is passed
/// on. SIGKILL is only for a client that does not exit.
#[test]
fn signals_are_forwarded() {
    for signal in ["TERM", "HUP", "QUIT"] {
        let mut s = Session::start(&format!("dbc-rapi-{signal}"), TIDY, &[DEFAULTS]);
        kill(signal, s.pid());
        assert_eq!(s.finish(signal), Some(7), "SIG{signal}");
        assert!(s.w.0.join("mark.sinyal").exists(), "SIG{signal}");
    }
    let mut s = Session::start("dbc-bandel", STUBBORN, &[DEFAULTS]);
    kill("TERM", s.pid());
    assert_eq!(s.finish("the client ignores SIGTERM"), Some(143));
}

/// A client that works until it is told to stop, like a long SQL import.
const IMPORT: &str = r#"#!/bin/sh
echo "$$" >"$KT_MARK.new" && mv "$KT_MARK.new" "$KT_MARK"
n=0; while [ ! -e "$KT_MARK.proceed" ] && [ $n -lt 600 ]; do sleep 0.1; n=$((n + 1)); done
echo ya >"$KT_MARK.done"
"#;

/// `nohup karat db-console < x.sql`: a signal already ignored at start stops neither `karat` nor the client.
#[test]
fn nohup_still_applies() {
    for ignored in ["HUP", "TERM", "QUIT"] {
        let ignore = format!("--ignore-signal={ignored}");
        let tag = format!("dbc-nohup-{ignored}");
        let mut s = Session::start(&tag, IMPORT, &[DEFAULTS, &ignore]);
        // A terminal that is closed sends SIGHUP to the whole process group.
        kill(ignored, s.pid());
        kill(ignored, s.child);
        std::thread::sleep(Duration::from_millis(500));
        assert!(
            s.run.0.try_wait().unwrap().is_none() && alive(s.child),
            "the ignored SIG{ignored} stopped db-console"
        );
        std::fs::write(s.w.0.join("mark.proceed"), "").unwrap();
        assert_eq!(s.finish(ignored), Some(0), "SIG{ignored}");
        assert!(s.w.0.join("mark.done").exists());
    }
}

/// In a terminal: the client's prompt appears, results through the default pager are shown, Ctrl-C cancels the running
/// query without ending the session, and the client's exit code is passed on.
#[test]
fn interactive() {
    let Some(w) = setup("dbc-tty") else {
        return;
    };
    if karat_cli::mariadb::which("script").is_none() {
        eprintln!("skipped: script(1) not found, the interactive db-console is not tested");
        return;
    }
    let conf = karat_core::config::site_config(&w.sites(), Some(SITE)).unwrap();
    let db = conf.db_name().unwrap().to_owned();
    let prompt = format!("MariaDB [{db}]> ");
    let screen_file = w.0.join("layar");
    for ctrl_c in [false, true] {
        let karat = w.command(&["--site", SITE, "db-console"]);
        let line: Vec<String> = std::iter::once(karat.get_program())
            .chain(karat.get_args())
            .map(|a| format!("'{}'", a.to_str().unwrap()))
            .collect();
        let mut cmd = Command::new("script");
        cmd.args(["-qefc", &line.join(" "), "/dev/null"])
            .envs(karat.get_envs().filter_map(|(k, v)| Some((k, v?))))
            .current_dir(&w.0)
            .env("SHELL", "/bin/sh")
            // With a `dumb` terminal, `less` stops at the first screen and swallows the next query as commands.
            .env("TERM", "xterm")
            .env("LESSSECURE", "1")
            .stdin(Stdio::piped())
            .stdout(std::fs::File::create(&screen_file).unwrap())
            .stderr(Stdio::null());
        let mut run = Running(cmd.spawn().unwrap());
        let mut keys = run.0.stdin.take().unwrap();
        let mut press = |text: &str| keys.write_all(text.as_bytes()).unwrap();
        // `text` has been shown and the client is ready for the next query.
        let shows = |text: &str| {
            wait_for(&format!("{text:?} did not appear"), || {
                let screen = std::fs::read(&screen_file).unwrap();
                let screen = String::from_utf8_lossy(&screen);
                let rest = &screen[screen.rfind(text)?..];
                rest.contains(&prompt).then_some(())
            });
        };

        shows("Type 'help;'");
        assert!(
            !w.tmp_empty(),
            "the option file exists while the client is alive"
        );
        // The result differs from the query text that the terminal echoes.
        press("select concat('kt', 41 + 1);\n");
        shows("kt42");
        if ctrl_c {
            press("select sleep(600);\n");
            let running = "select count(*) from information_schema.processlist where info like 'select sleep(600)%';\n";
            wait_for("the query is not running", || {
                let n = run_sql(&DbParams::for_site(&conf), Some(&db), running).unwrap();
                (n.trim() == "1").then_some(())
            });
            press("\u{3}");
            shows("Ctrl-C -- query killed");
            press("select concat('kt', 6 + 1);\n");
            shows("kt7");
        }
        press("exit\n");
        let status = wait_for("karat did not exit", || run.0.try_wait().unwrap());
        // Client 10.6 exits with 130 if it ever received a Ctrl-C, also without Karat.
        let expected: &[i32] = if ctrl_c { &[0, 130] } else { &[0] };
        assert!(expected.contains(&status.code().unwrap()), "{status}");
        assert!(w.tmp_empty(), "option file left behind");
    }
}
