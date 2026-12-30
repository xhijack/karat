//! Restore of site files (H3, docs/m4/plan.md stage S2, M4-D1) and the oracle lock rules for Rust callers
//! (M4-D21 a).
//!
//! The file snapshot `fixtures/files.tar` is made by `FORCE=1 scripts/snapshot.sh` from `sites/oracle.localhost` in
//! the fixture window (a deterministic tar, members `public/files/…` and `private/files/…`, without `.temp-*`) and
//! is paired with `fixtures/snapshot.sql.gz`: the `tabFile` rows of the snapshot refer to the files in it.
//! [`reset_files`] empties `public/files` and `private/files` of one site and then extracts that tar, the same as
//! `scripts/harness.sh: reset_oracle_files` and `reset_karat_files`. Without this, leftover files of scenarios make
//! `frappe/core/doctype/file/utils.py:generate_file_name` add a hash suffix (`path_exists` on
//! `frappe/utils/__init__.py:get_files_path`), so that `file_url` differs between runs and between sides
//! (docs/m4/files.md 5.5).
//!
//! The oracle side may only be restored in a restore window (M4-D4 a/d): the command is `docker compose -p
//! <project> exec -T -u frappe backend sh -c …` with the tar on stdin. The Karat side uses the local `tar`. Both
//! reject a directory that does not contain `site_config.json`, and every tar member is checked first (only regular
//! files and directories under `public/files` or `private/files`, without `..`).
//!
//! [`manifest`] gives the `sha256sum` list of the files in both directories (the format of
//! `fixtures/files-v4.sha256`, sorted by path, `.temp-*` ignored because `frappe/handler.py:upload_file` writes and
//! then deletes them, docs/m4/acceptance.md pitfall 3).
//!
//! **Live oracle guard** (docs/m5/plan.md M5-D18 h item 1, M5-D5 l): harness writes to the live oracle (DB reset
//!  `reset-db`, cache `FLUSHALL`, file reset) are only allowed inside the harness's own restore window
//!  ([`inside_oracle_window`]); outside a window [`guard_live_oracle`] rejects them with a `NOT-RUN` message before
//!  any command runs. A target counts as the live oracle when the compose project = [`LIVE_ORACLE_PROJECT`] or the
//!  DB name does not start with `karat_` (the oracle's site DB is made by `bench new-site` with a random name
//!  `_<hex>`; the DBs of Karat, pristine, and the OE are always `karat_…`, M5-D6). **Dirty marker** (M5-D5 k):
//!  [`oracle_dirty_path`] (`<lock>.dirty`) is written by `oracle_window_begin` and removed by `oracle_dirty_clear`
//!  in the last step of the window; while it exists, the shared lock is refused (`crate::guard::acquire_shared`).

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Bench `sites` directory in the oracle's `backend` container.
pub const ORACLE_SITES_DIR: &str = "/home/frappe/frappe-bench/sites";

/// Default oracle lock file (`scripts/harness.sh: ORACLE_LOCK`); `KARAT_ORACLE_LOCK` overrides it (tests).
pub const ORACLE_LOCK_DEFAULT: &str = "/tmp/karat-oracle.lock";

/// Time limit of one restore command (docker or local tar).
pub const FS_TIMEOUT: Duration = Duration::from_secs(120);

/// Site file directories that are restored (`get_files_path`, public and private).
pub const FILE_DIRS: [&str; 2] = ["public/files", "private/files"];

/// The side whose files are restored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FsSide {
    /// Local filesystem (Karat, `var/sites-…/<site>`).
    Local,
    /// `backend` container of the oracle's compose project (default `karat-oracle`); the site path inside the container
    /// (`ORACLE_SITES_DIR/<site>`). Only in a restore window.
    OracleCompose { project: String },
}

/// Result of [`reset_files`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FsReset {
    /// Number of regular files in `public/files` + `private/files` after the restore.
    pub files: usize,
    /// Tar members that were extracted (0 without a tar).
    pub members: usize,
}

/// Restore script of one site, run as `sh -c SCRIPT sh <site directory> <0|1 has tar>` on either side.
/// `find -mindepth 1 -delete` also deletes dot files (`.temp-*`). Output: the number of regular files afterwards.
const RESET_SCRIPT: &str = r#"set -eu
cd "$1"
[ -f site_config.json ] || { echo "not a site directory (no site_config.json): $1" >&2; exit 3; }
for d in public/files private/files; do
  mkdir -p "$d"
  find "$d" -mindepth 1 -delete
