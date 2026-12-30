//! Email Queue against a private DB and an SMTP server in this process (M6 S12): no email is lost or duplicated when
//! two workers compete, the server rejects or disconnects, or the DB rejects a status write. A process that dies midway
//! is tested by `karat-cli/tests/m6s12_worker_kill.rs`.
//!
//! ```text
//! KARAT_TEST_SITES=$PWD/var/sites-karat_x cargo test -p karat-email --test m6s12_queue_db
//! ```

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::after_commit::{AfterCommit, Realtime};
use karat_core::email::{EmailSender, SendMail};
use karat_core::realtime::{PublishMode, RealtimeMsg};
use karat_core::{BoxFuture, Ctx, ExcType, FrappeResult, RequestHead, Site, SystemClock, Value};
use karat_doc::controller::Event;
use karat_doc::pyval::cstr;
use karat_email::queue::Sender;
use karat_http::Registry;
use karat_http::bridge::RealtimeSink;
use serde_json::{Map, Value as Json, json};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Notify;

const FLUSH: &str = "frappe.email.queue.flush";
const SEND_EMAILS: &str = "frappe.email.doctype.email_queue.email_queue.QueueBuilder.send_emails";
const RETRY: &str = "frappe.email.queue.retry_sending_emails";
const SEND_NOW: &str = "frappe.email.doctype.email_queue.email_queue.send_now";
const RETRY_SENDING: &str = "frappe.email.doctype.email_queue.email_queue.retry_sending";
const ACCOUNT: &str = "m6s12-akun";
const PASSWORD: &str = "Rahasia#S12";

/// `flush` takes all queue entries of the site, so the tests in this file take turns.
static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[derive(Clone, Default)]
struct Behaviour {
    /// Disconnect after this many emails have been accepted.
    close_after: Option<usize>,
    /// Go silent without disconnecting after this many emails; 0 = never greets.
    silent_after: Option<usize>,
    /// Announce the email that has arrived, then wait for permission before answering 250.
    hold: Option<Arc<(Notify, Notify)>>,
}

/// An SMTP server: records the recipient of every email answered with 250, rejects `refuse…` and every AUTH.
struct Server {
    port: u16,
    mails: Arc<Mutex<Vec<(String, String)>>>,
}

impl Server {
    async fn start(behaviour: Behaviour) -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let mails = Arc::new(Mutex::new(Vec::new()));
        let log = mails.clone();
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                tokio::spawn(session(stream, behaviour.clone(), log.clone()));
            }
        });
        Self { port, mails }
    }

    /// The number of emails per recipient.
    fn received(&self) -> BTreeMap<String, usize> {
        let mut out = BTreeMap::new();
        for (to, _) in self.mails.lock().unwrap().iter() {
            *out.entry(to.clone()).or_default() += 1;
        }
        out
    }
}

async fn session(
    stream: TcpStream,
    behaviour: Behaviour,
    log: Arc<Mutex<Vec<(String, String)>>>,
) -> Option<()> {
    let mut io = BufReader::new(stream);
    let mut accepted = 0;
    let mut to = String::new();
    if behaviour.silent_after != Some(0) {
        io.write_all(b"220 uji\r\n").await.ok()?;
    }
    loop {
        if behaviour.silent_after == Some(accepted) {
            std::future::pending::<()>().await;
        }
        let mut line = String::new();
        if io.read_line(&mut line).await.ok()? == 0 {
            return None;
        }
        let answer = match line.get(..4).unwrap_or_default() {
            "EHLO" => "250-uji\r\n250 AUTH PLAIN",
            "AUTH" => "535 ditolak",
            "RCPT" if line.contains("<refuse") => "550 ditolak",
            "RCPT" => {
                to = line[line.find('<')? + 1..line.find('>')?].to_owned();
                "250 ok"
            }
            "DATA" => {
                io.write_all(b"354 lanjut\r\n").await.ok()?;
                let mut data = String::new();
                while !data.ends_with("\r\n.\r\n") {
                    io.read_line(&mut data).await.ok()?;
                }
                if let Some(hold) = &behaviour.hold {
                    hold.0.notify_one();
                    hold.1.notified().await;
                }
                log.lock().unwrap().push((to.clone(), data));
                io.write_all(b"250 diterima\r\n").await.ok()?;
                accepted += 1;
                if behaviour.close_after == Some(accepted) {
                    return None;
                }
                continue;
            }
            _ => "250 ok",
        };
        io.write_all(format!("{answer}\r\n").as_bytes())
            .await
            .ok()?;
    }
}

fn registry() -> &'static Registry {
    static REGISTRY: OnceLock<Registry> = OnceLock::new();
    REGISTRY.get_or_init(|| {
        let mut controllers = karat_doc::controller::ControllerRegistry::builtin();
        karat_email::register_controllers(&mut controllers);
        let _ = karat_doc::controller::install(controllers);
        let mut reg = Registry::new();
        karat_email::register(&mut reg);
        reg
    })
}

async fn new_ctx(config: Json) -> Option<Ctx> {
    let Ok(dir) = std::env::var("KARAT_TEST_SITES") else {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
        return None;
    };
    let sites = karat_db::Sites::new(PathBuf::from(dir));
    let site = sites.get("karat.localhost").await.unwrap();
    let mut conf = site.config.clone();
    for (key, value) in config.as_object().unwrap() {
        conf.0.insert(key.clone(), value.clone());
    }
    let site = Arc::new(karat_db::with_config(&site, conf));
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
        sites: PathBuf::new(),
    }));
    Some(ctx)
}

async fn exec(ctx: &mut Ctx, sql: &str, params: &[Value]) {
    karat_db::execute(&mut ctx.db, sql, params).await.unwrap();
}

async fn rows(ctx: &mut Ctx, sql: &str) -> Vec<Vec<String>> {
    ctx.db.rollback_and_chain().await.unwrap();
    let rows = karat_db::sql(&mut ctx.db, sql, &[]).await.unwrap();
    rows.iter()
        .map(|r| r.values().map(cstr).collect())
        .collect()
}

/// Remove the test traces. A leftover default outgoing account changes the result of other tests in the same DB.
async fn clean(ctx: &mut Ctx) {
    ctx.db.rollback_and_chain().await.unwrap();
    for table in ["Email Queue", "Email Queue Recipient"] {
        exec(ctx, &format!("DELETE FROM `tab{table}`"), &[]).await;
    }
    for sql in [
        "DELETE FROM `tabEmail Account` WHERE `name` = 'm6s12-akun'",
        "DELETE FROM `tabNotification Log` WHERE `document_type` = 'Email Queue' OR `subject` = 'm6s12'",
        "DELETE FROM `tabError Log` WHERE `reference_doctype` = 'Email Queue' OR `method` LIKE '%Sent folder'",
        "DELETE FROM `tabDefaultValue` WHERE `defkey` = 'suspend_email_queue'",
        "DELETE FROM `tabEmail Template` WHERE `name` LIKE 'm6s12-%'",
        "DELETE FROM `tabCommunication` WHERE `name` LIKE 'm6s12-%'",
        "DELETE FROM `tabEmail Flag Queue` WHERE `communication` LIKE 'm6s12-%'",
        "DELETE FROM `tabEmail Unsubscribe` WHERE `name` LIKE 'm6s12-%'",
    ] {
        exec(ctx, sql, &[]).await;
    }
    ctx.db.commit_and_chain().await.unwrap();
}

