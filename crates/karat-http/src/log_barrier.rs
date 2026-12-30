//! The H5 log barrier for the difftest harness (O5, K-M5-58; ADR 0009 "Usulan O5"; docs/difftest.md section "Penghalang
//! log H5 (O5)").
//!
//! The D-4 attribution H5 (`karat-difftest --karat-log`) reads the JSON log of `karat serve` (NFR-4, `SPEC.md:463`) per
//! step. A `Karat M1:` line can be written after the last response of a scenario: a callback after the response
//! ([`crate::spawn_after_response`]), a request cycle that keeps running after the 504 of `proxy_read_timeout`
//! ([`crate::pipeline::handle`]), or a worker job. The harness used to only wait for a fixed pause of 200 ms
//! (`END_PAUSE`). Now the harness sends a marker request (`GET /api/method/ping` with the header [`HEADER`]) at the end
//! of a scenario: before the cycle of the marker request starts, this process waits until all registered tasks
//! ([`crate::tasks`]: other request cycles and after-response) have finished, then writes one log line [`MESSAGE`] with
//! the marker id. The log of one process is written synchronously and in order (`tracing_subscriber` to stdout), so
//! once the harness sees that line, all lines of earlier tasks are in the file. Worker jobs do not go through this
//! marker: the harness reads Karat's job queue afterwards (the worker writes its error line before the ack,
//! `karat_jobs::worker`).
//!
//! The marker also waits for the invalidation bus ([`karat_db::Sites::sync_buses`], K-M6-111): messages the harness
//! published before it sent the marker (`PUBLISH <db>|karat:invalidate` after a DB reset) have emptied the L1 of this
//! process once the marker is answered. The harness also sends a marker after a reset; without it the next request
//! could use the L1 from before the reset.
//!
//! This is not Frappe behaviour and is not visible from the API: it is only active if `karat serve` is started with the
//! env [`ENV`]`=1` (`scripts/difftest.sh`). Without that env the header is ignored entirely (no waiting, no log
//! written), so other clients cannot use this header to hold requests or fill the log.

use axum::http::HeaderMap;
use std::sync::OnceLock;
use std::time::Duration;

/// The marker request header (value = marker id).
pub const HEADER: &str = "x-karat-log-barrier";
/// The process env that enables the marker (`1`).
pub const ENV: &str = "KARAT_LOG_BARRIER";
/// The message of the marker log line (field `message`; matched by `logattr::BARRIER_MESSAGE` of `karat-difftest`).
pub const MESSAGE: &str = "log barrier";
/// How long to wait for other tasks: gunicorn's `graceful_timeout`, same as [`crate::tasks::DRAIN_TIMEOUT`]. When it is
/// exceeded, the marker line is still written with `idle=false` and the harness fails the scenario.
pub const WAIT: Duration = crate::tasks::DRAIN_TIMEOUT;
/// How long to wait for the invalidation bus. When it is exceeded, the marker line is written with `bus=false` and the
/// harness fails the scenario.
pub const BUS_WAIT: Duration = Duration::from_secs(5);
/// The maximum length of a marker id.
const MAX_ID: usize = 128;

static ENABLED: OnceLock<bool> = OnceLock::new();

/// The marker is active in this process ([`ENV`]`=1` when first read).
pub fn enabled() -> bool {
    *ENABLED.get_or_init(|| std::env::var(ENV).is_ok_and(|v| v.trim() == "1"))
}

/// The marker id from `headers` if the marker is active and its value is valid (1..=128 characters `[A-Za-z0-9._:-]`).
pub fn requested(headers: &HeaderMap) -> Option<String> {
    requested_if(enabled(), headers)
}

fn requested_if(enabled: bool, headers: &HeaderMap) -> Option<String> {
    if !enabled {
        return None;
    }
    let id = headers.get(HEADER)?.to_str().ok()?.trim();
    let valid = !id.is_empty()
        && id.len() <= MAX_ID
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b':' | b'-'));
    valid.then(|| id.to_owned())
}

