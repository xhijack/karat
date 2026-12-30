//! User-made templates are rendered in a child process (K-M6-94).
//!
//! The template engine cannot be given an allowance from the inside: one missed filter uses up CPU, memory, or stack,
//! and a Karat process serves all sites. So one [`Job`] runs in one child process from the same binary, which limits
//! itself ([`Limits`]) before it reads its input. The child holds no DB or Redis connection and inherits no environment
//! variables. Its data comes through stdin; the only thing it reads itself is app files. Everything derived from
//! user-made content (its HTML and css) is also done there (K-M6-96): the parent passes the finished result on.
//!
//! `karat_cli::app::run_apps` turns the child process on for all commands ([`use_child`]). Without that (in-process
//! tests) the job runs on its own thread, through the same data format and functions.

pub mod syntax;
mod wire;

pub use wire::Wire;

use crate::apps::AppFiles;
use crate::busy::in_place;
use crate::ctx::THREAD_STACK;
use crate::error::FrappeError;
use crate::html::SanitizeError;
use nix::sys::resource::{Resource, getrlimit, setrlimit};
use std::ffi::OsString;
use std::io::{self, Read as _, Write as _};
use std::os::unix::process::ExitStatusExt as _;
use std::path::PathBuf;
use std::process::{ExitCode, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWriteExt as _};
use tokio::process::Command;
use tokio::sync::{Semaphore, SemaphorePermit, oneshot};
use tokio::time::timeout;

/// First argument of the child process; after it come [`Limits::args`], the job name, and the root of the app files.
pub const CHILD_ARG: &str = "__render";

/// One template job. Everything it reads is inside it, except app files.
pub trait Job: Wire + Send + 'static {
    const NAME: &'static str;
    type Output: Wire + Send + 'static;

    fn run(self, files: AppFiles) -> Self::Output;
}

type Run = fn(AppFiles, &[u8]) -> Option<Vec<u8>>;

/// A job that the child process knows ([`child_main`]).
#[derive(Debug, Clone, Copy)]
pub struct JobEntry {
    name: &'static str,
    run: Run,
}

impl JobEntry {
    pub const fn of<J: Job>() -> Self {
        Self {
            name: J::NAME,
            run: run_encoded::<J>,
        }
    }
}

fn run_encoded<J: Job>(files: AppFiles, input: &[u8]) -> Option<Vec<u8>> {
    let job: J = wire::decode(input)?;
    Some(wire::encode(&job.run(files)))
}

/// Limits of one job in the child process.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// CPU seconds (`RLIMIT_CPU`).
    pub cpu: u64,
    /// Bytes of writable memory: heap and thread stacks (`RLIMIT_DATA`).
    pub memory: u64,
    /// Stack of the thread that renders.
    pub stack: u64,
    /// Lifetime of the child process.
    pub wall: Duration,
    /// Bytes of the result.
    pub output: u64,
}

impl Limits {
    pub const DEFAULT: Self = Self {
        cpu: 10,
        memory: 512 * 1024 * 1024,
        stack: THREAD_STACK as u64,
        wall: Duration::from_secs(30),
        output: 32 * 1024 * 1024,
    };

    fn args(&self) -> [String; 3] {
        [self.cpu, self.memory, self.stack].map(|n| n.to_string())
    }
}

/// How to run the child process.
#[derive(Debug)]
pub struct Child {
    pub exe: PathBuf,
    pub limits: Limits,
}

static CHILD: OnceLock<Child> = OnceLock::new();

/// From now on [`run`] uses a child process from the running binary.
pub fn use_child() {
    let child = Child {
        exe: own_exe(),
        limits: Limits::DEFAULT,
    };
    child.install();
}

/// Still the running binary, even if its file has been replaced by a new version.
#[cfg(target_os = "linux")]
fn own_exe() -> PathBuf {
    "/proc/self/exe".into()
}

#[cfg(not(target_os = "linux"))]
fn own_exe() -> PathBuf {
    std::env::current_exe().unwrap_or_default()
}

/// Bytes of the child process's stderr that go into the log.
const STDERR: u64 = 8 * 1024;

/// SIGHUP, SIGINT, and SIGTERM: sent to the whole group or cgroup when the server is stopped, not because of the
/// template.
const SHUTDOWN: [i32; 3] = [1, 2, 15];

/// A job that produced nothing. The cause is already in the log.
#[derive(Debug)]
pub enum RenderError {
    /// Got no turn, or the server is being stopped. May be retried.
    Busy,
    /// Went over a limit: signal, deadline, or result size.
    Stopped(String),
    /// Not because of a limit: the child process could not be run, panicked, or did not read its data.
    Failed(io::Error),
}

