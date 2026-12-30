//! Integration tests of `/socket.io` through the full `karat_http::app` router (nginx layer, trace, extra routes):
//! engine.io handshake, CONNECT to a site namespace with the oracle's rejection texts, initial rooms, client events
//! accepted, and websocket upgrade over real TCP. Without a DB: the session comes from a test session layer, System
//! Settings and `installed_apps` are primed (the pattern of `crates/karat-http/tests/common`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use karat_core::clock::FixedClock;
use karat_core::patch_state::MigrationState;
use karat_core::{BoxFuture, Ctx, FrappeResult, SingleDoc};
use karat_http::{AppConfig, AppState, GateState, MigrationGate, Registry, SessionLayer, WebMatch};
use karat_realtime::{Realtime, RealtimeConfig};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tower::ServiceExt;

const SITE: &str = "test.localhost";
const NS: &str = "/test.localhost";

/// (Host, namespace, handshake headers, reply packet to CONNECT).
type RejectCase<'a> = (&'a str, &'a str, &'a [(&'a str, &'a str)], &'a str);

/// Test session: the cookie `sid=admin-sid` becomes Administrator (System User), any other sid Guest.
struct TestSession;

impl SessionLayer for TestSession {
    fn resume<'a>(&'a self, ctx: &'a mut Ctx) -> BoxFuture<'a, FrappeResult<()>> {
        Box::pin(async move {
            if ctx.request.cookie("sid") == Some("admin-sid") {
                ctx.set_user("Administrator", Some("System User".into()));
            } else {
                ctx.set_user("Guest", Some("Website User".into()));
            }
            Ok(())
        })
    }
}

/// Site gate with a fixed state.
struct FixedGate(GateState);

impl MigrationGate for FixedGate {
    fn check<'a>(&'a self, _ctx: &'a mut Ctx) -> BoxFuture<'a, FrappeResult<GateState>> {
        let state = self.0.clone();
        Box::pin(async move { Ok(state) })
    }

    fn state<'a>(&'a self, _ctx: &'a mut Ctx) -> BoxFuture<'a, Arc<MigrationState>> {
        Box::pin(async { Arc::default() })
    }
}

