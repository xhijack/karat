//! H4 (docs/m4/plan.md S4, M4-D1, M4-D12): klien socket.io v4 di atas engine.io v4 **transport polling** untuk
//! langkah `realtime` skenario, tanpa websocket dan tanpa dependency baru (di atas klien HTTP [`crate::http`]).
//!
//! Protokol yang ditiru adalah klien `socket.io-client` 4 yang dipakai Desk (`frappe/public/js/frappe/socketio_client.js`)
//! terhadap server Node oracle (`realtime/index.js`, socket.io 4.8) dan `crates/karat-realtime` (socketioxide):
//!
//! - handshake `GET /socket.io/?EIO=4&transport=polling` → paket open `0{"sid",…,"pingInterval","pingTimeout"}`;
//! - payload polling memuat beberapa paket engine.io dipisah `\x1e` (engine.io-parser v4 `decodePayload`);
//! - paket engine.io `2` (ping) dibalas `3` (pong) lewat `POST`; `1` (close) dan `6` (noop);
//! - paket socket.io di dalam paket `4`: `0/<ns>,` CONNECT, `40/<ns>,{"sid"}` ack, `44/<ns>,{…}` connect_error,
//!   `41/<ns>,` disconnect, `42/<ns>,["event",…]` event (socket.io-parser `Encoder.encodeAsString`).
//!
//! Jebakan yang ditangani (docs/m4/acceptance.md jebakan 12, docs/m4/realtime.md jebakan 15):
//!
//! - Karat mengirim ping engine.io sebelum ack CONNECT, oracle tidak: ping sebelum ack dibalas lalu diabaikan.
//! - sid engine dan sid socket tidak pernah dibandingkan (Karat: sid socket = sid engine; oracle berbeda).
//! - Oracle memeriksa izin `*_subscribe` lewat loopback HTTP `frappe.realtime.has_permission` yang kadang gagal
//!   `ECONNRESET` bila subscribe beruntun (`realtime/handlers.js:14-29`). Jeda antar-subscribe dipusatkan di sini
//!   ([`Pacing`]), bukan di skenario: handler subscribe tidak memanggil ack, jadi tidak ada sinyal "sudah join".
//! - Event dari agen lain di oracle hidup: skenario menyaring lewat `expect_events` (nama) dan `match` (nama
//!   tangkapan, M4-D14).

use crate::http::{HttpError, HttpRequest, HttpResponse, Target, send};
use crate::runner::{RealtimeOutput, SideCtx, StepResult};
use crate::scenario::RealtimeStep;
use serde_json::{Map, Value, json};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Path handshake engine.io v4 transport polling (`path` bawaan client dan server socket.io).
pub const HANDSHAKE_PATH: &str = "/socket.io/?EIO=4&transport=polling";
/// Pemisah paket di payload polling engine.io v4 (`SEPARATOR` engine.io-parser).
pub const RECORD_SEPARATOR: char = '\u{1e}';

/// Cookie Guest yang dikirim browser tanpa sesi: server oracle menolak socket tanpa cookie dan tanpa `Authorization`
/// (`realtime/middlewares/authenticate.js`: "Missing cookie and authorization header").
pub const GUEST_COOKIE: &str = "sid=Guest";

/// Jeda bawaan antar-emit `subscribe` dan sesudah emit terakhir sebelum pemicu (ms). Oracle memeriksa izin lewat
/// loopback HTTP yang lambat dan kadang `ECONNRESET` bila beruntun (docs/m4/realtime.md 3.2, jebakan 15: ±0,4 detik).
pub const DEFAULT_SUBSCRIBE_GAP_MS: u64 = 400;
/// Jendela tenang bawaan (ms): setelah semua `expect_events` diterima, pengumpulan berhenti bila selama jendela ini
/// tidak ada event cocok baru (event ganda yang terlambat tetap tertangkap).
pub const DEFAULT_QUIET_MS: u64 = 500;
/// Batas waktu bawaan handshake sampai ack CONNECT.
pub const DEFAULT_CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, thiserror::Error)]
pub enum SioError {
    #[error("{0}")]
    Http(#[from] HttpError),
    #[error("{what}: status {status}: {body}")]
    Status {
        what: &'static str,
        status: u16,
        body: String,
    },
    #[error("handshake engine.io: {0}")]
    Handshake(String),
    #[error("paket socket.io tidak valid `{packet}`: {why}")]
    Packet { packet: String, why: String },
    #[error("CONNECT ke namespace {ns} ditolak: {data}")]
    ConnectRejected { ns: String, data: String },
    #[error("tidak ada ack CONNECT namespace {ns} dalam {timeout:?}")]
    ConnectTimeout { ns: String, timeout: Duration },
    #[error("socket tertutup: {0}")]
    Closed(String),
}

/// Satu paket engine.io v4 (engine.io-protocol "Packet encoding": tipe satu digit lalu data teks).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EioPacket {
    Open(String),
    Close,
    Ping(String),
    Pong(String),
    Message(String),
    Upgrade,
    Noop,
    /// Paket biner (`b<base64>`) atau tipe tidak dikenal; Frappe tidak memakainya.
    Other(String),
}

