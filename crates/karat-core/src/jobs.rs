//! Antrean job latar (FR-JOB-1, M5-D1 a, M5-D9): padanan `frappe.enqueue` (`utils/background_jobs.py:enqueue`
//! 42-176) dan `frappe.local.job` (`execute_job` 179-261).
//!
//! Kerangka M5 (S1): tipe kontrak dan trait jembatan [`JobQueue`] (pola `RealtimeSink`: `karat-core` tidak bergantung
//! pada Redis maupun registri job `karat-http`). Badan (`Ctx::enqueue` langkah 1-13 jobs.md 2.1, antrean Inline untuk
//! `KARAT_JOBS_BACKEND=inline`, antrean Redis S10) milik S5/S10. Signature dikunci di `docs/m5/interfaces.md`.
//!
//! Tanpa [`JobQueue`] terpasang di `ctx.ext` (uji, `Ctx` di luar pipeline) [`crate::Ctx::enqueue`] gagal dengan
//! galat komposisi bertipe ([`queue_missing`]), bukan fail-open: upstream juga tidak pernah diam bila Redis antrean
//! tidak terjangkau (`get_queue` -> `ConnectionError`, jobs.md 2.1 langkah 6).

use crate::BoxFuture;
use crate::ctx::Ctx;
use crate::error::{FrappeError, FrappeResult};
use crate::site::Site;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as Json};
use std::borrow::Cow;
use std::fmt;

/// Nama antrean (`validate_queue`, `background_jobs.py` 616-621; `get_queues_timeout` 524-541: `short` 300,
/// `default` 300, `long` 1500). Antrean kustom `conf.workers` tidak didukung (oracle: kosong).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum QueueName {
    Short,
    Default,
    Long,
}

impl QueueName {
    /// Urutan `get_queues_timeout()` (juga urutan bawaan `karat worker`).
    pub const ALL: [QueueName; 3] = [QueueName::Short, QueueName::Default, QueueName::Long];

    pub fn as_str(self) -> &'static str {
        match self {
            QueueName::Short => "short",
            QueueName::Default => "default",
            QueueName::Long => "long",
        }
    }

    /// Kebalikan [`QueueName::as_str`]; `None` untuk nama yang ditolak `validate_queue`.
    pub fn parse(name: &str) -> Option<QueueName> {
        QueueName::ALL.into_iter().find(|q| q.as_str() == name)
    }

    /// Timeout bawaan `get_queues_timeout()[queue]` (detik).
    pub fn default_timeout(self) -> u64 {
        match self {
            QueueName::Short | QueueName::Default => 300,
            QueueName::Long => 1500,
        }
    }
}

impl fmt::Display for QueueName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Id job hasil `create_job_id` (`background_jobs.py` 728-735): `"<site>||<job_id dengan ':' -> '|'>"` atau
/// `"<site>||<uuid4>"`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct JobId(pub String);

impl JobId {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for JobId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Argumen `frappe.enqueue(method, queue="default", timeout=None, event=None, is_async=True, job_name=None,
/// now=False, enqueue_after_commit=False, *, on_success=None, on_failure=None, at_front=False, job_id=None,
/// deduplicate=False, at_front_when_starved=False, **kwargs)`. `on_success`/`on_failure` tidak dipakai jalur M5
/// (bawaan `truncate_failed_registry` ditiru penyedia antrean).
#[derive(Debug, Clone, PartialEq)]
pub struct EnqueueRequest {
    /// Path bertitik method (`method` string; untuk callable: `"<module>.<qualname>"`), kunci `Registry::get_job`.
    pub method: Cow<'static, str>,
    pub queue: QueueName,
    /// `timeout`; `None` -> `get_queues_timeout()[queue] or 300`.
    pub timeout: Option<u64>,
    pub event: Option<String>,
    pub is_async: bool,
    pub job_name: Option<String>,
    pub now: bool,
    pub enqueue_after_commit: bool,
    pub at_front: bool,
    /// `job_id` mentah (sebelum `create_job_id`).
    pub job_id: Option<String>,
    pub deduplicate: bool,
    pub at_front_when_starved: bool,
    /// `**kwargs` yang diteruskan ke method (urutan sisip).
    pub kwargs: Map<String, Json>,
}

impl EnqueueRequest {
    /// Nilai bawaan signature `enqueue` untuk `method`.
    pub fn new(method: impl Into<Cow<'static, str>>) -> Self {
        Self {
            method: method.into(),
            queue: QueueName::Default,
            timeout: None,
            event: None,
            is_async: true,
            job_name: None,
            now: false,
            enqueue_after_commit: false,
            at_front: false,
            job_id: None,
            deduplicate: false,
            at_front_when_starved: false,
            kwargs: Map::new(),
        }
    }
}

/// Isi job yang sudah divalidasi dan siap didorong ke antrean (padanan `queue_args` + opsi `enqueue_call`, jobs.md
/// 2.1 langkah 10-12). Diserialisasi ke hash `<db>|karat:jobs:job:<id>` field `envelope` (jobs.md 7.2) dan dibawa
/// [`crate::after_commit::AfterCommit::Enqueue`] untuk `enqueue_after_commit`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JobEnvelope {
    pub id: JobId,
    /// `frappe.local.site` (nama site, bukan nama DB).
    pub site: String,
    pub method: String,
    pub queue: QueueName,
    /// Detik (sudah diisi bawaan antrean).
    pub timeout: u64,
    pub event: Option<String>,
    pub job_name: Option<String>,
    pub is_async: bool,
    pub at_front: bool,
    /// `frappe.session.user` saat enqueue; job berjalan sebagai user ini.
    pub user: String,
    pub kwargs: Map<String, Json>,
}

