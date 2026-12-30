//! SIGINT/SIGTERM/SIGHUP/SIGQUIT for `karat backup`/`restore`/`partial-restore`/`migrate` (G3E-3, K-M5-53; review-g3
//! items E3, E6).
//!
//! Upstream runs in Python: SIGINT becomes `KeyboardInterrupt`, which gets past the `except Exception` of the commands
//! (`frappe/commands/site.py:restore_backup`, `backup`; `frappe/utils/backups.py:BackupGenerator.delete_if_step_fails`)
//! and `frappe/utils/bench_helper.py:FrappeClickWrapper.invoke`, and is caught by click's `BaseCommand.main`
//! (`echo(file= sys.stderr)`, `Abort` -> `Aborted!` on stderr, `sys.exit(1)`). The `finally` block of
//! `frappe/utils/backups.py: decrypt_backup` deletes the plaintext and puts `<f>.gpg` back to `<f>`. Upstream writes no
//! password file (the password is in argv). SIGTERM/SIGHUP/SIGQUIT kill a Python process without `finally`.
//!
//! Karat: [`install`] installs a catcher for the four signals on its own thread, except for signals already ignored at
//! start (`SigIgn` in `/proc/self/status`; Python does not install `default_int_handler` either if SIGINT is ignored,
//! and `nohup` still works for SIGHUP). When a signal arrives, the registered children ([`spawn`], [`output`]) are
//! killed, then the registered cleaners ([`guarded`]: option file of DEV-51, backup decryption) run, last one first.
//! SIGINT exits like click (`\nAborted!` on stderr, exit 1). Other signals exit with 128 + the signal number, the
//! status a shell sees for a process killed by a signal; their cleanup is hardening beyond upstream (K-M5-53). All of
//! these steps hold the registry lock until the process exits. A worker thread that touches the registry after that
//! (spawn, end of a child, release of a cleaner, [`exit`]) stops at that lock, so there is no other output after the
//! signal. Partial backup files are not deleted, as upstream (`delete_if_step_fails` only catches `Exception`).
//!
//! Differences not visible from the API (handoff G3-fix-j): upstream runs `gpg -d` before the `try` in
//! `decrypt_backup`, so an interrupt during decryption leaves `<f>.gpg` and a partial plaintext; Karat cleans up
//! both in that phase too. A process that exits because of one of the other signals is not recorded as `WIFSIGNALED`
//! (without `unsafe` a signal cannot be raised again), so SIGQUIT (`Ctrl-\`) leaves no core dump.

use std::io::{Read, Write};
use std::process::{
    Child, ChildStderr, ChildStdin, ChildStdout, Command, ExitStatus, Output, Stdio,
};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Duration;

/// The handled signals.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sig {
    Int,
    Term,
    Hup,
    Quit,
}

impl Sig {
    pub const ALL: [Sig; 4] = [Sig::Int, Sig::Term, Sig::Hup, Sig::Quit];

    /// Linux signal number.
    pub fn number(self) -> u32 {
        match self {
            Sig::Int => 2,
            Sig::Term => 15,
            Sig::Hup => 1,
            Sig::Quit => 3,
        }
    }

    /// Exit code: SIGINT = click `Abort` (1), otherwise 128 + the signal number.
    pub fn exit_code(self) -> i32 {
        match self {
            Sig::Int => 1,
            other => 128 + other.number() as i32,
        }
    }

    fn kind(self) -> tokio::signal::unix::SignalKind {
        use tokio::signal::unix::SignalKind;
        match self {
            Sig::Int => SignalKind::interrupt(),
            Sig::Term => SignalKind::terminate(),
            Sig::Hup => SignalKind::hangup(),
            Sig::Quit => SignalKind::quit(),
        }
    }
}

type Cleanup = Box<dyn FnOnce() + Send>;