done
if [ "$2" = 1 ]; then
  tar -xf - --no-same-owner
fi
find public/files private/files -type d -user "$(id -u)" -exec chmod a+rwx {} +
find public/files private/files -type f | wc -l"#;

/// Manifest script: `sha256sum` of every regular file (without `.temp-*`), paths relative to the site directory,
/// sorted with `LC_ALL=C`.
const MANIFEST_SCRIPT: &str = r#"set -eu
cd "$1"
[ -f site_config.json ] || { echo "not a site directory (no site_config.json): $1" >&2; exit 3; }
find public/files private/files -type f ! -name '.temp-*' -print0 2>/dev/null | LC_ALL=C sort -z \
  | xargs -0 -r sha256sum"#;

/// Empty `public/files` and `private/files` in `site_dir` (the site directory, `<sites>/<site>`), then extract
/// `tar` (if any). `tar = None` only empties them (a snapshot without files, e.g. fixture v3). Afterwards the file
/// directories owned by the process are opened to `a+rwx` (the tar carries mode 755): in the OE (M5-D18) the
/// working directory belongs to the host, while the container's gunicorn runs as uid `frappe` and
/// `frappe/handler.py:upload_file` writes `public/files/.temp-*` there (M5 S9, `write/file/settings_reset`).
/// Directories owned by another uid are skipped.
///
/// Called by the runner for `isolation: reset` (`runner.rs: reset_side`, stage S3) after `dbdiff::reset_db`, with
/// `site_dir` = `--karat-sites/<karat-host>` for the Karat side and `ORACLE_SITES_DIR/<oracle-host>` for the
/// oracle.
///
/// The live oracle side ([`LIVE_ORACLE_PROJECT`]) outside its own window is rejected with `NOT-RUN` before `docker`
/// is called (M5-D18 h item 1).
pub fn reset_files(side: &FsSide, site_dir: &Path, tar: Option<&Path>) -> Result<FsReset, String> {
    reset_files_with("docker", side, site_dir, tar, inside_oracle_window())
}

/// Like [`reset_files`], with a `docker` program and window state that can be replaced (tests).
fn reset_files_with(
    docker: &str,
    side: &FsSide,
    site_dir: &Path,
    tar: Option<&Path>,
    inside_window: bool,
) -> Result<FsReset, String> {
    if let FsSide::OracleCompose { project } = side {
        live_oracle_guard(
            &LiveOracleTarget::Compose(project),
            "reset oracle files",
            inside_window,
        )?;
    }
    let members = match tar {
        Some(t) => check_tar(t)?,
        None => 0,
    };
    let has_tar = if tar.is_some() { "1" } else { "0" };
    let out = run_script(docker, side, site_dir, RESET_SCRIPT, &[has_tar], tar)?;
    let files = out
        .trim()
        .parse::<usize>()
        .map_err(|_| format!("file restore output is not a number: {:?}", out.trim()))?;
    Ok(FsReset { files, members })
}

/// List of `sha256  path` of the files in `public/files` and `private/files` of the site (without `.temp-*`), one
/// line per file, in the format of `sha256sum` and `fixtures/files-v4.sha256`.
pub fn manifest(side: &FsSide, site_dir: &Path) -> Result<String, String> {
    run_script("docker", side, site_dir, MANIFEST_SCRIPT, &[], None)
}

/// Valid tar members: regular files or directories, relative paths under `public/files` or `private/files`, without
/// `..` components. Returns the number of members.
pub fn check_tar(tar: &Path) -> Result<usize, String> {
    let out = run(
        Command::new("tar").arg("-tvf").arg(tar).env("LC_ALL", "C"),
        None,
    )
    .map_err(|e| format!("tar -tvf {}: {e}", tar.display()))?;
    let mut n = 0;
    for line in out.lines().filter(|l| !l.trim().is_empty()) {
        check_member_line(line)?;
        n += 1;
    }
    Ok(n)
}

