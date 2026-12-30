//! After-commit queue runner (M3-D4): runs the [`AfterCommit`] items in `ctx.db` that are "ready" (see
//! `karat_core::after_commit`) after the final commit/rollback of the request, before the response is sent.
//!
//! Upstream runs `frappe.db.after_commit` right at every commit, and `enqueue_after_commit` jobs in an RQ worker
//! (`utils/background_jobs.py:enqueue`) shortly after the response. Karat runs all of it here, synchronously, with a
//! new transaction per job (DEV-29): the final DB content is the same, only the timing differs. A job that fails is
//! only logged and does not change the response, same as an RQ job that fails in the worker.
//!
//! - `Invalidate::Bus`: raise the L1 epoch of this process, then publish to `<db>|karat:invalidate` (M2-D4).
//! - `Invalidate::Keys`: delete Redis keys of the site (`frappe.cache.delete_value`).
//! - `Realtime`: the [`crate::bridge::RealtimeSink::emit`] of this request (`flush_realtime_log` -> `emit_via_redis`,
//!   the `karat-realtime` Redis publisher registered by `karat-cli`). Items that are exactly the same in one batch are
//!   dropped ([`dedup_realtime`], `_realtime_log` per transaction, `realtime/__init__.py:publish_realtime` 81-88).
//! - `Fs`: the file action [`FsUndo`] (`File.on_rollback`, M4-D9), synchronous on a blocking thread before the response
//!   ([`apply_fs`]); a failure is written to the log and a deferred Error Log "Failed to run after transaction
//!   callback" ([`callback_failed`], G2A-3).
//! - `Job`: a new `Ctx` ([`job_ctx`]) as the user that enqueued it, commit on success, rollback on failure; the ready
//!   queue of the job's `Ctx` is processed too (FIFO), limited by [`MAX_ITEMS`].
//! - `Enqueue` (M5-D1 a): the `enqueue_after_commit` envelope is pushed to the queue through
//!   [`crate::after_commit_jobs::push_after_commit`] (body S5/S10); like `Invalidate`, it also runs in the flush per
//!   commit ([`CommitFlush`]), same as the upstream callback `frappe.db.after_commit`. A failed push writes a deferred
//!   Error Log "Failed to run after transaction callback" ([`callback_failed`], G2A-3).
//! - `Invalidate::UserCache`/`DoctypeCache` (M5-D11 a): repeats the cache drop after commit/rollback through
//!   [`crate::after_commit_cache`] (body S7).
//!
//! Also the default implementations of two M4 contracts (M4-D1, M4-D10) installed by [`crate::bridge::install`]:
//! [`CommitFlush`] (`Ctx::flush_after_commit`: ready items other than `Job` run at that commit, like
//! `database.py:Database.commit` 1224-1243, which calls `after_commit.run()` and `flush_realtime_log` right after
//! `COMMIT`; `Job` is postponed to the end of the request, DEV-29, except in a job `Ctx`, which runs `Job` at that
//! commit too, G2A-1/K-M5-34) and [`DiscardSink`] (the `RealtimeSink` when the composition registers no publisher, e.g.
//! tests outside `karat-cli`).

use crate::bridge::RealtimeSink;
use crate::state::AppState;
use karat_core::after_commit::{AfterCommit, AfterCommitFlush, FsUndo, Invalidate, Realtime};
use karat_core::realtime::{PublishMode, RealtimeMsg};
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, Site};
use std::collections::VecDeque;
use std::path::Path;
use std::sync::{Arc, LazyLock, OnceLock};

/// Item limit per request (jobs that keep enqueueing other jobs must not loop without end).
pub const MAX_ITEMS: usize = 1000;

/// Job `Ctx`: site, request, clock, System Settings, language, and IP from the request; user = the user that enqueued
/// it (the request's `user_type` is used if the user is the same); new transaction and messages.
pub fn job_ctx(ctx: &Ctx, user: &str) -> Ctx {
    let mut job = Ctx::new(
        ctx.site.clone(),
        ctx.request.clone(),
        ctx.clock.clone(),
        ctx.system_settings.clone(),
    );
    job.lang = ctx.lang.clone();
    job.request_ip = ctx.request_ip.clone();
    let user_type = if user == ctx.user {
        ctx.user_type.clone()
    } else {
        None
    };
    job.set_user(user, user_type);
    // Read-only maintenance mode (S21, `app.py:setup_read_only_mode`): upstream callbacks run on the request
    // connection, whose transaction stays read-only.
    crate::pipeline::inherit_read_only(ctx, &mut job);
    job
}

