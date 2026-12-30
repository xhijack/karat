//! K-M5-84 (G4-fix-u wave 5b; review G4 section 6 VP-1, VP-2, VP-SK-1; ADR 0003 "Perluasan K-M5-70"): the side
//! writes of a User save (Notification Settings `toggle_notifications`, DocShare `share_with_self` with its
//! "Shared" Comment, File `attach_files_to_document` for `user_image`, and Version `save_version`) under
//! configuration-based S-DOC-08 guards are checked before the first commit point of the User save path:
//!
//! 1. `User.validate` -> `check_enable_disable` -> `logout_user` (`frappe/core/doctype/user/user.py` 395-405 ->
//!    `frappe/sessions.py:delete_session`, commit `chain=True`);
//! 2. `User.on_update` -> `set_new_password` -> `_update_password` (407-412 -> `clear_sessions`) together with a
//!    tracked field (`bio`);
//! 3. `User.on_update` with a changed `user_type` -> `clear_sessions(force=True)` (341-380);
//! 4. the endpoint `update_password` (1130-1182) -> `_update_password`, then `reset_user_data` ->
//!    `user_doc.save()`, the `old_password` and `key` paths (including reuse of the key after the 501).
//!
//! The sweep of the general User save path adds File from a Text Editor with a data URL image (`run_validate` after
//! point 1) and `savedocs` -> `get_docinfo` (D-4 S-DESK-09/S-DOC-10 after the save).
//!
//! Every case: 501 S-DOC-08 (Server Script on Version: 403 `ServerScriptNotEnabled` since M6 S2, DEV-62) and, after
//! the rollback, `__Auth`, `tabSessions`, Activity Log, the User row (`modified`, `user_type`, `bio`, `enabled`,
//! `reset_password_key`), `tabHas Role`, Notification Settings, Version, and File are unchanged. The control
//! without configuration succeeds like the OE (`write/user/save_side_writes_guard_s_doc_08`). The configuration
//! rows are committed (guards are read over a detached connection) and removed; the tests run in order (A9,
//! K-M5-9). Without `KARAT_TEST_SITES` the tests are skipped.
//!
//! ```text
//! KARAT_DB=karat_x KARAT_SITES_DIR=var/sites-karat_x scripts/karat-env.sh
//! KARAT_TEST_SITES=$PWD/var/sites-karat_x cargo test -p karat-desk --test g4fixu_user_save_side_writes_db
//! ```

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::{Ctx, ExcType, FrappeError, RequestHead, SystemClock, Value};
use karat_http::Registry;
use serde_json::{Value as Json, json};
use std::path::PathBuf;
use std::sync::Arc;

const SITE: &str = "karat.localhost";
const SW_USER: &str = "g4fixu-sw@example.com";
const OLD_PW: &str = "Karat#Lama-Sandi-9";
const NEW_PW: &str = "Karat#Baru-Sandi-27";
const KEY: &str = "g4fixuswkey0123456789abcdef";
const CFG: &str = "g4fixu-sw-cfg";
const IMAGE: &str = "/files/g4fixu-sw-avatar.png";
/// Text Editor `email_signature` with a data URL image (`_extract_images_from_text_editor` in `run_validate`).
const SIGNATURE: &str = r#"<p><img src="data:image/png;base64,iVBORw0KGgo="></p>"#;
const SESSIONS: i64 = 2;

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