/// One line of `tar -tvf` (`<mode> <owner>/<group> <size> <date> <time> <name>`).
fn check_member_line(line: &str) -> Result<(), String> {
    let kind = line.chars().next().unwrap_or('?');
    if kind != '-' && kind != 'd' {
        return Err(format!(
            "tar member is not a regular file/directory: {line}"
        ));
    }
    let name = after_fields(line, 5).ok_or_else(|| format!("unknown tar line: {line}"))?;
    check_member_name(name)
}

/// The rest of `line` after `n` space-separated columns (a member name may contain spaces).
fn after_fields(line: &str, n: usize) -> Option<&str> {
    let mut rest = line.trim_start();
    for _ in 0..n {
        let i = rest.find(char::is_whitespace)?;
        rest = rest[i..].trim_start();
    }
    (!rest.is_empty()).then_some(rest)
}

/// Name of a tar member: relative, without `..`, under one of [`FILE_DIRS`] (the parent directories
/// `public`/`private` themselves are allowed too).
pub fn check_member_name(name: &str) -> Result<(), String> {
    let n = name.strip_prefix("./").unwrap_or(name);
    let n = n.trim_end_matches('/');
    if n.is_empty() || n == "." {
        return Ok(());
    }
    if n.starts_with('/') || n.split('/').any(|c| c == ".." || c.is_empty()) {
        return Err(format!("invalid tar member name: {name:?}"));
    }
    let ok = matches!(n, "public" | "private")
        || FILE_DIRS
            .iter()
            .any(|d| n == *d || n.strip_prefix(d).is_some_and(|r| r.starts_with('/')));
    if ok {
        Ok(())
    } else {
        Err(format!(
            "tar member outside public/files and private/files: {name:?}"
        ))
    }
}

/// Run a restore/manifest script on side `side` with the arguments `site_dir` and then `args`; `stdin` = file
/// content.
fn run_script(
    docker: &str,
    side: &FsSide,
    site_dir: &Path,
    script: &str,
    args: &[&str],
    stdin: Option<&Path>,
) -> Result<String, String> {
    let dir = site_dir
        .to_str()
        .ok_or_else(|| format!("site path is not UTF-8: {}", site_dir.display()))?;
    let mut cmd = match side {
        FsSide::Local => {
            if !site_dir.join("site_config.json").is_file() {
                return Err(format!("not a site directory (no site_config.json): {dir}"));
            }
            let mut c = Command::new("sh");
            c.arg("-c").arg(script).arg("sh").arg(dir);
            c
        }
        FsSide::OracleCompose { project } => {
            if !site_dir.starts_with(ORACLE_SITES_DIR) {
                return Err(format!(
                    "oracle site path outside {ORACLE_SITES_DIR}: {dir}"
                ));
            }
            let mut c = Command::new(docker);
            c.args([
                "compose", "-p", project, "exec", "-T", "-u", "frappe", "backend",
            ])
            .arg("sh")
            .arg("-c")
            .arg(script)
            .arg("sh")
            .arg(dir);
            c
        }
    };
    cmd.args(args);
    run(&mut cmd, stdin)
}

/// Run `cmd` limited by [`FS_TIMEOUT`]; stdout when the status is 0.
fn run(cmd: &mut Command, stdin: Option<&Path>) -> Result<String, String> {
    let input = match stdin {
        Some(p) => {
            Stdio::from(std::fs::File::open(p).map_err(|e| format!("{}: {e}", p.display()))?)
        }
        None => Stdio::null(),
    };
    let mut child = cmd
        .stdin(input)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("{:?}: {e}", cmd.get_program()))?;
    // Readers of stdout/stderr on threads, so that a full pipe does not block the process.
    let mut out_pipe = child.stdout.take();
    let mut err_pipe = child.stderr.take();
    let out_t = std::thread::spawn(move || {
        let mut s = Vec::new();
        if let Some(p) = out_pipe.as_mut() {
            let _ = p.read_to_end(&mut s);
        }
        s
    });
    let err_t = std::thread::spawn(move || {
        let mut s = Vec::new();
        if let Some(p) = err_pipe.as_mut() {
            let _ = p.read_to_end(&mut s);
        }
        s
    });
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) if start.elapsed() >= FS_TIMEOUT => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("timed out after {} s", FS_TIMEOUT.as_secs()));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(e) => return Err(e.to_string()),
        }
    };
    let out = out_t.join().unwrap_or_default();
    let err = err_t.join().unwrap_or_default();
    if !status.success() {
        let msg: String = String::from_utf8_lossy(&err).chars().take(400).collect();
        return Err(format!("status {status}: {}", msg.trim()));
    }
    Ok(String::from_utf8_lossy(&out).into_owned())
}