/// Ready `Job`s that [`CommitFlush`] postponed to the end of the request (DEV-29), kept in `ctx.ext` until
/// [`run_ready`].
#[derive(Debug, Default)]
struct DeferredJobs(Vec<AfterCommit>);

/// Take the `Job`s that [`CommitFlush`] postponed in `ctx` (insertion order).
fn take_deferred(ctx: &mut Ctx) -> Vec<AfterCommit> {
    ctx.ext
        .remove::<DeferredJobs>()
        .map(|d| d.0)
        .unwrap_or_default()
}

/// The `_realtime_log` dedup (`realtime/__init__.py:publish_realtime` 81-88: `params = [event, message, room]`, added
/// only if not present yet; the log is emptied at every commit and rollback). One batch = the items that became ready
/// since the last flush; a `Realtime` item exactly equal to an earlier item in the batch is dropped, other items are
/// untouched. Items from `karat-realtime` already have a resolved room (`user`/`doctype`/`docname` empty), so equality
/// of the struct is the same as equality of `[event, message, room]` (Python's `dict ==` ignores the key order, and so
/// does `Map`).
///
/// Approximation: a commit in the middle of a request that is not followed by `Ctx::flush_after_commit` merges its
/// batch with the next batch, so that identical events from two different transactions are published only once
/// (upstream twice).
pub fn dedup_realtime(items: Vec<AfterCommit>) -> Vec<AfterCommit> {
    let mut seen: Vec<Realtime> = Vec::new();
    items
        .into_iter()
        .filter(|item| match item {
            AfterCommit::Realtime(rt) => {
                if seen.contains(rt) {
                    false
                } else {
                    seen.push(rt.clone());
                    true
                }
            }
            _ => true,
        })
        .collect()
}

/// Run one item other than `Job`.
async fn run_item(ctx: &mut Ctx, item: AfterCommit) {
    match item {
        AfterCommit::Invalidate(inv) => apply_invalidate(ctx, inv).await,
        AfterCommit::Enqueue(env) => crate::after_commit_jobs::push_after_commit(ctx, env).await,
        AfterCommit::Realtime(rt) => {
            let sink = crate::bridge::realtime_sink(ctx);
            sink.emit(&ctx.site, rt).await;
        }
        AfterCommit::Fs(undo) => apply_fs_logged(ctx, undo).await,
        AfterCommit::Job(job) => {
            tracing::error!(method = %job.method(), "after-commit job outside the runner dropped");
        }
    }
}

/// Run the ready queue of `ctx.db` until it is empty, preceded by the `Job`s that [`CommitFlush`] postponed.
/// `make_ctx(ctx, user)` builds the `Ctx` for each job.
pub async fn run_ready(ctx: &mut Ctx, make_ctx: &(dyn Fn(&Ctx, &str) -> Ctx + Send + Sync)) {
    let mut queue: VecDeque<AfterCommit> = take_deferred(ctx).into();
    queue.extend(dedup_realtime(ctx.db.take_ready()));
    let mut done = 0usize;
    while let Some(item) = queue.pop_front() {
        if done >= MAX_ITEMS {
            tracing::error!(
                dropped = queue.len() + 1,
                "after-commit queue exceeds the limit of {MAX_ITEMS} items; the rest is dropped"
            );
            break;
        }
        done += 1;
        match item {
            AfterCommit::Job(job) => {
                let method = job.method().to_owned();
                let mut jctx = make_ctx(ctx, job.user());
                let run = job.into_run();
                match run(&mut jctx).await {
                    Ok(()) => {
                        if let Err(e) = jctx.db.commit_and_chain().await {
                            tracing::error!(method = %method, error = %e, "after-commit job commit failed");
                        }
                    }
                    Err(err) => {
                        tracing::error!(
                            method = %method,
                            exc_type = err.exc.name(),
                            error = %err,
                            "after-commit job failed"
                        );
                        if let Err(e) = jctx.db.rollback_and_chain().await {
                            tracing::error!(method = %method, error = %e, "after-commit job rollback failed");
                        }
                    }
                }
                queue.extend(take_deferred(&mut jctx));
                queue.extend(dedup_realtime(jctx.db.take_ready()));
            }
            other => run_item(ctx, other).await,
        }
    }
}

