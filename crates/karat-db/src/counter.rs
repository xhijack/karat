//! NFR-4: jumlah query per request untuk span `tracing`.
//!
//! Tidak semua query lewat transaksi request ([`crate::Tx`]): cache dingin dibaca sebelum `Ctx` ada
//! (`singles::get_detached`), `Session.update` ditulis setelah respons lewat koneksi lepas
//! ([`crate::execute_conn`]), dan lookup identitas Socket.IO berjalan di luar siklus Frappe. Karena itu jumlah
//! query span dihitung di sini, bukan dari [`crate::Tx`]: [`QueryCounter`] dipasang sebagai task-local oleh
//! pemilik span (`karat_http::trace_request`, pekerjaan setelah respons, CONNECT Socket.IO), dan setiap helper
//! query crate ini (`sql`, `execute`, `sql_conn`, `execute_conn`) menambahnya. Task yang di-spawn tidak mewarisi
//! task-local; pemanggil yang memindahkan pekerjaan request ke task lain memakai [`QueryCounter::current`] lalu
//! [`QueryCounter::scope`].

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

tokio::task_local! {
    static COUNTER: QueryCounter;
}

/// Penghitung query bersama untuk satu span.
#[derive(Debug, Clone, Default)]
pub struct QueryCounter(Arc<AtomicU64>);

impl QueryCounter {
    pub fn new() -> Self {
        Self::default()
    }

    /// Jumlah query sejak penghitung dibuat.
    pub fn get(&self) -> u64 {
        self.0.load(Ordering::Relaxed)
    }

    /// Penghitung yang aktif di task ini, bila ada.
    pub fn current() -> Option<QueryCounter> {
        COUNTER.try_with(Clone::clone).ok()
    }

    /// Jalankan `fut` dengan penghitung ini aktif.
    pub fn scope<F: Future>(self, fut: F) -> impl Future<Output = F::Output> {
        COUNTER.scope(self, fut)
    }
}

/// Tambah satu query ke penghitung yang aktif (tanpa penghitung: no-op, mis. uji atau perintah CLI).
pub(crate) fn note_query() {
    let _ = COUNTER.try_with(|c| c.0.fetch_add(1, Ordering::Relaxed));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn query_dihitung_di_scope_dan_task_turunan_yang_di_scope_ulang() {
        let counter = QueryCounter::new();
        counter
            .clone()
            .scope(async {
                note_query();
                note_query();
                let inner = QueryCounter::current();
                assert!(inner.is_some());
                // Task baru tidak mewarisi task-local; pemanggil memasang ulang penghitung yang sama.
                let handle = tokio::spawn(async move {
                    note_query();
                    if let Some(c) = inner {
                        c.scope(async { note_query() }).await;
                    }
                });
                assert!(handle.await.is_ok());
            })
            .await;
        assert_eq!(counter.get(), 3);
        // Di luar scope: tidak ada penghitung, no-op.
        note_query();
        assert!(QueryCounter::current().is_none());
        assert_eq!(counter.get(), 3);
    }
}
