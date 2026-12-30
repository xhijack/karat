//! The site gate ([`MigrationGate`], M6 S16; docs/m6/interfaces.md section 8) in `pipeline::setup_maintenance`, without
//! a DB: `Open` changes nothing, `Held` equals `maintenance_mode` 1, `Refused` and `InvalidApps` give 503 whatever the
//! site config says (DEV-72), and a gate that fails makes the request fail. The real content of the gate is tested in
//! `karat-cli` (`serve_versions`, `m6s16_apps_db`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::patch_state::MigrationState;
use karat_core::{
    BoxFuture, Ctx, ExcType, FrappeError, FrappeResult, RequestHead, Site, SiteConfig, SystemClock,
};
use karat_http::pipeline::setup_maintenance;
use karat_http::{GateState, MigrationGate, gate_state};
use serde_json::{Value as Json, json};
use std::sync::Arc;

/// `None` = a gate that cannot be computed.
struct Fixed(Option<GateState>);

impl MigrationGate for Fixed {
    fn check<'a>(&'a self, _ctx: &'a mut Ctx) -> BoxFuture<'a, FrappeResult<GateState>> {
        let state = self.0.clone();
        Box::pin(async move { state.ok_or_else(broken) })
    }

    fn state<'a>(&'a self, _ctx: &'a mut Ctx) -> BoxFuture<'a, Arc<MigrationState>> {
        Box::pin(async { Arc::default() })
    }
}

fn broken() -> FrappeError {
    FrappeError::new(ExcType::OperationalError, "DB down")
}

/// A `Ctx` without a DB (a lazy pool that never connects) with site config `conf` and gate `gate`.
fn ctx_with(conf: Json, gate: Option<GateState>) -> Ctx {
    let mut ctx = bare_ctx(conf);
    if gate.is_some() {
        ctx.ext
            .insert::<Arc<dyn MigrationGate>>(Arc::new(Fixed(gate)));
    }
    ctx
}

fn bare_ctx(conf: Json) -> Ctx {
    let opts = sqlx::mysql::MySqlConnectOptions::new()
        .host("127.0.0.1")
        .port(1);
    let pool = sqlx::mysql::MySqlPoolOptions::new()
        .idle_timeout(None)
        .max_lifetime(None)
        .connect_lazy_with(opts);
    let config = match conf {
        Json::Object(m) => SiteConfig(m),
        _ => SiteConfig::default(),
    };
    let site = Arc::new(Site::with_memory_cache("gate.localhost", config, pool));
    Ctx::new(
        site,
        RequestHead::for_test("GET", "/api/method/ping", &[]),
        Arc::new(SystemClock),
        Arc::new(karat_core::SingleDoc::new("System Settings")),
    )
}

fn refused() -> GateState {
    GateState::Refused {
        app: "erpnext".to_owned(),
    }
}

fn invalid() -> GateState {
    GateState::InvalidApps {
        reason: "installed_apps is empty".to_owned(),
    }
}

#[tokio::test]
async fn gate_decides_site_mode() {
    // (config, gate, result): `None` = no restriction, `Some(true)` = read-only, `Some(false)` = SessionStopped.
    let maintenance = json!({"maintenance_mode": 1});
    let closed = json!({"maintenance_mode": 1, "allow_reads_during_maintenance": 0});
    let no_reads = json!({"allow_reads_during_maintenance": 0});
    let cases = [
        (json!({}), None, None),
        (json!({}), Some(GateState::Open), None),
        (json!({}), Some(GateState::Held), Some(true)),
        (json!({}), Some(refused()), Some(false)),
        (json!({}), Some(invalid()), Some(false)),
        (no_reads.clone(), Some(GateState::Open), None),
        (no_reads, Some(GateState::Held), Some(false)),
        // The gate never loosens the config, and the config never loosens the gate.
        (maintenance.clone(), Some(GateState::Open), Some(true)),
        (maintenance, Some(refused()), Some(false)),
        (closed.clone(), Some(GateState::Open), Some(false)),
        (closed, Some(GateState::Held), Some(false)),
    ];
    for (conf, gate, want) in cases {
        let label = format!("{conf} {gate:?}");
        let mut ctx = ctx_with(conf, gate);
        let result = setup_maintenance(&mut ctx).await;
        match want {
            None => {
                assert!(result.is_ok(), "{label}");
                assert!(!ctx.flags.read_only && !ctx.db.is_read_only(), "{label}");
            }
            Some(true) => {
                assert!(result.is_ok(), "{label}");
                assert!(ctx.flags.read_only && ctx.db.is_read_only(), "{label}");
            }
            Some(false) => {
                let error = result.unwrap_err();
                assert_eq!(error.exc, ExcType::SessionStopped, "{label}");
                assert_eq!(error.http_status_code(), 503, "{label}");
                // The app name and the reason only go into the log, never to the client.
                assert_eq!(error.message, "Session Stopped", "{label}");
            }
        }
    }
}

#[tokio::test]
async fn site_is_open_without_gate() {
    let mut ctx = ctx_with(json!({}), None);
    assert_eq!(gate_state(&mut ctx).await.unwrap(), GateState::Open);
    let mut ctx = ctx_with(json!({}), Some(refused()));
    assert_eq!(gate_state(&mut ctx).await.unwrap(), refused());
}

/// A gate that cannot be computed never opens the site: its error becomes the request error.
#[tokio::test]
async fn failed_gate_fails_the_request() {
    let mut ctx = bare_ctx(json!({}));
    ctx.ext
        .insert::<Arc<dyn MigrationGate>>(Arc::new(Fixed(None)));
    let error = setup_maintenance(&mut ctx).await.unwrap_err();
    assert_eq!((error.exc, error.message), (broken().exc, broken().message));
}