impl RenderError {
    /// `stopped`: the error for a template that goes over a limit.
    pub fn into_frappe(self, stopped: impl FnOnce() -> FrappeError) -> FrappeError {
        match self {
            Self::Busy => SanitizeError::Busy.into(),
            Self::Stopped(_) => stopped(),
            Self::Failed(e) => FrappeError::internal(format!("render process: {e}")),
        }
    }
}

/// Jobs that run at the same time, and their waiters. A waiter holds one DB connection, so their number and waiting
/// time are limited, like [`crate::limits::HTML_WAITERS`].
struct Turns {
    places: Semaphore,
    running: Semaphore,
    wait: Duration,
}

static TURNS: Turns = Turns::new(2, 8, Duration::from_secs(10));

impl Turns {
    const fn new(running: usize, waiting: usize, wait: Duration) -> Self {
        Self {
            places: Semaphore::const_new(running + waiting),
            running: Semaphore::const_new(running),
            wait,
        }
    }

    async fn take(&self) -> Result<[SemaphorePermit<'_>; 2], RenderError> {
        let place = self.places.try_acquire().map_err(|_| RenderError::Busy)?;
        match timeout(self.wait, self.running.acquire()).await {
            Ok(Ok(turn)) => Ok([turn, place]),
            _ => Err(RenderError::Busy),
        }
    }
}

/// Run `job` after getting a turn. Dropping the future also kills its child process.
pub async fn run<J: Job>(files: &AppFiles, job: J) -> Result<J::Output, RenderError> {
    let _turn = TURNS.take().await?;
    let input = in_place(true, move || wire::encode(&job));
    let output = match CHILD.get() {
        Some(child) => child.exchange(J::NAME, files, &input).await?,
        None => on_own_thread(files.clone(), input, run_encoded::<J>).await?,
    };
    answer::<J>(&output)
}

impl Child {
    /// [`run`] uses this child process, from then on.
    pub fn install(self) {
        let _ = CHILD.set(self);
    }

    async fn exchange(
        &self,
        name: &str,
        files: &AppFiles,
        input: &[u8],
    ) -> Result<Vec<u8>, RenderError> {
        let started = Instant::now();
        let mut child = Command::new(&self.exe)
            .arg(CHILD_ARG)
            .args(self.limits.args())
            .arg(name)
            .arg(files.root())
            .env_clear()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(RenderError::Failed)?;
        let pid = child.id();
        let (Some(mut stdin), Some(stdout), Some(stderr)) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            return Err(RenderError::Failed(io::ErrorKind::BrokenPipe.into()));
        };
        let max = self.limits.output;
        let said = tokio::spawn(read_stderr(stderr));
        let talk = async {
            let send = async {
                // A child that died earlier shows in its exit status.
                let _ = stdin.write_all(input).await;
                drop(stdin);
            };
            let mut output = Vec::new();
            let mut stdout = stdout.take(max + 1);
            let ((), read) = tokio::join!(send, stdout.read_to_end(&mut output));
            read.map_err(RenderError::Failed)?;
            if output.len() as u64 > max {
                return Err(RenderError::Stopped("output too large".to_owned()));
            }
            let status = child.wait().await.map_err(RenderError::Failed)?;
            match status.code() {
                Some(0) => Ok(output),
                Some(_) => Err(RenderError::Failed(io::Error::other(status.to_string()))),
                None if status.signal().is_some_and(|n| SHUTDOWN.contains(&n)) => {
                    Err(RenderError::Busy)
                }
                None => Err(RenderError::Stopped(status.to_string())),
            }
        };
        let result = timeout(self.limits.wall, talk)
            .await
            .unwrap_or_else(|_| Err(RenderError::Stopped("deadline".to_owned())));
        let ms = started.elapsed().as_millis() as u64;
        // A process that has already finished is fine; its stderr ends as soon as it dies.
        let _ = child.kill().await;
        let said = said.await.unwrap_or_default();
        let said = said.trim();
        match &result {
            Ok(output) => {
                tracing::debug!(
                    name,
                    pid,
                    ms,
                    bytes = output.len(),
                    "render process finished"
                );
                if !said.is_empty() {
                    tracing::error!(name, pid, stderr = said, "render process message");
                }
            }
            Err(RenderError::Busy) => {
                tracing::warn!(
                    name,
                    pid,
                    ms,
                    "render process stopped together with the server"
                );
            }
            Err(RenderError::Stopped(cause)) => {
                tracing::error!(
                    name,
                    pid,
                    ms,
                    cause,
                    stderr = said,
                    "render process exceeded the limit"
                );
            }
            Err(e) => {
                tracing::error!(name, pid, ms, error = ?e, stderr = said, "render process failed");
            }
        }
        result
    }
}

