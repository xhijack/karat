//! G3C-3 (G3-fix-u, K-M5-50): `frappe.desk.search.get_names_for_mentions` (`desk/search.py` 564-600) reads
//! `frappe.cache.get_value("users_for_mentions" | "user_groups", generator)` without expiry, as upstream.
//! A change of `full_name` does not drop the cache (stale like the oracle); `User.on_update` drops it when
//! `allowed_in_mentions` changes (`user.py` 374-377) and `UserGroup.after_insert` drops `user_groups`
//! (`user_group.py` 24).
//!
//! The site cache uses its own `MemoryBackend` (rule A9, K-M5-9: shared Redis keys are not touched); all writes are
//! in test transactions that are rolled back. Without `KARAT_TEST_SITES` the tests are skipped.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::{Ctx, RequestHead, SystemClock, Value};
use karat_http::Registry;
use serde_json::{Map, Value as Json, json};
use std::path::PathBuf;
use std::sync::Arc;

const LIMITED: &str = "user_limited@example.com";

/// Administrator `Ctx` on the site `karat.localhost` with a private memory cache.
async fn new_ctx() -> Option<Ctx> {
    let sites = std::env::var("KARAT_TEST_SITES").ok()?;
    let sites = karat_db::Sites::new(PathBuf::from(sites));
    let shared = sites.get("karat.localhost").await.unwrap();
    let backend = Arc::new(karat_core::cache::MemoryBackend::default());
    let site = Arc::new(karat_core::Site::new(
        "karat.localhost",
        shared.config.clone(),
        shared.pool.clone(),
        karat_core::SiteCache::new(backend, "g3fixu_mentions"),
        Arc::default(),
    ));
    let ss = karat_db::singles::get_detached(&site, "System Settings")
        .await
        .unwrap();
    let mut ctx = Ctx::new(
        site,
        RequestHead::for_test("POST", "/api/method/x", &[]),
        Arc::new(SystemClock),
        ss,
    );
    ctx.set_user("Administrator", Some("System User".into()));
    Some(ctx)
}

async fn call(ctx: &mut Ctx, reg: &Registry, method: &str, form: Json) -> Option<Json> {
    let spec = reg.get(method).unwrap().clone();
    let Json::Object(form) = form else {
        panic!("form must be an object")
    };
    let args = spec.bind(&form).unwrap();
    (spec.handler)(ctx, args).await.unwrap()
}

/// The `value` entries of the `get_names_for_mentions(search_term)` result.
async fn search(ctx: &mut Ctx, reg: &Registry, term: &str) -> Vec<String> {
    let out = call(
        ctx,
        reg,
        "frappe.desk.search.get_names_for_mentions",
        json!({ "search_term": term }),
    )
    .await;
    out.and_then(|v| v.as_array().cloned())
        .unwrap_or_default()
        .iter()
        .map(|m| {
            m.get("value")
                .and_then(Json::as_str)
                .unwrap_or_default()
                .to_owned()
        })
        .collect()
}

async fn set_limited(ctx: &mut Ctx, reg: &Registry, field: &str, value: Json) {
    call(
        ctx,
        reg,
        "frappe.client.set_value",
        json!({ "doctype": "User", "name": LIMITED, "fieldname": field, "value": value }),
    )
    .await;
}

fn obj(v: Json) -> Map<String, Json> {
    match v {
        Json::Object(m) => m,
        _ => panic!("not an object"),
    }
}

#[tokio::test]
async fn g3fixu_mentions_cache_like_upstream() {
    let Some(mut ctx) = new_ctx().await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let mut reg = Registry::new();
    karat_desk::register(&mut reg);
    // `User.on_update` enqueues `create_contact` after commit (this test rolls back, the job never runs).
    karat_jobs::testing::install(&mut ctx, &reg);

    // Warms `users_for_mentions` and `user_groups`.
    assert_eq!(
        search(&mut ctx, &reg, "Terbatas").await,
        vec!["User Terbatas"]
    );

    // full_name changed (not through the controller): the cache still gives the old name.
    karat_db::execute(
        &mut ctx.db,
        "UPDATE `tabUser` SET `first_name` = 'Zeta', `full_name` = 'Zeta' WHERE `name` = ?",
        &[Value::from(LIMITED)],
    )
    .await
    .unwrap();
    assert_eq!(search(&mut ctx, &reg, "Zeta").await, Vec::<String>::new());
    assert_eq!(
        search(&mut ctx, &reg, "Terbatas").await,
        vec!["User Terbatas"]
    );

    // `allowed_in_mentions` changed: `User.on_update` drops the key, the generator reads this transaction.
    set_limited(&mut ctx, &reg, "allowed_in_mentions", json!(0)).await;
    assert_eq!(search(&mut ctx, &reg, "Zeta").await, Vec::<String>::new());
    assert_eq!(
        search(&mut ctx, &reg, "Terbatas").await,
        Vec::<String>::new()
    );
    set_limited(&mut ctx, &reg, "allowed_in_mentions", json!(1)).await;
    assert_eq!(search(&mut ctx, &reg, "Zeta").await, vec!["Zeta"]);
    // A9: a result from a transaction that has already written is not stored in the cache.
    assert!(!ctx.site.cache.exists("users_for_mentions").await.unwrap());
    ctx.site
        .cache
        .set("users_for_mentions", &json!([]), None)
        .await
        .unwrap();

    // New User Group: `after_insert` drops `user_groups` (used to be D-4 without a controller).
    assert_eq!(
        search(&mut ctx, &reg, "kt-g3fu").await,
        Vec::<String>::new()
    );
    let mut st = karat_doc::DocState::from_dict(
        &mut ctx,
        obj(json!({
            "doctype": "User Group",
            "name": "kt-g3fu-grup",
            "user_group_members": [{ "user": LIMITED }],
        })),
    )
    .await
    .unwrap();
    karat_doc::lifecycle::insert(&mut ctx, &mut st)
        .await
        .unwrap();
    assert_eq!(
        search(&mut ctx, &reg, "kt-g3fu").await,
        vec!["kt-g3fu-grup"]
    );
    // ... while `users_for_mentions` (the marker above) is not dropped with it.
    assert!(ctx.site.cache.exists("users_for_mentions").await.unwrap());

    ctx.db.rollback_and_chain().await.unwrap();
}
