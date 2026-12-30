//! DB tests of the User controller (M5 S17, completion criteria of plan 3.2 S17): username retry, disabling a User with
//! sessions (J1), role escalation through saving oneself is rejected (J20), and `active_sessions` of another User is
//! empty (J21). They only run with `KARAT_TEST_SITES` (private DB). The shared Redis cache is only dropped, never
//! written (rule A9, K-M5-9). Tests that call `delete_session` (a commit in the middle, as upstream) use a throwaway
//! User that is cleaned up before and after the test.

use super::*;
use crate::lifecycle;
use karat_auth::login::LoginManager;
use karat_core::ExcType;
use serde_json::json;

/// The tests in this module lock `tabUser` against each other (unique index `username`, insert gap locks), so they run
/// in order.
static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// A Ctx on a private DB (`KARAT_TEST_SITES`) as `user`; None = skipped.
async fn db_ctx(user: &str, user_type: &str) -> Option<Ctx> {
    let sites = std::env::var("KARAT_TEST_SITES").ok()?;
    let sites = karat_db::Sites::new(std::path::PathBuf::from(sites));
    let site = sites.get("karat.localhost").await.ok()?;
    let ss = karat_db::singles::get_detached(&site, "System Settings")
        .await
        .ok()?;
    let mut ctx = Ctx::new(
        site,
        karat_core::RequestHead::for_test("POST", "/api/method/x", &[]),
        std::sync::Arc::new(karat_core::SystemClock),
        ss,
    );
    ctx.set_user(user, Some(user_type.into()));
    // `on_update` enqueues `create_contact` after commit; an Inline test queue without a handler is enough because the
    // tests that commit check the DB before the commit or clean up their Contact.
    karat_jobs::testing::install(&mut ctx, &karat_http::Registry::default());
    Some(ctx)
}

async fn count(ctx: &mut Ctx, sql: &str, params: &[Value]) -> i64 {
    let rows = karat_db::sql(&mut ctx.db, sql, params).await.unwrap();
    rows.first()
        .and_then(|r| r.values().next())
        .map(|v| karat_core::meta::value_cint(Some(v)))
        .unwrap_or_default()
}

async fn value(ctx: &mut Ctx, sql: &str, params: &[Value]) -> Value {
    let rows = karat_db::sql(&mut ctx.db, sql, params).await.unwrap();
    rows.first()
        .and_then(|r| r.values().next().cloned())
        .unwrap_or(Value::Null)
}

fn obj(v: Json) -> serde_json::Map<String, Json> {
    match v {
        Json::Object(m) => m,
        _ => serde_json::Map::new(),
    }
}

/// Delete the traces of a throwaway User with SQL (deleting a User is itself D-4, registry row S-DOC-21).
async fn purge_user(ctx: &mut Ctx, name: &str) {
    let p = [Value::from(name)];
    for sql in [
        "DELETE FROM `tabHas Role` WHERE `parent` = ? AND `parenttype` = 'User'",
        "DELETE FROM `tabDocShare` WHERE `share_doctype` = 'User' AND `share_name` = ?",
        "DELETE FROM `tabNotification Settings` WHERE `name` = ?",
        "DELETE FROM `tabSessions` WHERE `user` = ?",
        "DELETE FROM `tabActivity Log` WHERE `user` = ?",
        "DELETE FROM `tabError Log` WHERE `reference_doctype` = 'User' AND `reference_name` = ?",
        "DELETE FROM `tabDefaultValue` WHERE `parent` = ?",
        "DELETE FROM `__Auth` WHERE `doctype` = 'User' AND `name` = ?",
        "DELETE FROM `tabUser` WHERE `name` = ?",
    ] {
        karat_db::execute(&mut ctx.db, sql, &p).await.unwrap();
    }
    ctx.db.commit_and_chain().await.unwrap();
}