/// Pecah payload polling menjadi paket engine.io (`decodePayload`: dipisah `\x1e`, potongan kosong dilewati).
pub fn split_payload(body: &str) -> Vec<EioPacket> {
    body.split(RECORD_SEPARATOR)
        .filter(|p| !p.is_empty())
        .map(decode_eio)
        .collect()
}

fn decode_eio(p: &str) -> EioPacket {
    let mut chars = p.chars();
    let kind = chars.next();
    let data = chars.as_str().to_owned();
    match kind {
        Some('0') => EioPacket::Open(data),
        Some('1') => EioPacket::Close,
        Some('2') => EioPacket::Ping(data),
        Some('3') => EioPacket::Pong(data),
        Some('4') => EioPacket::Message(data),
        Some('5') => EioPacket::Upgrade,
        Some('6') => EioPacket::Noop,
        _ => EioPacket::Other(p.to_owned()),
    }
}

/// Paket socket.io v5 (socket.io-parser `Decoder.decodeString`) yang relevan untuk Frappe.
#[derive(Debug, Clone, PartialEq)]
pub enum SioPacket {
    Connect {
        ns: String,
        data: Option<Value>,
    },
    Disconnect {
        ns: String,
    },
    Event {
        ns: String,
        id: Option<u64>,
        args: Vec<Value>,
    },
    Ack {
        ns: String,
        id: u64,
        args: Vec<Value>,
    },
    ConnectError {
        ns: String,
        data: Option<Value>,
    },
}

/// Uraikan isi paket engine.io `4` sebagai paket socket.io: `<tipe>[<lampiran>-][/<ns>,][<id>][<json>]`.
/// Paket biner (tipe 5 dan 6) ditolak: Frappe tidak mengirim lampiran biner.
pub fn parse_sio(s: &str) -> Result<SioPacket, SioError> {
    let bad = |why: &str| SioError::Packet {
        packet: s.chars().take(200).collect(),
        why: why.to_owned(),
    };
    let mut rest = s;
    let kind = rest.chars().next().ok_or_else(|| bad("kosong"))?;
    rest = &rest[kind.len_utf8()..];
    if matches!(kind, '5' | '6') {
        return Err(bad("paket biner tidak didukung"));
    }
    let ns = if let Some(after) = rest.strip_prefix('/') {
        match after.find(',') {
            Some(i) => {
                let ns = format!("/{}", &after[..i]);
                rest = &after[i + 1..];
                ns
            }
            None => {
                // `41/ns` tanpa koma dan tanpa data: seluruh sisa adalah namespace.
                let ns = format!("/{after}");
                rest = "";
                ns
            }
        }
    } else {
        "/".to_owned()
    };
    let digits = rest.chars().take_while(char::is_ascii_digit).count();
    let id = if digits > 0 {
        let n = rest[..digits]
            .parse::<u64>()
            .map_err(|_| bad("id ack terlalu besar"))?;
        rest = &rest[digits..];
        Some(n)
    } else {
        None
    };
    let data = if rest.is_empty() {
        None
    } else {
        Some(serde_json::from_str::<Value>(rest).map_err(|e| bad(&format!("JSON: {e}")))?)
    };
    let args = |data: Option<Value>| -> Result<Vec<Value>, SioError> {
        match data {
            Some(Value::Array(a)) => Ok(a),
            _ => Err(bad("argumen event harus array")),
        }
    };
    match kind {
        '0' => Ok(SioPacket::Connect { ns, data }),
        '1' => Ok(SioPacket::Disconnect { ns }),
        '2' => Ok(SioPacket::Event {
            ns,
            id,
            args: args(data)?,
        }),
        '3' => Ok(SioPacket::Ack {
            ns,
            id: id.ok_or_else(|| bad("ack tanpa id"))?,
            args: args(data)?,
        }),
        '4' => Ok(SioPacket::ConnectError { ns, data }),
        _ => Err(bad("tipe paket tidak dikenal")),
    }
}

/// Awalan namespace di paket keluar: kosong untuk `/`, selain itu `/<ns>,`.
fn ns_prefix(ns: &str) -> String {
    if ns == "/" {
        String::new()
    } else {
        format!("{ns},")
    }
}

/// Paket engine.io `4` + socket.io CONNECT tanpa data auth (`40/<ns>,`, seperti Desk).
pub fn encode_connect(ns: &str) -> String {
    format!("40{}", ns_prefix(ns))
}

/// Paket engine.io `4` + socket.io DISCONNECT (`41/<ns>,`).
pub fn encode_disconnect(ns: &str) -> String {
    format!("41{}", ns_prefix(ns))
}

/// Paket engine.io `4` + socket.io EVENT tanpa ack: `42/<ns>,["event",arg…]`.
pub fn encode_event(ns: &str, args: &[Value]) -> String {
    format!("42{}{}", ns_prefix(ns), Value::Array(args.to_vec()))
}

/// Namespace socket.io site: `/<Host>` (Desk: `/${frappe.boot.sitename}`, M1 misc-realtime §2.5).
pub fn site_namespace(host: &str) -> String {
    format!("/{host}")
}

/// Satu event yang diterima socket.
#[derive(Debug, Clone, PartialEq)]
pub struct Received {
    /// Milidetik sejak socket dibuka (diagnosis urutan dan latensi; tidak dibandingkan).
    pub at_ms: u64,
    pub event: String,
    /// Argumen setelah nama event.
    pub args: Vec<Value>,
}

