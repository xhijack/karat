//! Lengan [`AfterCommit::Enqueue`](karat_core::after_commit::AfterCommit::Enqueue) runner after-commit (M5-D1 a):
//! `frappe.enqueue(..., enqueue_after_commit=True)` (`utils/background_jobs.py:enqueue` langkah 13) mendorong job ke
//! antrean tepat sesudah commit (`frappe.db.after_commit.add(enqueue_call)`), tanpa cek dedup/ukuran antrean ulang.
//!
//! Kerangka S1; badan milik S5 (gelombang 1) lalu S10 (antrean Redis). Bawaan kerangka: envelope didorong ke
//! [`JobQueue`] di `ctx.ext` bila ada; tanpa antrean terpasang item dicatat lalu dibuang (belum ada pemakai yang
//! mengantre `AfterCommit::Enqueue` sebelum S5). Kegagalan dicatat, tidak dilempar, seperti callback after-commit lain
//! (`database.py:run_after_transaction_callbacks`).

use karat_core::Ctx;
use karat_core::jobs::{JobEnvelope, JobQueue};
use std::sync::Arc;

/// Dorong `env` ke antrean site `ctx` (dipanggil runner [`crate::after_commit`] saat item menjadi siap).
pub async fn push_after_commit(ctx: &mut Ctx, env: JobEnvelope) {
    let queue = ctx.ext.get::<Arc<dyn JobQueue>>().cloned();
    let Some(queue) = queue else {
        tracing::error!(
            method = %env.method,
            job_id = %env.id,
            "enqueue_after_commit tanpa JobQueue terpasang; job dibuang"
        );
        return;
    };
    let method = env.method.clone();
    if let Err(e) = queue.push(&ctx.site, env).await {
        tracing::error!(method = %method, error = %e, "dorong job enqueue_after_commit gagal");
    }
}
