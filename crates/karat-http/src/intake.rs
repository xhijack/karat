//! Receiving the request body (K-M6-36, DEV-82), like nginx in front of gunicorn: a small body is held in memory, a
//! large body in a temporary file until it is complete, so that a client that sends slowly does not hold memory. Once
//! complete, a large body waits for its share of [`BODY_BYTES_IN_FLIGHT`] before it is read into memory.

use crate::quota::Quota;
use axum::body::{Body, Bytes};
use http_body_util::BodyExt;
use karat_core::limits::{BODY_BYTES_IN_FLIGHT, BODY_BYTES_SPOOLED, BODY_BYTES_UNSPOOLED};
use std::fs::File;
use std::io::{self, Write};
use std::os::unix::fs::{FileExt, OpenOptionsExt};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use tokio::sync::SemaphorePermit;
use tokio::time::Instant;

/// Name prefix of temporary files. The file is unlinked right away, so its name exists only for a moment.
const SPOOL_PREFIX: &str = ".karat-body-";

/// The budget for large bodies of one process.
pub struct Intake {
    /// Bytes of large bodies (and their copies) in memory.
    bytes: Quota,
    /// Bytes currently written in temporary files.
    spooled: AtomicUsize,
    max_spooled: usize,
}

pub static INTAKE: Intake = Intake::new(BODY_BYTES_IN_FLIGHT, BODY_BYTES_SPOOLED);

/// Failure to receive the request body.
#[derive(Debug)]
pub enum BodyError {
    /// Exceeds `max_content_length`.
    TooLarge,
    /// No data during `client_body_timeout`.
    Timeout,
    /// The connection was lost or the body encoding is broken.
    Read,
    /// The temporary files of all requests exceed [`BODY_BYTES_SPOOLED`].
    Full,
    /// A temporary file could not be created, written, or read.
    Io(io::Error),
}

impl From<io::Error> for BodyError {
    fn from(e: io::Error) -> Self {
        BodyError::Io(e)
    }
}

/// A complete body that is not necessarily in memory.
#[derive(Debug)]
pub enum Received {
    Memory(Bytes),
    File(Spool),
}

/// A temporary file without a name; its share of [`Intake::spooled`] is released on drop.
pub struct Spool {
    intake: &'static Intake,
    file: Arc<File>,
    len: usize,
}

impl std::fmt::Debug for Spool {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Spool").field("len", &self.len).finish()
    }
}

impl Drop for Spool {
    fn drop(&mut self) {
        self.intake.spooled.fetch_sub(self.len, Ordering::AcqRel);
    }
}

/// File I/O on a blocking thread.
async fn io<T: Send + 'static>(
    f: impl FnOnce() -> io::Result<T> + Send + 'static,
) -> io::Result<T> {
    crate::tasks::blocking(f).await.map_err(io::Error::other)?
}

/// A new 0600 file in `dir` that is unlinked right away: its content disappears with its descriptor, also when the
/// process dies.
fn unnamed(dir: &Path) -> io::Result<File> {
    let name = karat_core::random::generate_hash(32).map_err(io::Error::other)?;
    let path = dir.join(format!("{SPOOL_PREFIX}{name}"));
    let file = File::options()
        .read(true)
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)?;
    std::fs::remove_file(&path)?;
    Ok(file)
}

impl Intake {
    #[cfg(test)]
    pub fn bytes(&self) -> &Quota {
        &self.bytes
    }

    pub const fn new(max_bytes: usize, max_spooled: usize) -> Self {
        Self {
            bytes: Quota::new(max_bytes),
            spooled: AtomicUsize::new(0),
            max_spooled,
        }
    }

    async fn spool(&'static self, dir: &Path) -> io::Result<Spool> {
        let dir = dir.to_owned();
        let file = io(move || unnamed(&dir)).await?;
        Ok(Spool {
            intake: self,
            file: Arc::new(file),
            len: 0,
        })
    }