/// The first [`STDERR`] bytes; the rest is discarded so that the child does not wait on a full pipe.
async fn read_stderr(mut stderr: impl AsyncRead + Unpin) -> String {
    let mut said = Vec::new();
    let _ = (&mut stderr).take(STDERR).read_to_end(&mut said).await;
    let _ = tokio::io::copy(&mut stderr, &mut tokio::io::sink()).await;
    String::from_utf8_lossy(&said).into_owned()
}

fn answer<J: Job>(output: &[u8]) -> Result<J::Output, RenderError> {
    in_place(true, || wire::decode(output))
        .ok_or_else(|| RenderError::Failed(io::Error::new(io::ErrorKind::InvalidData, J::NAME)))
}

/// A job inside this process. A panic becomes an error as in the child process.
async fn on_own_thread(files: AppFiles, input: Vec<u8>, run: Run) -> Result<Vec<u8>, RenderError> {
    let (done, output) = oneshot::channel();
    std::thread::Builder::new()
        .name("karat-render".to_owned())
        .stack_size(THREAD_STACK)
        .spawn(move || {
            let _ = done.send(run(files, &input));
        })
        .map_err(RenderError::Failed)?;
    match output.await {
        Ok(Some(output)) => Ok(output),
        _ => Err(RenderError::Failed(io::Error::other("panic"))),
    }
}

/// Body of the child process. `args`: the arguments after [`CHILD_ARG`]; `files`: app files from their root.
pub fn child_main(
    args: impl Iterator<Item = OsString>,
    files: impl FnOnce(PathBuf) -> AppFiles,
    jobs: &[JobEntry],
) -> ExitCode {
    match serve(args, files, jobs) {
        Some(()) => ExitCode::SUCCESS,
        None => ExitCode::FAILURE,
    }
}

fn serve(
    mut args: impl Iterator<Item = OsString>,
    files: impl FnOnce(PathBuf) -> AppFiles,
    jobs: &[JobEntry],
) -> Option<()> {
    let mut number = || args.next()?.to_str()?.parse::<u64>().ok();
    let (cpu, memory, stack) = (number()?, number()?, number()?);
    limit(Resource::RLIMIT_CORE, 0, 0)?;
    // If a template uses up the machine's memory, this process is killed, not the server.
    let _ = std::fs::write("/proc/self/oom_score_adj", "1000");
    // The soft limit sends SIGXCPU, so the cause can be read in the log; the hard limit sends SIGKILL.
    limit(Resource::RLIMIT_CPU, cpu, cpu.checked_add(1)?)?;
    limit(Resource::RLIMIT_DATA, memory, memory)?;
    let name = args.next()?;
    let run = jobs.iter().find(|job| name == job.name)?.run;
    let files = files(args.next()?.into());
    let output = std::thread::Builder::new()
        .stack_size(stack.try_into().ok()?)
        .spawn(move || {
            let mut input = Vec::new();
            io::stdin().read_to_end(&mut input).ok()?;
            run(files, &input)
        })
        .ok()?
        .join()
        .ok()??;
    let mut stdout = io::stdout();
    stdout.write_all(&output).ok()?;
    stdout.flush().ok()
}

