//! `property_setter.py:on_update` (70-75): inside a patch `make_property_setter` does not check the fields of its
//! DocType again (FR-SDK-5). Needs `KARAT_TEST_SITES`; nothing is committed.

#![allow(clippy::unwrap_used)]

use karat_core::{Ctx, ExcType, FrappeResult, RequestHead, SystemClock, Value};
use karat_doc::custom::property_setter::{MakePs, make_property_setter};
use std::path::PathBuf;
use std::sync::Arc;

async fn ctx() -> Option<Ctx> {
    let sites = karat_db::Sites::new(PathBuf::from(std::env::var("KARAT_TEST_SITES").ok()?));
    let site = sites.get("karat.localhost").await.unwrap();
    let settings = karat_db::singles::get_detached(&site, "System Settings")
        .await
        .unwrap();
    let head = RequestHead::for_test("POST", "/api/method/x", &[]);
    let mut ctx = Ctx::new(site, head, Arc::new(SystemClock), settings);
    ctx.set_user("Administrator", Some("System User".into()));
    Some(ctx)
}

/// Rejected by `validate_fields` (`check_illegal_default`), which itself does not read `in_patch`.
async fn default_not_an_option(ctx: &mut Ctx) -> FrappeResult<()> {
    let mut args = MakePs::new("KT Simple", "default", Value::from("Tidak Ada"));
    args.fieldname = Some("status".to_owned());
    make_property_setter(ctx, args).await
}

#[tokio::test]
async fn field_checks_skipped_only_inside_patch() {
    for in_patch in [false, true] {
        let Some(mut ctx) = ctx().await else {
            return;
        };
        ctx.flags.in_patch = in_patch;
        let result = default_not_an_option(&mut ctx).await;
        if in_patch {
            result.unwrap();
        } else {
            let err = result.unwrap_err();
            assert_eq!(err.exc, ExcType::ValidationError, "{err}");
            assert!(
                err.to_string().contains("must be in the list of options"),
                "{err}"
            );
        }
    }
}