/// [`clean`], then create an outgoing account to `port`.
async fn reset(ctx: &mut Ctx, port: u16) {
    registry();
    clean(ctx).await;
    let sql = "INSERT INTO `tabEmail Account` (`name`, `email_account_name`, `email_id`, `enable_outgoing`, \
               `default_outgoing`, `no_smtp_authentication`, `smtp_server`, `smtp_port`, `auth_method`) \
               VALUES (?, ?, 'm6s12@example.com', 1, 1, 1, '127.0.0.1', ?, 'Basic')";
    let params: [Value; 3] = [ACCOUNT.into(), ACCOUNT.into(), port.to_string().into()];
    exec(ctx, sql, &params).await;
    ctx.db.commit_and_chain().await.unwrap();
}

/// A `Not Sent` queue entry that is past its undo time.
async fn queue(ctx: &mut Ctx, name: &str, recipients: &[&str]) {
    let old = ctx.now().unwrap() - time::Duration::minutes(1);
    let message = format!(
        "From: m6s12@example.com\nTo: <!--recipient-->\nSubject: {name}\nMessage-Id: <{name}@example.com>\n\
         MIME-Version: 1.0\nContent-Type: text/plain; charset=\"utf-8\"\n\nisi\n"
    );
    let sql = "INSERT INTO `tabEmail Queue` (`name`, `creation`, `modified`, `owner`, `sender`, `status`, \
               `message`, `email_account`) VALUES (?, ?, ?, 'user_limited@example.com', 'm6s12@example.com', \
               'Not Sent', ?, ?)";
    let params = [
        name.into(),
        Value::Datetime(old),
        Value::Datetime(old),
        message.into(),
        ACCOUNT.into(),
    ];
    exec(ctx, sql, &params).await;
    for (idx, recipient) in recipients.iter().enumerate() {
        let sql = "INSERT INTO `tabEmail Queue Recipient` (`name`, `idx`, `recipient`, `status`, `parent`, \
                   `parentfield`, `parenttype`) VALUES (?, ?, ?, 'Not Sent', ?, 'recipients', 'Email Queue')";
        let params = [
            format!("{name}-{idx}").into(),
            Value::Int(idx as i64 + 1),
            (*recipient).into(),
            name.into(),
        ];
        exec(ctx, sql, &params).await;
    }
    ctx.db.commit_and_chain().await.unwrap();
}

async fn job(ctx: &mut Ctx, method: &str) -> FrappeResult<Option<Json>> {
    let handler = registry().get_job(method).unwrap().handler;
    let result = handler(ctx, Map::new()).await;
    ctx.db.commit_and_chain().await.unwrap();
    result
}

async fn call(ctx: &mut Ctx, method: &str, form: Json) -> FrappeResult<Option<Json>> {
    let spec = registry().get(method).unwrap().clone();
    let args = spec.bind(form.as_object().unwrap()).unwrap();
    let result = (spec.handler)(ctx, args).await;
    ctx.db.commit_and_chain().await.unwrap();
    result
}

/// `[status, retry]` of one queue entry.
async fn state(ctx: &mut Ctx, name: &str) -> (String, String) {
    let sql = format!("SELECT `status`, `retry` FROM `tabEmail Queue` WHERE `name` = '{name}'");
    let mut row = rows(ctx, &sql).await.remove(0);
    let retry = row.remove(1);
    (row.remove(0), retry)
}

async fn recipient_states(ctx: &mut Ctx, name: &str) -> Vec<String> {
    let sql = format!(
        "SELECT `status` FROM `tabEmail Queue Recipient` WHERE `parent` = '{name}' ORDER BY `idx`"
    );
    rows(ctx, &sql).await.into_iter().flatten().collect()
}

fn is(state: &(String, String), status: &str, retry: &str) -> bool {
    state.0 == status && state.1 == retry
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_workers_do_not_send_twice() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = new_ctx(json!({})).await else {
        return;
    };
    let server = Server::start(Behaviour::default()).await;
    reset(&mut ctx, server.port).await;
    for i in 0..8 {
        let (a, b) = (format!("a{i}@example.com"), format!("b{i}@example.com"));
        queue(&mut ctx, &format!("m6s12-balap-{i}"), &[&a, &b]).await;
    }
    let mut workers = tokio::task::JoinSet::new();
    for _ in 0..3 {
        workers.spawn(async {
            let mut ctx = new_ctx(json!({})).await.unwrap();
            job(&mut ctx, FLUSH).await.unwrap();
        });
    }
    while let Some(done) = workers.join_next().await {
        done.unwrap();
    }
    let received = server.received();
    assert_eq!(received.len(), 16, "{received:?}");
    assert!(received.values().all(|n| *n == 1), "{received:?}");
    let sql = "SELECT DISTINCT q.`status`, r.`status` AS `recipient` FROM `tabEmail Queue` q JOIN `tabEmail Queue Recipient` r \
               ON r.`parent` = q.`name`";
    assert_eq!(rows(&mut ctx, sql).await, [["Sent", "Sent"]]);
    clean(&mut ctx).await;
}

/// A rejected recipient does not stop the others and does not cause the others to be sent to again.
#[tokio::test]
async fn recipient_rejected_until_retry_limit() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = new_ctx(json!({})).await else {
        return;
    };
    let server = Server::start(Behaviour::default()).await;
    reset(&mut ctx, server.port).await;
    let name = "m6s12-tolak";
    let to = ["satu@example.com", "refuse@example.com", "tiga@example.com"];
    queue(&mut ctx, name, &to).await;
    for (status, retry) in [
        ("Partially Sent", "1"),
        ("Partially Sent", "2"),
        ("Partially Sent", "3"),
        ("Error", "3"),
        ("Error", "3"),
    ] {
        job(&mut ctx, FLUSH).await.unwrap();
        let state = state(&mut ctx, name).await;
        assert!(is(&state, status, retry), "{state:?}");
        assert_eq!(
            recipient_states(&mut ctx, name).await,
            ["Sent", "Not Sent", "Sent"]
        );
    }
    let received = server.received();
    assert_eq!(received.len(), 2, "{received:?}");
    assert!(received.values().all(|n| *n == 1), "{received:?}");
    let sql = "SELECT `for_user`, `subject` FROM `tabNotification Log` WHERE `document_type` = 'Email Queue'";
    assert_eq!(
        rows(&mut ctx, sql).await,
        [[
            "user_limited@example.com",
            "Failed to send email with subject: m6s12-tolak"
        ]]
    );
    let sql = "SELECT `error` FROM `tabEmail Queue`";
    let error = rows(&mut ctx, sql).await.remove(0).remove(0);
    assert!(error.contains("SMTPRecipientsRefused") && error.contains("refuse@example.com"));

    call(&mut ctx, RETRY_SENDING, json!({"queues": [name]}))
        .await
        .unwrap();
    assert!(is(&state(&mut ctx, name).await, "Not Sent", "3"));
    let err = call(&mut ctx, SEND_NOW, json!({"name": name})).await;
    assert_eq!(err.unwrap_err().exc, ExcType::SMTPRecipientsRefused);
    assert!(is(&state(&mut ctx, name).await, "Error", "3"));
    clean(&mut ctx).await;
}

