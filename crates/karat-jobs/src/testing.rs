//! Bantuan uji antrean Inline untuk semua tahap (docs/m5/interfaces.md bagian 1, M5-D1 a): tahap lain bisa
//! meng-enqueue sejak gelombang 1 dan menjalankan job-nya di uji tanpa worker.
//!
//! Job berjalan di `Ctx` baru dengan transaksi baru (koneksi lain, seperti worker upstream), jadi data yang dibaca job
//! harus sudah di-commit `Ctx` uji; job yang di-enqueue dari transaksi yang belum di-commit masih tertunda (atau dibuang
//! bila rollback). Uji yang tidak ingin commit memakai `EnqueueRequest { now: true, .. }` (langsung di transaksi
//! pemanggil).

use crate::inline::{InlinePending, InlineQueue, job_ctx_maker};
use karat_core::jobs::{JobQueue, queue_missing};
use karat_core::{Ctx, FrappeResult};
use karat_http::registry::Registry;
use std::sync::Arc;

/// Pasang [`InlineQueue`] berisi job terdaftar di `reg` ke `ctx.ext` (pengganti `bridge::install` untuk `Ctx` uji di
/// luar pipeline), sebagai `Arc<dyn JobQueue>` dan sebagai `Arc<InlineQueue>` (dibaca [`drain`] untuk menghitung job).
/// Mengembalikan antreannya untuk pemeriksaan (`InlineQueue::queued`, `InlineQueue::executed`).
pub fn install(ctx: &mut Ctx, reg: &Registry) -> Arc<InlineQueue> {
    let q = Arc::new(InlineQueue::from_registry(reg, 1));
    ctx.ext.insert::<Arc<dyn JobQueue>>(q.clone());
    ctx.ext.insert(q.clone());
    q
}

fn executed(ctx: &Ctx) -> usize {
    ctx.ext
        .get::<Arc<InlineQueue>>()
        .map_or(0, |q| q.executed(&ctx.site.name))
}

/// Jalankan semua job antrean Inline milik site `ctx` sampai kosong; kembalikan jumlah job yang dijalankan.
///
/// Urutan sama dengan runner request `karat-http`: item after-commit yang sudah siap di `ctx.db` (sesudah
/// `commit_and_chain`/`rollback_and_chain`) dijalankan dulu (`karat_http::after_commit::run_ready`: `Enqueue` didorong
/// lalu dijalankan, juga `Realtime`/`Invalidate`/`Job`), lalu sisa job antre site (mis. yang didorong langsung lewat
/// `JobQueue::push`). Job bertingkat (enqueue dari dalam job) ikut dijalankan. Tanpa `JobQueue` terpasang: galat
/// komposisi `queue_missing`. Jumlah job dihitung lewat antrean yang dipasang [`install`] (antrean dari
/// `bridge::install` saja: job tetap dijalankan, hasil 0); antrean selain Inline (Redis S10) tidak menjalankan apa pun
/// di sini. Bila tidak ada lagi item after-commit tertunda, catatan dedup "menunggu commit" `ctx` dikosongkan.
pub async fn drain(ctx: &mut Ctx) -> FrappeResult<usize> {
    let Some(queue) = ctx.ext.get::<Arc<dyn JobQueue>>().cloned() else {
        return Err(queue_missing("karat_jobs::testing::drain"));
    };
    let before = executed(ctx);
    karat_http::after_commit::run_ready(ctx, &job_ctx_maker).await;
    queue.after_push(ctx).await;
    if ctx.db.after_commit_queue().pending_len() == 0 {
        ctx.ext.remove::<InlinePending>();
    }
    Ok(executed(ctx).saturating_sub(before))
}
