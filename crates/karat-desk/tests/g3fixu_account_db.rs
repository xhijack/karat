//! G3B-1 and the K-M5-52 sweep (G3-fix-u, review G3): the account endpoints of `frappe.core.doctype.user.user` with
//! an outgoing Email Account inserted by the test (fixture v5 has none; K-M5-52 without fixture v6).
//!
//! - `reset_password` (`user.py:reset_password` 1415-1442, DEV-71): a generic message and one job per request.
//! - `update_password` with `key`: D-4 S-DOC-08 (non-standard User Type, `reset_user_data` -> save of User) is
//!   raised before the commit in the middle, in `clear_sessions` of `_update_password`.
//!
//! The marker Email Account row is inserted in the test transaction without a commit: if the handler commits
//! midway, the row is still there after the rollback. Without `KARAT_TEST_SITES` the tests are skipped.
//!
//! ```text
//! KARAT_DB=karat_x KARAT_SITES_DIR=var/sites-karat_x scripts/karat-env.sh
//! KARAT_TEST_SITES=$PWD/var/sites-karat_x cargo test -p karat-desk --test g3fixu_account_db
//! ```

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::{Ctx, ExcType, FrappeError, RequestHead, SystemClock, Value};
use karat_doc::{DocState, lifecycle};
use karat_http::Registry;
use serde_json::{Value as Json, json};
use std::path::PathBuf;
use std::sync::Arc;

const SITE: &str = "karat.localhost";
const MARKER: &str = "g3fixu-outgoing-desk";

/// The tests in this file insert rows with the same name; they run in order.
static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn new_ctx(user: &str, user_type: &str) -> Option<Ctx> {
    let sites = std::env::var("KARAT_TEST_SITES").ok()?;
    let sites = karat_db::Sites::new(PathBuf::from(sites));
    let site = sites.get(SITE).await.unwrap();
    let ss = karat_db::singles::get_detached(&site, "System Settings")
        .await
        .unwrap();
    let mut ctx = Ctx::new(
        site,
        RequestHead::for_test("POST", "/api/method/x", &[]),
        Arc::new(SystemClock),
        ss,
    );
    ctx.set_user(user, Some(user_type.into()));
    karat_jobs::testing::install(&mut ctx, &Registry::default());
    Some(ctx)
}

async fn call(ctx: &mut Ctx, method: &str, form: Json) -> Result<Option<Json>, FrappeError> {
    let mut reg = Registry::new();
    karat_desk::register(&mut reg);
    let spec = reg.get(method).unwrap().clone();
    let Json::Object(form) = form else {
        panic!("form must be an object")
    };
    let args = spec.bind(&form).unwrap();
    (spec.handler)(ctx, args).await
}

async fn exec(ctx: &mut Ctx, sql: &str, params: &[Value]) {
    karat_db::execute(&mut ctx.db, sql, params).await.unwrap();
}

async fn count(ctx: &mut Ctx, sql: &str, params: &[Value]) -> i64 {
    let rows = karat_db::sql(&mut ctx.db, sql, params).await.unwrap();
    rows.first()
        .and_then(|r| r.values().next())
        .map(|v| karat_core::meta::value_cint(Some(v)))
        .unwrap_or_default()
}

async fn insert_marker(ctx: &mut Ctx) {
    exec(
        ctx,
        "INSERT INTO `tabEmail Account` (`name`, `email_id`, `default_outgoing`, `enable_outgoing`, \
         `awaiting_password`) VALUES (?, 'g3fixu-desk@example.com', 1, 1, 0)",
        &[Value::from(MARKER)],
    )
    .await;
}

async fn marker_count(ctx: &mut Ctx) -> i64 {
    count(
        ctx,
        "SELECT COUNT(*) FROM `tabEmail Account` WHERE `name` = ?",
        &[Value::from(MARKER)],
    )
    .await
}

