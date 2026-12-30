//! Tests of the H4 socket.io polling client (`karat_difftest::sio`, docs/m4/plan.md S4) against a fake engine.io v4
//! server on loopback: handshake, CONNECT with a ping before the ack (Karat behaviour, acceptance.md pitfall 12),
//! ack, subscribe emit, ping reply, the `expect_events`/`match` filter, events before the trigger dropped, CONNECT
//! rejection, and closing (`41`, then `1`). Without oracle and without DB: runs in `make check`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_difftest::http::{HttpRequest, Target};
use karat_difftest::runner::SideCtx;
use karat_difftest::scenario::RealtimeStep;
use karat_difftest::sio::{self, Creds, Pacing, Socket};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

const HOST: &str = "site.test";
const NS: &str = "/site.test";

/// Behaviour of the fake server.
#[derive(Clone, Copy)]
struct Mode {
    /// Send an engine.io ping before the CONNECT ack (Karat).
    ping_before_ack: bool,
    /// Reject CONNECT with `44` (missing cookie).
    require_cookie: bool,
    /// `pingInterval` (ms): a GET without data waits this long and is then answered with ping `2`.
    ping_interval_ms: u64,
    /// The trigger also sends a duplicate `doc_update` that is late by this many ms (K-G2-10: a late extra event).
    late_dup_ms: Option<u64>,
    /// The trigger also sends an event with this name (document `e2e-1`) that is late by this many ms (K-G3-7: a
    /// forbidden event that arrives after the quiet window).
    late_event: Option<(u64, &'static str)>,
    /// Reject this many first CONNECTs with `44` "Unauthorized: TypeError: fetch failed" (loopback transport error of
    /// the oracle's `authenticate.js`, G4 dress rehearsal).
    fetch_failed_connects: u32,
    /// Answer `doc_open` with `doc_viewers` (a regression of "dont send update to self" in `realtime/handlers.js:
    /// notify_subscribed_doc_users`; review G4 C-1): a forbidden event born in the subscribe phase.
    doc_viewers_on_open: bool,
}

#[derive(Default)]
struct Session {
    outbox: Vec<String>,
    closed: bool,
    subscribed: Vec<String>,
    /// All packets that the client POSTs, in order.
    posted: Vec<String>,
    pongs: usize,
}

#[derive(Default)]
struct Server {
    sessions: HashMap<String, Session>,
    next: u32,
    /// `Origin` and `Cookie` headers seen in socket requests.
    origins: Vec<String>,
    cookies: Vec<String>,
    /// CONNECTs already rejected with "fetch failed".
    fetch_failed_sent: u32,
}

type Shared = Arc<Mutex<Server>>;

struct Req {
    method: String,
    target: String,
    headers: Vec<(String, String)>,
    body: String,
}

impl Req {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

async fn read_req(stream: &mut TcpStream) -> Option<Req> {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 4096];
    let head_end = loop {
        let n = stream.read(&mut tmp).await.ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&tmp[..n]);
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break i;
        }
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).into_owned();
    let mut lines = head.split("\r\n");
    let mut first = lines.next()?.split(' ');
    let method = first.next()?.to_owned();
    let target = first.next()?.to_owned();
    let headers: Vec<(String, String)> = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_owned(), v.trim().to_owned()))
        .collect();
    let len = headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("content-length"))
        .and_then(|(_, v)| v.parse::<usize>().ok())
        .unwrap_or(0);
    let mut body = buf[head_end + 4..].to_vec();
    while body.len() < len {
        let n = stream.read(&mut tmp).await.ok()?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&tmp[..n]);
    }
    Some(Req {
        method,
        target,
        headers,
        body: String::from_utf8_lossy(&body).into_owned(),
    })
}

async fn respond(stream: &mut TcpStream, status: u16, body: &str) {
    let reason = if status == 200 { "OK" } else { "Bad Request" };
    let msg = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: text/plain; charset=UTF-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(msg.as_bytes()).await;
    let _ = stream.shutdown().await;
}