/// The composition of `karat serve`: the `AuthEvents` bridge (Activity Log) and `frappe.local.login_manager`
/// (required by `logout_user` in `check_enable_disable`).
fn install_request_parts(ctx: &mut Ctx) {
    let mut reg = Registry::new();
    reg.auth_events(Arc::new(karat_doc::activity_log::ActivityLogEvents));
    karat_http::bridge::install(&reg, ctx);
    ctx.ext.insert(karat_auth::login::LoginManager::default());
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

fn sha256_hex(text: &str) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(text.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// The S-DOC-08 guard configurations under test (all `GUARD_SQL` sources are read with one query per DocType).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Config {
    /// Notification on DocShare (`share_with_self` -> `add_docshare` -> DocShare.save).
    NotificationDocShare,
    /// Notification on Notification Settings (`toggle_notifications` -> Notification Settings.save).
    NotificationSettings,
    /// Notification on Version (`save_version`, User `track_changes`).
    NotificationVersion,
    /// Another `GUARD_SQL` source: Webhook on DocShare.
    WebhookDocShare,
    /// Server Script of type DocType Event on Version (`karat_doc::server_script::doc_event_gate`, M6 S2).
    ServerScriptVersion,
    /// Notification on File (`attach_files_to_document` for `user_image`).
    NotificationFile,
}

impl Config {
    fn expect(self) -> &'static str {
        match self {
            Config::NotificationDocShare => "saving DocShare with an active Notification",
            Config::NotificationSettings => {
                "saving Notification Settings with an active Notification"
            }
            Config::NotificationVersion => "saving Version with an active Notification",
            Config::WebhookDocShare => "saving DocShare with an active Webhook",
            Config::ServerScriptVersion => "Server Scripts are disabled.",
            Config::NotificationFile => "saving File with an active Notification",
        }
    }

    /// Error class: D-4 501, except Server Script, which is answered with 403 like Frappe with Server Scripts turned
    /// off.
    fn exc(self) -> ExcType {
        match self {
            Config::ServerScriptVersion => ExcType::ServerScriptNotEnabled,
            _ => ExcType::NotImplementedError,
        }
    }
}

async fn clear_config(c: &mut Ctx) {
    for sql in [
        "DELETE FROM `tabNotification` WHERE `name` = ?",
        "DELETE FROM `tabWebhook` WHERE `name` = ?",
        "DELETE FROM `tabServer Script` WHERE `name` = ?",
    ] {
        exec(c, sql, &[Value::from(CFG)]).await;
    }
}

async fn set_config(config: Option<Config>) {
    let mut c = new_ctx("Administrator", "System User").await.unwrap();
    clear_config(&mut c).await;
    let notification = |dt: &'static str| (dt, "Save");
    let row = match config {
        None => None,
        Some(Config::NotificationDocShare) => Some(notification("DocShare")),
        Some(Config::NotificationSettings) => Some(notification("Notification Settings")),
        Some(Config::NotificationVersion) => Some(("Version", "New")),
        Some(Config::NotificationFile) => Some(("File", "New")),
        Some(Config::WebhookDocShare) => {
            exec(
                &mut c,
                "INSERT INTO `tabWebhook` (`name`, `enabled`, `webhook_doctype`, `webhook_docevent`, `request_url`) \
                 VALUES (?, 1, 'DocShare', 'on_update', 'http://127.0.0.1:9/g4fixu')",
                &[Value::from(CFG)],
            )
            .await;
            None
        }
        Some(Config::ServerScriptVersion) => {
            exec(
                &mut c,
                "INSERT INTO `tabServer Script` (`name`, `script_type`, `reference_doctype`, `doctype_event`, \
                 `disabled`, `script`) VALUES (?, 'DocType Event', 'Version', 'Before Insert', 0, 'pass')",
                &[Value::from(CFG)],
            )
            .await;
            None
        }
    };
    if let Some((doctype, event)) = row {
        exec(
            &mut c,
            "INSERT INTO `tabNotification` (`name`, `enabled`, `channel`, `event`, `document_type`, `subject`) \
             VALUES (?, 1, 'System Notification', ?, ?, 'g4fixu-sw')",
            &[Value::from(CFG), Value::from(event), Value::from(doctype)],
        )
        .await;
    }
    c.db.commit_and_chain().await.unwrap();
}

async fn cleanup() {
    let mut c = new_ctx("Administrator", "System User").await.unwrap();
    for sql in [
        "DELETE FROM `tabHas Role` WHERE `parent` = ?",
        "DELETE FROM `tabUser Social Login` WHERE `parent` = ?",
        "DELETE FROM `tabDocShare` WHERE `share_doctype` = 'User' AND `share_name` = ?",
        "DELETE FROM `tabComment` WHERE `reference_doctype` = 'User' AND `reference_name` = ?",
        "DELETE FROM `tabNotification Settings` WHERE `name` = ?",
        "DELETE FROM `tabSessions` WHERE `user` = ?",
        "DELETE FROM `tabActivity Log` WHERE `user` = ?",
        "DELETE FROM `tabDefaultValue` WHERE `parent` = ?",
        "DELETE FROM `tabVersion` WHERE `ref_doctype` = 'User' AND `docname` = ?",
        "DELETE FROM `tabPermission Log` WHERE `for_doctype` = 'User' AND `for_document` = ?",
        "DELETE FROM `tabFile` WHERE `attached_to_doctype` = 'User' AND `attached_to_name` = ?",
        "DELETE FROM `__Auth` WHERE `doctype` = 'User' AND `name` = ?",
        "DELETE FROM `tabUser` WHERE `name` = ?",
    ] {
        exec(&mut c, sql, &[Value::from(SW_USER)]).await;
    }
    clear_config(&mut c).await;
    c.db.commit_and_chain().await.unwrap();
}