/// G3B-1, DEV-71: `reset_password` as Guest answers with a generic message and enqueues exactly one job. The job of
/// an enabled User writes a reset key. This test has no email sender, so that job ends in the Error Log.
#[tokio::test]
async fn g3fixu_reset_password_enqueues_one_job() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = new_ctx("Guest", "Website User").await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let mut reg = Registry::new();
    karat_desk::register(&mut reg);
    karat_jobs::testing::install(&mut ctx, &reg);
    const NO_KEY: &str = "SELECT COUNT(*) FROM `tabUser` WHERE `name` IN ('user_limited@example.com', \
                          'user_disabled@example.com', 'Administrator') AND IFNULL(`reset_password_key`, '') = ''";
    const LOGS: &str = "SELECT COUNT(*) FROM `tabError Log` WHERE `method` = 'Password reset email could not be sent'";
    const CLEAN: [&str; 2] = [
        "DELETE FROM `tabError Log` WHERE `method` = 'Password reset email could not be sent'",
        "UPDATE `tabUser` SET `reset_password_key` = NULL, `last_reset_password_key_generated_on` = NULL \
         WHERE `name` = 'user_limited@example.com'",
    ];
    for sql in CLEAN {
        exec(&mut ctx, sql, &[]).await;
    }
    ctx.db.commit_and_chain().await.unwrap();
    assert_eq!(count(&mut ctx, NO_KEY, &[]).await, 3);

    let long = "x".repeat(141);
    for (user, jobs, without_key, logs) in [
        ("g3fixu-tidak-ada@example.com", 1, 3, 0),
        ("user_disabled@example.com", 1, 3, 0),
        ("Administrator", 1, 3, 0),
        (long.as_str(), 0, 3, 0),
        ("user_limited@example.com", 1, 2, 1),
    ] {
        let method = "frappe.core.doctype.user.user.reset_password";
        let res = call(&mut ctx, method, json!({ "user": user })).await;
        assert_eq!(res, Ok(None), "{user}");
        let messages: Vec<_> = ctx.message_log.drain(..).map(|m| m.message).collect();
        assert_eq!(messages.len(), 1, "{user}: {messages:?}");
        let message = messages[0].as_str().unwrap();
        assert!(
            message.contains("password reset instructions"),
            "{user}: {messages:?}"
        );
        // The job has not run yet.
        assert_eq!(count(&mut ctx, NO_KEY, &[]).await, 3, "{user}");
        ctx.db.commit_and_chain().await.unwrap();
        let ran = karat_jobs::testing::drain(&mut ctx).await.unwrap();
        assert_eq!(ran, jobs, "{user}");
        ctx.db.commit_and_chain().await.unwrap();
        assert_eq!(count(&mut ctx, NO_KEY, &[]).await, without_key, "{user}");
        assert_eq!(count(&mut ctx, LOGS, &[]).await, logs, "{user}");
    }
    for sql in CLEAN {
        exec(&mut ctx, sql, &[]).await;
    }
    ctx.db.commit_and_chain().await.unwrap();
}