/// Minimal insert: name from the email (strip, lower), username from `scrub(first_name)`, `full_name`, a User without
/// roles -> Website User, a DocShare to oneself (read/write/share), Notification Settings, `active_sessions` computed
/// as empty (another User), and without an outgoing email account `send_welcome_email` ends in an alert + the Error Log
/// "Unable to send new password notification" (`send_password_notification`). The transaction is rolled back.
#[tokio::test]
async fn insert_minimal_db() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = db_ctx("Administrator", "System User").await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    // `tabError Log` is MyISAM (M5-D5 b): Error Log rows are not rolled back, so they are cleaned up before and after.
    let error_logs =
        "DELETE FROM `tabError Log` WHERE `reference_doctype` = 'User' AND `reference_name` = ?";
    let p = [Value::from("s17-insert-min@example.com")];
    karat_db::execute(&mut ctx.db, error_logs, &p)
        .await
        .unwrap();
    let doc = json!({"doctype": "User", "email": "  S17-Insert-Min@Example.com ",
        "first_name": "S17 Insert"});
    let mut st = DocState::from_dict(&mut ctx, obj(doc)).await.unwrap();
    lifecycle::insert(&mut ctx, &mut st).await.unwrap();
    let name = "s17-insert-min@example.com";
    assert_eq!(doc_name(&st), name);
    assert_eq!(doc_str(&st, "email").as_deref(), Some(name));
    assert_eq!(doc_str(&st, "full_name").as_deref(), Some("S17 Insert"));
    assert_eq!(doc_str(&st, "user_type").as_deref(), Some("Website User"));
    let username = doc_str(&st, "username").unwrap_or_default();
    assert!(username.starts_with("s17_insert"), "{username}");
    assert_eq!(
        count(
            &mut ctx,
            "SELECT COUNT(*) FROM `tabDocShare` WHERE `share_doctype` = 'User' AND `share_name` = ? \
             AND `user` = `share_name` AND `read` = 1 AND `write` = 1 AND `share` = 1",
            &p
        )
        .await,
        1
    );
    assert_eq!(
        count(
            &mut ctx,
            "SELECT COUNT(*) FROM `tabNotification Settings` WHERE `name` = ?",
            &p
        )
        .await,
        1
    );
    assert_eq!(
        value(
            &mut ctx,
            "SELECT `username` FROM `tabUser` WHERE `name` = ?",
            &p
        )
        .await,
        Value::from(username.as_str())
    );
    assert_eq!(
        st.doc.children.get("active_sessions").map(Vec::len),
        Some(0)
    );
    let welcome = karat_core::meta::value_cint(st.doc.get("send_welcome_email"));
    if welcome == 1 {
        assert_eq!(
            count(
                &mut ctx,
                "SELECT COUNT(*) FROM `tabError Log` WHERE `reference_doctype` = 'User' \
                 AND `reference_name` = ? AND `method` = 'Unable to send new password notification'",
                &p
            )
            .await,
            1
        );
        // `reset_password` writes the reset key (sha256 hash) before the email fails.
        let key = value(
            &mut ctx,
            "SELECT `reset_password_key` FROM `tabUser` WHERE `name` = ?",
            &p,
        )
        .await;
        assert_eq!(crate::pyval::cstr(&key).len(), 64);
    }
    ctx.db.rollback_and_chain().await.unwrap();
    karat_db::execute(&mut ctx.db, error_logs, &p)
        .await
        .unwrap();
    ctx.db.commit_and_chain().await.unwrap();
}

/// `User.db_insert` (892-910): a username from `first_name` that collides at `INSERT` time (a race with another insert
/// after `validate_username`) is raised to `base-1` through the savepoint `user_username`; without the flag
/// `username_from_first_name` the `UniqueValidationError` is passed on. The transaction is rolled back.
#[tokio::test]
async fn username_retry_db() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = db_ctx("Administrator", "System User").await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    karat_db::execute(
        &mut ctx.db,
        "INSERT INTO `tabUser` (`name`, `email`, `first_name`, `username`, `creation`, `modified`, \
         `owner`, `modified_by`) VALUES ('s17-race-a@example.com', 's17-race-a@example.com', 'Race', \
         's17race', NOW(6), NOW(6), 'Administrator', 'Administrator')",
        &[],
    )
    .await
    .unwrap();
    let build = |name: &str| {
        json!({"doctype": "User", "name": name, "email": name, "first_name": "Race",
            "username": "s17race", "creation": "2026-12-15 00:00:00",
            "modified": "2026-12-15 00:00:00", "owner": "Administrator",
            "modified_by": "Administrator", "docstatus": 0, "idx": 0})
    };
    // Without the flag: the unique error is passed on.
    let mut plain = DocState::from_dict(&mut ctx, obj(build("s17-race-b@example.com")))
        .await
        .unwrap();
    ctx.db.savepoint("s17_plain").await.unwrap();
    let err = UserController
        .db_insert(&mut ctx, &mut plain, false)
        .await
        .unwrap_err();
    assert_eq!(err.exc, ExcType::UniqueValidationError, "{err:?}");
    assert!(
        integrity_part_mentions_username(&err.message),
        "{}",
        err.message
    );
    ctx.db.rollback_to("s17_plain").await.unwrap();
    // With the flag: second attempt `s17race-1`.
    let mut st = DocState::from_dict(&mut ctx, obj(build("s17-race-c@example.com")))
        .await
        .unwrap();
    st.doc.set(USERNAME_FROM_FIRST_NAME_KEY, Value::Int(1));
    let before = ctx.message_log.len();
    UserController
        .db_insert(&mut ctx, &mut st, false)
        .await
        .unwrap();
    assert_eq!(doc_str(&st, "username").as_deref(), Some("s17race-1"));
    assert_eq!(ctx.message_log.len(), before);
    assert_eq!(
        value(
            &mut ctx,
            "SELECT `username` FROM `tabUser` WHERE `name` = 's17-race-c@example.com'",
            &[]
        )
        .await,
        Value::from("s17race-1")
    );
    ctx.db.rollback_and_chain().await.unwrap();
}