impl Received {
    /// Bentuk akar path `realtime`: `{"event": <nama>, "data": <argumen>}`. Satu argumen apa adanya (semua event
    /// Frappe), tanpa argumen `null` (`pong`), lebih dari satu sebagai array.
    pub fn to_value(&self) -> Value {
        let data = match self.args.as_slice() {
            [] => Value::Null,
            [one] => one.clone(),
            many => Value::Array(many.to_vec()),
        };
        let mut m = Map::new();
        m.insert("event".into(), Value::String(self.event.clone()));
        m.insert("data".into(), data);
        Value::Object(m)
    }

    /// Teks JSON argumen memuat `needle` (`match`, M4-D14)?
    pub fn mentions(&self, needle: &str) -> bool {
        self.args.iter().any(|a| a.to_string().contains(needle))
    }
}

/// Saringan event langkah: nama (`expect_events`, kosong = semua) dan teks wajib (`match`, semua harus ada).
#[derive(Debug, Clone, Default)]
pub struct EventFilter {
    pub names: Vec<String>,
    pub matches: Vec<String>,
}

impl EventFilter {
    pub fn keeps(&self, ev: &Received) -> bool {
        (self.names.is_empty() || self.names.contains(&ev.event))
            && self.matches.iter().all(|m| ev.mentions(m))
    }

    /// Semua nama `expect_events` (sebagai multiset) sudah terpenuhi oleh `events` yang lolos saringan?
    pub fn satisfied(&self, events: &[Received]) -> bool {
        if self.names.is_empty() {
            return false; // tanpa daftar nama: tunggu sampai `within_ms` habis
        }
        let mut need: Vec<&str> = self.names.iter().map(String::as_str).collect();
        for ev in events.iter().filter(|e| self.keeps(e)) {
            if let Some(i) = need.iter().position(|n| *n == ev.event) {
                need.swap_remove(i);
            }
        }
        need.is_empty()
    }
}

/// Jeda dan batas waktu klien (env `DIFFTEST_SIO_GAP_MS`, `DIFFTEST_SIO_QUIET_MS`).
#[derive(Debug, Clone, Copy)]
pub struct Pacing {
    /// Jeda setelah setiap emit `subscribe` (termasuk yang terakhir, sebelum pemicu).
    pub subscribe_gap: Duration,
    /// Jendela tenang setelah `expect_events` terpenuhi; `None` = selalu tunggu `within_ms` penuh.
    pub quiet: Option<Duration>,
    pub connect_timeout: Duration,
}

impl Default for Pacing {
    fn default() -> Self {
        Self {
            subscribe_gap: Duration::from_millis(DEFAULT_SUBSCRIBE_GAP_MS),
            quiet: Some(Duration::from_millis(DEFAULT_QUIET_MS)),
            connect_timeout: DEFAULT_CONNECT_TIMEOUT,
        }
    }
}

impl Pacing {
    /// Bawaan ditimpa env: `DIFFTEST_SIO_GAP_MS` (angka ms) dan `DIFFTEST_SIO_QUIET_MS` (angka ms; `0` = tanpa
    /// berhenti dini). Nilai yang bukan angka diabaikan.
    pub fn from_env() -> Self {
        let mut p = Self::default();
        let ms = |k: &str| {
            std::env::var(k)
                .ok()
                .and_then(|v| v.trim().parse::<u64>().ok())
        };
        if let Some(g) = ms("DIFFTEST_SIO_GAP_MS") {
            p.subscribe_gap = Duration::from_millis(g);
        }
        if let Some(q) = ms("DIFFTEST_SIO_QUIET_MS") {
            p.quiet = (q > 0).then(|| Duration::from_millis(q));
        }
        p
    }
}

/// Kredensial socket: header `Cookie` (sesi atau [`GUEST_COOKIE`]) dan/atau `Authorization` (token API).
#[derive(Debug, Clone, Default)]
pub struct Creds {
    pub cookie: Option<String>,
    pub authorization: Option<String>,
}

/// Keadaan bersama socket dan task polling.
#[derive(Debug, Default)]
struct State {
    connected: bool,
    connect_error: Option<String>,
    /// Alasan task polling berhenti (close server, status bukan 200, error koneksi).
    ended: Option<String>,
    events: Vec<Received>,
}

#[derive(Debug)]
struct Inner {
    target: Target,
    /// Request-target polling sesi ini (`…&sid=<sid engine>`).
    path: String,
    ns: String,
    creds: Creds,
    opened: Instant,
    /// Batas waktu satu GET long-poll (`pingInterval + pingTimeout` + cadangan).
    poll_timeout: Duration,
    /// Batas waktu POST.
    post_timeout: Duration,
    /// Kunci POST: server engine.io menolak dua POST tumpang tindih ("overlap from client").
    posting: AtomicBool,
    closing: AtomicBool,
    state: Mutex<State>,
}

