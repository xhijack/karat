//! The outgoing side of Email Account against a private DB (M6 S11b), for what the scenarios `write/email/` cannot
//! reach:
//!
//! - the lookup order of `find_outgoing` and the account from `site_config`;
//! - incoming accounts, OAuth, Frappe Mail, and Frappe Cloud Connected Apps are rejected before the first write
//!   (S-DOC-25);
//! - the encrypted password is read back for the SMTP session.
//!
//! `KARAT_TEST_SITES=$PWD/var/sites-<db> cargo test -p karat-email --test m6s11_account_db`; skipped without that env.
//! All writes are rolled back.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::{Ctx, ExcType, FrappeResult, RequestHead, SystemClock, Value};
use karat_doc::controller::ControllerRegistry;
use karat_doc::delete::{DeleteOpts, delete_doc};
use karat_doc::{DocState, lifecycle};
use karat_email::account::{find_outgoing, outgoing, outgoing_by_name};
use serde_json::{Value as Json, json};
use std::path::PathBuf;
use std::sync::Arc;

/// The tests in this file write the same tables; concurrent transactions lock each other (1213).
static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn ctx() -> Option<Ctx> {
    let sites = std::env::var("KARAT_TEST_SITES").ok()?;
    let mut controllers = ControllerRegistry::builtin();
    karat_email::register_controllers(&mut controllers);
    let _ = karat_doc::controller::install(controllers);
    let site = karat_db::Sites::new(PathBuf::from(sites))
        .get("karat.localhost")
        .await
        .unwrap();
    let ss = karat_db::singles::get_detached(&site, "System Settings")
        .await
        .unwrap();
    let head = RequestHead::for_test("POST", "/api/method/x", &[]);
    let mut ctx = Ctx::new(site, head, Arc::new(SystemClock), ss);
    ctx.set_user("Administrator", Some("System User".into()));
    karat_jobs::testing::install(&mut ctx, &karat_http::registry::Registry::default());
    Some(ctx)
}

macro_rules! db_ctx {
    () => {
        match ctx().await {
            Some(c) => c,
            None => {
                eprintln!("KARAT_TEST_SITES is not set, skipped");
                return;
            }
        }
    };
}

async fn insert(ctx: &mut Ctx, doc: Json) -> FrappeResult<DocState> {
    let mut st = DocState::from_dict(ctx, doc.as_object().unwrap().clone()).await?;
    lifecycle::insert(ctx, &mut st).await?;
    Ok(st)
}

/// An outgoing account that is saved without an SMTP session.
fn account(name: &str, extra: &Json) -> Json {
    let mut doc = json!({
        "doctype": "Email Account",
        "email_account_name": name,
        "email_id": format!("{name}@example.com"),
        "enable_outgoing": 1,
        "no_smtp_authentication": 1,
        "smtp_server": "smtp.example.com",
    });
    for (k, v) in extra.as_object().unwrap() {
        doc[k] = v.clone();
    }
    doc
}

async fn delete(ctx: &mut Ctx, name: &str) -> FrappeResult<()> {
    let name = Value::from(name);
    delete_doc(ctx, "Email Account", &name, &DeleteOpts::default()).await?;
    Ok(())
}

async fn count(ctx: &mut Ctx, sql: &str) -> i64 {
    let rows = karat_db::sql(&mut ctx.db, sql, &[]).await.unwrap();
    match rows[0].get("n") {
        Some(Value::Int(n)) => *n,
        other => panic!("{other:?}"),
    }
}

/// Change the site config in this ctx only.
fn set_config(ctx: &mut Ctx, config: &Json) {
    let mut site = ctx.site.config.clone();
    for (k, v) in config.as_object().unwrap() {
        site.0.insert(k.clone(), v.clone());
    }
    ctx.site = Arc::new(karat_db::with_config(&ctx.site, site));
}

