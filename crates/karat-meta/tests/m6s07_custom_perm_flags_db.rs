//! Guard for the flags of `Meta.set_custom_permissions` (M6 S7a; `frappe/model/meta.py` 640): `Custom DocPerm` is not
//! read during `in_install` and `in_patch`, and still applies without a flag and during `in_migrate`.
//!
//! ```text
//! KARAT_TEST_SITES=$PWD/var/sites-karat_m6s07 cargo test -p karat-meta --test m6s07_custom_perm_flags_db
//! ```

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::ctx::RequestFlags;
use karat_core::{Ctx, RequestHead, SystemClock};
use std::path::PathBuf;
use std::sync::Arc;

#[tokio::test]
async fn custom_docperm_follows_flag() {
    let Ok(sites) = std::env::var("KARAT_TEST_SITES") else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let site = karat_db::Sites::new(PathBuf::from(sites))
        .get("karat.localhost")
        .await
        .unwrap();
    let settings = karat_db::singles::get_detached(&site, "System Settings")
        .await
        .unwrap();
    let mut ctx = Ctx::new(site, RequestHead::none(), Arc::new(SystemClock), settings);
    let install = |app: &str| RequestFlags {
        in_install: Some(app.to_owned()),
        ..RequestFlags::default()
    };
    let patch = RequestFlags {
        in_patch: true,
        ..RequestFlags::default()
    };
    let migrate = RequestFlags {
        in_migrate: true,
        ..RequestFlags::default()
    };
    for (what, flags, want) in [
        ("no flag", RequestFlags::default(), "Custom DocPerm"),
        ("in_migrate", migrate, "Custom DocPerm"),
        ("in_install frappe", install("frappe"), "DocPerm"),
        ("in_install another app", install("uji"), "DocPerm"),
        ("in_patch", patch, "DocPerm"),
        ("no flag again", RequestFlags::default(), "Custom DocPerm"),
    ] {
        ctx.flags = flags;
        let meta = karat_meta::loader::load_meta(&mut ctx, "KT Series")
            .await
            .unwrap();
        assert!(!meta.permissions.is_empty(), "{what}");
        assert!(
            meta.permissions.iter().all(|p| p.doctype == want),
            "{what}: {:?}",
            meta.permissions
        );
    }
}