/// [`job_ctx`] with the bridges of `parent` inherited ([`crate::after_commit_jobs::inherit_bridges`]): the `Ctx`
/// builder of `Job` items for callers without an `AppState` ([`CommitFlush`] in a job `Ctx`), equivalent to the builder
/// in [`run_ready_in`].
pub fn bridged_job_ctx(parent: &Ctx, user: &str) -> Ctx {
    let mut job = job_ctx(parent, user);
    crate::after_commit_jobs::inherit_bridges(parent, &mut job);
    job
}

/// [`run_ready`] with a job `Ctx` that has the `karat-http` bridges (same as `pipeline.rs:cycle`).
pub(crate) async fn run_ready_in(state: &AppState, ctx: &mut Ctx) {
    if ctx.db.after_commit_queue().ready_len() == 0 && ctx.ext.get::<DeferredJobs>().is_none() {
        return;
    }
    let make = |c: &Ctx, user: &str| {
        let mut job = job_ctx(c, user);
        job.ext.insert(state.paths.clone());
        crate::bridge::install(&state.registry, &mut job);
        crate::api::Dispatcher::install(state, &mut job);
        job
    };
    run_ready(ctx, &make).await;
}

/// Run one [`FsUndo`] with blocking I/O (`File.on_rollback`, `core/doctype/file/file.py` 328-360):
///
/// - `Remove`: `_delete_file_on_disk` -> `delete_file_from_filesystem` (`file.py` 709-724, 1009-1015) ->
///   `core/doctype/file/utils.py:delete_file` (`os.path.exists` then `os.remove`); a file that is already gone is not
///   an error.
/// - `Restore`: `open(path, "wb+")`, write the old content, `os.fsync`.
/// - `Move`: `shutil.move(new, old)`: `rename`, or copy then delete across filesystems.
pub fn apply_fs(undo: &FsUndo) -> std::io::Result<()> {
    use std::io::Write;
    match undo {
        FsUndo::Remove(path) => match std::fs::remove_file(path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            other => other,
        },
        FsUndo::Restore { path, bytes } => {
            let mut f = std::fs::File::create(path)?;
            f.write_all(bytes)?;
            f.sync_all()
        }
        FsUndo::Move { from, to } => move_file(from, to),
    }
}

/// `shutil.move(src, dst)` for a regular file: `os.rename`, with `copy2` + `unlink` as fallback across filesystems.
fn move_file(from: &Path, to: &Path) -> std::io::Result<()> {
    match std::fs::rename(from, to) {
        Err(e) if e.kind() == std::io::ErrorKind::CrossesDevices => {
            std::fs::copy(from, to)?;
            std::fs::remove_file(from)
        }
        other => other,
    }
}

/// [`apply_fs`] on a blocking thread; a failure is written to the log and a deferred Error Log ([`callback_failed`]; a
/// callback that fails does not change the response, `database.py:run_after_transaction_callbacks`).
async fn apply_fs_logged(ctx: &mut Ctx, undo: FsUndo) {
    let shown = format!("{undo:?}");
    let shown = shown.chars().take(300).collect::<String>();
    let err = match tokio::task::spawn_blocking(move || apply_fs(&undo)).await {
        Ok(Ok(())) => return,
        Ok(Err(e)) => {
            tracing::error!(error = %e, action = %shown, "after-rollback file action failed");
            let exc = if e.kind() == std::io::ErrorKind::NotFound {
                ExcType::FileNotFoundError
            } else {
                ExcType::OSError
            };
            FrappeError::new(exc, format!("{e}: {shown}"))
        }
        Err(e) => {
            tracing::error!(error = %e, action = %shown, "after-rollback file action failed (task)");
            FrappeError::internal(e)
        }
    };
    callback_failed(ctx, &err).await;
}