fn sid_of(target: &str) -> Option<String> {
    target
        .split(['?', '&'])
        .find_map(|kv| kv.strip_prefix("sid="))
        .map(str::to_owned)
}

/// Immediate response (not a long poll) for request `req`; `None` = a polling GET that must wait for data.
fn immediate(shared: &Shared, req: &Req, mode: Mode) -> Option<(u16, String)> {
    let mut s = shared.lock().unwrap();
    if req.target.starts_with("/api/method/trigger") {
        // Trigger: events for the subscribed doctype, plus an event of another agent (different name) and an event that
        // was not asked for (`progress`). Sent before the response, like the oracle (realtime.md 0 item 3).
        for sess in s.sessions.values_mut() {
            for dt in sess.subscribed.clone() {
                sess.outbox.push(format!(
                    "42{NS},[\"list_update\",{{\"doctype\":\"{dt}\",\"name\":\"agen-lain\",\"user\":\"Administrator\"}}]"
                ));
                sess.outbox.push(format!(
                    "42{NS},[\"doc_update\",{{\"doctype\":\"{dt}\",\"modified\":\"2026-12-11 09:36:34.016796\",\"name\":\"e2e-1\"}}]"
                ));
                sess.outbox.push(format!(
                    "42{NS},[\"list_update\",{{\"doctype\":\"{dt}\",\"name\":\"e2e-1\",\"user\":\"Administrator\"}}]"
                ));
                sess.outbox.push(format!(
                    "42{NS},[\"progress\",{{\"description\":\"e2e-1\"}}]"
                ));
            }
        }
        if let Some((ms, name)) = mode.late_event {
            let shared = shared.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(ms));
                let mut s = shared.lock().unwrap();
                for sess in s.sessions.values_mut() {
                    for dt in sess.subscribed.clone() {
                        sess.outbox.push(format!(
                            "42{NS},[\"{name}\",{{\"doctype\":\"{dt}\",\"docname\":\"e2e-1\",\"users\":[\"x\"]}}]"
                        ));
                    }
                }
            });
        }
        if let Some(ms) = mode.late_dup_ms {
            let shared = shared.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(ms));
                let mut s = shared.lock().unwrap();
                for sess in s.sessions.values_mut() {
                    for dt in sess.subscribed.clone() {
                        sess.outbox.push(format!(
                            "42{NS},[\"doc_update\",{{\"doctype\":\"{dt}\",\"modified\":\"2026-12-11 09:36:35.000000\",\"name\":\"e2e-1\"}}]"
                        ));
                    }
                }
            });
        }
        return Some((200, "{\"message\":\"ok\"}".to_owned()));
    }
    if !req.target.starts_with("/socket.io/") {
        return Some((404, String::new()));
    }
    s.origins
        .push(req.header("origin").unwrap_or("").to_owned());
    s.cookies
        .push(req.header("cookie").unwrap_or("").to_owned());
    let Some(sid) = sid_of(&req.target) else {
        // Handshake.
        s.next += 1;
        let sid = format!("S{}", s.next);
        s.sessions.insert(sid.clone(), Session::default());
        let open = json!({"sid": sid, "upgrades": ["websocket"], "pingInterval": mode.ping_interval_ms,
            "pingTimeout": 2000, "maxPayload": 1_000_000});
        return Some((200, format!("0{open}")));
    };
    if req.method == "GET" {
        return None;
    }
    if req.method != "POST" {
        return Some((400, String::new()));
    }
    let fetch_failed = req.body.split('\u{1e}').any(|p| p == format!("40{NS},"))
        && s.fetch_failed_sent < mode.fetch_failed_connects;
    if fetch_failed {
        s.fetch_failed_sent += 1;
    }
    let Some(sess) = s.sessions.get_mut(&sid) else {
        return Some((
            400,
            "{\"code\":1,\"message\":\"Session ID unknown\"}".to_owned(),
        ));
    };
    if sess.closed {
        return Some((400, String::new()));
    }
    for p in req.body.split('\u{1e}') {
        sess.posted.push(p.to_owned());
        if p == format!("40{NS},") {
            if fetch_failed {
                sess.outbox.push(format!(
                    "44{NS},{{\"message\":\"Unauthorized: TypeError: fetch failed\"}}"
                ));
            } else if mode.require_cookie && req.header("cookie").is_none() {
                sess.outbox
                    .push(format!("44{NS},{{\"message\":\"Missing cookie\"}}"));
            } else {
                if mode.ping_before_ack {
                    sess.outbox.push("2".to_owned());
                }
                sess.outbox.push(format!("40{NS},{{\"sid\":\"{sid}\"}}"));
            }
        } else if p == "3" {
            sess.pongs += 1;
        } else if p == "1" {
            sess.closed = true;
            sess.outbox.push("6".to_owned());
        } else if let Some(rest) = p.strip_prefix(&format!("42{NS},")) {
            let args: Vec<Value> = serde_json::from_str(rest).unwrap();
            match args.first().and_then(Value::as_str) {
                Some("ping") => sess.outbox.push(format!("42{NS},[\"pong\"]")),
                Some("doc_open") if mode.doc_viewers_on_open => {
                    let docname = args.get(2).and_then(Value::as_str).unwrap_or("").to_owned();
                    sess.outbox.push(format!(
                        "42{NS},[\"doc_viewers\",{{\"doctype\":\"KT Simple\",\"docname\":\"{docname}\",\"users\":[\"x\"]}}]"
                    ));
                }
                Some("doctype_subscribe") => {
                    let dt = args[1].as_str().unwrap().to_owned();
                    // An event that arrives before the trigger: the client must drop it.
                    sess.outbox.push(format!(
                        "42{NS},[\"list_update\",{{\"doctype\":\"{dt}\",\"name\":\"e2e-1\",\"user\":\"sebelum\"}}]"
                    ));
                    sess.subscribed.push(dt);
                }
                _ => {}
            }
        }
    }
    Some((200, "ok".to_owned()))
}