/// J1 (`check_enable_disable`): disabling another User while there is a login manager calls `logout(user=...)` ->
/// `clear_sessions(user)` (`force=False`, but the `simultaneous_sessions` offset only applies to the session user
/// itself (`sessions.py:get_sessions_to_clear` 78-81), so all sessions of the other User are deleted and committed by
/// `delete_session` in the middle of the save), then `toggle_notifications` turns Notification Settings off. Without a
/// login manager (job) the sessions are not touched. The throwaway User is cleaned up before and after the test.
#[tokio::test]
async fn disable_user_with_sessions_db() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = db_ctx("Administrator", "System User").await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let name = "s17-disable-db@example.com";
    purge_user(&mut ctx, name).await;
    let doc = json!({"doctype": "User", "email": name, "first_name": "S17 Disable",
        "send_welcome_email": 0, "simultaneous_sessions": 1});
    let mut st = DocState::from_dict(&mut ctx, obj(doc)).await.unwrap();
    lifecycle::insert(&mut ctx, &mut st).await.unwrap();
    for (i, sid) in ["s17sid1", "s17sid2", "s17sid3"].iter().enumerate() {
        karat_db::execute(
            &mut ctx.db,
            "INSERT INTO `tabSessions` (`user`, `sid`, `sessiondata`, `lastupdate`, `status`) \
             VALUES (?, ?, '{}', DATE_SUB(NOW(6), INTERVAL ? MINUTE), 'Active')",
            &[Value::from(name), Value::from(*sid), Value::Int(i as i64)],
        )
        .await
        .unwrap();
    }
    ctx.db.commit_and_chain().await.unwrap();
    let p = [Value::from(name)];
    let sessions = "SELECT COUNT(*) FROM `tabSessions` WHERE `user` = ?";

    // Without a login manager: the sessions stay.
    let loaded = crate::load::get_doc(&mut ctx, "User", name, false)
        .await
        .unwrap()
        .unwrap();
    let mut st = DocState::from_loaded(loaded.doc, loaded.metas);
    st.doc.set("enabled", Value::Int(0));
    lifecycle::save(&mut ctx, &mut st).await.unwrap();
    assert_eq!(count(&mut ctx, sessions, &p).await, 3);
    ctx.db.rollback_and_chain().await.unwrap();

    // With a login manager: `clear_sessions` deletes all sessions, already committed before the save is finished.
    ctx.ext.insert(LoginManager {
        user: Some("Administrator".into()),
        ..LoginManager::default()
    });
    let loaded = crate::load::get_doc(&mut ctx, "User", name, false)
        .await
        .unwrap()
        .unwrap();
    let mut st = DocState::from_loaded(loaded.doc, loaded.metas);
    st.doc.set("enabled", Value::Int(0));
    lifecycle::save(&mut ctx, &mut st).await.unwrap();
    assert_eq!(
        value(
            &mut ctx,
            "SELECT `enabled` FROM `tabNotification Settings` WHERE `name` = ?",
            &p
        )
        .await,
        Value::Int(0)
    );
    ctx.db.rollback_and_chain().await.unwrap();
    assert_eq!(count(&mut ctx, sessions, &p).await, 0);
    // The save is rolled back: the User stays enabled.
    assert_eq!(
        value(
            &mut ctx,
            "SELECT `enabled` FROM `tabUser` WHERE `name` = ?",
            &p
        )
        .await,
        Value::Int(1)
    );
    purge_user(&mut ctx, name).await;
}

/// J20: a User without permlevel 1 access (`user_limited`, KT User) saves their own User document (write permission
/// through the DocShare of `share_with_self`) with the role System Manager added: the `roles` table (permlevel 1) is
/// reset to its value before the save (`reset_values_if_no_permlevel_access`), so there is no escalation. The
/// transaction is rolled back.
#[tokio::test]
async fn self_save_role_escalation_rejected_db() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = db_ctx("user_limited@example.com", "System User").await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let name = "user_limited@example.com";
    let loaded = crate::load::get_doc(&mut ctx, "User", name, false)
        .await
        .unwrap()
        .unwrap();
    let mut st = DocState::from_loaded(loaded.doc, loaded.metas);
    let roles_before: Vec<String> = st
        .doc
        .children
        .get("roles")
        .map(|rows| rows.iter().filter_map(|r| row_str(r, "role")).collect())
        .unwrap_or_default();
    validate::append_roles(&mut st, &["System Manager".to_owned()]).unwrap();
    lifecycle::save(&mut ctx, &mut st).await.unwrap();
    let p = [Value::from(name)];
    assert_eq!(
        count(
            &mut ctx,
            "SELECT COUNT(*) FROM `tabHas Role` WHERE `parent` = ? AND `parenttype` = 'User' \
             AND `role` = 'System Manager'",
            &p
        )
        .await,
        0
    );
    assert_eq!(
        count(
            &mut ctx,
            "SELECT COUNT(*) FROM `tabHas Role` WHERE `parent` = ? AND `parenttype` = 'User'",
            &p
        )
        .await,
        i64::try_from(roles_before.len()).unwrap()
    );
    ctx.db.rollback_and_chain().await.unwrap();
}