/// The commit points under test.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Point {
    /// `frappe.client.set_value` User `enabled=0` (point 1).
    Disable,
    /// `frappe.client.set_value` User `{new_password, bio}` (point 2, skeptic's correction to VP-2 item 4).
    NewPasswordBio,
    /// `frappe.client.set_value` Website User `roles` -> System User (point 3, VP-SK-1).
    UserTypeRoles,
    /// `frappe.client.set_value` User `{enabled: 0, user_image}` (point 1, File `attach_files_to_document`).
    DisableUserImage,
    /// `frappe.client.set_value` User `{enabled: 0, email_signature}` with a data URL image (point 1, File
    /// `_extract_images_from_text_editor` in `run_validate`; the sweep of the general User save path).
    DisableSignatureImage,
    /// Endpoint `update_password` with `old_password` (session user, VP-1 item 1).
    EndpointOldPassword,
    /// Endpoint `update_password` with `key` (Guest, VP-1 item 3).
    EndpointKey,
}

impl Point {
    /// `cint(User.enabled)` after the save: Notification Settings are set to the opposite so that
    /// `toggle_notifications` saves.
    fn final_enabled(self) -> i64 {
        match self {
            Point::Disable | Point::DisableUserImage | Point::DisableSignatureImage => 0,
            _ => 1,
        }
    }

    fn with_role(self) -> bool {
        self != Point::UserTypeRoles
    }
}

/// Test user (role KT User except for point 3), password `OLD_PW`, `reset_password_key` = sha256(`KEY`) that has
/// not expired, and `SESSIONS` rows in `tabSessions`. Notification Settings `enabled` is the opposite of the final
/// value only for the Notification Settings configuration (so that `toggle_notifications` saves); otherwise it
/// equals the User value before the save, so that the Version of Notification Settings is not written in `validate`
/// too and does not hide the commit point under test.
async fn setup(point: Point, config: Option<Config>) {
    cleanup().await;
    let mut ctx = new_ctx("Administrator", "System User").await.unwrap();
    let mut doc = json!({"doctype": "User", "email": SW_USER, "first_name": "G4fixu SW",
        "send_welcome_email": 0, "new_password": OLD_PW});
    if point.with_role() {
        doc["roles"] = json!([{"role": "KT User"}]);
    }
    let Json::Object(doc) = doc else {
        unreachable!()
    };
    let mut st = karat_doc::DocState::from_dict(&mut ctx, doc).await.unwrap();
    karat_doc::lifecycle::insert(&mut ctx, &mut st)
        .await
        .unwrap();
    exec(
        &mut ctx,
        "UPDATE `tabUser` SET `reset_password_key` = ?, `last_reset_password_key_generated_on` = '2099-01-01 00:00:00', \
         `logout_all_sessions` = 1 WHERE `name` = ?",
        &[Value::from(sha256_hex(KEY).as_str()), Value::from(SW_USER)],
    )
    .await;
    exec(
        &mut ctx,
        "UPDATE `tabNotification Settings` SET `enabled` = ? WHERE `name` = ?",
        &[
            Value::Int(if config == Some(Config::NotificationSettings) {
                1 - point.final_enabled()
            } else {
                1
            }),
            Value::from(SW_USER),
        ],
    )
    .await;
    for i in 0..SESSIONS {
        exec(
            &mut ctx,
            "INSERT INTO `tabSessions` (`user`, `sid`, `sessiondata`, `lastupdate`, `status`) \
             VALUES (?, ?, '{}', NOW(6), 'Active')",
            &[Value::from(SW_USER), Value::from(format!("g4fixuswsid{i}"))],
        )
        .await;
    }
    ctx.db.commit_and_chain().await.unwrap();
}