    /// `request.get_data()` with a size limit and a limit on the pause between chunks like nginx's
    /// `client_body_timeout` ("between two successive read operations"), not a total limit. At most
    /// [`BODY_BYTES_UNSPOOLED`] plus one chunk is held in memory; the rest goes to a temporary file in `dir`.
    pub async fn receive(
        &'static self,
        mut body: Body,
        limit: usize,
        idle: Duration,
        dir: &Path,
    ) -> Result<Received, BodyError> {
        let mut buf: Vec<u8> = Vec::new();
        let mut spool: Option<Spool> = None;
        loop {
            let frame = match tokio::time::timeout(idle, body.frame()).await {
                Err(_) => return Err(BodyError::Timeout),
                Ok(None) => break,
                Ok(Some(Err(_))) => return Err(BodyError::Read),
                Ok(Some(Ok(frame))) => frame,
            };
            let Ok(data) = frame.into_data() else {
                continue;
            };
            let before = spool.as_ref().map_or(0, |s| s.len) + buf.len();
            if before.saturating_add(data.len()) > limit {
                return Err(BodyError::TooLarge);
            }
            buf.extend_from_slice(&data);
            if buf.len() > BODY_BYTES_UNSPOOLED {
                if spool.is_none() {
                    spool = Some(self.spool(dir).await?);
                }
                if let Some(spool) = &mut spool {
                    spool.append(std::mem::take(&mut buf)).await?;
                }
            }
        }
        match spool {
            None => Ok(Received::Memory(Bytes::from(buf))),
            Some(mut spool) => {
                spool.append(buf).await?;
                Ok(Received::File(spool))
            }
        }
    }
}

impl Spool {
    async fn append(&mut self, data: Vec<u8>) -> Result<(), BodyError> {
        if data.is_empty() {
            return Ok(());
        }
        // Counted before it is written; `Drop` releases it whatever the result of the write.
        self.len += data.len();
        let before = self.intake.spooled.fetch_add(data.len(), Ordering::AcqRel);
        if before + data.len() > self.intake.max_spooled {
            return Err(BodyError::Full);
        }
        let file = self.file.clone();
        Ok(io(move || (&*file).write_all(&data)).await?)
    }
}

/// The share of the memory budget of one request. Kept in `ctx.ext`, so it is released with the body at the end of the
/// cycle.
pub struct BodyBudget {
    #[allow(dead_code)]
    permit: SemaphorePermit<'static>,
    /// Taken from the share for small bodies.
    pub small: bool,
}

#[cfg(test)]
impl BodyBudget {
    pub fn bytes(&self) -> usize {
        self.permit.num_permits()
    }
}

