//! The Desk email writer against a private DB (M6 s38): the permissions of `make`, `relink`, and `undo_email_send`, the
//! write permission on a Communication from the client, and a document that was emailed and then saved again. Every
//! test uses one transaction that is rolled back at the end.
//!
//! ```text
//! KARAT_TEST_SITES=$PWD/var/sites-karat_x cargo test -p karat-email --test m6s38_composer_db
//! ```

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::{Ctx, ExcType, FrappeError, FrappeResult, RequestHead, SystemClock, Value};
use karat_doc::delete::{DeleteOpts, delete_doc};
use karat_doc::pyval::cstr;
use karat_doc::{DocState, lifecycle};
use karat_http::Registry;
use serde_json::{Map, Value as Json, json};
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

const MAKE: &str = "frappe.core.doctype.communication.email.make";
const UNDO: &str = "frappe.core.doctype.communication.email.undo_email_send";
const RELINK: &str = "frappe.email.relink";
const LIMITED: &str = "user_limited@example.com";
const WEBSITE: &str = "user_website@example.com";

/// Every test inserts the same outgoing account, so the tests in this file take turns.
static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn registry() -> &'static Registry {
    static REGISTRY: OnceLock<Registry> = OnceLock::new();
    REGISTRY.get_or_init(|| {
        let mut controllers = karat_doc::controller::ControllerRegistry::builtin();
        karat_email::register_controllers(&mut controllers);
        let _ = karat_doc::controller::install(controllers);
        let _ = karat_core::email::install(Arc::new(karat_email::queue::Sender));
        let mut reg = Registry::new();
        karat_desk::register(&mut reg);
        karat_email::register(&mut reg);
        reg
    })
}

async fn new_ctx() -> Option<Ctx> {
    let Ok(dir) = std::env::var("KARAT_TEST_SITES") else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return None;
    };
    let sites = karat_db::Sites::new(PathBuf::from(dir));
    let site = sites.get("karat.localhost").await.unwrap();
    let settings = karat_db::singles::get_detached(&site, "System Settings")
        .await
        .unwrap();
    let head = RequestHead::for_test("POST", "/api/method/x", &[]);
    let mut ctx = Ctx::new(site, head, Arc::new(SystemClock), settings);
    ctx.set_user("Administrator", Some("System User".into()));
    karat_jobs::testing::install(&mut ctx, registry());
    ctx.ext.insert(Arc::new(karat_http::ServerPaths {
        apps: karat_http::layered_apps(PathBuf::from("/tidak/ada"), Vec::new()),
        assets: PathBuf::new().into(),
        sites: files_dir(),
    }));
    let sql = "INSERT INTO `tabEmail Account` (`name`, `email_account_name`, `email_id`, `enable_outgoing`, \
               `default_outgoing`, `no_smtp_authentication`, `smtp_server`, `smtp_port`, `auth_method`) \
               VALUES ('KT S38', 'KT S38', 'kt-s38@example.com', 1, 1, 1, '127.0.0.1', 1, 'Basic')";
    exec(&mut ctx, sql, &[]).await;
    Some(ctx)
}

/// A temporary sites directory for attachment files.
fn files_dir() -> PathBuf {
    std::env::temp_dir().join(format!("karat-m6s38-{}", std::process::id()))
}

async fn exec(ctx: &mut Ctx, sql: &str, params: &[&str]) {
    let params: Vec<Value> = params.iter().map(|p| Value::from(*p)).collect();
    karat_db::execute(&mut ctx.db, sql, &params).await.unwrap();
}

async fn rows(ctx: &mut Ctx, sql: &str, params: &[&str]) -> Vec<Vec<String>> {
    let params: Vec<Value> = params.iter().map(|p| Value::from(*p)).collect();
    let rows = karat_db::sql(&mut ctx.db, sql, &params).await.unwrap();
    rows.iter()
        .map(|r| r.values().map(cstr).collect())
        .collect()
}