/// Live children and cleaners.
pub struct Registry {
    fired: Option<Sig>,
    next: u64,
    cleanups: Vec<(u64, Cleanup)>,
    children: Vec<(u64, Arc<Mutex<Child>>)>,
}

impl Registry {
    pub const fn new() -> Self {
        Registry {
            fired: None,
            next: 0,
            cleanups: Vec::new(),
            children: Vec::new(),
        }
    }

    fn next_id(&mut self) -> u64 {
        self.next += 1;
        self.next
    }

    /// A signal has been handled ([`fire`]).
    pub fn fired(&self) -> Option<Sig> {
        self.fired
    }

    /// Number of registered children and cleaners.
    pub fn counts(&self) -> (usize, usize) {
        (self.children.len(), self.cleanups.len())
    }
}

impl Default for Registry {
    fn default() -> Self {
        Registry::new()
    }
}

impl std::fmt::Debug for Registry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Registry")
            .field("fired", &self.fired)
            .field("children", &self.children.len())
            .field("cleanups", &self.cleanups.len())
            .finish()
    }
}

static GLOBAL: Mutex<Registry> = Mutex::new(Registry::new());

fn lock(reg: &Mutex<Registry>) -> MutexGuard<'_, Registry> {
    reg.lock().unwrap_or_else(PoisonError::into_inner)
}

fn lock_child(c: &Mutex<Child>) -> MutexGuard<'_, Child> {
    c.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A registered cleaner: runs (under the registry lock) on drop, or by [`fire`].
pub struct Guard {
    reg: &'static Mutex<Registry>,
    id: u64,
}

impl std::fmt::Debug for Guard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Guard").field("id", &self.id).finish()
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        let mut st = lock(self.reg);
        if let Some(i) = st.cleanups.iter().position(|(id, _)| *id == self.id) {
            let (_, f) = st.cleanups.remove(i);
            f();
        }
    }
}

/// Runs `act` under the registry lock; if it succeeds, registers `cleanup` under the same lock (a signal cannot
/// fall between the two). An `act` that fails must clean up by itself.
pub fn guarded<T, E>(
    act: impl FnOnce() -> Result<T, E>,
    cleanup: impl FnOnce() + Send + 'static,
) -> Result<(T, Guard), E> {
    guarded_in(&GLOBAL, act, cleanup)
}

/// [`guarded`] with a given registry (tests).
pub fn guarded_in<T, E>(
    reg: &'static Mutex<Registry>,
    act: impl FnOnce() -> Result<T, E>,
    cleanup: impl FnOnce() + Send + 'static,
) -> Result<(T, Guard), E> {
    let mut st = lock(reg);
    let v = act()?;
    let id = st.next_id();
    st.cleanups.push((id, Box::new(cleanup)));
    Ok((v, Guard { reg, id }))
}

/// A registered child. Its pipes are taken at spawn; [`Tracked::wait`] replaces `Child::wait`.
pub struct Tracked {
    reg: &'static Mutex<Registry>,
    id: u64,
    child: Arc<Mutex<Child>>,
    pub stdin: Option<ChildStdin>,
    pub stdout: Option<ChildStdout>,
    pub stderr: Option<ChildStderr>,
}

impl std::fmt::Debug for Tracked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Tracked").field("id", &self.id).finish()
    }
}

/// `cmd.spawn()` under the registry lock, with the child registered to be killed on a signal.
pub fn spawn(cmd: &mut Command) -> std::io::Result<Tracked> {
    spawn_in(&GLOBAL, cmd)
}

/// [`spawn`] with a given registry (tests).
pub fn spawn_in(reg: &'static Mutex<Registry>, cmd: &mut Command) -> std::io::Result<Tracked> {
    let mut st = lock(reg);
    let mut child = cmd.spawn()?;
    let (stdin, stdout, stderr) = (child.stdin.take(), child.stdout.take(), child.stderr.take());
    let id = st.next_id();
    let child = Arc::new(Mutex::new(child));
    st.children.push((id, child.clone()));
    Ok(Tracked {
        reg,
        id,
        child,
        stdin,
        stdout,
        stderr,
    })
}

