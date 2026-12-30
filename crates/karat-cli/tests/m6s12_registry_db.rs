//! `karat_cli::registry()` installs the real email sender (M6 S12, M6-D15): without it `karat_core::email` behaves
//! like a site without an outgoing account, and no email is ever sent.
//!
//! ```text
//! KARAT_TEST_SITES=$PWD/var/sites-karat_x cargo test -p karat-cli --test m6s12_registry_db
//! ```

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::{Ctx, RequestHead, SystemClock};
use std::path::PathBuf;
use std::sync::Arc;

#[tokio::test]
async fn registry_installs_email_sender() {
    let Ok(sites) = std::env::var("KARAT_TEST_SITES") else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let reg = karat_cli::registry();
    for method in [
        "frappe.email.queue.flush",
        "frappe.email.queue.retry_sending_emails",
    ] {
        assert!(reg.get_job(method).is_some(), "{method}");
    }
    let site = karat_db::Sites::new(PathBuf::from(sites))
        .get("karat.localhost")
        .await
        .unwrap();
    let settings = karat_db::singles::get_detached(&site, "System Settings")
        .await
        .unwrap();
    // Nothing is committed: every state has its own request.
    for enabled in [0, 1] {
        let head = RequestHead::for_test("POST", "/api/method/x", &[]);
        let clock = Arc::new(SystemClock);
        let mut ctx = Ctx::new(site.clone(), head, clock, settings.clone());
        for sql in [
            "DELETE FROM `tabEmail Account`".to_owned(),
            format!(
                "INSERT INTO `tabEmail Account` (`name`, `email_id`, `enable_outgoing`, `default_outgoing`) \
                 VALUES ('m6s12', 'm6s12@example.com', {enabled}, {enabled})"
            ),
        ] {
            karat_db::execute(&mut ctx.db, &sql, &[]).await.unwrap();
        }
        let has = karat_core::email::has_outgoing(&mut ctx).await.unwrap();
        assert_eq!(has, enabled == 1);
    }
}
