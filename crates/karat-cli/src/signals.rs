//! SIGINT/SIGTERM/SIGHUP untuk `karat backup`/`restore`/`partial-restore` (G3E-3, K-M5-53; review-g3 butir E3, E6).
//!
//! Upstream berjalan di Python: SIGINT menjadi `KeyboardInterrupt`, yang lolos dari `except Exception` perintah
//! (`frappe/commands/site.py:restore_backup`, `backup`; `frappe/utils/backups.py:BackupGenerator.delete_if_step_fails`)
//! dan `frappe/utils/bench_helper.py:FrappeClickWrapper.invoke`, lalu ditangkap click `BaseCommand.main` (`echo(file=
//! sys.stderr)`, `Abort` -> `Aborted!` di stderr, `sys.exit(1)`). Blok `finally` `frappe/utils/backups.py:
//! decrypt_backup` menghapus plaintext dan mengembalikan `<f>.gpg` ke `<f>`. Upstream tidak menulis berkas password
//! (password di argv). SIGTERM/SIGHUP di Python mematikan proses tanpa `finally`.
//!
//! Karat: [`install`] memasang penangkap ketiga sinyal di thread sendiri, kecuali sinyal yang sudah diabaikan saat
//! start (`SigIgn` `/proc/self/status`; Python juga tidak memasang `default_int_handler` bila SIGINT diabaikan, dan
//! `nohup` tetap berlaku untuk SIGHUP). Saat sinyal datang, child terdaftar ([`spawn`], [`output`]) dimatikan, lalu
//! pembersih terdaftar ([`guarded`]: berkas opsi DEV-51, dekripsi backup) dijalankan dari yang terakhir. SIGINT keluar
//! seperti click (`\nAborted!` di stderr, exit 1). SIGTERM/SIGHUP keluar 128 + nomor sinyal, status yang dilihat shell
//! untuk proses yang mati oleh sinyal; pembersihannya pengerasan di luar upstream (K-M5-53). Seluruh langkah memegang
//! kunci registri sampai proses keluar. Thread kerja yang menyentuh registri sesudahnya (spawn, akhir child, lepas
//! pembersih, [`exit`]) berhenti di kunci itu, jadi tidak ada keluaran lain sesudah sinyal. Berkas backup parsial
//! tidak dihapus, seperti upstream (`delete_if_step_fails` hanya menangkap `Exception`).
//!
//! Perbedaan yang tidak terlihat dari API (handoff G3-fix-j): upstream menjalankan `gpg -d` sebelum `try` di
//! `decrypt_backup`, jadi interupsi selama dekripsi meninggalkan `<f>.gpg` dan plaintext parsial; Karat membersihkan
//! keduanya juga di fase itu. Proses yang keluar karena SIGTERM/SIGHUP tidak tercatat `WIFSIGNALED` (tanpa `unsafe`
//! sinyal tidak bisa dilempar ulang).

use std::io::{Read, Write};
use std::process::{
    Child, ChildStderr, ChildStdin, ChildStdout, Command, ExitStatus, Output, Stdio,
};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Duration;

/// Sinyal yang ditangani.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sig {
    Int,
    Term,
    Hup,
}

impl Sig {
    pub const ALL: [Sig; 3] = [Sig::Int, Sig::Term, Sig::Hup];

    /// Nomor sinyal Linux.
    pub fn number(self) -> u32 {
        match self {
            Sig::Int => 2,
            Sig::Term => 15,
            Sig::Hup => 1,
        }
    }

    /// Kode keluar: SIGINT = click `Abort` (1), selain itu 128 + nomor sinyal.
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
        }
    }
}

type Cleanup = Box<dyn FnOnce() + Send>;

/// Child dan pembersih yang hidup.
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

    /// Sinyal yang sudah ditangani ([`fire`]).
    pub fn fired(&self) -> Option<Sig> {
        self.fired
    }

    /// Jumlah child dan pembersih terdaftar.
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

/// Pembersih terdaftar: dijalankan (di bawah kunci registri) saat drop, atau oleh [`fire`].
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

/// Jalankan `act` di bawah kunci registri; bila berhasil, daftarkan `cleanup` di kunci yang sama (sinyal tidak bisa
/// jatuh di antara keduanya). `act` yang gagal harus membersihkan sendiri.
pub fn guarded<T, E>(
    act: impl FnOnce() -> Result<T, E>,
    cleanup: impl FnOnce() + Send + 'static,
) -> Result<(T, Guard), E> {
    guarded_in(&GLOBAL, act, cleanup)
}