/// J21: another User's document saved from a dict (without `get_doc`) still carries an empty `active_sessions` even
/// though that User has sessions (`cached_property` only for `frappe.session.user`). The transaction is rolled back.
#[tokio::test]
async fn active_sessions_of_other_user_empty_db() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = db_ctx("Administrator", "System User").await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let name = "s17-j21@example.com";
    let doc = json!({"doctype": "User", "email": name, "first_name": "S17 J21",
        "send_welcome_email": 0});
    let mut st = DocState::from_dict(&mut ctx, obj(doc)).await.unwrap();
    lifecycle::insert(&mut ctx, &mut st).await.unwrap();
    karat_db::execute(
        &mut ctx.db,
        "INSERT INTO `tabSessions` (`user`, `sid`, `sessiondata`, `lastupdate`, `status`) \
         VALUES (?, 's17j21sid', '{}', NOW(6), 'Active')",
        &[Value::from(name)],
    )
    .await
    .unwrap();
    // The client sends the whole document (`frappe.client.save`); the client's virtual rows are ignored on save.
    let mut sent = crate::serialize::as_dict(&st.doc, &st.metas, Default::default()).unwrap();
    sent.insert("first_name".into(), json!("S17 J21b"));
    let mut again = DocState::from_dict(&mut ctx, sent).await.unwrap();
    lifecycle::save(&mut ctx, &mut again).await.unwrap();
    assert_eq!(
        again.doc.children.get("active_sessions").map(Vec::len),
        Some(0)
    );
    let d = crate::serialize::as_dict(&again.doc, &again.metas, Default::default()).unwrap();
    assert_eq!(d.get("active_sessions"), Some(&json!([])));
    ctx.db.rollback_and_chain().await.unwrap();
}

/// Job `create_contact` (`user.py` 1626-1689): a new Contact named after `get_full_name` with the primary email, phone
/// (`is_primary_phone`) and mobile number (`is_primary_mobile_no`), a linked `user`, and
/// `full_name`/`email_id`/`phone`/`mobile_no` from `validate`; the second call uses the same Contact
/// (`get_contact_name`) without duplicate rows. The transaction is rolled back.
#[tokio::test]
async fn create_contact_db() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = db_ctx("Administrator", "System User").await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let name = "s17-contact-db@example.com";
    let doc = json!({"doctype": "User", "email": name, "first_name": "S17",
        "last_name": "Kontak Db", "phone": "+62 811 1000", "mobile_no": "0812 2000",
        "send_welcome_email": 0});
    let mut st = DocState::from_dict(&mut ctx, obj(doc)).await.unwrap();
    lifecycle::insert(&mut ctx, &mut st).await.unwrap();
    let mut user = serde_json::Map::new();
    for f in update::CONTACT_FIELDS {
        user.insert(
            f.into(),
            st.doc.get(f).cloned().unwrap_or(Value::Null).to_json(),
        );
    }
    crate::contact::create_contact(&mut ctx, &user, false, true)
        .await
        .unwrap();
    let contact = crate::contact::get_contact_name(&mut ctx, &Value::from(name))
        .await
        .unwrap()
        .unwrap();
    assert!(contact.starts_with("S17 Kontak Db"), "{contact}");
    let p = [Value::from(contact.as_str())];
    let row = karat_db::sql(
        &mut ctx.db,
        "SELECT `user`, `full_name`, `email_id`, `phone`, `mobile_no` FROM `tabContact` WHERE `name` = ?",
        &p,
    )
    .await
    .unwrap();
    let row = row.first().unwrap();
    assert_eq!(row.get("user"), Some(&Value::from(name)));
    assert_eq!(row.get("full_name"), Some(&Value::from("S17 Kontak Db")));
    assert_eq!(row.get("email_id"), Some(&Value::from(name)));
    assert_eq!(row.get("phone"), Some(&Value::from("+62 811 1000")));
    assert_eq!(row.get("mobile_no"), Some(&Value::from("0812 2000")));
    let phones = "SELECT COUNT(*) FROM `tabContact Phone` WHERE `parent` = ?";
    assert_eq!(count(&mut ctx, phones, &p).await, 2);
    crate::contact::create_contact(&mut ctx, &user, false, true)
        .await
        .unwrap();
    assert_eq!(count(&mut ctx, phones, &p).await, 2);
    assert_eq!(
        count(
            &mut ctx,
            "SELECT COUNT(*) FROM `tabContact Email` WHERE `parent` = ?",
            &p
        )
        .await,
        1
    );
    ctx.db.rollback_and_chain().await.unwrap();
}