/// Oracle lock file (`KARAT_ORACLE_LOCK` or [`ORACLE_LOCK_DEFAULT`]), the same as `scripts/harness.sh`.
pub fn oracle_lock_path() -> PathBuf {
    std::env::var_os("KARAT_ORACLE_LOCK")
        .filter(|v| !v.is_empty())
        .map_or_else(|| PathBuf::from(ORACLE_LOCK_DEFAULT), PathBuf::from)
}

/// True when this process carries the token of the active oracle window (`KARAT_ORACLE_WINDOW` equals `token=` in
/// `<lock>.window` and the process that holds it is alive), the same as `scripts/harness.sh: inside_oracle_window`.
/// When true, callers of `File::lock_shared` (M4-D21 a) do not take the shared lock, because their own window holds
/// the exclusive lock.
pub fn inside_oracle_window() -> bool {
    let Some(want) = std::env::var("KARAT_ORACLE_WINDOW")
        .ok()
        .filter(|v| !v.is_empty())
    else {
        return false;
    };
    let mut state = oracle_lock_path().into_os_string();
    state.push(".window");
    let Ok(text) = std::fs::read_to_string(PathBuf::from(state)) else {
        return false;
    };
    window_matches(&text, &want, |pid| {
        Path::new(&format!("/proc/{pid}")).exists()
    })
}

/// Compose project of the live oracle (`oracle/compose.yaml`, `scripts/harness.sh: compose`).
pub const LIVE_ORACLE_PROJECT: &str = "karat-oracle";

/// Name prefix of Karat's DBs (stage, gate, CI, pristine, and OE DBs; M5-D6). Any other DB on the MariaDB server
/// 3320 is taken to be the site DB of the live oracle.
pub const KARAT_DB_PREFIX: &str = "karat_";

/// A harness write target that may be the live oracle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LiveOracleTarget<'a> {
    /// DB name on the oracle's MariaDB server (`reset-db`, DB restore).
    Db(&'a str),
    /// `docker compose -p` project (`FLUSHALL` of `redis-cache`, file reset of `backend`).
    Compose(&'a str),
}

impl LiveOracleTarget<'_> {
    /// True when this target is the live oracle.
    pub fn is_live(&self) -> bool {
        match self {
            LiveOracleTarget::Db(db) => is_live_oracle_db(db),
            LiveOracleTarget::Compose(p) => p.trim().eq_ignore_ascii_case(LIVE_ORACLE_PROJECT),
        }
    }
}

/// True when `db` is not a Karat DB ([`KARAT_DB_PREFIX`]), so it is treated as the site DB of the live oracle
/// (a random `bench new-site` name, e.g. `_3e18…`). An empty name counts as live too (it may never be written).
pub fn is_live_oracle_db(db: &str) -> bool {
    !db.starts_with(KARAT_DB_PREFIX)
}

/// Live oracle guard (M5-D18 h item 1): `what` on `target` is only allowed inside its own window. The error
/// contains `NOT-RUN`; the caller must stop before running any command.
pub fn live_oracle_guard(
    target: &LiveOracleTarget<'_>,
    what: &str,
    inside_window: bool,
) -> Result<(), String> {
    if !target.is_live() || inside_window {
        return Ok(());
    }
    let t = match target {
        LiveOracleTarget::Db(db) => format!("live oracle DB `{db}`"),
        LiveOracleTarget::Compose(p) => format!("live oracle compose project `{p}`"),
    };
    Err(format!(
        "NOT-RUN: {what} against {t} outside the oracle window (M5-D18 h; only the gate agent inside \
         oracle_window_begin, token KARAT_ORACLE_WINDOW)"
    ))
}

/// [`live_oracle_guard`] with the window state of this process ([`inside_oracle_window`]).
pub fn guard_live_oracle(target: &LiveOracleTarget<'_>, what: &str) -> Result<(), String> {
    live_oracle_guard(target, what, inside_oracle_window())
}

/// Oracle dirty marker (`<lock>.dirty`, M5-D5 k), the same as `scripts/harness.sh: oracle_is_dirty`.
pub fn oracle_dirty_path() -> PathBuf {
    dirty_path_of(&oracle_lock_path())
}