impl Tracked {
    /// pid child.
    pub fn pid(&self) -> u32 {
        lock_child(&self.child).id()
    }

    /// `Child::wait`: stdin is closed, then a periodic `try_wait` (the signal thread can kill the child at any time),
    /// then the child is released from the registry.
    pub fn wait(&mut self) -> std::io::Result<ExitStatus> {
        drop(self.stdin.take());
        let mut pause = Duration::from_millis(1);
        loop {
            // The child lock is released before `release` asks for the registry lock: `fire` takes both in the
            // opposite order.
            let status = lock_child(&self.child).try_wait()?;
            if let Some(status) = status {
                self.release();
                return Ok(status);
            }
            std::thread::sleep(pause);
            pause = (pause * 2).min(Duration::from_millis(50));
        }
    }

    fn release(&self) {
        lock(self.reg).children.retain(|(id, _)| *id != self.id);
    }
}

impl Drop for Tracked {
    fn drop(&mut self) {
        self.release();
    }
}

fn read_all<R: Read + Send + 'static>(mut r: R) -> std::thread::JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut v = Vec::new();
        let _ = r.read_to_end(&mut v);
        v
    })
}

/// `Command::output` through [`spawn`]: `input` is written to stdin, which is then closed (without `input` stdin is
/// null), stdout and stderr are collected on threads. A stdin write error is returned after the child is done.
pub fn output(cmd: &mut Command, input: Option<&[u8]>) -> std::io::Result<Output> {
    output_in(&GLOBAL, cmd, input)
}

/// [`output`] with a given registry (tests).
pub fn output_in(
    reg: &'static Mutex<Registry>,
    cmd: &mut Command,
    input: Option<&[u8]>,
) -> std::io::Result<Output> {
    cmd.stdin(if input.is_some() {
        Stdio::piped()
    } else {
        Stdio::null()
    })
    .stdout(Stdio::piped())
    .stderr(Stdio::piped());
    let mut t = spawn_in(reg, cmd)?;
    let out = t.stdout.take().map(read_all);
    let err = t.stderr.take().map(read_all);
    let wrote = match (input, t.stdin.take()) {
        (Some(bytes), Some(mut w)) => w.write_all(bytes),
        _ => Ok(()),
    };
    let status = t.wait()?;
    let join = |h: Option<std::thread::JoinHandle<Vec<u8>>>| {
        h.and_then(|h| h.join().ok()).unwrap_or_default()
    };
    let (stdout, stderr) = (join(out), join(err));
    wrote?;
    Ok(Output {
        status,
        stdout,
        stderr,
    })
}

/// Handles a signal: marks it, kills all registered children, runs the cleaners last one first. The registry lock is
/// returned so that the caller exits while holding it.
pub fn fire(reg: &Mutex<Registry>, sig: Sig) -> MutexGuard<'_, Registry> {
    let mut st = lock(reg);
    st.fired = Some(sig);
    for (_, c) in &st.children {
        let mut c = lock_child(c);
        let _ = c.kill();
        let _ = c.wait();
    }
    let cleanups = std::mem::take(&mut st.cleanups);
    for (_, f) in cleanups.into_iter().rev() {
        f();
    }
    st
}

/// Signals ignored according to the `SigIgn:` line of `/proc/<pid>/status` (bit n-1 = signal n).
pub fn sig_ignored(status: &str) -> u64 {
    status
        .lines()
        .find_map(|l| l.strip_prefix("SigIgn:"))
        .and_then(|v| u64::from_str_radix(v.trim(), 16).ok())
        .unwrap_or(0)
}

static INSTALLED: OnceLock<Result<(), String>> = OnceLock::new();

/// Installs the catcher of [`Sig::ALL`] (once per process; signals ignored at start stay ignored).
pub fn install() -> std::io::Result<()> {
    INSTALLED
        .get_or_init(|| start().map_err(|e| e.to_string()))
        .clone()
        .map_err(std::io::Error::other)
}

