//! Queue of effects after commit/rollback (M3-D4, gaps G7): the equivalent of `frappe.db.after_commit`/`after_rollback`
//! (`database/database.py` 132–133, `commit` 1232–1279, `utils/callbacks.py:CallbackManager`) and
//! `frappe.enqueue(..., enqueue_after_commit=True)`.
//!
//! The queue is attached to [`crate::Tx`]: [`crate::Tx::commit_and_chain`] moves the pending queue to the "ready" list,
//! [`crate::Tx::rollback_and_chain`] discards it (and readies the [`AfterRollback`] items). So a commit/rollback in the
//! middle of a handler (`delete_bulk`, login, CSRF `/desk`) is correct by itself: items already committed still run,
//! items rolled back are gone. The `karat-http` runner (`after_commit.rs`) runs the ready list before the response is
//! sent: `Invalidate` and `Job` (DEV-29), file actions `Fs` (M4-D9), `Realtime` through `RealtimeSink` (the Redis
//! publisher of `karat-realtime`, S12; dropped when none is registered, as in tests).
//!
//! M4 contract (M4-D1, M4 plan S1):
//!
//! - [`FsUndo`]: the file actions of `File.on_rollback` (`core/doctype/file/file.py` 328-360) as
//!   [`AfterRollback::Fs`]; on rollback they become [`AfterCommit::Fs`], which the runner runs. May also be queued
//!   directly as [`AfterCommit::Fs`] for file actions after commit that do not need the DB.
//! - [`AfterCommitFlush`] and `Ctx::flush_after_commit` (M4-D10): the point that flushes ready items at every commit in
//!   the middle of a handler (`database.py:Database.commit` 1224-1243 runs `after_commit` at every commit),
//!   called for example in `delete_bulk`.

use crate::BoxFuture;
use crate::cache::Invalidation;
use crate::ctx::Ctx;
use crate::error::FrappeResult;
use crate::jobs::JobEnvelope;
use serde_json::Value as Json;
use std::borrow::Cow;
use std::fmt;
use std::path::PathBuf;

/// Job body: runs with a new `Ctx` (new transaction) owned by the runner.
pub type JobFn =
    Box<dyn for<'a> FnOnce(&'a mut Ctx) -> BoxFuture<'a, FrappeResult<()>> + Send + Sync>;

/// A job that upstream enqueues after commit (e.g. `frappe.model.delete_doc.delete_dynamic_links`). Karat runs it
/// synchronously after commit, before the response, in a new transaction (DEV-29).
pub struct Job {
    method: Cow<'static, str>,
    user: String,
    run: JobFn,
}

impl Job {
    /// `method`: the upstream path (for logs); `user`: the user who enqueues (`frappe.enqueue(..., user=
    /// frappe.session.user)`), the job runs as this user.
    pub fn new<F>(method: impl Into<Cow<'static, str>>, user: impl Into<String>, run: F) -> Self
    where
        F: for<'a> FnOnce(&'a mut Ctx) -> BoxFuture<'a, FrappeResult<()>> + Send + Sync + 'static,
    {
        Self {
            method: method.into(),
            user: user.into(),
            run: Box::new(run),
        }
    }

    pub fn method(&self) -> &str {
        &self.method
    }

    pub fn user(&self) -> &str {
        &self.user
    }

    pub fn into_run(self) -> JobFn {
        self.run
    }
}

impl fmt::Debug for Job {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Job")
            .field("method", &self.method)
            .field("user", &self.user)
            .finish_non_exhaustive()
    }
}

/// `frappe.publish_realtime(..., after_commit=True)` (`realtime/__init__.py`). The runner publishes it through
/// `karat_http::bridge::RealtimeSink::emit` (Redis publisher S12; dropped when none is registered).
#[derive(Debug, Clone, PartialEq)]
pub struct Realtime {
    pub event: String,
    pub message: Json,
    pub room: Option<String>,
    pub user: Option<String>,
    pub doctype: Option<String>,
    pub docname: Option<String>,
}

