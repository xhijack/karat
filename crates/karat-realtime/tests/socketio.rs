//! Uji integrasi `/socket.io` lewat router lengkap `karat_http::app` (lapisan nginx, trace, route tambahan):
//! handshake engine.io, CONNECT namespace site dengan penolakan berteks oracle, room awal, event client
//! diterima, dan upgrade websocket lewat TCP sungguhan. Tanpa DB: sesi dari lapisan sesi uji, System Settings dan
//! `installed_apps` di-prime (pola `crates/karat-http/tests/common`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use karat_core::clock::FixedClock;
use karat_core::{BoxFuture, Ctx, FrappeResult, SingleDoc};
use karat_http::{AppConfig, AppState, Registry, SessionLayer, WebMatch};
use karat_realtime::{Realtime, RealtimeConfig};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tower::ServiceExt;

const SITE: &str = "test.localhost";
const NS: &str = "/test.localhost";

/// (Host, namespace, header handshake, paket balasan CONNECT).
type RejectCase<'a> = (&'a str, &'a str, &'a [(&'a str, &'a str)], &'a str);

/// Sesi uji: cookie `sid=admin-sid` menjadi Administrator (System User), sid lain Guest.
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

fn write(path: PathBuf, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// Sites sementara (DB tidak terjangkau) + router lengkap dengan route realtime. Ping cepat supaya long-poll
/// tidak menunggu 25 detik.
async fn setup(name: &str) -> (Router, Realtime) {
    let dir = std::env::temp_dir().join(format!("karat-rt-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    write(
        dir.join("sites/common_site_config.json"),
        r#"{"db_host":"127.0.0.1","db_port":1}"#,
    );
    write(
        dir.join(format!("sites/{SITE}/site_config.json")),
        r#"{"db_name":"karat_nodb","db_password":"x"}"#,
    );
    let config = AppConfig {
        sites: dir.join("sites"),
        assets: dir.join("assets"),
        apps: dir.join("apps"),
        server_name: "127.0.0.1".into(),
        ..AppConfig::default()
    };
    let mut reg = Registry::new();
    reg.session_layer(Arc::new(TestSession));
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

/// Handshake polling, POST `40<ns>,`, lalu long-poll sampai ada paket Socket.IO (`40`/`44`); ping `2` dilewati.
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
    panic!("tidak ada balasan CONNECT");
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
async fn handshake_seperti_oracle() {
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
    // Lapisan nginx tetap menambah header keamanan (`security_headers.conf` berlaku di server oracle).
    assert_eq!(res.headers["x-frame-options"], "SAMEORIGIN");
}

#[tokio::test]
async fn config_default_sama_dengan_node() {
    let cfg = RealtimeConfig::default();
    assert_eq!(cfg.ping_interval, Duration::from_millis(25_000));
    assert_eq!(cfg.ping_timeout, Duration::from_millis(20_000));
    assert_eq!(cfg.max_payload, 1_000_000);
}

#[tokio::test]
async fn connect_system_user_dan_room() {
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
async fn sid_tak_dikenal_diterima_sebagai_guest() {
    let (router, rt) = setup("connect-guest").await;
    let (_sid, pkt) = connect(&router, SITE, NS, &[("cookie", "sid=deadbeef")]).await;
    assert!(pkt.starts_with("40/test.localhost,{\"sid\":\""), "{pkt}");
    assert_eq!(
        rooms(&rt, NS),
        vec![vec!["user:Guest".to_owned(), "website".into()]]
    );
}

#[tokio::test]
async fn penolakan_berteks_authenticate_js() {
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
        // Site Host tidak dikenal: handshake tetap jalan, CONNECT ditolak di dalam protokol.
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

#[tokio::test]
async fn origin_berport_sama_host_lolos() {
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
async fn namespace_root_diterima_seperti_node() {
    let (router, _rt) = setup("root").await;
    let (_sid, pkt) = connect(&router, SITE, "", &[]).await;
    assert!(pkt.starts_with("40{\"sid\":\""), "{pkt}");
}

/// Event client diterima (`realtime/handlers.js`): `ping` dijawab `pong` tanpa argumen; subscribe ber-izin lewat
/// loopback `frappe.realtime.has_permission` yang di uji ini tidak terdaftar dan tanpa DB, jadi tidak ada join dan
/// tidak ada `doc_viewers`; event lain diabaikan tanpa balasan.
#[tokio::test]
async fn event_client_ping_pong_dan_subscribe_diam() {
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

/// Long-poll berulang sampai paket `want` tiba; semua paket selain ping engine.io (`2`) dikembalikan.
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
    panic!("paket {want} tidak tiba: {packets:?}");
}

/// `flow:subscribe` dengan ack dijawab `{"subscribed": false}` (DEV-34); tanpa ack tidak ada balasan.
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

/// R10: CONNECT ke namespace yang bukan site menghapus namespace anak itu; namespace site sah yang ditolak karena
/// Host lain tetap ada dan socket di dalamnya tidak terputus.
#[tokio::test]
async fn namespace_bukan_site_dibersihkan() {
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
    // Host lain (site tidak dikenal) ke namespace site sah: ditolak, namespace site tidak dihapus.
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
async fn sid_engine_tak_dikenal_400() {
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

/// Frame websocket teks dari client (wajib di-mask, RFC 6455 §5.3).
fn ws_text(payload: &str) -> Vec<u8> {
    let p = payload.as_bytes();
    assert!(p.len() < 126);
    let mask = [0x12u8, 0x34, 0x56, 0x78];
    let mut f = vec![0x81, 0x80 | p.len() as u8];
    f.extend_from_slice(&mask);
    f.extend(p.iter().enumerate().map(|(i, b)| b ^ mask[i % 4]));
    f
}

/// Satu frame teks dari server (tanpa mask).
async fn ws_read(stream: &mut tokio::net::TcpStream) -> String {
    let mut head = [0u8; 2];
    stream.read_exact(&mut head).await.unwrap();
    assert_eq!(head[0] & 0x0f, 0x1, "bukan frame teks: {head:?}");
    let len = match head[1] & 0x7f {
        126 => {
            let mut b = [0u8; 2];
            stream.read_exact(&mut b).await.unwrap();
            usize::from(u16::from_be_bytes(b))
        }
        127 => panic!("frame terlalu besar"),
        n => usize::from(n),
    };
    let mut buf = vec![0u8; len];
    stream.read_exact(&mut buf).await.unwrap();
    String::from_utf8(buf).unwrap()
}

#[tokio::test]
async fn websocket_lewat_tcp() {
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
    rt.close().await;
    server.abort();
}

/// Renderer website uji (`WebMatch::Any` wajib, `RegistryError::MissingWebRenderer`): halaman web D-4.
fn web_any<'a>(
    ctx: &'a mut Ctx,
) -> BoxFuture<'a, Result<axum::response::Response, karat_core::FrappeError>> {
    Box::pin(async move { Err(ctx.not_implemented("halaman web uji")) })
}
