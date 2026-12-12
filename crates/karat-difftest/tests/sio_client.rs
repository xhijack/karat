//! Uji klien socket.io polling H4 (`karat_difftest::sio`, docs/m4/plan.md S4) terhadap server engine.io v4 tiruan di
//! loopback: handshake, CONNECT dengan ping sebelum ack (perilaku Karat, acceptance.md jebakan 12), ack, emit
//! subscribe, balasan ping, saringan `expect_events`/`match`, event sebelum pemicu dibuang, penolakan CONNECT, dan
//! penutupan (`41` lalu `1`). Tanpa oracle dan tanpa DB: jalan di `make check`.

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

/// Perilaku server tiruan.
#[derive(Clone, Copy)]
struct Mode {
    /// Kirim ping engine.io sebelum ack CONNECT (Karat).
    ping_before_ack: bool,
    /// Tolak CONNECT dengan `44` (cookie hilang).
    require_cookie: bool,
    /// `pingInterval` (ms): GET tanpa data menunggu selama ini lalu dijawab ping `2`.
    ping_interval_ms: u64,
    /// Pemicu juga mengirim `doc_update` ganda yang terlambat sekian ms (K-G2-10: event ekstra terlambat).
    late_dup_ms: Option<u64>,
    /// Pemicu juga mengirim event bernama ini (dokumen `e2e-1`) yang terlambat sekian ms (K-G3-7: event terlarang
    /// yang datang sesudah jendela tenang).
    late_event: Option<(u64, &'static str)>,
    /// Tolak sekian CONNECT pertama dengan `44` "Unauthorized: TypeError: fetch failed" (galat transport loopback
    /// `authenticate.js` oracle, gladi resik G4).
    fetch_failed_connects: u32,
    /// Jawab `doc_open` dengan `doc_viewers` (regresi "dont send update to self" `realtime/handlers.js:
    /// notify_subscribed_doc_users`; review G4 C-1): event terlarang yang lahir di fase subscribe.
    doc_viewers_on_open: bool,
}

#[derive(Default)]
struct Session {
    outbox: Vec<String>,
    closed: bool,
    subscribed: Vec<String>,
    /// Semua paket yang di-POST klien, berurutan.
    posted: Vec<String>,
    pongs: usize,
}

#[derive(Default)]
struct Server {
    sessions: HashMap<String, Session>,
    next: u32,
    /// Header `Origin` dan `Cookie` yang terlihat di request socket.
    origins: Vec<String>,
    cookies: Vec<String>,
    /// CONNECT yang sudah ditolak "fetch failed".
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

/// Respons langsung (bukan long-poll) untuk request `req`; `None` = GET polling yang harus menunggu data.
fn immediate(shared: &Shared, req: &Req, mode: Mode) -> Option<(u16, String)> {
    let mut s = shared.lock().unwrap();
    if req.target.starts_with("/api/method/trigger") {
        // Pemicu: event untuk doctype yang di-subscribe, ditambah event agen lain (nama berbeda) dan event yang
        // tidak diminta (`progress`). Dikirim sebelum respons, seperti oracle (realtime.md 0 butir 3).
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
                    // Event yang tiba sebelum pemicu: harus dibuang klien.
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

/// GET polling: isi outbox bila ada; 400 bila sesi tidak ada atau sudah ditutup tanpa data; ping saat habis waktu.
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
    let target = Target::new("tiruan", &format!("http://127.0.0.1:{port}"), HOST).unwrap();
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
async fn langkah_realtime_menyaring_nama_dan_match() {
    let (target, shared) = start(KARAT).await;
    let started = Instant::now();
    let out = sio::run_step_with(
        &step(&["doc_update", "list_update"], &["e2e-1"], 5_000),
        &ctx(&target, Some("sid=abc")),
        fast(),
    )
    .await
    .unwrap();
    // Berhenti dini setelah jendela tenang, jauh sebelum within_ms 5 detik.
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
    // Ping sebelum ack dibalas `3`; socket ditutup `41` lalu `1`.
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
    // Origin dikirim sesuai Host (socket.io oracle menolak bila berbeda), cookie sesi dipakai.
    assert!(s.origins.iter().all(|o| o.starts_with("http://site.test:")));
    assert!(s.cookies.iter().all(|c| c == "sid=abc"));
}

#[tokio::test]
async fn tanpa_expect_events_menunggu_within_dan_mengumpulkan_semua() {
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
    // Event sebelum pemicu (user "sebelum") dibuang; sesudah pemicu semua dikumpulkan.
    assert_eq!(
        names,
        ["list_update", "doc_update", "list_update", "progress"]
    );
    assert!(out.events.iter().all(|e| e["data"]["user"] != "sebelum"));
}

#[tokio::test]
async fn guest_memakai_cookie_sid_guest() {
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
async fn connect_ditolak_menjadi_error() {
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
    assert!(err.to_string().contains("ditolak"), "{err}");
}

#[tokio::test]
async fn ping_saat_menunggu_dibalas_dan_socket_tetap_hidup() {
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

/// Review G1 B-1: `require` gagal per sisi bila event tidak tiba dalam `within_ms`, walau hasilnya kosong yang "sama";
/// lulus bila semua nama tiba.
#[tokio::test]
async fn require_gagal_bila_event_tidak_tiba() {
    let (target, _shared) = start(KARAT).await;
    let mut st = step(&["doc_update", "list_update"], &["e2e-1"], 600);
    st.require = vec!["doc_update".into(), "list_update".into()];
    let out = sio::run_step_with(&st, &ctx(&target, Some("sid=abc")), fast())
        .await
        .unwrap();
    assert_eq!(out.events.len(), 2);
    // `match` salah: tidak ada event yang lolos saringan -> Err, bukan `[]`.
    let mut st = step(&["doc_update", "list_update"], &["bukan-dokumen-ini"], 400);
    st.require = vec!["list_update".into()];
    let started = Instant::now();
    let err = sio::run_step_with(&st, &ctx(&target, Some("sid=abc")), fast())
        .await
        .unwrap_err();
    assert!(started.elapsed() >= Duration::from_millis(400));
    assert!(
        err.contains("realtime require: event [list_update] tidak tiba dalam 400 ms"),
        "{err}"
    );
    // Sebagian tiba: nama yang hilang saja yang disebut.
    let mut st = step(&["doc_update", "docinfo_update"], &["e2e-1"], 400);
    st.require = vec!["doc_update".into(), "docinfo_update".into()];
    let err = sio::run_step_with(&st, &ctx(&target, Some("sid=abc")), fast())
        .await
        .unwrap_err();
    assert!(err.contains("event [docinfo_update] tidak tiba"), "{err}");
    assert!(err.contains("diterima: [doc_update]"), "{err}");
}

/// Review G1 B-1: langkah negatif `expect_none` gagal bila ada event yang lolos saringan, lulus bila tidak ada.
#[tokio::test]
async fn expect_none_gagal_bila_ada_event() {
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

/// K-G2-10 (G2-fix): jendela tenang bawaan ([`sio::DEFAULT_QUIET_MS`] 500 ms) tetap menangkap `doc_update` ganda yang
/// terlambat 350 ms sesudah event yang diharapkan (di dalam batas lama), sehingga perbandingan antarsisi melihatnya.
/// Jendela yang dipendekkan (150 ms) kehilangan event itu: alasan bawaan tidak dipendekkan tanpa bukti
/// (handoff-g2fix.md, latensi terukur oracle dan Karat). Uji ini gagal bila `DEFAULT_QUIET_MS` diturunkan di bawah
/// ±400 ms (margin 150 ms untuk jitter penjadwalan di kedua arah).
#[tokio::test]
async fn jendela_tenang_bawaan_menangkap_event_ganda_terlambat() {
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
    let bawaan = Pacing {
        subscribe_gap: Duration::from_millis(20),
        ..Pacing::default()
    };
    assert_eq!(
        bawaan.quiet,
        Some(Duration::from_millis(sio::DEFAULT_QUIET_MS))
    );
    let (target, _shared) = start(mode).await;
    let out = sio::run_step_with(
        &step(&["doc_update"], &["e2e-1"], 5_000),
        &ctx(&target, Some("sid=abc")),
        bawaan,
    )
    .await
    .unwrap();
    assert_eq!(docs(&out), 2, "{:?}", out.events);
    let (target, _shared) = start(mode).await;
    let pendek = Pacing {
        quiet: Some(Duration::from_millis(150)),
        ..bawaan
    };
    let out = sio::run_step_with(
        &step(&["doc_update"], &["e2e-1"], 5_000),
        &ctx(&target, Some("sid=abc")),
        pendek,
    )
    .await
    .unwrap();
    assert_eq!(docs(&out), 1, "{:?}", out.events);
}

/// K-G3-7 (permintaan R2 handoff-s15.md): `forbid` bersama `require`. Event terlarang yang datang terlambat (sesudah
/// jendela tenang yang biasanya menghentikan pengumpulan, tetapi masih di dalam `within_ms`) tetap terdeteksi dan
/// menggagalkan langkah di sisi itu; event terlarang sesudah `within_ms` tidak terlihat; tanpa event terlarang langkah
/// lulus dan menunggu `within_ms` penuh.
#[tokio::test]
async fn forbid_menangkap_event_terlarang_yang_terlambat() {
    let forbid_step = |within_ms: u64| {
        let mut st = step(&["list_update", "doc_viewers"], &["e2e-1"], within_ms);
        st.require = vec!["list_update".into()];
        st.forbid = vec!["doc_viewers".into()];
        st
    };
    // `doc_viewers` 600 ms sesudah pemicu: jauh sesudah jendela tenang 150 ms sejak `list_update` terakhir.
    let late = Mode {
        late_event: Some((600, "doc_viewers")),
        ..KARAT
    };
    let (target, _shared) = start(late).await;
    let err = sio::run_step_with(&forbid_step(1_500), &ctx(&target, Some("sid=abc")), fast())
        .await
        .unwrap_err();
    assert!(
        err.starts_with("realtime forbid: event terlarang [doc_viewers] tiba dalam 1500 ms"),
        "{err}"
    );
    assert!(
        err.contains("diterima: [list_update, doc_viewers]"),
        "{err}"
    );

    // Event terlarang sesudah `within_ms`: di luar jendela, langkah lulus.
    let (target, _shared) = start(late).await;
    let out = sio::run_step_with(&forbid_step(500), &ctx(&target, Some("sid=abc")), fast())
        .await
        .unwrap();
    assert!(
        out.events.iter().all(|e| e["event"] == "list_update"),
        "{:?}",
        out.events
    );

    // Tanpa event terlarang: lulus, dan pengumpulan tidak berhenti dini walau `require` sudah terpenuhi.
    let (target, _shared) = start(KARAT).await;
    let started = Instant::now();
    let out = sio::run_step_with(&forbid_step(900), &ctx(&target, Some("sid=abc")), fast())
        .await
        .unwrap();
    assert!(started.elapsed() >= Duration::from_millis(900));
    assert!(!out.events.is_empty());

    // Berhenti dini dimatikan oleh `forbid` sendiri, bukan hanya oleh `expect_events` yang belum lengkap: tanpa
    // `expect_events` yang memuat nama terlarang (bentuk yang ditolak skema, dibangun langsung di sini) pengumpulan
    // tetap menunggu penuh, dan larangan yang namanya disaring tidak pernah gagal.
    let (target, _shared) = start(late).await;
    let mut st = step(&["list_update"], &["e2e-1"], 900);
    st.require = vec!["list_update".into()];
    st.forbid = vec!["doc_viewers".into()];
    let started = Instant::now();
    sio::run_step_with(&st, &ctx(&target, Some("sid=abc")), fast())
        .await
        .unwrap();
    assert!(started.elapsed() >= Duration::from_millis(900));

    // Event terlarang yang langsung tiba bersama event wajib (bentuk doc_list_update#4: `doc_update` untuk user_perm).
    let (target, _shared) = start(KARAT).await;
    let mut st = step(&["doc_update", "list_update"], &["e2e-1"], 600);
    st.require = vec!["list_update".into()];
    st.forbid = vec!["doc_update".into()];
    let err = sio::run_step_with(&st, &ctx(&target, Some("sid=abc")), fast())
        .await
        .unwrap_err();
    assert!(
        err.starts_with("realtime forbid: event terlarang [doc_update]"),
        "{err}"
    );
}

/// Review G4 C-1: `forbid [doc_viewers]` dengan `doc_open` di `subscribe` (bentuk `desk/limited/realtime_doc` #2/#4).
/// Server yang menjawab `doc_open` dengan `doc_viewers` (regresi skip-self) kini menggagalkan langkah walau event itu
/// tiba sebelum pemicu; tanpa event itu langkah lulus dan `require` tetap dihitung dari event sesudah pemicu.
#[tokio::test]
async fn forbid_menangkap_event_fase_subscribe() {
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
            "realtime forbid: event terlarang [doc_viewers] tiba di fase subscribe sebelum pemicu"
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
        "doc_open dikirim"
    );

    // Tanpa regresi: lulus; `list_update` "sebelum" dari doctype_subscribe (fase subscribe) tidak dihitung `require`
    // maupun dibandingkan.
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

/// Gladi resik G4: CONNECT oracle ditolak `Unauthorized: TypeError: fetch failed` (galat transport loopback
/// `realtime/middlewares/authenticate.js`, bukan keputusan autentikasi) diulang paling banyak
/// `CONNECT_TRANSIENT_ATTEMPTS` kali sebelum subscribe dan pemicu; penolakan lain tidak diulang.
#[tokio::test]
async fn connect_fetch_failed_diulang_penolakan_lain_tidak() {
    let mut st = step(&["list_update"], &["e2e-1"], 1_000);
    st.require = vec!["list_update".into()];
    // Dua penolakan transport lalu sukses: langkah lulus dengan event dari satu sesi socket.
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
    // Penolakan transport yang terus-menerus: gagal sesudah batas percobaan.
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
    // Penolakan autentikasi bukan galat transport: tidak diulang.
    let rejected = sio::SioError::ConnectRejected {
        ns: NS.into(),
        data: "{\"message\":\"Unauthorized: Error: sesi tidak sah\"}".into(),
    };
    assert!(!sio::transient_connect_rejection(&rejected));
    let transient = sio::SioError::ConnectRejected {
        ns: NS.into(),
        data: "{\"message\":\"Unauthorized: TypeError: fetch failed\"}".into(),
    };
    assert!(sio::transient_connect_rejection(&transient));
}