/// A recipient holding two addresses is rejected when its SMTP command is written; the other recipients still get the
/// email, once each.
#[tokio::test]
async fn recipient_with_two_addresses() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = new_ctx(json!({})).await else {
        return;
    };
    let server = Server::start(Behaviour::default()).await;
    reset(&mut ctx, server.port).await;
    let name = "m6s12-dua-alamat";
    let to = [
        "satu@example.com",
        "dua@example.com, tiga@example.com",
        "empat@example.com",
    ];
    queue(&mut ctx, name, &to).await;
    for retry in ["1", "2"] {
        job(&mut ctx, FLUSH).await.unwrap();
        let state = state(&mut ctx, name).await;
        assert!(is(&state, "Partially Sent", retry), "{state:?}");
        assert_eq!(
            recipient_states(&mut ctx, name).await,
            ["Sent", "Not Sent", "Sent"]
        );
    }
    let once = |to: &str| (to.to_owned(), 1);
    assert_eq!(
        server.received(),
        BTreeMap::from([once("satu@example.com"), once("empat@example.com")])
    );
    let error = rows(&mut ctx, "SELECT `error` FROM `tabEmail Queue`").await;
    assert!(error[0][0].contains("SMTPRecipientsRefused"), "{error:?}");
    clean(&mut ctx).await;
}

/// The server disconnects after accepting the first email: only the second recipient is retried.
#[tokio::test]
async fn connection_lost_between_two_recipients() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = new_ctx(json!({})).await else {
        return;
    };
    let server = Server::start(Behaviour {
        close_after: Some(1),
        ..Behaviour::default()
    })
    .await;
    reset(&mut ctx, server.port).await;
    let name = "m6s12-putus";
    // The broken session is noticed at the next recipient, so the session is reopened without an error.
    queue(&mut ctx, name, &["satu@example.com", "dua@example.com"]).await;
    job(&mut ctx, FLUSH).await.unwrap();
    assert!(is(&state(&mut ctx, name).await, "Sent", "0"));
    let received = server.received();
    assert_eq!(received.len(), 2, "{received:?}");
    assert!(received.values().all(|n| *n == 1), "{received:?}");
    clean(&mut ctx).await;
}

/// During SMTP no queue row is locked and the claim is already visible to other processes.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn no_transaction_during_smtp() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = new_ctx(json!({})).await else {
        return;
    };
    let hold = Arc::new((Notify::new(), Notify::new()));
    let server = Server::start(Behaviour {
        hold: Some(hold.clone()),
        ..Behaviour::default()
    })
    .await;
    reset(&mut ctx, server.port).await;
    let name = "m6s12-tahan";
    queue(&mut ctx, name, &["satu@example.com"]).await;
    let worker = tokio::spawn(async {
        let mut ctx = new_ctx(json!({})).await.unwrap();
        job(&mut ctx, FLUSH).await.unwrap();
    });
    hold.0.notified().await;
    assert!(is(&state(&mut ctx, name).await, "Sending", "0"));
    for sql in [
        "SELECT `name` FROM `tabEmail Queue` FOR UPDATE NOWAIT",
        "SELECT `name` FROM `tabEmail Queue Recipient` FOR UPDATE NOWAIT",
        "SELECT `name` FROM `tabEmail Account` FOR UPDATE NOWAIT",
    ] {
        assert_eq!(rows(&mut ctx, sql).await.len(), 1, "{sql}");
    }
    // One that is being sent cannot be taken again, not even with `force_send`.
    let form = json!({"name": name, "force_send": 1});
    call(&mut ctx, SEND_NOW, form).await.unwrap();
    hold.1.notify_one();
    worker.await.unwrap();
    assert!(is(&state(&mut ctx, name).await, "Sent", "0"));
    assert_eq!(server.received().values().sum::<usize>(), 1);
    clean(&mut ctx).await;
}

/// The DB rejects the `Sent` write after the server accepted the email: the recipient is still recorded and is not sent
/// to again.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn status_that_failed_to_save_is_rewritten() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = new_ctx(json!({})).await else {
        return;
    };
    let hold = Arc::new((Notify::new(), Notify::new()));
    let server = Server::start(Behaviour {
        hold: Some(hold.clone()),
        ..Behaviour::default()
    })
    .await;
    reset(&mut ctx, server.port).await;
    let name = "m6s12-kunci";
    queue(&mut ctx, name, &["satu@example.com", "dua@example.com"]).await;
    let worker = tokio::spawn(async {
        let mut ctx = new_ctx(json!({})).await.unwrap();
        // Each transaction may use a different pool connection, so the limit is set on all connections that will be
        // used.
        let mut pool = Vec::new();
        for _ in 0..3 {
            let mut conn = ctx.db.pool().acquire().await.unwrap();
            let sql = "SET SESSION innodb_lock_wait_timeout = 1";
            karat_db::execute_conn(&mut conn, sql, &[]).await.unwrap();
            pool.push(conn);
        }
        drop(pool);
        job(&mut ctx, FLUSH).await.unwrap();
    });
    hold.0.notified().await;
    ctx.db.rollback_and_chain().await.unwrap();
    let sql = "SELECT `name` FROM `tabEmail Queue Recipient` WHERE `recipient` = 'satu@example.com' FOR UPDATE";
    karat_db::sql(&mut ctx.db, sql, &[]).await.unwrap();
    hold.1.notify_one();
    tokio::time::sleep(Duration::from_millis(1500)).await;
    ctx.db.rollback_and_chain().await.unwrap();
    worker.await.unwrap();
    assert!(is(&state(&mut ctx, name).await, "Partially Sent", "1"));
    assert_eq!(recipient_states(&mut ctx, name).await, ["Sent", "Not Sent"]);
    hold.1.notify_one();
    job(&mut ctx, FLUSH).await.unwrap();
    assert!(is(&state(&mut ctx, name).await, "Sent", "1"));
    let received = server.received();
    assert_eq!(received.len(), 2, "{received:?}");
    assert!(received.values().all(|n| *n == 1), "{received:?}");
    clean(&mut ctx).await;
}