/// Polling GET: outbox contents if any; 400 when the session does not exist or is closed without data; ping on
/// timeout.
fn poll_once(shared: &Shared, sid: &str) -> Option<(u16, String)> {
    let mut s = shared.lock().unwrap();
    match s.sessions.get_mut(sid) {
        None => Some((400, String::new())),
        Some(sess) if !sess.outbox.is_empty() => {
            let joined = sess.outbox.join("\u{1e}");
            sess.outbox.clear();
            Some((200, joined))
        }
        Some(sess) if sess.closed => Some((400, String::new())),
        Some(_) => None,
    }
}

async fn handle(mut stream: TcpStream, shared: Shared, mode: Mode) {
    let Some(req) = read_req(&mut stream).await else {
        return;
    };
    if let Some((status, body)) = immediate(&shared, &req, mode) {
        respond(&mut stream, status, &body).await;
        return;
    }
    let sid = sid_of(&req.target).unwrap_or_default();
    let deadline = Instant::now() + Duration::from_millis(mode.ping_interval_ms);
    loop {
        if let Some((status, body)) = poll_once(&shared, &sid) {
            respond(&mut stream, status, &body).await;
            return;
        }
        if Instant::now() >= deadline {
            respond(&mut stream, 200, "2").await;
            return;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

async fn start(mode: Mode) -> (Target, Shared) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let shared: Shared = Arc::new(Mutex::new(Server::default()));
    let srv = shared.clone();
    tokio::spawn(async move {
        loop {
            let Ok((stream, _)) = listener.accept().await else {
                return;
            };
            tokio::spawn(handle(stream, srv.clone(), mode));
        }
    });
    let target = Target::new("fake", &format!("http://127.0.0.1:{port}"), HOST).unwrap();
    (target, shared)
}

fn ctx(target: &Target, cookie: Option<&str>) -> SideCtx {
    SideCtx {
        target: target.clone(),
        socket_cookie: cookie.map(str::to_owned),
        trigger: HttpRequest {
            method: "POST".into(),
            target: "/api/method/trigger".into(),
            headers: vec![("Accept".into(), "application/json".into())],
            body: Vec::new(),
        },
        timeout: Duration::from_secs(5),
    }
}

fn fast() -> Pacing {
    Pacing {
        subscribe_gap: Duration::from_millis(20),
        quiet: Some(Duration::from_millis(150)),
        connect_timeout: Duration::from_secs(3),
    }
}

fn step(expect: &[&str], matches: &[&str], within_ms: u64) -> RealtimeStep {
    RealtimeStep {
        as_user: None,
        subscribe: vec![vec![json!("doctype_subscribe"), json!("KT Simple")]],
        expect_events: expect.iter().map(|s| (*s).to_owned()).collect(),
        matches: matches.iter().map(|s| (*s).to_owned()).collect(),
        within_ms: Some(within_ms),
        require: Vec::new(),
        expect_none: false,
        forbid: Vec::new(),
        count: Default::default(),
    }
}

const KARAT: Mode = Mode {
    ping_before_ack: true,
    require_cookie: true,
    ping_interval_ms: 250,
    late_dup_ms: None,
    late_event: None,
    fetch_failed_connects: 0,
    doc_viewers_on_open: false,
};

#[tokio::test]
async fn realtime_step_filters_name_and_match() {
    let (target, shared) = start(KARAT).await;
    let started = Instant::now();
    let out = sio::run_step_with(
        &step(&["doc_update", "list_update"], &["e2e-1"], 5_000),
        &ctx(&target, Some("sid=abc")),
        fast(),
    )
    .await
    .unwrap();
    // Stops early after the quiet window, long before the within_ms of 5 seconds.
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "{:?}",
        started.elapsed()
    );
    assert_eq!(out.response.status, 200);
    assert_eq!(
        Value::Array(out.events),
        json!([
            {"event": "doc_update", "data": {"doctype": "KT Simple", "modified": "2026-12-11 09:36:34.016796", "name": "e2e-1"}},
            {"event": "list_update", "data": {"doctype": "KT Simple", "name": "e2e-1", "user": "Administrator"}},
        ])
    );
    let s = shared.lock().unwrap();
    // The ping before the ack is answered with `3`; the socket is closed with `41`, then `1`.
    let sess = s.sessions.get("S1").unwrap();
    assert!(sess.pongs >= 1);
    let posted: Vec<&str> = sess
        .posted
        .iter()
        .map(String::as_str)
        .filter(|p| *p != "3")
        .collect();
    assert_eq!(
        posted,
        [
            "40/site.test,",
            "42/site.test,[\"doctype_subscribe\",\"KT Simple\"]",
            "41/site.test,",
            "1",
        ]
    );
    // Origin is sent to match Host (the oracle's socket.io rejects a difference), the session cookie is used.
    assert!(s.origins.iter().all(|o| o.starts_with("http://site.test:")));
    assert!(s.cookies.iter().all(|c| c == "sid=abc"));
}

#[tokio::test]
async fn without_expect_events_waits_within_and_collects_all() {
    let (target, _shared) = start(KARAT).await;
    let started = Instant::now();
    let out = sio::run_step_with(&step(&[], &[], 400), &ctx(&target, Some("sid=abc")), fast())
        .await
        .unwrap();
    assert!(started.elapsed() >= Duration::from_millis(400));
    let names: Vec<&str> = out
        .events
        .iter()
        .map(|e| e["event"].as_str().unwrap())
        .collect();
    // The event before the trigger (user "sebelum") is dropped; after the trigger all are collected.
    assert_eq!(
        names,
        ["list_update", "doc_update", "list_update", "progress"]
    );
    assert!(out.events.iter().all(|e| e["data"]["user"] != "sebelum"));
}

#[tokio::test]
async fn guest_uses_sid_guest_cookie() {
    let (target, shared) = start(KARAT).await;
    let out = sio::run_step_with(
        &step(&["progress"], &[], 2_000),
        &ctx(&target, None),
        fast(),
    )
    .await
    .unwrap();
    assert_eq!(
        out.events,
        vec![json!({"event": "progress", "data": {"description": "e2e-1"}})]
    );
    assert!(
        shared
            .lock()
            .unwrap()
            .cookies
            .iter()
            .all(|c| c == sio::GUEST_COOKIE)
    );
}

#[tokio::test]
async fn rejected_connect_becomes_error() {
    let (target, _shared) = start(KARAT).await;
    let err = Socket::connect(
        &target,
        NS,
        Creds::default(),
        Duration::from_secs(2),
        Duration::from_secs(2),
    )
    .await
    .err()
    .unwrap();
    assert!(err.to_string().contains("refused"), "{err}");
}

#[tokio::test]
async fn ping_while_waiting_answered_and_socket_stays_alive() {
    let mode = Mode {
        ping_before_ack: false,
        require_cookie: false,
        ping_interval_ms: 60,
        late_dup_ms: None,
        late_event: None,
        fetch_failed_connects: 0,
        doc_viewers_on_open: false,
    };
    let (target, shared) = start(mode).await;
    let socket = Socket::connect(
        &target,
        NS,
        Creds::default(),
        Duration::from_secs(2),
        Duration::from_secs(2),
    )
    .await
    .unwrap();
    tokio::time::sleep(Duration::from_millis(400)).await;
    socket.emit(&[json!("ping")]).await.unwrap();
    let deadline = Instant::now() + Duration::from_secs(2);
    while socket.events().is_empty() && Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(socket.events()[0].event, "pong");
    assert!(socket.ended().is_none());
    socket.close().await;
    let s = shared.lock().unwrap();
    let sess = s.sessions.get("S1").unwrap();
    assert!(sess.pongs >= 3, "pong {}", sess.pongs);
    assert!(sess.closed);
}

/// Review G1 B-1: `require` fails per side when the event does not arrive within `within_ms`, even if both results
/// are equally empty; it passes when all names arrive.
#[tokio::test]
async fn require_fails_when_event_does_not_arrive() {
    let (target, _shared) = start(KARAT).await;
    let mut st = step(&["doc_update", "list_update"], &["e2e-1"], 600);
    st.require = vec!["doc_update".into(), "list_update".into()];
    let out = sio::run_step_with(&st, &ctx(&target, Some("sid=abc")), fast())
        .await
        .unwrap();
    assert_eq!(out.events.len(), 2);
    // Wrong `match`: no event passes the filter -> Err, not `[]`.
    let mut st = step(&["doc_update", "list_update"], &["bukan-dokumen-ini"], 400);
    st.require = vec!["list_update".into()];
    let started = Instant::now();
    let err = sio::run_step_with(&st, &ctx(&target, Some("sid=abc")), fast())
        .await
        .unwrap_err();
    assert!(started.elapsed() >= Duration::from_millis(400));
    assert!(
        err.contains("realtime require: events [list_update] did not arrive within 400 ms"),
        "{err}"
    );
    // Some arrive: only the missing names are listed.
    let mut st = step(&["doc_update", "docinfo_update"], &["e2e-1"], 400);
    st.require = vec!["doc_update".into(), "docinfo_update".into()];
    let err = sio::run_step_with(&st, &ctx(&target, Some("sid=abc")), fast())
        .await
        .unwrap_err();
    assert!(
        err.contains("events [docinfo_update] did not arrive"),
        "{err}"
    );
    assert!(err.contains("received: [doc_update]"), "{err}");
}

/// `count` keeps collection going past the quiet window (150 ms) until the number is reached: a duplicate event 350
/// ms later is collected too. One that never arrives fails the step on that side.
#[tokio::test]
async fn count_waits_for_all_events() {
    let mode = Mode {
        late_dup_ms: Some(350),
        ..KARAT
    };
    let counted = |n: usize| {
        let mut st = step(&["doc_update"], &["e2e-1"], 1_000);
        st.require = vec!["doc_update".into()];
        st.count = [("doc_update".to_owned(), n)].into_iter().collect();
        st
    };
    let (target, _shared) = start(mode).await;
    let out = sio::run_step_with(&counted(2), &ctx(&target, Some("sid=abc")), fast())
        .await
        .unwrap();
    assert_eq!(out.events.len(), 2, "{:?}", out.events);
    let (target, _shared) = start(mode).await;
    let err = sio::run_step_with(&counted(3), &ctx(&target, Some("sid=abc")), fast())
        .await
        .unwrap_err();
    assert!(
        err.starts_with("realtime count: [doc_update 2/3] within 1000 ms"),
        "{err}"
    );
}

/// Review G1 B-1: a negative `expect_none` step fails when an event passes the filter, and passes when there is
/// none.
#[tokio::test]
async fn expect_none_fails_when_event_arrives() {
    let (target, _shared) = start(KARAT).await;
    let mut st = step(&[], &["e2e-1"], 400);
    st.expect_none = true;
    let err = sio::run_step_with(&st, &ctx(&target, Some("sid=abc")), fast())
        .await
        .unwrap_err();
    assert!(err.starts_with("realtime expect_none:"), "{err}");
    let mut st = step(&[], &["bukan-dokumen-ini"], 400);
    st.expect_none = true;
    let out = sio::run_step_with(&st, &ctx(&target, Some("sid=abc")), fast())
        .await
        .unwrap();
    assert!(out.events.is_empty());
}

/// K-G2-10 (G2-fix): the default quiet window ([`sio::DEFAULT_QUIET_MS`] 500 ms) still catches a duplicate
/// `doc_update` that comes 350 ms after the expected event (within the old limit), so the comparison between the
/// sides sees it. A shortened window (150 ms) loses that event: the reason the default is not shortened without
/// evidence (handoff-g2fix.md, measured latencies of oracle and Karat). This test fails if `DEFAULT_QUIET_MS` is
/// lowered below ±400 ms (150 ms margin for scheduling jitter in both directions).
#[tokio::test]
async fn default_quiet_window_catches_late_duplicate_event() {
    let mode = Mode {
        late_dup_ms: Some(350),
        ..KARAT
    };
    let docs = |out: &karat_difftest::runner::RealtimeOutput| {
        out.events
            .iter()
            .filter(|e| e["event"] == "doc_update")
            .count()
    };
    let defaults = Pacing {
        subscribe_gap: Duration::from_millis(20),
        ..Pacing::default()
    };
    assert_eq!(
        defaults.quiet,
        Some(Duration::from_millis(sio::DEFAULT_QUIET_MS))
    );
    let (target, _shared) = start(mode).await;
    let out = sio::run_step_with(
        &step(&["doc_update"], &["e2e-1"], 5_000),
        &ctx(&target, Some("sid=abc")),
        defaults,
    )
    .await
    .unwrap();
    assert_eq!(docs(&out), 2, "{:?}", out.events);
    let (target, _shared) = start(mode).await;
    let short = Pacing {
        quiet: Some(Duration::from_millis(150)),
        ..defaults
    };
    let out = sio::run_step_with(
        &step(&["doc_update"], &["e2e-1"], 5_000),
        &ctx(&target, Some("sid=abc")),
        short,
    )
    .await
    .unwrap();
    assert_eq!(docs(&out), 1, "{:?}", out.events);
}

/// K-G3-7 (request R2 of handoff-s15.md): `forbid` together with `require`. A forbidden event that arrives late
/// (after the quiet window that normally stops collection, but still inside `within_ms`) is still detected and
/// fails the step on that side; a forbidden event after `within_ms` is not seen; without a forbidden event the step
/// passes and waits the full `within_ms`.
#[tokio::test]
async fn forbid_catches_late_forbidden_event() {
    let forbid_step = |within_ms: u64| {
        let mut st = step(&["list_update", "doc_viewers"], &["e2e-1"], within_ms);
        st.require = vec!["list_update".into()];
        st.forbid = vec!["doc_viewers".into()];
        st
    };
    // `doc_viewers` 600 ms after the trigger: long after the quiet window of 150 ms since the last `list_update`.
    let late = Mode {
        late_event: Some((600, "doc_viewers")),
        ..KARAT
    };
    let (target, _shared) = start(late).await;
    let err = sio::run_step_with(&forbid_step(1_500), &ctx(&target, Some("sid=abc")), fast())
        .await
        .unwrap_err();
    assert!(
        err.starts_with("realtime forbid: forbidden events [doc_viewers] arrived within 1500 ms"),
        "{err}"
    );
    assert!(
        err.contains("received: [list_update, doc_viewers]"),
        "{err}"
    );

    // Forbidden event after `within_ms`: outside the window, the step passes.
    let (target, _shared) = start(late).await;
    let out = sio::run_step_with(&forbid_step(500), &ctx(&target, Some("sid=abc")), fast())
        .await
        .unwrap();
    assert!(
        out.events.iter().all(|e| e["event"] == "list_update"),
        "{:?}",
        out.events
    );

    // Without a forbidden event: passes, and collection does not stop early although `require` is already satisfied.
    let (target, _shared) = start(KARAT).await;
    let started = Instant::now();
    let out = sio::run_step_with(&forbid_step(900), &ctx(&target, Some("sid=abc")), fast())
        .await
        .unwrap();
    assert!(started.elapsed() >= Duration::from_millis(900));
    assert!(!out.events.is_empty());

    // The early stop is switched off by `forbid` itself, not only by incomplete `expect_events`: without
    // `expect_events` that include the forbidden name (a shape the schema rejects, built directly here) collection
    // still waits the full time, and a prohibition whose name is filtered out never fails.
    let (target, _shared) = start(late).await;
    let mut st = step(&["list_update"], &["e2e-1"], 900);
    st.require = vec!["list_update".into()];
    st.forbid = vec!["doc_viewers".into()];
    let started = Instant::now();
    sio::run_step_with(&st, &ctx(&target, Some("sid=abc")), fast())
        .await
        .unwrap();
    assert!(started.elapsed() >= Duration::from_millis(900));

    // A forbidden event that arrives right along with the required events (shape of doc_list_update#4: `doc_update`
    // for user_perm).
    let (target, _shared) = start(KARAT).await;
    let mut st = step(&["doc_update", "list_update"], &["e2e-1"], 600);
    st.require = vec!["list_update".into()];
    st.forbid = vec!["doc_update".into()];
    let err = sio::run_step_with(&st, &ctx(&target, Some("sid=abc")), fast())
        .await
        .unwrap_err();
    assert!(
        err.starts_with("realtime forbid: forbidden events [doc_update]"),
        "{err}"
    );
}

/// Review G4 C-1: `forbid [doc_viewers]` with `doc_open` in `subscribe` (shape of `desk/limited/realtime_doc`
/// #2/#4). A server that answers `doc_open` with `doc_viewers` (skip-self regression) now fails the step even
/// though the event arrives before the trigger; without that event the step passes and `require` is still counted
/// from events after the trigger.
#[tokio::test]
async fn forbid_catches_subscribe_phase_event() {
    let viewers_step = || {
        let mut st = step(&["list_update", "doc_viewers"], &["e2e-1"], 600);
        st.subscribe = vec![
            vec![json!("doctype_subscribe"), json!("KT Simple")],
            vec![json!("doc_open"), json!("KT Simple"), json!("e2e-1")],
        ];
        st.require = vec!["list_update".into()];
        st.forbid = vec!["doc_viewers".into()];
        st
    };
    let regress = Mode {
        doc_viewers_on_open: true,
        ..KARAT
    };
    let (target, shared) = start(regress).await;
    let err = sio::run_step_with(&viewers_step(), &ctx(&target, Some("sid=abc")), fast())
        .await
        .unwrap_err();
    assert!(
        err.starts_with(
            "realtime forbid: forbidden events [doc_viewers] arrived in the subscribe phase before the trigger"
        ),
        "{err}"
    );
    assert!(
        shared
            .lock()
            .unwrap()
            .sessions
            .values()
            .any(|s| s.posted.iter().any(|p| p.contains("\"doc_open\""))),
        "doc_open was sent"
    );

    // Without the regression: passes; the `list_update` "sebelum" from doctype_subscribe (subscribe phase) is neither
    // counted for `require` nor compared.
    let (target, _shared) = start(KARAT).await;
    let out = sio::run_step_with(&viewers_step(), &ctx(&target, Some("sid=abc")), fast())
        .await
        .unwrap();
    assert!(
        out.events.iter().all(|e| e["data"]["user"] != "sebelum"),
        "{:?}",
        out.events
    );
    assert!(out.events.iter().any(|e| e["event"] == "list_update"));
}

/// G4 dress rehearsal: an oracle CONNECT rejected with `Unauthorized: TypeError: fetch failed` (loopback transport
/// error of `realtime/middlewares/authenticate.js`, not an authentication decision) is retried at most
/// `CONNECT_TRANSIENT_ATTEMPTS` times before the subscribes and the trigger; other rejections are not retried.
#[tokio::test]
async fn connect_fetch_failed_retried_other_rejections_not() {
    let mut st = step(&["list_update"], &["e2e-1"], 1_000);
    st.require = vec!["list_update".into()];
    // Two transport rejections, then success: the step passes with the events of one socket session.
    let mode = Mode {
        fetch_failed_connects: sio::CONNECT_TRANSIENT_ATTEMPTS - 1,
        ..KARAT
    };
    let (target, shared) = start(mode).await;
    let out = sio::run_step_with(&st, &ctx(&target, Some("sid=abc")), fast())
        .await
        .unwrap();
    assert!(!out.events.is_empty());
    assert_eq!(
        shared.lock().unwrap().fetch_failed_sent,
        sio::CONNECT_TRANSIENT_ATTEMPTS - 1
    );
    // Transport rejections that never stop: fails after the attempt limit.
    let mode = Mode {
        fetch_failed_connects: sio::CONNECT_TRANSIENT_ATTEMPTS,
        ..KARAT
    };
    let (target, shared) = start(mode).await;
    let err = sio::run_step_with(&st, &ctx(&target, Some("sid=abc")), fast())
        .await
        .unwrap_err();
    assert!(err.contains("TypeError: fetch failed"), "{err}");
    assert_eq!(
        shared.lock().unwrap().fetch_failed_sent,
        sio::CONNECT_TRANSIENT_ATTEMPTS
    );
    // An authentication rejection is not a transport error: not retried.
    let rejected = sio::SioError::ConnectRejected {
        ns: NS.into(),
        data: "{\"message\":\"Unauthorized: Error: invalid session\"}".into(),
    };
    assert!(!sio::transient_connect_rejection(&rejected));
    let transient = sio::SioError::ConnectRejected {
        ns: NS.into(),
        data: "{\"message\":\"Unauthorized: TypeError: fetch failed\"}".into(),
    };
    assert!(sio::transient_connect_rejection(&transient));
}
