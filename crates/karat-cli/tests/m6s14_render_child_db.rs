//! Prints and Email Templates are rendered by a child process of the real binary (K-M6-94), and the server keeps
//! answering after its child has died.
//!
//! Needs `KARAT_TEST_SITES`; skipped without it. The rows it creates are named `m6s14-*`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::cache::CacheKind;
use karat_core::email::SendMail;
use karat_core::jobs::{JobEnvelope, JobId, QueueName};
use karat_core::render::{Child, Limits, Wire as _};
use karat_core::{Ctx, ExcType, FrappeResult, RequestHead, SystemClock};
use karat_http::jobs_bridge::TracingErrorLog;
use karat_http::{AppConfig, AppState};
use karat_jobs::execute::{ExecOptions, execute};
use karat_jobs::queue::Outcome;
use serde_json::{Map, Value as Json, json};
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpStream};

const SITE: &str = "karat.localhost";
const BIN: &str = env!("CARGO_BIN_EXE_karat");
const HTML: &str = "/api/method/frappe.www.printview.get_html_and_style";
/// Text that doubles until the memory limit of the child process.
const LARGE: &str = "{% set b = namespace(t='x' * 1000000) %}{% for i in range(40) %}{% set b.t = b.t ~ b.t %}{% endfor %}";
const HEAVY: &str = "{% for a in range(9999) %}{% for b in range(9999) %}{% endfor %}{% endfor %}";

fn sites_dir() -> Option<PathBuf> {
    let dir = std::env::var_os("KARAT_TEST_SITES").map(PathBuf::from);
    if dir.is_none() {
        eprintln!("KARAT_TEST_SITES is not set, skipped");
    }
    dir
}

fn var(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../var")
        .join(name)
}

struct Client {
    addr: String,
    cookie: String,
}

impl Client {
    async fn login(addr: String) -> Self {
        let mut client = Client {
            addr,
            cookie: String::new(),
        };
        let login = json!({ "usr": "Administrator", "pwd": "admin" });
        let (status, answer) = client.post("/api/method/login", &login).await;
        assert_eq!(status, 200, "{answer}");
        let (_, sid) = answer.split_once("sid=").unwrap();
        client.cookie = format!("sid={}", sid.split(';').next().unwrap());
        client
    }

    /// The status and the whole response, including the headers.
    async fn post(&self, path: &str, body: &Json) -> (u16, String) {
        self.send(
            &format!("POST {path}"),
            "application/json",
            &body.to_string(),
        )
        .await
    }

    async fn send(&self, target: &str, accept: &str, body: &str) -> (u16, String) {
        let request = format!(
            "{target} HTTP/1.1\r\nHost: {SITE}\r\nCookie: {}\r\nAccept: {accept}\r\n\
             Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            self.cookie,
            body.len()
        );
        let mut stream = TcpStream::connect(&self.addr).await.unwrap();
        stream.write_all(request.as_bytes()).await.unwrap();
        let mut answer = Vec::new();
        stream.read_to_end(&mut answer).await.unwrap();
        let answer = String::from_utf8_lossy(&answer).into_owned();
        (answer[9..12].parse().unwrap(), answer)
    }

    async fn print(&self, format: &str) -> (u16, String) {
        let args = json!({ "doc": "KT Types", "name": "ktt-004", "print_format": format });
        self.post(HTML, &args).await
    }

    async fn prints_standard(&self) {
        let (status, answer) = self.print("Standard").await;
        assert_eq!(status, 200, "{answer}");
        assert!(answer.contains("print-format"), "{answer}");
    }
}

/// A server inside the test process.
fn state(sites: PathBuf) -> AppState {
    let mut reg = karat_cli::registry();
    karat_jobs::install(&mut reg, karat_jobs::JobsBackend::Inline, 1).unwrap();
    let config = AppConfig {
        sites,
        assets: var("assets").into(),
        apps: var("apps"),
        db_max_connections: 2,
        ..AppConfig::default()
    };
    AppState::new(config, reg).unwrap()
}

async fn sql(state: &AppState, statement: &str) {
    let site = state.sites.get(SITE).await.unwrap();
    let mut tx = karat_core::Tx::new(site.pool.clone());
    karat_db::execute(&mut tx, statement, &[]).await.unwrap();
    tx.commit_and_chain().await.unwrap();
}

