//! G3C-1 (G3-fix-u, K-M5-49, DEV-45 extended): `frappe.desk.form.utils.get_next` (`desk/form/utils.py:get_next`
//! 83-146) with a `sort_field` that the session user may not read in full, that is a masked field without unmask
//! permission (`masked_note` of KT Types) or a field with an unreadable permlevel (`hidden_amount`, permlevel 2),
//! is silently replaced by `creation` (same direction); a user with permission (`user_sysmgr`) keeps `sort_field`
//! as is. Fixture v5 KT Types: `masked_note` asc from `ktt-004` (`0812...`) -> `ktt-006`, `creation` -> `ktt-005`;
//! `hidden_amount` asc from `ktt-001` (0) -> `ktt-008`, `creation` -> `ktt-002`. Read only. Without
//! `KARAT_TEST_SITES` the tests are skipped.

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
        panic!("form must be an object")
    };
    let args = spec.bind(&form).unwrap();
    let out = (spec.handler)(ctx, args).await.unwrap();
    ctx.db.rollback_and_chain().await.unwrap();
    out
}

#[tokio::test]
async fn g3fixu_get_next_unreadable_sort_field_replaced_by_creation() {
    let Some(mut ctx) = new_ctx("user_limited@example.com").await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    // Control: a normal field and `creation` take the upstream path.
    assert_eq!(
        get_next(&mut ctx, "ktt-004", "creation").await,
        Some(json!("ktt-005"))
    );
    // Masked without unmask permission: the order of the original values (ktt-006) must not be visible.
    assert_eq!(
        get_next(&mut ctx, "ktt-004", "masked_note").await,
        Some(json!("ktt-005"))
    );
    // Unreadable permlevel 2: the same.
    assert_eq!(
        get_next(&mut ctx, "ktt-001", "hidden_amount").await,
        Some(json!("ktt-002"))
    );

    // user_sysmgr (mask permission and permlevel 2): `sort_field` is used as is.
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

/// G4B-3 (G4-fix-u, K-M5-69, review G4): MariaDB matches column identifiers case-insensitively according to its
/// Unicode folding (`utf8mb3_general1400_as_ci` in 11.8), so another spelling of a hidden field name must not get
/// past the fail-safe: `MASKED_NOTE`, `Masked_Note`, `maſked_note` (U+017F), `HIDDEN_AMOUNT`, `hıdden_amount`
/// (U+0131) are all replaced by `creation` for `user_limited`; `user_sysmgr` keeps the order of the original field.
/// Spellings that MariaDB does not match (`másked_note`, trailing space) stay on the upstream path: unknown column
/// error.
#[tokio::test]
async fn g4fixu_get_next_mariadb_identifier_spelling() {
    let Some(mut ctx) = new_ctx("user_limited@example.com").await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    for sf in ["MASKED_NOTE", "Masked_Note", "maſked_note"] {
        assert_eq!(
            get_next(&mut ctx, "ktt-004", sf).await,
            Some(json!("ktt-005")),
            "user_limited sort_field {sf:?}"
        );
    }
    for sf in ["HIDDEN_AMOUNT", "hıdden_amount"] {
        assert_eq!(
            get_next(&mut ctx, "ktt-001", sf).await,
            Some(json!("ktt-002")),
            "user_limited sort_field {sf:?}"
        );
        assert_eq!(
            get_next(&mut ctx, "ktt-004", sf).await,
            Some(json!("ktt-005")),
            "user_limited sort_field {sf:?} from ktt-004"
        );
    }
    // A normal field in upper case: not a hidden field, stays on the upstream path (MariaDB uses the column `title`).
    let title_lower = get_next(&mut ctx, "ktt-004", "title").await;
    assert_eq!(get_next(&mut ctx, "ktt-004", "TITLE").await, title_lower);

    // Spellings that MariaDB does not match: unknown column as upstream (not `creation`).
    let mut reg = Registry::new();
    karat_desk::register(&mut reg);
    let spec = reg.get("frappe.desk.form.utils.get_next").unwrap().clone();
    for sf in ["másked_note", "masked_note "] {
        let form = json!({
            "doctype": "KT Types", "value": "ktt-004", "prev": "0", "sort_order": "asc", "sort_field": sf
        });
        let Json::Object(form) = form else {
            panic!("form must be an object")
        };
        let args = spec.bind(&form).unwrap();
        let err = (spec.handler)(&mut ctx, args).await.unwrap_err();
        ctx.db.rollback_and_chain().await.unwrap();
        assert!(
            err.message.contains("1054"),
            "sort_field {sf:?}: {}",
            err.message
        );
    }

    let mut sysmgr = new_ctx("user_sysmgr@example.com").await.unwrap();
    for sf in ["MASKED_NOTE", "maſked_note"] {
        assert_eq!(
            get_next(&mut sysmgr, "ktt-004", sf).await,
            Some(json!("ktt-006")),
            "user_sysmgr sort_field {sf:?}"
        );
    }
    for sf in ["HIDDEN_AMOUNT", "hıdden_amount"] {
        assert_eq!(
            get_next(&mut sysmgr, "ktt-001", sf).await,
            Some(json!("ktt-008")),
            "user_sysmgr sort_field {sf:?}"
        );
    }
}
