//! Queue, worker, scheduler (FR-JOB-1..3).
//!
//! M5 S5 (wave 1, J0): the Inline queue ([`InlineQueue`], `KARAT_JOBS_BACKEND=inline`, DEV-29 behaviour), the
//! composition of the queue into the `Registry` ([`install`]), and the test helper [`testing::drain`]. Steps 1-13 of
//! `frappe.enqueue` are in `karat_core::jobs::run_enqueue`. The Redis queue, the worker, and `karat worker` belong to
//! S10; cron and the scheduler to S11/S20 (docs/m5/plan.md section 3.2).
//!
//! M5 S10 (wave 2): the Redis queue [`RedisJobQueue`] (`queue`, Lua scripts `lua/*`), the at-least-once worker
//! (`worker`), and job execution (`execute`, port of `utils/background_jobs.py:execute_job`).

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

/// The name of the env variable that selects the queue backend (M5-D9 g).
pub const JOBS_BACKEND_ENV: &str = "KARAT_JOBS_BACKEND";

/// The queue backend `KARAT_JOBS_BACKEND` (M5-D9 g): `redis` by default since the S10 switch commit (formerly
/// `inline`); `inline` can still be chosen (jobs after the commit in the request process, DEV-29) and is used by
/// `testing` for DB tests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobsBackend {
    /// In-process execution after the commit, before the response (DEV-29).
    Inline,
    /// The Redis queue `redis_queue` + `karat worker` (S10).
    Redis,
}

/// An error while selecting or installing the queue backend (the process fails to start, not fail-open).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BackendError {
    #[error("unknown {JOBS_BACKEND_ENV}={0:?} (choices: inline, redis)")]
    Unknown(String),
}

impl JobsBackend {
    /// The env value (lower case, surrounding whitespace dropped); empty/absent = the default [`JobsBackend::Redis`]
    /// (S10 switch, M5-D9 g).
    pub fn parse(value: Option<&str>) -> Result<Self, BackendError> {
        match value.map(str::trim) {
            None | Some("") => Ok(JobsBackend::Redis),
            Some(v) if v.eq_ignore_ascii_case("inline") => Ok(JobsBackend::Inline),
            Some(v) if v.eq_ignore_ascii_case("redis") => Ok(JobsBackend::Redis),
            Some(v) => Err(BackendError::Unknown(v.to_owned())),
        }
    }

    /// [`JobsBackend::parse`] from the process env.
    pub fn from_env() -> Result<Self, BackendError> {
        Self::parse(std::env::var(JOBS_BACKEND_ENV).ok().as_deref())
    }
}

/// Composition (`karat-cli`): install the queue `backend` into `reg` (`Registry::job_queue`) after all feature crates
/// have registered their jobs. `site_count` = the number of sites of the bench (`_site_count`, the `_check_queue_size`
/// limit).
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
    fn backend_choice() {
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
        // The Redis queue is installed without a connection (the Redis client is created at first use, inside the
        // runtime).
        let mut reg = Registry::default();
        install(&mut reg, JobsBackend::Redis, 1).unwrap();
        assert!(reg.get_job_queue().is_some());
    }
}