/// `frappe.local.job` di `Ctx` job (`execute_job`: `frappe.local.job = frappe._dict(site=..., method=...,
/// job_name=..., kwargs=..., user=..., after_job=...)`), dipasang pelaksana job di `ctx.ext`; dibaca lewat
/// [`crate::Ctx::job`].
#[derive(Debug, Clone, PartialEq)]
pub struct JobInfo {
    pub id: JobId,
    pub site: String,
    pub method: String,
    pub job_name: Option<String>,
    pub queue: QueueName,
    pub kwargs: Map<String, Json>,
    pub user: String,
}

/// Jembatan antrean per site (pola `RealtimeSink`): dipasang di `ctx.ext` sebagai `Arc<dyn JobQueue>` oleh komposisi
/// `karat-http`/`karat-cli`. Penyedia boleh menambah method ber-badan bawaan; mengubah method yang ada lewat ORCH
/// (`docs/m5/interfaces.md`).
pub trait JobQueue: Send + Sync + 'static {
    /// `frappe.enqueue` langkah 1-13 (jobs.md 2.1): dedup, `create_job_id`, `now`/`call_directly` (sinkron di
    /// transaksi pemanggil), `_check_queue_size` (`QueueOverloaded` 503), `enqueue_after_commit` (dorong
    /// [`crate::after_commit::AfterCommit::Enqueue`] lalu `Ok(None)`), selain itu dorong segera. `Ok(None)` juga untuk
    /// job dedup yang sudah antre.
    fn enqueue<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        req: EnqueueRequest,
    ) -> BoxFuture<'a, FrappeResult<Option<JobId>>>;

    /// Dorong envelope yang sudah divalidasi saat `enqueue` dipanggil, tanpa cek ulang (`enqueue_after_commit`
    /// sesudah commit; `job_id` sama menimpa hash, V1).
    fn push<'a>(&'a self, site: &'a Site, env: JobEnvelope) -> BoxFuture<'a, FrappeResult<()>>;
}

/// Galat bila `Ctx` tidak memasang [`JobQueue`] (galat komposisi, bukan perilaku upstream; tidak terjangkau dari
/// `karat serve` sesudah S5 memasang antrean bawaan).
pub fn queue_missing(method: &str) -> FrappeError {
    FrappeError::internal(format!(
        "frappe.enqueue {method}: JobQueue belum dipasang di Ctx (komposisi karat-http/karat-cli)"
    ))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn nama_antrean_upstream() {
        assert_eq!(QueueName::parse("long"), Some(QueueName::Long));
        assert_eq!(QueueName::parse("Long"), None);
        assert_eq!(QueueName::Default.default_timeout(), 300);
        assert_eq!(QueueName::Long.default_timeout(), 1500);
        assert_eq!(
            serde_json::to_value(QueueName::Short).unwrap(),
            Json::from("short")
        );
    }

    #[test]
    fn bawaan_signature_enqueue() {
        let r = EnqueueRequest::new("frappe.x.y");
        assert_eq!(r.queue, QueueName::Default);
        assert!(r.is_async && !r.now && !r.enqueue_after_commit && !r.deduplicate);
        assert!(r.timeout.is_none() && r.job_id.is_none() && r.kwargs.is_empty());
    }

    #[test]
    fn envelope_bolak_balik_json() {
        let env = JobEnvelope {
            id: JobId("karat.localhost||abc".into()),
            site: "karat.localhost".into(),
            method: "frappe.x.y".into(),
            queue: QueueName::Long,
            timeout: 1500,
            event: None,
            job_name: None,
            is_async: true,
            at_front: false,
            user: "Administrator".into(),
            kwargs: Map::new(),
        };
        let s = serde_json::to_string(&env).unwrap();
        assert!(s.contains("\"id\":\"karat.localhost||abc\""), "{s}");
        let back: JobEnvelope = serde_json::from_str(&s).unwrap();
        assert_eq!(back, env);
    }
}
