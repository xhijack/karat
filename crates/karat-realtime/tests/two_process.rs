//! Realtime across processes and across sites (R12/R13, M4-D10, DEV-33): two Karat "processes" (two `AppState`s, each
//! with its own `Sites` registry, Redis connection, `Realtime`, and `*|events` bridge) serve two sites with the same DB
//! on ephemeral TCP ports. The Socket.IO polling client is written on raw TCP.
//!
//! - An event published by process 1 (`RedisSink`, channel `<db_name>|events`) reaches a socket of process 2 in a room
//!   that it joined through the loopback permission check (`doctype_subscribe`, `doc_subscribe`), only in the namespace
//!   of that site.
//! - A message without a room reaches all namespaces with the same DB; channels of other DBs are dropped.
//! - Permission check per subscribe (`user_perm` is rejected for a document outside the User Permission).
//! - `doc_viewers` only counts sockets of the same process (DEV-33), connection order, and "dont send update to self".
//! - After logout the old socket still receives events of its old rooms; a new subscribe is checked as Guest.
//!
//! ```text
//! KARAT_DB=karat_x KARAT_SITES_DIR=var/sites-x scripts/karat-env.sh
//! KARAT_TEST_SITES=$PWD/var/sites-x cargo test -p karat-realtime --test two_process
//! ```
//!
//! Without `KARAT_TEST_SITES` this test is skipped. The test sites have random names (`rt<hex>-a.localhost`,
//! `rt<hex>-b.localhost`), so their namespaces do not collide with other instances that use the same DB and Redis; the
//! channel prefix stays `db_name` (M4-D10). The Administrator login adds one `tabSessions` row (logout at the end).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use karat_core::{BoxFuture, Ctx};
use karat_http::{AppConfig, AppState, Registry, WebMatch};
use karat_realtime::{Realtime, RealtimeConfig, RedisSink};
use serde_json::{Value as Json, json};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

const LIMITED: &str = "token ktlimitedkey001:ktlimitedsec001";
const PERM: &str = "token ktpermkey000001:ktpermsec000001";

/// One Karat test process.
struct Proc {
    state: AppState,
    rt: Realtime,
    port: u16,
    server: tokio::task::JoinHandle<()>,
}

impl Drop for Proc {
    fn drop(&mut self) {
        self.server.abort();
    }
}

/// Website renderer for tests (`WebMatch::Any` is required): D-4 web page.
fn web_any<'a>(
    ctx: &'a mut Ctx,
) -> BoxFuture<'a, Result<axum::response::Response, karat_core::FrappeError>> {
    Box::pin(async move { Err(ctx.not_implemented("test web page")) })
}

async fn start(sites: &Path) -> Proc {
    let mut reg = Registry::new();
    karat_auth::register(&mut reg);
    reg.perm_bridge(std::sync::Arc::new(karat_perm::Bridge));
    karat_realtime::register(&mut reg);
    reg.web(WebMatch::Any, web_any);
    let state = AppState::new(
        AppConfig {
            sites: sites.to_owned(),
            server_name: "127.0.0.1".into(),
            db_max_connections: 4,
            ..AppConfig::default()
        },
        reg,
    )
    .unwrap();
    let rt = Realtime::new(RealtimeConfig {
        ping_interval: Duration::from_millis(400),
        ..RealtimeConfig::default()
    })
    .unwrap();
    rt.start_bridge(&state);
    let router = karat_http::app(state.clone(), vec![rt.routes()]);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(async move {
        let _ = axum::serve(listener, router).await;
    });
    Proc {
        state,
        rt,
        port,
        server,
    }
}

/// Raw HTTP/1.1 with `Connection: close`: (status, lower-case headers, body).
async fn http(
    port: u16,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: &str,
) -> (u16, Vec<(String, String)>, String) {
    let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let mut req = format!("{method} {path} HTTP/1.1\r\nconnection: close\r\n");
    for (k, v) in headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    req.push_str(&format!("content-length: {}\r\n\r\n{body}", body.len()));
    s.write_all(req.as_bytes()).await.unwrap();
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).await.unwrap();
    let text = String::from_utf8_lossy(&raw).into_owned();
    let (head, rest) = text.split_once("\r\n\r\n").unwrap();
    let mut lines = head.split("\r\n");
    let status = lines
        .next()
        .unwrap()
        .split(' ')
        .nth(1)
        .unwrap()
        .parse()
        .unwrap();
    let hdrs: Vec<(String, String)> = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_owned()))
        .collect();
    let chunked = hdrs
        .iter()
        .any(|(k, v)| k == "transfer-encoding" && v.contains("chunked"));
    let body = if chunked {
        dechunk(rest)
    } else {
        rest.to_owned()
    };
    (status, hdrs, body)
}

