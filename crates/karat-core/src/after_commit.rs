//! Antrean efek setelah commit/rollback (M3-D4, gaps G7): padanan `frappe.db.after_commit`/`after_rollback`
//! (`database/database.py` 132–133, `commit` 1232–1279, `utils/callbacks.py:CallbackManager`) dan
//! `frappe.enqueue(..., enqueue_after_commit=True)`.
//!
//! Antrean menempel ke [`crate::Tx`]: [`crate::Tx::commit_and_chain`] memindahkan antrean tertunda ke daftar "siap",
//! [`crate::Tx::rollback_and_chain`] membuangnya (dan menyiapkan item [`AfterRollback`]). Akibatnya commit/rollback di
//! tengah handler (`delete_bulk`, login, CSRF `/desk`) otomatis benar: item yang sudah commit tetap jalan, item yang
//! di-rollback hilang. Daftar siap dijalankan runner `karat-http` (`after_commit.rs`) sebelum respons dikirim:
//! `Invalidate` dan `Job` (DEV-29), `Realtime` dibuang sampai M4 (S-DOC-09).

use crate::BoxFuture;
use crate::cache::Invalidation;
use crate::ctx::Ctx;
use crate::error::FrappeResult;
use serde_json::Value as Json;
use std::borrow::Cow;
use std::fmt;

/// Badan job: berjalan dengan `Ctx` baru (transaksi baru) milik runner.
pub type JobFn =
    Box<dyn for<'a> FnOnce(&'a mut Ctx) -> BoxFuture<'a, FrappeResult<()>> + Send + Sync>;

/// Job yang upstream enqueue setelah commit (mis. `frappe.model.delete_doc.delete_dynamic_links`). Karat
/// menjalankannya sinkron setelah commit, sebelum respons, di transaksi baru (DEV-29).
pub struct Job {
    method: Cow<'static, str>,
    user: String,
    run: JobFn,
}

impl Job {
    /// `method`: path upstream (untuk log); `user`: user yang meng-enqueue (`frappe.enqueue(..., user=
    /// frappe.session.user)`), job berjalan sebagai user ini.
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

/// `frappe.publish_realtime(..., after_commit=True)` (`realtime/__init__.py`). Dibuang runner sampai M4.
#[derive(Debug, Clone, PartialEq)]
pub struct Realtime {
    pub event: String,
    pub message: Json,
    pub room: Option<String>,
    pub user: Option<String>,
    pub doctype: Option<String>,
    pub docname: Option<String>,
}

/// Invalidasi cache setelah transaksi selesai.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Invalidate {
    /// M2-D4: naikkan epoch L1 jenis ini di proses ini, lalu publish ke kanal `<db>|karat:invalidate`.
    Bus(Invalidation),
    /// `frappe.cache.delete_value(keys)`: hapus kunci Redis site (tanpa prefix `<db>|`).
    Keys(Vec<String>),
}

/// Item yang dijalankan setelah commit.
#[derive(Debug)]
pub enum AfterCommit {
    Realtime(Realtime),
    Job(Job),
    Invalidate(Invalidate),
}

/// Item yang dijalankan setelah rollback (`frappe.db.after_rollback`, mis. `cache_manager.clear_doctype_cache`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AfterRollback {
    Invalidate(Invalidate),
}

impl From<AfterRollback> for AfterCommit {
    fn from(item: AfterRollback) -> Self {
        match item {
            AfterRollback::Invalidate(i) => AfterCommit::Invalidate(i),
        }
    }
}

/// Antrean per transaksi request: tertunda (menunggu commit/rollback) dan siap (menunggu runner).
#[derive(Debug, Default)]
pub struct AfterCommitQueue {
    pending: Vec<AfterCommit>,
    pending_rollback: Vec<AfterRollback>,
    ready: Vec<AfterCommit>,
}

impl AfterCommitQueue {
    /// `frappe.db.after_commit.add(..)`: tertunda sampai commit berikutnya.
    pub fn push(&mut self, item: AfterCommit) {
        self.pending.push(item);
    }

    /// `frappe.db.after_rollback.add(..)`: tertunda sampai rollback berikutnya.
    pub fn push_rollback(&mut self, item: AfterRollback) {
        self.pending_rollback.push(item);
    }

    /// Commit berhasil: tertunda menjadi siap (urutan sisip), callback rollback dibuang (`after_rollback.reset()`).
    pub fn on_commit(&mut self) {
        self.ready.append(&mut self.pending);
        self.pending_rollback.clear();
    }

    /// Rollback (atau commit gagal): tertunda dibuang (`after_commit.reset()`), callback rollback menjadi siap.
    pub fn on_rollback(&mut self) {
        self.pending.clear();
        self.ready
            .extend(self.pending_rollback.drain(..).map(AfterCommit::from));
    }

    /// Ambil semua item siap (FIFO).
    pub fn take_ready(&mut self) -> Vec<AfterCommit> {
        std::mem::take(&mut self.ready)
    }

    /// Item tertunda (commit dan rollback).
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
                AfterCommit::Realtime(r) => format!("rt:{}", r.event),
            })
            .collect()
    }

    #[test]
    fn commit_memindah_tertunda_ke_siap() {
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
    fn rollback_membuang_tertunda_dan_menyiapkan_after_rollback() {
        let mut q = AfterCommitQueue::default();
        q.push(job("a"));
        q.push_rollback(AfterRollback::Invalidate(Invalidate::Bus(
            Invalidation::new(CacheKind::Meta),
        )));
        q.on_rollback();
        assert_eq!(names(&q.take_ready()), ["bus:Meta"]);
        assert_eq!(q.pending_len(), 0);
    }

    /// Commit di tengah handler: item sebelum commit tetap siap walau rollback akhir membuang item sesudahnya.
    #[test]
    fn commit_di_tengah_lalu_rollback() {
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

    #[test]
    fn job_debug_tanpa_badan() {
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
