//! K-M6-77: concurrent saves with an empty meta cache. Every save loads meta through the detached pool
//! ([`karat_db::detached::MAX_CONNECTIONS`]) while it holds a transaction that has already written; none of them may
//! wait for each other.
//!
//! ```sh
//! KARAT_TEST_SITES=$PWD/var/sites-karat_m6s15 cargo test -p karat-doc --test m6s15_meta_cache_db
//! ```
//!
//! All writes are rolled back. Without `KARAT_TEST_SITES` the tests are skipped.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::cache::CacheKind;
use karat_core::tx::TxEvent;
use karat_core::{Ctx, RequestHead, Site, SystemClock};
use karat_doc::{DocState, lifecycle};
use serde_json::{Value as Json, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

/// `track_changes`: the second save writes a Version, whose meta is only needed after the first write.
const DT: &str = "KT Sub Hash";
const CONCURRENT: usize = 16;

static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn site() -> Option<(karat_db::Sites, Arc<Site>)> {
    let dir = std::env::var("KARAT_TEST_SITES").ok()?;
    let sites = karat_db::Sites::with_max_connections(PathBuf::from(dir), CONCURRENT as u32);
    let site = sites.get("karat.localhost").await.unwrap();
    Some((sites, site))
}

async fn ctx(site: Arc<Site>) -> Ctx {
    let ss = karat_db::singles::get_detached(&site, "System Settings")
        .await
        .unwrap();
    let mut ctx = Ctx::new(
        site,
        RequestHead::for_test("POST", "/api/method/x", &[]),
        Arc::new(SystemClock),
        ss,
    );
    karat_jobs::testing::install(&mut ctx, &karat_http::Registry::default());
    ctx.set_user("Administrator", Some("System User".into()));
    ctx
}

fn copy(title: &str) -> serde_json::Map<String, Json> {
    let Json::Object(doc) = json!({"doctype": DT, "title": title}) else {
        unreachable!()
    };
    doc
}

async fn document(ctx: &mut Ctx, title: &str) -> DocState {
    let mut st = DocState::from_dict(ctx, copy(title)).await.unwrap();
    lifecycle::insert(ctx, &mut st).await.unwrap();
    st
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn sixteen_concurrent_saves_with_empty_l1() {
    let _g = SERIAL.lock().await;
    let Some((_sites, site)) = site().await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let start = Arc::new(tokio::sync::Barrier::new(CONCURRENT));
    let mut tasks = Vec::new();
    for i in 0..CONCURRENT {
        let (site, start) = (site.clone(), start.clone());
        tasks.push(tokio::spawn(async move {
            let mut ctx = ctx(site).await;
            let mut st = document(&mut ctx, "awal").await;
            // All of them already hold a transaction that writes; the last one to arrive empties L1.
            if start.wait().await.is_leader() {
                ctx.site.epochs.bump(CacheKind::Meta);
            }
            start.wait().await;
            st.doc.set("title", format!("ubah {i}").as_str());
            lifecycle::save(&mut ctx, &mut st).await.unwrap();
            ctx.db.rollback_and_chain().await.unwrap();
        }));
    }
    for t in tasks {
        tokio::time::timeout(Duration::from_secs(60), t)
            .await
            .expect("concurrent saves are stuck")
            .unwrap();
    }
}

/// The second save loads no meta at all: everything is in L1 since the first save, even though its transaction had
/// already written at that time. A fresh load is not visible to the recorder of the request transaction, so the
/// detached pool is used up first: any load would hang there.
#[tokio::test]
async fn next_save_does_not_load_meta() {
    let _g = SERIAL.lock().await;
    let Some((_sites, site)) = site().await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let mut ctx = ctx(site).await;
    let mut st = document(&mut ctx, "awal").await;
    ctx.site.epochs.bump(CacheKind::Meta);
    st.doc.set("title", "satu");
    lifecycle::save(&mut ctx, &mut st).await.unwrap();

    let pool = karat_db::detached::pool(&ctx.site);
    let mut held = Vec::new();
    for _ in 0..karat_db::detached::MAX_CONNECTIONS {
        held.push(pool.acquire().await.unwrap());
    }
    st.doc.set("title", "dua");
    ctx.db.start_recording();
    tokio::time::timeout(Duration::from_secs(10), lifecycle::save(&mut ctx, &mut st))
        .await
        .expect("the second save waits for the detached pool")
        .unwrap();
    for e in ctx.db.stop_recording() {
        if let TxEvent::Statement { sql, .. } = e {
            assert!(!sql.contains("`tabDocField`"), "{sql}");
        }
    }
    drop(held);
    ctx.db.rollback_and_chain().await.unwrap();
}

/// A Workflow saved or disabled in this transaction takes effect at once for the next document in the same
/// transaction, and is not visible to other requests before the commit (K-M6-77 e).
#[tokio::test]
async fn uncommitted_workflow() {
    let _g = SERIAL.lock().await;
    let Some((_sites, site)) = site().await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let mut another = ctx(site.clone()).await;
    let mut ctx = ctx(site).await;
    async fn now_active(ctx: &mut Ctx) -> Option<String> {
        let wf = karat_doc::workflow::active(ctx, DT).await.unwrap();
        wf.map(|w| w.name.clone())
    }
    assert_eq!(now_active(&mut ctx).await, None);
    let item_name = "S15 Alur Cache";
    let wf = json!({"doctype": "Workflow", "workflow_name": item_name, "document_type": DT, "is_active": 1,
        "workflow_state_field": "title",
        "states": [{"state": "Pending", "doc_status": "0", "allow_edit": "System Manager"},
                   {"state": "Approved", "doc_status": "0", "allow_edit": "System Manager"}],
        "transitions": [{"state": "Pending", "action": "Approve", "next_state": "Approved", "allowed": "System Manager"}]});
    let Json::Object(wf) = wf else { unreachable!() };
    let mut wf = DocState::from_dict(&mut ctx, wf).await.unwrap();
    lifecycle::insert(&mut ctx, &mut wf).await.unwrap();
    assert_eq!(now_active(&mut ctx).await.as_deref(), Some(item_name));
    assert_eq!(now_active(&mut another).await, None);
    // The read of `another` fills L1 with the committed state, and an L1 hit also applies to the writer (like the
    // upstream Redis cache). Dropped so that the test below exercises the miss path.
    ctx.site.epochs.bump(CacheKind::Meta);

    let mut st = document(&mut ctx, "Pending").await;
    st.doc.set("title", "Pending");
    lifecycle::save(&mut ctx, &mut st).await.unwrap();
    let mut wrong = DocState::from_dict(&mut ctx, copy("bukan state"))
        .await
        .unwrap();
    let error = lifecycle::insert(&mut ctx, &mut wrong).await.unwrap_err();
    assert_eq!(error.exc, karat_core::ExcType::WorkflowPermissionError);

    wf.doc.set("is_active", 0);
    lifecycle::save(&mut ctx, &mut wf).await.unwrap();
    assert_eq!(now_active(&mut ctx).await, None);
    document(&mut ctx, "bukan state").await;

    ctx.db.rollback_and_chain().await.unwrap();
    assert_eq!(now_active(&mut ctx).await, None);
    assert_eq!(now_active(&mut another).await, None);
}
