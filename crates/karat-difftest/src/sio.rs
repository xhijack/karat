//! H4 (docs/m4/plan.md S4, M4-D1, M4-D12): socket.io v4 client on engine.io v4 **transport polling** for the
//! `realtime` scenario step, without websocket and without a new dependency (on top of the HTTP client
//! [`crate::http`]).
//!
//! The replicated protocol is that of the `socket.io-client` 4 client that Desk uses
//! (`frappe/public/js/frappe/socketio_client.js`) against the oracle's Node server (`realtime/index.js`, socket.io
//! 4.8) and `crates/karat-realtime` (socketioxide):
//!
//! - handshake `GET /socket.io/?EIO=4&transport=polling` → open packet `0{"sid",…,"pingInterval","pingTimeout"}`;
//! - a polling payload holds several engine.io packets separated by `\x1e` (engine.io-parser v4 `decodePayload`);
//! - engine.io packet `2` (ping) is answered with `3` (pong) through `POST`; `1` (close) and `6` (noop);
//! - socket.io packets inside packet `4`: `0/<ns>,` CONNECT, `40/<ns>,{"sid"}` ack, `44/<ns>,{…}` connect_error,
//!   `41/<ns>,` disconnect, `42/<ns>,["event",…]` event (socket.io-parser `Encoder.encodeAsString`).
//!
//! Pitfalls handled (docs/m4/acceptance.md pitfall 12, docs/m4/realtime.md pitfall 15):
//!
//! - Karat sends an engine.io ping before the CONNECT ack, the oracle does not: a ping before the ack is answered
//!   and then ignored.
//! - The engine sid and the socket sid are never compared (Karat: socket sid = engine sid; the oracle differs).
//! - The oracle checks `*_subscribe` permission through the HTTP loopback `frappe.realtime.has_permission`, which
//!   sometimes fails with `ECONNRESET` when subscribes come in quick succession (`realtime/handlers.js:14-29`). The
//!   pause between subscribes is centralised here ([`Pacing`]), not in the scenarios: the subscribe handler does
//!   not call an ack, so there is no "has joined" signal.
//! - Events from other agents on the live oracle: the scenario filters through `expect_events` (names) and `match`
//!   (captured names, M4-D14).

use crate::http::{HttpError, HttpRequest, HttpResponse, Target, send};
use crate::runner::{RealtimeOutput, SideCtx, StepResult};
use crate::scenario::RealtimeStep;
use serde_json::{Map, Value, json};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Handshake path of engine.io v4 transport polling (the default `path` of the socket.io client and server).
pub const HANDSHAKE_PATH: &str = "/socket.io/?EIO=4&transport=polling";
/// Packet separator in an engine.io v4 polling payload (`SEPARATOR` in engine.io-parser).
pub const RECORD_SEPARATOR: char = '\u{1e}';

/// The Guest cookie that a browser without a session sends: the oracle server rejects a socket without a cookie and
/// without `Authorization` (`realtime/middlewares/authenticate.js`: "Missing cookie and authorization header").
pub const GUEST_COOKIE: &str = "sid=Guest";

/// Default pause between `subscribe` emits and after the last emit before the trigger (ms). The oracle checks
/// permission through an HTTP loopback that is slow and sometimes gives `ECONNRESET` in quick succession
/// (docs/m4/realtime.md 3.2, pitfall 15: ±0.4 seconds).
pub const DEFAULT_SUBSCRIBE_GAP_MS: u64 = 400;
/// Default quiet window (ms): once all `expect_events` have arrived, collection stops when no new matching event
/// arrives during this window (a late duplicate event is still caught).
pub const DEFAULT_QUIET_MS: u64 = 500;
/// Default timeout from the handshake to the CONNECT ack.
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
    #[error("invalid socket.io packet `{packet}`: {why}")]
    Packet { packet: String, why: String },
    #[error("CONNECT to namespace {ns} refused: {data}")]
    ConnectRejected { ns: String, data: String },
    #[error("no CONNECT ack for namespace {ns} within {timeout:?}")]
    ConnectTimeout { ns: String, timeout: Duration },
    #[error("socket closed: {0}")]
    Closed(String),
}

