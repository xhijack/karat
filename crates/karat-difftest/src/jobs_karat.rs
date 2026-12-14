//! Tunggu antrean job Karat di harness (W5, docs/m5/ci.md 5.5 dan 7.4; kerangka tahap S3 M5, badan tahap S10).
//!
//! Runner menunggu antrean job sisi Karat **serentak** dengan antrean RQ oracle (`tokio::join!` di
//! `runner.rs: Runner::wait_oracle_jobs`) sebelum `settle`, checksum akhir dbdiff, dan reset `isolation: reset`;
//! keduanya wajib idle (dua pembacaan nol berturut-turut berjarak `oracle_jobs::JOBS_IDLE_GAP`). Sampai worker Karat
//! ada (S10, `KARAT_JOBS_BACKEND=redis`), job Karat berjalan inline di request (`KARAT_JOBS_BACKEND=inline`, S5), jadi
//! bawaannya [`NoKaratJobs`] (selalu nol). S10 mengisi [`select`] dan implementasinya di berkas ini tanpa menyunting
//! `runner.rs` (plan bagian 9 "Satu penulis per file bersama"). Kunci antrean wajib berprefiks DB sisi Karat
//! (`<db>|karat:jobs:*`) di Redis Karat saja (docs/m5/ci.md 6.1 butir 10).

use std::sync::Arc;

/// Masa depan ber-`Box` (tanpa dependency `futures`).
pub type BoxFuture<'a, T> = std::pin::Pin<Box<dyn std::future::Future<Output = T> + Send + 'a>>;

/// Pembaca antrean job sisi Karat.
pub trait KaratJobsProbe: Send + Sync {
    /// Jumlah job Karat yang belum selesai (antre + sedang berjalan) untuk DB run ini, satu pembacaan, hanya baca.
    fn pending<'a>(&'a self) -> BoxFuture<'a, Result<u64, String>>;
    /// Nama untuk pesan galat dan log (`<db>|karat:jobs`).
    fn label(&self) -> String;
}

/// Bawaan: tidak ada antrean job Karat di luar request (job inline).
pub struct NoKaratJobs;

impl KaratJobsProbe for NoKaratJobs {
    fn pending<'a>(&'a self) -> BoxFuture<'a, Result<u64, String>> {
        Box::pin(async { Ok(0) })
    }

    fn label(&self) -> String {
        "tanpa antrean Karat".to_owned()
    }
}

/// Sisi Karat run ini (diisi `main.rs`): nama DB dan URL `redis_cache` config site, `None` bila tidak ada sisi Karat
/// (self-check oracle).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KaratJobsTarget {
    pub db: Option<String>,
    pub redis_url: Option<String>,
}

/// Pilih pembaca antrean Karat untuk `target` (S10: `KARAT_JOBS_BACKEND=redis` → pembaca `<db>|karat:jobs:*`).
pub fn select(target: &KaratJobsTarget) -> Arc<dyn KaratJobsProbe> {
    let _ = target;
    Arc::new(NoKaratJobs)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[tokio::test]
    async fn bawaan_tanpa_antrean() {
        let p = select(&KaratJobsTarget {
            db: Some("karat_m5s03".into()),
            redis_url: Some("redis://127.0.0.1:6320".into()),
        });
        assert_eq!(p.pending().await.unwrap(), 0);
        assert_eq!(
            select(&KaratJobsTarget::default()).label(),
            "tanpa antrean Karat"
        );
    }
}