/// `retry_sending_emails` only takes queue entries that their worker abandoned more than 15 minutes ago.
#[tokio::test]
async fn queue_abandoned_by_worker() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = new_ctx(json!({})).await else {
        return;
    };
    reset(&mut ctx, 9).await;
    let cases = [
        ("m6s12-baru", 14, 0, false, "Sending", "0"),
        ("m6s12-lama", 16, 0, false, "Not Sent", "1"),
        ("m6s12-sebagian", 16, 1, true, "Partially Sent", "2"),
        ("m6s12-habis", 16, 3, true, "Error", "3"),
    ];
    for (name, minutes, retry, sent, _, _) in cases {
        queue(&mut ctx, name, &["satu@example.com", "dua@example.com"]).await;
        let modified = Value::Datetime(ctx.now().unwrap() - time::Duration::minutes(minutes));
        let sql = "UPDATE `tabEmail Queue` SET `status` = 'Sending', `retry` = ?, `modified` = ? WHERE `name` = ?";
        exec(&mut ctx, sql, &[Value::Int(retry), modified, name.into()]).await;
        if sent {
            let sql = "UPDATE `tabEmail Queue Recipient` SET `status` = 'Sent' WHERE `name` = ?";
            exec(&mut ctx, sql, &[format!("{name}-0").into()]).await;
        }
    }
    ctx.db.commit_and_chain().await.unwrap();
    job(&mut ctx, RETRY).await.unwrap();
    for (name, _, _, _, status, retry) in cases {
        let state = state(&mut ctx, name).await;
        assert!(is(&state, status, retry), "{name}: {state:?}");
    }
    clean(&mut ctx).await;
}

/// One broken queue entry does not stop the other entries in the same job.
#[tokio::test]
async fn missing_attachment_becomes_error_of_its_row() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = new_ctx(json!({})).await else {
        return;
    };
    let server = Server::start(Behaviour::default()).await;
    reset(&mut ctx, server.port).await;
    queue(&mut ctx, "m6s12-hilang", &["satu@example.com"]).await;
    queue(&mut ctx, "m6s12-utuh", &["dua@example.com"]).await;
    let sql = "UPDATE `tabEmail Queue` SET `attachments` = ? WHERE `name` = 'm6s12-hilang'";
    exec(&mut ctx, sql, &[r#"[{"fid": "m6s12-tidak-ada"}]"#.into()]).await;
    ctx.db.commit_and_chain().await.unwrap();
    job(&mut ctx, FLUSH).await.unwrap();
    assert!(is(&state(&mut ctx, "m6s12-hilang").await, "Not Sent", "1"));
    assert!(is(&state(&mut ctx, "m6s12-utuh").await, "Sent", "0"));
    assert_eq!(server.received().len(), 1);
    let sql =
        "SELECT `reference_name` FROM `tabError Log` WHERE `reference_doctype` = 'Email Queue'";
    assert_eq!(rows(&mut ctx, sql).await, [["m6s12-hilang"]]);
    clean(&mut ctx).await;
}

/// The attachment content of one queue entry is read at once, so its total is limited. Over the limit: an error on the
/// row, no email.
#[tokio::test]
async fn oversized_attachment_becomes_error_of_its_row() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = new_ctx(json!({})).await else {
        return;
    };
    let sites = std::env::temp_dir().join(format!("karat-m6s12-{}", std::process::id()));
    let folder = sites.join("karat.localhost/private/files");
    std::fs::create_dir_all(&folder).unwrap();
    let big = std::fs::File::create(folder.join("m6s12-besar.bin")).unwrap();
    big.set_len(24 * 1024 * 1024).unwrap();
    ctx.ext.insert(Arc::new(karat_http::ServerPaths {
        apps: karat_http::layered_apps(PathBuf::from("/tidak/ada"), Vec::new()),
        assets: PathBuf::new().into(),
        sites: sites.clone(),
    }));
    let server = Server::start(Behaviour::default()).await;
    reset(&mut ctx, server.port).await;
    let sql = "INSERT INTO `tabFile` (`name`, `file_name`, `file_url`, `is_private`) \
               VALUES ('m6s12-besar', 'm6s12-besar.bin', '/private/files/m6s12-besar.bin', 1)";
    exec(&mut ctx, sql, &[]).await;
    queue(&mut ctx, "m6s12-besar", &["satu@example.com"]).await;
    let sql = "UPDATE `tabEmail Queue` SET `attachments` = ? WHERE `name` = 'm6s12-besar'";
    let attachments = json!(vec![json!({"fid": "m6s12-besar"}); 5]).to_string();
    exec(&mut ctx, sql, &[attachments.as_str().into()]).await;
    ctx.db.commit_and_chain().await.unwrap();
    job(&mut ctx, FLUSH).await.unwrap();
    let state = state(&mut ctx, "m6s12-besar").await;
    exec(
        &mut ctx,
        "DELETE FROM `tabFile` WHERE `name` = 'm6s12-besar'",
        &[],
    )
    .await;
    ctx.db.commit_and_chain().await.unwrap();
    std::fs::remove_dir_all(&sites).unwrap();
    assert!(is(&state, "Not Sent", "1"), "{state:?}");
    assert!(server.received().is_empty());
    clean(&mut ctx).await;
}

/// General outage: `flush` stops after 11 failures, the rest do not lose an attempt.
#[tokio::test]
async fn flush_stops_when_most_fail() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = new_ctx(json!({})).await else {
        return;
    };
    let closed = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let port = closed.local_addr().unwrap().port();
    drop(closed);
    reset(&mut ctx, port).await;
    for i in 0..20 {
        queue(&mut ctx, &format!("m6s12-gagal-{i}"), &["satu@example.com"]).await;
    }
    let err = job(&mut ctx, FLUSH).await.unwrap_err();
    assert!(err.message.contains("aborted"), "{err:?}");
    let sql = "SELECT `retry`, COUNT(*) FROM `tabEmail Queue` GROUP BY `retry` ORDER BY `retry`";
    assert_eq!(rows(&mut ctx, sql).await, [["0", "9"], ["1", "11"]]);
    clean(&mut ctx).await;
}

/// A silent server: the job cuts the SMTP dialog off before its own time limit. The entry being sent gets a status, an
/// attempt, and an error; the next entries are not taken.
#[tokio::test]
async fn silent_server_until_timeout() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = new_ctx(json!({})).await else {
        return;
    };
    let limit = Duration::from_secs(3);
    // The writes after the cut get the time that a real job keeps for them (`queue_send.rs:Deadline::reserve`). A limit
    // of 3 seconds keeps only 0.3 s, which a busy disk can use up.
    let end = limit + Duration::from_secs(20);
    let first_error = "SELECT `error` FROM `tabEmail Queue` WHERE `retry` = 1";
    let expected = "Task exceeded maximum timeout value (3 seconds)";

    let server = Server::start(Behaviour {
        silent_after: Some(0),
        ..Behaviour::default()
    })
    .await;
    reset(&mut ctx, server.port).await;
    for i in 0..3 {
        queue(&mut ctx, &format!("m6s12-diam-{i}"), &["satu@example.com"]).await;
    }
    let flush = karat_email::queue::flush(&mut ctx, Some(limit));
    let result = tokio::time::timeout(end, flush).await;
    assert_eq!(result.expect("the dialog was not cut off"), Ok(()));
    let sql = "SELECT `status`, `retry`, COUNT(*) FROM `tabEmail Queue` GROUP BY `status`, `retry` ORDER BY `retry`";
    assert_eq!(
        rows(&mut ctx, sql).await,
        [["Not Sent", "0", "2"], ["Not Sent", "1", "1"]]
    );
    let error = rows(&mut ctx, first_error).await.remove(0).remove(0);
    assert!(error.contains(expected), "{error}");

    let server = Server::start(Behaviour {
        silent_after: Some(1),
        ..Behaviour::default()
    })
    .await;
    reset(&mut ctx, server.port).await;
    let name = "m6s12-diam";
    queue(&mut ctx, name, &["satu@example.com", "dua@example.com"]).await;
    let flush = karat_email::queue::flush(&mut ctx, Some(limit));
    let result = tokio::time::timeout(end, flush).await;
    assert_eq!(result.expect("the dialog was not cut off"), Ok(()));
    assert!(is(&state(&mut ctx, name).await, "Partially Sent", "1"));
    assert_eq!(recipient_states(&mut ctx, name).await, ["Sent", "Not Sent"]);
    let error = rows(&mut ctx, first_error).await.remove(0).remove(0);
    assert!(error.contains(expected), "{error}");
    let once = BTreeMap::from([("satu@example.com".to_owned(), 1)]);
    assert_eq!(server.received(), once);
    clean(&mut ctx).await;
}