fn start() -> std::io::Result<()> {
    let ignored = std::fs::read_to_string("/proc/self/status")
        .map(|s| sig_ignored(&s))
        .unwrap_or(0);
    let wanted: Vec<Sig> = Sig::ALL
        .into_iter()
        .filter(|s| ignored & (1u64 << (s.number() - 1)) == 0)
        .collect();
    if wanted.is_empty() {
        return Ok(());
    }
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("karat-signal".to_owned())
        .spawn(move || watch(&wanted, &tx))?;
    rx.recv().map_err(std::io::Error::other)?
}

async fn next(s: &mut Option<tokio::signal::unix::Signal>) -> Option<()> {
    match s {
        Some(s) => s.recv().await,
        None => std::future::pending().await,
    }
}

fn watch(wanted: &[Sig], ready: &std::sync::mpsc::Sender<std::io::Result<()>>) {
    let rt = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => {
            let _ = ready.send(Err(e));
            return;
        }
    };
    rt.block_on(async move {
        let mut streams: [Option<tokio::signal::unix::Signal>; 4] = [None, None, None, None];
        for (slot, sig) in streams.iter_mut().zip(Sig::ALL) {
            if wanted.contains(&sig) {
                match tokio::signal::unix::signal(sig.kind()) {
                    Ok(s) => *slot = Some(s),
                    Err(e) => {
                        let _ = ready.send(Err(e));
                        return;
                    }
                }
            }
        }
        let _ = ready.send(Ok(()));
        let [int, term, hup, quit] = &mut streams;
        let sig = tokio::select! {
            Some(()) = next(int) => Sig::Int,
            Some(()) = next(term) => Sig::Term,
            Some(()) = next(hup) => Sig::Hup,
            Some(()) = next(quit) => Sig::Quit,
            else => return,
        };
        on_signal(sig)
    });
}

fn on_signal(sig: Sig) -> ! {
    let _held = fire(&GLOBAL, sig);
    if sig == Sig::Int {
        // click `BaseCommand.main`: `echo(file=sys.stderr)` and then `Aborted!`.
        let mut e = std::io::stderr().lock();
        let _ = e.write_all(b"\nAborted!\n");
        let _ = e.flush();
    }
    let _ = std::io::stdout().flush();
    std::process::exit(sig.exit_code())
}