#[tokio::test]
async fn find_outgoing_order() {
    let _serial = SERIAL.lock().await;
    let mut ctx = db_ctx!();
    assert!(find_outgoing(&mut ctx, None, None).await.unwrap().is_none());
    let e = outgoing(&mut ctx, None, None).await.err().unwrap();
    assert_eq!(e.exc, ExcType::OutgoingEmailError);

    set_config(&mut ctx, &json!({"mute_emails": 1}));
    let found = outgoing(&mut ctx, None, None).await.unwrap();
    assert_eq!(found.account.email_id, "notifications@example.com");
    assert_eq!(found.account.name, "Notifications");
    assert!(!found.account.in_db);

    set_config(
        &mut ctx,
        &json!({"mail_server": "smtp.site.example.com", "mail_port": 2525, "mail_login": "situs@example.com",
                "mail_password": "sandi-situs"}),
    );
    let found = outgoing(&mut ctx, None, None).await.unwrap();
    assert_eq!(found.account.name, "Frappe");
    assert_eq!(found.account.email_id, "situs@example.com");
    // The DocType default, not zero.
    assert!(found.account.add_x_original_from && found.account.add_reply_to_header);
    let config = found.smtp_config(&mut ctx).await.unwrap();
    assert_eq!(
        (config.server.as_str(), config.port, config.login.as_str()),
        ("smtp.site.example.com", 2525, "situs@example.com")
    );
    assert_eq!(config.password.as_deref(), Some("sandi-situs"));
    // `use_tls` falls back to `mail_login`, whose `cint` is 0.
    assert!(!config.use_tls && !config.use_ssl);

    for (name, extra) in [
        (
            "s11b-bawaan",
            json!({"default_outgoing": 1, "always_bcc": "arsip@example.com"}),
        ),
        (
            "s11b-email",
            json!({"reply_to_addresses": [{"_name": "Balas", "email": "balas@example.com"}]}),
        ),
        ("s11b-doctype", json!({})),
    ] {
        insert(&mut ctx, account(name, &extra)).await.unwrap();
    }
    karat_db::execute(
        &mut ctx.db,
        "UPDATE `tabEmail Account` SET `enable_incoming` = 1, `append_to` = 'KT Simple' WHERE `name` = 's11b-doctype'",
        &[],
    )
    .await
    .unwrap();
    for (doctype, email, expected) in [
        (None, None, "s11b-bawaan"),
        (None, Some("Siapa <s11b-email@example.com>"), "s11b-email"),
        (Some("KT Simple"), Some("lain@example.com"), "s11b-doctype"),
        (
            Some("KT Simple"),
            Some("s11b-email@example.com"),
            "s11b-email",
        ),
        (Some("KT Parent"), Some(""), "s11b-bawaan"),
    ] {
        let found = outgoing(&mut ctx, doctype, email).await.unwrap();
        assert_eq!(found.account.name, expected, "{doctype:?} {email:?}");
        assert!(found.account.in_db);
    }
    // An unreadable address does not match an account with an empty `email_id`.
    let sql = "UPDATE `tabEmail Account` SET `email_id` = '' WHERE `name` = 's11b-doctype'";
    karat_db::execute(&mut ctx.db, sql, &[]).await.unwrap();
    for email in ["", "<>", "((((", &"(".repeat(5000)] {
        let found = outgoing(&mut ctx, None, Some(email)).await.unwrap();
        assert_eq!(found.account.name, "s11b-bawaan");
    }
    let found = outgoing_by_name(&mut ctx, "s11b-email").await.unwrap();
    assert_eq!(
        found.account.reply_to_addresses,
        [("Balas".to_owned(), "balas@example.com".to_owned())]
    );
    assert_eq!(found.account.always_bcc, None);
    let e = outgoing_by_name(&mut ctx, "not found").await.err().unwrap();
    assert_eq!(e.exc, ExcType::DoesNotExistError);
    ctx.db.rollback_and_chain().await.unwrap();
}