/// Load the document to save it again.
async fn load_st(ctx: &mut Ctx, doctype: &str, name: &str) -> DocState {
    let loaded = crate::load::get_doc(ctx, doctype, name, false)
        .await
        .unwrap()
        .unwrap();
    DocState::from_loaded(loaded.doc, loaded.metas)
}

/// Insert a Role and then a User without a welcome email that holds that role.
async fn role_and_user(ctx: &mut Ctx, role: &str, desk_access: i64, email: &str) {
    let doc = json!({"doctype": "Role", "role_name": role, "desk_access": desk_access});
    let mut st = DocState::from_dict(ctx, obj(doc)).await.unwrap();
    lifecycle::insert(ctx, &mut st).await.unwrap();
    let doc = json!({"doctype": "User", "email": email, "first_name": "S17 Role",
        "send_welcome_email": 0, "roles": [{"role": role}]});
    let mut st = DocState::from_dict(ctx, obj(doc)).await.unwrap();
    lifecycle::insert(ctx, &mut st).await.unwrap();
}

/// Role (`role.py`): `disable_role` drops the Has Role rows of the role (every `parenttype`), a standard role cannot be
/// disabled, and a Has Role inserted on its own with an existing `(parent, role)` pair is rejected
/// (`has_role.py:before_insert`). The transaction is rolled back.
#[tokio::test]
async fn role_disable_and_has_role_db() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = db_ctx("Administrator", "System User").await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let role = "S17 Role Disable";
    role_and_user(&mut ctx, role, 1, "s17-role-dis@example.com").await;
    let p = [Value::from(role)];
    let has_role = "SELECT COUNT(*) FROM `tabHas Role` WHERE `role` = ?";
    assert_eq!(count(&mut ctx, has_role, &p).await, 1);
    let user_type = "SELECT `user_type` FROM `tabUser` WHERE `name` = 's17-role-dis@example.com'";
    assert_eq!(
        value(&mut ctx, user_type, &[]).await,
        Value::from("System User")
    );

    let mut st = load_st(&mut ctx, "Role", role).await;
    st.doc.set("disabled", Value::Int(1));
    lifecycle::save(&mut ctx, &mut st).await.unwrap();
    assert_eq!(count(&mut ctx, has_role, &p).await, 0);

    let mut sm = load_st(&mut ctx, "Role", "System Manager").await;
    sm.doc.set("disabled", Value::Int(1));
    let err = lifecycle::save(&mut ctx, &mut sm).await.unwrap_err();
    assert_eq!(err.exc, ExcType::ValidationError);
    assert_eq!(err.message, "Standard roles cannot be disabled");

    let doc = json!({"doctype": "Has Role", "parent": "Administrator", "parenttype": "User",
        "parentfield": "roles", "role": "System Manager"});
    let mut hr = DocState::from_dict(&mut ctx, obj(doc)).await.unwrap();
    let err = lifecycle::insert(&mut ctx, &mut hr).await.unwrap_err();
    assert_eq!(
        err.message,
        "User 'Administrator' already has the role 'System Manager'"
    );
    ctx.db.rollback_and_chain().await.unwrap();
}

/// Role `on_update` -> `update_user_type_on_change`: revoking the `desk_access` of the only role makes its holder a
/// Website User. The transaction is rolled back.
#[tokio::test]
async fn role_desk_access_change_db() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = db_ctx("Administrator", "System User").await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let role = "S17 Role Desk";
    role_and_user(&mut ctx, role, 1, "s17-role-desk@example.com").await;
    let user_type = "SELECT `user_type` FROM `tabUser` WHERE `name` = 's17-role-desk@example.com'";
    assert_eq!(
        value(&mut ctx, user_type, &[]).await,
        Value::from("System User")
    );
    let mut st = load_st(&mut ctx, "Role", role).await;
    st.doc.set("desk_access", Value::Int(0));
    lifecycle::save(&mut ctx, &mut st).await.unwrap();
    assert_eq!(
        value(&mut ctx, user_type, &[]).await,
        Value::from("Website User")
    );
    ctx.db.rollback_and_chain().await.unwrap();
}

