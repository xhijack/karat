//! Runner antrean after-commit (M3-D4): menjalankan item [`AfterCommit`] yang sudah "siap" di `ctx.db` (lihat
//! `karat_core::after_commit`) setelah commit/rollback akhir request, sebelum respons dikirim.
//!
//! Upstream menjalankan `frappe.db.after_commit` tepat di setiap commit, dan job `enqueue_after_commit` di worker RQ
//! (`utils/background_jobs.py:enqueue`) beberapa saat setelah respons. Karat menjalankan semuanya di sini, sinkron,
//! dengan transaksi baru per job (DEV-29): isi DB akhirnya sama, yang berbeda hanya waktu. Job yang gagal hanya
//! dicatat dan tidak mengubah respons, sama dengan job RQ yang gagal di worker.
//!
//! - `Invalidate::Bus`: naikkan epoch L1 proses ini lalu publish ke `<db>|karat:invalidate` (M2-D4).
//! - `Invalidate::Keys`: hapus kunci Redis site (`frappe.cache.delete_value`).
//! - `Realtime`: [`crate::bridge::RealtimeSink::emit`] request ini (`flush_realtime_log` -> `emit_via_redis`,
//!   penerbit Redis `karat-realtime` yang didaftarkan `karat-cli`). Item yang sama persis dalam satu batch dibuang
//!   ([`dedup_realtime`], `_realtime_log` per transaksi `realtime/__init__.py:publish_realtime` 81-88).
//! - `Fs`: aksi berkas [`FsUndo`] (`File.on_rollback`, M4-D9), sinkron di thread blocking sebelum respons
//!   ([`apply_fs`]); kegagalan dicatat ke log dan Error Log deferred "Failed to run after transaction callback"
//!   ([`callback_failed`], G2A-3).
//! - `Job`: `Ctx` baru ([`job_ctx`]) sebagai user yang meng-enqueue, commit bila sukses, rollback bila gagal; antrean
//!   siap milik `Ctx` job ikut diproses (FIFO), dibatasi [`MAX_ITEMS`].
//! - `Enqueue` (M5-D1 a): envelope `enqueue_after_commit` didorong ke antrean lewat
//!   [`crate::after_commit_jobs::push_after_commit`] (badan S5/S10); seperti `Invalidate`, dijalankan juga di flush per
//!   commit ([`CommitFlush`]), sama dengan callback `frappe.db.after_commit` upstream. Push yang gagal menulis Error
//!   Log deferred "Failed to run after transaction callback" ([`callback_failed`], G2A-3).
//! - `Invalidate::UserCache`/`DoctypeCache` (M5-D11 a): pengulangan pembuangan cache sesudah commit/rollback lewat
//!   [`crate::after_commit_cache`] (badan S7).
//!
//! Juga implementasi bawaan dua kontrak M4 (M4-D1, M4-D10) yang dipasang [`crate::bridge::install`]: [`CommitFlush`]
//! (`Ctx::flush_after_commit`: item siap selain `Job` dijalankan saat commit itu, seperti
//! `database.py:Database.commit` 1224-1243 yang memanggil `after_commit.run()` dan `flush_realtime_log` tepat setelah
//! `COMMIT`; `Job` ditunda ke akhir request, DEV-29, kecuali di `Ctx` job yang menjalankan `Job` di commit itu juga,
//! G2A-1/K-M5-34) dan [`DiscardSink`] (`RealtimeSink` bila komposisi tidak mendaftarkan penerbit, mis. uji di luar
//! `karat-cli`).

use crate::bridge::RealtimeSink;
use crate::state::AppState;
use karat_core::after_commit::{AfterCommit, AfterCommitFlush, FsUndo, Invalidate, Realtime};
use karat_core::realtime::{PublishMode, RealtimeMsg};
use karat_core::{BoxFuture, Ctx, ExcType, FrappeError, Site};
use std::collections::VecDeque;
use std::path::Path;
use std::sync::{Arc, LazyLock, OnceLock};

/// Batas item per request (job yang terus meng-enqueue job lain tidak boleh berputar tanpa akhir).
pub const MAX_ITEMS: usize = 1000;

/// `Ctx` job: site, request, jam, System Settings, bahasa, dan IP dari request; user = user yang meng-enqueue
/// (`user_type` request dipakai bila user sama); transaksi dan pesan baru.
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
    // Mode maintenance baca-saja (S21, `app.py:setup_read_only_mode`): callback upstream berjalan di koneksi request
    // yang transaksinya tetap baca-saja.
    crate::pipeline::inherit_read_only(ctx, &mut job);
    job
}

/// `Job` siap yang ditunda [`CommitFlush`] ke akhir request (DEV-29), disimpan di `ctx.ext` sampai [`run_ready`].
#[derive(Debug, Default)]
struct DeferredJobs(Vec<AfterCommit>);

