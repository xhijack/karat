//! G3C-3 (G3-fix-u, K-M5-50): `frappe.desk.search.get_names_for_mentions` (`desk/search.py` 564-600) membaca
//! `frappe.cache.get_value("users_for_mentions" | "user_groups", generator)` tanpa kedaluwarsa, seperti upstream.
//! Perubahan `full_name` tidak membuang cache (basi seperti oracle); `User.on_update` membuangnya bila
//! `allowed_in_mentions` berubah (`user.py` 374-377) dan `UserGroup.after_insert` membuang `user_groups`
//! (`user_group.py` 24).
//!
//! Cache site memakai `MemoryBackend` sendiri (aturan A9, K-M5-9: tidak menyentuh kunci Redis bersama); semua tulisan
//! di transaksi uji yang di-rollback. Tanpa `KARAT_TEST_SITES` uji dilewati.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::{Ctx, RequestHead, SystemClock, Value};
use karat_http::Registry;
use serde_json::{Map, Value as Json, json};
use std::path::PathBuf;
use std::sync::Arc;

const LIMITED: &str = "user_limited@example.com";

/// `Ctx` Administrator di site `karat.localhost` dengan cache memori pribadi.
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
        panic!("form harus objek")
    };
    let args = spec.bind(&form).unwrap();
    (spec.handler)(ctx, args).await.unwrap()
}

/// Nilai `value` hasil `get_names_for_mentions(search_term)`.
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
        _ => panic!("bukan objek"),
    }
}

#[tokio::test]
async fn g3fixu_mentions_cache_seperti_upstream() {
    let Some(mut ctx) = new_ctx().await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    let mut reg = Registry::new();
    karat_desk::register(&mut reg);
    // `User.on_update` meng-enqueue `create_contact` sesudah commit (uji ini rollback, job tidak pernah jalan).
    karat_jobs::testing::install(&mut ctx, &reg);

    // Menghangatkan `users_for_mentions` dan `user_groups`.
    assert_eq!(
        search(&mut ctx, &reg, "Terbatas").await,
        vec!["User Terbatas"]
    );

    // full_name berubah (tanpa lewat controller): cache tetap memberi nama lama.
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

    // `allowed_in_mentions` berubah: `User.on_update` membuang kunci, generator membaca transaksi ini.
    set_limited(&mut ctx, &reg, "allowed_in_mentions", json!(0)).await;
    assert_eq!(search(&mut ctx, &reg, "Zeta").await, Vec::<String>::new());
    assert_eq!(
        search(&mut ctx, &reg, "Terbatas").await,
        Vec::<String>::new()
    );
    set_limited(&mut ctx, &reg, "allowed_in_mentions", json!(1)).await;
    assert_eq!(search(&mut ctx, &reg, "Zeta").await, vec!["Zeta"]);
    // A9: hasil dari transaksi yang sudah menulis tidak disimpan ke cache.
    assert!(!ctx.site.cache.exists("users_for_mentions").await.unwrap());
    ctx.site
        .cache
        .set("users_for_mentions", &json!([]), None)
        .await
        .unwrap();

    // User Group baru: `after_insert` membuang `user_groups` (tanpa controller dulu D-4).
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
    // ... sedangkan `users_for_mentions` (penanda di atas) tidak ikut dibuang.
    assert!(ctx.site.cache.exists("users_for_mentions").await.unwrap());

    ctx.db.rollback_and_chain().await.unwrap();
}