/// `mute_emails` and `suspend_email_queue` hold the queue; only `force_send` gets past them.
#[tokio::test]
async fn held_queue() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = new_ctx(json!({"mute_emails": 1})).await else {
        return;
    };
    let server = Server::start(Behaviour::default()).await;
    reset(&mut ctx, server.port).await;
    let name = "m6s12-bisu";
    queue(&mut ctx, name, &["satu@example.com"]).await;
    job(&mut ctx, FLUSH).await.unwrap();
    call(&mut ctx, SEND_NOW, json!({"name": name}))
        .await
        .unwrap();
    assert!(is(&state(&mut ctx, name).await, "Not Sent", "0"));
    call(&mut ctx, SEND_NOW, json!({"name": name, "force_send": 1}))
        .await
        .unwrap();
    assert!(is(&state(&mut ctx, name).await, "Sent", "0"));
    assert_eq!(server.received().len(), 1);

    // `cint`: the texts `"0"` and `"False"` do not mute.
    for value in ["0", "False"] {
        let mut ctx = new_ctx(json!({"mute_emails": value})).await.unwrap();
        reset(&mut ctx, server.port).await;
        queue(&mut ctx, name, &["satu@example.com"]).await;
        job(&mut ctx, FLUSH).await.unwrap();
        assert!(is(&state(&mut ctx, name).await, "Sent", "0"), "{value}");
    }
    clean(&mut ctx).await;
}

/// The account password never gets into the Email Queue or the Error Log, also when the server rejects it.
#[tokio::test]
async fn password_is_not_logged() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = new_ctx(json!({
        "mail_server": "127.0.0.1", "mail_login": "m6s12@example.com", "mail_password": PASSWORD,
    }))
    .await
    else {
        return;
    };
    let server = Server::start(Behaviour::default()).await;
    reset(&mut ctx, server.port).await;
    ctx.site = {
        let mut conf = ctx.site.config.clone();
        conf.0.insert("mail_port".into(), server.port.into());
        Arc::new(karat_db::with_config(&ctx.site, conf))
    };
    let name = "m6s12-sandi";
    queue(&mut ctx, name, &["satu@example.com"]).await;
    // An account from site_config: its row does not point to an Email Account.
    for sql in [
        "UPDATE `tabEmail Queue` SET `email_account` = NULL",
        "DELETE FROM `tabEmail Account` WHERE `name` = 'm6s12-akun'",
    ] {
        exec(&mut ctx, sql, &[]).await;
    }
    ctx.db.commit_and_chain().await.unwrap();
    job(&mut ctx, FLUSH).await.unwrap();
    assert!(is(&state(&mut ctx, name).await, "Not Sent", "1"));
    let mut texts = rows(&mut ctx, "SELECT `error` FROM `tabEmail Queue`").await;
    let sql = "SELECT CONCAT_WS(' ', `error`, `metadata`, `method`) FROM `tabError Log` \
               WHERE `reference_doctype` = 'Email Queue'";
    texts.extend(rows(&mut ctx, sql).await);
    assert_eq!(texts.len(), 2, "{texts:?}");
    let messages: Vec<String> = ctx
        .message_log
        .iter()
        .map(|m| m.message.to_string())
        .collect();
    texts.push(messages);
    let encoded = "AG02czEyQGV4YW1wbGUuY29tAFJhaGFzaWEjUzEy";
    for text in texts.iter().flatten() {
        assert!(
            !text.contains(PASSWORD) && !text.contains(encoded),
            "{text}"
        );
    }
    assert!(texts[0][0].contains("535"), "{texts:?}");
    clean(&mut ctx).await;
}

/// An account that copies emails to the Sent folder through IMAP (S-DOC-25): the email is still sent, its copy is
/// logged as missing.
#[tokio::test]
async fn sent_folder_copy_is_recorded() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = new_ctx(json!({})).await else {
        return;
    };
    let server = Server::start(Behaviour::default()).await;
    reset(&mut ctx, server.port).await;
    let sql = "UPDATE `tabEmail Account` SET `enable_incoming` = 1, `use_imap` = 1, \
               `append_emails_to_sent_folder` = 1 WHERE `name` = 'm6s12-akun'";
    exec(&mut ctx, sql, &[]).await;
    ctx.db.commit_and_chain().await.unwrap();
    let name = "m6s12-salinan";
    queue(&mut ctx, name, &["satu@example.com"]).await;
    job(&mut ctx, FLUSH).await.unwrap();
    assert!(is(&state(&mut ctx, name).await, "Sent", "0"));
    assert_eq!(server.received().len(), 1);
    let sql = "SELECT COUNT(*) FROM `tabError Log` WHERE `method` = 'Unable to add to Sent folder'";
    assert_eq!(rows(&mut ctx, sql).await, [["1"]]);
    clean(&mut ctx).await;
}