/// One engine.io v4 packet (engine.io-protocol "Packet encoding": a one-digit type, then text data).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EioPacket {
    Open(String),
    Close,
    Ping(String),
    Pong(String),
    Message(String),
    Upgrade,
    Noop,
    /// Binary packet (`b<base64>`) or unknown type; Frappe does not use them.
    Other(String),
}

/// Split a polling payload into engine.io packets (`decodePayload`: separated by `\x1e`, empty pieces are skipped).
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

/// Socket.io v5 packets (socket.io-parser `Decoder.decodeString`) that matter for Frappe.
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

/// Parse the contents of engine.io packet `4` as a socket.io packet:
/// `<type>[<attachments>-][/<ns>,][<id>][<json>]`. Binary packets (types 5 and 6) are rejected: Frappe sends no
/// binary attachments.
pub fn parse_sio(s: &str) -> Result<SioPacket, SioError> {
    let bad = |why: &str| SioError::Packet {
        packet: s.chars().take(200).collect(),
        why: why.to_owned(),
    };
    let mut rest = s;
    let kind = rest.chars().next().ok_or_else(|| bad("empty"))?;
    rest = &rest[kind.len_utf8()..];
    if matches!(kind, '5' | '6') {
        return Err(bad("binary packets are not supported"));
    }
    let ns = if let Some(after) = rest.strip_prefix('/') {
        match after.find(',') {
            Some(i) => {
                let ns = format!("/{}", &after[..i]);
                rest = &after[i + 1..];
                ns
            }
            None => {
                // `41/ns` without a comma and without data: the whole rest is the namespace.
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
            .map_err(|_| bad("ack id is too large"))?;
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
            _ => Err(bad("event arguments must be an array")),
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
            id: id.ok_or_else(|| bad("ack without an id"))?,
            args: args(data)?,
        }),
        '4' => Ok(SioPacket::ConnectError { ns, data }),
        _ => Err(bad("unknown packet type")),
    }
}

/// Namespace prefix in outgoing packets: empty for `/`, otherwise `/<ns>,`.
fn ns_prefix(ns: &str) -> String {
    if ns == "/" {
        String::new()
    } else {
        format!("{ns},")
    }
}

/// Engine.io packet `4` + socket.io CONNECT without auth data (`40/<ns>,`, like Desk).
pub fn encode_connect(ns: &str) -> String {
    format!("40{}", ns_prefix(ns))
}

/// Engine.io packet `4` + socket.io DISCONNECT (`41/<ns>,`).
pub fn encode_disconnect(ns: &str) -> String {
    format!("41{}", ns_prefix(ns))
}

/// Engine.io packet `4` + socket.io EVENT without ack: `42/<ns>,["event",arg…]`.
pub fn encode_event(ns: &str, args: &[Value]) -> String {
    format!("42{}{}", ns_prefix(ns), Value::Array(args.to_vec()))
}

/// Namespace socket.io site: `/<Host>` (Desk: `/${frappe.boot.sitename}`, M1 misc-realtime §2.5).
pub fn site_namespace(host: &str) -> String {
    format!("/{host}")
}

/// One event received by the socket.
#[derive(Debug, Clone, PartialEq)]
pub struct Received {
    /// Milliseconds since the socket was opened (to diagnose order and latency; not compared).
    pub at_ms: u64,
    pub event: String,
    /// Arguments after the event name.
    pub args: Vec<Value>,
}

impl Received {
    /// Shape of the `realtime` path root: `{"event": <name>, "data": <argument>}`. One argument as is (all Frappe
    /// events), no argument gives `null` (`pong`), more than one gives an array.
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

    /// Does the JSON text of the arguments contain `needle` (`match`, M4-D14)?
    pub fn mentions(&self, needle: &str) -> bool {
        self.args.iter().any(|a| a.to_string().contains(needle))
    }
}

