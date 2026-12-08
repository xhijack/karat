//! Runner antrean after-commit (M3-D4): menjalankan item [`AfterCommit`] yang sudah "siap" di `ctx.db` (lihat
//! `karat_core::after_commit`) setelah commit/rollback akhir request, sebelum respons dikirim.
//!
//! Upstream menjalankan `frappe.db.after_commit` tepat di setiap commit, dan job `enqueue_after_commit` di worker RQ
//! (`utils/background_jobs.py:enqueue`) beberapa saat setelah respons. Karat menjalankan semuanya di sini, sinkron,
//! dengan transaksi baru per job (DEV-24): isi DB akhirnya sama, yang berbeda hanya waktu. Job yang gagal hanya
//! dicatat dan tidak mengubah respons, sama dengan job RQ yang gagal di worker.
//!
//! - `Invalidate::Bus`: naikkan epoch L1 proses ini lalu publish ke `<db>|karat:invalidate` (M2-D4).
//! - `Invalidate::Keys`: hapus kunci Redis site (`frappe.cache.delete_value`).
//! - `Realtime`: dibuang sampai M4 (S-DOC-09).
//! - `Job`: `Ctx` baru ([`job_ctx`]) sebagai user yang meng-enqueue, commit bila sukses, rollback bila gagal; antrean
//!   siap milik `Ctx` job ikut diproses (FIFO), dibatasi [`MAX_ITEMS`].

use crate::state::AppState;
use karat_core::after_commit::{AfterCommit, Invalidate};
use karat_core::{Ctx, Site};
use std::collections::VecDeque;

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
    job
}

/// Jalankan antrean siap `ctx.db` sampai habis. `make_ctx(ctx, user)` membangun `Ctx` untuk setiap job.
pub async fn run_ready(ctx: &mut Ctx, make_ctx: &(dyn Fn(&Ctx, &str) -> Ctx + Send + Sync)) {
    let mut queue: VecDeque<AfterCommit> = ctx.db.take_ready().into();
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
            AfterCommit::Invalidate(inv) => apply_invalidate(&ctx.site, inv).await,
            AfterCommit::Realtime(rt) => {
                // STUB S-DOC-09: publish_realtime after_commit tidak dikirim sampai M4 (FR-RT).
                tracing::debug!(event = %rt.event, doctype = ?rt.doctype, "realtime after-commit dibuang");
            }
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
                queue.extend(jctx.db.take_ready());
            }
        }
    }
}

/// [`run_ready`] dengan `Ctx` job berjembatan `karat-http` (sama dengan `pipeline.rs:cycle`).
pub(crate) async fn run_ready_in(state: &AppState, ctx: &mut Ctx) {
    if ctx.db.after_commit_queue().ready_len() == 0 {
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

async fn apply_invalidate(site: &Site, inv: Invalidate) {
    match inv {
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