/// `<lock>.dirty` for the lock file `lock`.
pub fn dirty_path_of(lock: &Path) -> PathBuf {
    let mut p = lock.as_os_str().to_owned();
    p.push(".dirty");
    PathBuf::from(p)
}

/// The content of `<lock>.window` matches the token `want`, and the pid that holds it is alive according to
/// `alive`.
fn window_matches(state: &str, want: &str, alive: impl Fn(&str) -> bool) -> bool {
    let get = |k: &str| {
        state
            .lines()
            .find_map(|l| l.strip_prefix(k).and_then(|r| r.strip_prefix('=')))
    };
    match (get("token"), get("pid")) {
        (Some(t), Some(pid)) => {
            t == want && !pid.is_empty() && pid.bytes().all(|b| b.is_ascii_digit()) && alive(pid)
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    #[test]
    fn tar_member_names() {
        for ok in [
            "public/files/a.txt",
            "./private/files/kt4/b.png",
            "public/",
            "./",
            "private/files/",
            "public/files/nama berspasi.txt",
        ] {
            assert!(check_member_name(ok).is_ok(), "{ok}");
        }
        for bad in [
            "/etc/passwd",
            "public/files/../../site_config.json",
            "site_config.json",
            "public/filesx/a",
            "private/backups/x.sql",
            "public//files/a",
        ] {
            assert!(check_member_name(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn verbose_tar_lines() {
        assert!(
            check_member_line("-rw-rw-r-- 0/0 5 1970-01-01 00:00 public/files/a b.txt").is_ok()
        );
        assert!(check_member_line("drwxr-xr-x 0/0 0 1970-01-01 00:00 private/files/").is_ok());
        let e =
            check_member_line("lrwxrwxrwx 0/0 0 1970-01-01 00:00 public/files/l -> /etc/passwd")
                .unwrap_err();
        assert!(e.contains("not a regular file"), "{e}");
        assert!(
            check_member_line("hrw-r--r-- 0/0 0 1970-01-01 00:00 public/files/h link to x")
                .is_err()
        );
    }

    #[test]
    fn window_token() {
        let st = "pid=123\ntoken=w1-2-3\nlabel=G1\nsince=x\n";
        assert!(window_matches(st, "w1-2-3", |p| p == "123"));
        assert!(!window_matches(st, "w1-2-4", |_| true));
        assert!(!window_matches(st, "w1-2-3", |_| false));
        assert!(!window_matches("token=w1-2-3\n", "w1-2-3", |_| true));
        assert!(!window_matches("pid=1;x\ntoken=a\n", "a", |_| true));
    }

    #[test]
    fn live_oracle_fence_targets() {
        let live = [
            LiveOracleTarget::Db("_3e181f3821d6dfc2"),
            LiveOracleTarget::Db(""),
            LiveOracleTarget::Db("oracle"),
            LiveOracleTarget::Compose("karat-oracle"),
            LiveOracleTarget::Compose(" KARAT-ORACLE "),
        ];
        for t in live {
            assert!(t.is_live(), "{t:?}");
            let e = live_oracle_guard(&t, "reset-db", false).unwrap_err();
            assert!(e.starts_with("NOT-RUN: reset-db"), "{e}");
            assert!(live_oracle_guard(&t, "reset-db", true).is_ok(), "{t:?}");
        }
        for t in [
            LiveOracleTarget::Db("karat_m5s02_oe"),
            LiveOracleTarget::Db("karat_difftest"),
            LiveOracleTarget::Db("karat_m5s02_s4t"),
            LiveOracleTarget::Compose("karat-m5-s02-oe"),
        ] {
            assert!(!t.is_live(), "{t:?}");
            assert!(live_oracle_guard(&t, "reset-db", false).is_ok(), "{t:?}");
        }
        assert_eq!(
            dirty_path_of(Path::new("/tmp/x.lock")),
            PathBuf::from("/tmp/x.lock.dirty")
        );
    }

    /// Local side: old content is removed, the tar is extracted, and the file directories are writable for another uid
    /// (OE, M5 S9) even though the tar carries mode 755.
    #[test]
    fn local_side_file_directory_is_open() {
        use std::os::unix::fs::PermissionsExt;
        let base = std::env::temp_dir().join(format!(
            "karat-fsrestore-lokal-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let src = base.join("src");
        std::fs::create_dir_all(src.join("public/files")).unwrap();
        std::fs::create_dir_all(src.join("private/files")).unwrap();
        std::fs::write(src.join("public/files/a.txt"), "a").unwrap();
        for d in ["public/files", "private/files"] {
            std::fs::set_permissions(src.join(d), std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let tar = base.join("files.tar");
        let ok = Command::new("tar")
            .arg("-cf")
            .arg(&tar)
            .arg("-C")
            .arg(&src)
            .args(["public/files", "private/files"])
            .status()
            .unwrap();
        assert!(ok.success());
        let site = base.join("site");
        std::fs::create_dir_all(site.join("public/files")).unwrap();
        std::fs::write(site.join("site_config.json"), "{}").unwrap();
        std::fs::write(site.join("public/files/sisa.txt"), "x").unwrap();
        let r = reset_files_with("docker", &FsSide::Local, &site, Some(&tar), false).unwrap();
        assert_eq!(r.files, 1);
        assert!(!site.join("public/files/sisa.txt").exists());
        assert!(site.join("public/files/a.txt").is_file());
        for d in ["public/files", "private/files"] {
            let mode = std::fs::metadata(site.join(d))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o777, "{d}: {mode:o}");
        }
        std::fs::remove_dir_all(&base).unwrap();
    }

    /// Oracle side through a fake `docker` program that runs `sh -c` locally: the argument layout
    /// `compose -p <project> exec -T -u frappe backend sh -c …` and the tar on stdin are tested without touching the
    /// oracle.
    #[test]
    fn oracle_side_through_fake_docker() {
        let base = std::env::temp_dir().join(format!(
            "karat-fsrestore-unit-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let bin = base.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let log = base.join("argv.txt");
        let docker = bin.join("docker");
        // Arguments 1-8 must be exact; the rest (`sh -c SCRIPT sh DIR …`) runs locally with DIR mapped to $ROOT.
        std::fs::write(
            &docker,
            format!(
                "#!/bin/sh\nprintf '%s\\n' \"$1 $2 $3 $4 $5 $6 $7 $8\" >>'{log}'\n\
                 [ \"$1 $2 $4 $5 $6 $7 $8\" = 'compose -p exec -T -u frappe backend' ] || exit 9\n\
                 shift 8\nscript=$3; dir=$5; shift 5\n\
                 exec sh -c \"$script\" sh '{root}'\"$dir\" \"$@\"\n",
                log = log.display(),
                root = base.join("root").display()
            ),
        )
        .unwrap();
        Command::new("chmod")
            .arg("+x")
            .arg(&docker)
            .status()
            .unwrap();
        let site = Path::new(ORACLE_SITES_DIR).join("oracle.localhost");
        let local = base.join("root").join(site.strip_prefix("/").unwrap());
        std::fs::create_dir_all(local.join("public/files")).unwrap();
        std::fs::write(local.join("site_config.json"), "{}").unwrap();
        std::fs::write(local.join("public/files/sisa.txt"), "x").unwrap();

        let side = FsSide::OracleCompose {
            project: "karat-oracle".into(),
        };
        // Without a window token: NOT-RUN, docker is never called (M5-D18 h item 1).
        let e = reset_files_with(docker.to_str().unwrap(), &side, &site, None, false).unwrap_err();
        assert!(e.contains("NOT-RUN"), "{e}");
        assert!(!log.exists(), "docker was called without a window");
        assert!(local.join("public/files/sisa.txt").exists());

        let r = reset_files_with(docker.to_str().unwrap(), &side, &site, None, true).unwrap();
        assert_eq!(
            r,
            FsReset {
                files: 0,
                members: 0
            }
        );
        assert!(!local.join("public/files/sisa.txt").exists());
        assert!(local.join("private/files").is_dir());
        let argv = std::fs::read_to_string(&log).unwrap();
        assert_eq!(
            argv.trim(),
            "compose -p karat-oracle exec -T -u frappe backend"
        );

        // A path outside ORACLE_SITES_DIR is rejected before docker is called.
        let e = reset_files_with(
            docker.to_str().unwrap(),
            &side,
            Path::new("/tmp/x"),
            None,
            true,
        )
        .unwrap_err();
        assert!(e.contains("outside"), "{e}");
        std::fs::remove_dir_all(&base).unwrap();
    }
}