/// `replicate_role(cur_role, new_role)`: the new role + a Custom DocPerm copy of every rule in
/// `get_all_perms(cur_role)`; a role that already exists -> `errprint` and result None. The transaction is rolled back.
#[tokio::test]
async fn replicate_role_db() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = db_ctx("Administrator", "System User").await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let expected = karat_perm::perm_list::get_all_perms(&mut ctx, "KT User")
        .await
        .unwrap()
        .len();
    assert!(expected > 0);
    let out = crate::role::replicate_role(&mut ctx, "KT User", "S17 KT Copy")
        .await
        .unwrap();
    assert_eq!(out.as_deref(), Some("S17 KT Copy"));
    let copies = "SELECT COUNT(*) FROM `tabCustom DocPerm` WHERE `role` = 'S17 KT Copy'";
    assert_eq!(count(&mut ctx, copies, &[]).await as usize, expected);
    let again = crate::role::replicate_role(&mut ctx, "KT User", "S17 KT Copy")
        .await
        .unwrap();
    assert_eq!(again, None);
    assert_eq!(
        ctx.error_log.last().map(String::as_str),
        Some("Role S17 KT Copy already exist.")
    );
    ctx.db.rollback_and_chain().await.unwrap();
}

tokio::task_local! {
    /// Recording of the hook order that belongs to the test task [`hook_order_user_db`] (the global tracer is also
    /// called by other tests running in parallel in this binary; only events from this task are recorded).
    static HOOKS: std::cell::RefCell<Vec<String>>;
}

fn hook_tracer(doctype: &str, ev: crate::controller::Event) {
    if doctype != "Version" {
        let _ = HOOKS.try_with(|h| h.borrow_mut().push(format!("{doctype}.{}", ev.as_str())));
    }
}

fn hook_section(name: &str) {
    let _ = HOOKS.try_with(|h| h.borrow_mut().push(format!("== {name}")));
}

/// Completion criterion of plan section 3.2 S17: the `run_method` order of inserting and saving a User (all DocTypes
/// except Version) equals the OE recording `hook_order_user.oracle.txt` (`oracle/scripts/record_hook_order_user.sh`,
/// the same operations in `bench console`, rolled back). The transaction is rolled back.
#[tokio::test]
async fn hook_order_user_db() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = db_ctx("Administrator", "System User").await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    crate::dispatch::set_tracer(hook_tracer);
    let got = HOOKS
        .scope(std::cell::RefCell::new(Vec::new()), async move {
            hook_section("user_insert");
            let doc = json!({"doctype": "User", "email": "research-m5-s17-hook@example.com",
                "first_name": "Research S17 Hook", "send_welcome_email": 0,
                "roles": [{"role": "KT User"}]});
            let mut st = DocState::from_dict(&mut ctx, obj(doc)).await.unwrap();
            lifecycle::insert(&mut ctx, &mut st).await.unwrap();

            hook_section("user_update_add_role");
            validate::append_roles(&mut st, &["KT Custom Role".to_owned()]).unwrap();
            lifecycle::save(&mut ctx, &mut st).await.unwrap();

            hook_section("user_update_disable");
            st.doc.set("enabled", Value::Int(0));
            lifecycle::save(&mut ctx, &mut st).await.unwrap();
            ctx.db.rollback_and_chain().await.unwrap();
            HOOKS.with(|h| h.borrow().clone())
        })
        .await;
    let (want, outside) = oracle_hook_lines(include_str!("hook_order_user.oracle.txt"));
    assert_eq!(
        outside,
        vec!["User.validate_share"; 3],
        "a method outside Event appears in the OE recording"
    );
    assert_eq!(
        got, want,
        "the User hook order differs from the OE recording"
    );
}

/// The lines of the OE recording are split into (lines the tracer can observe, lines of methods outside [`Event`]). The
/// tracer of `dispatch::set_tracer` only sees lifecycle events; upstream's `DocShare.validate` calls
/// `get_doc().run_method("validate_share", self)` (`share/doctype/docshare/docshare.py:validate`), which in Karat is
/// evaluated directly by `docshare.rs:run_validate_share` (User has no `validate_share` method and no `doc_events`, so
/// no effect) outside the dispatch. The test makes sure that only that line is dropped.
fn oracle_hook_lines(raw: &str) -> (Vec<&str>, Vec<&str>) {
    raw.lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .partition(|l| {
            l.starts_with("== ")
                || l.rsplit_once('.').is_some_and(|(_, m)| {
                    crate::controller::Event::ALL
                        .iter()
                        .any(|e| e.as_str() == m)
                })
        })
}

#[test]
fn oracle_hook_lines_separates_methods_outside_events() {
    let (obs, outside) =
        oracle_hook_lines("# k\n== a\nDocShare.validate\nUser.validate_share\nUser.on_change\n");
    assert_eq!(obs, vec!["== a", "DocShare.validate", "User.on_change"]);
    assert_eq!(outside, vec!["User.validate_share"]);
}

/// The email of a User save is rejected here without any configuration: the Email Queue controller is in `karat-email`,
/// which is not installed in the tests of this crate.
const EMAIL_QUEUE_GUARD: &str = "saving Email Queue";