async fn call(ctx: &mut Ctx, method: &str, form: Json) -> FrappeResult<Json> {
    let spec = registry().get(method).unwrap().clone();
    let args = spec.bind(form.as_object().unwrap()).unwrap();
    Ok((spec.handler)(ctx, args).await?.unwrap_or_default())
}

fn obj(v: Json) -> Map<String, Json> {
    match v {
        Json::Object(m) => m,
        _ => panic!("not an object"),
    }
}

async fn insert(ctx: &mut Ctx, doc: Json) -> Result<String, FrappeError> {
    let mut st = DocState::from_dict(ctx, obj(doc)).await?;
    lifecycle::insert(ctx, &mut st).await?;
    Ok(cstr(st.doc.get("name").unwrap()))
}

/// Load, change, save as from the client.
async fn update(ctx: &mut Ctx, doctype: &str, name: &str, values: Json) -> FrappeResult<()> {
    let found = karat_doc::get_doc(ctx, doctype, name, false).await?;
    let found = found.expect("the document exists");
    let mut st = DocState::from_loaded(found.doc, found.metas);
    for (k, v) in obj(values) {
        st.doc.set(k, karat_doc::pyval::from_json(&v));
    }
    lifecycle::save(ctx, &mut st).await
}

fn login(ctx: &mut Ctx, user: &str) {
    let kind = match user {
        WEBSITE => "Website User",
        _ => "System User",
    };
    ctx.set_user(user, Some(kind.into()));
}

/// A new email to `to` from the form of `doctype` `name`.
fn mail(doctype: &str, name: &str, to: &str) -> Json {
    json!({
        "doctype": doctype, "name": name, "recipients": to, "subject": "S38", "content": "<p>Isi</p>", "send_email": 1,
    })
}

async fn count(ctx: &mut Ctx, table: &str) -> String {
    let sql = format!("SELECT COUNT(*) FROM `tab{table}`");
    rows(ctx, &sql, &[]).await.remove(0).remove(0)
}

#[tokio::test]
async fn event_saved_after_being_emailed() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = new_ctx().await else {
        return;
    };
    let doc = json!({
        "doctype": "Event", "subject": "Rapat S38", "event_type": "Private", "starts_on": "2026-12-28 09:00:00",
        "event_participants": [{"reference_doctype": "User", "reference_docname": LIMITED}],
    });
    let event = insert(&mut ctx, doc).await.unwrap();
    let sent = call(
        &mut ctx,
        MAKE,
        mail("Event", &event, "tamu.s38@example.com"),
    )
    .await;
    let sent = cstr(&Value::from(sent.unwrap()["name"].as_str().unwrap()));
    let queue = "SELECT `status`, `reference_name` FROM `tabEmail Queue` WHERE `communication` = ?";
    assert_eq!(
        rows(&mut ctx, queue, &[&sent]).await,
        [["Not Sent".to_owned(), event.clone()]]
    );
    let values = json!({"subject": "Rapat S38 baru", "description": "Isi baru"});
    update(&mut ctx, "Event", &event, values).await.unwrap();
    // Emails from the form are not changed along; only the Event's own Communication.
    let sql = "SELECT `subject`, `communication_medium` FROM `tabCommunication` WHERE `name` = ?";
    assert_eq!(rows(&mut ctx, sql, &[&sent]).await, [["S38", "Email"]]);
    ctx.db.rollback_and_chain().await.unwrap();
}