fn write(path: PathBuf, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// Temporary sites (DB unreachable) + the full router with the realtime routes. Fast pings so that a long-poll
/// does not wait 25 seconds.
async fn setup(name: &str) -> (Router, Realtime) {
    setup_gated(name, GateState::Open).await
}

async fn setup_gated(name: &str, gate: GateState) -> (Router, Realtime) {
    let dir = std::env::temp_dir().join(format!("karat-rt-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    write(
        dir.join("sites/common_site_config.json"),
        // `redis_cache` is not a URL: no invalidation bus, which would drop the L1 entries set by the test every time
        // it fails to connect.
        r#"{"db_host":"127.0.0.1","db_port":1,"redis_cache":"tanpa-bus"}"#,
    );
    write(
        dir.join(format!("sites/{SITE}/site_config.json")),
        r#"{"db_name":"karat_nodb","db_password":"x"}"#,
    );
    let config = AppConfig {
        sites: dir.join("sites"),
        assets: dir.join("assets").into(),
        apps: dir.join("apps"),
        server_name: "127.0.0.1".into(),
        ..AppConfig::default()
    };
    let mut reg = Registry::new();
    reg.session_layer(Arc::new(TestSession));
    reg.migration_gate(Arc::new(FixedGate(gate)));
    reg.web(WebMatch::Any, web_any);
    let clock = Arc::new(FixedClock::new(
        time::macros::datetime!(2026-12-07 05:01:37.123456 UTC),
    ));
    let state = AppState::with_clock(config, reg, clock).unwrap();
    let site = state.sites.get(SITE).await.unwrap();
    let mut ss = SingleDoc::new("System Settings");
    ss.values
        .insert("time_zone".into(), Some("Asia/Jakarta".into()));
    karat_db::singles::prime(&site, ss);
    karat_db::globals::prime_installed_apps(&site, vec!["frappe".into()]);
    let rt = Realtime::new(RealtimeConfig {
        ping_interval: Duration::from_millis(300),
        ping_timeout: Duration::from_millis(2_000),
        ..RealtimeConfig::default()
    })
    .unwrap();
    let router = karat_http::app(state, vec![rt.routes()]);
    (router, rt)
}

struct Res {
    status: StatusCode,
    headers: axum::http::HeaderMap,
    body: String,
}

async fn send(
    router: &Router,
    method: &str,
    uri: &str,
    headers: &[(&str, &str)],
    body: &str,
) -> Res {
    let mut req = Request::builder().method(method).uri(uri);
    for (k, v) in headers {
        req = req.header(*k, *v);
    }
    let res = router
        .clone()
        .oneshot(req.body(Body::from(body.to_owned())).unwrap())
        .await
        .unwrap();
    let status = res.status();
    let headers = res.headers().clone();
    let bytes = to_bytes(res.into_body(), 1 << 20).await.unwrap();
    Res {
        status,
        headers,
        body: String::from_utf8(bytes.to_vec()).unwrap(),
    }
}

fn engine_sid(open: &str) -> String {
    let v: serde_json::Value = serde_json::from_str(open.strip_prefix('0').unwrap()).unwrap();
    v["sid"].as_str().unwrap().to_owned()
}

/// Polling handshake, POST `40<ns>,`, then long-poll until there is a Socket.IO packet (`40`/`44`); the ping `2` is
/// skipped.
async fn connect(
    router: &Router,
    host: &str,
    ns: &str,
    headers: &[(&str, &str)],
) -> (String, String) {
    let mut h = vec![("host", host)];
    h.extend_from_slice(headers);
    let open = send(
        router,
        "GET",
        "/socket.io/?EIO=4&transport=polling&t=a1",
        &h,
        "",
    )
    .await;
    assert_eq!(open.status, StatusCode::OK, "{}", open.body);
    let sid = engine_sid(&open.body);
    let post = send(
        router,
        "POST",
        &format!("/socket.io/?EIO=4&transport=polling&t=a2&sid={sid}"),
        &h,
        &format!("40{ns},"),
    )
    .await;
    assert_eq!(post.body, "ok");
    for _ in 0..20 {
        let poll = send(
            router,
            "GET",
            &format!("/socket.io/?EIO=4&transport=polling&t=a3&sid={sid}"),
            &h,
            "",
        )
        .await;
        if let Some(pkt) = poll
            .body
            .split('\u{1e}')
            .find(|p| p.starts_with("40") || p.starts_with("44"))
        {
            return (sid, pkt.to_owned());
        }
    }
    panic!("no CONNECT reply");
}

fn rooms(rt: &Realtime, ns: &str) -> Vec<Vec<String>> {
    rt.io()
        .of(ns)
        .map(|op| {
            op.sockets()
                .iter()
                .map(|s| {
                    let mut r: Vec<String> = s.rooms().iter().map(ToString::to_string).collect();
                    r.sort();
                    r
                })
                .collect()
        })
        .unwrap_or_default()
}

#[tokio::test]
async fn handshake_matches_oracle() {
    let (router, _rt) = setup("handshake").await;
    let res = send(
        &router,
        "GET",
        "/socket.io/?EIO=4&transport=polling&t=x",
        &[("host", "test.localhost:8021")],
        "",
    )
    .await;
    assert_eq!(res.status, StatusCode::OK);
    assert!(res.body.starts_with("0{\"sid\":\""), "{}", res.body);
    assert!(
        res.body.ends_with(
            "\",\"upgrades\":[\"websocket\"],\"pingInterval\":300,\"pingTimeout\":2000,\"maxPayload\":1000000}"
        ),
        "{}",
        res.body
    );
    // The nginx layer still adds security headers (`security_headers.conf` applies on the oracle server).
    assert_eq!(res.headers["x-frame-options"], "SAMEORIGIN");
}

#[tokio::test]
async fn default_config_matches_node() {
    let cfg = RealtimeConfig::default();
    assert_eq!(cfg.ping_interval, Duration::from_millis(25_000));
    assert_eq!(cfg.ping_timeout, Duration::from_millis(20_000));
    assert_eq!(cfg.max_payload, 1_000_000);
}

#[tokio::test]
async fn connect_system_user_and_rooms() {
    let (router, rt) = setup("connect-admin").await;
    let (_sid, pkt) = connect(
        &router,
        "test.localhost:8021",
        NS,
        &[("cookie", "user_lang=en; sid=admin-sid; system_user=yes")],
    )
    .await;
    assert!(pkt.starts_with("40/test.localhost,{\"sid\":\""), "{pkt}");
    assert_eq!(
        rooms(&rt, NS),
        vec![vec![
            "all".to_owned(),
            "user:Administrator".into(),
            "website".into()
        ]]
    );
}

#[tokio::test]
async fn unknown_sid_accepted_as_guest() {
    let (router, rt) = setup("connect-guest").await;
    let (_sid, pkt) = connect(&router, SITE, NS, &[("cookie", "sid=deadbeef")]).await;
    assert!(pkt.starts_with("40/test.localhost,{\"sid\":\""), "{pkt}");
    assert_eq!(
        rooms(&rt, NS),
        vec![vec!["user:Guest".to_owned(), "website".into()]]
    );
}

#[tokio::test]
async fn rejections_with_authenticate_js_text() {
    let (router, _rt) = setup("reject").await;
    let cases: [RejectCase; 5] = [
        (
            SITE,
            NS,
            &[],
            r#"44/test.localhost,{"message":"Missing cookie and authorization header. Either one needed for authentication."}"#,
        ),
        (
            SITE,
            NS,
            &[("cookie", "user_lang=en")],
            r#"44/test.localhost,{"message":"No authentication method used. Use cookie or authorization header."}"#,
        ),
        (
            SITE,
            NS,
            &[("cookie", "sid=Guest"), ("origin", "http://evil.example")],
            r#"44/test.localhost,{"message":"Invalid origin"}"#,
        ),
        (
            SITE,
            "/other.site",
            &[("cookie", "sid=Guest")],
            r#"44/other.site,{"message":"Invalid namespace"}"#,
        ),
        // Site of an unknown Host: the handshake still works, CONNECT is rejected inside the protocol.
        (
            "unknown.localhost",
            "/unknown.localhost",
            &[("cookie", "sid=Guest")],
            r#"44/unknown.localhost,{"message":"Invalid namespace"}"#,
        ),
    ];
    for (host, ns, headers, want) in cases {
        let (_sid, pkt) = connect(&router, host, ns, headers).await;
        assert_eq!(pkt, want);
    }
}

/// DEV-72: a site that is not served also rejects sockets, even when the session is valid ([`TestSession`] accepts any
/// identity).
#[tokio::test]
async fn closed_site_rejects_socket() {
    let refused = GateState::Refused {
        app: "erpnext".into(),
    };
    let invalid = GateState::InvalidApps {
        reason: "kosong".into(),
    };
    for (name, gate) in [("refused", refused), ("invalid-apps", invalid)] {
        let (router, rt) = setup_gated(name, gate).await;
        let (_sid, pkt) = connect(&router, SITE, NS, &[("cookie", "sid=admin-sid")]).await;
        assert!(
            pkt.starts_with(r#"44/test.localhost,{"message":"Unauthorized"#),
            "{name}: {pkt}"
        );
        assert!(rooms(&rt, NS).concat().is_empty(), "{name}");
    }
}

#[tokio::test]
async fn origin_with_port_same_host_passes() {
    let (router, _rt) = setup("origin-port").await;
    let (_sid, pkt) = connect(
        &router,
        "test.localhost:8021",
        NS,
        &[
            ("cookie", "sid=Guest"),
            ("origin", "http://test.localhost:8021"),
        ],
    )
    .await;
    assert!(pkt.starts_with("40/test.localhost,"), "{pkt}");
}

#[tokio::test]
async fn root_namespace_accepted_like_node() {
    let (router, _rt) = setup("root").await;
    let (_sid, pkt) = connect(&router, SITE, "", &[]).await;
    assert!(pkt.starts_with("40{\"sid\":\""), "{pkt}");
}

/// Client events are accepted (`realtime/handlers.js`): `ping` is answered with `pong` without arguments; a subscribe
/// with a permission check goes through the loopback `frappe.realtime.has_permission`, which is not registered in this
/// test and has no DB, so there is no join and no `doc_viewers`; other events are ignored without a reply.
#[tokio::test]
async fn client_events_ping_pong_and_silent_subscribe() {
    let (router, _rt) = setup("events").await;
    let h = [("host", SITE), ("cookie", "sid=admin-sid")];
    let (sid, _) = connect(&router, SITE, NS, &[("cookie", "sid=admin-sid")]).await;
    let events = [
        r#"42/test.localhost,["doctype_subscribe","KT Simple"]"#,
        r#"42/test.localhost,["doc_subscribe","KT Simple","kt-simple-seed-1"]"#,
        r#"42/test.localhost,["doc_open","KT Simple","kt-simple-seed-1"]"#,
        r#"42/test.localhost,["doc_close","KT Simple","kt-simple-seed-1"]"#,
        r#"42/test.localhost,["task_subscribe","t1"]"#,
        r#"42/test.localhost,["progress_subscribe","t1"]"#,
        r#"42/test.localhost,["open_in_editor",{"file":"x"}]"#,
        r#"42/test.localhost,["tidak_dikenal",1,2]"#,
        r#"42/test.localhost,["ping"]"#,
    ]
    .join("\u{1e}");
    let post = send(
        &router,
        "POST",
        &format!("/socket.io/?EIO=4&transport=polling&t=e1&sid={sid}"),
        &h,
        &events,
    )
    .await;
    assert_eq!(post.status, StatusCode::OK);
    assert_eq!(post.body, "ok");
    let packets = poll_until(&router, &sid, &h, r#"42/test.localhost,["pong"]"#).await;
    assert_eq!(packets, [r#"42/test.localhost,["pong"]"#]);
}

/// Long-poll repeatedly until the packet `want` arrives; all packets other than the engine.io ping (`2`) are returned.
async fn poll_until(router: &Router, sid: &str, h: &[(&str, &str)], want: &str) -> Vec<String> {
    let mut packets = Vec::new();
    for i in 0..20 {
        let poll = send(
            router,
            "GET",
            &format!("/socket.io/?EIO=4&transport=polling&t=p{i}&sid={sid}"),
            h,
            "",
        )
        .await;
        packets.extend(
            poll.body
                .split('\u{1e}')
                .filter(|p| *p != "2" && !p.is_empty())
                .map(str::to_owned),
        );
        if packets.iter().any(|p| p == want) {
            return packets;
        }
    }
    panic!("packet {want} did not arrive: {packets:?}");
}

/// `flow:subscribe` with an ack is answered with `{"subscribed": false}` (DEV-34); without an ack there is no reply.
#[tokio::test]
async fn flow_subscribe_ack_false() {
    let (router, _rt) = setup("flow").await;
    let h = [("host", SITE), ("cookie", "sid=admin-sid")];
    let (sid, _) = connect(&router, SITE, NS, &[("cookie", "sid=admin-sid")]).await;
    let events = [
        r#"42/test.localhost,["flow:subscribe","sesi-1"]"#,
        r#"42/test.localhost,7["flow:subscribe","sesi-1","token"]"#,
        r#"42/test.localhost,["flow:unsubscribe","sesi-1"]"#,
    ]
    .join("\u{1e}");
    let post = send(
        &router,
        "POST",
        &format!("/socket.io/?EIO=4&transport=polling&t=f1&sid={sid}"),
        &h,
        &events,
    )
    .await;
    assert_eq!(post.body, "ok");
    let want = r#"43/test.localhost,7[{"subscribed":false}]"#;
    assert_eq!(poll_until(&router, &sid, &h, want).await, [want]);
}

/// R10: a CONNECT to a namespace that is not a site removes that child namespace; the namespace of a valid site that is
/// rejected because of another Host stays and the sockets in it are not disconnected.
#[tokio::test]
async fn non_site_namespace_is_cleaned_up() {
    let (router, rt) = setup("cleanup").await;
    let (_sid, pkt) = connect(&router, SITE, NS, &[("cookie", "sid=admin-sid")]).await;
    assert!(pkt.starts_with("40/test.localhost,"), "{pkt}");
    let before = rt.io().nsps().len();
    for i in 0..5 {
        let ns = format!("/acak-{i}.localhost");
        let (_sid, pkt) = connect(&router, SITE, &ns, &[("cookie", "sid=admin-sid")]).await;
        assert_eq!(pkt, format!(r#"44{ns},{{"message":"Invalid namespace"}}"#));
    }
    assert_eq!(rt.io().nsps().len(), before);
    // Another Host (unknown site) to the namespace of a valid site: rejected, the site namespace is not removed.
    let (_sid, pkt) = connect(
        &router,
        "lain.localhost",
        NS,
        &[("cookie", "sid=admin-sid")],
    )
    .await;
    assert!(pkt.starts_with("44/test.localhost,"), "{pkt}");
    assert!(rt.io().of(NS).is_some());
    assert_eq!(rt.io().of(NS).unwrap().sockets().len(), 1);
}

#[tokio::test]
async fn unknown_engine_sid_400() {
    let (router, _rt) = setup("unknown-sid").await;
    let res = send(
        &router,
        "GET",
        "/socket.io/?EIO=4&transport=polling&sid=AAAAAAAAAAAAAAAA",
        &[("host", SITE)],
        "",
    )
    .await;
    assert_eq!(res.status, StatusCode::BAD_REQUEST);
    assert_eq!(res.body, r#"{"code":"1","message":"Session ID unknown"}"#);
}

/// Websocket text frame from the client (must be masked, RFC 6455 §5.3).
fn ws_text(payload: &str) -> Vec<u8> {
    let p = payload.as_bytes();
    let mask = [0x12u8, 0x34, 0x56, 0x78];
    let mut f = vec![0x81];
    match p.len() {
        n @ 0..126 => f.push(0x80 | n as u8),
        n => {
            f.push(0x80 | 127);
            f.extend_from_slice(&(n as u64).to_be_bytes());
        }
    }
    f.extend_from_slice(&mask);
    f.extend(p.iter().enumerate().map(|(i, b)| b ^ mask[i % 4]));
    f
}

/// One text frame from the server (unmasked).
async fn ws_read(stream: &mut tokio::net::TcpStream) -> String {
    let mut head = [0u8; 2];
    stream.read_exact(&mut head).await.unwrap();
    assert_eq!(head[0] & 0x0f, 0x1, "not a text frame: {head:?}");
    let len = match head[1] & 0x7f {
        126 => {
            let mut b = [0u8; 2];
            stream.read_exact(&mut b).await.unwrap();
            usize::from(u16::from_be_bytes(b))
        }
        127 => panic!("frame is too large"),
        n => usize::from(n),
    };
    let mut buf = vec![0u8; len];
    stream.read_exact(&mut buf).await.unwrap();
    String::from_utf8(buf).unwrap()
}

#[tokio::test]
async fn websocket_over_tcp() {
    let (router, rt) = setup("websocket").await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        axum::serve(
            listener,
            router.into_make_service_with_connect_info::<std::net::SocketAddr>(),
        )
        .await
    });

    let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
    let req = format!(
        "GET /socket.io/?EIO=4&transport=websocket HTTP/1.1\r\nHost: test.localhost:{port}\r\n\
         Origin: http://test.localhost:{port}\r\nCookie: sid=admin-sid\r\nUpgrade: websocket\r\n\
         Connection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n",
        port = addr.port()
    );
    stream.write_all(req.as_bytes()).await.unwrap();
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        let mut b = [0u8; 1];
        stream.read_exact(&mut b).await.unwrap();
        head.push(b[0]);
    }
    let head = String::from_utf8(head).unwrap();
    assert!(head.starts_with("HTTP/1.1 101"), "{head}");
    assert!(
        head.to_ascii_lowercase()
            .contains("sec-websocket-accept: s3pplmbitxaq9kygzzhzrbk+xoo="),
        "{head}"
    );

    let open = ws_read(&mut stream).await;
    assert!(open.starts_with("0{\"sid\":\""), "{open}");
    stream
        .write_all(&ws_text("40/test.localhost,"))
        .await
        .unwrap();
    let mut reply = ws_read(&mut stream).await;
    while reply == "2" {
        stream.write_all(&ws_text("3")).await.unwrap();
        reply = ws_read(&mut stream).await;
    }
    assert!(
        reply.starts_with("40/test.localhost,{\"sid\":\""),
        "{reply}"
    );
    stream
        .write_all(&ws_text(
            r#"42/test.localhost,["doctype_subscribe","KT Simple"]"#,
        ))
        .await
        .unwrap();
    assert_eq!(
        rooms(&rt, NS),
        vec![vec![
            "all".to_owned(),
            "user:Administrator".into(),
            "website".into()
        ]]
    );
    // Websocket messages are limited by the same `maxPayload` as polling (Node `maxHttpBufferSize`, DEV-82): exactly at
    // the limit is answered, one byte more breaks the connection without an answer.
    let max = usize::try_from(RealtimeConfig::default().max_payload).unwrap();
    let ping = |len: usize| {
        let (head, tail) = (r#"42/test.localhost,["ping",""#, r#""]"#);
        ws_text(&format!(
            "{head}{}{tail}",
            "x".repeat(len - head.len() - tail.len())
        ))
    };
    stream.write_all(&ping(max)).await.unwrap();
    let mut reply = ws_read(&mut stream).await;
    while reply == "2" {
        stream.write_all(&ws_text("3")).await.unwrap();
        reply = ws_read(&mut stream).await;
    }
    assert_eq!(reply, r#"42/test.localhost,["pong"]"#);
    // The server may disconnect before the whole message is sent.
    let _ = stream.write_all(&ping(max + 1)).await;
    let mut rest = Vec::new();
    let end = tokio::time::timeout(Duration::from_secs(5), stream.read_to_end(&mut rest)).await;
    assert!(
        !rest.windows(4).any(|w| w == b"pong"),
        "a message over the limit was answered"
    );
    assert!(
        end.is_ok(),
        "a message over the limit did not close the connection"
    );
    assert_eq!(rooms(&rt, NS), Vec::<Vec<String>>::new());
    rt.close().await;
    server.abort();
}

/// Head of the response, up to the empty line.
async fn read_head(stream: &mut tokio::net::TcpStream) -> String {
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        head.push(stream.read_u8().await.unwrap());
    }
    String::from_utf8(head).unwrap()
}

/// The browser client sends the first long poll and the websocket upgrade at the same moment. Whatever comes first,
/// the poll is answered with 200, the probe is answered, and the session stays.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn upgrade_together_with_a_poll_keeps_the_session() {
    let (router, rt) = setup("upgrade").await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let service = router
        .clone()
        .into_make_service_with_connect_info::<std::net::SocketAddr>();
    let server = tokio::spawn(async move { axum::serve(listener, service).await });
    let headers = [("host", "test.localhost"), ("cookie", "sid=admin-sid")];
    let session = |router: Router| async move {
        let uri = "/socket.io/?EIO=4&transport=polling";
        let open = send(&router, "GET", uri, &headers, "").await;
        let sid = engine_sid(&open.body);
        let request = |transport: &str, extra: &str| {
            format!(
                "GET /socket.io/?EIO=4&transport={transport}&sid={sid} HTTP/1.1\r\nHost: test.localhost\r\n\
                 Cookie: sid=admin-sid\r\n{extra}\r\n"
            )
        };
        let poll_request = request("polling", "Connection: close\r\n");
        let upgrade_request = request(
            "websocket",
            "Upgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Version: 13\r\n\
             Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n",
        );
        let mut poll = tokio::net::TcpStream::connect(addr).await.unwrap();
        let mut socket = tokio::net::TcpStream::connect(addr).await.unwrap();
        let connect = format!("{uri}&sid={sid}");
        let ok = send(&router, "POST", &connect, &headers, "40/test.localhost,").await;
        assert_eq!(ok.body, "ok");
        let sent = tokio::join!(
            poll.write_all(poll_request.as_bytes()),
            socket.write_all(upgrade_request.as_bytes())
        );
        assert!(sent.0.is_ok() && sent.1.is_ok());

        let mut answer = String::new();
        poll.read_to_string(&mut answer).await.unwrap();
        assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
        let head = read_head(&mut socket).await;
        assert!(head.starts_with("HTTP/1.1 101"), "{head}");
        socket.write_all(&ws_text("2probe")).await.unwrap();
        assert_eq!(ws_read(&mut socket).await, "3probe");
    };
    for _ in 0..10 {
        let mut sessions = tokio::task::JoinSet::new();
        for _ in 0..20 {
            sessions.spawn(session(router.clone()));
        }
        while let Some(done) = sessions.join_next().await {
            done.unwrap();
        }
    }
    rt.close().await;
    server.abort();
}

/// Rooms per socket are limited (DEV-82): subscriptions above the limit are ignored, and after leaving one room the
/// next subscription is accepted again.
#[tokio::test]
async fn rooms_per_socket_are_limited() {
    let (router, rt) = setup("rooms").await;
    let h = [("host", SITE), ("cookie", "sid=admin-sid")];
    let (sid, _) = connect(&router, SITE, NS, &[("cookie", "sid=admin-sid")]).await;
    let own = rooms(&rt, NS)[0].len();
    let send_all = async |t: &str, events: Vec<String>| {
        let uri = format!("/socket.io/?EIO=4&transport=polling&t={t}&sid={sid}");
        let post = send(&router, "POST", &uri, &h, &events.join("\u{1e}")).await;
        assert_eq!(post.body, "ok");
        // `pong` arrives after all events before it have been processed.
        poll_until(&router, &sid, &h, r#"42/test.localhost,["pong"]"#).await;
        rooms(&rt, NS)[0].clone()
    };
    let max = karat_core::limits::ROOMS_PER_SOCKET;
    let mut events: Vec<String> = (0..=max)
        .map(|i| format!(r#"42/test.localhost,["task_subscribe","t{i}"]"#))
        .collect();
    events.push(r#"42/test.localhost,["ping"]"#.into());
    let joined = send_all("r1", events).await;
    assert_eq!(joined.len(), own + max);
    assert!(joined.contains(&"task_progress:t0".to_owned()));
    assert!(!joined.contains(&format!("task_progress:t{max}")));
    let events = [
        r#"42/test.localhost,["task_unsubscribe","t0"]"#,
        r#"42/test.localhost,["progress_subscribe","lain"]"#,
        r#"42/test.localhost,["ping"]"#,
    ];
    let joined = send_all("r2", events.map(str::to_owned).to_vec()).await;
    assert_eq!(joined.len(), own + max);
    assert!(joined.contains(&"task_progress:lain".to_owned()));
}

/// Website renderer for tests (`WebMatch::Any` is required, `RegistryError::MissingWebRenderer`): D-4 web page.
fn web_any<'a>(
    ctx: &'a mut Ctx,
) -> BoxFuture<'a, Result<axum::response::Response, karat_core::FrappeError>> {
    Box::pin(async move { Err(ctx.not_implemented("test web page")) })
}