#[tokio::test]
async fn unported_is_rejected_before_writing() {
    let _serial = SERIAL.lock().await;
    let mut ctx = db_ctx!();
    let accounts = "SELECT COUNT(*) AS n FROM `tabEmail Account`";
    let before = count(&mut ctx, accounts).await;
    for extra in [
        json!({"enable_incoming": 1}),
        json!({"auth_method": "OAuth"}),
        json!({"service": "Frappe Mail"}),
    ] {
        let e = insert(&mut ctx, account("s11b-tolak", &extra))
            .await
            .err()
            .unwrap();
        assert_eq!(e.exc, ExcType::NotImplementedError, "{extra}");
        assert_eq!(count(&mut ctx, accounts).await, before, "{extra}");
    }
    // An upstream patch saves an incoming account without a POP3/IMAP session; Karat still rejects it.
    ctx.flags.in_patch = true;
    let e = insert(
        &mut ctx,
        account("s11b-tolak", &json!({"enable_incoming": 1})),
    )
    .await;
    assert_eq!(e.err().unwrap().exc, ExcType::NotImplementedError);
    ctx.flags.in_patch = false;

    // Unlinking or deleting the last account that links to the Frappe Cloud Connected App deletes that app upstream.
    let mut st = insert(&mut ctx, account("s11b-relay", &json!({})))
        .await
        .unwrap();
    for sql in [
        "INSERT INTO `tabConnected App` (`name`, `token_uri`) VALUES ('s11b-app', 'frappe-cloud-relay:x')",
        "INSERT INTO `tabUser Email` (`name`, `parent`, `parenttype`, `parentfield`, `email_account`) \
         VALUES ('s11b-inbox', 'user_limited@example.com', 'User', 'user_emails', 's11b-relay')",
        "UPDATE `tabEmail Account` SET `connected_app` = 's11b-app' WHERE `name` = 's11b-relay'",
    ] {
        karat_db::execute(&mut ctx.db, sql, &[]).await.unwrap();
    }
    let linked = "SELECT COUNT(*) AS n FROM `tabEmail Account` WHERE `connected_app` = 's11b-app'";
    let inbox = "SELECT COUNT(*) AS n FROM `tabUser Email` WHERE `name` = 's11b-inbox'";
    // Rejected before the password is sent to the SMTP server.
    let server = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .unwrap();
    let port = server.local_addr().unwrap().port().to_string();
    for (field, value) in [
        ("no_smtp_authentication", Value::Int(0)),
        ("password", Value::from("Sandi s11b")),
        ("smtp_server", Value::from("127.0.0.1")),
        ("smtp_port", Value::from(port)),
    ] {
        st.doc.set(field, value);
    }
    let e = lifecycle::save(&mut ctx, &mut st).await.unwrap_err();
    assert_eq!(e.exc, ExcType::NotImplementedError);
    let visit = tokio::time::timeout(std::time::Duration::from_millis(100), server.accept()).await;
    assert!(visit.is_err(), "the SMTP server was contacted");
    assert_eq!(count(&mut ctx, linked).await, 1);
    let e = delete(&mut ctx, "s11b-relay").await;
    assert_eq!(e.unwrap_err().exc, ExcType::NotImplementedError);
    assert_eq!(count(&mut ctx, linked).await, 1);
    assert_eq!(count(&mut ctx, inbox).await, 1);

    // Another account still links to the app: upstream does not delete it either.
    insert(&mut ctx, account("s11b-lain", &json!({})))
        .await
        .unwrap();
    let sql =
        "UPDATE `tabEmail Account` SET `connected_app` = 's11b-app' WHERE `name` = 's11b-lain'";
    karat_db::execute(&mut ctx.db, sql, &[]).await.unwrap();
    delete(&mut ctx, "s11b-relay").await.unwrap();
    assert_eq!(count(&mut ctx, inbox).await, 0);
    ctx.db.rollback_and_chain().await.unwrap();
}