/// The `In-Reply-To` and `References` of a reply equal exactly the `message_id` of the Communication replied to.
#[tokio::test]
async fn reply_references_replied_message_id() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = new_ctx().await else {
        return;
    };
    let todo = json!({"doctype": "ToDo", "description": "S38"});
    let todo = insert(&mut ctx, todo).await.unwrap();
    let mut form = mail("ToDo", &todo, "tamu.s38@example.com");
    let first = call(&mut ctx, MAKE, form.clone()).await.unwrap();
    form["in_reply_to"] = first["name"].clone();
    let reply = call(&mut ctx, MAKE, form).await.unwrap();
    let [first, reply] = [&first, &reply].map(|m| m["name"].as_str().unwrap().to_owned());

    let sql = "SELECT c.`message_id`, q.`message_id` AS `queued`, q.`message` FROM `tabCommunication` c \
               JOIN `tabEmail Queue` q ON q.`communication` = c.`name` WHERE c.`name` = ?";
    let first = rows(&mut ctx, sql, &[&first]).await.remove(0);
    let reply = rows(&mut ctx, sql, &[&reply]).await.remove(0);
    assert!(first[0].ends_with("@karat.localhost"), "{}", first[0]);
    assert_ne!(first[0], reply[0]);
    let header = |mail: &[String], name: &str| karat_email::mime::header(&mail[2], name);
    let id = |mail: &[String]| Some(format!("<{}>", mail[0]));
    for mail in [&first, &reply] {
        assert_eq!(mail[0], mail[1]);
        assert_eq!(header(mail, "Message-Id"), id(mail));
    }
    assert_eq!(header(&reply, "In-Reply-To"), id(&first));
    assert_eq!(header(&reply, "References"), id(&first));
    assert_eq!(header(&first, "In-Reply-To"), None);
    assert_eq!(header(&first, "References"), None);
    ctx.db.rollback_and_chain().await.unwrap();
}

#[tokio::test]
async fn make_checks_document_permission() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = new_ctx().await else {
        return;
    };
    let todo = json!({"doctype": "ToDo", "description": "S38"});
    let foreign = insert(&mut ctx, todo.clone()).await.unwrap();
    let before = count(&mut ctx, "Communication").await;
    login(&mut ctx, WEBSITE);
    let own = insert(&mut ctx, todo.clone()).await.unwrap();
    let to = "tamu.s38@example.com";
    let err = call(&mut ctx, MAKE, mail("ToDo", &own, to))
        .await
        .unwrap_err();
    assert_eq!(err.exc, ExcType::PermissionError);
    login(&mut ctx, LIMITED);
    for form in [mail("ToDo", &foreign, to), mail("ToDo", "", to)] {
        let err = call(&mut ctx, MAKE, form).await.unwrap_err();
        assert_eq!(err.exc, ExcType::PermissionError);
    }
    assert_eq!(count(&mut ctx, "Communication").await, before);
    let own = insert(&mut ctx, todo).await.unwrap();
    call(&mut ctx, MAKE, mail("ToDo", &own, to)).await.unwrap();
    ctx.db.rollback_and_chain().await.unwrap();
}

/// An Email Template is only for those who may read it. Its content is not rendered: this test has no child process.
#[tokio::test]
async fn email_template_follows_read_permission() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = new_ctx().await else {
        return;
    };
    let doc = json!({"doctype": "Email Template", "name": "KT S38 Izin", "subject": "s", "response": "isi"});
    insert(&mut ctx, doc).await.unwrap();
    login(&mut ctx, WEBSITE);
    let method = "frappe.email.doctype.email_template.email_template.get_email_template";
    let form = json!({"template_name": "KT S38 Izin", "doc": {}});
    let err = call(&mut ctx, method, form).await.unwrap_err();
    assert_eq!(err.exc, ExcType::PermissionError);
    ctx.db.rollback_and_chain().await.unwrap();
}

#[tokio::test]
async fn private_attachment_of_another_user_rejected() {
    let _serial = SERIAL.lock().await;
    std::fs::create_dir_all(files_dir().join("karat.localhost/private/files")).unwrap();
    let Some(mut ctx) = new_ctx().await else {
        return;
    };
    let doc =
        json!({"doctype": "File", "file_name": "kt-s38.txt", "content": "isi", "is_private": 1});
    let file = insert(&mut ctx, doc).await.unwrap();
    login(&mut ctx, LIMITED);
    let todo = json!({"doctype": "ToDo", "description": "S38"});
    let own = insert(&mut ctx, todo).await.unwrap();
    let mut form = mail("ToDo", &own, "tamu.s38@example.com");
    form["attachments"] = json!([file]);
    let err = call(&mut ctx, MAKE, form.clone()).await.unwrap_err();
    assert_eq!(err.exc, ExcType::PermissionError);
    login(&mut ctx, "Administrator");
    call(&mut ctx, MAKE, form.clone()).await.unwrap();
    form["attachments"] = json!(vec!["x"; 201]);
    let err = call(&mut ctx, MAKE, form).await.unwrap_err();
    assert_eq!(err.exc, ExcType::ValidationError);
    std::fs::remove_dir_all(files_dir()).unwrap();
    ctx.db.rollback_and_chain().await.unwrap();
}