/// An inherited hard limit (`Limit*=` of systemd, container) cannot be raised, so the smallest one applies.
fn limit(resource: Resource, soft: u64, hard: u64) -> Option<()> {
    let (_, inherited) = getrlimit(resource).ok()?;
    setrlimit(resource, soft.min(inherited), hard.min(inherited)).ok()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use std::os::unix::fs::PermissionsExt as _;
    use std::sync::Arc;

    /// Length of the text; an empty text panics.
    struct Count(String);

    impl Wire for Count {
        fn put(&self, out: &mut Vec<u8>) {
            self.0.put(out);
        }

        fn take(input: &mut &[u8]) -> Option<Self> {
            String::take(input).map(Self)
        }
    }

    impl Job for Count {
        const NAME: &'static str = "hitung";
        type Output = (String, usize);

        fn run(self, files: AppFiles) -> Self::Output {
            assert!(!self.0.is_empty(), "empty");
            (files.root().display().to_string(), self.0.len())
        }
    }

    /// Without [`use_child`] the job runs in this process, and its panic becomes an error.
    #[tokio::test]
    async fn inside_the_process() {
        let files = AppFiles::new("/tidak/ada");
        let done = run(&files, Count("abc".into())).await.unwrap();
        assert_eq!(done, ("/tidak/ada".to_owned(), 3));
        let panicked = run(&files, Count(String::new())).await;
        assert!(matches!(panicked, Err(RenderError::Failed(_))));
        assert!(run(&files, Count("a".into())).await.is_ok());
    }

    /// A script as the child process; its process number is written next to the script.
    fn script(name: &str, body: &str) -> Child {
        let exe = std::env::temp_dir().join(format!("karat-render-{}-{name}", std::process::id()));
        std::fs::write(&exe, format!("#!/bin/sh\necho $$ > \"$0.pid\"\n{body}\n")).unwrap();
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o700)).unwrap();
        let limits = Limits {
            wall: Duration::from_secs(if name == "lama" { 2 } else { 60 }),
            output: 1000,
            ..Limits::DEFAULT
        };
        Child { exe, limits }
    }

    fn pid_file(child: &Child) -> PathBuf {
        format!("{}.pid", child.exe.display()).into()
    }

    /// The script's process is gone; the script file is removed.
    async fn is_gone(child: &Child) -> bool {
        let pid = std::fs::read_to_string(pid_file(child)).unwrap();
        let _ = std::fs::remove_file(&child.exe);
        let _ = std::fs::remove_file(pid_file(child));
        let stat = format!("/proc/{}/stat", pid.trim());
        eventually(|| std::fs::read_to_string(&stat).map_or(true, |s| s.contains(") Z "))).await
    }

    /// `done` becomes true within 20 seconds.
    async fn eventually(done: impl Fn() -> bool) -> bool {
        for _ in 0..2000 {
            if done() {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        false
    }

    /// A single test: writing a script while another test starts a process can end in ETXTBSY.
    #[tokio::test]
    async fn child_process_endings() {
        let files = AppFiles::new("/");
        for (name, body, expected) in [
            ("result", "printf abc", Ok("abc")),
            ("signal", "kill -KILL $$", Err("signal: 9 (SIGKILL)")),
            ("stop", "kill -TERM $$", Err("busy")),
            // Both may be ignored by the process that runs the tests (`nohup`, a shell background job), and that is
            // inherited.
            (
                "interrupt",
                "exec env --default-signal=INT sh -c 'kill -INT $$'",
                Err("busy"),
            ),
            (
                "putus",
                "exec env --default-signal=HUP sh -c 'kill -HUP $$'",
                Err("busy"),
            ),
            ("lama", "exec sleep 30", Err("deadline")),
            (
                "besar",
                "exec head -c 100000 /dev/zero",
                Err("output too large"),
            ),
            // Larger than the pipe: a child whose stderr is not read would never finish.
            (
                "cerewet",
                "head -c 200000 /dev/zero >&2 && printf abc",
                Ok("abc"),
            ),
        ] {
            let child = script(name, body);
            let done = child.exchange("x", &files, b"masukan").await;
            match (done, expected) {
                (Ok(output), Ok(text)) => assert_eq!(output, text.as_bytes()),
                (Err(RenderError::Stopped(cause)), Err(text)) => assert_eq!(cause, text),
                (Err(RenderError::Busy), Err("busy")) => {}
                (done, _) => panic!("{name}: {done:?}"),
            }
            assert!(is_gone(&child).await, "{name}");
        }
        // An exit code is not because of a limit.
        let child = script("kode", "exit 1");
        let done = child.exchange("x", &files, b"").await;
        assert!(matches!(done, Err(RenderError::Failed(_))), "{done:?}");
        assert!(is_gone(&child).await);
        let done = child.exchange("x", &files, b"").await;
        assert!(matches!(done, Err(RenderError::Failed(_))), "{done:?}");
        // A dropped future kills its process.
        let child = script("batal", "exec sleep 30");
        let written = || std::fs::read(pid_file(&child)).is_ok_and(|pid| pid.ends_with(b"\n"));
        tokio::select! {
            done = child.exchange("x", &files, b"") => panic!("{done:?}"),
            started = eventually(written) => assert!(started),
        }
        assert!(is_gone(&child).await);
    }

    #[tokio::test]
    async fn stderr_is_truncated() {
        let text = "x".repeat(20_000);
        assert_eq!(read_stderr(text.as_bytes()).await.len(), 8192);
    }

    #[tokio::test]
    async fn turn() {
        let turns = Arc::new(Turns::new(1, 1, Duration::from_millis(50)));
        let first = turns.take().await.unwrap();
        // One waiter, and the next one is rejected at once.
        let other = turns.clone();
        let waiting = tokio::spawn(async move { other.take().await.is_ok() });
        tokio::task::yield_now().await;
        assert!(matches!(turns.take().await, Err(RenderError::Busy)));
        drop(first);
        assert!(waiting.await.unwrap());
        // A waiter that gets no turn is rejected after `wait`, and its place is free again.
        let first = turns.take().await.unwrap();
        for _ in 0..2 {
            assert!(matches!(turns.take().await, Err(RenderError::Busy)));
        }
        drop(first);
        assert!(turns.take().await.is_ok());
    }
}