/// The password is stored encrypted in `__Auth` and can be read again with the site's `encryption_key`; without a
/// password, an account with a login fails when its session settings are read, not when the account is looked up.
#[tokio::test]
async fn password_for_session() {
    let _serial = SERIAL.lock().await;
    let mut ctx = db_ctx!();
    let extra = json!({"no_smtp_authentication": 0, "awaiting_password": 1, "password": "Sandi s11b",
                       "dsn_notify_type": "FAILURE", "use_tls": 1, "smtp_port": "2525",
                       "login_id_is_different": 1, "login_id": "masuk@example.com"});
    insert(&mut ctx, account("s11b-sandi", &extra))
        .await
        .unwrap();
    let auth = "SELECT COUNT(*) AS n FROM `__Auth` WHERE `name` = 's11b-sandi'";
    let plain = format!("{auth} AND `password` LIKE '%Sandi s11b%'");
    assert_eq!(count(&mut ctx, auth).await, 1);
    assert_eq!(count(&mut ctx, &plain).await, 0);

    let found = outgoing_by_name(&mut ctx, "s11b-sandi").await.unwrap();
    let config = found.smtp_config(&mut ctx).await.unwrap();
    assert_eq!(config.password.as_deref(), Some("Sandi s11b"));
    assert_eq!(config.login, "masuk@example.com");
    assert_eq!(config.dsn_notify.as_deref(), Some("FAILURE"));
    assert_eq!(
        (config.port, config.use_tls, config.use_ssl),
        (2525, true, false)
    );
    assert!(config.ehlo_after_auth);

    let sql = "DELETE FROM `__Auth` WHERE `name` = 's11b-sandi'";
    karat_db::execute(&mut ctx.db, sql, &[]).await.unwrap();
    let found = outgoing_by_name(&mut ctx, "s11b-sandi").await.unwrap();
    let e = found.smtp_config(&mut ctx).await.err().unwrap();
    assert!(e.message.contains("Password not found"), "{}", e.message);
    ctx.db.rollback_and_chain().await.unwrap();
}

/// A password the server rejects does not appear in the error, the message, or the Error Log, and the account is not
/// saved.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rejected_password_is_not_leaked() {
    const TEST_PASSWORD: &str = "Rahasia s11b salah";
    let _serial = SERIAL.lock().await;
    let mut ctx = db_ctx!();
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .unwrap();
    let port = listener.local_addr().unwrap().port();
    let sink = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let mut seen = Vec::new();
        let _ = karat_difftest::smtp_sink::session(stream, "uji", |r| {
            seen.push(serde_json::to_string(&r)?);
            Ok(())
        })
        .await;
        seen.join("\n")
    });
    let extra = json!({"no_smtp_authentication": 0, "password": TEST_PASSWORD, "smtp_server": "127.0.0.1",
                       "smtp_port": port.to_string()});
    let e = insert(&mut ctx, account("s11b-bocor", &extra)).await;
    let e = e.err().unwrap();
    assert_eq!(e.exc, ExcType::InvalidEmailCredentials);
    let log = format!("{e:?} {:?}", ctx.message_log);
    assert!(log.contains("535"), "{log}");
    assert!(!log.contains(TEST_PASSWORD), "{log}");
    let seen = sink.await.unwrap();
    assert!(
        seen.contains("AUTH") && !seen.contains(TEST_PASSWORD),
        "{seen}"
    );
    for sql in [
        "SELECT COUNT(*) AS n FROM `tabError Log` WHERE CONCAT_WS(' ', `method`, `error`) LIKE '%Rahasia s11b%'",
        "SELECT COUNT(*) AS n FROM `tabEmail Account` WHERE `name` = 's11b-bocor'",
    ] {
        assert_eq!(count(&mut ctx, sql).await, 0, "{sql}");
    }
    ctx.db.rollback_and_chain().await.unwrap();
}