fn dechunk(mut rest: &str) -> String {
    let mut out = String::new();
    while let Some((size, tail)) = rest.split_once("\r\n") {
        let n = usize::from_str_radix(size.trim(), 16).unwrap_or(0);
        if n == 0 {
            break;
        }
        out.push_str(&tail[..n]);
        rest = &tail[n + 2..];
    }
    out
}

/// Minimal Socket.IO polling client.
struct Sock {
    port: u16,
    site: String,
    ns: String,
    sid: String,
    cred: (&'static str, String),
    seq: std::cell::Cell<u32>,
}

impl Sock {
    fn headers(&self) -> Vec<(&str, &str)> {
        vec![
            ("host", self.site.as_str()),
            (self.cred.0, self.cred.1.as_str()),
        ]
    }

    fn url(&self) -> String {
        let n = self.seq.get() + 1;
        self.seq.set(n);
        format!(
            "/socket.io/?EIO=4&transport=polling&t=x{n}&sid={}",
            self.sid
        )
    }

    async fn connect(port: u16, site: &str, cred: (&'static str, String)) -> Sock {
        let h = [("host", site), (cred.0, cred.1.as_str())];
        let (status, _, open) = http(
            port,
            "GET",
            "/socket.io/?EIO=4&transport=polling&t=o",
            &h,
            "",
        )
        .await;
        assert_eq!(status, 200, "{open}");
        let v: Json = serde_json::from_str(open.trim_start_matches('0')).unwrap();
        let sock = Sock {
            port,
            site: site.to_owned(),
            ns: format!("/{site}"),
            sid: v["sid"].as_str().unwrap().to_owned(),
            cred,
            seq: std::cell::Cell::new(0),
        };
        sock.post(&format!("40{},", sock.ns)).await;
        let packets = sock
            .until(|p| p.starts_with("40") || p.starts_with("44"))
            .await;
        assert!(
            packets
                .iter()
                .any(|p| p.starts_with(&format!("40{},", sock.ns))),
            "{packets:?}"
        );
        sock
    }

    async fn post(&self, payload: &str) {
        let (status, _, body) =
            http(self.port, "POST", &self.url(), &self.headers(), payload).await;
        assert_eq!((status, body.as_str()), (200, "ok"));
    }

    async fn emit(&self, args: Json) {
        self.post(&format!("42{},{args}", self.ns)).await;
    }

    /// One long-poll; the engine.io ping is answered with `3`, other packets are returned.
    async fn poll(&self) -> Vec<String> {
        let (status, _, body) = http(self.port, "GET", &self.url(), &self.headers(), "").await;
        assert_eq!(status, 200, "{body}");
        let mut out = Vec::new();
        for p in body.split('\u{1e}').filter(|p| !p.is_empty()) {
            if p == "2" {
                self.post("3").await;
            } else {
                out.push(p.to_owned());
            }
        }
        out
    }

    /// Poll until there is a packet that satisfies `want` (10 seconds at most).
    async fn until(&self, want: impl Fn(&str) -> bool) -> Vec<String> {
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut all = Vec::new();
        while Instant::now() < deadline {
            all.extend(self.poll().await);
            if all.iter().any(|p| want(p)) {
                return all;
            }
        }
        panic!("the expected packet did not arrive: {all:?}");
    }

    /// All packets during `dur`.
    async fn collect(&self, dur: Duration) -> Vec<String> {
        let deadline = Instant::now() + dur;
        let mut all = Vec::new();
        while Instant::now() < deadline {
            all.extend(self.poll().await);
        }
        all
    }

    async fn close(&self) {
        self.post("1").await;
    }
}

/// Wait until `n` sockets of process `rt` in the namespace `ns` are in `room` (the join happens after the permission
/// loopback).
async fn wait_room(rt: &Realtime, ns: &str, room: &str, n: usize) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let count = rt
            .io()
            .of(ns)
            .map(|op| op.within(room.to_owned()).sockets().len())
            .unwrap_or(0);
        if count == n {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "room {room} in {ns}: {count} sockets, not {n}"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

fn events<'a>(packets: &'a [String], ns: &str, event: &str) -> Vec<&'a str> {
    let prefix = format!("42{ns},[\"{event}\"");
    packets
        .iter()
        .filter(|p| p.starts_with(&prefix))
        .map(String::as_str)
        .collect()
}

/// Temporary sites: `common_site_config.json` and two sites that copy the `site_config.json` of the test site (same
/// DB).
fn make_sites(src: &Path, tag: &str) -> (PathBuf, String, String) {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("karat-rt-two-{tag}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::copy(
        src.join("common_site_config.json"),
        dir.join("common_site_config.json"),
    )
    .unwrap();
    let base = src.join("karat.localhost").join("site_config.json");
    let a = format!("rt{tag}-a.localhost");
    let b = format!("rt{tag}-b.localhost");
    for site in [&a, &b] {
        std::fs::create_dir_all(dir.join(site)).unwrap();
        std::fs::copy(&base, dir.join(site).join("site_config.json")).unwrap();
    }
    (dir, a, b)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn events_across_processes_and_sites() {
    let Some(src) = std::env::var("KARAT_TEST_SITES").ok().map(PathBuf::from) else {
        return;
    };
    let tag = format!("{:08x}", rand_u32());
    let (dir, site_a, site_b) = make_sites(&src, &tag);
    let (ns_a, ns_b) = (format!("/{site_a}"), format!("/{site_b}"));
    let p1 = start(&dir).await;
    let p2 = start(&dir).await;

    // Administrator through login (both processes share the session through the DB and Redis).
    let (status, hdrs, body) = http(
        p1.port,
        "POST",
        "/api/method/login",
        &[("host", &site_a), ("content-type", "application/json")],
        r#"{"usr":"Administrator","pwd":"admin"}"#,
    )
    .await;
    assert_eq!(status, 200, "{body}");
    let sid = hdrs
        .iter()
        .filter(|(k, _)| k == "set-cookie")
        .find_map(|(_, v)| v.strip_prefix("sid="))
        .and_then(|v| v.split(';').next())
        .unwrap()
        .to_owned();
    let admin = || ("cookie", format!("sid={sid}"));

    // --- Events across processes: subscribe in process 2, publish from process 1.
    let lim_a2 = Sock::connect(p2.port, &site_a, ("authorization", LIMITED.into())).await;
    let lim_b2 = Sock::connect(p2.port, &site_b, ("authorization", LIMITED.into())).await;
    let perm_a2 = Sock::connect(p2.port, &site_a, ("authorization", PERM.into())).await;
    lim_a2.emit(json!(["doctype_subscribe", "KT Simple"])).await;
    lim_b2.emit(json!(["doctype_subscribe", "KT Simple"])).await;
    perm_a2
        .emit(json!(["doc_subscribe", "KT Simple", "kt-simple-seed-2"]))
        .await;
    perm_a2
        .emit(json!(["doc_subscribe", "KT Simple", "kt-simple-seed-1"]))
        .await;
    wait_room(&p2.rt, &ns_a, "doctype:KT Simple", 1).await;
    wait_room(&p2.rt, &ns_b, "doctype:KT Simple", 1).await;
    wait_room(&p2.rt, &ns_a, "doc:KT Simple/kt-simple-seed-1", 1).await;
    // The permission is checked per subscribe: user_perm may not read kt-simple-seed-2 (User Permission).
    wait_room(&p2.rt, &ns_a, "doc:KT Simple/kt-simple-seed-2", 0).await;

    let deadline = Instant::now() + Duration::from_secs(10);
    while p1.rt.bridge_connects() == 0 || p2.rt.bridge_connects() == 0 {
        assert!(
            Instant::now() < deadline,
            "the bridge did not connect to Redis"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let site1 = p1.state.sites.get(&site_a).await.unwrap();
    let sink = RedisSink::default();
    let marker = format!("rt-{tag}");
    sink.emit_via_redis(
        &site1,
        "list_update",
        &json!({"user": "Administrator", "name": marker, "doctype": "KT Simple"}),
        "doctype:KT Simple",
    )
    .await;
    for name in ["kt-simple-seed-2", "kt-simple-seed-1"] {
        sink.emit_via_redis(
            &site1,
            "doc_update",
            &json!({"name": name, "doctype": "KT Simple", "modified": marker}),
            &format!("doc:KT Simple/{name}"),
        )
        .await;
    }
    let got = lim_a2.until(|p| p.contains(&marker)).await;
    assert_eq!(
        events(&got, &ns_a, "list_update"),
        [format!(
            r#"42{ns_a},["list_update",{{"doctype":"KT Simple","name":"{marker}","user":"Administrator"}}]"#
        )]
    );
    let got = perm_a2.until(|p| p.contains(&marker)).await;
    assert_eq!(
        events(&got, &ns_a, "doc_update"),
        [format!(
            r#"42{ns_a},["doc_update",{{"doctype":"KT Simple","modified":"{marker}","name":"kt-simple-seed-1"}}]"#
        )]
    );
    // Another site on the same DB does not receive events for the rooms of site A.
    let got = lim_b2.collect(Duration::from_millis(900)).await;
    assert!(got.iter().all(|p| !p.contains(&marker)), "{got:?}");

    // --- Without a room: all namespaces with the same DB; channels of other DBs are dropped.
    let redis_queue = site1.config.str("redis_queue").unwrap().to_owned();
    let raw = karat_db::cache::RedisBackend::new(&redis_queue);
    let db = site1.cache.db_name().to_owned();
    let payload = json!({"event": "build_event", "message": {"m": marker}, "namespace": site_a, "room": null});
    use karat_core::cache::CacheBackend;
    raw.publish(&format!("karat_lain_{tag}|events"), &payload.to_string())
        .await
        .unwrap();
    raw.publish(&format!("{db}|events"), &payload.to_string())
        .await
        .unwrap();
    let want = format!(r#"["build_event",{{"m":"{marker}"}}]"#);
    let got = lim_b2.until(|p| p.contains(&want)).await;
    assert_eq!(events(&got, &ns_b, "build_event").len(), 1, "{got:?}");
    let got = lim_a2.until(|p| p.contains(&want)).await;
    assert_eq!(events(&got, &ns_a, "build_event").len(), 1, "{got:?}");

    // --- doc_viewers per process (DEV-33).
    let doc = json!(["doc_open", "KT Simple", "kt-simple-seed-1"]);
    let lim_a1 = Sock::connect(p1.port, &site_a, ("authorization", LIMITED.into())).await;
    let adm_a2 = Sock::connect(p2.port, &site_a, admin()).await;
    let adm_a1 = Sock::connect(p1.port, &site_a, admin()).await;
    let room = "open_doc:KT Simple/kt-simple-seed-1";
    lim_a1.emit(doc.clone()).await;
    wait_room(&p1.rt, &ns_a, room, 1).await;
    adm_a2.emit(doc.clone()).await;
    wait_room(&p2.rt, &ns_a, room, 1).await;
    adm_a1.emit(doc.clone()).await;
    wait_room(&p1.rt, &ns_a, room, 2).await;
    let viewers = format!(
        r#"42{ns_a},["doc_viewers",{{"doctype":"KT Simple","docname":"kt-simple-seed-1","users":["user_limited@example.com","Administrator"]}}]"#
    );
    let got = lim_a1.until(|p| p == viewers).await;
    assert_eq!(events(&got, &ns_a, "doc_viewers"), [viewers.as_str()]);
    let got = adm_a1.until(|p| p == viewers).await;
    assert_eq!(events(&got, &ns_a, "doc_viewers"), [viewers.as_str()]);
    // Process 2 only sees itself: no doc_viewers ("dont send update to self").
    let got = adm_a2.collect(Duration::from_millis(900)).await;
    assert!(events(&got, &ns_a, "doc_viewers").is_empty(), "{got:?}");

    // doc_close by Administrator: the remaining viewer user_limited is sent to the room (not only to the sender).
    adm_a1
        .emit(json!(["doc_close", "KT Simple", "kt-simple-seed-1"]))
        .await;
    let only = format!(
        r#"42{ns_a},["doc_viewers",{{"doctype":"KT Simple","docname":"kt-simple-seed-1","users":["user_limited@example.com"]}}]"#
    );
    lim_a1.until(|p| p == only).await;

    // --- After logout (U6, accepted risk): the old socket stays in its room (`all`) and keeps receiving; a new
    // subscribe reads the identity again from the dead sid = Guest: KT Simple is rejected, KT Public (Guest read)
    // passes.
    let (status, _, _) = http(
        p1.port,
        "POST",
        "/api/method/logout",
        &[("host", &site_a), ("cookie", &format!("sid={sid}"))],
        "",
    )
    .await;
    assert_eq!(status, 200);
    adm_a2.emit(json!(["doctype_subscribe", "KT Simple"])).await;
    adm_a2
        .emit(json!(["doc_subscribe", "KT Public", "ktpub-1"]))
        .await;
    lim_a2
        .emit(json!(["doc_subscribe", "KT Public", "ktpub-1"]))
        .await;
    wait_room(&p2.rt, &ns_a, "doc:KT Public/ktpub-1", 2).await;
    // Only lim_a2 is in the doctype room (adm_a2 rejected as Guest; KT Simple has no Guest permission).
    wait_room(&p2.rt, &ns_a, "doctype:KT Simple", 1).await;
    sink.emit_via_redis(&site1, "eval_js", &json!({"m": marker}), "all")
        .await;
    let got = adm_a2.until(|p| p.contains("eval_js")).await;
    assert_eq!(events(&got, &ns_a, "eval_js").len(), 1, "{got:?}");

    for s in [&lim_a2, &lim_b2, &perm_a2, &lim_a1, &adm_a2, &adm_a1] {
        s.close().await;
    }
    p1.rt.close().await;
    p2.rt.close().await;
    let _ = std::fs::remove_dir_all(&dir);
}

/// Random numbers without an extra crate (prefix of the test sites).
fn rand_u32() -> u32 {
    let h = karat_core::random::generate_hash(8).unwrap();
    u32::from_str_radix(&h, 16).unwrap()
}