/// `sendmail` with an Email Template that never finishes: a generic message, and no process is left behind (K-M6-97).
async fn heavy_email_template(state: &AppState, client: &Client) {
    const CLEAN: &str = "delete from `tabEmail Template` where `name` = 'm6s14-anak-surat'";
    sql(state, CLEAN).await;
    let doc = json!({ "name": "m6s14-anak-surat", "subject": "Halo", "response": HEAVY });
    let (status, answer) = client.post("/api/resource/Email%20Template", &doc).await;
    assert_eq!(status, 200, "{answer}");

    let site = state.sites.get(SITE).await.unwrap();
    let settings = karat_db::singles::get_detached(&site, "System Settings");
    let settings = settings.await.unwrap();
    let head = RequestHead::for_test("POST", "/api/method/x", &[]);
    let mut ctx = Ctx::new(site, head, Arc::new(SystemClock), settings);
    ctx.ext.insert(Arc::new(karat_http::ServerPaths {
        apps: karat_http::layered_apps(var("apps"), Vec::new()),
        assets: var("assets").into(),
        sites: PathBuf::new(),
    }));
    let mail = SendMail {
        recipients: vec!["satu@example.com".into()],
        email_template: Some("m6s14-anak-surat".into()),
        ..SendMail::default()
    };
    let started = Instant::now();
    let sent = karat_core::email::sendmail(&mut ctx, mail).await;
    drop(ctx);
    sql(state, CLEAN).await;
    let error = sent.unwrap_err();
    assert_eq!(error.exc, ExcType::ValidationError, "{}", error.message);
    assert_eq!(
        error.message,
        "There was an error while rendering this template."
    );
    assert!(started.elapsed() < Duration::from_secs(20));
    assert_eq!(children(), Vec::<String>::new());
}

/// A child process that is stopped together with the worker (SIGTERM to the whole group) does not lose the
/// forgot-password email: its job is repeated, and the email enters the queue (K-M6-101).
async fn password_reset_after_child_is_stopped(state: &AppState, stop_once: &Path) {
    const USER: &str = "user_limited@example.com";
    let clean = [
        format!("delete from `tabEmail Queue Recipient` where `recipient` = '{USER}'"),
        "delete from `tabEmail Queue` where `sender` like '%m6s14@example.com%'".to_owned(),
        "delete from `tabEmail Account` where `name` = 'm6s14-akun'".to_owned(),
        "delete from `tabEmail Template` where `name` = 'm6s14-anak-reset'".to_owned(),
        "update `tabSingles` set `value` = null where `doctype` = 'System Settings' and `field` = 'reset_password_template'"
            .to_owned(),
        format!("update `tabUser` set `reset_password_key` = null where `name` = '{USER}'"),
    ];
    let site = state.sites.get(SITE).await.unwrap();
    for statement in &clean {
        sql(state, statement).await;
    }
    for statement in [
        "insert into `tabEmail Account` (`name`, `email_account_name`, `email_id`, `enable_outgoing`, \
         `default_outgoing`, `no_smtp_authentication`, `smtp_server`, `smtp_port`, `auth_method`) values \
         ('m6s14-akun', 'm6s14-akun', 'm6s14@example.com', 1, 1, 1, '127.0.0.1', '9', 'Basic')",
        "insert into `tabEmail Template` (`name`, `subject`, `response`) values \
         ('m6s14-anak-reset', 'Halo {{ first_name }}', '{{ link }}')",
        "update `tabSingles` set `value` = 'm6s14-anak-reset' where `doctype` = 'System Settings' \
         and `field` = 'reset_password_template'",
    ] {
        sql(state, statement).await;
    }
    site.epochs.bump(CacheKind::Singles);
    let method = karat_auth::login::RESET_PASSWORD_JOB;
    let env = JobEnvelope {
        id: JobId(format!("{SITE}||m6s14-reset")),
        site: SITE.into(),
        method: method.into(),
        queue: QueueName::Default,
        timeout: 60,
        event: None,
        job_name: Some(method.into()),
        is_async: true,
        at_front: false,
        user: "Guest".into(),
        max_attempts: None,
        kwargs: Map::from_iter([
            ("user".to_owned(), json!(USER)),
            ("lang".to_owned(), json!("id")),
        ]),
    };
    std::fs::write(stop_once, "").unwrap();
    let options = ExecOptions {
        retry_unit: Duration::from_millis(5),
        ..ExecOptions::default()
    };
    let done = execute(state, site.clone(), &env, &TracingErrorLog, options).await;
    let stopped = !stop_once.exists();
    let mut tx = karat_core::Tx::new(site.pool.clone());
    let queued = "select `name` from `tabEmail Queue Recipient` where `recipient` = ?";
    let queued = karat_db::sql(&mut tx, queued, &[USER.into()])
        .await
        .unwrap();
    drop(tx);
    for statement in &clean {
        sql(state, statement).await;
    }
    site.epochs.bump(CacheKind::Singles);
    assert!(stopped, "no child process was stopped");
    assert_eq!(done.retries, 1, "{done:?}");
    assert!(matches!(done.outcome, Outcome::Finished), "{done:?}");
    assert_eq!(queued.len(), 1);
}

