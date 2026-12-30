//! `fs_check` (H2, docs/m4/plan.md stage S3): the state of files in the site directories of both sides after a
//! step.
//!
//! An upload through `frappe/handler.py:upload_file` writes a file to `sites/<site>/{public,private}/files`
//! (`frappe/core/doctype/file/file.py:File.save_file_on_filesystem`), and deleting the File removes it after commit
//! (`file.py:File.on_trash`, `_delete_file_on_disk`). Those effects are not visible in the response or the DB, so
//! the step compares the state of the file: whether it exists and the `sha256` of its content.
//!
//! The oracle side is read through `docker compose -p <project> exec -T backend sh -c …` (read only: `test -f` and
//! `sha256sum`), the Karat side from the local site directory (`DIFFTEST_KARAT_SITES/<site>`, local `sha256sum`).
//! The path comes from the scenario (usually a file name from `capture`) and is always relative to the site
//! directory, under `public/files` or `private/files`.

use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Site file directories that may be checked.
pub const FILE_ROOTS: [&str; 2] = ["public/files/", "private/files/"];

/// Output marker of the script for a file that does not exist.
const ABSENT: &str = "ABSENT";

/// Time limit of one local read.
const LOCAL_TIMEOUT: Duration = Duration::from_secs(15);

/// Fake reader for runner tests: `(side, relative path) -> sha256 or None`.
pub type FakeFs = Arc<dyn Fn(usize, &str) -> Result<Option<String>, String> + Send + Sync>;

/// File source of one side.
#[derive(Clone)]
pub enum FsSource {
    /// Local site directory (Karat).
    Local {
        site_dir: PathBuf,
    },
    /// Site directory in the `backend` container of the oracle's compose project
    /// (`crate::fsrestore::ORACLE_SITES_DIR/<host>`).
    OracleCompose {
        project: String,
        site_dir: String,
    },
    Fake(FakeFs),
}

impl std::fmt::Debug for FsSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FsSource::Local { site_dir } => write!(f, "Local({})", site_dir.display()),
            FsSource::OracleCompose { project, site_dir } => {
                write!(f, "OracleCompose({project}:{site_dir})")
            }
            FsSource::Fake(_) => f.write_str("Fake"),
        }
    }
}

/// Valid `fs_check` path: relative, under [`FILE_ROOTS`], without `.`/`..`, without single quotes (it is used in a
/// shell script), without control characters. Checked by `--check` (before render) and the runner (after render).
pub fn check_rel_path(rel: &str) -> Result<(), String> {
    if !FILE_ROOTS.iter().any(|r| rel.starts_with(r)) || FILE_ROOTS.contains(&rel) {
        return Err("path must be under public/files/ or private/files/".to_owned());
    }
    if rel.contains('\'') || rel.chars().any(char::is_control) {
        return Err("path contains a single quote or a control character".to_owned());
    }
    // `Path::components` drops a `.` in the middle of a path, so the segments are checked here.
    let bad = rel.split('/').any(|seg| matches!(seg, "" | "." | ".."))
        || Path::new(rel)
            .components()
            .any(|c| !matches!(c, Component::Normal(_)));
    if bad {
        return Err("path must not contain `.`, `..`, or an empty segment".to_owned());
    }
    Ok(())
}

/// `sha256` of the file `rel` on side `side` (the index is only for the fake source), or `None` when it does not
/// exist.
pub async fn read_state(src: &FsSource, side: usize, rel: &str) -> Result<Option<String>, String> {
    check_rel_path(rel)?;
    match src {
        FsSource::Fake(f) => f(side, rel),
        FsSource::OracleCompose { project, site_dir } => {
            let script = state_script(site_dir, rel)?;
            let out = crate::oracle_jobs::docker_exec(project, "backend", &script).await?;
            parse_state(&out)
        }
        FsSource::Local { site_dir } => {
            let script = state_script(&site_dir.to_string_lossy(), rel)?;
            let out = tokio::task::spawn_blocking(move || run_local(&script))
                .await
                .map_err(|e| format!("fs_check: {e}"))??;
            parse_state(&out)
        }
    }
}

/// Script that reads one file: `sha256sum` or the marker for a missing file. The site directory must contain
/// `site_config.json`.
fn state_script(site_dir: &str, rel: &str) -> Result<String, String> {
    if site_dir.contains('\'') {
        return Err(format!("invalid site directory: {site_dir}"));
    }
    Ok(format!(
        "set -eu; cd '{site_dir}'; [ -f site_config.json ] || {{ echo 'not a site directory: {site_dir}' >&2; exit 3; }}; \
         if [ -f '{rel}' ]; then sha256sum '{rel}'; elif [ -e '{rel}' ]; then echo 'not a regular file' >&2; exit 4; \
         else echo {ABSENT}; fi"
    ))
}

