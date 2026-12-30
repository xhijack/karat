//! G4B-1 and G4B-2 (a) (G4-fix-u, K-M5-69, K-M5-70, review G4): the account endpoints of
//! `frappe.core.doctype.user.user` with configuration-based S-DOC-08 guards inserted by the test (fixture v5 has
//! none; K-M5-64 without fixture v6).
//!
//! - `reset_password` (`user.py:reset_password` 1415-1442): the guard on `db_set` of User (Notification on
//!   User) and the guard on the Error Log insert (enabled standard Notification "Error Log", non-standard User
//!   Type) are checked before `get_user_doc`.
//! - `update_password` (`user.py:update_password` 1128-1182): the guards on the User save (`reset_user_data`) and
//!   on the Activity Log insert (`login_as` -> `login_feed`) are checked before `_update_password` ->
//!   `clear_sessions` (one commit per session).
//!
//! The configuration rows are committed (guards are read over a detached connection) and removed at the end of each
//! test; the tests run in order (A9, K-M5-9). Without `KARAT_TEST_SITES` the tests are skipped.
//!
//! ```text
//! KARAT_DB=karat_x KARAT_SITES_DIR=var/sites-karat_x scripts/karat-env.sh
//! KARAT_TEST_SITES=$PWD/var/sites-karat_x cargo test -p karat-desk --test g4fixu_account_db
//! ```

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::{Ctx, ExcType, FrappeError, RequestHead, SystemClock, Value};
use karat_http::Registry;
use serde_json::{Value as Json, json};
use std::path::PathBuf;
use std::sync::Arc;

const SITE: &str = "karat.localhost";
const NOTIF_USER: &str = "g4fixu-notif-user";
const USER_TYPE: &str = "G4fixu Tipe";

/// The tests in this file insert and delete shared configuration rows; they run in order.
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

/// The S-DOC-08 guard configurations under test.
#[derive(Debug, Clone, Copy)]
enum Config {
    /// Notification on User (event Save, System Notification): guard on `db_set` of User.
    NotificationUser,
    /// The fixture's standard Notification "Error Log", enabled: guard on the Error Log insert.
    NotificationErrorLog,
    /// Non-standard User Type: guard on the Error Log insert (a `GUARD_SQL` source without a DocType parameter).
    UserType,
    /// Notification on Activity Log (event New): guard on the Activity Log insert of `logout_feed`/`login_feed`.
    NotificationActivityLog,
}

async fn set_config(config: Config, on: bool) {
    let mut c = new_ctx("Administrator", "System User").await.unwrap();
    exec(
        &mut c,
        "DELETE FROM `tabNotification` WHERE `name` = ?",
        &[Value::from(NOTIF_USER)],
    )
    .await;
    exec(
        &mut c,
        "DELETE FROM `tabUser Type` WHERE `name` = ?",
        &[Value::from(USER_TYPE)],
    )
    .await;
    exec(
        &mut c,
        "UPDATE `tabNotification` SET `enabled` = 0 WHERE `name` = 'Error Log'",
        &[],
    )
    .await;
    if on {
        match config {
            Config::NotificationUser => {
                exec(
                    &mut c,
                    "INSERT INTO `tabNotification` (`name`, `enabled`, `channel`, `event`, `document_type`, \
                     `subject`) VALUES (?, 1, 'System Notification', 'Save', 'User', 'g4fixu')",
                    &[Value::from(NOTIF_USER)],
                )
                .await;
            }
            Config::NotificationErrorLog => {
                exec(
                    &mut c,
                    "UPDATE `tabNotification` SET `enabled` = 1 WHERE `name` = 'Error Log'",
                    &[],
                )
                .await;
            }
            Config::UserType => {
                exec(
                    &mut c,
                    "INSERT INTO `tabUser Type` (`name`, `is_standard`) VALUES (?, 0)",
                    &[Value::from(USER_TYPE)],
                )
                .await;
            }
            Config::NotificationActivityLog => {
                exec(
                    &mut c,
                    "INSERT INTO `tabNotification` (`name`, `enabled`, `channel`, `event`, `document_type`, \
                     `subject`) VALUES (?, 1, 'System Notification', 'New', 'Activity Log', 'g4fixu')",
                    &[Value::from(NOTIF_USER)],
                )
                .await;
            }
        }
    }
    c.db.commit_and_chain().await.unwrap();
}