/// The title of the Error Log of a failed after-commit/after-rollback callback
/// (`database.py:run_after_transaction_callbacks` 1246-1258:
/// `frappe.log_error("Failed to run after transaction callback", defer_insert=True)`).
pub const CALLBACK_ERROR_TITLE: &str = "Failed to run after transaction callback";

/// The writer of the deferred Error Log [`CALLBACK_ERROR_TITLE`], owned by `karat-doc` (the single Error Log writer,
/// M5-D16 a), registered by the composition through [`register_callback_error_log`] (`karat_doc::error_log::register`):
/// `karat-doc` depends on this crate, so it cannot be called directly (the pattern of
/// `pipeline::register_error_snapshot`).
pub type CallbackErrorLogFn = for<'a> fn(&'a mut Ctx, &'a FrappeError) -> BoxFuture<'a, ()>;

static CALLBACK_ERROR_LOG: OnceLock<CallbackErrorLogFn> = OnceLock::new();

/// Register the Error Log writer for failed callbacks (once per process; later calls are ignored).
pub fn register_callback_error_log(f: CallbackErrorLogFn) {
    let _ = CALLBACK_ERROR_LOG.set(f);
}

/// A failed after-commit/after-rollback callback (G2A-3, K-M5-34): the deferred Error Log [`CALLBACK_ERROR_TITLE`]
/// through the registered writer, in the `Ctx` that runs the queue (metadata `http_request` or `background_job`).
/// Used by the arms `Enqueue` (a failed `enqueue_after_commit` push) and `Fs` (`File.on_rollback`); the `Job` arm stays
/// log-only (DEV-29), the `Invalidate` arm only gives a WARN, `Realtime` is swallowed like `emit_via_redis`. Without a
/// registered writer (tests of this crate without the composition) there is only the caller's tracing log.
pub async fn callback_failed(ctx: &mut Ctx, err: &FrappeError) {
    if let Some(f) = CALLBACK_ERROR_LOG.get().copied() {
        f(ctx, err).await;
    }
}

/// Runner of the flush per commit (`Ctx::flush_after_commit`, M4-D10): `database.py:Database.commit` (1224-1243) calls
/// `after_commit.run()` and then `flush_realtime_log()` right after `COMMIT`, so that the `progress` (immediate) and
/// `list_update` (after-commit) events of `delete_bulk` alternate. The ready items of this batch are deduplicated
/// ([`dedup_realtime`]); `Realtime`, `Invalidate`, `Enqueue`, and `Fs` run at that moment, `Job` is postponed to
/// [`run_ready`] at the end of the request (DEV-29).
///
/// In a job `Ctx` (`Ctx::job` is set: the worker `karat worker` and jobs of the Inline queue) `Job` also runs at that
/// commit through [`run_ready`] with [`bridged_job_ctx`] (G2A-1, K-M5-34): upstream runs the callbacks of
/// `frappe.db.after_commit` (`File._delete_file_on_disk`) at every `frappe.db.commit()` of the job, and a job `Ctx` has
/// no "end of request" that is certain to be reached. Without this, files of documents that `delete_bulk` has already
/// committed are left on disk (orphans) if the job is interrupted after a mid-way commit: when the reaper repeats it,
/// `delete_doc` on a name that is already deleted does not call `on_trash` again.
#[derive(Debug, Clone, Copy, Default)]
pub struct CommitFlush;

impl AfterCommitFlush for CommitFlush {
    fn flush<'a>(&'a self, ctx: &'a mut Ctx) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            if ctx.job().is_some() {
                run_ready(ctx, &bridged_job_ctx).await;
                return;
            }
            let mut jobs = Vec::new();
            for item in dedup_realtime(ctx.db.take_ready()) {
                match item {
                    AfterCommit::Job(_) => jobs.push(item),
                    other => run_item(ctx, other).await,
                }
            }
            if jobs.is_empty() {
                return;
            }
            match ctx.ext.get_mut::<DeferredJobs>() {
                Some(d) => d.0.extend(jobs),
                None => {
                    ctx.ext.insert(DeferredJobs(jobs));
                }
            }
        })
    }
}

static COMMIT_FLUSH: LazyLock<Arc<dyn AfterCommitFlush>> = LazyLock::new(|| Arc::new(CommitFlush));