/// A marker row of an outgoing Email Account (`default_outgoing=1`, `enable_outgoing=1`, `awaiting_password=0`) that is
/// inserted in the test transaction WITHOUT a commit: when the save path commits in the middle, this row is committed
/// too and is still there after the rollback. So "no row after the rollback" = no commit in the middle before the D-4.
const G3FIXU_EMAIL_ACCOUNT: &str = "g3fixu-outgoing-db";

async fn insert_outgoing_email_account(ctx: &mut Ctx) {
    karat_db::execute(
        &mut ctx.db,
        "INSERT INTO `tabEmail Account` (`name`, `email_id`, `default_outgoing`, `enable_outgoing`, \
         `awaiting_password`) VALUES (?, 'g3fixu-out@example.com', 1, 1, 0)",
        &[Value::from(G3FIXU_EMAIL_ACCOUNT)],
    )
    .await
    .unwrap();
}

async fn purge_email_account(ctx: &mut Ctx) {
    karat_db::execute(
        &mut ctx.db,
        "DELETE FROM `tabEmail Account` WHERE `name` = ?",
        &[Value::from(G3FIXU_EMAIL_ACCOUNT)],
    )
    .await
    .unwrap();
    ctx.db.commit_and_chain().await.unwrap();
}

/// A throwaway User with a password and three committed sessions (the pattern of `disable_user_with_sessions_db`).
async fn g3fixu_user_with_sessions(ctx: &mut Ctx, name: &str) {
    purge_user(ctx, name).await;
    let doc = json!({"doctype": "User", "email": name, "first_name": "G3fixu Pwd",
        "send_welcome_email": 0, "simultaneous_sessions": 3, "new_password": "Karat#Lama-Sandi-9"});
    let mut st = DocState::from_dict(ctx, obj(doc)).await.unwrap();
    lifecycle::insert(ctx, &mut st).await.unwrap();
    for (i, sid) in ["g3usid1", "g3usid2", "g3usid3"].iter().enumerate() {
        karat_db::execute(
            &mut ctx.db,
            "INSERT INTO `tabSessions` (`user`, `sid`, `sessiondata`, `lastupdate`, `status`) \
             VALUES (?, ?, '{}', DATE_SUB(NOW(6), INTERVAL ? MINUTE), 'Active')",
            &[Value::from(name), Value::from(*sid), Value::Int(i as i64)],
        )
        .await
        .unwrap();
    }
    ctx.db.commit_and_chain().await.unwrap();
}

async fn auth_hash(ctx: &mut Ctx, name: &str) -> Value {
    value(
        ctx,
        "SELECT `password` FROM `__Auth` WHERE `doctype` = 'User' AND `name` = ? AND `fieldname` = 'password'",
        &[Value::from(name)],
    )
    .await
}