impl Inner {
    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        // Mutex tidak pernah dipegang melewati `await` atau kode yang bisa panik, jadi racun tidak bermakna.
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn headers(&self, with_body: bool) -> Vec<(String, String)> {
        let mut h = vec![
            ("Accept".to_owned(), "*/*".to_owned()),
            // socket.io oracle menolak bila `Origin` beda dari `Host` (CLAUDE.md, oracle/compose.yaml).
            ("Origin".to_owned(), self.target.origin.clone()),
        ];
        if with_body {
            h.push((
                "Content-Type".to_owned(),
                "text/plain;charset=UTF-8".to_owned(),
            ));
        }
        if let Some(c) = &self.creds.cookie {
            h.push(("Cookie".to_owned(), c.clone()));
        }
        if let Some(a) = &self.creds.authorization {
            h.push(("Authorization".to_owned(), a.clone()));
        }
        h
    }

    /// POST satu payload ke sesi polling (diserialkan lewat [`Inner::posting`]).
    async fn post(&self, payload: &str) -> Result<(), SioError> {
        while self
            .posting
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
        let req = HttpRequest {
            method: "POST".to_owned(),
            target: self.path.clone(),
            headers: self.headers(true),
            body: payload.as_bytes().to_vec(),
        };
        let res = send(&self.target, &req, self.post_timeout).await;
        self.posting.store(false, Ordering::Release);
        let resp = res?;
        if resp.status != 200 {
            return Err(SioError::Status {
                what: "POST polling",
                status: resp.status,
                body: snippet(&resp.body),
            });
        }
        Ok(())
    }

    fn end(&self, why: String) {
        let mut st = self.state();
        if st.ended.is_none() {
            st.ended = Some(why);
        }
    }

    /// Proses satu paket socket.io dari server.
    fn on_sio(&self, packet: SioPacket) {
        let elapsed = u64::try_from(self.opened.elapsed().as_millis()).unwrap_or(u64::MAX);
        let mut st = self.state();
        match packet {
            SioPacket::Connect { ns, .. } if ns == self.ns => st.connected = true,
            SioPacket::ConnectError { ns, data } if ns == self.ns => {
                st.connect_error = Some(data.map_or_else(String::new, |d| d.to_string()));
            }
            SioPacket::Disconnect { ns } if ns == self.ns => {
                st.connected = false;
                if st.ended.is_none() {
                    st.ended = Some(format!("server memutus namespace {ns}"));
                }
            }
            SioPacket::Event { ns, mut args, .. } if ns == self.ns && !args.is_empty() => {
                let name = args.remove(0);
                st.events.push(Received {
                    at_ms: elapsed,
                    event: match name {
                        Value::String(s) => s,
                        other => other.to_string(),
                    },
                    args,
                });
            }
            // Namespace lain, ack, atau event tanpa nama: Frappe tidak memakainya.
            _ => {}
        }
    }
}

/// Satu socket.io client (transport polling) yang tersambung ke satu namespace.
pub struct Socket {
    inner: Arc<Inner>,
    /// `None` setelah [`Socket::close`] mengambilnya.
    poller: Option<tokio::task::JoinHandle<()>>,
}