/// The shared [`CommitFlush`] (installed by [`crate::bridge::install`] in every request without a new allocation).
pub fn commit_flush() -> Arc<dyn AfterCommitFlush> {
    COMMIT_FLUSH.clone()
}

/// The default [`RealtimeSink`] when the composition registers no publisher: everything published is dropped. Only
/// reachable by tests and routers assembled without `karat-cli`; `karat-cli` always registers the `karat-realtime`
/// Redis publisher through `Registry::realtime_sink` (FR-RT-3), so this is not a stub of upstream behaviour.
#[derive(Debug, Clone, Copy, Default)]
pub struct DiscardSink;

impl RealtimeSink for DiscardSink {
    fn publish<'a>(
        &'a self,
        _ctx: &'a mut Ctx,
        msg: RealtimeMsg,
        mode: PublishMode,
    ) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            tracing::debug!(event = ?msg.event, room = ?msg.room, ?mode, "publish_realtime dropped");
        })
    }

    fn emit<'a>(&'a self, _site: &'a Site, item: Realtime) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            tracing::debug!(event = %item.event, doctype = ?item.doctype, "after-commit realtime dropped");
        })
    }
}

static DISCARD_SINK: LazyLock<Arc<dyn RealtimeSink>> = LazyLock::new(|| Arc::new(DiscardSink));

/// The shared [`DiscardSink`].
pub fn discard_sink() -> Arc<dyn RealtimeSink> {
    DISCARD_SINK.clone()
}