/// The recipient limit (DEV-117) applies before the first write; the cc and bcc copies per recipient count too.
#[tokio::test]
async fn recipient_count_is_limited() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = new_ctx().await else {
        return;
    };
    let todo = json!({"doctype": "ToDo", "description": "S38"});
    let todo = insert(&mut ctx, todo).await.unwrap();
    let list = |who: &str, n: usize| -> Vec<String> {
        (0..n)
            .map(|i| format!("{who}{i}.s38@example.com"))
            .collect()
    };
    let before = count(&mut ctx, "Communication").await;
    let mut form = mail("ToDo", &todo, "");
    form["recipients"] = json!(list("a", 6_000));
    form["cc"] = json!(list("b", 4_001).join(", "));
    form["send_email"] = json!(0);
    let err = call(&mut ctx, MAKE, form).await.unwrap_err();
    assert_eq!(err.exc, ExcType::ValidationError, "{err}");
    assert_eq!(count(&mut ctx, "Communication").await, before);

    // 401 x 250 copies. The transaction is rolled back by the caller.
    let mut form = mail("ToDo", &todo, "");
    form["recipients"] = json!(list("a", 401));
    form["bcc"] = json!(list("b", 250));
    let err = call(&mut ctx, MAKE, form).await.unwrap_err();
    assert_eq!(err.exc, ExcType::ValidationError, "{err}");
    ctx.db.rollback_and_chain().await.unwrap();
}

/// The total attachment content of one email is limited, not only the number of files.
#[tokio::test]
async fn attachment_size_is_limited() {
    let _serial = SERIAL.lock().await;
    let folder = files_dir().join("karat.localhost/private/files");
    std::fs::create_dir_all(&folder).unwrap();
    let Some(mut ctx) = new_ctx().await else {
        return;
    };
    let big = std::fs::File::create(folder.join("kt-s38-besar.bin")).unwrap();
    big.set_len(24 * 1024 * 1024).unwrap();
    let url = "/private/files/kt-s38-besar.bin";
    let doc = json!({"doctype": "File", "file_url": url, "is_private": 1});
    let file = insert(&mut ctx, doc).await.unwrap();
    let todo = json!({"doctype": "ToDo", "description": "S38"});
    let todo = insert(&mut ctx, todo).await.unwrap();
    let mut form = mail("ToDo", &todo, "tamu.s38@example.com");
    form["attachments"] = json!(vec![file.as_str(); 4]);
    call(&mut ctx, MAKE, form.clone()).await.unwrap();
    form["attachments"] = json!(vec![file.as_str(); 5]);
    let err = call(&mut ctx, MAKE, form).await.unwrap_err();
    assert_eq!(err.exc, ExcType::ValidationError, "{err}");
    std::fs::remove_dir_all(files_dir()).unwrap();
    ctx.db.rollback_and_chain().await.unwrap();
}

/// `list_to_str`: every address in the list without surrounding spaces.
#[tokio::test]
async fn address_list_is_cleaned_up() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = new_ctx().await else {
        return;
    };
    let mut form = mail("", "", "");
    form["recipients"] = json!([" satu.s38@example.com ", "Dua <dua.s38@example.com>\n"]);
    let made = call(&mut ctx, MAKE, form).await.unwrap();
    let sql = "SELECT `recipients` FROM `tabCommunication` WHERE `name` = ?";
    assert_eq!(
        rows(&mut ctx, sql, &[made["name"].as_str().unwrap()]).await,
        [["satu.s38@example.com, Dua <dua.s38@example.com>"]]
    );
    ctx.db.rollback_and_chain().await.unwrap();
}