/// `ask_pass_update`: only users whose account waits for a password and is not OAuth are asked.
#[tokio::test]
async fn only_accounts_awaiting_password_are_asked() {
    let _serial = SERIAL.lock().await;
    let mut ctx = db_ctx!();
    for (user, awaiting, oauth) in [
        ("user_limited@example.com", 1, 0),
        ("user_perm@example.com", 1, 1),
        ("user_sysmgr@example.com", 0, 0),
    ] {
        karat_db::execute(
            &mut ctx.db,
            "INSERT INTO `tabUser Email` (`name`, `parent`, `parenttype`, `parentfield`, `awaiting_password`, `used_oauth`) \
             VALUES (?, ?, 'User', 'user_emails', ?, ?)",
            &[
                Value::from(format!("s11b-{user}")),
                Value::from(user),
                Value::Int(awaiting),
                Value::Int(oauth),
            ],
        )
        .await
        .unwrap();
    }
    karat_doc::user::validate::ask_pass_update(&mut ctx)
        .await
        .unwrap();
    let n = count(
        &mut ctx,
        "SELECT COUNT(*) AS n FROM `tabDefaultValue` WHERE `parent` = '__default' \
         AND `defkey` = 'email_user_password' AND `defvalue` = 'user_limited@example.com'",
    )
    .await;
    assert_eq!(n, 1);
    ctx.db.rollback_and_chain().await.unwrap();
}

/// `autoname` calls `self.email_id.split`: without `email_id` 500 `AttributeError`, empty text is still accepted.
#[tokio::test]
async fn name_without_email_id() {
    let _serial = SERIAL.lock().await;
    let mut ctx = db_ctx!();
    let e = insert(&mut ctx, json!({"doctype": "Email Account"})).await;
    let e = e.err().unwrap();
    assert_eq!(
        (e.exc, e.message.as_str()),
        (
            ExcType::AttributeError,
            "'NoneType' object has no attribute 'split'"
        )
    );
    let e = insert(
        &mut ctx,
        json!({"doctype": "Email Account", "email_id": ""}),
    )
    .await;
    assert_ne!(e.err().unwrap().exc, ExcType::AttributeError);
    ctx.db.rollback_and_chain().await.unwrap();
}

/// `set_email_password` swallows the save error and answers `False`, but its message still reaches the user.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn messages_of_failed_save_still_sent() {
    let _serial = SERIAL.lock().await;
    let mut ctx = db_ctx!();
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .unwrap();
    let port = listener.local_addr().unwrap().port().to_string();
    tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        karat_difftest::smtp_sink::session(stream, "uji", |_| Ok(())).await
    });
    let extra = json!({"no_smtp_authentication": 0, "awaiting_password": 1, "smtp_server": "127.0.0.1",
                       "smtp_port": port});
    insert(&mut ctx, account("s11b-telepon", &extra))
        .await
        .unwrap();
    for sql in [
        "UPDATE `tabEmail Account` SET `email_id` = 'user_limited@example.com' WHERE `name` = 's11b-telepon'",
        "UPDATE `tabUser` SET `phone` = 'bukan telepon' WHERE `name` = 'user_limited@example.com'",
    ] {
        karat_db::execute(&mut ctx.db, sql, &[]).await.unwrap();
    }
    let mut reg = karat_http::registry::Registry::new();
    karat_email::account::register(&mut reg);
    let method = "frappe.email.doctype.email_account.email_account.set_email_password";
    let spec = reg.get(method).unwrap().clone();
    let form =
        json!({"email_account": "s11b-telepon", "password": karat_difftest::smtp_sink::PASSWORD});
    let args = spec.bind(form.as_object().unwrap()).unwrap();
    ctx.message_log.clear();
    let saved = (spec.handler)(&mut ctx, args).await.unwrap();
    assert_eq!(saved, Some(json!(false)));
    let messages = format!("{:?}", ctx.message_log);
    assert!(
        messages.contains("is not a valid Phone Number"),
        "{messages}"
    );
    ctx.db.rollback_and_chain().await.unwrap();
}