/// Processes that are stopped at the end of the test.
struct Process(std::process::Child);

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// The hard limit that the server inherits (400 MiB) is smaller than what the child process asks for, and cannot be
/// raised. The cause of an error in the child process goes to the server log.
#[tokio::test]
async fn real_binary_uses_child() {
    let Some(sites) = sites_dir() else { return };
    let log = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("s14-serve-{}.log", std::process::id()));
    let server = Command::new("/bin/sh")
        .args(["-c", r#"ulimit -d 409600 && exec "$0" "$@""#, BIN, "serve"])
        .args(["--bind", "127.0.0.1:0", "--sites"])
        .arg(&sites)
        .arg("--apps")
        .arg(var("apps"))
        .arg("--assets")
        .arg(var("assets"))
        .env("RUST_LOG", "info,karat_core::render=debug")
        .env("KARAT_JOBS_BACKEND", "inline")
        // The stack of every worker counts towards that limit too.
        .env("TOKIO_WORKER_THREADS", "2")
        .stdin(Stdio::null())
        .stdout(std::fs::File::create(&log).unwrap())
        .spawn()
        .unwrap();
    let _server = Process(server);
    let started = Instant::now();
    let addr = loop {
        let text = std::fs::read_to_string(&log).unwrap();
        if let Some((_, rest)) = text.split_once(r#""message":"karat serve","addr":""#) {
            break rest.split('"').next().unwrap().to_owned();
        }
        assert!(started.elapsed() < Duration::from_secs(30), "{text}");
        tokio::time::sleep(Duration::from_millis(100)).await;
    };
    let client = Client::login(addr).await;
    client.prints_standard().await;
    let text = std::fs::read_to_string(&log).unwrap();
    assert!(text.contains("render process finished"), "{text}");

    const CLEAN: &str = "delete from `tabLetter Head` where `name` = 'm6s14-anak-kop'";
    let db = state(sites);
    for (content, message, parts) in [
        (
            r"<p>\n{% if doc.title %}\n</p>",
            "Jinja Template Error",
            ["Letter Head m6s14-anak-kop", "line=2"],
        ),
        // The last message of a child that died.
        (
            &LARGE.replace('\'', "\\'"),
            "render process exceeded the limit",
            ["print", "memory allocation of "],
        ),
    ] {
        sql(&db, CLEAN).await;
        let insert = "insert into `tabLetter Head` (`name`, `letter_head_name`, `source`, `content`) values \
                      ('m6s14-anak-kop', 'm6s14-anak-kop', 'HTML', '";
        sql(&db, &format!("{insert}{content}')")).await;
        let args = json!({ "doc": "KT Types", "name": "ktt-004", "letterhead": "m6s14-anak-kop" });
        let (status, answer) = client.post(HTML, &args).await;
        sql(&db, CLEAN).await;
        assert_eq!(status, 417, "{answer}");
        let text = std::fs::read_to_string(&log).unwrap();
        let line = text.lines().find(|l| l.contains(message));
        assert!(
            line.is_some_and(|l| parts.iter().all(|part| l.contains(part))),
            "{text}"
        );
    }
    std::fs::remove_file(&log).unwrap();
}

/// The limits and `oom_score_adj` are in place before the input is read.
#[test]
fn child_process_limits() {
    let child = Command::new(BIN)
        .args([
            "__render",
            "3",
            "100000000",
            "8388608",
            "print",
            "/tidak/ada",
        ])
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let dir = PathBuf::from(format!("/proc/{}", child.id()));
    let _child = Process(child);
    let read = |name: &str| std::fs::read_to_string(dir.join(name)).unwrap();
    let started = Instant::now();
    // The memory limit is set last.
    while !read("limits").contains("100000000            100000000") {
        assert!(
            started.elapsed() < Duration::from_secs(20),
            "{}",
            read("limits")
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    let limits = read("limits");
    let row = |name: &str| {
        let line = limits.lines().find(|l| l.starts_with(name)).unwrap();
        let values = line[name.len()..].split_whitespace().take(2);
        values.map(str::to_owned).collect::<Vec<_>>()
    };
    assert_eq!(row("Max data size"), ["100000000"; 2]);
    assert_eq!(row("Max cpu time"), ["3", "4"]);
    assert_eq!(row("Max core file size"), ["0"; 2]);
    assert_eq!(read("oom_score_adj").trim(), "1000");
}

/// Child processes of this test that are still alive.
fn children() -> Vec<String> {
    let own = format!("PPid:\t{}\n", std::process::id());
    std::fs::read_dir("/proc")
        .unwrap()
        .filter_map(|entry| {
            let dir = entry.ok()?.path();
            let status = std::fs::read_to_string(dir.join("status")).ok()?;
            let command = std::fs::read_to_string(dir.join("cmdline")).ok()?;
            (status.contains(&own) && command.contains("__render")).then_some(command)
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn server_answers_after_child_dies() {
    const CLEAN: &str = "delete from `tabPrint Format` where `name` like 'm6s14-anak-%'";
    let Some(sites) = sites_dir() else { return };
    // The real binary, unless its answer file exists. As long as the file `henti` exists, the next child is stopped by
    // SIGTERM.
    let exe =
        Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("s14-anak-{}", std::process::id()));
    let canned = exe.with_extension("jawaban");
    let stop_once = exe.with_extension("henti");
    let script = format!(
        "#!/bin/sh\nif [ -e '{0}' ]; then /bin/cat > /dev/null; exec /bin/cat '{0}'; fi\n\
         if [ -e '{1}' ]; then /bin/rm '{1}'; kill -TERM $$; fi\nexec '{BIN}' \"$@\"\n",
        canned.display(),
        stop_once.display()
    );
    std::fs::write(&exe, script).unwrap();
    std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o700)).unwrap();
    let limits = Limits {
        cpu: 1,
        memory: 96 << 20,
        stack: 8 << 20,
        ..Limits::DEFAULT
    };
    Child {
        exe: exe.clone(),
        limits,
    }
    .install();
    let state = state(sites);
    let router = karat_http::app(state.clone(), vec![karat_desk::routes()]);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let stop = std::future::pending::<()>();
    tokio::spawn(karat_http::serve(vec![listener], router, stop));
    sql(&state, CLEAN).await;
    let client = Client::login(addr).await;
    client.prints_standard().await;
    for (name, html) in [
        ("m6s14-anak-cpu", HEAVY),
        ("m6s14-anak-memori", LARGE),
        (
            "m6s14-anak-stack",
            r#"{% set t = "{{ frappe.render_template(t, {'t': t}) }}" %}{{ frappe.render_template(t, {'t': t}) }}"#,
        ),
    ] {
        let doc = json!({ "name": name, "doc_type": "KT Types", "custom_format": 1, "html": html });
        let (status, answer) = client.post("/api/resource/Print%20Format", &doc).await;
        assert_eq!(status, 200, "{answer}");
        let started = Instant::now();
        let (status, answer) = client.print(name).await;
        assert_eq!(status, 417, "{name}: {answer}");
        assert!(
            answer.contains("Print format takes too long to render"),
            "{name}: {answer}"
        );
        assert!(started.elapsed() < Duration::from_secs(20), "{name}");
        client.prints_standard().await;
        assert_eq!(children(), Vec::<String>::new(), "{name}");
    }
    heavy_email_template(&state, &client).await;
    client.prints_standard().await;
    password_reset_after_child_is_stopped(&state, &stop_once).await;

    // The HTML, style, and css of the page (K-M6-96) are all made by the child process; the server passes them on as
    // they are.
    let css = ".print-format { page-size: A5; margin-top: 1mm }";
    let doc = json!({
        "name": "m6s14-anak-gaya", "doc_type": "KT Types", "custom_format": 1, "html": "x", "css": css, "pdf_generator": "chrome",
    });
    let (status, answer) = client.post("/api/resource/Print%20Format", &doc).await;
    assert_eq!(status, 200, "{answer}");
    let html = "<style>@page { size: A6 }</style>dari anak".to_owned();
    let done: FrappeResult<(Option<String>, String, String)> = Ok((
        Some(html.clone()),
        "/* style anak */ @import url(a);".into(),
        "/* halaman anak */".into(),
    ));
    let mut bytes = Vec::new();
    done.put(&mut bytes);
    std::fs::write(&canned, bytes).unwrap();
    let (status, answer) = client.print("m6s14-anak-gaya").await;
    let query = "/printview?doctype=KT%20Types&name=ktt-004&format=m6s14-anak-gaya";
    let (page_status, page) = client.send(&format!("GET {query}"), "text/html", "").await;
    for path in [&exe, &canned] {
        std::fs::remove_file(path).unwrap();
    }
    sql(&state, CLEAN).await;
    let (_, body) = answer.split_once("\r\n\r\n").unwrap();
    let (start, end) = (body.find('{').unwrap(), body.rfind('}').unwrap());
    let body: Json = serde_json::from_str(&body[start..=end]).unwrap();
    assert_eq!(status, 200, "{body}");
    let expected = json!({ "html": html, "style": "/* style anak */ @import url(a);", "page_style": "/* halaman anak */" });
    assert_eq!(body["message"], expected);
    assert_eq!(page_status, 200, "{page}");
    assert!(
        page.contains(&html) && page.contains("/* style anak */ @import url(a);"),
        "{page}"
    );
    assert!(!page.contains(css), "{page}");
}