/// `sys.exit(code)`: waits for signal handling that is in progress (the registry lock), flushes stdout, then exits.
pub fn exit(code: i32) -> ! {
    let _held = lock(&GLOBAL);
    let _ = std::io::stdout().flush();
    std::process::exit(code)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn reg() -> &'static Mutex<Registry> {
        Box::leak(Box::new(Mutex::new(Registry::new())))
    }

    #[test]
    fn sigign_read_from_status() {
        let status =
            "Name:\tkarat\nSigBlk:\t0000000000000000\nSigIgn:\t0000000000000003\nSigCgt:\t0\n";
        let m = sig_ignored(status);
        assert_eq!(m & (1 << (Sig::Hup.number() - 1)), 1);
        assert_ne!(m & (1 << (Sig::Int.number() - 1)), 0);
        assert_eq!(m & (1 << (Sig::Term.number() - 1)), 0);
        assert_eq!(sig_ignored("Name:\tx\n"), 0);
        assert_eq!(Sig::Int.exit_code(), 1);
        assert_eq!(Sig::Term.exit_code(), 143);
        assert_eq!(Sig::Hup.exit_code(), 129);
        assert_eq!(Sig::Quit.exit_code(), 131);
    }

    /// A cleaner runs once: on drop (normal) or by `fire` (LIFO); after `fire` dropping the guard does not
    /// run it again. An `act` that fails registers nothing.
    #[test]
    fn cleanups_run_once_and_lifo() {
        let r = reg();
        let log = Arc::new(Mutex::new(Vec::<&str>::new()));
        let l = log.clone();
        let ((), g0) = guarded_in(
            r,
            || Ok::<(), ()>(()),
            move || l.lock().unwrap().push("normal"),
        )
        .unwrap();
        drop(g0);
        assert_eq!(*log.lock().unwrap(), ["normal"]);
        assert_eq!(lock(r).counts(), (0, 0));

        let failed = guarded_in(r, || Err::<(), &str>("x"), || unreachable!());
        assert!(failed.is_err());
        assert_eq!(lock(r).counts(), (0, 0));

        let (l1, l2) = (log.clone(), log.clone());
        let ((), g1) = guarded_in(
            r,
            || Ok::<(), ()>(()),
            move || l1.lock().unwrap().push("pertama"),
        )
        .unwrap();
        let ((), g2) = guarded_in(
            r,
            || Ok::<(), ()>(()),
            move || l2.lock().unwrap().push("kedua"),
        )
        .unwrap();
        assert_eq!(lock(r).counts(), (0, 2));
        let held = fire(r, Sig::Term);
        assert_eq!(held.fired(), Some(Sig::Term));
        drop(held);
        assert_eq!(*log.lock().unwrap(), ["normal", "kedua", "pertama"]);
        drop((g1, g2));
        assert_eq!(log.lock().unwrap().len(), 3);
    }

    /// `fire` kills registered children; a `wait` after it sees an unsuccessful status and releases the child.
    #[test]
    fn fire_kills_child() {
        let r = reg();
        let mut t = spawn_in(r, Command::new("sleep").arg("30")).unwrap();
        assert_eq!(lock(r).counts(), (1, 0));
        let started = std::time::Instant::now();
        drop(fire(r, Sig::Int));
        let status = t.wait().unwrap();
        assert!(!status.success());
        assert!(started.elapsed() < Duration::from_secs(10));
        assert_eq!(lock(r).counts(), (0, 0));
    }

    /// `wait` does not hold the child lock while it waits for the registry lock. `fire` holds the registry and then
    /// asks for the child, so the opposite order would make both wait for each other.
    #[test]
    fn wait_does_not_hold_two_locks() {
        let r = reg();
        let mut t = spawn_in(r, &mut Command::new("true")).unwrap();
        let (child, pid) = (t.child.clone(), t.pid());
        let registry = lock(r);
        let waiting = std::thread::spawn(move || t.wait());
        let start = std::time::Instant::now();
        let until = |what: &str, f: &dyn Fn() -> bool| {
            while !f() {
                assert!(start.elapsed() < Duration::from_secs(20), "{what}");
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        // `/proc/<pid>` disappears once `wait` has reaped the child; it then waits for the registry that this test
        // holds.
        let proc_dir = format!("/proc/{pid}");
        until("the child was not reaped", &|| {
            !std::path::Path::new(&proc_dir).exists()
        });
        until("the child lock was not released", &|| {
            child.try_lock().is_ok()
        });
        drop(registry);
        assert!(waiting.join().unwrap().unwrap().success());
        assert_eq!(lock(r).counts(), (0, 0));
    }

    /// `output` = `Command::output` + stdin: the input reaches the child, stdout/stderr are collected, the child is
    /// released.
    #[test]
    fn output_with_input_cases() {
        let r = reg();
        let out = output_in(
            r,
            Command::new("sh").args(["-c", "cat; echo err >&2; exit 3"]),
            Some(b"halo\n"),
        )
        .unwrap();
        assert_eq!(out.status.code(), Some(3));
        assert_eq!(out.stdout, b"halo\n");
        assert_eq!(out.stderr, b"err\n");
        let out = output_in(r, Command::new("sh").args(["-c", "cat"]), None).unwrap();
        assert!(out.status.success());
        assert!(out.stdout.is_empty());
        assert_eq!(lock(r).counts(), (0, 0));
    }
}