impl Received {
    /// The body in memory. One from a file waits for its turn, for `copies` copies of the body, at most until
    /// `deadline` (`None` when it has passed). `large` = queue in the share for large bodies whatever the size.
    pub async fn load(
        &self,
        copies: usize,
        large: bool,
        deadline: Instant,
    ) -> io::Result<Option<(Bytes, Option<BodyBudget>)>> {
        let spool = match self {
            Received::Memory(bytes) => return Ok(Some((bytes.clone(), None))),
            Received::File(spool) => spool,
        };
        let quota = &spool.intake.bytes;
        let cost = spool.len.saturating_mul(copies);
        let small = !large && quota.is_small(cost);
        let turn = async {
            if small {
                quota.take(cost).await
            } else {
                quota.take_large(cost).await
            }
        };
        let Ok(permit) = tokio::time::timeout_at(deadline, turn).await else {
            return Ok(None);
        };
        let permit = permit.map_err(io::Error::other)?;
        let (file, len) = (spool.file.clone(), spool.len);
        let bytes = io(move || {
            let mut buf = vec![0; len];
            file.read_exact_at(&mut buf, 0)?;
            Ok(Bytes::from(buf))
        })
        .await?;
        let budget = BodyBudget { permit, small };
        Ok(Some((bytes, Some(budget))))
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use std::path::PathBuf;

    const IDLE: Duration = Duration::from_secs(5);

    struct Dir(PathBuf);

    impl Dir {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("karat-{name}-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn files(&self) -> usize {
            std::fs::read_dir(&self.0).unwrap().count()
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn intake(max_bytes: usize, max_spooled: usize) -> &'static Intake {
        Box::leak(Box::new(Intake::new(max_bytes, max_spooled)))
    }

    /// A body made of chunks the test sends; ends when its sender is closed, breaks when it receives an error.
    struct Parts(tokio::sync::mpsc::Receiver<io::Result<Bytes>>);

    impl axum::body::HttpBody for Parts {
        type Data = Bytes;
        type Error = io::Error;

        fn poll_frame(
            mut self: std::pin::Pin<&mut Self>,
            cx: &mut std::task::Context<'_>,
        ) -> std::task::Poll<Option<io::Result<hyper::body::Frame<Bytes>>>> {
            let next = self.0.poll_recv(cx);
            next.map(|part| part.map(|part| part.map(hyper::body::Frame::data)))
        }
    }

    fn stream() -> (tokio::sync::mpsc::Sender<io::Result<Bytes>>, Body) {
        let (tx, rx) = tokio::sync::mpsc::channel(1);
        (tx, Body::new(Parts(rx)))
    }

    fn soon() -> Instant {
        Instant::now() + Duration::from_millis(100)
    }

    /// A [`Received::load`] that must stop by itself at its deadline, so that its failure does not hang the suite.
    async fn load(got: Received, deadline: Instant) -> Option<(Bytes, Option<BodyBudget>)> {
        let limit = Duration::from_secs(10);
        match tokio::time::timeout(limit, got.load(2, false, deadline)).await {
            Ok(loaded) => loaded.unwrap(),
            Err(_) => panic!("the body turn does not stop at its deadline ({limit:?})"),
        }
    }

    #[tokio::test]
    async fn body_up_to_threshold_stays_in_memory() {
        let dir = Dir::new("ambang");
        let i = intake(1 << 20, 1 << 20);
        for (len, spooled) in [
            (0, 0),
            (BODY_BYTES_UNSPOOLED, 0),
            (BODY_BYTES_UNSPOOLED + 1, BODY_BYTES_UNSPOOLED + 1),
            (300_000, 300_000),
        ] {
            let sent: Vec<u8> = (0..len).map(|n| (n % 251) as u8).collect();
            let (tx, body) = stream();
            let chunks: Vec<_> = sent.chunks(40_000).map(Bytes::copy_from_slice).collect();
            tokio::spawn(async move {
                for chunk in chunks {
                    tx.send(Ok(chunk)).await.unwrap();
                }
            });
            let got = i.receive(body, len, IDLE, &dir.0).await.unwrap();
            assert_eq!(matches!(got, Received::File(_)), spooled > 0);
            assert_eq!(i.spooled.load(Ordering::SeqCst), spooled);
            assert_eq!(dir.files(), 0, "a temporary file has no name");
            let (bytes, budget) = load(got, soon()).await.unwrap();
            assert!(bytes == sent);
            assert_eq!(budget.is_some(), spooled > 0);
            assert_eq!(i.spooled.load(Ordering::SeqCst), 0);
            assert_eq!(i.bytes.available(), [1 << 18, (3 << 18) - 2 * spooled]);
            drop(budget);
            assert_eq!(i.bytes.available(), [1 << 18, 3 << 18]);
        }
    }

    /// Every failure returns the temporary file share.
    #[tokio::test]
    async fn error_returns_quota() {
        let dir = Dir::new("galat");
        let i = intake(1 << 20, 200_000);
        let chunk = Bytes::from(vec![b'x'; 100_000]);
        // A client that disconnects midway, and a silent client.
        for (last, idle) in [
            (Some(Err(io::Error::other("putus"))), IDLE),
            (None, Duration::from_millis(50)),
        ] {
            let (tx, body) = stream();
            let quiet = last.is_none();
            tx.send(Ok(chunk.clone())).await.unwrap();
            let path = dir.0.clone();
            let task = tokio::spawn(async move { i.receive(body, 1 << 20, idle, &path).await });
            if let Some(last) = last {
                tx.send(last).await.unwrap();
            }
            let err = task.await.unwrap().unwrap_err();
            assert_eq!(matches!(err, BodyError::Timeout), quiet, "{err:?}");
            assert_eq!(matches!(err, BodyError::Read), !quiet, "{err:?}");
            assert_eq!(i.spooled.load(Ordering::SeqCst), 0);
        }
        // Over the size limit, and over the share of the whole process.
        let send = |len: usize, limit: usize| {
            let dir = dir.0.clone();
            async move {
                let body = Body::from(vec![b'x'; len]);
                i.receive(body, limit, IDLE, &dir).await
            }
        };
        assert!(matches!(send(9, 8).await, Err(BodyError::TooLarge)));
        let held = send(120_000, 1 << 20).await.unwrap();
        assert!(matches!(send(80_001, 1 << 20).await, Err(BodyError::Full)));
        assert!(send(80_000, 1 << 20).await.is_ok());
        drop(held);
        assert_eq!(i.spooled.load(Ordering::SeqCst), 0);
        // A directory that cannot be written: an error, not a fallback to memory.
        let missing = dir.0.join("tidak-ada");
        let body = Body::from(vec![b'x'; 100_000]);
        let err = i.receive(body, 1 << 20, IDLE, &missing).await.unwrap_err();
        assert!(matches!(err, BodyError::Io(_)), "{err:?}");
        assert_eq!(i.spooled.load(Ordering::SeqCst), 0);
        assert_eq!(dir.files(), 0);
    }

    /// A full disk (`/dev/full` answers `ENOSPC`): an error, and its share is returned.
    #[tokio::test]
    async fn full_disk_returns_quota() {
        let i = intake(1 << 20, 1 << 20);
        let full = File::options().write(true).open("/dev/full").unwrap();
        let mut spool = Spool {
            intake: i,
            file: Arc::new(full),
            len: 0,
        };
        let err = spool.append(vec![b'x'; 100_000]).await.unwrap_err();
        let full = |e: &io::Error| e.kind() == io::ErrorKind::StorageFull;
        assert!(matches!(&err, BodyError::Io(e) if full(e)), "{err:?}");
        assert_eq!(i.spooled.load(Ordering::SeqCst), 100_000);
        drop(spool);
        assert_eq!(i.spooled.load(Ordering::SeqCst), 0);
    }

    /// Two bodies that do not fit together are served in turn; one that waits too long stops and releases its file.
    #[tokio::test]
    async fn large_bodies_take_turns() {
        let dir = Dir::new("giliran");
        let i = intake(400_000, 1 << 20);
        let send = |len: usize| {
            let dir = dir.0.clone();
            async move {
                let body = Body::from(vec![b'x'; len]);
                i.receive(body, 1 << 20, IDLE, &dir).await.unwrap()
            }
        };
        let (_, first) = load(send(100_000).await, soon()).await.unwrap();
        assert!(load(send(100_000).await, soon()).await.is_none());
        assert_eq!(i.spooled.load(Ordering::SeqCst), 0);
        // A small body does not wait along.
        assert!(load(send(1000).await, soon()).await.is_some());
        let second = send(100_000).await;
        let second = tokio::spawn(load(second, Instant::now() + IDLE));
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert!(!second.is_finished());
        drop(first);
        let (bytes, second) = second.await.unwrap().unwrap();
        assert_eq!(bytes.len(), 100_000);
        drop(second);
        // A body whose doubled size exceeds the whole budget is still served, on its own.
        let whole = load(send(200_000).await, soon()).await.unwrap();
        assert_eq!(i.bytes.available(), [100_000, 0]);
        drop(whole);
        assert_eq!(i.bytes.available(), [100_000, 300_000]);
    }
}
