//! Queue, worker, scheduler (FR-JOB-1..3).
//!
//! M5 S5 (gelombang 1, J0): antrean Inline ([`InlineQueue`], `KARAT_JOBS_BACKEND=inline`, perilaku DEV-29),
//! komposisi antrean ke `Registry` ([`install`]), dan bantuan uji [`testing::drain`]. Langkah 1-13 `frappe.enqueue`
//! ada di `karat_core::jobs::run_enqueue`. Antrean Redis, worker, dan `karat worker` milik S10; cron dan scheduler
//! S11/S20 (docs/m5/plan.md bagian 3.2).
//!
//! M5 S10 (gelombang 2): antrean Redis [`RedisJobQueue`] (`queue`, skrip Lua `lua/*`), worker at-least-once
//! (`worker`), dan eksekusi job (`execute`, port `utils/background_jobs.py:execute_job`).

pub mod cron;
pub mod execute;
pub mod inline;
pub mod manifest;
pub mod queue;
pub mod scheduler;
pub mod sjt;
pub mod testing;
pub mod worker;

pub use inline::InlineQueue;
pub use queue::RedisJobQueue;

use karat_http::registry::Registry;
use std::sync::Arc;

/// Nama env pemilih backend antrean (M5-D9 g).
pub const JOBS_BACKEND_ENV: &str = "KARAT_JOBS_BACKEND";

/// Backend antrean `KARAT_JOBS_BACKEND` (M5-D9 g): bawaan `redis` sejak commit peralihan S10 (sebelumnya `inline`);
/// `inline` tetap bisa dipilih (job sesudah commit di proses request, DEV-29) dan dipakai `testing` untuk uji DB.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobsBackend {
    /// Eksekusi in-process sesudah commit, sebelum respons (DEV-29).
    Inline,
    /// Antrean Redis `redis_queue` + `karat worker` (S10).
    Redis,
}

/// Galat pemilihan atau pemasangan backend antrean (start proses gagal, bukan fail-open).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BackendError {
    #[error("{JOBS_BACKEND_ENV}={0:?} tidak dikenal (pilihan: inline, redis)")]
    Unknown(String),
}

impl JobsBackend {
    /// Nilai env (huruf kecil, spasi tepi dibuang); kosong/tidak ada = bawaan [`JobsBackend::Redis`] (peralihan S10,
    /// M5-D9 g).
    pub fn parse(value: Option<&str>) -> Result<Self, BackendError> {
        match value.map(str::trim) {
            None | Some("") => Ok(JobsBackend::Redis),
            Some(v) if v.eq_ignore_ascii_case("inline") => Ok(JobsBackend::Inline),
            Some(v) if v.eq_ignore_ascii_case("redis") => Ok(JobsBackend::Redis),
            Some(v) => Err(BackendError::Unknown(v.to_owned())),
        }
    }

    /// [`JobsBackend::parse`] dari env proses.
    pub fn from_env() -> Result<Self, BackendError> {
        Self::parse(std::env::var(JOBS_BACKEND_ENV).ok().as_deref())
    }
}

/// Komposisi (`karat-cli`): pasang antrean `backend` ke `reg` (`Registry::job_queue`) sesudah semua crate fitur
/// mendaftarkan job-nya. `site_count` = jumlah site bench (`_site_count`, batas `_check_queue_size`).
pub fn install(
    reg: &mut Registry,
    backend: JobsBackend,
    site_count: usize,
) -> Result<(), BackendError> {
    match backend {
        JobsBackend::Inline => {
            let q = InlineQueue::from_registry(reg, site_count);
            reg.job_queue(Arc::new(q));
            Ok(())
        }
        JobsBackend::Redis => {
            let q = RedisJobQueue::from_registry(reg, site_count);
            reg.job_queue(Arc::new(q));
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn pilihan_backend() {
        assert_eq!(JobsBackend::parse(None), Ok(JobsBackend::Redis));
        assert_eq!(JobsBackend::parse(Some(" ")), Ok(JobsBackend::Redis));
        assert_eq!(JobsBackend::parse(Some("INLINE")), Ok(JobsBackend::Inline));
        assert_eq!(JobsBackend::parse(Some("redis")), Ok(JobsBackend::Redis));
        let e = JobsBackend::parse(Some("rq")).unwrap_err();
        assert_eq!(e, BackendError::Unknown("rq".into()));
        assert!(e.to_string().contains("KARAT_JOBS_BACKEND=\"rq\""), "{e}");
        let mut reg = Registry::default();
        install(&mut reg, JobsBackend::Inline, 1).unwrap();
        assert!(reg.get_job_queue().is_some());
        // Antrean Redis dipasang tanpa koneksi (klien Redis dibuat saat pertama dipakai, di dalam runtime).
        let mut reg = Registry::default();
        install(&mut reg, JobsBackend::Redis, 1).unwrap();
        assert!(reg.get_job_queue().is_some());
    }
}