/// Ambil `Job` yang ditunda [`CommitFlush`] di `ctx` (urutan sisip).
fn take_deferred(ctx: &mut Ctx) -> Vec<AfterCommit> {
    ctx.ext
        .remove::<DeferredJobs>()
        .map(|d| d.0)
        .unwrap_or_default()
}

/// Dedup `_realtime_log` (`realtime/__init__.py:publish_realtime` 81-88: `params = [event, message, room]`, ditambah
/// hanya bila belum ada; log dikosongkan setiap commit dan rollback). Satu batch = item yang menjadi siap sejak flush
/// terakhir; item `Realtime` yang sama persis dengan item sebelumnya di batch dibuang, item lain tidak tersentuh.
/// Item dari `karat-realtime` sudah ber-room teresolusi (`user`/`doctype`/`docname` kosong), jadi kesamaan struct
/// sama dengan kesamaan `[event, message, room]` (`dict ==` Python tidak peduli urutan key, begitu juga `Map`).
///
/// Pendekatan: commit tengah request yang tidak disusul `Ctx::flush_after_commit` menggabungkan batch-nya dengan
/// batch berikutnya, sehingga event identik dari dua transaksi berbeda hanya terbit sekali (upstream dua kali).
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

/// Jalankan satu item selain `Job`.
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
            tracing::error!(method = %job.method(), "job after-commit di luar runner dibuang");
        }
    }
}