/// `getdoc` of a received email: the 501 answer for a Comment that is not supported yet (S-DESK-09) comes before
/// `Communication.onload` commits the Email Flag Queue (K-M5-63 b).
#[tokio::test]
async fn getdoc_501_before_onload_commit() {
    const NAME: &str = "kt-s38-masuk";
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = new_ctx().await else {
        return;
    };
    let sql = "INSERT INTO `tabCommunication` (`name`, `creation`, `modified`, `subject`, `communication_type`, \
               `communication_medium`, `sent_or_received`, `uid`) \
               VALUES (?, NOW(6), NOW(6), 'S38', 'Communication', 'Email', 'Received', 5)";
    exec(&mut ctx, sql, &[NAME]).await;
    let sql = "INSERT INTO `tabComment` (`name`, `creation`, `modified`, `owner`, `comment_type`, \
               `reference_doctype`, `reference_name`, `content`) \
               VALUES (?, NOW(6), NOW(6), 'Administrator', 'Comment', 'Communication', ?, ?)";
    exec(&mut ctx, sql, &[NAME, NAME, "a | b\n--- | ---"]).await;
    let form = json!({"doctype": "Communication", "name": NAME});
    let err = call(&mut ctx, "frappe.desk.form.load.getdoc", form).await;
    let err = err.unwrap_err();
    assert_eq!(err.exc, ExcType::NotImplementedError, "{err}");
    ctx.db.rollback_and_chain().await.unwrap();
    // What is committed in the middle of a request survives the rollback; removed here so that the test DB stays clean.
    let mut left = 0;
    for (table, column) in [
        ("Email Flag Queue", "communication"),
        ("Comment", "name"),
        ("Communication", "name"),
        ("Email Account", "name"),
    ] {
        let sql = format!("DELETE FROM `tab{table}` WHERE `{column}` = ?");
        let key = if table == "Email Account" {
            "KT S38"
        } else {
            NAME
        };
        let done = karat_db::execute(&mut ctx.db, &sql, &[Value::from(key)]).await;
        left += done.unwrap();
    }
    ctx.db.commit_and_chain().await.unwrap();
    assert_eq!(left, 0, "some writes were committed before the 501");
}

#[tokio::test]
async fn undo_only_before_sending() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = new_ctx().await else {
        return;
    };
    let todo = json!({"doctype": "ToDo", "description": "S38"});
    let todo = insert(&mut ctx, todo).await.unwrap();
    let mut sent = Vec::new();
    for _ in 0..4 {
        let made = call(&mut ctx, MAKE, mail("ToDo", &todo, "tamu.s38@example.com")).await;
        sent.push(made.unwrap()["name"].as_str().unwrap().to_owned());
    }
    let undo = |name: &str| json!({"communication_name": name});
    // Already sent, past its time, and owned by someone else.
    let sql = "UPDATE `tabEmail Queue` SET `status` = 'Sending' WHERE `communication` = ?";
    exec(&mut ctx, sql, &[&sent[0]]).await;
    let sql = "UPDATE `tabCommunication` SET `creation` = `creation` - INTERVAL 1 MINUTE WHERE `name` = ?";
    exec(&mut ctx, sql, &[&sent[1]]).await;
    let sql = "UPDATE `tabCommunication` SET `owner` = ? WHERE `name` = ?";
    exec(&mut ctx, sql, &[LIMITED, &sent[2]]).await;
    let left = "SELECT COUNT(*) FROM `tabEmail Queue` WHERE `communication` = ?";
    for name in &sent[..3] {
        let err = call(&mut ctx, UNDO, undo(name)).await.unwrap_err();
        assert_eq!(err.exc, ExcType::ValidationError);
        assert_eq!(rows(&mut ctx, left, &[name]).await, [["1"]]);
    }
    let back = call(&mut ctx, UNDO, undo(&sent[3])).await.unwrap();
    assert_eq!(back["recipients"], "tamu.s38@example.com");
    assert_eq!(back["doc"], json!({"doctype": "ToDo", "name": todo}));
    assert_eq!(rows(&mut ctx, left, &[&sent[3]]).await, [["0"]]);
    let sql = "SELECT `name` FROM `tabCommunication` WHERE `name` = ?";
    assert!(rows(&mut ctx, sql, &[&sent[3]]).await.is_empty());
    ctx.db.rollback_and_chain().await.unwrap();
}