/// Event filter of the step: names (`expect_events`, empty = all) and required texts (`match`, all must be
/// present).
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

    /// Are all `expect_events` names (as a multiset) satisfied by the `events` that pass the filter?
    pub fn satisfied(&self, events: &[Received]) -> bool {
        if self.names.is_empty() {
            return false; // without a name list: wait until `within_ms` is over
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

/// Client pauses and timeouts (env `DIFFTEST_SIO_GAP_MS`, `DIFFTEST_SIO_QUIET_MS`).
#[derive(Debug, Clone, Copy)]
pub struct Pacing {
    /// Pause after every `subscribe` emit (including the last one, before the trigger).
    pub subscribe_gap: Duration,
    /// Quiet window after `expect_events` is satisfied; `None` = always wait the full `within_ms`.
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
    /// Defaults overridden by env: `DIFFTEST_SIO_GAP_MS` (a number of ms) and `DIFFTEST_SIO_QUIET_MS` (a number of ms;
    /// `0` = no early stop). Values that are not numbers are ignored.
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

/// Socket credentials: the `Cookie` header (session or [`GUEST_COOKIE`]) and/or `Authorization` (API token).
#[derive(Debug, Clone, Default)]
pub struct Creds {
    pub cookie: Option<String>,
    pub authorization: Option<String>,
}

/// State shared by the socket and the polling task.
#[derive(Debug, Default)]
struct State {
    connected: bool,
    connect_error: Option<String>,
    /// Reason the polling task stopped (server close, status other than 200, connection error).
    ended: Option<String>,
    events: Vec<Received>,
}

#[derive(Debug)]
struct Inner {
    target: Target,
    /// Polling request target of this session (`…&sid=<sid engine>`).
    path: String,
    ns: String,
    creds: Creds,
    opened: Instant,
    /// Timeout of one long-poll GET (`pingInterval + pingTimeout` + reserve).
    poll_timeout: Duration,
    /// POST timeout.
    post_timeout: Duration,
    /// POST lock: the engine.io server rejects two overlapping POSTs ("overlap from client").
    posting: AtomicBool,
    closing: AtomicBool,
    state: Mutex<State>,
}

impl Inner {
    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        // The mutex is never held across an `await` or code that can panic, so poisoning has no meaning.
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn headers(&self, with_body: bool) -> Vec<(String, String)> {
        let mut h = vec![
            ("Accept".to_owned(), "*/*".to_owned()),
            // The oracle's socket.io rejects when `Origin` differs from `Host` (CLAUDE.md, oracle/compose.yaml).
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

    /// POST one payload to the polling session (serialised through [`Inner::posting`]).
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

    /// Process one socket.io packet from the server.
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
                    st.ended = Some(format!("server disconnected namespace {ns}"));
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
            // Another namespace, an ack, or an event without a name: Frappe does not use them.
            _ => {}
        }
    }
}

/// One socket.io client (transport polling) connected to one namespace.
pub struct Socket {
    inner: Arc<Inner>,
    /// `None` after [`Socket::close`] has taken it.
    poller: Option<tokio::task::JoinHandle<()>>,
}

impl Socket {
    /// Engine.io handshake, CONNECT to `ns`, then wait for the ack (a ping before the ack is answered and ignored).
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
                SioError::Handshake(format!("no open packet: {}", snippet(&resp.body)))
            })?;
        let open: Value = serde_json::from_str(&open)
            .map_err(|e| SioError::Handshake(format!("JSON open: {e}")))?;
        let sid = open
            .get("sid")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| SioError::Handshake("open without sid".to_owned()))?;
        let ms = |k: &str, d: u64| open.get(k).and_then(Value::as_u64).unwrap_or(d);
        let ping = Duration::from_millis(ms("pingInterval", 25_000) + ms("pingTimeout", 20_000));
        probe.path = format!("{HANDSHAKE_PATH}&sid={}", query_escape(sid));
        // The long poll waits at most pingInterval (the server then sends a ping); add pingTimeout as reserve.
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

    /// Emit an event without ack (Desk's `socket.emit(name, …args)`).
    pub async fn emit(&self, args: &[Value]) -> Result<(), SioError> {
        if let Some(why) = self.inner.state().ended.clone() {
            return Err(SioError::Closed(why));
        }
        self.inner.post(&encode_event(&self.inner.ns, args)).await
    }

    /// Copy of the events received so far (in order of arrival).
    pub fn events(&self) -> Vec<Received> {
        self.inner.state().events.clone()
    }

    /// Number of events received so far.
    pub fn event_count(&self) -> usize {
        self.inner.state().events.len()
    }

    /// Reason the socket stopped receiving (server closed, polling error), if any.
    pub fn ended(&self) -> Option<String> {
        self.inner.state().ended.clone()
    }

    /// DISCONNECT the namespace, then close the engine.io session (`1`), and wait for the polling task to finish (at
    /// most 2 seconds). Failures while closing are ignored: the server drops the session itself after `pingTimeout`.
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

/// Long-poll task: repeat GET, answer pings, record socket.io packets, stop on close or error.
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
                "closed by the client".to_owned()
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
                        "closed by the client".to_owned()
                    } else {
                        "server closed the engine.io session".to_owned()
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

/// `encodeURIComponent` for the engine sid (base64url in the oracle, alphanumeric in Karat).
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

/// The `realtime` step for one side (M4-D1): open a socket as `ctx.socket_cookie` (no cookie = [`GUEST_COOKIE`]) to
/// namespace `/<Host>`, emit the `subscribe` calls with pauses, send the trigger `ctx.trigger`, then collect the
/// events that pass [`EventFilter`] from the moment the trigger is sent until `within_ms` after the response
/// (stopping early after a quiet window when all `expect_events` and `count` have arrived, [`Pacing::quiet`]).
/// Events that arrive before the trigger (subscribe replies, events from other agents) are dropped. The socket is
/// closed before returning.
pub async fn run_step(step: &RealtimeStep, ctx: &SideCtx) -> StepResult {
    run_step_with(step, ctx, Pacing::from_env()).await
}

/// Maximum number of CONNECT attempts when the rejection is a [`transient_connect_rejection`].
pub const CONNECT_TRANSIENT_ATTEMPTS: u32 = 3;
/// Pause before CONNECT is retried.
const CONNECT_TRANSIENT_BACKOFF: Duration = Duration::from_millis(300);

/// A CONNECT rejection that comes from a transport failure of the oracle socket.io loopback to the Frappe backend,
/// not from an authentication decision: `realtime/middlewares/authenticate.js:authenticate_with_frappe` answers
/// `next(new Error(`Unauthorized: ${e}`))` for any `fetch` error, including undici's `TypeError: fetch failed`
/// (ECONNRESET of a keep-alive connection to gunicorn; docs/m4/realtime.md section 3.2 "Catatan flake"). Observed
/// once in the G4 dress rehearsal (CI `20261212T164134Z`, `desk/realtime/doc_list_update` step 7, oracle side).
/// Karat never produces it (`karat-realtime/src/server.rs` checks the session in process). Other rejections (Guest
/// without a cookie, invalid session) still fail on the first attempt.
pub fn transient_connect_rejection(e: &SioError) -> bool {
    matches!(e, SioError::ConnectRejected { data, .. } if data.contains("TypeError: fetch failed"))
}

/// [`run_step`] with explicit pacing (tests). A CONNECT rejected with [`transient_connect_rejection`] is retried at
/// most [`CONNECT_TRANSIENT_ATTEMPTS`] times (noted on stderr).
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
    // OE: socket.io on its own port (`Target::socketio_addr`, `DIFFTEST_ORACLE_SOCKETIO`); triggers still go to the
    // side's HTTP.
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
            // CONNECT happens before the subscribe emits and before the trigger is sent, so retrying it does not change
            // what is compared; only internal transport errors of the oracle are retried (see
            // `transient_connect_rejection`).
            Err(e) if attempt < CONNECT_TRANSIENT_ATTEMPTS && transient_connect_rejection(&e) => {
                eprintln!(
                    "realtime note: socket {}: {e}; CONNECT retried ({}/{CONNECT_TRANSIENT_ATTEMPTS})",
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
    // Review G4 C-1: `forbid` also applies to events of the subscribe phase (since the CONNECT ack).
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
        // K-G3-7: a step with `forbid` always waits the full `within_ms`, like `expect_none`; an early stop after
        // `expect_events` is satisfied would cut short the window that detects forbidden events arriving late.
        if let Some(q) = pacing.quiet
            && step.forbid.is_empty()
            && filter.satisfied(fresh)
            && short_counts(step, fresh.iter().filter(|e| filter.keeps(e))).is_empty()
            && now.duration_since(quiet_since) >= q
        {
            break;
        }
        if let Some(why) = socket.ended() {
            return Err(format!("socket {} stopped: {why}", ctx.target.label));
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

/// `forbid` over the events that pass the filter in the subscribe phase, between the CONNECT ack and the trigger
/// (review G4 C-1): a forbidden event caused by the subscribe itself (e.g. `doc_viewers` from
/// `doc_open`/`doc_close`, `realtime/handlers.js:notify_subscribed_doc_users`) is never seen by the window after
/// the trigger. Events of this phase are not compared between the sides and do not satisfy `require`.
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
        "realtime forbid: forbidden events [{}] arrived in the subscribe phase before the trigger (received: [{wire}])",
        forbidden.join(", ")
    ))
}

/// Per-side assertions over the events that pass the filter (review G1 B-1): every `require` name arrives at least
/// once, an `expect_none` step receives nothing, and no `forbid` name arrives (K-G3-7). The comparison between the
/// sides (`expect_same: [realtime]`) still runs afterwards; these assertions close the case where both sides are
/// empty and the case where both sides receive a forbidden event.
pub fn check_arrivals(step: &RealtimeStep, kept: &[&Received]) -> Result<(), String> {
    let wire = || {
        kept.iter()
            .map(|e| e.event.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    };
    if step.expect_none && !kept.is_empty() {
        return Err(format!(
            "realtime expect_none: {} events passed the filter within {} ms: [{}]",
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
            "realtime forbid: forbidden events [{}] arrived within {} ms (received: [{}])",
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
            "realtime require: events [{}] did not arrive within {} ms (received: [{}])",
            missing.join(", "),
            step.within().as_millis(),
            wire()
        ));
    }
    let short = short_counts(step, kept.iter().copied());
    if !short.is_empty() {
        return Err(format!(
            "realtime count: [{}] within {} ms (received: [{}])",
            short.join(", "),
            step.within().as_millis(),
            wire()
        ));
    }
    Ok(())
}

/// Names in `count` whose number is not reached yet, as `name arrived/required`.
fn short_counts<'a>(
    step: &RealtimeStep,
    kept: impl Iterator<Item = &'a Received> + Clone,
) -> Vec<String> {
    step.count
        .iter()
        .filter_map(|(name, want)| {
            let got = kept.clone().filter(|e| &e.event == name).count();
            (got < *want).then(|| format!("{name} {got}/{want}"))
        })
        .collect()
}

/// Event in wire form `["event", arg…]` (diagnosis and tests).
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
    fn payloads_split_by_record_separator() {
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
    fn frappe_socketio_packets() {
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
    fn encode_matches_desk() {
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
    fn received_to_realtime_root() {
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
    fn name_filter_and_match() {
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
        // Multiset: two list_update expected, one received.
        let f2 = EventFilter {
            names: vec!["list_update".into(), "list_update".into()],
            matches: vec![],
        };
        assert!(!f2.satisfied(&[ev("list_update", "a")]));
        assert!(f2.satisfied(&[ev("list_update", "a"), ev("list_update", "b")]));
        // Without names: every event passes, but the filter is never "satisfied" (wait for within_ms).
        let all = EventFilter::default();
        assert!(all.keeps(&ev("apa_saja", "x")));
        assert!(!all.satisfied(&[ev("apa_saja", "x")]));
    }

    #[test]
    fn sid_in_query_is_escaped() {
        assert_eq!(query_escape("fKJXv9eR_-AAAC"), "fKJXv9eR_-AAAC");
        assert_eq!(query_escape("a+b/c="), "a%2Bb%2Fc%3D");
    }
}