impl Socket {
    /// Handshake engine.io, CONNECT ke `ns`, lalu tunggu ack (ping sebelum ack dibalas dan diabaikan).
    pub async fn connect(
        target: &Target,
        ns: &str,
        creds: Creds,
        timeout: Duration,
        connect_timeout: Duration,
    ) -> Result<Self, SioError> {
        let opened = Instant::now();
        let mut probe = Inner {
            target: target.clone(),
            path: HANDSHAKE_PATH.to_owned(),
            ns: ns.to_owned(),
            creds,
            opened,
            poll_timeout: timeout,
            post_timeout: timeout,
            posting: AtomicBool::new(false),
            closing: AtomicBool::new(false),
            state: Mutex::new(State::default()),
        };
        let req = HttpRequest {
            method: "GET".to_owned(),
            target: HANDSHAKE_PATH.to_owned(),
            headers: probe.headers(false),
            body: Vec::new(),
        };
        let resp = send(target, &req, timeout).await?;
        if resp.status != 200 {
            return Err(SioError::Status {
                what: "handshake",
                status: resp.status,
                body: snippet(&resp.body),
            });
        }
        let body = String::from_utf8_lossy(&resp.body).into_owned();
        let open = split_payload(&body)
            .into_iter()
            .find_map(|p| match p {
                EioPacket::Open(d) => Some(d),
                _ => None,
            })
            .ok_or_else(|| {
                SioError::Handshake(format!("tanpa paket open: {}", snippet(&resp.body)))
            })?;
        let open: Value = serde_json::from_str(&open)
            .map_err(|e| SioError::Handshake(format!("JSON open: {e}")))?;
        let sid = open
            .get("sid")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| SioError::Handshake("open tanpa sid".to_owned()))?;
        let ms = |k: &str, d: u64| open.get(k).and_then(Value::as_u64).unwrap_or(d);
        let ping = Duration::from_millis(ms("pingInterval", 25_000) + ms("pingTimeout", 20_000));
        probe.path = format!("{HANDSHAKE_PATH}&sid={}", query_escape(sid));
        // Long-poll menunggu paling lama pingInterval (server lalu mengirim ping); beri cadangan pingTimeout.
        probe.poll_timeout = ping + Duration::from_secs(5);
        let inner = Arc::new(probe);
        inner.post(&encode_connect(ns)).await?;
        let poller = Some(tokio::spawn(poll_loop(inner.clone())));
        let socket = Self { inner, poller };
        let deadline = Instant::now() + connect_timeout;
        loop {
            {
                let st = socket.inner.state();
                if st.connected {
                    break;
                }
                if let Some(data) = &st.connect_error {
                    let err = SioError::ConnectRejected {
                        ns: ns.to_owned(),
                        data: data.clone(),
                    };
                    drop(st);
                    socket.abort();
                    return Err(err);
                }
                if let Some(why) = &st.ended {
                    let err = SioError::Closed(why.clone());
                    drop(st);
                    socket.abort();
                    return Err(err);
                }
            }
            if Instant::now() >= deadline {
                socket.abort();
                return Err(SioError::ConnectTimeout {
                    ns: ns.to_owned(),
                    timeout: connect_timeout,
                });
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        Ok(socket)
    }

    /// Emit event tanpa ack (`socket.emit(name, …args)` Desk).
    pub async fn emit(&self, args: &[Value]) -> Result<(), SioError> {
        if let Some(why) = self.inner.state().ended.clone() {
            return Err(SioError::Closed(why));
        }
        self.inner.post(&encode_event(&self.inner.ns, args)).await
    }

    /// Salinan event yang sudah diterima (urutan kedatangan).
    pub fn events(&self) -> Vec<Received> {
        self.inner.state().events.clone()
    }

    /// Jumlah event yang sudah diterima.
    pub fn event_count(&self) -> usize {
        self.inner.state().events.len()
    }

    /// Alasan socket berhenti menerima (server menutup, error polling), bila ada.
    pub fn ended(&self) -> Option<String> {
        self.inner.state().ended.clone()
    }

    /// DISCONNECT namespace lalu tutup sesi engine.io (`1`), dan tunggu task polling selesai (paling lama 2 detik).
    /// Kegagalan saat menutup diabaikan: server membuang sesi sendiri setelah `pingTimeout`.
    pub async fn close(mut self) {
        self.inner.closing.store(true, Ordering::Release);
        if self.inner.state().ended.is_none() {
            let _ = self.inner.post(&encode_disconnect(&self.inner.ns)).await;
            let _ = self.inner.post("1").await;
        }
        if let Some(mut poller) = self.poller.take()
            && tokio::time::timeout(Duration::from_secs(2), &mut poller)
                .await
                .is_err()
        {
            poller.abort();
        }
    }

    fn abort(&self) {
        self.inner.closing.store(true, Ordering::Release);
        if let Some(p) = &self.poller {
            p.abort();
        }
    }
}

impl Drop for Socket {
    fn drop(&mut self) {
        if let Some(p) = &self.poller {
            p.abort();
        }
    }
}

/// Task long-poll: GET berulang, balas ping, catat paket socket.io, berhenti saat close atau error.
async fn poll_loop(inner: Arc<Inner>) {
    loop {
        if inner.closing.load(Ordering::Acquire) && inner.state().ended.is_some() {
            return;
        }
        let req = HttpRequest {
            method: "GET".to_owned(),
            target: inner.path.clone(),
            headers: inner.headers(false),
            body: Vec::new(),
        };
        let resp = match send(&inner.target, &req, inner.poll_timeout).await {
            Ok(r) => r,
            Err(e) => {
                inner.end(format!("GET polling: {e}"));
                return;
            }
        };
        if resp.status != 200 {
            let why = if inner.closing.load(Ordering::Acquire) {
                "ditutup klien".to_owned()
            } else {
                format!(
                    "GET polling status {}: {}",
                    resp.status,
                    snippet(&resp.body)
                )
            };
            inner.end(why);
            return;
        }
        let body = String::from_utf8_lossy(&resp.body).into_owned();
        for packet in split_payload(&body) {
            match packet {
                EioPacket::Ping(d) => {
                    if let Err(e) = inner.post(&format!("3{d}")).await {
                        inner.end(format!("pong: {e}"));
                        return;
                    }
                }
                EioPacket::Message(m) => match parse_sio(&m) {
                    Ok(p) => inner.on_sio(p),
                    Err(e) => {
                        inner.end(e.to_string());
                        return;
                    }
                },
                EioPacket::Close => {
                    inner.end(if inner.closing.load(Ordering::Acquire) {
                        "ditutup klien".to_owned()
                    } else {
                        "server menutup sesi engine.io".to_owned()
                    });
                    return;
                }
                EioPacket::Open(_)
                | EioPacket::Pong(_)
                | EioPacket::Upgrade
                | EioPacket::Noop
                | EioPacket::Other(_) => {}
            }
        }
    }
}

fn snippet(body: &[u8]) -> String {
    String::from_utf8_lossy(body).chars().take(200).collect()
}

/// `encodeURIComponent` untuk sid engine (base64url di oracle, alfanumerik di Karat).
fn query_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric()
            || matches!(
                b,
                b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')'
            )
        {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Langkah `realtime` satu sisi (M4-D1): buka socket sebagai `ctx.socket_cookie` (tanpa cookie = [`GUEST_COOKIE`])
/// ke namespace `/<Host>`, emit `subscribe` berjeda, kirim pemicu `ctx.trigger`, lalu kumpulkan event yang lolos
/// [`EventFilter`] sejak pemicu dikirim sampai `within_ms` setelah respons (berhenti dini setelah jendela tenang
/// bila semua `expect_events` sudah tiba, [`Pacing::quiet`]). Event yang tiba sebelum pemicu (balasan subscribe,
/// event agen lain) dibuang. Socket ditutup sebelum kembali.
pub async fn run_step(step: &RealtimeStep, ctx: &SideCtx) -> StepResult {
    run_step_with(step, ctx, Pacing::from_env()).await
}

/// Jumlah percobaan CONNECT paling banyak bila penolakannya [`transient_connect_rejection`].
pub const CONNECT_TRANSIENT_ATTEMPTS: u32 = 3;
/// Jeda sebelum CONNECT diulang.
const CONNECT_TRANSIENT_BACKOFF: Duration = Duration::from_millis(300);

/// Penolakan CONNECT yang berasal dari kegagalan transport loopback socket.io oracle ke backend Frappe, bukan dari
/// keputusan autentikasi: `realtime/middlewares/authenticate.js:authenticate_with_frappe` menjawab
/// `next(new Error(`Unauthorized: ${e}`))` untuk galat `fetch` apa pun, termasuk `TypeError: fetch failed` undici
/// (ECONNRESET koneksi keep-alive ke gunicorn; docs/m4/realtime.md bagian 3.2 "Catatan flake"). Teramati sekali di
/// gladi resik G4 (CI `20261212T164134Z`, `desk/realtime/doc_list_update` langkah 7, sisi oracle). Karat tidak pernah
/// menghasilkannya (`karat-realtime/src/server.rs` memeriksa sesi di proses). Penolakan lain (Guest tanpa cookie, sesi
/// tidak sah) tetap gagal pada percobaan pertama.
pub fn transient_connect_rejection(e: &SioError) -> bool {
    matches!(e, SioError::ConnectRejected { data, .. } if data.contains("TypeError: fetch failed"))
}

/// [`run_step`] dengan jeda eksplisit (uji). CONNECT yang ditolak [`transient_connect_rejection`] diulang paling
/// banyak [`CONNECT_TRANSIENT_ATTEMPTS`] kali (catatan ke stderr).
pub async fn run_step_with(step: &RealtimeStep, ctx: &SideCtx, pacing: Pacing) -> StepResult {
    let creds = Creds {
        cookie: Some(
            ctx.socket_cookie
                .clone()
                .unwrap_or_else(|| GUEST_COOKIE.to_owned()),
        ),
        authorization: None,
    };
    let ns = site_namespace(&ctx.target.host);
    // OE: socket.io di port sendiri (`Target::socketio_addr`, `DIFFTEST_ORACLE_SOCKETIO`); pemicu tetap ke HTTP sisi.
    let sio_target = ctx.target.socketio_target();
    let mut attempt = 1;
    let socket = loop {
        match Socket::connect(
            &sio_target,
            &ns,
            creds.clone(),
            ctx.timeout,
            pacing.connect_timeout,
        )
        .await
        {
            Ok(s) => break s,
            // CONNECT terjadi sebelum emit subscribe dan sebelum pemicu dikirim, jadi mengulangnya tidak mengubah apa
            // yang dibandingkan; hanya galat transport internal oracle yang diulang (lihat `transient_connect_rejection`).
            Err(e) if attempt < CONNECT_TRANSIENT_ATTEMPTS && transient_connect_rejection(&e) => {
                eprintln!(
                    "catatan realtime: socket {}: {e}; CONNECT diulang ({}/{CONNECT_TRANSIENT_ATTEMPTS})",
                    ctx.target.label,
                    attempt + 1
                );
                attempt += 1;
                tokio::time::sleep(CONNECT_TRANSIENT_BACKOFF).await;
            }
            Err(e) => return Err(format!("socket {}: {e}", ctx.target.label)),
        }
    };
    let out = observe(&socket, step, ctx, pacing).await;
    socket.close().await;
    out
}

async fn observe(
    socket: &Socket,
    step: &RealtimeStep,
    ctx: &SideCtx,
    pacing: Pacing,
) -> StepResult {
    // Review G4 C-1: `forbid` juga berlaku untuk event fase subscribe (sejak ack CONNECT).
    let connect_start = socket.event_count();
    for args in &step.subscribe {
        socket
            .emit(args)
            .await
            .map_err(|e| format!("emit {}: {e}", Value::Array(args.clone())))?;
        tokio::time::sleep(pacing.subscribe_gap).await;
    }
    let start = socket.event_count();
    let response: HttpResponse = send(&ctx.target, &ctx.trigger, ctx.timeout)
        .await
        .map_err(|e| e.to_string())?;
    let filter = EventFilter {
        names: step.expect_events.clone(),
        matches: step.matches.clone(),
    };
    let deadline = Instant::now() + step.within();
    let mut last_kept = 0usize;
    let mut quiet_since = Instant::now();
    loop {
        let all = socket.events();
        let fresh = all.get(start..).unwrap_or_default();
        let kept = fresh.iter().filter(|e| filter.keeps(e)).count();
        if kept != last_kept {
            last_kept = kept;
            quiet_since = Instant::now();
        }
        let now = Instant::now();
        if now >= deadline {
            break;
        }
        // K-G3-7: langkah ber-`forbid` selalu menunggu `within_ms` penuh seperti `expect_none`; berhenti dini setelah
        // `expect_events` terpenuhi akan memotong jendela deteksi event terlarang yang datang terlambat.
        if let Some(q) = pacing.quiet
            && step.forbid.is_empty()
            && filter.satisfied(fresh)
            && now.duration_since(quiet_since) >= q
        {
            break;
        }
        if let Some(why) = socket.ended() {
            return Err(format!("socket {} berhenti: {why}", ctx.target.label));
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let all = socket.events();
    let kept: Vec<&Received> = all
        .get(start..)
        .unwrap_or_default()
        .iter()
        .filter(|e| filter.keeps(e))
        .collect();
    let early: Vec<&Received> = all
        .get(connect_start..start)
        .unwrap_or_default()
        .iter()
        .filter(|e| filter.keeps(e))
        .collect();
    check_forbidden_before_trigger(step, &early)?;
    check_arrivals(step, &kept)?;
    let events = kept.into_iter().map(Received::to_value).collect();
    Ok(RealtimeOutput { response, events })
}

/// `forbid` atas event yang lolos saringan di fase subscribe, antara ack CONNECT dan pemicu (review G4 C-1): event
/// terlarang yang lahir dari subscribe itu sendiri (mis. `doc_viewers` dari `doc_open`/`doc_close`,
/// `realtime/handlers.js:notify_subscribed_doc_users`) tidak pernah terlihat oleh jendela sesudah pemicu. Event fase ini
/// tidak ikut dibandingkan antarsisi dan tidak memenuhi `require`.
pub fn check_forbidden_before_trigger(
    step: &RealtimeStep,
    early: &[&Received],
) -> Result<(), String> {
    let forbidden: Vec<&str> = early
        .iter()
        .filter(|e| step.forbid.contains(&e.event))
        .map(|e| e.event.as_str())
        .collect();
    if forbidden.is_empty() {
        return Ok(());
    }
    let wire = early
        .iter()
        .map(|e| e.event.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    Err(format!(
        "realtime forbid: event terlarang [{}] tiba di fase subscribe sebelum pemicu (diterima: [{wire}])",
        forbidden.join(", ")
    ))
}

/// Asersi per sisi atas event yang lolos saringan (review G1 B-1): setiap nama `require` tiba paling sedikit sekali,
/// langkah `expect_none` tidak menerima apa pun, dan tidak ada nama `forbid` yang tiba (K-G3-7). Perbandingan
/// antarsisi (`expect_same: [realtime]`) tetap berjalan sesudahnya; asersi ini menutup kasus kedua sisi sama-sama
/// kosong dan kasus kedua sisi sama-sama menerima event terlarang.
pub fn check_arrivals(step: &RealtimeStep, kept: &[&Received]) -> Result<(), String> {
    let wire = || {
        kept.iter()
            .map(|e| e.event.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    };
    if step.expect_none && !kept.is_empty() {
        return Err(format!(
            "realtime expect_none: {} event lolos saringan dalam {} ms: [{}]",
            kept.len(),
            step.within().as_millis(),
            wire()
        ));
    }
    let forbidden: Vec<&str> = kept
        .iter()
        .filter(|e| step.forbid.contains(&e.event))
        .map(|e| e.event.as_str())
        .collect();
    if !forbidden.is_empty() {
        return Err(format!(
            "realtime forbid: event terlarang [{}] tiba dalam {} ms (diterima: [{}])",
            forbidden.join(", "),
            step.within().as_millis(),
            wire()
        ));
    }
    let missing: Vec<&str> = step
        .require
        .iter()
        .filter(|r| !kept.iter().any(|e| &e.event == *r))
        .map(String::as_str)
        .collect();
    if !missing.is_empty() {
        return Err(format!(
            "realtime require: event [{}] tidak tiba dalam {} ms (diterima: [{}])",
            missing.join(", "),
            step.within().as_millis(),
            wire()
        ));
    }
    Ok(())
}

/// Event bentuk wire `["event", arg…]` (diagnosis dan uji).
pub fn wire_value(ev: &Received) -> Value {
    let mut a = vec![json!(ev.event)];
    a.extend(ev.args.iter().cloned());
    Value::Array(a)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn payload_dipisah_record_separator() {
        let p = split_payload("2\u{1e}40/oracle.localhost,{\"sid\":\"x\"}\u{1e}6");
        assert_eq!(
            p,
            vec![
                EioPacket::Ping(String::new()),
                EioPacket::Message("0/oracle.localhost,{\"sid\":\"x\"}".into()),
                EioPacket::Noop,
            ]
        );
        assert_eq!(split_payload(""), vec![]);
        assert_eq!(split_payload("1"), vec![EioPacket::Close]);
        assert_eq!(
            split_payload("2probe\u{1e}3probe\u{1e}5\u{1e}bAAA"),
            vec![
                EioPacket::Ping("probe".into()),
                EioPacket::Pong("probe".into()),
                EioPacket::Upgrade,
                EioPacket::Other("bAAA".into()),
            ]
        );
    }

    #[test]
    fn paket_socketio_frappe() {
        assert_eq!(
            parse_sio("0/oracle.localhost,{\"sid\":\"fKJX\"}").unwrap(),
            SioPacket::Connect {
                ns: "/oracle.localhost".into(),
                data: Some(json!({"sid": "fKJX"})),
            }
        );
        assert_eq!(
            parse_sio("2/oracle.localhost,[\"pong\"]").unwrap(),
            SioPacket::Event {
                ns: "/oracle.localhost".into(),
                id: None,
                args: vec![json!("pong")],
            }
        );
        assert_eq!(
            parse_sio("2/a,17[\"list_update\",{\"name\":\"x\"}]").unwrap(),
            SioPacket::Event {
                ns: "/a".into(),
                id: Some(17),
                args: vec![json!("list_update"), json!({"name": "x"})],
            }
        );
        assert_eq!(
            parse_sio("4/oracle.localhost,{\"message\":\"Missing cookie\"}").unwrap(),
            SioPacket::ConnectError {
                ns: "/oracle.localhost".into(),
                data: Some(json!({"message": "Missing cookie"})),
            }
        );
        assert_eq!(
            parse_sio("1/oracle.localhost,").unwrap(),
            SioPacket::Disconnect {
                ns: "/oracle.localhost".into()
            }
        );
        assert_eq!(
            parse_sio("1/oracle.localhost").unwrap(),
            SioPacket::Disconnect {
                ns: "/oracle.localhost".into()
            }
        );
        assert_eq!(
            parse_sio("0").unwrap(),
            SioPacket::Connect {
                ns: "/".into(),
                data: None
            }
        );
        assert_eq!(
            parse_sio("35[1]").unwrap(),
            SioPacket::Ack {
                ns: "/".into(),
                id: 5,
                args: vec![json!(1)],
            }
        );
        assert!(parse_sio("").is_err());
        assert!(parse_sio("51-[\"x\",{\"_placeholder\":true,\"num\":0}]").is_err());
        assert!(parse_sio("2/a,{\"bukan\":\"array\"}").is_err());
        assert!(parse_sio("2/a,[rusak").is_err());
        assert!(parse_sio("3/a,[1]").is_err());
        assert!(parse_sio("9").is_err());
    }

    #[test]
    fn encode_seperti_desk() {
        assert_eq!(encode_connect("/oracle.localhost"), "40/oracle.localhost,");
        assert_eq!(encode_connect("/"), "40");
        assert_eq!(encode_disconnect("/k"), "41/k,");
        assert_eq!(
            encode_event(
                "/oracle.localhost",
                &[json!("doctype_subscribe"), json!("KT Simple")]
            ),
            "42/oracle.localhost,[\"doctype_subscribe\",\"KT Simple\"]"
        );
        assert_eq!(encode_event("/", &[json!("ping")]), "42[\"ping\"]");
        assert_eq!(site_namespace("karat.localhost"), "/karat.localhost");
    }

    #[test]
    fn received_ke_akar_realtime() {
        let r = |event: &str, args: Vec<Value>| Received {
            at_ms: 3,
            event: event.into(),
            args,
        };
        assert_eq!(
            r("pong", vec![]).to_value(),
            json!({"event": "pong", "data": null})
        );
        assert_eq!(
            r("list_update", vec![json!({"name": "a"})]).to_value(),
            json!({"event": "list_update", "data": {"name": "a"}})
        );
        assert_eq!(
            r("x", vec![json!(1), json!(2)]).to_value(),
            json!({"event": "x", "data": [1, 2]})
        );
        assert_eq!(wire_value(&r("x", vec![json!(1)])), json!(["x", 1]));
        let doc = r(
            "doc_update",
            vec![json!({"name": "k6f8", "doctype": "KT Simple"})],
        );
        assert!(doc.mentions("k6f8"));
        assert!(doc.mentions("\"doctype\":\"KT Simple\""));
        assert!(!doc.mentions("lain"));
    }

    #[test]
    fn saringan_nama_dan_match() {
        let ev = |event: &str, name: &str| Received {
            at_ms: 0,
            event: event.into(),
            args: vec![json!({"name": name})],
        };
        let f = EventFilter {
            names: vec!["doc_update".into(), "list_update".into()],
            matches: vec!["e2e-1".into()],
        };
        assert!(f.keeps(&ev("list_update", "e2e-1")));
        assert!(!f.keeps(&ev("list_update", "agen-lain")));
        assert!(!f.keeps(&ev("progress", "e2e-1")));
        let got = vec![ev("list_update", "agen-lain"), ev("doc_update", "e2e-1")];
        assert!(!f.satisfied(&got));
        let got = vec![ev("doc_update", "e2e-1"), ev("list_update", "e2e-1")];
        assert!(f.satisfied(&got));
        // Multiset: dua list_update diharapkan, satu diterima.
        let f2 = EventFilter {
            names: vec!["list_update".into(), "list_update".into()],
            matches: vec![],
        };
        assert!(!f2.satisfied(&[ev("list_update", "a")]));
        assert!(f2.satisfied(&[ev("list_update", "a"), ev("list_update", "b")]));
        // Tanpa nama: semua event lolos, tetapi tidak pernah "terpenuhi" (tunggu within_ms).
        let all = EventFilter::default();
        assert!(all.keeps(&ev("apa_saja", "x")));
        assert!(!all.satisfied(&[ev("apa_saja", "x")]));
    }

    #[test]
    fn sid_di_query_di_escape() {
        assert_eq!(query_escape("fKJXv9eR_-AAAC"), "fKJXv9eR_-AAAC");
        assert_eq!(query_escape("a+b/c="), "a%2Bb%2Fc%3D");
    }
}