/// State that a request answered with 501 must not change (read from a new connection, so only what is
/// committed).
async fn snapshot() -> Vec<(&'static str, String)> {
    let mut c = new_ctx("Administrator", "System User").await.unwrap();
    let queries: [(&'static str, &str); 10] = [
        (
            "__Auth",
            "SELECT `password` FROM `__Auth` WHERE `doctype` = 'User' AND `name` = ? AND `fieldname` = 'password'",
        ),
        (
            "tabSessions",
            "SELECT COUNT(*) FROM `tabSessions` WHERE `user` = ?",
        ),
        (
            "Activity Log",
            "SELECT COUNT(*) FROM `tabActivity Log` WHERE `user` = ?",
        ),
        (
            "tabUser",
            "SELECT CONCAT_WS('|', `modified`, `user_type`, IFNULL(`bio`, ''), `enabled`, \
             IFNULL(`reset_password_key`, ''), IFNULL(`user_image`, '')) FROM `tabUser` WHERE `name` = ?",
        ),
        (
            "tabHas Role",
            "SELECT COUNT(*) FROM `tabHas Role` WHERE `parent` = ?",
        ),
        (
            "Notification Settings",
            "SELECT CONCAT_WS('|', `enabled`, `modified`) FROM `tabNotification Settings` WHERE `name` = ?",
        ),
        (
            "Version",
            "SELECT COUNT(*) FROM `tabVersion` WHERE `ref_doctype` = 'User' AND `docname` = ?",
        ),
        (
            "DocShare",
            "SELECT CONCAT_WS('|', COUNT(*), MAX(`modified`)) FROM `tabDocShare` WHERE `share_doctype` = 'User' \
             AND `share_name` = ?",
        ),
        (
            "Comment",
            "SELECT COUNT(*) FROM `tabComment` WHERE `reference_doctype` = 'User' AND `reference_name` = ?",
        ),
        (
            "File",
            "SELECT COUNT(*) FROM `tabFile` WHERE `attached_to_doctype` = 'User' AND `attached_to_name` = ?",
        ),
    ];
    let mut out = Vec::new();
    for (label, sql) in queries {
        let rows = karat_db::sql(&mut c.db, sql, &[Value::from(SW_USER)])
            .await
            .unwrap();
        let v = rows
            .first()
            .and_then(|r| r.values().next().cloned())
            .map(|v| format!("{v:?}"))
            .unwrap_or_else(|| "-".into());
        out.push((label, v));
    }
    out
}

/// Run commit point `point` like an HTTP request (rollback afterwards, like the pipeline for an error answer).
async fn run(point: Point) -> Result<Option<Json>, FrappeError> {
    let (user, user_type) = match point {
        Point::EndpointOldPassword => (SW_USER, "System User"),
        Point::EndpointKey => ("Guest", "Website User"),
        _ => ("Administrator", "System User"),
    };
    let mut ctx = new_ctx(user, user_type).await.unwrap();
    install_request_parts(&mut ctx);
    let set_value = |fields: Json| json!({"doctype": "User", "name": SW_USER, "fieldname": fields});
    let (method, form) = match point {
        Point::Disable => ("frappe.client.set_value", set_value(json!({"enabled": 0}))),
        Point::NewPasswordBio => (
            "frappe.client.set_value",
            set_value(json!({"new_password": NEW_PW, "bio": "g4fixu bio"})),
        ),
        Point::UserTypeRoles => (
            "frappe.client.set_value",
            set_value(json!({"roles": [{"role": "KT User"}]})),
        ),
        Point::DisableUserImage => (
            "frappe.client.set_value",
            set_value(json!({"enabled": 0, "user_image": IMAGE})),
        ),
        Point::DisableSignatureImage => (
            "frappe.client.set_value",
            set_value(json!({"enabled": 0, "email_signature": SIGNATURE})),
        ),
        Point::EndpointOldPassword => (
            "frappe.core.doctype.user.user.update_password",
            json!({"new_password": NEW_PW, "old_password": OLD_PW, "logout_all_sessions": 0}),
        ),
        Point::EndpointKey => (
            "frappe.core.doctype.user.user.update_password",
            json!({"new_password": NEW_PW, "key": KEY}),
        ),
    };
    let res = call(&mut ctx, method, form).await;
    if res.is_err() {
        ctx.db.rollback_and_chain().await.unwrap();
    } else {
        ctx.db.commit_and_chain().await.unwrap();
    }
    res
}

/// Configurations that trigger a side write at that point.
fn configs_for(point: Point) -> Vec<Config> {
    let mut out = vec![
        Config::NotificationDocShare,
        Config::NotificationSettings,
        Config::NotificationVersion,
        Config::WebhookDocShare,
        Config::ServerScriptVersion,
    ];
    if matches!(
        point,
        Point::DisableUserImage | Point::DisableSignatureImage
    ) {
        out = vec![Config::NotificationFile];
    }
    out
}

const POINTS: [Point; 7] = [
    Point::Disable,
    Point::NewPasswordBio,
    Point::UserTypeRoles,
    Point::DisableUserImage,
    Point::DisableSignatureImage,
    Point::EndpointOldPassword,
    Point::EndpointKey,
];

/// VP-1, VP-2, VP-SK-1 (K-M5-84): every commit point x every configuration -> [`Config::exc`] without any committed
/// change. The `key` path: reusing the key after the 501 is also a 501 without changes. Old code: sessions deleted,
/// password changed, Activity Log `logout_feed`, and the User/Has Role rows committed before the D-4.
#[tokio::test]
async fn g4fixu_save_user_side_writes_before_commit() {
    let _serial = SERIAL.lock().await;
    if new_ctx("Guest", "Website User").await.is_none() {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    }
    let mut failures = Vec::new();
    for point in POINTS {
        for config in configs_for(point) {
            setup(point, Some(config)).await;
            set_config(Some(config)).await;
            let before = snapshot().await;
            let attempts = if point == Point::EndpointKey { 2 } else { 1 };
            for attempt in 1..=attempts {
                let res = run(point).await;
                match &res {
                    Err(e) if e.exc == config.exc() && e.message.contains(config.expect()) => {}
                    other => failures.push(format!(
                        "{point:?} {config:?} attempt {attempt}: answer {other:?}, expected {}",
                        config.expect()
                    )),
                }
                let after = snapshot().await;
                for ((label, b), (_, a)) in before.iter().zip(&after) {
                    if a != b {
                        failures.push(format!(
                            "{point:?} {config:?} attempt {attempt}: {label} changed after the 501 ({b} -> {a})"
                        ));
                    }
                }
            }
            set_config(None).await;
        }
    }
    cleanup().await;
    assert!(failures.is_empty(), "{failures:#?}");
}

/// Control without configuration: every point succeeds like the OE (`write/user/save_side_writes_guard_s_doc_08`)
/// and its commit in the middle still happens (matches upstream: sessions deleted, password changed, `user_type`
/// changed).
#[tokio::test]
async fn g4fixu_save_user_without_configuration_still_succeeds() {
    let _serial = SERIAL.lock().await;
    if new_ctx("Guest", "Website User").await.is_none() {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    }
    let mut failures = Vec::new();
    // `DisableSignatureImage` without configuration writes an image file into the site directory; point 1 is already
    // covered by `Disable`.
    for point in POINTS
        .into_iter()
        .filter(|p| *p != Point::DisableSignatureImage)
    {
        setup(point, None).await;
        set_config(None).await;
        let before = snapshot().await;
        let res = run(point).await;
        let after = snapshot().await;
        if let Err(e) = &res {
            failures.push(format!("{point:?}: {e:?}"));
            continue;
        }
        let get = |snap: &[(&'static str, String)], label: &str| {
            snap.iter()
                .find(|(l, _)| *l == label)
                .map(|(_, v)| v.clone())
                .unwrap_or_default()
        };
        let changed = |label: &str| get(&before, label) != get(&after, label);
        let ok = match point {
            Point::Disable | Point::DisableUserImage | Point::DisableSignatureImage => {
                get(&after, "tabSessions") == format!("{:?}", Value::Int(0)) && changed("tabUser")
            }
            Point::NewPasswordBio => changed("__Auth") && changed("tabUser"),
            Point::UserTypeRoles => changed("tabHas Role") && changed("tabUser"),
            Point::EndpointOldPassword | Point::EndpointKey => changed("__Auth"),
        };
        if !ok {
            failures.push(format!(
                "{point:?}: the effect did not happen {before:?} -> {after:?}"
            ));
        }
    }
    cleanup().await;
    assert!(failures.is_empty(), "{failures:#?}");
}

/// A Comment of type `Comment` on the test user; `get_docinfo` reads its content with `frappe.utils.markdown` after
/// the save.
async fn set_comment(content: Option<&str>) {
    let mut c = new_ctx("Administrator", "System User").await.unwrap();
    exec(
        &mut c,
        "DELETE FROM `tabComment` WHERE `reference_doctype` = 'User' AND `reference_name` = ?",
        &[Value::from(SW_USER)],
    )
    .await;
    if let Some(content) = content {
        exec(
            &mut c,
            "INSERT INTO `tabComment` (`name`, `creation`, `modified`, `owner`, `modified_by`, `comment_type`, \
             `reference_doctype`, `reference_name`, `content`, `comment_email`, `comment_by`) \
             VALUES ('g4fixu-sw-cmt', NOW(6), NOW(6), 'Administrator', 'Administrator', 'Comment', 'User', ?, ?, \
             'Administrator', 'Administrator')",
            &[Value::from(SW_USER), Value::from(content)],
        )
        .await;
    }
    c.db.commit_and_chain().await.unwrap();
}

/// `frappe.desk.form.save.savedocs` of User `enabled=0` by Administrator (the document is loaded and sent back like
/// the Desk form), rollback on error.
async fn savedocs_disable() -> Result<Option<Json>, FrappeError> {
    let mut ctx = new_ctx("Administrator", "System User").await.unwrap();
    install_request_parts(&mut ctx);
    let loaded = karat_doc::get_doc(&mut ctx, "User", SW_USER, false)
        .await
        .unwrap()
        .unwrap();
    let mut doc = karat_doc::as_dict(
        &loaded.doc,
        &loaded.metas,
        karat_doc::AsDict { no_nulls: true },
    )
    .unwrap();
    doc.insert("enabled".into(), json!(0));
    ctx.db.rollback_and_chain().await.unwrap();
    let form = json!({"doc": Json::Object(doc).to_string(), "action": "Save"});
    let res = call(&mut ctx, "frappe.desk.form.save.savedocs", form).await;
    if res.is_err() {
        ctx.db.rollback_and_chain().await.unwrap();
    } else {
        ctx.db.commit_and_chain().await.unwrap();
    }
    res
}

/// Sweep of the general User save path (K-M5-84): `savedocs` calls `send_updated_docs` -> `get_docinfo` AFTER the
/// save, so the D-4 S-DESK-09 (Comment markdown outside the subset, here a table) was raised after the
/// `logout_user` commit of point 1. Old code: 501, but the sessions were already deleted and the Activity Log
/// `logout_feed` was committed. Control with a plain text comment: the save succeeds and the sessions are deleted
/// as upstream.
#[tokio::test]
async fn g4fixu_savedocs_user_docinfo_d4_before_commit() {
    let _serial = SERIAL.lock().await;
    if new_ctx("Guest", "Website User").await.is_none() {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    }
    let mut failures = Vec::new();
    setup(Point::Disable, None).await;
    set_config(None).await;
    set_comment(Some("a | b\n--- | ---\n1 | 2")).await;
    let before = snapshot().await;
    match savedocs_disable().await {
        Err(e) if e.exc == ExcType::NotImplementedError && e.message.contains("(table)") => {}
        other => failures.push(format!(
            "table: answer {other:?}, expected 501 S-DESK-09 (table)"
        )),
    }
    let after = snapshot().await;
    for ((label, b), (_, a)) in before.iter().zip(&after) {
        if a != b {
            failures.push(format!("table: {label} changed after the 501 ({b} -> {a})"));
        }
    }
    set_comment(Some("teks biasa [1]")).await;
    match savedocs_disable().await {
        Ok(_) => {
            let after = snapshot().await;
            let sessions = after
                .iter()
                .find(|(l, _)| *l == "tabSessions")
                .map(|(_, v)| v.clone());
            if sessions != Some(format!("{:?}", Value::Int(0))) {
                failures.push(format!("control: the session was not deleted {after:?}"));
            }
        }
        Err(e) => failures.push(format!("control: {e:?}")),
    }
    cleanup().await;
    assert!(failures.is_empty(), "{failures:#?}");
}
