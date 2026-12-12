//! Task yang dipisah dari koneksi tetapi wajib selesai sebelum proses berhenti (NFR-3, temuan review RF2-4).
//!
//! Upstream adalah aplikasi WSGI di bawah gunicorn: siklus request (`app.py:application`) dan callback
//! `request.after_response` (`app.py:after_response_wrapper` -> `run_after_response_callbacks`, mis.
//! `Session.update` dari `sync_database`) berjalan di `ClosingIterator` request, dan graceful shutdown gunicorn
//! menunggu worker menyelesaikan request itu (`graceful_timeout`, default 30 detik; oracle tidak mengubahnya).
//! Karat menjalankan keduanya di task tokio terpisah (siklus request: [`crate::pipeline::handle`], RF2-2;
//! after-response: [`crate::spawn_after_response`]), jadi task itu didaftarkan di sini dan [`crate::serve`]
//! menunggunya setelah semua koneksi selesai, sebelum runtime di-drop.
//!
//! Pelacaknya per proses (satu `karat serve` per proses); uji yang menjalankan beberapa server di satu binary ikut
//! menunggu task server lain, dibatasi [`DRAIN_TIMEOUT`].

use std::future::Future;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use tokio::sync::Notify;
use tokio::task::JoinHandle;

/// `graceful_timeout` gunicorn (default 30 detik): setelah itu worker dihentikan paksa.
pub const DRAIN_TIMEOUT: Duration = Duration::from_secs(30);

static PENDING: AtomicUsize = AtomicUsize::new(0);
static IDLE: Notify = Notify::const_new();

/// Mengurangi hitungan saat task selesai, panik, atau di-drop.
struct Pending;

impl Drop for Pending {
    fn drop(&mut self) {
        if PENDING.fetch_sub(1, Ordering::AcqRel) == 1 {
            IDLE.notify_waiters();
        }
    }
}

/// `tokio::spawn` yang ditunggu [`drain`].
pub fn spawn<F>(fut: F) -> JoinHandle<F::Output>
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    PENDING.fetch_add(1, Ordering::AcqRel);
    let guard = Pending;
    tokio::spawn(async move {
        let _guard = guard;
        fut.await
    })
}

/// Jumlah task terdaftar yang belum selesai.
pub fn pending() -> usize {
    PENDING.load(Ordering::Acquire)
}

/// Tunggu semua task terdaftar selesai, paling lama `timeout`. `false` bila batas waktu lewat (task yang tersisa
/// ikut berhenti bersama runtime, seperti worker gunicorn yang dihentikan paksa).
pub async fn drain(timeout: Duration) -> bool {
    let wait = async {
        loop {
            let idle = IDLE.notified();
            tokio::pin!(idle);
            idle.as_mut().enable();
            if pending() == 0 {
                return;
            }
            idle.await;
        }
    };
    tokio::time::timeout(timeout, wait).await.is_ok()
}

/// Pekerjaan CPU-berat sinkron (dekode/encode gambar, review G2 C-1) di thread blocking tokio, supaya worker async
/// yang melayani request lain tidak tertahan. Panic di dalamnya menjadi galat internal (500), bukan abort.
pub async fn blocking<T, F>(f: F) -> karat_core::FrappeResult<T>
where
    F: FnOnce() -> T + Send + 'static,
    T: Send + 'static,
{
    tokio::task::spawn_blocking(f)
        .await
        .map_err(karat_core::FrappeError::internal)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;

    #[tokio::test]
    async fn drain_menunggu_task_terdaftar() {
        let done = Arc::new(AtomicBool::new(false));
        let d = done.clone();
        spawn(async move {
            tokio::time::sleep(Duration::from_millis(200)).await;
            d.store(true, Ordering::SeqCst);
        });
        assert!(drain(Duration::from_secs(5)).await);
        assert!(done.load(Ordering::SeqCst));
    }

    #[tokio::test]
    async fn drain_berhenti_di_batas_waktu() {
        let h = spawn(std::future::pending::<()>());
        assert!(!drain(Duration::from_millis(50)).await);
        h.abort();
        let _ = h.await;
        assert!(drain(Duration::from_secs(5)).await);
    }
}