/// Jalankan antrean siap `ctx.db` sampai habis, didahului `Job` yang ditunda [`CommitFlush`]. `make_ctx(ctx, user)`
/// membangun `Ctx` untuk setiap job.
pub async fn run_ready(ctx: &mut Ctx, make_ctx: &(dyn Fn(&Ctx, &str) -> Ctx + Send + Sync)) {
    let mut queue: VecDeque<AfterCommit> = take_deferred(ctx).into();
    queue.extend(dedup_realtime(ctx.db.take_ready()));
    let mut done = 0usize;
    while let Some(item) = queue.pop_front() {
        if done >= MAX_ITEMS {
            tracing::error!(
                dropped = queue.len() + 1,
                "antrean after-commit melewati batas {MAX_ITEMS} item; sisanya dibuang"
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
                            tracing::error!(method = %method, error = %e, "commit job after-commit gagal");
                        }
                    }
                    Err(err) => {
                        tracing::error!(
                            method = %method,
                            exc_type = err.exc.name(),
                            error = %err,
                            "job after-commit gagal"
                        );
                        if let Err(e) = jctx.db.rollback_and_chain().await {
                            tracing::error!(method = %method, error = %e, "rollback job after-commit gagal");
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

/// [`job_ctx`] dengan jembatan `parent` diwarisi ([`crate::after_commit_jobs::inherit_bridges`]): pembangun `Ctx`
/// item `Job` bagi pemanggil tanpa `AppState` ([`CommitFlush`] di `Ctx` job), setara pembangun [`run_ready_in`].
pub fn bridged_job_ctx(parent: &Ctx, user: &str) -> Ctx {
    let mut job = job_ctx(parent, user);
    crate::after_commit_jobs::inherit_bridges(parent, &mut job);
    job
}

/// [`run_ready`] dengan `Ctx` job berjembatan `karat-http` (sama dengan `pipeline.rs:cycle`).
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

/// Jalankan satu [`FsUndo`] dengan I/O blocking (`File.on_rollback`, `core/doctype/file/file.py` 328-360):
///
/// - `Remove`: `_delete_file_on_disk` -> `delete_file_from_filesystem` (`file.py` 709-724, 1009-1015) ->
///   `core/doctype/file/utils.py:delete_file` (`os.path.exists` lalu `os.remove`); berkas yang sudah hilang bukan galat.
/// - `Restore`: `open(path, "wb+")`, tulis isi lama, `os.fsync`.
/// - `Move`: `shutil.move(new, old)`: `rename`, atau salin lalu hapus bila beda filesystem.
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

/// `shutil.move(src, dst)` untuk berkas biasa: `os.rename`, cadangan `copy2` + `unlink` lintas filesystem.
fn move_file(from: &Path, to: &Path) -> std::io::Result<()> {
    match std::fs::rename(from, to) {
        Err(e) if e.kind() == std::io::ErrorKind::CrossesDevices => {
            std::fs::copy(from, to)?;
            std::fs::remove_file(from)
        }
        other => other,
    }
}

/// [`apply_fs`] di thread blocking; kegagalan dicatat ke log dan Error Log deferred ([`callback_failed`]; callback
/// yang gagal tidak mengubah respons, `database.py:run_after_transaction_callbacks`).
async fn apply_fs_logged(ctx: &mut Ctx, undo: FsUndo) {
    let shown = format!("{undo:?}");
    let shown = shown.chars().take(300).collect::<String>();
    let err = match tokio::task::spawn_blocking(move || apply_fs(&undo)).await {
        Ok(Ok(())) => return,
        Ok(Err(e)) => {
            tracing::error!(error = %e, aksi = %shown, "aksi berkas after-rollback gagal");
            let exc = if e.kind() == std::io::ErrorKind::NotFound {
                ExcType::FileNotFoundError
            } else {
                ExcType::OSError
            };
            FrappeError::new(exc, format!("{e}: {shown}"))
        }
        Err(e) => {
            tracing::error!(error = %e, aksi = %shown, "aksi berkas after-rollback gagal (task)");
            FrappeError::internal(e)
        }
    };
    callback_failed(ctx, &err).await;
}

/// Judul Error Log callback after-commit/after-rollback yang gagal (`database.py:run_after_transaction_callbacks`
/// 1246-1258: `frappe.log_error("Failed to run after transaction callback", defer_insert=True)`).
pub const CALLBACK_ERROR_TITLE: &str = "Failed to run after transaction callback";

/// Penulis Error Log deferred [`CALLBACK_ERROR_TITLE`] milik `karat-doc` (penulis Error Log tunggal, M5-D16 a),
/// didaftarkan komposisi lewat [`register_callback_error_log`] (`karat_doc::error_log::register`): `karat-doc`
/// bergantung pada crate ini, jadi tidak bisa dipanggil langsung (pola `pipeline::register_error_snapshot`).
pub type CallbackErrorLogFn = for<'a> fn(&'a mut Ctx, &'a FrappeError) -> BoxFuture<'a, ()>;

static CALLBACK_ERROR_LOG: OnceLock<CallbackErrorLogFn> = OnceLock::new();

/// Daftarkan penulis Error Log callback yang gagal (sekali per proses; panggilan berikutnya diabaikan).
pub fn register_callback_error_log(f: CallbackErrorLogFn) {
    let _ = CALLBACK_ERROR_LOG.set(f);
}

/// Callback after-commit/after-rollback yang gagal (G2A-3, K-M5-34): Error Log deferred [`CALLBACK_ERROR_TITLE`]
/// lewat penulis terdaftar, di `Ctx` yang menjalankan antrean (metadata `http_request` atau `background_job`).
/// Dipakai lengan `Enqueue` (push `enqueue_after_commit` gagal) dan `Fs` (`File.on_rollback`); lengan `Job` tetap
/// hanya log (DEV-29), lengan `Invalidate` hanya WARN, `Realtime` ditelan seperti `emit_via_redis`. Tanpa penulis
/// terdaftar (uji crate ini tanpa komposisi) hanya log tracing pemanggil.
pub async fn callback_failed(ctx: &mut Ctx, err: &FrappeError) {
    if let Some(f) = CALLBACK_ERROR_LOG.get().copied() {
        f(ctx, err).await;
    }
}

/// Penjalan flush per commit (`Ctx::flush_after_commit`, M4-D10): `database.py:Database.commit` (1224-1243) memanggil
/// `after_commit.run()` lalu `flush_realtime_log()` tepat setelah `COMMIT`, sehingga `progress` (langsung) dan
/// `list_update` (after-commit) `delete_bulk` berselang-seling. Item siap batch ini di-dedup ([`dedup_realtime`]);
/// `Realtime`, `Invalidate`, `Enqueue`, dan `Fs` dijalankan saat itu, `Job` ditunda ke [`run_ready`] di akhir request
/// (DEV-29).
///
/// Di `Ctx` job (`Ctx::job` terisi: worker `karat worker` dan job antrean Inline) `Job` ikut dijalankan saat commit itu
/// lewat [`run_ready`] dengan [`bridged_job_ctx`] (G2A-1, K-M5-34): upstream menjalankan callback
/// `frappe.db.after_commit` (`File._delete_file_on_disk`) di setiap `frappe.db.commit()` job, dan `Ctx` job tidak
/// punya "akhir request" yang pasti tercapai. Tanpa ini berkas dokumen yang sudah ter-commit `delete_bulk` tertinggal
/// di disk (yatim) bila job terputus sesudah commit tengah: diulang reaper, `delete_doc` atas nama yang sudah terhapus
/// tidak memanggil `on_trash` lagi.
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

/// [`CommitFlush`] bersama (dipasang [`crate::bridge::install`] di setiap request tanpa alokasi baru).
pub fn commit_flush() -> Arc<dyn AfterCommitFlush> {
    COMMIT_FLUSH.clone()
}

/// [`RealtimeSink`] bawaan bila komposisi tidak mendaftarkan penerbit: semua penerbitan dibuang. Hanya terjangkau
/// uji dan router yang dirakit tanpa `karat-cli`; `karat-cli` selalu mendaftarkan penerbit Redis `karat-realtime`
/// lewat `Registry::realtime_sink` (FR-RT-3), jadi bukan stub perilaku upstream.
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
            tracing::debug!(event = ?msg.event, room = ?msg.room, ?mode, "publish_realtime dibuang");
        })
    }

    fn emit<'a>(&'a self, _site: &'a Site, item: Realtime) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            tracing::debug!(event = %item.event, doctype = ?item.doctype, "realtime after-commit dibuang");
        })
    }
}