/// Cache invalidation after the transaction ends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Invalidate {
    /// M2-D4: bump the L1 epoch of this kind in this process, then publish to the channel `<db>|karat:invalidate`.
    Bus(Invalidation),
    /// `frappe.cache.delete_value(keys)`: delete Redis keys of the site (without the `<db>|` prefix).
    Keys(Vec<String>),
    /// Repeat of `frappe.cache_manager.clear_user_cache(user)` (`cache_manager.py` 92-106) after commit and
    /// after rollback (M5-D11 a); `None` = all users (`clear_user_cache()` without arguments, `clear_user_cache_all`).
    /// The `karat-http` runner runs it through `after_commit_cache::clear_user_cache` (body in S7).
    UserCache(Option<String>),
    /// Repeat of `frappe.cache_manager.clear_doctype_cache(doctype)` (`cache_manager.py` 132-144) after commit
    /// and after rollback (M5-D11 a); `None` = all DocTypes. Through `after_commit_cache::clear_doctype_cache`
    /// (body in S7).
    DoctypeCache(Option<String>),
}

/// File action that puts the disk back to its state before the transaction (`File.on_rollback`,
/// `core/doctype/file/file.py` 328-360; M4-D9, files.md 7.1 item 5). The `karat-http` runner runs it synchronously
/// before the response, in queue order; a failure is only logged, like a failed callback in
/// `database.py:run_after_transaction_callbacks` (the transaction is over, the response does not change).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FsUndo {
    /// `flags.new_file`: the file just written is deleted (`_delete_file_on_disk` -> `delete_file`: only if it exists,
    /// a file that is already gone is not an error).
    Remove(PathBuf),
    /// `flags.original_content`: the old content is written back (`open(path, "wb+")`, `write`, `os.fsync`).
    Restore { path: PathBuf, bytes: Vec<u8> },
    /// `flags.original_path`: the public/private move is undone, `shutil.move(new, old)` (`from` = new path,
    /// `to` = old path).
    Move { from: PathBuf, to: PathBuf },
}

/// Item that runs after commit.
#[derive(Debug)]
pub enum AfterCommit {
    Realtime(Realtime),
    /// In-process callback after commit (DEV-29; `frappe.db.after_commit.add(fn)`). Still present in M5 so that
    /// its users are not touched in wave 1 (M5-D1 a); real queue jobs use [`AfterCommit::Enqueue`].
    Job(Job),
    /// `frappe.enqueue(..., enqueue_after_commit=True)` (`background_jobs.py:enqueue` step 13, M5-D1 a): an envelope
    /// that was validated when enqueue was called, pushed to the queue after commit without another check (V1); dropped
    /// on rollback. The `karat-http` runner passes it to `after_commit_jobs::push_after_commit` (body in S5).
    Enqueue(JobEnvelope),
    Invalidate(Invalidate),
    /// File action (M4-D9): the result of [`AfterRollback::Fs`] on rollback, or a file action after commit.
    Fs(FsUndo),
}

/// Item that runs after rollback (`frappe.db.after_rollback`, e.g. `cache_manager.clear_doctype_cache`,
/// `File.on_rollback`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AfterRollback {
    Invalidate(Invalidate),
    /// `File.on_rollback` (M4-D9).
    Fs(FsUndo),
}

impl From<AfterRollback> for AfterCommit {
    fn from(item: AfterRollback) -> Self {
        match item {
            AfterRollback::Invalidate(i) => AfterCommit::Invalidate(i),
            AfterRollback::Fs(u) => AfterCommit::Fs(u),
        }
    }
}

/// Runner of ready items at every commit in the middle of a handler (M4-D10): `database.py:Database.commit` (1224-1243)
/// runs `after_commit` right after `COMMIT`, so the `progress` and `list_update` events of `delete_bulk` alternate as
/// on the oracle. The `karat-http` pipeline installs it in `ctx.ext` as `Arc<dyn AfterCommitFlush>`, and it is called
/// through `Ctx::flush_after_commit` after `ctx.db.commit_and_chain()`.
///
/// The implementation is `karat_http::after_commit::CommitFlush`: every ready item runs at that moment, except that
/// `Job` stays at the end of the request (DEV-29; in a job `Ctx` it runs too). Failures are logged, not raised
/// (`database.py:run_after_transaction_callbacks`).
pub trait AfterCommitFlush: Send + Sync + 'static {
    fn flush<'a>(&'a self, ctx: &'a mut Ctx) -> BoxFuture<'a, ()>;
}