/// Email Template syntax (DEV-99): 417 on save only if Jinja2 rejects it too, and a general message when a broken
/// template that is already stored is used for sending. Neither leaves a queue entry behind.
#[tokio::test]
async fn email_template_with_syntax_error() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = new_ctx(json!({})).await else {
        return;
    };
    reset(&mut ctx, 1).await;
    let rejected = "baris satu\n{% if x %}tanpa penutup";
    // `{% print %}` is valid in Jinja2 and unknown to minijinja.
    let unsupported = "{% print x %}";
    for (subject, response, exc, message) in [
        (
            "Halo",
            rejected,
            ExcType::ValidationError,
            "Syntax error in template as line 2: ",
        ),
        (
            rejected,
            "isi",
            ExcType::ValidationError,
            "Syntax error in template as line 2: ",
        ),
        (
            "Halo",
            unsupported,
            ExcType::NotImplementedError,
            "Karat M1: Email Template Jinja syntax, line 1: ",
        ),
    ] {
        let doc = json!({
            "doctype": "Email Template",
            "name": "m6s12-templat",
            "subject": subject,
            "response": response,
        });
        let doc = doc.as_object().unwrap().clone();
        let mut st = karat_doc::DocState::from_dict(&mut ctx, doc).await.unwrap();
        let err = karat_doc::lifecycle::insert(&mut ctx, &mut st)
            .await
            .unwrap_err();
        assert_eq!(err.exc, exc, "{subject:?} {response:?}: {}", err.message);
        assert!(err.message.starts_with(message), "{}", err.message);
        ctx.db.rollback_and_chain().await.unwrap();
        ctx.clear_messages();
    }

    let sql =
        "INSERT INTO `tabEmail Template` (`name`, `subject`, `response`) VALUES (?, 'Halo', ?)";
    for (name, source) in [("m6s12-rusak", rejected), ("m6s12-asing", unsupported)] {
        exec(&mut ctx, sql, &[name.into(), source.into()]).await;
    }
    ctx.db.commit_and_chain().await.unwrap();
    let mail = |name: &str| SendMail {
        recipients: vec!["satu@example.com".into()],
        email_template: Some(name.into()),
        ..SendMail::default()
    };
    let err = Sender
        .sendmail(&mut ctx, mail("m6s12-rusak"))
        .await
        .unwrap_err();
    assert_eq!(err.exc, ExcType::ValidationError);
    let shown = &ctx.message_log;
    assert_eq!(shown.len(), 1, "{shown:?}");
    assert_eq!(shown[0].title, "Jinja Template Error");
    let text = "There was an error while rendering this template.";
    assert_eq!(shown[0].message, text);
    let err = Sender
        .sendmail(&mut ctx, mail("m6s12-asing"))
        .await
        .unwrap_err();
    assert_eq!(err.exc, ExcType::NotImplementedError);
    let sql = "SELECT `name` FROM `tabEmail Queue`";
    assert!(rows(&mut ctx, sql).await.is_empty());
    clean(&mut ctx).await;
}

/// An Email Template and a `message` with `raw_html` are rendered by the print engine (K-M6-101): the result is like
/// Jinja2, and forms outside its list are rejected before they enter the queue, in any language. minijinja's own
/// `title()` leaves `3abc` alone.
#[tokio::test]
async fn user_written_text_rendered_by_print_engine() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = new_ctx(json!({})).await else {
        return;
    };
    reset(&mut ctx, 1).await;
    ctx.lang = "id".into();
    let served = "<p>{{ '3abc'.title() }} {{ subject }} {{ _('Print') }}</p>";
    let outside = "<p>{{ 'a b'.splitlines() }}</p>";
    let sql =
        "INSERT INTO `tabEmail Template` (`name`, `subject`, `response`) VALUES (?, 'Halo', ?)";
    for (name, source) in [("m6s12-dilayani", served), ("m6s12-ditolak", outside)] {
        exec(&mut ctx, sql, &[name.into(), source.into()]).await;
    }
    ctx.db.commit_and_chain().await.unwrap();
    let mail = SendMail {
        recipients: vec!["satu@example.com".into()],
        subject: "Budi".into(),
        ..SendMail::default()
    };
    let raw = |source: &str| SendMail {
        message: Some(source.into()),
        raw_html: true,
        ..mail.clone()
    };
    let template = |name: &str| SendMail {
        email_template: Some(name.into()),
        args: json!({ "subject": "Budi" }).as_object().unwrap().clone(),
        ..mail.clone()
    };
    // `response_html` may be left empty.
    let sql = "INSERT INTO `tabEmail Template` (`name`, `subject`, `response`, `use_html`) \
               VALUES ('m6s12-kosong', 'Halo', 'tidak dipakai', 1)";
    exec(&mut ctx, sql, &[]).await;
    ctx.db.commit_and_chain().await.unwrap();
    for (mail, wanted) in [
        (raw(served), "3Abc Budi Print"),
        (template("m6s12-dilayani"), "3Abc Budi Print"),
        (template("m6s12-kosong"), "No Message"),
    ] {
        let queue = Sender.sendmail(&mut ctx, mail).await.unwrap().unwrap();
        ctx.db.commit_and_chain().await.unwrap();
        let sql = format!("SELECT `message` FROM `tabEmail Queue` WHERE `name` = '{queue}'");
        let message = rows(&mut ctx, &sql).await.remove(0).remove(0);
        assert!(message.contains(wanted), "{message}");
    }
    for mail in [raw(outside), template("m6s12-ditolak")] {
        let err = Sender.sendmail(&mut ctx, mail).await.unwrap_err();
        assert_eq!(err.exc, ExcType::NotImplementedError);
        assert!(err.message.ends_with("splitlines"), "{}", err.message);
    }
    let sql = "SELECT COUNT(*) FROM `tabEmail Queue`";
    assert_eq!(rows(&mut ctx, sql).await, [["3"]]);
    clean(&mut ctx).await;
}

/// `set_thread_headers`: `References` contains the Message-Id of the received Communication; a sent Communication does
/// not add a header.
#[tokio::test]
async fn references_from_received_communication() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = new_ctx(json!({})).await else {
        return;
    };
    reset(&mut ctx, 1).await;
    for (direction, references) in [
        ("Received", Some("<asal-Received@luar.example>")),
        ("Sent", None),
    ] {
        let sql = "INSERT INTO `tabCommunication` (`name`, `subject`, `sent_or_received`, `message_id`) \
                   VALUES (?, 'm6s12', ?, ?)";
        let name = format!("m6s12-{direction}");
        // `strip("<> \t\n")`: brackets that are already stored are not doubled.
        let message_id = format!(" <asal-{direction}@luar.example>\n");
        let params: [Value; 3] = [name.as_str().into(), direction.into(), message_id.into()];
        exec(&mut ctx, sql, &params).await;
        let mail = SendMail {
            recipients: vec!["satu@example.com".into()],
            subject: "Balasan".into(),
            message: Some("isi".into()),
            communication: Some(name.clone()),
            ..SendMail::default()
        };
        let queue = Sender.sendmail(&mut ctx, mail).await.unwrap().unwrap();
        ctx.db.commit_and_chain().await.unwrap();
        let sql = format!(
            "SELECT `message`, `communication` FROM `tabEmail Queue` WHERE `name` = '{queue}'"
        );
        let row = rows(&mut ctx, &sql).await.remove(0);
        assert_eq!(row[1], name);
        let header = karat_email::mime::header(&row[0], "References");
        assert_eq!(header.as_deref(), references, "{direction}");
        assert_eq!(karat_email::mime::header(&row[0], "In-Reply-To"), None);
    }
    clean(&mut ctx).await;
}