/// Wait until all registered tasks have finished (at most [`WAIT`]) and for the invalidation bus of `sites` (at most
/// [`BUS_WAIT`]), then write the marker line `id`. Called before the cycle of the marker request is registered, so the
/// task of this request itself is not waited for.
pub async fn mark(id: &str, sites: &karat_db::Sites) {
    mark_within(id, WAIT, sites.sync_buses(BUS_WAIT)).await;
}

async fn mark_within(id: &str, wait: Duration, bus: impl Future<Output = bool>) {
    let idle = crate::tasks::drain(wait).await;
    let bus = bus.await;
    tracing::info!(
        log_barrier = %id,
        idle,
        bus,
        pending = crate::tasks::pending(),
        "{MESSAGE}"
    );
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;
    use std::io::Write;
    use std::sync::{Arc, Mutex};

    /// Collects the JSON output of `tracing` (one line per event).
    #[derive(Clone, Default)]
    struct Buf(Arc<Mutex<Vec<u8>>>);

    impl Write for Buf {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for Buf {
        type Writer = Buf;
        fn make_writer(&'a self) -> Buf {
            self.clone()
        }
    }

    fn headers(v: &str) -> HeaderMap {
        let mut h = HeaderMap::new();
        h.insert(HEADER, v.parse().unwrap());
        h
    }

    #[test]
    fn id_only_when_active_and_valid() {
        assert_eq!(
            requested_if(true, &headers("1765180000-17")).as_deref(),
            Some("1765180000-17")
        );
        assert_eq!(
            requested_if(true, &headers(" r1:a_b.c-2 ")).as_deref(),
            Some("r1:a_b.c-2")
        );
        // Without the env: the header is ignored entirely.
        assert_eq!(requested_if(false, &headers("1765180000-17")), None);
        assert_eq!(requested_if(true, &HeaderMap::new()), None);
        for bad in ["", "a b", "a\"b", "Karat M1:x", &"x".repeat(MAX_ID + 1)] {
            assert_eq!(requested_if(true, &headers(bad)), None, "{bad:?}");
        }
        assert!(requested_if(true, &headers(&"x".repeat(MAX_ID))).is_some());
    }

    /// A D-4 line written by a task after the response (the pattern of [`crate::spawn_after_response`], 300 ms) always
    /// precedes the marker line, because the marker waits until the registered tasks have finished. A `current_thread`
    /// runtime: all tasks run on the test thread, so the local subscriber captures both lines. A marker whose wait
    /// limit is exceeded is written with `idle=false`.
    #[tokio::test]
    async fn marker_after_late_task_line() {
        let buf = Buf::default();
        let sub = tracing_subscriber::fmt()
            .json()
            .with_writer(buf.clone())
            .finish();
        let _guard = tracing::subscriber::set_default(sub);
        crate::tasks::spawn(async {
            tokio::time::sleep(Duration::from_millis(300)).await;
            tracing::error!(error = "NotImplementedError: Karat M1: late", "exception");
        });
        mark_within("b1", WAIT, async { true }).await;
        crate::tasks::spawn(async {
            tokio::time::sleep(Duration::from_millis(400)).await;
        });
        mark_within("b2", Duration::from_millis(50), async { false }).await;
        let out = String::from_utf8(buf.0.lock().unwrap().clone()).unwrap();
        let lines: Vec<&str> = out.lines().collect();
        let late = lines
            .iter()
            .position(|l| l.contains("Karat M1: late"))
            .expect("late D-4 line");
        let b1 = lines
            .iter()
            .position(|l| l.contains(r#""log_barrier":"b1""#))
            .expect("marker line b1");
        assert!(late < b1, "{lines:#?}");
        let v: serde_json::Value = serde_json::from_str(lines[b1]).unwrap();
        assert_eq!(v["fields"]["message"], MESSAGE);
        assert_eq!(v["fields"]["idle"], true);
        assert_eq!(v["fields"]["bus"], true);
        let b2 = lines
            .iter()
            .find(|l| l.contains(r#""log_barrier":"b2""#))
            .expect("marker line b2");
        let v: serde_json::Value = serde_json::from_str(b2).unwrap();
        assert_eq!(v["fields"]["idle"], false);
        assert_eq!(v["fields"]["bus"], false);
    }
}