/// Queue per request transaction: pending (waiting for commit/rollback) and ready (waiting for the runner).
#[derive(Debug, Default)]
pub struct AfterCommitQueue {
    pending: Vec<AfterCommit>,
    pending_rollback: Vec<AfterRollback>,
    ready: Vec<AfterCommit>,
}

impl AfterCommitQueue {
    /// `frappe.db.after_commit.add(..)`: pending until the next commit.
    pub fn push(&mut self, item: AfterCommit) {
        self.pending.push(item);
    }

    /// `frappe.db.after_rollback.add(..)`: pending until the next rollback.
    pub fn push_rollback(&mut self, item: AfterRollback) {
        self.pending_rollback.push(item);
    }

    /// Commit succeeded: pending becomes ready (insertion order), rollback callbacks are discarded
    /// (`after_rollback.reset()`).
    pub fn on_commit(&mut self) {
        self.ready.append(&mut self.pending);
        self.pending_rollback.clear();
    }

    /// Rollback (or failed commit): pending is discarded (`after_commit.reset()`), rollback callbacks become ready.
    pub fn on_rollback(&mut self) {
        self.pending.clear();
        self.ready
            .extend(self.pending_rollback.drain(..).map(AfterCommit::from));
    }

    /// Take all ready items (FIFO).
    pub fn take_ready(&mut self) -> Vec<AfterCommit> {
        std::mem::take(&mut self.ready)
    }

    /// Pending items (commit and rollback).
    pub fn pending_len(&self) -> usize {
        self.pending.len() + self.pending_rollback.len()
    }