/// Notification Log content that cannot be rendered yet (S-DESK-09) rejects its whole insert, and nothing has been
/// committed by then.
#[tokio::test]
async fn rejected_notification_log_leaves_no_trace() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = new_ctx(json!({})).await else {
        return;
    };
    let _ = karat_core::email::install(Arc::new(Sender));
    reset(&mut ctx, 1).await;
    let mut other = new_ctx(json!({})).await.unwrap();
    let count = "SELECT (SELECT COUNT(*) FROM `tabNotification Log` WHERE `subject` = 'm6s12') AS `log`, \
                 (SELECT COUNT(*) FROM `tabEmail Queue`) AS `queue`";
    for (content, accepted) in [("| a |\n| - |\n| b |", false), ("isi", true)] {
        let doc = json!({
            "type": "Assignment", "subject": "m6s12", "email_content": content, "from_user": "Administrator",
        });
        let users = ["user_limited@example.com".to_owned()];
        let result = karat_doc::notification_log::make_notification_logs(
            &mut ctx,
            doc.as_object().unwrap(),
            &users,
        )
        .await;
        match result {
            Ok(()) => assert!(accepted),
            Err(e) => {
                assert!(!accepted, "{e}");
                assert_eq!(e.exc, ExcType::NotImplementedError, "{e}");
            }
        }
        assert_eq!(rows(&mut other, count).await, [["0", "0"]], "{content}");
        if accepted {
            ctx.db.commit_and_chain().await.unwrap();
            assert_eq!(rows(&mut other, count).await, [["1", "1"]]);
        } else {
            ctx.db.rollback_and_chain().await.unwrap();
        }
    }
    clean(&mut ctx).await;
}

/// A `now` email is only sent after the transaction that created it is committed; a rollback leaves no queue entry or
/// email.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn sendmail_waits_for_commit() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = new_ctx(json!({})).await else {
        return;
    };
    let server = Server::start(Behaviour::default()).await;
    reset(&mut ctx, server.port).await;
    let mail = || SendMail {
        recipients: vec!["satu@example.com".into()],
        subject: "Halo".into(),
        message: Some("isi".into()),
        now: true,
        ..SendMail::default()
    };
    Sender.sendmail(&mut ctx, mail()).await.unwrap().unwrap();
    ctx.db.rollback_and_chain().await.unwrap();
    karat_jobs::testing::drain(&mut ctx).await.unwrap();
    let sql = "SELECT `name` FROM `tabEmail Queue`";
    assert!(rows(&mut ctx, sql).await.is_empty());

    let name = Sender.sendmail(&mut ctx, mail()).await.unwrap().unwrap();
    assert_eq!(server.received().len(), 0, "not committed yet");
    ctx.db.commit_and_chain().await.unwrap();
    for _ in 0..2 {
        karat_jobs::testing::drain(&mut ctx).await.unwrap();
        assert!(is(&state(&mut ctx, &name).await, "Sent", "0"));
        let once = BTreeMap::from([("satu@example.com".to_owned(), 1)]);
        assert_eq!(server.received(), once);
    }
    clean(&mut ctx).await;
}

/// Published events go through the `after_commit` queue, like the production sink.
struct Events;

impl RealtimeSink for Events {
    fn publish<'a>(
        &'a self,
        ctx: &'a mut Ctx,
        msg: RealtimeMsg,
        mode: PublishMode,
    ) -> BoxFuture<'a, ()> {
        assert_eq!(mode, PublishMode::AfterCommit);
        ctx.db.after_commit(AfterCommit::Realtime(Realtime {
            event: msg.event.unwrap_or_default(),
            message: msg.message.unwrap_or_default(),
            room: msg.room,
            user: msg.user,
            doctype: msg.doctype,
            docname: msg.docname,
        }));
        Box::pin(async {})
    }

    fn emit<'a>(&'a self, _: &'a Site, _: Realtime) -> BoxFuture<'a, ()> {
        Box::pin(async {})
    }
}

/// `Communication.set_delivery_status`: a status change is announced to the timeline of its reference document and to
/// the list.
#[tokio::test]
async fn send_status_is_published() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = new_ctx(json!({})).await else {
        return;
    };
    ctx.ext.insert::<Arc<dyn RealtimeSink>>(Arc::new(Events));
    let server = Server::start(Behaviour::default()).await;
    let name = "m6s12-status";
    for (direction, statuses) in [("Sent", vec!["Sending", "Sent"]), ("Received", vec![])] {
        reset(&mut ctx, server.port).await;
        let sql = "INSERT INTO `tabCommunication` (`name`, `subject`, `sent_or_received`, `reference_doctype`, \
                   `reference_name`) VALUES (?, 'm6s12', ?, 'User', 'Administrator')";
        exec(&mut ctx, sql, &[name.into(), direction.into()]).await;
        queue(&mut ctx, name, &["satu@example.com"]).await;
        let sql = "UPDATE `tabEmail Queue` SET `communication` = `name`";
        exec(&mut ctx, sql, &[]).await;
        ctx.db.commit_and_chain().await.unwrap();
        ctx.db.take_ready();
        job(&mut ctx, FLUSH).await.unwrap();
        let mut events = Vec::new();
        let mut seen = Vec::new();
        for item in ctx.db.take_ready() {
            let AfterCommit::Realtime(item) = item else {
                continue;
            };
            if item.event == "docinfo_update" {
                let target = (item.doctype.as_deref(), item.docname.as_deref());
                assert_eq!(target, (Some("User"), Some("Administrator")));
                assert_eq!(item.message["key"], "communications");
                assert_eq!(item.message["action"], "update");
                let status = &item.message["doc"]["delivery_status"];
                seen.push(status.as_str().unwrap_or_default().to_owned());
            }
            events.push(item.event);
        }
        assert_eq!(seen, statuses, "{direction}");
        let each = ["docinfo_update", "doc_update", "list_update"];
        assert_eq!(events, each.repeat(statuses.len()), "{direction}");
    }
    clean(&mut ctx).await;
}

/// An address that is both in `cc` and in the account's `always_bcc` gets only one email per queue entry, and none at
/// all if it has unsubscribed.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn send_separately_with_always_bcc() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = new_ctx(json!({})).await else {
        return;
    };
    const ARCHIVE: &str = "arsip@example.com";
    for (unsubscribed, copies) in [(false, Some(2)), (true, None)] {
        let server = Server::start(Behaviour::default()).await;
        reset(&mut ctx, server.port).await;
        let sql = "UPDATE `tabEmail Account` SET `always_bcc` = ? WHERE `name` = ?";
        exec(&mut ctx, sql, &[ARCHIVE.into(), ACCOUNT.into()]).await;
        if unsubscribed {
            let sql = "INSERT INTO `tabEmail Unsubscribe` (`name`, `email`, `global_unsubscribe`) \
                       VALUES ('m6s12-arsip', ?, 1)";
            exec(&mut ctx, sql, &[ARCHIVE.into()]).await;
        }
        ctx.db.commit_and_chain().await.unwrap();
        let mail = SendMail {
            recipients: vec!["satu@example.com".into(), "dua@example.com".into()],
            cc: vec![ARCHIVE.into()],
            subject: "Halo".into(),
            message: Some("isi".into()),
            queue_separately: true,
            ..SendMail::default()
        };
        assert_eq!(Sender.sendmail(&mut ctx, mail).await.unwrap(), None);
        ctx.db.commit_and_chain().await.unwrap();
        karat_jobs::testing::drain(&mut ctx).await.unwrap();
        let mut received = server.received();
        assert_eq!(received.remove(ARCHIVE), copies);
        let each = ["dua@example.com", "satu@example.com"];
        assert_eq!(received, BTreeMap::from(each.map(|to| (to.to_owned(), 1))));
    }
    clean(&mut ctx).await;
}

