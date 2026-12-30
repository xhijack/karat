//! A `karat worker` that dies suddenly (SIGKILL) in the middle of sending the Email Queue (M6 S12, K-M6-74): no email
//! is lost. An email that the server has accepted but that is not recorded yet is sent once more with the same
//! Message-Id; at the other points every recipient receives exactly one. In the middle of a Workflow bulk action, the
//! job is not repeated; if the worker is only asked to stop, the rest is queued again.
//!
//! ```text
//! KARAT_TEST_SITES=$PWD/var/sites-karat_x cargo test -p karat-cli --test m6s12_worker_kill
//! ```

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::jobs::{JobEnvelope, JobId, JobQueue, JobStatus, QueueName};
use karat_core::{Ctx, RequestHead, SystemClock, Value};
use karat_http::Registry;
use karat_jobs::queue::{RedisClients, RedisJobQueue, SiteQueue, redis_queue_url};
use serde_json::{Value as Json, json};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const SITE: &str = "karat.localhost";
const FLUSH: &str = "frappe.email.queue.flush";
const RETRY: &str = "frappe.email.queue.retry_sending_emails";
const BULK: &str = "frappe.model.workflow._bulk_workflow_action";

/// All tests use the job queue of the same site.
static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// An SMTP server with one connection per thread. `patience` = number of emails that are still answered before the
/// server goes silent (`None` = always answers); 0 means that a connection is accepted without a greeting.
#[derive(Clone)]
struct Server {
    port: u16,
    mails: Arc<Mutex<Vec<(String, String)>>>,
    patience: Arc<Mutex<Option<usize>>>,
    connections: Arc<Mutex<usize>>,
}

impl Server {
    fn start() -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let server = Self {
            port: listener.local_addr().unwrap().port(),
            mails: Arc::default(),
            patience: Arc::default(),
            connections: Arc::default(),
        };
        let shared = server.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().map_while(Result::ok) {
                let server = shared.clone();
                *server.connections.lock().unwrap() += 1;
                std::thread::spawn(move || server.session(stream));
            }
        });
        server
    }

    /// Stays silent until the client leaves once its quota is used up.
    fn wait_if_silent(&self, io: &mut BufReader<TcpStream>) -> Option<()> {
        if *self.patience.lock().unwrap() != Some(0) {
            return Some(());
        }
        while io.read_line(&mut String::new()).ok()? > 0 {}
        None
    }

    fn session(&self, stream: TcpStream) -> Option<()> {
        let mut out = stream.try_clone().ok()?;
        let mut io = BufReader::new(stream);
        let mut to = String::new();
        self.wait_if_silent(&mut io)?;
        out.write_all(b"220 uji\r\n").ok()?;
        loop {
            let mut line = String::new();
            if io.read_line(&mut line).ok()? == 0 {
                return None;
            }
            let answer = match line.get(..4).unwrap_or_default() {
                "RCPT" => {
                    to = line[line.find('<')? + 1..line.find('>')?].to_owned();
                    "250 ok"
                }
                "DATA" => {
                    out.write_all(b"354 lanjut\r\n").ok()?;
                    let mut data = String::new();
                    while !data.ends_with("\r\n.\r\n") {
                        io.read_line(&mut data).ok()?;
                    }
                    let id = data.lines().find(|l| l.starts_with("Message-Id:"))?;
                    self.mails.lock().unwrap().push((to.clone(), id.to_owned()));
                    if let Some(n) = self.patience.lock().unwrap().as_mut() {
                        *n -= 1;
                    }
                    "250 diterima"
                }
                "MAIL" => {
                    self.wait_if_silent(&mut io)?;
                    "250 ok"
                }
                _ => "250 ok",
            };
            out.write_all(format!("{answer}\r\n").as_bytes()).ok()?;
        }
    }

    /// Number of emails per recipient.
    fn received(&self) -> BTreeMap<String, usize> {
        let mut out = BTreeMap::new();
        for (to, _) in self.mails.lock().unwrap().iter() {
            *out.entry(to.clone()).or_default() += 1;
        }
        out
    }
}

