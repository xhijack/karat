//! Jobs of a Rust app that is not installed on the site (M6 S6, G1B-2): `frappe/utils/background_jobs.py:execute_job`
//! calls `frappe.get_attr` outside the `try` (302-303), so the job fails with `AppNotInstalledError` without an Error
//! Log and its handler is not called.
//!
//! ```text
//! KARAT_TEST_SITES=$PWD/var/sites-x cargo test -p karat-jobs --test m6s06_app_not_installed_db
//! ```
//!
//! The test DB has `frappe` and `karat_fixtures` installed. Without `KARAT_TEST_SITES` the test is skipped.

#![allow(clippy::unwrap_used)]

use karat_core::jobs::{JobEnvelope, JobId, QueueName};
use karat_core::{BoxFuture, Ctx, FrappeError, FrappeResult};
use karat_http::jobs_bridge::JobErrorLog;
use karat_http::registry::{JobSpec, Registry, WebMatch};
use karat_http::{AppConfig, AppState, SessionLayer};
use karat_jobs::execute::{ExecOptions, execute};
use karat_jobs::queue::Outcome;
use serde_json::{Map, Value as Json};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

static CALLS: AtomicUsize = AtomicUsize::new(0);
static LOGS: AtomicUsize = AtomicUsize::new(0);

fn job<'a>(_: &'a mut Ctx, _: Map<String, Json>) -> BoxFuture<'a, FrappeResult<Option<Json>>> {
    Box::pin(async {
        CALLS.fetch_add(1, Ordering::SeqCst);
        Ok(None)
    })
}

struct Log;

impl JobErrorLog for Log {
    fn log_error<'a>(
        &'a self,
        _: &'a mut Ctx,
        _: &'a str,
        _: &'a FrappeError,
    ) -> BoxFuture<'a, FrappeResult<()>> {
        LOGS.fetch_add(1, Ordering::SeqCst);
        Box::pin(async { Ok(()) })
    }
}

struct Guest;

impl SessionLayer for Guest {
    fn resume<'a>(&'a self, _: &'a mut Ctx) -> BoxFuture<'a, FrappeResult<()>> {
        Box::pin(async { Ok(()) })
    }
}

fn envelope(method: &str) -> JobEnvelope {
    JobEnvelope {
        id: JobId(format!("karat.localhost||{method}")),
        site: "karat.localhost".into(),
        method: method.into(),
        queue: QueueName::Default,
        timeout: 60,
        event: None,
        job_name: Some(method.into()),
        is_async: true,
        at_front: false,
        user: "Administrator".into(),
        max_attempts: None,
        kwargs: Map::new(),
    }
}

#[tokio::test]
async fn job_of_uninstalled_app_fails_without_error_log() {
    let Ok(sites) = std::env::var("KARAT_TEST_SITES") else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let mut reg = Registry::new();
    reg.session_layer(Arc::new(Guest));
    reg.web(WebMatch::Any, |ctx| {
        Box::pin(async move { Err(ctx.not_implemented("uji")) })
    });
    for method in ["app_lain.tasks.x", "frappe.uji.x", "karat_fixtures.uji.x"] {
        reg.job(JobSpec::new(method, job));
    }
    let config = AppConfig {
        sites: sites.into(),
        db_max_connections: 2,
        ..AppConfig::default()
    };
    let state = AppState::new(config, reg).unwrap();
    let site = state.sites.get("karat.localhost").await.unwrap();
    let run = |method: &'static str| {
        let (state, site) = (&state, site.clone());
        async move { execute(state, site, &envelope(method), &Log, ExecOptions::default()).await }
    };

    match run("app_lain.tasks.x").await.outcome {
        Outcome::Failed(e) => assert!(e.contains("App app_lain is not installed"), "{e}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(CALLS.load(Ordering::SeqCst), 0);
    assert_eq!(LOGS.load(Ordering::SeqCst), 0);
    assert_eq!(run("frappe.uji.x").await.outcome, Outcome::Finished);
    assert_eq!(run("karat_fixtures.uji.x").await.outcome, Outcome::Finished);
    assert_eq!(CALLS.load(Ordering::SeqCst), 2);
}