/// [`guarded`] dengan registri tertentu (uji).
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

/// Child terdaftar. Pipa diambil saat spawn; [`Tracked::wait`] menggantikan `Child::wait`.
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

/// `cmd.spawn()` di bawah kunci registri, child didaftarkan untuk dimatikan saat sinyal.
pub fn spawn(cmd: &mut Command) -> std::io::Result<Tracked> {
    spawn_in(&GLOBAL, cmd)
}

/// [`spawn`] dengan registri tertentu (uji).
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

    /// `Child::wait`: stdin ditutup, lalu `try_wait` berkala (thread sinyal bisa mematikan child kapan saja), lalu
    /// child dilepas dari registri.
    pub fn wait(&mut self) -> std::io::Result<ExitStatus> {
        drop(self.stdin.take());
        let mut pause = Duration::from_millis(1);
        loop {
            if let Some(status) = lock_child(&self.child).try_wait()? {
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

/// `Command::output` lewat [`spawn`]: `input` ditulis ke stdin lalu ditutup (tanpa `input` stdin null), stdout dan
/// stderr ditampung di thread. Galat tulis stdin dikembalikan sesudah child selesai.
pub fn output(cmd: &mut Command, input: Option<&[u8]>) -> std::io::Result<Output> {
    output_in(&GLOBAL, cmd, input)
}

/// [`output`] dengan registri tertentu (uji).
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

/// Tangani sinyal: tandai, matikan semua child terdaftar, jalankan pembersih dari yang terakhir. Kunci registri
/// dikembalikan supaya pemanggil keluar sambil memegangnya.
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

/// Sinyal yang diabaikan menurut baris `SigIgn:` `/proc/<pid>/status` (bit n-1 = sinyal n).
pub fn sig_ignored(status: &str) -> u64 {
    status
        .lines()
        .find_map(|l| l.strip_prefix("SigIgn:"))
        .and_then(|v| u64::from_str_radix(v.trim(), 16).ok())
        .unwrap_or(0)
}

static INSTALLED: OnceLock<Result<(), String>> = OnceLock::new();

/// Pasang penangkap SIGINT/SIGTERM/SIGHUP (sekali per proses; sinyal yang diabaikan saat start tetap diabaikan).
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
        .name("karat-sinyal".to_owned())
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
        let mut streams: [Option<tokio::signal::unix::Signal>; 3] = [None, None, None];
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
        let [int, term, hup] = &mut streams;
        let sig = tokio::select! {
            Some(()) = next(int) => Sig::Int,
            Some(()) = next(term) => Sig::Term,
            Some(()) = next(hup) => Sig::Hup,
            else => return,
        };
        on_signal(sig)
    });
}

fn on_signal(sig: Sig) -> ! {
    let _held = fire(&GLOBAL, sig);
    if sig == Sig::Int {
        // click `BaseCommand.main`: `echo(file=sys.stderr)` lalu `Aborted!`.
        let mut e = std::io::stderr().lock();
        let _ = e.write_all(b"\nAborted!\n");
        let _ = e.flush();
    }
    let _ = std::io::stdout().flush();
    std::process::exit(sig.exit_code())
}

/// `sys.exit(code)`: tunggu penanganan sinyal yang sedang berjalan (kunci registri), flush stdout, lalu keluar.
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
    fn sigign_dibaca_dari_status() {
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
    }

    /// Pembersih berjalan sekali: saat drop (normal) atau oleh `fire` (LIFO); sesudah `fire` drop guard tidak
    /// menjalankannya lagi. `act` yang gagal tidak mendaftarkan apa pun.
    #[test]
    fn pembersih_sekali_dan_lifo() {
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

        let gagal = guarded_in(r, || Err::<(), &str>("x"), || unreachable!());
        assert!(gagal.is_err());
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

    /// `fire` mematikan child terdaftar; `wait` sesudahnya melihat status bukan sukses dan melepas child.
    #[test]
    fn fire_mematikan_child() {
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

    /// `output` = `Command::output` + stdin: input sampai ke child, stdout/stderr ditampung, child dilepas.
    #[test]
    fn output_dengan_input() {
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