fn run_local(script: &str) -> Result<String, String> {
    use std::process::{Command, Stdio};
    let mut child = Command::new("sh")
        .args(["-c", script])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("sh: {e}"))?;
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if start.elapsed() >= LOCAL_TIMEOUT => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("sh: timed out after {} s", LOCAL_TIMEOUT.as_secs()));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(10)),
            Err(e) => return Err(format!("sh: {e}")),
        }
    }
    let out = child.wait_with_output().map_err(|e| format!("sh: {e}"))?;
    if !out.status.success() {
        let err: String = String::from_utf8_lossy(&out.stderr)
            .chars()
            .take(300)
            .collect();
        return Err(format!("status {}: {}", out.status, err.trim()));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Script output: `<sha256>  <path>` or [`ABSENT`].
fn parse_state(out: &str) -> Result<Option<String>, String> {
    let line = out.trim();
    if line == ABSENT {
        return Ok(None);
    }
    let hash = line.split_whitespace().next().unwrap_or_default();
    if hash.len() == 64 && hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        Ok(Some(hash.to_owned()))
    } else {
        Err(format!("unknown sha256sum output: {line:?}"))
    }
}

/// Summary of the state for the report.
pub fn describe(s: &Option<String>) -> String {
    match s {
        Some(h) => format!("sha256 {h}"),
        None => "absent".to_owned(),
    }
}

/// Compare the state of both sides with the expectation of the entry (`path` = the scenario path before render, for
/// the report). Without `sha256`/`absent`, the file must exist on both sides with the same content.
pub fn compare(
    path: &str,
    want_sha: Option<&str>,
    absent: bool,
    states: [&Option<String>; 2],
    labels: [&str; 2],
) -> Vec<String> {
    let mut lines = Vec::new();
    if states[0] != states[1] {
        lines.push(format!(
            "fs[{path}]: {}={} {}={}",
            labels[0],
            describe(states[0]),
            labels[1],
            describe(states[1])
        ));
    }
    for (label, st) in labels.iter().zip(states) {
        let ok = match (absent, want_sha, st) {
            (true, _, None) => true,
            (true, _, Some(_)) => false,
            (false, Some(w), Some(h)) => w == h,
            (false, None, Some(_)) => true,
            (false, _, None) => false,
        };
        if !ok {
            let want = if absent {
                "absent".to_owned()
            } else if let Some(w) = want_sha {
                format!("sha256 {w}")
            } else {
                "present".to_owned()
            };
            lines.push(format!(
                "fs[{path}] in {label}: expected {want}, got {}",
                describe(st)
            ));
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    const H1: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
    const H2: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    #[test]
    fn valid_and_rejected_paths() {
        assert!(check_rel_path("private/files/e2e-1-a.txt").is_ok());
        assert!(check_rel_path("public/files/kt4-folder/ü ñ.png").is_ok());
        for bad in [
            "private/files/",
            "private/files",
            "/private/files/a",
            "private/files/../site_config.json",
            "private/files/./a",
            "private/files//a",
            "private/files/a'b",
            "private/files/a\nb",
            "site_config.json",
            "public/filesx/a",
        ] {
            assert!(check_rel_path(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn script_output() {
        assert_eq!(parse_state("ABSENT\n").unwrap(), None);
        assert_eq!(
            parse_state(&format!("{H1}  private/files/a.txt\n")).unwrap(),
            Some(H1.to_owned())
        );
        assert!(parse_state("oops").is_err());
    }

    #[test]
    fn comparison_of_both_sides() {
        let (a, b) = (Some(H1.to_owned()), Some(H2.to_owned()));
        let labels = ["oracle", "karat"];
        assert!(compare("p", None, false, [&a, &a], labels).is_empty());
        let l = compare("p", None, false, [&a, &b], labels);
        assert_eq!(l, [format!("fs[p]: oracle=sha256 {H1} karat=sha256 {H2}")]);
        assert!(compare("p", None, true, [&None, &None], labels).is_empty());
        let l = compare("p", None, true, [&a, &None], labels);
        assert_eq!(l.len(), 2, "{l:?}");
        assert!(l[1].contains("expected absent, got sha256"), "{l:?}");
        let l = compare("p", None, false, [&None, &None], labels);
        assert_eq!(
            l,
            [
                "fs[p] in oracle: expected present, got absent",
                "fs[p] in karat: expected present, got absent"
            ]
        );
        let l = compare("p", Some(H2), false, [&a, &a], labels);
        assert_eq!(l.len(), 2);
        assert!(compare("p", Some(H1), false, [&a, &a], labels).is_empty());
    }

    #[tokio::test]
    async fn local_source_reads_files() {
        let dir = std::env::temp_dir().join(format!("karat-fsdiff-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("private/files")).unwrap();
        std::fs::write(dir.join("site_config.json"), "{}").unwrap();
        std::fs::write(dir.join("private/files/abc.txt"), "abc").unwrap();
        let src = FsSource::Local {
            site_dir: dir.clone(),
        };
        assert_eq!(
            read_state(&src, 1, "private/files/abc.txt").await.unwrap(),
            Some(H2.to_owned())
        );
        assert_eq!(
            read_state(&src, 1, "private/files/tidak.txt")
                .await
                .unwrap(),
            None
        );
        std::fs::create_dir_all(dir.join("private/files/sub")).unwrap();
        assert!(
            read_state(&src, 1, "private/files/sub")
                .await
                .unwrap_err()
                .contains("not a regular file")
        );
        let not_site = FsSource::Local {
            site_dir: dir.join("private"),
        };
        assert!(
            read_state(&not_site, 1, "private/files/abc.txt")
                .await
                .unwrap_err()
                .contains("not a site directory")
        );
        assert!(read_state(&src, 1, "../x").await.is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