/// `sha256_hash(key)` (`frappe/utils/data.py`).
fn sha256_hex(text: &str) -> String {
    use std::fmt::Write as _;
    let digest = <sha2::Sha256 as sha2::Digest>::digest(text.as_bytes());
    digest.iter().fold(String::new(), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

/// K-M5-52 sweep: `update_password` (`user.py` 1128-1182) with `key` for a User with a non-standard User Type.
/// `reset_user_data` saves the User and `set_system_user` answers D-4 S-DOC-08; that D-4 is now checked before
/// `_update_password` -> `clear_sessions` (one commit per session). After the 501 and the rollback: the committed
/// session is still there, `__Auth` is unchanged, the marker is not committed.
#[tokio::test]
async fn g3fixu_update_password_user_type_d4_before_commit() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = new_ctx("Administrator", "System User").await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let name = "g3fixu-ut-desk@example.com";
    let user_type = "G3fixu Tipe";
    let cleanup = |name: &'static str, user_type: &'static str| async move {
        let mut c = new_ctx("Administrator", "System User").await.unwrap();
        for (sql, v) in [
            ("DELETE FROM `tabHas Role` WHERE `parent` = ?", name),
            (
                "DELETE FROM `tabDocShare` WHERE `share_doctype` = 'User' AND `share_name` = ?",
                name,
            ),
            (
                "DELETE FROM `tabNotification Settings` WHERE `name` = ?",
                name,
            ),
            ("DELETE FROM `tabSessions` WHERE `user` = ?", name),
            ("DELETE FROM `tabActivity Log` WHERE `user` = ?", name),
            ("DELETE FROM `tabDefaultValue` WHERE `parent` = ?", name),
            (
                "DELETE FROM `__Auth` WHERE `doctype` = 'User' AND `name` = ?",
                name,
            ),
            ("DELETE FROM `tabUser` WHERE `name` = ?", name),
            ("DELETE FROM `tabUser Type` WHERE `name` = ?", user_type),
            ("DELETE FROM `tabEmail Account` WHERE `name` = ?", MARKER),
        ] {
            exec(&mut c, sql, &[Value::from(v)]).await;
        }
        c.db.commit_and_chain().await.unwrap();
    };
    cleanup(name, user_type).await;
    let doc = json!({"doctype": "User", "email": name, "first_name": "G3fixu UT",
        "send_welcome_email": 0, "new_password": "Karat#Lama-Sandi-9"});
    let Json::Object(doc) = doc else {
        unreachable!()
    };
    let mut st = DocState::from_dict(&mut ctx, doc).await.unwrap();
    lifecycle::insert(&mut ctx, &mut st).await.unwrap();
    let key = "g3fixukey0123456789";
    exec(
        &mut ctx,
        "INSERT INTO `tabUser Type` (`name`, `is_standard`) VALUES (?, 0)",
        &[Value::from(user_type)],
    )
    .await;
    exec(
        &mut ctx,
        "UPDATE `tabUser` SET `user_type` = ?, `reset_password_key` = ?, \
         `last_reset_password_key_generated_on` = '2099-01-01 00:00:00' WHERE `name` = ?",
        &[
            Value::from(user_type),
            Value::from(sha256_hex(key).as_str()),
            Value::from(name),
        ],
    )
    .await;
    exec(
        &mut ctx,
        "INSERT INTO `tabSessions` (`user`, `sid`, `sessiondata`, `lastupdate`, `status`) \
         VALUES (?, 'g3fixuutsid1', '{}', NOW(6), 'Active')",
        &[Value::from(name)],
    )
    .await;
    ctx.db.commit_and_chain().await.unwrap();
    let hash_sql = "SELECT COUNT(*) FROM `__Auth` WHERE `doctype` = 'User' AND `name` = ? \
                    AND `fieldname` = 'password' AND `password` = ?";
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `password` FROM `__Auth` WHERE `doctype` = 'User' AND `name` = ? AND `fieldname` = 'password'",
        &[Value::from(name)],
    )
    .await
    .unwrap();
    let hash_before = rows
        .first()
        .and_then(|r| r.get("password").cloned())
        .unwrap();

    ctx.set_user("Guest", Some("Website User".into()));
    insert_marker(&mut ctx).await;
    let err = call(
        &mut ctx,
        "frappe.core.doctype.user.user.update_password",
        json!({ "new_password": "Karat#Baru-Sandi-27", "key": key, "logout_all_sessions": 1 }),
    )
    .await
    .unwrap_err();
    ctx.db.rollback_and_chain().await.unwrap();
    let sessions = count(
        &mut ctx,
        "SELECT COUNT(*) FROM `tabSessions` WHERE `user` = ?",
        &[Value::from(name)],
    )
    .await;
    let same_hash = count(&mut ctx, hash_sql, &[Value::from(name), hash_before]).await;
    let marker = marker_count(&mut ctx).await;
    cleanup(name, user_type).await;
    assert_eq!(err.exc, ExcType::NotImplementedError, "{err:?}");
    assert!(
        err.message.contains("non-standard User Type"),
        "{}",
        err.message
    );
    assert_eq!(marker, 0, "a commit in the middle before D-4");
    assert_eq!(sessions, 1, "the session was deleted before D-4");
    assert_eq!(same_hash, 1, "the password changed before D-4");
}