/// G3B-2 (review G3, K-M5-52): saving a User with `new_password` while the Email Queue guard rejects the Security Alert
/// email answers D-4 BEFORE any commit in the middle. Three paths: (a) Administrator changes another User's password
/// with `logout_all_sessions=1` (`_update_password` -> `clear_sessions` commits per session); (b) a combined save of
/// `enabled=0` + `new_password` with a login manager (`check_enable_disable` -> `logout_user` commits); (c) a User
/// changes their own password (`frappe.client.set_value` -> save) with `logout_all_sessions=1`. After the 501 and the
/// rollback: `__Auth` is unchanged, the three sessions are still there, and the marker Email Account row (never
/// committed by the test) does not exist. With the old code (D-4 at the end of `set_new_password`) the sessions were
/// deleted and the marker was committed.
#[tokio::test]
async fn g3fixu_security_alert_d4_before_mid_commit_db() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = db_ctx("Administrator", "System User").await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let name = "g3fixu-pwd-db@example.com";
    purge_email_account(&mut ctx).await;
    g3fixu_user_with_sessions(&mut ctx, name).await;
    let p = [Value::from(name)];
    let sessions = "SELECT COUNT(*) FROM `tabSessions` WHERE `user` = ?";
    let marker = "SELECT COUNT(*) FROM `tabEmail Account` WHERE `name` = ?";
    let mp = [Value::from(G3FIXU_EMAIL_ACCOUNT)];
    let hash_before = auth_hash(&mut ctx, name).await;
    assert_ne!(hash_before, Value::Null);
    assert_eq!(count(&mut ctx, sessions, &p).await, 3);

    for case in [
        "admin_logout_all",
        "disable_plus_password",
        "self_logout_all",
    ] {
        if case == "self_logout_all" {
            ctx.set_user(name, Some("Website User".into()));
        } else {
            ctx.set_user("Administrator", Some("System User".into()));
        }
        if case == "disable_plus_password" {
            ctx.ext.insert(LoginManager {
                user: Some("Administrator".into()),
                ..LoginManager::default()
            });
        }
        insert_outgoing_email_account(&mut ctx).await;
        let loaded = crate::load::get_doc(&mut ctx, "User", name, false)
            .await
            .unwrap()
            .unwrap();
        let mut st = DocState::from_loaded(loaded.doc, loaded.metas);
        st.doc
            .set("new_password", Value::from("Karat#Baru-Sandi-27"));
        st.doc.set("logout_all_sessions", Value::Int(1));
        if case == "disable_plus_password" {
            st.doc.set("enabled", Value::Int(0));
        }
        st.flags.ignore_permissions = true;
        let err = lifecycle::save(&mut ctx, &mut st).await.unwrap_err();
        assert_eq!(err.exc, ExcType::NotImplementedError, "{case}: {err:?}");
        assert!(
            err.message.contains(EMAIL_QUEUE_GUARD),
            "{case}: {}",
            err.message
        );
        ctx.db.rollback_and_chain().await.unwrap();
        ctx.ext.remove::<LoginManager>();
        assert_eq!(
            count(&mut ctx, marker, &mp).await,
            0,
            "{case}: a commit in the middle before D-4"
        );
        assert_eq!(
            count(&mut ctx, sessions, &p).await,
            3,
            "{case}: the session was deleted"
        );
        assert_eq!(
            auth_hash(&mut ctx, name).await,
            hash_before,
            "{case}: the password changed"
        );
        purge_email_account(&mut ctx).await;
    }

    // Control: without an outgoing Email Account the same save passes (the password changes, the sessions are dropped).
    ctx.set_user("Administrator", Some("System User".into()));
    let loaded = crate::load::get_doc(&mut ctx, "User", name, false)
        .await
        .unwrap()
        .unwrap();
    let mut st = DocState::from_loaded(loaded.doc, loaded.metas);
    st.doc
        .set("new_password", Value::from("Karat#Baru-Sandi-27"));
    st.doc.set("logout_all_sessions", Value::Int(1));
    lifecycle::save(&mut ctx, &mut st).await.unwrap();
    assert_ne!(auth_hash(&mut ctx, name).await, hash_before);
    assert_eq!(count(&mut ctx, sessions, &p).await, 0);
    ctx.db.rollback_and_chain().await.unwrap();
    purge_user(&mut ctx, name).await;
}

/// K-M5-52 (sweep of G3-fix-u): inserting a User with `new_password` and `send_welcome_email` while the Email Queue
/// guard rejects the welcome email answers D-4 before `_update_password` (which commits when tabSessions still holds a
/// session under that user name). An orphan session is inserted and committed first; after the 501 and the rollback the
/// session is still there and the marker is not committed.
#[tokio::test]
async fn g3fixu_welcome_d4_before_mid_commit_db() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = db_ctx("Administrator", "System User").await else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return;
    };
    let name = "g3fixu-welcome-db@example.com";
    purge_email_account(&mut ctx).await;
    purge_user(&mut ctx, name).await;
    karat_db::execute(
        &mut ctx.db,
        "INSERT INTO `tabSessions` (`user`, `sid`, `sessiondata`, `lastupdate`, `status`) \
         VALUES (?, 'g3uwsid1', '{}', NOW(6), 'Active')",
        &[Value::from(name)],
    )
    .await
    .unwrap();
    ctx.db.commit_and_chain().await.unwrap();
    insert_outgoing_email_account(&mut ctx).await;
    let doc = json!({"doctype": "User", "email": name, "first_name": "G3fixu Welcome",
        "send_welcome_email": 1, "new_password": "Karat#Baru-Sandi-27", "logout_all_sessions": 1});
    let mut st = DocState::from_dict(&mut ctx, obj(doc)).await.unwrap();
    let err = lifecycle::insert(&mut ctx, &mut st).await.unwrap_err();
    assert_eq!(err.exc, ExcType::NotImplementedError, "{err:?}");
    assert!(err.message.contains(EMAIL_QUEUE_GUARD), "{}", err.message);
    ctx.db.rollback_and_chain().await.unwrap();
    let p = [Value::from(name)];
    assert_eq!(
        count(
            &mut ctx,
            "SELECT COUNT(*) FROM `tabEmail Account` WHERE `name` = ?",
            &[Value::from(G3FIXU_EMAIL_ACCOUNT)]
        )
        .await,
        0
    );
    assert_eq!(
        count(
            &mut ctx,
            "SELECT COUNT(*) FROM `tabSessions` WHERE `user` = ?",
            &p
        )
        .await,
        1
    );
    assert_eq!(
        count(
            &mut ctx,
            "SELECT COUNT(*) FROM `tabUser` WHERE `name` = ?",
            &p
        )
        .await,
        0
    );
    purge_email_account(&mut ctx).await;
    purge_user(&mut ctx, name).await;
}