struct Worker(Child);

impl Worker {
    fn start(sites: &Path, args: &[&str]) -> Self {
        let child = Command::new(env!("CARGO_BIN_EXE_karat"))
            // The test site has the fixture app installed, which is looked up in `var/apps`.
            .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
            .arg("--sites")
            .arg(sites)
            .arg("worker")
            .args(args)
            .env("KARAT_JOBS_BACKEND", "redis")
            .env("KARAT_DB_MAX_CONNECTIONS", "4")
            .env("ALLOW_KARAT_DEV", "1")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        Self(child)
    }

    /// SIGKILL.
    fn kill(mut self) {
        self.0.kill().unwrap();
        self.0.wait().unwrap();
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

struct Fixture {
    sites: PathBuf,
    ctx: Ctx,
    jobs: SiteQueue,
}

impl Fixture {
    async fn new() -> Option<Self> {
        let Ok(sites) = std::env::var("KARAT_TEST_SITES") else {
            eprintln!("KARAT_TEST_SITES is not set, skipped");
            return None;
        };
        let sites = PathBuf::from(sites);
        let site = karat_db::Sites::new(sites.clone()).get(SITE).await.unwrap();
        let settings = karat_db::singles::get_detached(&site, "System Settings")
            .await
            .unwrap();
        let head = RequestHead::for_test("POST", "/api/method/x", &[]);
        let ctx = Ctx::new(site, head, Arc::new(SystemClock), settings);
        let redis = RedisClients::default().get(redis_queue_url(&ctx.site));
        let jobs = SiteQueue::new(redis, ctx.site.cache.db_name());
        Some(Self { sites, ctx, jobs })
    }

    async fn exec(&mut self, sql: &str, params: &[Value]) {
        karat_db::execute(&mut self.ctx.db, sql, params)
            .await
            .unwrap();
    }

    async fn push(&self, method: &str) {
        let hash = karat_core::random::generate_hash(10).unwrap();
        let job = JobEnvelope {
            id: JobId(format!("m6s12-{hash}")),
            site: SITE.to_owned(),
            method: method.to_owned(),
            queue: QueueName::Short,
            timeout: QueueName::Short.default_timeout(),
            event: None,
            job_name: None,
            is_async: true,
            at_front: false,
            user: "Administrator".to_owned(),
            max_attempts: None,
            kwargs: Default::default(),
        };
        let now = karat_jobs::queue::now_ms(&SystemClock);
        self.jobs.push(&job, now, 60, 60).await.unwrap();
    }

    /// One queue entry with two recipients, a minute ago, and an outgoing account to `port`.
    async fn queue(&mut self, name: &str, port: u16) {
        for sql in [
            "DELETE FROM `tabEmail Queue`",
            "DELETE FROM `tabEmail Queue Recipient`",
            "DELETE FROM `tabEmail Account` WHERE `name` = 'm6s12-mati'",
        ] {
            self.exec(sql, &[]).await;
        }
        let sql = "INSERT INTO `tabEmail Account` (`name`, `email_id`, `enable_outgoing`, `default_outgoing`, \
                   `no_smtp_authentication`, `smtp_server`, `smtp_port`, `auth_method`) \
                   VALUES ('m6s12-mati', 'm6s12@example.com', 1, 1, 1, '127.0.0.1', ?, 'Basic')";
        self.exec(sql, &[port.to_string().into()]).await;
        let message = format!(
            "From: m6s12@example.com\nTo: <!--recipient-->\nSubject: {name}\nMessage-Id: <{name}@example.com>\n\
             MIME-Version: 1.0\nContent-Type: text/plain; charset=\"utf-8\"\n\nisi\n"
        );
        let old = Value::Datetime(self.ctx.now().unwrap() - Duration::from_secs(60));
        let sql = "INSERT INTO `tabEmail Queue` (`name`, `creation`, `modified`, `owner`, `sender`, `status`, \
                   `message`, `email_account`) VALUES (?, ?, ?, 'Administrator', 'm6s12@example.com', 'Not Sent', \
                   ?, 'm6s12-mati')";
        let params = [name.into(), old.clone(), old, message.into()];
        self.exec(sql, &params).await;
        for (idx, to) in ["satu@example.com", "dua@example.com"].iter().enumerate() {
            let sql = "INSERT INTO `tabEmail Queue Recipient` (`name`, `idx`, `recipient`, `status`, `parent`, \
                       `parentfield`, `parenttype`) VALUES (?, ?, ?, 'Not Sent', ?, 'recipients', 'Email Queue')";
            let row = format!("{name}-{idx}").into();
            let params = [row, Value::Int(idx as i64 + 1), (*to).into(), name.into()];
            self.exec(sql, &params).await;
        }
        self.ctx.db.commit_and_chain().await.unwrap();
    }

    /// Status of the queue entry, then the status of every recipient.
    async fn states(&mut self) -> Vec<String> {
        self.ctx.db.rollback_and_chain().await.unwrap();
        let mut out = Vec::new();
        for sql in [
            "SELECT `status` FROM `tabEmail Queue`",
            "SELECT `status` FROM `tabEmail Queue Recipient` ORDER BY `idx`",
        ] {
            let rows = karat_db::sql(&mut self.ctx.db, sql, &[]).await.unwrap();
            let status = |r: &karat_db::Row| r.get("status").map(karat_doc::pyval::cstr).unwrap();
            out.extend(rows.iter().map(status));
        }
        self.ctx.db.rollback_and_chain().await.unwrap();
        out
    }

    async fn wait_states(&mut self, want: [&str; 3]) {
        let until = Instant::now() + Duration::from_secs(30);
        loop {
            let states = self.states().await;
            if states == want {
                return;
            }
            assert!(Instant::now() < until, "{states:?}, expected {want:?}");
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    /// Fifteen minutes later: the abandoned queue entry is returned, then sent by a new worker.
    async fn sixteen_minutes_later(&mut self) {
        // Before that time, the queue entry may still be in progress: it is not touched.
        for method in [RETRY, FLUSH] {
            self.push(method).await;
        }
        let before = self.states().await;
        self.burst();
        assert_eq!(self.states().await, before);
        let old = Value::Datetime(self.ctx.now().unwrap() - Duration::from_secs(16 * 60));
        self.exec("UPDATE `tabEmail Queue` SET `modified` = ?", &[old])
            .await;
        self.ctx.db.commit_and_chain().await.unwrap();
        for method in [RETRY, FLUSH] {
            self.push(method).await;
        }
        self.burst();
        assert_eq!(self.states().await, ["Sent"; 3]);
    }

    fn burst(&self) {
        let mut worker = Worker::start(&self.sites, &["--burst"]);
        assert!(worker.0.wait().unwrap().success());
    }
}

async fn wait(what: &str, done: impl Fn() -> bool) {
    let until = Instant::now() + Duration::from_secs(30);
    while !done() {
        assert!(Instant::now() < until, "did not happen: {what}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

fn counts(one: usize, two: usize) -> BTreeMap<String, usize> {
    let all = [("satu@example.com", one), ("dua@example.com", two)];
    let some = all.into_iter().filter(|(_, n)| *n > 0);
    some.map(|(to, n)| (to.to_owned(), n)).collect()
}

/// One test because all of it uses the Email Queue of the same site.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn worker_dies_during_sending() {
    let _g = SERIAL.lock().await;
    let Some(mut fixture) = Fixture::new().await else {
        return;
    };
    let server = Server::start();

    // After the claim, before the first email: the server does not answer the connection.
    *server.patience.lock().unwrap() = Some(0);
    fixture.queue("m6s12-klaim", server.port).await;
    fixture.push(FLUSH).await;
    let worker = Worker::start(&fixture.sites, &[]);
    wait("connection to the server", || {
        *server.connections.lock().unwrap() > 0
    })
    .await;
    worker.kill();
    assert_eq!(fixture.states().await, ["Sending", "Not Sent", "Not Sent"]);
    *server.patience.lock().unwrap() = None;
    fixture.sixteen_minutes_later().await;
    assert_eq!(server.received(), counts(1, 1));

    // After the first recipient is recorded, during the second recipient.
    server.mails.lock().unwrap().clear();
    *server.patience.lock().unwrap() = Some(1);
    fixture.queue("m6s12-antara", server.port).await;
    fixture.push(FLUSH).await;
    let worker = Worker::start(&fixture.sites, &[]);
    fixture.wait_states(["Sending", "Sent", "Not Sent"]).await;
    worker.kill();
    *server.patience.lock().unwrap() = None;
    fixture.sixteen_minutes_later().await;
    assert_eq!(server.received(), counts(1, 1));

    // After the server answers 250, before `Sent` is committed: the recipient row is held by another transaction.
    server.mails.lock().unwrap().clear();
    fixture.queue("m6s12-250", server.port).await;
    let sql = "SELECT `name` FROM `tabEmail Queue Recipient` FOR UPDATE";
    karat_db::sql(&mut fixture.ctx.db, sql, &[]).await.unwrap();
    fixture.push(FLUSH).await;
    let worker = Worker::start(&fixture.sites, &[]);
    wait("first email", || server.received() == counts(1, 0)).await;
    worker.kill();
    assert_eq!(fixture.states().await, ["Sending", "Not Sent", "Not Sent"]);
    fixture.sixteen_minutes_later().await;
    assert_eq!(server.received(), counts(2, 1));
    let mails = server.mails.lock().unwrap().clone();
    assert!(
        mails.iter().all(|(_, id)| id.contains("<m6s12-250@")),
        "{mails:?}"
    );

    fixture
        .exec(
            "DELETE FROM `tabEmail Account` WHERE `name` = 'm6s12-mati'",
            &[],
        )
        .await;
    fixture.ctx.db.commit_and_chain().await.unwrap();
}

impl Fixture {
    /// Calls the HTTP method `name` as Administrator.
    async fn method(&mut self, reg: &Registry, name: &str, form: Json) {
        let spec = reg.get(name).unwrap().clone();
        let args = spec.bind(form.as_object().unwrap()).unwrap();
        (spec.handler)(&mut self.ctx, args).await.unwrap();
    }

    /// Drops everything that [`bulk_action`] wrote.
    async fn delete_workflow(&mut self) {
        self.ctx.db.rollback_and_chain().await.unwrap();
        for sql in [
            "DELETE FROM `tabWorkflow Document State` WHERE `parent` = 'S31 Tingkat'",
            "DELETE FROM `tabWorkflow Transition` WHERE `parent` = 'S31 Tingkat'",
            "DELETE FROM `tabWorkflow` WHERE `name` = 'S31 Tingkat'",
            "DELETE FROM `tabWorkflow State` WHERE `name` = 'S31 Tengah'",
            "DELETE FROM `tabWorkflow Action Permitted Role` WHERE `parent` IN \
             (SELECT `name` FROM `tabWorkflow Action` WHERE `reference_name` LIKE 's31-%')",
            "DELETE FROM `tabWorkflow Action` WHERE `reference_name` LIKE 's31-%'",
            "DELETE FROM `tabComment` WHERE `reference_name` LIKE 's31-%'",
            "DELETE FROM `tabVersion` WHERE `docname` LIKE 's31-%'",
            "DELETE FROM `tabKT Sub Hash` WHERE `name` LIKE 's31-%'",
            "DELETE FROM `tabError Log` WHERE `method` = 'frappe.model.workflow._bulk_workflow_action'",
        ] {
            self.exec(sql, &[]).await;
        }
        karat_meta::cache::clear_doctype_cache(&mut self.ctx, "KT Sub Hash")
            .await
            .unwrap();
        self.commit().await;
    }

    async fn commit(&mut self) {
        self.ctx.db.commit_and_chain().await.unwrap();
        self.ctx.flush_after_commit().await;
    }

    /// One text column of what has been committed.
    async fn column(&mut self, sql: &str) -> Vec<String> {
        self.ctx.db.rollback_and_chain().await.unwrap();
        let rows = karat_db::sql(&mut self.ctx.db, sql, &[]).await.unwrap();
        self.ctx.db.rollback_and_chain().await.unwrap();
        rows.iter()
            .flat_map(|r| r.iter().map(|(_, v)| karat_doc::pyval::cstr(v)))
            .collect()
    }
}

/// Bulk approval of 20 documents on a two-level workflow whose two transitions have the same name. Returns when the
/// worker has approved the first document and waits for the second one, which the transaction `another` has locked.
struct Bulk {
    fixture: Fixture,
    another: Fixture,
    id: JobId,
    worker: Worker,
    /// The state of every document at that moment.
    run_state: Vec<String>,
}

const STATE: &str =
    "SELECT `title` FROM `tabKT Sub Hash` WHERE `name` LIKE 's31-%' ORDER BY `name`";

async fn bulk_action() -> Option<Bulk> {
    let (mut fixture, mut another) = (Fixture::new().await?, Fixture::new().await?);
    let mut reg = Registry::new();
    karat_desk::register(&mut reg);
    let queue: Arc<dyn JobQueue> = Arc::new(RedisJobQueue::from_registry(&reg, 1));
    fixture.ctx.ext.insert(queue);
    fixture
        .ctx
        .set_user("Administrator", Some("System User".into()));
    fixture.burst();
    fixture.delete_workflow().await;
    let state = |state: &str, docstatus: &str| json!({"state": state, "doc_status": docstatus, "allow_edit": "System Manager"});
    let approve = |from: &str, to: &str| {
        json!({"state": from, "action": "Approve", "next_state": to, "allowed": "System Manager",
               "allow_self_approval": 1})
    };
    for doc in [
        json!({"doctype": "Workflow State", "workflow_state_name": "S31 Tengah"}),
        json!({"doctype": "Workflow", "workflow_name": "S31 Tingkat", "document_type": "KT Sub Hash", "is_active": 1,
               "workflow_state_field": "title",
               "states": [state("Pending", "0"), state("S31 Tengah", "0"), state("Approved", "1")],
               "transitions": [approve("Pending", "S31 Tengah"), approve("S31 Tengah", "Approved")]}),
    ] {
        fixture
            .method(&reg, "frappe.client.insert", json!({ "doc": doc }))
            .await;
    }
    let names: Vec<String> = (1..=20).map(|n| format!("s31-{n:02}")).collect();
    for name in &names {
        let sql = "INSERT INTO `tabKT Sub Hash` (`name`, `creation`, `modified`, `owner`, `modified_by`, `title`) \
                   VALUES (?, '2026-01-01', '2026-01-01', 'Administrator', 'Administrator', 'Pending')";
        fixture.exec(sql, &[name.as_str().into()]).await;
    }
    fixture.commit().await;

    // The second document is held by another transaction, so the worker stops there.
    let sql = "SELECT `name` FROM `tabKT Sub Hash` WHERE `name` = 's31-02' FOR UPDATE";
    karat_db::sql(&mut another.ctx.db, sql, &[]).await.unwrap();
    let form = json!({"docnames": json!(names).to_string(), "doctype": "KT Sub Hash", "action": "Approve"});
    fixture
        .method(&reg, "frappe.model.workflow.bulk_workflow_approval", form)
        .await;
    let ids = fixture.jobs.ids(QueueName::Short).await.unwrap();
    let [id] = ids.as_slice() else {
        panic!("{ids:?}");
    };
    let id = JobId(id.clone());
    let worker = Worker::start(&fixture.sites, &[]);
    let mut run_state = vec!["Pending".to_owned(); 20];
    run_state[0] = "S31 Tengah".to_owned();
    let until = Instant::now() + Duration::from_secs(30);
    while fixture.column(STATE).await != run_state {
        assert!(
            Instant::now() < until,
            "the first document was not approved"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    // The worker is already inside the second document: its locking read waits for `another`.
    let sql = "SELECT 1 FROM information_schema.PROCESSLIST WHERE `DB` = DATABASE() AND `ID` <> CONNECTION_ID() \
               AND `INFO` LIKE '%`tabKT Sub Hash`%FOR UPDATE%'";
    while fixture.column(sql).await.is_empty() {
        assert!(
            Instant::now() < until,
            "the worker did not reach the second document"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    Some(Bulk {
        fixture,
        another,
        id,
        worker,
        run_state,
    })
}

/// The worker dies after the first document is committed; a repeated job would approve that document by two levels. The
/// job is `failed` right away as in RQ, is recorded in the Error Log, and every document stays in its last state.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn worker_dies_during_bulk_action() {
    let _g = SERIAL.lock().await;
    let Some(Bulk {
        mut fixture,
        mut another,
        id,
        worker,
        run_state: ending,
    }) = bulk_action().await
    else {
        return;
    };
    worker.kill();
    another.ctx.db.rollback_and_chain().await.unwrap();

    // The lease of the dead worker expires, then a new worker runs.
    let token = fixture.jobs.record(&id).await.unwrap().lease_token.unwrap();
    assert_eq!(
        fixture
            .jobs
            .heartbeat(&id, QueueName::Short, &token, 0, 0)
            .await
            .unwrap(),
        karat_jobs::queue::Lease::Held
    );
    fixture.burst();
    let job = fixture.jobs.record(&id).await.unwrap();
    assert_eq!((job.status, job.attempts), (Some(JobStatus::Failed), 1));
    assert_eq!(fixture.column(STATE).await, ending);
    let sql = format!("SELECT `error` FROM `tabError Log` WHERE `method` = '{BULK}'");
    let errors = fixture.column(&sql).await;
    assert_eq!(errors.len(), 1);
    assert!(errors[0].contains("AbandonedJobError"), "{errors:?}");

    fixture.jobs.delete(&id).await.unwrap();
    fixture.delete_workflow().await;
}

/// A worker that is asked to stop (SIGTERM) finishes the document it is working on, queues the rest as a new job, and
/// then exits. The next worker continues, and every document moves up exactly one level.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn worker_stops_during_bulk_action() {
    let _g = SERIAL.lock().await;
    let Some(Bulk {
        mut fixture,
        mut another,
        id,
        mut worker,
        mut run_state,
    }) = bulk_action().await
    else {
        return;
    };
    let pid = worker.0.id().to_string();
    let kill = Command::new("kill").args(["-TERM", &pid]).status();
    assert!(kill.unwrap().success());
    tokio::time::sleep(Duration::from_secs(1)).await;
    another.ctx.db.rollback_and_chain().await.unwrap();
    assert!(worker.0.wait().unwrap().success());
    run_state[1] = "S31 Tengah".to_owned();
    assert_eq!(fixture.column(STATE).await, run_state);
    let job = fixture.jobs.record(&id).await.unwrap();
    assert_eq!(job.status, Some(JobStatus::Finished));
    let ids = fixture.jobs.ids(QueueName::Short).await.unwrap();
    assert_eq!(ids.len(), 1, "{ids:?}");
    assert_ne!(ids[0], id.0);

    fixture.burst();
    assert_eq!(fixture.column(STATE).await, vec!["S31 Tengah"; 20]);
    fixture.delete_workflow().await;
}