/// `queue_separately`: one queue entry per recipient, and a job repeated by the worker does not create a second entry
/// or email.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn send_separately_is_retried() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = new_ctx(json!({})).await else {
        return;
    };
    let server = Server::start(Behaviour::default()).await;
    reset(&mut ctx, server.port).await;
    let to = ["satu@example.com", "dua@example.com", "tiga@example.com"];
    let mail = SendMail {
        recipients: to.map(str::to_owned).to_vec(),
        subject: "Halo".into(),
        message: Some("isi".into()),
        queue_separately: true,
        ..SendMail::default()
    };
    assert_eq!(Sender.sendmail(&mut ctx, mail).await.unwrap(), None);
    ctx.db.commit_and_chain().await.unwrap();
    karat_jobs::testing::drain(&mut ctx).await.unwrap();
    let each = BTreeMap::from(to.map(|to| (to.to_owned(), 1)));
    assert_eq!(server.received(), each);

    let sql = "SELECT `parent`, `recipient` FROM `tabEmail Queue Recipient` ORDER BY `parent`";
    let made = rows(&mut ctx, sql).await;
    assert_eq!(made.len(), 3);
    let queues: Vec<Json> = made
        .iter()
        .map(|row| json!({"name": row[0], "recipients": [row[1]]}))
        .collect();
    let kwargs = json!({"queue_data": {"message": "isi"}, "queues": queues});
    let handler = registry().get_job(SEND_EMAILS).unwrap().handler;
    handler(&mut ctx, kwargs.as_object().unwrap().clone())
        .await
        .unwrap();
    assert_eq!(server.received(), each);
    assert_eq!(rows(&mut ctx, sql).await, made);
    clean(&mut ctx).await;
}

/// `Communication.onload`: a received email that is opened is queued once to be marked as read on the server; others
/// are not.
#[tokio::test]
async fn incoming_email_marked_seen_once() {
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = new_ctx(json!({})).await else {
        return;
    };
    reset(&mut ctx, 1).await;
    for (name, direction, uid) in [
        ("m6s12-masuk", "Received", 7),
        ("m6s12-keluar", "Sent", 8),
        ("m6s12-tanpa-uid", "Received", -1),
    ] {
        let sql = "INSERT INTO `tabCommunication` (`name`, `subject`, `communication_type`, `communication_medium`, \
                   `sent_or_received`, `uid`) VALUES (?, 'm6s12', 'Communication', 'Email', ?, ?)";
        let params: [Value; 3] = [name.into(), direction.into(), Value::Int(uid)];
        exec(&mut ctx, sql, &params).await;
        for _ in 0..2 {
            let doc = karat_doc::load::get_doc(&mut ctx, "Communication", name, false).await;
            let doc = doc.unwrap().unwrap();
            let mut st = karat_doc::DocState::from_loaded(doc.doc, doc.metas);
            karat_doc::dispatch::run_method(&mut ctx, &mut st, Event::Onload)
                .await
                .unwrap();
        }
    }
    let sql = "SELECT `communication`, `action`, `uid`, `is_completed` FROM `tabEmail Flag Queue` \
               WHERE `communication` LIKE 'm6s12-%'";
    assert_eq!(
        rows(&mut ctx, sql).await,
        [["m6s12-masuk", "Read", "7", "0"]]
    );
    clean(&mut ctx).await;
}

/// Login with an expired password creates no session and sends the reset link through a job (DEV-71). A missing
/// outgoing account fails the login as upstream; a dead server does not, it is only recorded in the queue entry.
#[tokio::test]
async fn expired_password_login() {
    const USER: &str = "user_limited@example.com";
    let _serial = SERIAL.lock().await;
    let Some(mut ctx) = new_ctx(json!({})).await else {
        return;
    };
    let _ = karat_core::email::install(Arc::new(Sender));
    let mut reg = Registry::new();
    karat_desk::register(&mut reg);
    karat_email::register(&mut reg);
    let server = Server::start(Behaviour::default()).await;
    let closed = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let closed_port = closed.local_addr().unwrap().port();
    drop(closed);
    let user_dates = "SELECT `last_password_reset_date`, `reset_password_key` FROM `tabUser` \
                      WHERE `name` = 'user_limited@example.com'";
    let before = rows(&mut ctx, user_dates).await.remove(0).remove(0);
    let expire = "UPDATE `tabUser` SET `last_password_reset_date` = ?, `reset_password_key` = NULL, \
                  `last_reset_password_key_generated_on` = NULL WHERE `name` = 'user_limited@example.com'";

    // (outgoing account port, queue status, emails that arrived)
    for (port, status, sent) in [
        (Some(server.port), Some("Sent"), 1),
        (Some(closed_port), Some("Not Sent"), 0),
        (None, None, 0),
    ] {
        reset(&mut ctx, port.unwrap_or(1)).await;
        if port.is_none() {
            exec(&mut ctx, "DELETE FROM `tabEmail Account`", &[]).await;
        }
        exec(&mut ctx, expire, &["2020-01-01".into()]).await;
        ctx.db.commit_and_chain().await.unwrap();
        server.mails.lock().unwrap().clear();

        let mut login = new_ctx(json!({})).await.unwrap();
        karat_jobs::testing::install(&mut login, &reg);
        login.request = RequestHead::for_test("POST", "/api/method/login", &[]);
        login.form_dict = json!({"usr": USER, "pwd": "Karat#Test1"})
            .as_object()
            .unwrap()
            .clone();
        let mut settings = (*login.system_settings).clone();
        settings
            .values
            .insert("force_user_to_reset_password".into(), Some("1".into()));
        login.system_settings = Arc::new(settings);
        let answer = karat_auth::login::http_request(&mut login).await;
        assert!(karat_auth::session(&login).is_none(), "{port:?}");
        if port.is_none() {
            assert_eq!(answer.unwrap_err().exc, ExcType::OutgoingEmailError);
            login.db.rollback_and_chain().await.unwrap();
        } else {
            answer.unwrap();
            assert_eq!(login.response["message"], json!("Password Reset"));
            login.db.commit_and_chain().await.unwrap();
        }
        karat_jobs::testing::drain(&mut login).await.unwrap();

        let queued = rows(&mut ctx, "SELECT `status` FROM `tabEmail Queue`").await;
        assert_eq!(
            queued.iter().flatten().collect::<Vec<_>>(),
            Vec::from_iter(status),
            "{port:?}"
        );
        let has_key = !rows(&mut ctx, user_dates).await[0][1].is_empty();
        assert_eq!(has_key, status.is_some(), "{port:?}");
        let mails = server.mails.lock().unwrap().clone();
        assert_eq!(mails.len(), sent, "{port:?}");
        assert!(mails.iter().all(|(to, _)| to == USER), "{mails:?}");
    }
    let date = Some(before).filter(|d| !d.is_empty());
    exec(&mut ctx, expire, &[date.map_or(Value::Null, Value::Str)]).await;
    clean(&mut ctx).await;
}