async fn apply_invalidate(ctx: &mut Ctx, inv: Invalidate) {
    let site = &ctx.site;
    match inv {
        Invalidate::UserCache(user) => {
            crate::after_commit_cache::clear_user_cache(ctx, user.as_deref()).await
        }
        Invalidate::DoctypeCache(doctype) => {
            crate::after_commit_cache::clear_doctype_cache(ctx, doctype.as_deref()).await
        }
        Invalidate::Bus(msg) => {
            site.epochs.bump(msg.kind);
            if let Err(e) = site.cache.publish_invalidate(&msg).await {
                tracing::warn!(error = %e, kind = ?msg.kind, "after-commit invalidation publish failed");
            }
        }
        Invalidate::Keys(keys) => {
            let refs: Vec<&str> = keys.iter().map(String::as_str).collect();
            if let Err(e) = site.cache.delete(&refs).await {
                tracing::warn!(error = %e, "after-commit cache key deletion failed");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use karat_core::RequestHead;
    use karat_core::after_commit::AfterRollback;
    use std::path::PathBuf;

    fn ctx() -> Ctx {
        // A lazy pool never connects: commit/rollback without an open transaction does not touch the DB.
        let opts = sqlx::mysql::MySqlConnectOptions::new()
            .host("127.0.0.1")
            .port(1);
        let pool = sqlx::mysql::MySqlPoolOptions::new().connect_lazy_with(opts);
        let site = Arc::new(Site::with_memory_cache(
            "test.localhost",
            karat_core::SiteConfig::default(),
            pool,
        ));
        Ctx::new(
            site,
            RequestHead::for_test("POST", "/api/method/upload_file", &[]),
            Arc::new(karat_core::SystemClock),
            Arc::new(karat_core::SingleDoc::new("System Settings")),
        )
    }

    /// A temporary directory per test, deleted on drop.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "karat-http-after-commit-{tag}-{}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn apply_fs_delete_restore_move() {
        let dir = TempDir::new("apply");
        let new_file = dir.0.join("baru.txt");
        std::fs::write(&new_file, b"isi baru").unwrap();
        apply_fs(&FsUndo::Remove(new_file.clone())).unwrap();
        assert!(!new_file.exists());
        // A file that is already gone is not an error (`delete_file` checks `os.path.exists`).
        apply_fs(&FsUndo::Remove(new_file.clone())).unwrap();

        let edited = dir.0.join("lama.txt");
        std::fs::write(&edited, b"isi yang ditimpa transaksi").unwrap();
        apply_fs(&FsUndo::Restore {
            path: edited.clone(),
            bytes: b"isi lama".to_vec(),
        })
        .unwrap();
        assert_eq!(std::fs::read(&edited).unwrap(), b"isi lama");

        let private = dir.0.join("private.txt");
        apply_fs(&FsUndo::Move {
            from: edited.clone(),
            to: private.clone(),
        })
        .unwrap();
        assert!(!edited.exists());
        assert_eq!(std::fs::read(&private).unwrap(), b"isi lama");

        let missing = apply_fs(&FsUndo::Move {
            from: edited.clone(),
            to: private,
        })
        .unwrap_err();
        assert_eq!(missing.kind(), std::io::ErrorKind::NotFound);
    }

    /// `AfterRollback::Fs` is run by the runner after a rollback and dropped on commit; a failure is only logged.
    #[tokio::test]
    async fn run_ready_runs_file_actions_after_rollback() {
        let dir = TempDir::new("run");
        let rolled_back = dir.0.join("rollback.txt");
        let committed = dir.0.join("commit.txt");
        std::fs::write(&rolled_back, b"x").unwrap();
        std::fs::write(&committed, b"y").unwrap();

        let mut c = ctx();
        c.db.after_rollback(AfterRollback::Fs(FsUndo::Remove(committed.clone())));
        c.db.commit_and_chain().await.unwrap();
        c.db.after_rollback(AfterRollback::Fs(FsUndo::Remove(rolled_back.clone())));
        // An action that fails (the source does not exist) does not stop the next item.
        c.db.after_rollback(AfterRollback::Fs(FsUndo::Move {
            from: dir.0.join("tidak-ada.txt"),
            to: dir.0.join("tujuan.txt"),
        }));
        c.db.after_rollback(AfterRollback::Fs(FsUndo::Restore {
            path: committed.clone(),
            bytes: b"pulih".to_vec(),
        }));
        c.db.rollback_and_chain().await.unwrap();
        assert_eq!(c.db.after_commit_queue().ready_len(), 3);
        run_ready(&mut c, &job_ctx).await;
        assert_eq!(c.db.after_commit_queue().ready_len(), 0);
        assert!(!rolled_back.exists());
        assert_eq!(std::fs::read(&committed).unwrap(), b"pulih");
        assert!(!dir.0.join("tujuan.txt").exists());
    }

    fn rt_item(event: &str, name: &str) -> AfterCommit {
        AfterCommit::Realtime(Realtime {
            event: event.to_owned(),
            message: serde_json::json!({"doctype": "KT Simple", "name": name}),
            room: Some("doctype:KT Simple".to_owned()),
            user: None,
            doctype: None,
            docname: None,
        })
    }

    /// `_realtime_log`: `Realtime` items that are exactly the same in one batch appear only once; other items and the
    /// order stay.
    #[test]
    fn dedup_realtime_per_batch() {
        let out = dedup_realtime(vec![
            rt_item("list_update", "a"),
            AfterCommit::Invalidate(Invalidate::Keys(vec!["k".into()])),
            rt_item("list_update", "a"),
            rt_item("doc_update", "a"),
            rt_item("list_update", "b"),
            AfterCommit::Invalidate(Invalidate::Keys(vec!["k".into()])),
        ]);
        let shown: Vec<String> = out
            .iter()
            .map(|i| match i {
                AfterCommit::Realtime(r) => format!("{}:{}", r.event, r.message["name"]),
                other => format!("{other:?}").chars().take(10).collect(),
            })
            .collect();
        assert_eq!(
            shown,
            [
                "list_update:\"a\"",
                "Invalidate",
                "doc_update:\"a\"",
                "list_update:\"b\"",
                "Invalidate"
            ]
        );
    }

    /// M4-D10: `CommitFlush` publishes the ready `Realtime` items at that commit (dedup), postpones `Job` to
    /// `run_ready` at the end of the request (DEV-29); the next batch is deduplicated separately (the log is emptied at
    /// every commit).
    #[tokio::test]
    async fn commit_flush_publishes_realtime_and_defers_jobs() {
        let mut c = ctx();
        let sink = Arc::new(crate::bridge::tests::CountSink::default());
        c.ext.insert::<Arc<dyn RealtimeSink>>(sink.clone());
        let ran = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = ran.clone();
        c.db.after_commit(rt_item("list_update", "a"));
        c.db.after_commit(rt_item("list_update", "a"));
        c.db.after_commit(AfterCommit::Job(karat_core::after_commit::Job::new(
            "frappe.karat_test.flag",
            "Guest",
            move |_ctx: &mut Ctx| {
                Box::pin(async move {
                    flag.store(true, std::sync::atomic::Ordering::SeqCst);
                    Ok(())
                })
            },
        )));
        c.db.commit_and_chain().await.unwrap();
        CommitFlush.flush(&mut c).await;
        assert_eq!(sink.seen.lock().unwrap().len(), 1);
        assert_eq!(c.db.after_commit_queue().ready_len(), 0);
        assert!(!ran.load(std::sync::atomic::Ordering::SeqCst));

        c.db.after_commit(rt_item("list_update", "a"));
        c.db.commit_and_chain().await.unwrap();
        run_ready(&mut c, &job_ctx).await;
        assert!(ran.load(std::sync::atomic::Ordering::SeqCst));
        assert_eq!(sink.seen.lock().unwrap().len(), 2);
        assert!(c.ext.get::<DeferredJobs>().is_none());
    }

    /// G2A-1 (K-M5-34): in a job `Ctx`, `CommitFlush` also runs `Job` at that commit (upstream's
    /// `frappe.db.after_commit` callbacks per `frappe.db.commit()`), including a `Job` that the `Job` itself registers
    /// and that the runner commits; there are no `DeferredJobs` waiting for the end of the job.
    #[tokio::test]
    async fn commit_flush_in_job_ctx_runs_jobs_on_commit() {
        use karat_core::jobs::{JobEnvelope, JobId, QueueName};
        let mut c = ctx();
        let env = JobEnvelope {
            id: JobId("test.localhost||g2a1".into()),
            site: "test.localhost".into(),
            method: "frappe.desk.reportview.delete_bulk".into(),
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
        crate::after_commit_jobs::as_job_ctx(&mut c, &env);
        let order = Arc::new(std::sync::Mutex::new(Vec::<&str>::new()));
        let outer = order.clone();
        c.db.after_commit(AfterCommit::Job(karat_core::after_commit::Job::new(
            "frappe.karat_test.one",
            "Administrator",
            move |jctx: &mut Ctx| {
                Box::pin(async move {
                    outer.lock().unwrap().push("satu");
                    let inner = outer.clone();
                    jctx.db
                        .after_commit(AfterCommit::Job(karat_core::after_commit::Job::new(
                            "frappe.karat_test.two",
                            "Administrator",
                            move |_ctx: &mut Ctx| {
                                Box::pin(async move {
                                    inner.lock().unwrap().push("dua");
                                    Ok(())
                                })
                            },
                        )));
                    Ok(())
                })
            },
        )));
        c.db.commit_and_chain().await.unwrap();
        CommitFlush.flush(&mut c).await;
        assert_eq!(*order.lock().unwrap(), ["satu", "dua"]);
        assert!(c.ext.get::<DeferredJobs>().is_none());
        assert_eq!(c.db.after_commit_queue().ready_len(), 0);
    }

    /// Ready `Realtime` items are passed to the request's `RealtimeSink`; without an installed sink they are dropped
    /// without an error.
    #[tokio::test]
    async fn run_ready_forwards_realtime_to_sink() {
        let item = || {
            AfterCommit::Realtime(Realtime {
                event: "doc_update".to_owned(),
                message: serde_json::json!({"modified": "2026-12-11"}),
                room: None,
                user: None,
                doctype: Some("KT Simple".to_owned()),
                docname: Some("x".to_owned()),
            })
        };
        let mut c = ctx();
        c.db.after_commit(item());
        c.db.commit_and_chain().await.unwrap();
        run_ready(&mut c, &job_ctx).await;
        assert_eq!(c.db.after_commit_queue().ready_len(), 0);

        let sink = Arc::new(crate::bridge::tests::CountSink::default());
        c.ext.insert::<Arc<dyn RealtimeSink>>(sink.clone());
        c.db.after_commit(item());
        c.db.rollback_and_chain().await.unwrap();
        c.db.after_commit(item());
        c.db.commit_and_chain().await.unwrap();
        run_ready(&mut c, &job_ctx).await;
        assert_eq!(
            *sink.seen.lock().unwrap(),
            [("doc_update".to_owned(), PublishMode::AfterCommit)]
        );
    }
}