static DISCARD_SINK: LazyLock<Arc<dyn RealtimeSink>> = LazyLock::new(|| Arc::new(DiscardSink));

/// [`DiscardSink`] bersama.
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
                tracing::warn!(error = %e, kind = ?msg.kind, "publish invalidasi after-commit gagal");
            }
        }
        Invalidate::Keys(keys) => {
            let refs: Vec<&str> = keys.iter().map(String::as_str).collect();
            if let Err(e) = site.cache.delete(&refs).await {
                tracing::warn!(error = %e, "hapus kunci cache after-commit gagal");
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
        // Pool lazy tidak pernah tersambung: commit/rollback tanpa transaksi terbuka tidak menyentuh DB.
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

    /// Direktori sementara per uji, dihapus saat drop.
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
    fn apply_fs_hapus_pulihkan_pindah() {
        let dir = TempDir::new("apply");
        let new_file = dir.0.join("baru.txt");
        std::fs::write(&new_file, b"isi baru").unwrap();
        apply_fs(&FsUndo::Remove(new_file.clone())).unwrap();
        assert!(!new_file.exists());
        // Berkas yang sudah hilang bukan galat (`delete_file` memeriksa `os.path.exists`).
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

    /// `AfterRollback::Fs` dijalankan runner setelah rollback dan dibuang saat commit; kegagalan hanya dicatat.
    #[tokio::test]
    async fn run_ready_menjalankan_aksi_berkas_setelah_rollback() {
        let dir = TempDir::new("run");
        let rolled_back = dir.0.join("rollback.txt");
        let committed = dir.0.join("commit.txt");
        std::fs::write(&rolled_back, b"x").unwrap();
        std::fs::write(&committed, b"y").unwrap();

        let mut c = ctx();
        c.db.after_rollback(AfterRollback::Fs(FsUndo::Remove(committed.clone())));
        c.db.commit_and_chain().await.unwrap();
        c.db.after_rollback(AfterRollback::Fs(FsUndo::Remove(rolled_back.clone())));
        // Aksi yang gagal (sumber tidak ada) tidak menghentikan item berikutnya.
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

    /// `_realtime_log`: item `Realtime` yang sama persis dalam satu batch hanya sekali; item lain dan urutan tetap.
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

    /// M4-D10: `CommitFlush` menerbitkan item `Realtime` siap saat commit itu (dedup), menunda `Job` ke `run_ready`
    /// akhir request (DEV-29); batch berikutnya di-dedup terpisah (log dikosongkan setiap commit).
    #[tokio::test]
    async fn commit_flush_menerbitkan_realtime_dan_menunda_job() {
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

    /// G2A-1 (K-M5-34): di `Ctx` job `CommitFlush` menjalankan `Job` saat commit itu juga (callback
    /// `frappe.db.after_commit` upstream per `frappe.db.commit()`), termasuk `Job` yang didaftarkan `Job` itu dan
    /// di-commit runner; tidak ada `DeferredJobs` yang menunggu akhir job.
    #[tokio::test]
    async fn commit_flush_di_ctx_job_menjalankan_job_saat_commit() {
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
            kwargs: serde_json::Map::new(),
        };
        crate::after_commit_jobs::as_job_ctx(&mut c, &env);
        let order = Arc::new(std::sync::Mutex::new(Vec::<&str>::new()));
        let outer = order.clone();
        c.db.after_commit(AfterCommit::Job(karat_core::after_commit::Job::new(
            "frappe.karat_test.satu",
            "Administrator",
            move |jctx: &mut Ctx| {
                Box::pin(async move {
                    outer.lock().unwrap().push("satu");
                    let inner = outer.clone();
                    jctx.db
                        .after_commit(AfterCommit::Job(karat_core::after_commit::Job::new(
                            "frappe.karat_test.dua",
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

    /// Item `Realtime` siap diteruskan ke `RealtimeSink` request; tanpa sink terpasang dibuang tanpa galat.
    #[tokio::test]
    async fn run_ready_meneruskan_realtime_ke_sink() {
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
