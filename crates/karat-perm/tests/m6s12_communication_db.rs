//! `has_permission` of Communication (S-PERM-01, M6 S12) when the referenced document is closed, circular, or does not
//! exist.
//!
//! Runs on a thread of 75 % of [`THREAD_STACK`], like `m6s09_nested_db`: a chain as deep as [`MAX_NESTED`] must fit.
//!
//! ```text
//! KARAT_TEST_SITES=$PWD/var/sites-karat_x cargo test -p karat-perm --test m6s12_communication_db
//! ```

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::ctx::{MAX_NESTED, THREAD_STACK};
use karat_core::{Ctx, ExcType, RequestHead, SystemClock, Value};
use karat_perm::check::{HasPerm, has_permission};
use std::path::PathBuf;
use std::sync::Arc;

const USER: &str = "user_sysmgr@example.com";

async fn ctx() -> Option<Ctx> {
    let sites = std::env::var("KARAT_TEST_SITES").ok()?;
    let sites = karat_db::Sites::new(PathBuf::from(sites));
    let site = sites.get("karat.localhost").await.unwrap();
    let settings = karat_db::singles::get_detached(&site, "System Settings")
        .await
        .unwrap();
    let head = RequestHead::for_test("GET", "/api/method/x", &[]);
    let mut ctx = Ctx::new(site, head, Arc::new(SystemClock), settings);
    ctx.set_user(USER, Some("System User".into()));
    Some(ctx)
}

async fn communication(ctx: &mut Ctx, name: &str, doctype: &str, reference: &str) {
    let sql = "INSERT INTO `tabCommunication` (`name`, `owner`, `reference_doctype`, `reference_name`) \
               VALUES (?, 'Administrator', ?, ?)";
    let params: [Value; 3] = [name.into(), doctype.into(), reference.into()];
    karat_db::execute(&mut ctx.db, sql, &params).await.unwrap();
}

async fn allowed(ctx: &mut Ctx, name: &str, ptype: &str) -> bool {
    let req = HasPerm::new("Communication", ptype).name(name).quiet();
    has_permission(ctx, req).await.unwrap()
}

/// Communications `m6s12-<chain>-0` to `-<n-1>`, each refers to the next; the last one to `end`.
async fn make_chain(ctx: &mut Ctx, chain: &str, n: u32, end: &str) {
    for i in 0..n {
        let next = format!("m6s12-{chain}-{}", i + 1);
        let next = if i + 1 == n { end } else { next.as_str() };
        let name = format!("m6s12-{chain}-{i}");
        communication(ctx, &name, "Communication", next).await;
    }
}

#[test]
fn permission_follows_referenced_document() {
    std::thread::Builder::new()
        .stack_size(THREAD_STACK / 4 * 3)
        .spawn(|| {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap()
                .block_on(communication_permission());
        })
        .unwrap()
        .join()
        .unwrap();
}

/// All rows only exist in the test transaction.
async fn communication_permission() {
    let Some(mut ctx) = ctx().await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    for (name, public) in [("m6s12-tertutup", 0), ("m6s12-terbuka", 1)] {
        let sql = "INSERT INTO `tabNote` (`name`, `title`, `owner`, `public`) VALUES (?, ?, 'Administrator', ?)";
        let params = [Value::from(name), name.into(), Value::Int(public)];
        karat_db::execute(&mut ctx.db, sql, &params).await.unwrap();
    }
    for (name, doctype, reference) in [
        ("m6s12-a", "Note", "m6s12-tertutup"),
        ("m6s12-b", "Note", "m6s12-terbuka"),
        ("m6s12-c", "", ""),
        ("m6s12-diri", "Communication", "m6s12-diri"),
        ("m6s12-ke-a", "Communication", "m6s12-a"),
        ("m6s12-ke-b", "Communication", "m6s12-b"),
        ("m6s12-lingkar-1", "Communication", "m6s12-lingkar-2"),
        ("m6s12-lingkar-2", "Communication", "m6s12-lingkar-1"),
    ] {
        communication(&mut ctx, name, doctype, reference).await;
    }
    // Chains of twelve that end in m6s12-a or m6s12-b, and a circle of twelve.
    make_chain(&mut ctx, "a", 12, "m6s12-a").await;
    make_chain(&mut ctx, "b", 12, "m6s12-b").await;
    make_chain(&mut ctx, "putar", 12, "m6s12-putar-0").await;
    // Together with m6s12-b and its Note: exactly as deep as the limit, then one more.
    make_chain(&mut ctx, "penuh", MAX_NESTED - 2, "m6s12-b").await;
    make_chain(&mut ctx, "lebih", MAX_NESTED - 1, "m6s12-b").await;
    let mut got = Vec::new();
    for name in [
        "m6s12-a",
        "m6s12-b",
        "m6s12-c",
        "m6s12-diri",
        "m6s12-ke-a",
        "m6s12-ke-b",
        "m6s12-lingkar-1",
        "m6s12-a-0",
        "m6s12-b-0",
        "m6s12-putar-0",
        "m6s12-penuh-0",
    ] {
        got.push((name, allowed(&mut ctx, name, "read").await));
    }
    assert_eq!(
        got,
        [
            ("m6s12-a", false),
            ("m6s12-b", true),
            ("m6s12-c", true),
            ("m6s12-diri", true),
            ("m6s12-ke-a", false),
            ("m6s12-ke-b", true),
            ("m6s12-lingkar-1", false),
            ("m6s12-a-0", false),
            ("m6s12-b-0", true),
            ("m6s12-putar-0", false),
            ("m6s12-penuh-0", true),
        ]
    );
    let req = HasPerm::new("Communication", "read").name("m6s12-lebih-0");
    let err = has_permission(&mut ctx, req.quiet()).await.unwrap_err();
    assert_eq!(
        (err.exc, err.message.as_str(), err.http_status_code()),
        (
            ExcType::RecursionError,
            "maximum recursion depth exceeded",
            500
        )
    );
    // The count goes back to zero: later checks are not rejected with it.
    assert_eq!(ctx.nested_depth(), 0);
    assert!(allowed(&mut ctx, "m6s12-penuh-0", "read").await);
    // For anything but read, only the DocType permission applies.
    assert!(allowed(&mut ctx, "m6s12-a", "delete").await);
    ctx.db.rollback_and_chain().await.unwrap();
}