    pub fn ready_len(&self) -> usize {
        self.ready.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cache::CacheKind;

    fn job(name: &'static str) -> AfterCommit {
        AfterCommit::Job(Job::new(name, "Administrator", |_ctx| {
            Box::pin(async { Ok(()) })
        }))
    }

    fn names(items: &[AfterCommit]) -> Vec<String> {
        items
            .iter()
            .map(|i| match i {
                AfterCommit::Job(j) => j.method().to_owned(),
                AfterCommit::Invalidate(Invalidate::Bus(b)) => format!("bus:{:?}", b.kind),
                AfterCommit::Invalidate(Invalidate::Keys(k)) => format!("keys:{}", k.join(",")),
                AfterCommit::Invalidate(Invalidate::UserCache(u)) => format!("user:{u:?}"),
                AfterCommit::Invalidate(Invalidate::DoctypeCache(d)) => format!("doctype:{d:?}"),
                AfterCommit::Enqueue(e) => format!("enqueue:{}", e.method),
                AfterCommit::Realtime(r) => format!("rt:{}", r.event),
                AfterCommit::Fs(FsUndo::Remove(p)) => format!("rm:{}", p.display()),
                AfterCommit::Fs(FsUndo::Restore { path, bytes }) => {
                    format!("restore:{}:{}", path.display(), bytes.len())
                }
                AfterCommit::Fs(FsUndo::Move { from, to }) => {
                    format!("mv:{}->{}", from.display(), to.display())
                }
            })
            .collect()
    }

    #[test]
    fn commit_moves_pending_to_ready() {
        let mut q = AfterCommitQueue::default();
        q.push(job("a"));
        q.push(AfterCommit::Invalidate(Invalidate::Keys(vec!["k".into()])));
        q.push_rollback(AfterRollback::Invalidate(Invalidate::Bus(
            Invalidation::new(CacheKind::Meta),
        )));
        assert_eq!((q.pending_len(), q.ready_len()), (3, 0));
        q.on_commit();
        assert_eq!((q.pending_len(), q.ready_len()), (0, 2));
        assert_eq!(names(&q.take_ready()), ["a", "keys:k"]);
        assert_eq!(q.ready_len(), 0);
    }

    #[test]
    fn rollback_drops_pending_and_readies_after_rollback() {
        let mut q = AfterCommitQueue::default();
        q.push(job("a"));
        q.push_rollback(AfterRollback::Invalidate(Invalidate::Bus(
            Invalidation::new(CacheKind::Meta),
        )));
        q.on_rollback();
        assert_eq!(names(&q.take_ready()), ["bus:Meta"]);
        assert_eq!(q.pending_len(), 0);
    }

    /// Commit in the middle of a handler: items from before the commit stay ready even if a final rollback discards
    /// later ones.
    #[test]
    fn commit_midway_then_rollback() {
        let mut q = AfterCommitQueue::default();
        q.push(job("a"));
        q.on_commit();
        q.push(job("b"));
        q.push(AfterCommit::Realtime(Realtime {
            event: "doc_update".into(),
            message: Json::Null,
            room: None,
            user: None,
            doctype: Some("KT Simple".into()),
            docname: None,
        }));
        q.on_rollback();
        assert_eq!(names(&q.take_ready()), ["a"]);
        q.push(job("c"));
        q.on_commit();
        q.push(job("d"));
        q.on_commit();
        assert_eq!(names(&q.take_ready()), ["c", "d"]);
    }

    /// `File.on_rollback` (M4-D9): file actions only become ready on rollback (in queue order, together with
    /// invalidations) and are discarded on commit; a direct [`AfterCommit::Fs`] is ready on commit.
    #[test]
    fn file_actions_on_rollback() {
        let mut q = AfterCommitQueue::default();
        q.push_rollback(AfterRollback::Fs(FsUndo::Remove(
            "/s/public/files/a.txt".into(),
        )));
        q.push_rollback(AfterRollback::Invalidate(Invalidate::Keys(vec![
            "k".into(),
        ])));
        q.push_rollback(AfterRollback::Fs(FsUndo::Restore {
            path: "/s/private/files/b.txt".into(),
            bytes: b"lama".to_vec(),
        }));
        q.push_rollback(AfterRollback::Fs(FsUndo::Move {
            from: "/s/public/files/c.txt".into(),
            to: "/s/private/files/c.txt".into(),
        }));
        q.push(AfterCommit::Fs(FsUndo::Remove(
            "/s/public/files/d.txt".into(),
        )));
        q.on_rollback();
        assert_eq!(
            names(&q.take_ready()),
            [
                "rm:/s/public/files/a.txt",
                "keys:k",
                "restore:/s/private/files/b.txt:4",
                "mv:/s/public/files/c.txt->/s/private/files/c.txt",
            ]
        );
        q.push_rollback(AfterRollback::Fs(FsUndo::Remove("/s/x".into())));
        q.push(AfterCommit::Fs(FsUndo::Remove(
            "/s/public/files/d.txt".into(),
        )));
        q.on_commit();
        assert_eq!(names(&q.take_ready()), ["rm:/s/public/files/d.txt"]);
        assert_eq!(q.pending_len(), 0);
    }

    /// M5-D1 a, M5-D11 a: `Enqueue` follows the `after_commit` rules (ready on commit, discarded on rollback);
    /// `UserCache`/`DoctypeCache` may be queued for both sides.
    #[test]
    fn enqueue_and_cache_invalidation_m5() {
        use crate::jobs::{JobId, QueueName};
        let env = || JobEnvelope {
            id: JobId("s||j".into()),
            site: "s".into(),
            method: "frappe.x.job".into(),
            queue: QueueName::Default,
            timeout: 300,
            event: None,
            job_name: None,
            is_async: true,
            at_front: false,
            user: "Administrator".into(),
            max_attempts: None,
            kwargs: serde_json::Map::new(),
        };
        let mut q = AfterCommitQueue::default();
        q.push(AfterCommit::Enqueue(env()));
        q.push(AfterCommit::Invalidate(Invalidate::UserCache(Some(
            "u@example.com".into(),
        ))));
        q.push_rollback(AfterRollback::Invalidate(Invalidate::DoctypeCache(Some(
            "KT Simple".into(),
        ))));
        q.on_rollback();
        assert_eq!(names(&q.take_ready()), ["doctype:Some(\"KT Simple\")"]);
        q.push(AfterCommit::Enqueue(env()));
        q.push(AfterCommit::Invalidate(Invalidate::UserCache(None)));
        q.on_commit();
        assert_eq!(
            names(&q.take_ready()),
            ["enqueue:frappe.x.job", "user:None"]
        );
    }

    #[test]
    fn job_debug_without_body() {
        let j = Job::new("frappe.x.y", "u@example.com", |_ctx| {
            Box::pin(async { Ok(()) })
        });
        assert_eq!(j.method(), "frappe.x.y");
        assert_eq!(j.user(), "u@example.com");
        let shown = format!("{j:?}");
        assert!(
            shown.contains("frappe.x.y") && shown.contains(".."),
            "{shown}"
        );
        let _run: JobFn = j.into_run();
    }
}