/// A Communication from the client: create, change, delete, and move follow the role; read follows its reference
/// document.
#[tokio::test]
async fn communication_follows_permission() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = new_ctx().await else {
        return;
    };
    let todo = json!({"doctype": "ToDo", "description": "S38"});
    let foreign = insert(&mut ctx, todo.clone()).await.unwrap();
    let comm = |reference: &str| {
        json!({
            "doctype": "Communication", "subject": "S38", "content": "isi", "communication_medium": "Phone",
            "reference_doctype": "ToDo", "reference_name": reference,
        })
    };
    let name = insert(&mut ctx, comm(&foreign)).await.unwrap();
    update(
        &mut ctx,
        "Communication",
        &name,
        json!({"subject": "S38 b"}),
    )
    .await
    .unwrap();

    login(&mut ctx, LIMITED);
    let own = insert(&mut ctx, todo).await.unwrap();
    let denied = |e: FrappeError| assert_eq!(e.exc, ExcType::PermissionError, "{e}");
    denied(insert(&mut ctx, comm(&own)).await.unwrap_err());
    denied(
        update(&mut ctx, "Communication", &name, json!({"subject": "x"}))
            .await
            .unwrap_err(),
    );
    let key = Value::from(name.as_str());
    let opts = DeleteOpts::default();
    denied(
        delete_doc(&mut ctx, "Communication", &key, &opts)
            .await
            .unwrap_err(),
    );
    let form = json!({"name": name, "reference_doctype": "ToDo", "reference_name": own});
    denied(call(&mut ctx, RELINK, form.clone()).await.unwrap_err());
    let inbox = [
        (
            "mark_as_closed_open",
            json!({"communication": name, "status": "Closed"}),
        ),
        ("mark_as_trash", json!({"communication": name})),
        (
            "mark_as_spam",
            json!({"communication": name, "sender": "spam.s38@example.com"}),
        ),
    ];
    for (method, form) in &inbox {
        let method = format!("frappe.email.inbox.{method}");
        denied(call(&mut ctx, &method, form.clone()).await.unwrap_err());
    }
    // Their own may be deleted (`if_owner`), not changed.
    let made = call(&mut ctx, MAKE, mail("ToDo", &own, "tamu.s38@example.com"))
        .await
        .unwrap();
    let made = made["name"].as_str().unwrap().to_owned();
    denied(
        update(&mut ctx, "Communication", &made, json!({"subject": "x"}))
            .await
            .unwrap_err(),
    );
    let key = Value::from(made.as_str());
    delete_doc(&mut ctx, "Communication", &key, &opts)
        .await
        .unwrap();

    login(&mut ctx, "Administrator");
    call(&mut ctx, RELINK, form).await.unwrap();
    let sql =
        "SELECT `reference_name`, `status`, `subject` FROM `tabCommunication` WHERE `name` = ?";
    assert_eq!(
        rows(&mut ctx, sql, &[&name]).await,
        [[own, "Linked".into(), "S38 b".into()]]
    );
    for (method, form) in inbox {
        let method = format!("frappe.email.inbox.{method}");
        call(&mut ctx, &method, form).await.unwrap();
    }
    let sql = "SELECT c.`status`, c.`email_status`, r.`is_spam` FROM `tabCommunication` c JOIN `tabEmail Rule` r \
               ON r.`name` = 'spam.s38@example.com' WHERE c.`name` = ?";
    assert_eq!(
        rows(&mut ctx, sql, &[&name]).await,
        [["Closed", "Spam", "1"]]
    );
    ctx.db.rollback_and_chain().await.unwrap();
}
