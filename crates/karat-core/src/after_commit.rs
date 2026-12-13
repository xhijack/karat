//! Antrean efek setelah commit/rollback (M3-D4, gaps G7): padanan `frappe.db.after_commit`/`after_rollback`
//! (`database/database.py` 132–133, `commit` 1232–1279, `utils/callbacks.py:CallbackManager`) dan
//! `frappe.enqueue(..., enqueue_after_commit=True)`.
//!
//! Antrean menempel ke [`crate::Tx`]: [`crate::Tx::commit_and_chain`] memindahkan antrean tertunda ke daftar "siap",
//! [`crate::Tx::rollback_and_chain`] membuangnya (dan menyiapkan item [`AfterRollback`]). Akibatnya commit/rollback di
//! tengah handler (`delete_bulk`, login, CSRF `/desk`) otomatis benar: item yang sudah commit tetap jalan, item yang
//! di-rollback hilang. Daftar siap dijalankan runner `karat-http` (`after_commit.rs`) sebelum respons dikirim:
//! `Invalidate` dan `Job` (DEV-29), aksi berkas `Fs` (M4-D9), `Realtime` lewat `RealtimeSink` (penerbit Redis
//! `karat-realtime` S12; tanpa pendaftaran, di uji, dibuang).
//!
//! Kontrak M4 (M4-D1, rencana M4 S1):
//!
//! - [`FsUndo`]: aksi berkas `File.on_rollback` (`core/doctype/file/file.py` 328-360) sebagai
//!   [`AfterRollback::Fs`]; saat rollback menjadi [`AfterCommit::Fs`] yang dijalankan runner. Juga boleh diantre
//!   langsung sebagai [`AfterCommit::Fs`] untuk aksi berkas setelah commit yang tidak butuh DB.
//! - [`AfterCommitFlush`] dan `Ctx::flush_after_commit` (M4-D10): titik flush item siap di setiap commit tengah
//!   handler (`database.py:Database.commit` 1224-1243 menjalankan `after_commit` di setiap commit). Bawaan no-op; S12
//!   mengisi badannya, S9 memanggilnya di `delete_bulk`.

use crate::BoxFuture;
use crate::cache::Invalidation;
use crate::ctx::Ctx;
use crate::error::FrappeResult;
use crate::jobs::JobEnvelope;
use serde_json::Value as Json;
use std::borrow::Cow;
use std::fmt;
use std::path::PathBuf;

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

/// `frappe.publish_realtime(..., after_commit=True)` (`realtime/__init__.py`). Diterbitkan runner lewat
/// `karat_http::bridge::RealtimeSink::emit` (penerbit Redis S12; tanpa pendaftaran dibuang).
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
    /// Pengulangan `frappe.cache_manager.clear_user_cache(user)` (`cache_manager.py` 92-106) sesudah commit dan
    /// sesudah rollback (M5-D11 a); `None` = semua user (`clear_user_cache()` tanpa argumen, `clear_user_cache_all`).
    /// Dijalankan runner `karat-http` lewat `after_commit_cache::clear_user_cache` (badan S7).
    UserCache(Option<String>),
    /// Pengulangan `frappe.cache_manager.clear_doctype_cache(doctype)` (`cache_manager.py` 132-144) sesudah commit
    /// dan sesudah rollback (M5-D11 a); `None` = semua DocType. Lewat `after_commit_cache::clear_doctype_cache`
    /// (badan S7).
    DoctypeCache(Option<String>),
}

/// Aksi berkas yang mengembalikan disk ke keadaan sebelum transaksi (`File.on_rollback`,
/// `core/doctype/file/file.py` 328-360; M4-D9, files.md 7.1 butir 5). Dijalankan runner `karat-http` secara sinkron
/// sebelum respons, urut antrean; kegagalan hanya dicatat, seperti callback yang gagal di
/// `database.py:run_after_transaction_callbacks` (transaksi sudah selesai, respons tidak berubah).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FsUndo {
    /// `flags.new_file`: berkas yang baru ditulis dihapus (`_delete_file_on_disk` -> `delete_file`: hanya bila ada,
    /// berkas yang sudah hilang bukan galat).
    Remove(PathBuf),
    /// `flags.original_content`: isi lama ditulis ulang (`open(path, "wb+")`, `write`, `os.fsync`).
    Restore { path: PathBuf, bytes: Vec<u8> },
    /// `flags.original_path`: pemindahan publik/privat dibatalkan, `shutil.move(new, old)` (`from` = path baru,
    /// `to` = path lama).
    Move { from: PathBuf, to: PathBuf },
}

/// Item yang dijalankan setelah commit.
#[derive(Debug)]
pub enum AfterCommit {
    Realtime(Realtime),
    /// Callback in-process sesudah commit (DEV-29; `frappe.db.after_commit.add(fn)`). Tetap ada di M5 supaya
    /// pemakainya tidak disentuh di gelombang 1 (M5-D1 a); job antrean nyata memakai [`AfterCommit::Enqueue`].
    Job(Job),
    /// `frappe.enqueue(..., enqueue_after_commit=True)` (`background_jobs.py:enqueue` langkah 13, M5-D1 a): envelope
    /// yang sudah divalidasi saat enqueue dipanggil, didorong ke antrean sesudah commit tanpa cek ulang (V1); dibuang
    /// saat rollback. Runner `karat-http` meneruskannya ke `after_commit_jobs::push_after_commit` (badan S5).
    Enqueue(JobEnvelope),
    Invalidate(Invalidate),
    /// Aksi berkas (M4-D9): hasil [`AfterRollback::Fs`] saat rollback, atau aksi berkas setelah commit.
    Fs(FsUndo),
}

/// Item yang dijalankan setelah rollback (`frappe.db.after_rollback`, mis. `cache_manager.clear_doctype_cache`,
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

/// Penjalan item siap di setiap commit tengah handler (M4-D10): `database.py:Database.commit` (1224-1243) menjalankan
/// `after_commit` tepat setelah `COMMIT`, sehingga `progress` dan `list_update` `delete_bulk` berselang-seling seperti
/// oracle. Dipasang pipeline `karat-http` di `ctx.ext` sebagai `Arc<dyn AfterCommitFlush>` dan dipanggil lewat
/// `Ctx::flush_after_commit` sesudah `ctx.db.commit_and_chain()`.
///
/// Implementasi bawaan (`karat_http::after_commit::CommitFlush`, gelombang 1) no-op: item siap tetap dijalankan
/// runner di akhir request. S12 mengisi badannya (item `Realtime` dan `Invalidate` yang sudah siap diterbitkan saat
/// itu; `Job` tetap di akhir request, DEV-29). Kegagalan dicatat, tidak dilempar
/// (`database.py:run_after_transaction_callbacks`).
pub trait AfterCommitFlush: Send + Sync + 'static {
    fn flush<'a>(&'a self, ctx: &'a mut Ctx) -> BoxFuture<'a, ()>;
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

    /// `File.on_rollback` (M4-D9): aksi berkas hanya siap saat rollback (urutan antrean, bersama invalidasi), dibuang
    /// saat commit; [`AfterCommit::Fs`] langsung siap saat commit.
    #[test]
    fn aksi_berkas_saat_rollback() {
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

    /// M5-D1 a, M5-D11 a: `Enqueue` ikut aturan `after_commit` (siap saat commit, dibuang saat rollback);
    /// `UserCache`/`DoctypeCache` boleh diantre untuk kedua sisi.
    #[test]
    fn enqueue_dan_invalidasi_cache_m5() {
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