/// G4B-1: for every configuration, `reset_password` as Guest answers the same D-4 for an enabled user
/// (`user_limited`), a user that does not exist, a disabled user (`user_disabled`), and Administrator; the enabled
/// user's `reset_password_key` and the number of Error Logs do not change.
#[tokio::test]
async fn g4fixu_reset_password_guard_s_doc_08() {
    let _serial = SERIAL.lock().await;
    if new_ctx("Guest", "Website User").await.is_none() {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    }
    let key_sql = "SELECT COUNT(*) FROM `tabUser` WHERE `name` = 'user_limited@example.com' \
                   AND IFNULL(`reset_password_key`, '') = ''";
    let log_sql = "SELECT COUNT(*) FROM `tabError Log`";
    let mut failures = Vec::new();
    for (config, expect) in [
        (
            Config::NotificationUser,
            "saving User with an active Notification",
        ),
        (
            Config::NotificationErrorLog,
            "saving Error Log with an active Notification",
        ),
        (
            Config::UserType,
            "saving Error Log with an active User Type",
        ),
    ] {
        set_config(config, true).await;
        // A new site per configuration: the guard cache (L1 with epochs) is not filled yet.
        let mut ctx = new_ctx("Guest", "Website User").await.unwrap();
        let logs_before = count(&mut ctx, log_sql, &[]).await;
        let mut answers = Vec::new();
        for user in [
            "user_limited@example.com",
            "g4fixu-tidak-ada@example.com",
            "user_disabled@example.com",
            "Administrator",
        ] {
            let res = call(
                &mut ctx,
                "frappe.core.doctype.user.user.reset_password",
                json!({ "user": user }),
            )
            .await;
            let key_clean = count(&mut ctx, key_sql, &[]).await;
            let logs = count(&mut ctx, log_sql, &[]).await;
            ctx.db.rollback_and_chain().await.unwrap();
            answers.push((user, res.map_err(|e| (e.exc, e.message)), key_clean, logs));
        }
        set_config(config, false).await;
        for (user, res, key_clean, logs) in &answers {
            if res != &answers[0].1 {
                failures.push(format!("{config:?} {user}: {res:?} != {:?}", answers[0].1));
            }
            if *key_clean != 1 {
                failures.push(format!("{config:?} {user}: reset_password_key was written"));
            }
            if *logs != logs_before {
                failures.push(format!("{config:?} {user}: the Error Log grew"));
            }
        }
        match &answers[0].1 {
            Err((ExcType::NotImplementedError, msg)) if msg.contains(expect) => {}
            other => failures.push(format!("{config:?}: answer {other:?}, expected {expect}")),
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");

    // Control: without configuration, a missing user and an enabled user get the generic answer (None).
    let mut ctx = new_ctx("Guest", "Website User").await.unwrap();
    for user in ["g4fixu-tidak-ada@example.com", "user_limited@example.com"] {
        let res = call(
            &mut ctx,
            "frappe.core.doctype.user.user.reset_password",
            json!({ "user": user }),
        )
        .await
        .unwrap();
        ctx.db.rollback_and_chain().await.unwrap();
        assert_eq!(res, None, "{user}");
    }
}

const UP_USER: &str = "g4fixu-up@example.com";
const UP_KEY: &str = "g4fixukey0123456789abcdef";

fn sha256_hex(text: &str) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(text.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

async fn up_cleanup() {
    let mut c = new_ctx("Administrator", "System User").await.unwrap();
    for sql in [
        "DELETE FROM `tabHas Role` WHERE `parent` = ?",
        "DELETE FROM `tabDocShare` WHERE `share_doctype` = 'User' AND `share_name` = ?",
        "DELETE FROM `tabNotification Settings` WHERE `name` = ?",
        "DELETE FROM `tabSessions` WHERE `user` = ?",
        "DELETE FROM `tabActivity Log` WHERE `user` = ?",
        "DELETE FROM `tabDefaultValue` WHERE `parent` = ?",
        "DELETE FROM `tabVersion` WHERE `ref_doctype` = 'User' AND `docname` = ?",
        "DELETE FROM `__Auth` WHERE `doctype` = 'User' AND `name` = ?",
        "DELETE FROM `tabUser` WHERE `name` = ?",
    ] {
        exec(&mut c, sql, &[Value::from(UP_USER)]).await;
    }
    c.db.commit_and_chain().await.unwrap();
}

/// Test user with a password, `reset_password_key` = sha256(`UP_KEY`) that has not expired, and `sessions` rows in
/// `tabSessions`; returns the `__Auth` hash of the password.
async fn up_setup(sessions: usize) -> Value {
    let mut ctx = new_ctx("Administrator", "System User").await.unwrap();
    let doc = json!({"doctype": "User", "email": UP_USER, "first_name": "G4fixu UP",
        "send_welcome_email": 0, "new_password": "Karat#Lama-Sandi-9"});
    let Json::Object(doc) = doc else {
        unreachable!()
    };
    let mut st = karat_doc::DocState::from_dict(&mut ctx, doc).await.unwrap();
    karat_doc::lifecycle::insert(&mut ctx, &mut st)
        .await
        .unwrap();
    exec(
        &mut ctx,
        "UPDATE `tabUser` SET `reset_password_key` = ?, `last_reset_password_key_generated_on` = '2099-01-01 00:00:00' \
         WHERE `name` = ?",
        &[Value::from(sha256_hex(UP_KEY).as_str()), Value::from(UP_USER)],
    )
    .await;
    for i in 0..sessions {
        exec(
            &mut ctx,
            "INSERT INTO `tabSessions` (`user`, `sid`, `sessiondata`, `lastupdate`, `status`) \
             VALUES (?, ?, '{}', NOW(6), 'Active')",
            &[Value::from(UP_USER), Value::from(format!("g4fixuupsid{i}"))],
        )
        .await;
    }
    ctx.db.commit_and_chain().await.unwrap();
    let rows = karat_db::sql(
        &mut ctx.db,
        "SELECT `password` FROM `__Auth` WHERE `doctype` = 'User' AND `name` = ? AND `fieldname` = 'password'",
        &[Value::from(UP_USER)],
    )
    .await
    .unwrap();
    rows.first()
        .and_then(|r| r.get("password").cloned())
        .unwrap()
}

/// G4B-2 (a) (K-M5-69) and K-M5-63 b: `update_password` with `key` (Guest, `logout_all_sessions` 0 and System
/// Settings `logout_on_password_reset` 1, the fixture default). The guard on the User save (`reset_user_data`) and
/// the guard on the Activity Log insert (`login_as` -> `login_feed` after the commit of `Session.start`) are raised
/// before `_update_password`: after the 501 and the rollback, `__Auth` and `tabSessions` are unchanged and there is
/// no Activity Log. Old code: the old sessions were deleted and the password was committed by `clear_sessions`
/// before the D-4 of the User save; with the Activity Log guard and no old sessions, the password and the new
/// session were committed by `Session.start` before the D-4 of `login_feed` (an orphan session).
#[tokio::test]
async fn g4fixu_update_password_guard_s_doc_08_before_commit() {
    let _serial = SERIAL.lock().await;
    if new_ctx("Guest", "Website User").await.is_none() {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    }
    let mut failures = Vec::new();
    for (config, sessions, expect) in [
        (
            Config::NotificationUser,
            2,
            "saving User with an active Notification",
        ),
        (
            Config::NotificationActivityLog,
            0,
            "saving Activity Log with an active Notification",
        ),
    ] {
        up_cleanup().await;
        let hash_before = up_setup(sessions).await;
        set_config(config, true).await;
        let mut ctx = new_ctx("Guest", "Website User").await.unwrap();
        // The composition of `karat serve`: the AuthEvents bridge (Activity Log) and `frappe.local.login_manager`.
        let mut reg = Registry::new();
        reg.auth_events(Arc::new(karat_doc::activity_log::ActivityLogEvents));
        karat_http::bridge::install(&reg, &mut ctx);
        ctx.ext.insert(karat_auth::login::LoginManager::default());
        let res = call(
            &mut ctx,
            "frappe.core.doctype.user.user.update_password",
            json!({ "new_password": "Karat#Baru-Sandi-27", "key": UP_KEY }),
        )
        .await;
        ctx.db.rollback_and_chain().await.unwrap();
        set_config(config, false).await;
        let mut c = new_ctx("Administrator", "System User").await.unwrap();
        let sessions_after = count(
            &mut c,
            "SELECT COUNT(*) FROM `tabSessions` WHERE `user` = ?",
            &[Value::from(UP_USER)],
        )
        .await;
        let same_hash = count(
            &mut c,
            "SELECT COUNT(*) FROM `__Auth` WHERE `doctype` = 'User' AND `name` = ? \
             AND `fieldname` = 'password' AND `password` = ?",
            &[Value::from(UP_USER), hash_before],
        )
        .await;
        let logs = count(
            &mut c,
            "SELECT COUNT(*) FROM `tabActivity Log` WHERE `user` = ?",
            &[Value::from(UP_USER)],
        )
        .await;
        match &res {
            Err(e) if e.exc == ExcType::NotImplementedError && e.message.contains(expect) => {}
            other => failures.push(format!("{config:?}: answer {other:?}, expected {expect}")),
        }
        if sessions_after != sessions as i64 {
            failures.push(format!(
                "{config:?}: sessions {sessions_after}, expected {sessions} (commit in the middle before D-4)"
            ));
        }
        if same_hash != 1 {
            failures.push(format!("{config:?}: the password changed before D-4"));
        }
        if logs != 0 {
            failures.push(format!("{config:?}: Activity Log was committed ({logs})"));
        }
    }
    up_cleanup().await;
    assert!(failures.is_empty(), "{failures:#?}");
}

const ERRLOG: &str = "g4fixu-errlog-1";
const ERRLOG_COMMENT: &str = "g4fixu-errlog-c1";

async fn errlog_cleanup(c: &mut Ctx) {
    exec(
        c,
        "DELETE FROM `tabComment` WHERE `name` = ?",
        &[Value::from(ERRLOG_COMMENT)],
    )
    .await;
    exec(
        c,
        "DELETE FROM `tabError Log` WHERE `name` = ?",
        &[Value::from(ERRLOG)],
    )
    .await;
    c.db.commit_and_chain().await.unwrap();
}

/// K-M5-63 b: `getdoc` of an Error Log that has not been seen. `ErrorLog.onload` commits `seen=1`; the D-4 for
/// Comment markdown (S-DESK-09, markdown2 table) in `get_docinfo` is now checked before that commit, so `seen` is
/// still 0 after the 501. Control without a Comment: `getdoc` passes and `seen=1` is committed as upstream. Old
/// code: `seen=1` was committed, then 501.
#[tokio::test]
async fn g4fixu_getdoc_error_log_d4_before_seen_commit() {
    let _serial = SERIAL.lock().await;
    let Some(mut c) = new_ctx("Administrator", "System User").await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    errlog_cleanup(&mut c).await;
    exec(
        &mut c,
        "INSERT INTO `tabError Log` (`name`, `creation`, `modified`, `owner`, `modified_by`, `method`, `error`, \
         `seen`) VALUES (?, NOW(6), NOW(6), 'Administrator', 'Administrator', 'g4fixu', 'g4fixu', 0)",
        &[Value::from(ERRLOG)],
    )
    .await;
    exec(
        &mut c,
        "INSERT INTO `tabComment` (`name`, `creation`, `modified`, `owner`, `modified_by`, `comment_type`, \
         `reference_doctype`, `reference_name`, `content`, `comment_email`, `comment_by`) VALUES (?, NOW(6), \
         NOW(6), 'Administrator', 'Administrator', 'Comment', 'Error Log', ?, ?, 'Administrator', 'Administrator')",
        &[
            Value::from(ERRLOG_COMMENT),
            Value::from(ERRLOG),
            Value::from("a | b\n--- | ---"),
        ],
    )
    .await;
    c.db.commit_and_chain().await.unwrap();
    let seen_sql = "SELECT `seen` FROM `tabError Log` WHERE `name` = ?";

    let mut ctx = new_ctx("Administrator", "System User").await.unwrap();
    let res = call(
        &mut ctx,
        "frappe.desk.form.load.getdoc",
        json!({ "doctype": "Error Log", "name": ERRLOG }),
    )
    .await;
    ctx.db.rollback_and_chain().await.unwrap();
    let seen_after_d4 = count(&mut c, seen_sql, &[Value::from(ERRLOG)]).await;

    exec(
        &mut c,
        "DELETE FROM `tabComment` WHERE `name` = ?",
        &[Value::from(ERRLOG_COMMENT)],
    )
    .await;
    c.db.commit_and_chain().await.unwrap();
    let mut ctx = new_ctx("Administrator", "System User").await.unwrap();
    let control = call(
        &mut ctx,
        "frappe.desk.form.load.getdoc",
        json!({ "doctype": "Error Log", "name": ERRLOG }),
    )
    .await;
    ctx.db.rollback_and_chain().await.unwrap();
    let seen_after_control = count(&mut c, seen_sql, &[Value::from(ERRLOG)]).await;
    errlog_cleanup(&mut c).await;

    let err = res.unwrap_err();
    assert_eq!(err.exc, ExcType::NotImplementedError, "{err:?}");
    assert!(err.message.contains("table"), "{}", err.message);
    assert_eq!(seen_after_d4, 0, "seen=1 was committed before D-4");
    assert!(control.is_ok(), "{control:?}");
    assert_eq!(seen_after_control, 1, "onload did not commit seen=1");
}

/// K-M5-72 (G4A-2): `sign_up` as Guest (`user.py:sign_up` 1321-1366). Fixture `disable_signup` 1 -> 417
/// ValidationError "Sign Up is disabled" without a new User; with signup enabled (Website Settings changed in the
/// test transaction, `singles::get` reads a transaction that has writes) it creates a Website User. This test has
/// no email sender, so the answer is 2.
#[tokio::test]
async fn g4fixu_sign_up_disable_signup() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = new_ctx("Guest", "Website User").await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let email = "g4fixu-signup@example.com";
    let form = json!({ "email": email, "full_name": "G4fixu Signup", "redirect_to": "" });
    let user_sql = "SELECT COUNT(*) FROM `tabUser` WHERE (`name` = ? OR `email` = ?)";
    let params = [Value::from(email), Value::from(email)];

    let err = call(
        &mut ctx,
        "frappe.core.doctype.user.user.sign_up",
        form.clone(),
    )
    .await
    .unwrap_err();
    assert_eq!(err.exc, ExcType::ValidationError, "{err:?}");
    assert_eq!(err.message, "Sign Up is disabled");
    assert_eq!(count(&mut ctx, user_sql, &params).await, 0);
    ctx.db.rollback_and_chain().await.unwrap();

    exec(
        &mut ctx,
        "UPDATE `tabSingles` SET `value` = '0' WHERE `doctype` = 'Website Settings' AND `field` = 'disable_signup'",
        &[],
    )
    .await;
    let res = call(&mut ctx, "frappe.core.doctype.user.user.sign_up", form)
        .await
        .unwrap();
    let message = "Please ask your administrator to verify your sign-up";
    assert_eq!(res, Some(json!([2, message])));
    let website_user = format!("{user_sql} AND `user_type` = 'Website User' AND `enabled` = 1");
    assert_eq!(count(&mut ctx, &website_user, &params).await, 1);
    ctx.db.rollback_and_chain().await.unwrap();
    assert_eq!(count(&mut ctx, user_sql, &params).await, 0);
    // `tabError Log` is MyISAM: the failed email is logged even with a rollback.
    exec(
        &mut ctx,
        "DELETE FROM `tabError Log` WHERE `reference_doctype` = 'User' AND `reference_name` = ?",
        &params[..1],
    )
    .await;
    ctx.db.commit_and_chain().await.unwrap();
}
