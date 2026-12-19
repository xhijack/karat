//! G3C-1 (G3-fix-u, K-M5-49, DEV-45 diperluas): `frappe.desk.form.utils.get_next` (`desk/form/utils.py:get_next`
//! 83-146) dengan `sort_field` yang tidak boleh dibaca utuh oleh session user, yaitu field ber-mask tanpa izin unmask
//! (`masked_note` KT Types) atau field permlevel tak terbaca (`hidden_amount`, permlevel 2), diganti diam-diam dengan
//! `creation` (arah sama); user ber-izin (`user_sysmgr`) tetap memakai `sort_field` apa adanya. Fixture v5 KT Types:
//! `masked_note` asc dari `ktt-004` (`0812...`) -> `ktt-006`, `creation` -> `ktt-005`; `hidden_amount` asc dari
//! `ktt-001` (0) -> `ktt-008`, `creation` -> `ktt-002`. Baca saja. Tanpa `KARAT_TEST_SITES` uji dilewati.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::{Ctx, RequestHead, SystemClock};
use karat_http::Registry;
use serde_json::{Value as Json, json};
use std::path::PathBuf;
use std::sync::Arc;

async fn new_ctx(user: &str) -> Option<Ctx> {
    let sites = std::env::var("KARAT_TEST_SITES").ok()?;
    let sites = karat_db::Sites::new(PathBuf::from(sites));
    let site = sites.get("karat.localhost").await.unwrap();
    let ss = karat_db::singles::get_detached(&site, "System Settings")
        .await
        .unwrap();
    let mut ctx = Ctx::new(
        site,
        RequestHead::for_test("GET", "/api/method/frappe.desk.form.utils.get_next", &[]),
        Arc::new(SystemClock),
        ss,
    );
    ctx.set_user(user, Some("System User".into()));
    Some(ctx)
}

async fn get_next(ctx: &mut Ctx, value: &str, sort_field: &str) -> Option<Json> {
    let mut reg = Registry::new();
    karat_desk::register(&mut reg);
    let spec = reg.get("frappe.desk.form.utils.get_next").unwrap().clone();
    let form = json!({
        "doctype": "KT Types", "value": value, "prev": "0", "sort_order": "asc", "sort_field": sort_field
    });
    let Json::Object(form) = form else {
        panic!("form harus objek")
    };
    let args = spec.bind(&form).unwrap();
    let out = (spec.handler)(ctx, args).await.unwrap();
    ctx.db.rollback_and_chain().await.unwrap();
    out
}

#[tokio::test]
async fn g3fixu_get_next_sort_field_tak_terbaca_diganti_creation() {
    let Some(mut ctx) = new_ctx("user_limited@example.com").await else {
        eprintln!("KARAT_TEST_SITES tidak diset, dilewati");
        return;
    };
    // Kontrol: field biasa dan `creation` lewat jalur upstream.
    assert_eq!(
        get_next(&mut ctx, "ktt-004", "creation").await,
        Some(json!("ktt-005"))
    );
    // Ber-mask tanpa izin unmask: urutan nilai asli (ktt-006) tidak boleh terlihat.
    assert_eq!(
        get_next(&mut ctx, "ktt-004", "masked_note").await,
        Some(json!("ktt-005"))
    );
    // Permlevel 2 tak terbaca: sama.
    assert_eq!(
        get_next(&mut ctx, "ktt-001", "hidden_amount").await,
        Some(json!("ktt-002"))
    );

    // user_sysmgr (izin mask dan permlevel 2): `sort_field` dipakai apa adanya.
    let mut sysmgr = new_ctx("user_sysmgr@example.com").await.unwrap();
    assert_eq!(
        get_next(&mut sysmgr, "ktt-004", "masked_note").await,
        Some(json!("ktt-006"))
    );
    assert_eq!(
        get_next(&mut sysmgr, "ktt-001", "hidden_amount").await,
        Some(json!("ktt-008"))
    );
}
